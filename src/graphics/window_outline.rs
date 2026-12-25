//! The window's hairline and rounded corners, for a window without a system
//! frame (`ui::WindowCaption`) on Linux: Windows keeps drawing both once the
//! caption is gone, a Wayland compositor draws a window either its whole frame
//! or nothing. Drawn over the finished frame, onto a surface whose alpha the
//! compositor honours, so the window needs a transparent surface
//! (`WindowAttributes::with_transparent`).

use std::slice;

use pyronyx::vk;

use super::{Swapchain, VkBase, as_bytes, create_shader_modul, formats::RGBA};

/// In logical pixels.
const RADIUS: f32 = 10.0;
const THICKNESS: f32 = 1.0;

/// What the shader reads, in its layout.
#[repr(C)]
struct Push {
    color: [f32; 4],
    size: [f32; 2],
    radius: f32,
    thickness: f32,
}

const STAGES: vk::ShaderStageFlags = vk::ShaderStageFlags::Fragment;

pub struct WindowOutline {
    layout: vk::PipelineLayout,
    border: vk::Pipeline,
    mask: vk::Pipeline,
    color: RGBA,
}

impl WindowOutline {
    /// Makes `swapchain` one the compositor blends, and what rounds it with a
    /// line in `color`. Call it before the swapchain is first created; the
    /// outline is drawn in a subpass of `render_pass`. `None` on any platform
    /// but Linux, and where the surface cannot be blended: the window is a
    /// plain rectangle then.
    pub fn create(
        base: &VkBase,
        swapchain: &mut Swapchain,
        render_pass: vk::RenderPass,
        color: RGBA,
    ) -> Option<Self> {
        if !cfg!(target_os = "linux") {
            return None;
        }
        let premultiplied = vk::CompositeAlphaFlagsKHR::PreMultiplied;
        if !swapchain
            .capabilities
            .supported_composite_alpha
            .contains(premultiplied)
        {
            return None;
        }
        swapchain.composite_alpha = premultiplied;

        let range = vk::PushConstantRange {
            stage_flags: STAGES,
            offset: 0,
            size: size_of::<Push>() as u32,
        };
        let layout = base
            .device
            .create_pipeline_layout(
                &vk::PipelineLayoutCreateInfo {
                    push_constant_range_count: 1,
                    push_constant_ranges: &range,
                    ..Default::default()
                },
                None,
            )
            .unwrap();

        let module = create_shader_modul(base, include_bytes!("../../spv/window/outline.spv"));
        let border = create_pipeline(
            base,
            render_pass,
            layout,
            module,
            c"fsborder",
            // The alpha is left to the mask.
            [
                vk::BlendFactor::SrcAlpha,
                vk::BlendFactor::OneMinusSrcAlpha,
                vk::BlendFactor::Zero,
                vk::BlendFactor::One,
            ],
        );
        let mask = create_pipeline(
            base,
            render_pass,
            layout,
            module,
            c"fsmask",
            [
                vk::BlendFactor::Zero,
                vk::BlendFactor::SrcAlpha,
                vk::BlendFactor::One,
                vk::BlendFactor::Zero,
            ],
        );
        base.device.destroy_shader_module(module, None);

        Some(Self {
            layout,
            border,
            mask,
            color,
        })
    }

    /// Finishes a frame of `size` physical pixels, inside the render pass.
    /// `framed` is false for a window that fills the screen (maximized or
    /// fullscreen), which has square corners and no line; its alpha still has
    /// to be made whole.
    pub fn draw(&self, cmd: vk::CommandBuffer, size: vk::Extent2D, scale: f32, framed: bool) {
        let color = self.color;
        let push = Push {
            color: [color.r, color.g, color.b, color.a].map(|c| c as f32 / 255.0),
            size: [size.width as f32, size.height as f32],
            radius: if framed { RADIUS * scale } else { 0.0 },
            thickness: (THICKNESS * scale).round().max(1.0),
        };
        let push = unsafe { as_bytes(slice::from_ref(&push)) };
        cmd.push_constants(self.layout, STAGES, 0, push);

        // The ui leaves its last clip behind.
        cmd.set_scissor(
            0,
            &[vk::Rect2D {
                offset: vk::Offset2D { x: 0, y: 0 },
                extent: size,
            }],
        );
        if framed {
            cmd.bind_pipeline(vk::PipelineBindPoint::Graphics, self.border);
            cmd.draw(3, 1, 0, 0);
        }
        cmd.bind_pipeline(vk::PipelineBindPoint::Graphics, self.mask);
        cmd.draw(3, 1, 0, 0);
    }

    pub fn destroy(&self, device: &vk::Device) {
        device.destroy_pipeline(self.border, None);
        device.destroy_pipeline(self.mask, None);
        device.destroy_pipeline_layout(self.layout, None);
    }
}

/// `blend` is the source and destination factor of the colour, then of the
/// alpha.
fn create_pipeline(
    base: &VkBase,
    render_pass: vk::RenderPass,
    layout: vk::PipelineLayout,
    module: vk::ShaderModule,
    fragment: &std::ffi::CStr,
    blend: [vk::BlendFactor; 4],
) -> vk::Pipeline {
    let stages = [
        vk::PipelineShaderStageCreateInfo {
            stage: vk::ShaderStageFlags::Vertex,
            module,
            name: c"vsmain".as_ptr(),
            ..Default::default()
        },
        vk::PipelineShaderStageCreateInfo {
            stage: vk::ShaderStageFlags::Fragment,
            module,
            name: fragment.as_ptr(),
            ..Default::default()
        },
    ];
    let vertex_input = vk::PipelineVertexInputStateCreateInfo::default();
    let input_assembly = vk::PipelineInputAssemblyStateCreateInfo {
        topology: vk::PrimitiveTopology::TriangleList,
        ..Default::default()
    };
    let viewport = vk::PipelineViewportStateCreateInfo {
        viewport_count: 1,
        scissor_count: 1,
        ..Default::default()
    };
    let rasterization = vk::PipelineRasterizationStateCreateInfo {
        polygon_mode: vk::PolygonMode::Fill,
        cull_mode: vk::CullModeFlags::None,
        line_width: 1.0,
        ..Default::default()
    };
    let multisample = vk::PipelineMultisampleStateCreateInfo {
        rasterization_samples: vk::SampleCountFlags::Type1,
        ..Default::default()
    };
    let attachment = vk::PipelineColorBlendAttachmentState {
        blend_enable: vk::TRUE,
        src_color_blend_factor: blend[0],
        dst_color_blend_factor: blend[1],
        color_blend_op: vk::BlendOp::Add,
        src_alpha_blend_factor: blend[2],
        dst_alpha_blend_factor: blend[3],
        alpha_blend_op: vk::BlendOp::Add,
        color_write_mask: vk::ColorComponentFlags::RGBA,
    };
    let color_blend = vk::PipelineColorBlendStateCreateInfo {
        attachment_count: 1,
        attachments: &attachment,
        ..Default::default()
    };
    let dynamic_states = [vk::DynamicState::Viewport, vk::DynamicState::Scissor];
    let dynamic = vk::PipelineDynamicStateCreateInfo {
        dynamic_state_count: dynamic_states.len() as u32,
        dynamic_states: dynamic_states.as_ptr(),
        ..Default::default()
    };

    let info = vk::GraphicsPipelineCreateInfo {
        stage_count: stages.len() as u32,
        stages: stages.as_ptr(),
        vertex_input_state: &vertex_input,
        input_assembly_state: &input_assembly,
        viewport_state: &viewport,
        rasterization_state: &rasterization,
        multisample_state: &multisample,
        color_blend_state: &color_blend,
        dynamic_state: &dynamic,
        layout,
        render_pass,
        base_pipeline_index: -1,
        ..Default::default()
    };
    let mut pipeline = vk::Pipeline::null();
    base.device
        .create_graphics_pipelines(
            vk::PipelineCache::null(),
            &[info],
            None,
            slice::from_mut(&mut pipeline),
        )
        .unwrap();
    pipeline
}
