use std::ptr;

use pyronyx::vk::{self, BufferUsageFlags, MemoryPropertyFlags};

use super::VkBase;

/// A buffer in its own host-visible, coherent memory, mapped for its whole
/// life. Writing needs the GPU to be done with it: with one frame in flight,
/// that is after the frame's fence.
#[derive(Debug)]
pub struct HostBuffer {
    pub buffer: vk::Buffer,
    memory: vk::DeviceMemory,
    mapped: *mut u8,
    capacity: u64,
    usage: BufferUsageFlags,
    /// Host-cached memory where the device has it: the host reads it.
    cached: bool,
}

impl HostBuffer {
    /// No buffer yet; [`HostBuffer::reserve`] creates it.
    pub fn empty(usage: BufferUsageFlags) -> Self {
        Self {
            buffer: vk::Buffer::null(),
            memory: vk::DeviceMemory::null(),
            mapped: ptr::null_mut(),
            capacity: 0,
            usage,
            cached: false,
        }
    }

    /// No buffer yet, for data the GPU writes and the host reads. Its memory
    /// is host-cached where the device has such memory: reads of uncached,
    /// write-combined memory run at tens of MB/s.
    pub fn readback(usage: BufferUsageFlags) -> Self {
        Self {
            cached: true,
            ..Self::empty(usage)
        }
    }

    pub fn with_data(base: &VkBase, usage: BufferUsageFlags, data: &[u8]) -> Self {
        let mut buffer = Self::empty(usage);
        buffer.reserve(base, data.len() as u64);
        buffer.write(0, data);
        buffer
    }

    pub fn capacity(&self) -> u64 {
        self.capacity
    }

    /// Makes room for `size` bytes. A buffer that is too small is replaced by
    /// one of the next power of two, and its contents are lost.
    pub fn reserve(&mut self, base: &VkBase, size: u64) {
        if size <= self.capacity {
            return;
        }
        self.destroy(&base.device);

        let capacity = size.next_power_of_two();
        let device = &base.device;
        let buffer = device
            .create_buffer(
                &vk::BufferCreateInfo {
                    size: capacity,
                    usage: self.usage,
                    sharing_mode: vk::SharingMode::Exclusive,
                    ..Default::default()
                },
                None,
            )
            .unwrap();
        let requirements = device.get_buffer_memory_requirements(buffer);
        let bits = requirements.memory_type_bits;
        let coherent = MemoryPropertyFlags::HostVisible | MemoryPropertyFlags::HostCoherent;
        let cached = coherent | MemoryPropertyFlags::HostCached;
        let type_index = self
            .cached
            .then(|| find_memory_type(base, bits, cached))
            .flatten()
            .or_else(|| find_memory_type(base, bits, coherent))
            .expect("no host-visible coherent memory");
        let memory = allocate(base, requirements.size, type_index);
        device.bind_buffer_memory(buffer, memory, 0).unwrap();
        let mapped = device
            .map_memory(memory, 0, capacity, vk::MemoryMapFlags::empty())
            .unwrap();

        *self = Self {
            buffer,
            memory,
            mapped: mapped.cast(),
            capacity,
            usage: self.usage,
            cached: self.cached,
        };
    }

    pub fn write(&mut self, offset: u64, data: &[u8]) {
        assert!(offset + data.len() as u64 <= self.capacity);
        // In bounds of the mapping, which this buffer owns alone.
        unsafe {
            data.as_ptr()
                .copy_to_nonoverlapping(self.mapped.add(offset as usize), data.len())
        };
    }

    /// The whole buffer as the host sees it. Reading needs the GPU to be done
    /// writing it.
    pub fn bytes(&self) -> &[u8] {
        if self.mapped.is_null() {
            return &[];
        }
        // The mapping covers `capacity` bytes and lives as long as `self`.
        unsafe { std::slice::from_raw_parts(self.mapped, self.capacity as usize) }
    }

    pub fn destroy(&mut self, device: &vk::Device) {
        if self.buffer != vk::Buffer::null() {
            device.destroy_buffer(self.buffer, None);
            device.free_memory(self.memory, None);
        }
        *self = Self {
            cached: self.cached,
            ..Self::empty(self.usage)
        };
    }
}

/// The bytes of `data`, as they go to the GPU.
///
/// # Safety
/// `T` has no padding bytes: plain numbers, `#[repr(C)]` and tightly packed.
pub unsafe fn as_bytes<T>(data: &[T]) -> &[u8] {
    unsafe { std::slice::from_raw_parts(data.as_ptr().cast(), size_of_val(data)) }
}

pub fn find_memory_type(base: &VkBase, type_bits: u32, wanted: MemoryPropertyFlags) -> Option<u32> {
    let properties = base.physical_device.get_memory_properties();
    (0..properties.memory_type_count).find(|&i| {
        type_bits & (1 << i) != 0
            && properties.memory_types[i as usize]
                .property_flags
                .contains(wanted)
    })
}

pub fn allocate(base: &VkBase, size: u64, type_index: u32) -> vk::DeviceMemory {
    base.device
        .allocate_memory(
            &vk::MemoryAllocateInfo {
                allocation_size: size,
                memory_type_index: type_index,
                ..Default::default()
            },
            None,
        )
        .unwrap()
}
