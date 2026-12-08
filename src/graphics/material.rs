use pyronyx::vk::{self, Rect2D};

use crate::graphics::{Pipeline, VertexDescription, VkBase};

#[cfg(debug_assertions)]
use std::any::TypeId;

#[derive(Debug)]
pub struct Material {
    pub pipeline: Pipeline,
    // In u32
    pub stride: usize,
    pub desc_set: vk::DescriptorSet,

    #[cfg(debug_assertions)]
    pub instance_type: TypeId,
}

impl Material {
    pub fn destroy(&mut self, device: &vk::Device) {
        self.pipeline.destroy(device);
    }
}

impl Material {
    pub fn new<T: VertexDescription>(
        base: &VkBase,
        window_size: vk::Extent2D,
        render_pass: vk::RenderPass,
        descriptor_set_layouts: &[vk::DescriptorSetLayout],
        shaders: (&[u8], &[u8]),
    ) -> Self {
        debug_assert!(align_of::<T>() >= 4);
        Self {
            pipeline: Pipeline::create_ui::<T>(
                base,
                window_size,
                render_pass,
                descriptor_set_layouts,
                shaders,
            ),
            stride: size_of::<T>(),
            desc_set: vk::DescriptorSet::null(),

            #[cfg(debug_assertions)]
            instance_type: TypeId::of::<T>(),
        }
    }
    pub fn new_slang<T: VertexDescription>(
        base: &VkBase,
        window_size: vk::Extent2D,
        render_pass: vk::RenderPass,
        descriptor_set_layouts: &[vk::DescriptorSetLayout],
        shaders: &[u8],
    ) -> Self {
        debug_assert!(align_of::<T>() >= 4);
        Self {
            pipeline: Pipeline::create_ui_slang::<T>(
                base,
                window_size,
                render_pass,
                descriptor_set_layouts,
                shaders,
            ),
            stride: size_of::<T>(),
            desc_set: vk::DescriptorSet::null(),

            #[cfg(debug_assertions)]
            instance_type: TypeId::of::<T>(),
        }
    }

    pub fn new_slang_list<T: VertexDescription>(
        base: &VkBase,
        window_size: vk::Extent2D,
        render_pass: vk::RenderPass,
        descriptor_set_layouts: &[vk::DescriptorSetLayout],
        shaders: &[u8],
    ) -> Self {
        debug_assert!(align_of::<T>() >= 4);
        Self {
            pipeline: Pipeline::create_ui_slang_list::<T>(
                base,
                window_size,
                render_pass,
                descriptor_set_layouts,
                shaders,
            ),
            stride: size_of::<T>(),
            desc_set: vk::DescriptorSet::null(),

            #[cfg(debug_assertions)]
            instance_type: TypeId::of::<T>(),
        }
    }
}

/// A rectangle the ui has laid out but does not draw: what the application is
/// handed when the draw order reaches it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CustomDraw {
    /// Which drawing this is, from the `Canvas` that reserved the space.
    pub id: u16,
    /// The element's box in physical pixels.
    pub area: Rect2D,
    /// What the element is clipped to — a scroll panel it sits in, or the whole
    /// window. Painting outside this leaks over whatever scrolled it away.
    pub clip: Rect2D,
}
