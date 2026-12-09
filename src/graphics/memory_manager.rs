use pyronyx::vk::{
    BufferUsageFlags, CommandPool, DeviceMemory, Image, ImageLayout, MemoryPropertyFlags,
};

use crate::graphics::{
    HostBuffer, SinlgeTimeCommands, VkBase, allocate, find_memory_type, image::VulkanImage,
};

/// Device-local memory that textures are sub-allocated from, front to back,
/// in blocks allocated as they are needed. On an integrated GPU device-local
/// memory is the process's RAM, so nothing is reserved ahead. Host-visible
/// data lives in [`HostBuffer`]s of its own.
#[derive(Debug, Default)]
pub struct MemManager {
    blocks: Vec<Block>,
    images: Vec<Image>,
}

#[derive(Debug)]
struct Block {
    memory: DeviceMemory,
    type_index: u32,
    size: u64,
    used: u64,
}

/// The size of a block; a larger image gets a block of its own size.
const BLOCK: u64 = 8 << 20;

impl MemManager {
    /// Binds `image` to the pool and fills it with `data` through a staging
    /// buffer that lives only for the copy.
    pub fn upload_image(
        &mut self,
        base: &VkBase,
        cmd_pool: CommandPool,
        image: &mut VulkanImage,
        layout: ImageLayout,
        data: &[u8],
    ) {
        let mut staging = HostBuffer::with_data(base, BufferUsageFlags::TransferSrc, data);
        self.bind(base, image.image);

        let cmd_buf = SinlgeTimeCommands::begin(base, cmd_pool);
        image.trasition_layout(cmd_buf, ImageLayout::TransferDstOptimal);
        image.copy_from_buffer(cmd_buf, staging.buffer);
        image.trasition_layout(cmd_buf, layout);
        // Waits for the queue, so the staging buffer is free afterwards.
        SinlgeTimeCommands::end(base, cmd_pool, cmd_buf);
        staging.destroy(&base.device);
    }

    fn bind(&mut self, base: &VkBase, image: Image) {
        let requirements = base.device.get_image_memory_requirements(image);
        debug_assert_ne!(requirements.size, 0, "an image needs memory");
        let align = requirements.alignment;
        let offset_in = |block: &Block| (block.used + align - 1) & !(align - 1);
        let fits = |block: &Block| {
            requirements.memory_type_bits & (1 << block.type_index) != 0
                && offset_in(block) + requirements.size <= block.size
        };
        let index = match self.blocks.iter().position(fits) {
            Some(index) => index,
            None => {
                let type_index = find_memory_type(
                    base,
                    requirements.memory_type_bits,
                    MemoryPropertyFlags::DeviceLocal,
                )
                .expect("no device-local memory for an image");
                let size = requirements.size.max(BLOCK);
                self.blocks.push(Block {
                    memory: allocate(base, size, type_index),
                    type_index,
                    size,
                    used: 0,
                });
                self.blocks.len() - 1
            }
        };
        let block = &mut self.blocks[index];
        let offset = offset_in(block);
        base.device
            .bind_image_memory(image, block.memory, offset)
            .unwrap();
        block.used = offset + requirements.size;
        self.images.push(image);
    }

    pub fn destroy(&mut self, base: &VkBase) {
        for image in self.images.drain(..) {
            base.device.destroy_image(image, None);
        }
        for block in self.blocks.drain(..) {
            base.device.free_memory(block.memory, None);
        }
    }
}
