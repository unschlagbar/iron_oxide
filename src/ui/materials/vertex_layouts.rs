use pyronyx::vk::{self, Format, VertexInputAttributeDescription, VertexInputBindingDescription};
use std::mem::offset_of;

use crate::{
    graphics::{Bounds, Footprint, VertexDescription, formats::RGBA},
    primitives::Vec2,
};

#[repr(align(4))]
#[derive(Debug, Default, Clone, Copy)]
pub struct UiInstance {
    pub color: RGBA,
    pub border_color: RGBA,
    pub border: [u8; 4],
    pub pos: Vec2<i16>,
    pub size: Vec2<i16>,
    pub corner: u16,
}

impl UiInstance {
    /// False for a pure layout box: no fill and no visible border.
    pub const fn shows(&self) -> bool {
        self.color.a != 0 || (self.border_color.a != 0 && u32::from_ne_bytes(self.border) != 0)
    }
}

impl VertexDescription for UiInstance {
    const GET_BINDING_DESCRIPTION: &[VertexInputBindingDescription] =
        &[VertexInputBindingDescription {
            binding: 0,
            stride: size_of::<Self>() as _,
            input_rate: vk::VertexInputRate::Instance,
        }];

    const GET_ATTRIBUTE_DESCRIPTIONS: &[VertexInputAttributeDescription] = &[
        VertexInputAttributeDescription {
            binding: 0,
            location: 0,
            format: Format::R8G8B8A8Unorm,
            offset: offset_of!(Self, color) as u32,
        },
        VertexInputAttributeDescription {
            binding: 0,
            location: 1,
            format: Format::R8G8B8A8Unorm,
            offset: offset_of!(Self, border_color) as u32,
        },
        VertexInputAttributeDescription {
            binding: 0,
            location: 2,
            format: Format::R8G8B8A8Uint,
            offset: offset_of!(Self, border) as u32,
        },
        VertexInputAttributeDescription {
            binding: 0,
            location: 3,
            format: Format::R16Sint,
            offset: offset_of!(Self, pos.x) as u32,
        },
        VertexInputAttributeDescription {
            binding: 0,
            location: 4,
            format: Format::R16Sint,
            offset: offset_of!(Self, pos.y) as u32,
        },
        VertexInputAttributeDescription {
            binding: 0,
            location: 5,
            format: Format::R16Sint,
            offset: offset_of!(Self, size.x) as u32,
        },
        VertexInputAttributeDescription {
            binding: 0,
            location: 6,
            format: Format::R16Sint,
            offset: offset_of!(Self, size.y) as u32,
        },
        VertexInputAttributeDescription {
            binding: 0,
            location: 7,
            format: Format::R16Uint,
            offset: offset_of!(Self, corner) as u32,
        },
    ];

    fn is_visible(&self) -> bool {
        self.color.a != 0 || (self.border != [0; 4] && self.border_color.a != 0)
    }
}

impl Footprint for UiInstance {
    fn footprint(&self) -> Bounds {
        Bounds::of_box(self.pos, self.size)
    }
}

#[repr(align(4))]
#[derive(Debug, Clone, Copy)]
pub struct AtlasInstance {
    pub pos: Vec2<f32>,
    pub size: Vec2<f32>,
    pub color: RGBA,
    pub uv_start: Vec2<u16>,
    pub uv_size: Vec2<u16>,
}

impl VertexDescription for AtlasInstance {
    const GET_BINDING_DESCRIPTION: &[VertexInputBindingDescription] =
        &[VertexInputBindingDescription {
            binding: 0,
            stride: size_of::<Self>() as _,
            input_rate: vk::VertexInputRate::Instance,
        }];

    const GET_ATTRIBUTE_DESCRIPTIONS: &[VertexInputAttributeDescription] = &[
        VertexInputAttributeDescription {
            binding: 0,
            location: 0,
            format: Format::R8G8B8A8Unorm,
            offset: offset_of!(Self, color) as u32,
        },
        VertexInputAttributeDescription {
            binding: 0,
            location: 1,
            format: Format::R32G32Sfloat,
            offset: offset_of!(Self, pos) as u32,
        },
        VertexInputAttributeDescription {
            binding: 0,
            location: 2,
            format: Format::R32G32Sfloat,
            offset: offset_of!(Self, size) as u32,
        },
        VertexInputAttributeDescription {
            binding: 0,
            location: 3,
            format: Format::R32Uint,
            offset: offset_of!(Self, uv_start) as u32,
        },
        VertexInputAttributeDescription {
            binding: 0,
            location: 4,
            format: Format::R32Uint,
            offset: offset_of!(Self, uv_size) as u32,
        },
    ];
}

impl Footprint for AtlasInstance {
    fn footprint(&self) -> Bounds {
        Bounds::new(self.pos, self.pos + self.size)
    }
}

/// A corner of a filled overlay triangle, in physical pixels.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FillVertex {
    pub pos: Vec2<f32>,
    pub color: RGBA,
}

impl VertexDescription for FillVertex {
    const GET_BINDING_DESCRIPTION: &[VertexInputBindingDescription] =
        &[VertexInputBindingDescription {
            binding: 0,
            stride: size_of::<Self>() as _,
            input_rate: vk::VertexInputRate::Vertex,
        }];

    const GET_ATTRIBUTE_DESCRIPTIONS: &[VertexInputAttributeDescription] = &[
        VertexInputAttributeDescription {
            binding: 0,
            location: 0,
            format: Format::R32G32Sfloat,
            offset: offset_of!(Self, pos) as u32,
        },
        VertexInputAttributeDescription {
            binding: 0,
            location: 1,
            format: Format::R8G8B8A8Unorm,
            offset: offset_of!(Self, color) as u32,
        },
    ];
}

impl Footprint for FillVertex {
    fn footprint(&self) -> Bounds {
        Bounds::point(self.pos)
    }
}

#[repr(align(4))]
#[derive(Debug, Clone, Copy)]
pub struct MSDFVertex {
    pub pos: Vec2<f32>,
    pub color: RGBA,
    pub uv_pos: Vec2<f32>,
    pub px_range: f32,
}

impl VertexDescription for MSDFVertex {
    const GET_BINDING_DESCRIPTION: &[VertexInputBindingDescription] =
        &[VertexInputBindingDescription {
            binding: 0,
            stride: size_of::<Self>() as _,
            input_rate: vk::VertexInputRate::Vertex,
        }];

    const GET_ATTRIBUTE_DESCRIPTIONS: &[VertexInputAttributeDescription] = &[
        VertexInputAttributeDescription {
            binding: 0,
            location: 0,
            format: Format::R32G32Sfloat,
            offset: offset_of!(Self, pos) as u32,
        },
        VertexInputAttributeDescription {
            binding: 0,
            location: 1,
            format: Format::R8G8B8A8Unorm,
            offset: offset_of!(Self, color) as u32,
        },
        VertexInputAttributeDescription {
            binding: 0,
            location: 2,
            format: Format::R32G32Sfloat,
            offset: offset_of!(Self, uv_pos) as u32,
        },
        VertexInputAttributeDescription {
            binding: 0,
            location: 3,
            format: Format::R32Sfloat,
            offset: offset_of!(Self, px_range) as u32,
        },
    ];
}

impl Footprint for MSDFVertex {
    fn footprint(&self) -> Bounds {
        Bounds::point(self.pos)
    }
}

#[repr(align(4))]
#[derive(Debug, Clone, Copy)]
pub struct ShadowInstance {
    pub pos: Vec2<i16>,
    pub size: Vec2<i16>,
    pub blur: u16,
    pub corner: u16,
    pub color: RGBA,
}

impl VertexDescription for ShadowInstance {
    const GET_BINDING_DESCRIPTION: &[VertexInputBindingDescription] =
        &[VertexInputBindingDescription {
            binding: 0,
            stride: size_of::<Self>() as _,
            input_rate: vk::VertexInputRate::Instance,
        }];

    const GET_ATTRIBUTE_DESCRIPTIONS: &[VertexInputAttributeDescription] = &[
        VertexInputAttributeDescription {
            binding: 0,
            location: 0,
            format: Format::R8G8B8A8Unorm,
            offset: offset_of!(Self, color) as u32,
        },
        VertexInputAttributeDescription {
            binding: 0,
            location: 1,
            format: Format::R16Sint,
            offset: offset_of!(Self, pos.x) as u32,
        },
        VertexInputAttributeDescription {
            binding: 0,
            location: 2,
            format: Format::R16Sint,
            offset: offset_of!(Self, pos.y) as u32,
        },
        VertexInputAttributeDescription {
            binding: 0,
            location: 3,
            format: Format::R16Sint,
            offset: offset_of!(Self, size.x) as u32,
        },
        VertexInputAttributeDescription {
            binding: 0,
            location: 4,
            format: Format::R16Sint,
            offset: offset_of!(Self, size.y) as u32,
        },
        VertexInputAttributeDescription {
            binding: 0,
            location: 5,
            format: Format::R16Uint,
            offset: offset_of!(Self, blur) as u32,
        },
        VertexInputAttributeDescription {
            binding: 0,
            location: 6,
            format: Format::R16Uint,
            offset: offset_of!(Self, corner) as u32,
        },
    ];
}

impl Footprint for ShadowInstance {
    fn footprint(&self) -> Bounds {
        Bounds::of_box(self.pos, self.size).grown(self.blur as f32)
    }
}

/// One segment for `MatType::Line`, in physical pixels.
#[repr(C)]
#[derive(Debug, Default, Clone, Copy)]
pub struct LineInstance {
    pub a: Vec2<f32>,
    pub b: Vec2<f32>,
    pub color: RGBA,
    pub width: f32,
    /// Dash length; 0 draws the line solid.
    pub dash: f32,
    pub gap: f32,
    /// How far into the dash pattern `a` lies, so a pattern continues over
    /// the segments of a polyline.
    pub phase: f32,
}

impl VertexDescription for LineInstance {
    const GET_BINDING_DESCRIPTION: &[VertexInputBindingDescription] =
        &[VertexInputBindingDescription {
            binding: 0,
            stride: size_of::<Self>() as _,
            input_rate: vk::VertexInputRate::Instance,
        }];

    const GET_ATTRIBUTE_DESCRIPTIONS: &[VertexInputAttributeDescription] = &[
        VertexInputAttributeDescription {
            binding: 0,
            location: 0,
            format: Format::R32G32Sfloat,
            offset: offset_of!(Self, a) as u32,
        },
        VertexInputAttributeDescription {
            binding: 0,
            location: 1,
            format: Format::R32G32Sfloat,
            offset: offset_of!(Self, b) as u32,
        },
        VertexInputAttributeDescription {
            binding: 0,
            location: 2,
            format: Format::R8G8B8A8Unorm,
            offset: offset_of!(Self, color) as u32,
        },
        VertexInputAttributeDescription {
            binding: 0,
            location: 3,
            format: Format::R32Sfloat,
            offset: offset_of!(Self, width) as u32,
        },
        VertexInputAttributeDescription {
            binding: 0,
            location: 4,
            format: Format::R32G32B32Sfloat,
            offset: offset_of!(Self, dash) as u32,
        },
    ];

    fn is_visible(&self) -> bool {
        self.color.a != 0 && self.width > 0.0
    }
}

/// The line shader's antialiased fringe past the half width.
const LINE_FRINGE: f32 = 1.0;

impl Footprint for LineInstance {
    fn footprint(&self) -> Bounds {
        Bounds::point(self.a)
            .union(Bounds::point(self.b))
            .grown(self.width * 0.5 + LINE_FRINGE)
    }
}
