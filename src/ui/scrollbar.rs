//! A scroll area's bar along one axis: where its thumb is, how it is drawn,
//! and how far a wheel step moves.

use winit::event::MouseScrollDelta;

use crate::{
    graphics::{Resources, formats::RGBA},
    primitives::Vec2,
    ui::{
        DrawInfo,
        materials::{MatType, UiInstance},
    },
};

/// Logical pixels.
const LINE: f32 = 48.0;
const THUMB_MIN: f32 = 24.0;
/// The thumb's thickness, as a share of the scrollbar's strip.
const THUMB: f32 = 0.6;
const THUMB_HOVER: f32 = 0.8;

/// A scrollbar along one axis, in physical pixels along that axis.
pub(crate) struct Bar {
    pub track: f32,
    pub length: f32,
    pub thumb: f32,
    pub thumb_length: f32,
}

impl Bar {
    /// The bar of a view `length` long from `track`, over content `content`
    /// long that is scrolled by `scrolled`.
    pub fn new(track: f32, length: f32, content: f32, scrolled: f32, scale: f32) -> Self {
        let thumb_length = (length * length / content)
            .max(THUMB_MIN * scale)
            .min(length)
            .round();
        let progress = scrolled / (content - length);
        Self {
            track,
            length,
            thumb: (track + progress * (length - thumb_length)).round(),
            thumb_length,
        }
    }

    pub fn on_thumb(&self, at: f32) -> bool {
        at >= self.thumb && at < self.thumb + self.thumb_length
    }

    /// How far content `content` long, in a view of the bar's length, is
    /// scrolled when the thumb, taken `grab` from its start, is at `cursor`.
    pub fn scrolled_at(&self, cursor: f32, grab: f32, content: f32) -> f32 {
        let room = (self.length - self.thumb_length).max(1.0);
        let progress = ((cursor - grab - self.track) / room).clamp(0.0, 1.0);
        progress * (content - self.length)
    }

    /// Draws the thumb along `axis` in the strip that starts at `cross` on
    /// the other axis.
    pub fn draw(
        &self,
        axis: usize,
        cross: f32,
        active: bool,
        resources: &mut Resources,
        info: &DrawInfo,
    ) {
        let gutter = (info.theme.metrics.scrollbar * info.scale_factor).round();
        let thickness = (if active { THUMB_HOVER } else { THUMB } * gutter).round();
        let cross = cross + ((gutter - thickness) * 0.5).round();
        let (pos, size) = match axis {
            0 => (
                Vec2::new(self.thumb, cross),
                Vec2::new(self.thumb_length, thickness),
            ),
            _ => (
                Vec2::new(cross, self.thumb),
                Vec2::new(thickness, self.thumb_length),
            ),
        };
        let colors = &info.theme.colors;
        resources.ui.add(
            MatType::Basic,
            UiInstance {
                color: if active { colors.dim } else { colors.border_hover },
                border_color: RGBA::ZERO,
                border: [0; 4],
                pos: pos.into_i16(),
                size: size.into_i16(),
                corner: (thickness * 0.5) as u16,
            },
            info,
        );
    }
}

/// How far a wheel step scrolls, in physical pixels; positive moves the
/// content down or right.
pub(crate) fn wheel_pixels(delta: MouseScrollDelta, scale: f32) -> Vec2<f32> {
    let line = LINE * scale;
    match delta {
        MouseScrollDelta::LineDelta(x, y) => Vec2::new(x * line, y * line),
        MouseScrollDelta::PixelDelta(pos) => Vec2::new(pos.x as f32, pos.y as f32),
    }
}
