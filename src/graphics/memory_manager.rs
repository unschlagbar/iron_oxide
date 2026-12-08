use pyronyx::vk::{
    BufferUsageFlags, CommandPool, DeviceMemory, Image, ImageLayout, MemoryPropertyFlags,
};

use crate::graphics::{
    HostBuffer, SinlgeTimeCommands, VkBase, allocate, find_memory_type, image::VulkanImage,
};

/// Device-local memory that textures are sub-allocated from, front to back.
/// Host-visible data lives in [`HostBuffer`]s of its own, so nothing here is
/// mapped and nothing here counts against the process's RAM on a discrete GPU.
#[derive(Debug)]
pub struct MemManager {
    memory: DeviceMemory,
    type_index: u32,
    size: u64,
    used: u64,
    images: Vec<Image>,
}

impl MemManager {
    pub fn new(base: &VkBase, size: u64) -> Self {
        let type_index = find_memory_type(base, u32::MAX, MemoryPropertyFlags::DeviceLocal)
            .expect("no device-local memory");
        Self {
            memory: allocate(base, size, type_index),
            type_index,
            size,
            used: 0,
            images: Vec::new(),
        }
    }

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
        assert!(
            requirements.memory_type_bits & (1 << self.type_index) != 0,
            "the image cannot live in the texture pool's memory type"
        );
        let align = requirements.alignment;
        let offset = (self.used + align - 1) & !(align - 1);
        assert!(
            offset + requirements.size <= self.size,
            "texture pool too small: {} bytes needed, {} allocated",
            offset + requirements.size,
            self.size
        );
        base.device
            .bind_image_memory(image, self.memory, offset)
            .unwrap();
        self.used = offset + requirements.size;
        self.images.push(image);
    }

    pub fn destroy(&mut self, base: &VkBase) {
        for image in self.images.drain(..) {
            base.device.destroy_image(image, None);
        }
        base.device.free_memory(self.memory, None);
        self.memory = DeviceMemory::null();
    }
}
