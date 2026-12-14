use std::f32::consts::TAU;

use pyronyx::vk::Rect2D;

use crate::{
    graphics::{DrawList, Resources, VkBase, formats::RGBA},
    primitives::Vec2,
    ui::{
        DrawInfo, FontSize, Layer, Ui,
        materials::{FillVertex, LineInstance, MSDFVertex, MatType, UiInstance},
        text_layout::TextLayout,
    },
};

/// How far an arc's chords may stray from the circle, in pixels.
const ARC_TOLERANCE: f32 = 0.25;
/// Half the width of an arrow head relative to its length.
const ARROW_SPREAD: f32 = 0.5;
/// How many times an overlay can be raised: its share of its layer's z.
const RAISES: i16 = 64;

/// Screen-space drawing the application rebuilds every frame, for content
/// anchored in its own space, such as labels on a 3D model. It fills
/// `Resources::overlay`, which is drawn above the ui's base layer and below
/// its popups, so moving that content never dirties the ui tree.
pub struct Overlay<'a> {
    resources: &'a mut Resources,
    info: DrawInfo<'a>,
}

impl Ui {
    /// Starts the frame's overlay, replacing the last one. Everything drawn
    /// through it is clipped to `clip`.
    pub fn overlay<'a>(&'a self, resources: &'a mut Resources, clip: Rect2D) -> Overlay<'a> {
        resources.overlay.clear();
        Overlay {
            resources,
            info: DrawInfo {
                clip: Some(clip),
                scale_factor: self.scale_factor,
                z_index: Layer::Overlay.root_z(),
                z_start: 0,
                z_end: i16::MAX,
                font: &self.font,
                theme: &self.theme,
                bg: RGBA::ZERO,
            },
        }
    }
}

impl Overlay<'_> {
    /// Draws what follows above everything drawn so far. Within one level,
    /// each kind of drawing (lines, text, panels) is one batch, drawn in the
    /// order the kinds first came.
    pub fn raise(&mut self) {
        let base = Layer::Overlay.root_z();
        self.info.z_index = (self.info.z_index + 1).min(base + RAISES);
    }

    /// A filled box `size` large around `center` with rounded corners and a
    /// border, in the theme's units: positions and sizes in physical pixels,
    /// `corner` and the border's width in logical ones.
    pub fn panel(&mut self, center: Vec2<f32>, size: Vec2<f32>, corner: f32, fill: RGBA, border: Stroke) {
        let scale = self.info.scale_factor;
        let min = center - size * 0.5;
        let width = if border.width > 0.0 { crate::ui::style::line_px(border.width, scale) as u8 } else { 0 };
        let panel = UiInstance {
            color: fill,
            border_color: border.color,
            border: [width; 4],
            pos: Vec2::new(min.x.round() as i16, min.y.round() as i16),
            size: Vec2::new(size.x.round() as i16, size.y.round() as i16),
            corner: (corner * scale) as u16,
        };
        if panel.shows() {
            self.resources.overlay.add(MatType::Basic, panel, &self.info);
        }
    }

    /// The size `text` takes as `label` draws it, in physical pixels; it
    /// is laid out once until it or the font size changes.
    pub fn measure(&mut self, label: &mut OverlayText, text: &str) -> Vec2<f32> {
        let font_size = label.layout.font_size.resolve(&self.info.theme.metrics);
        let scale = self.info.scale_factor;
        if label.text != text || label.layout.built_font_size != font_size * scale {
            label.text.clear();
            label.text.push_str(text);
            let unbounded = Vec2::new(f32::INFINITY, f32::INFINITY);
            label.layout.build_with(text, self.info.font, font_size, scale, unbounded);
        }
        label.layout.size
    }

    /// Draws `text` centred on `center`, in physical pixels. `label` keeps the
    /// layout between frames, so unchanged text is not laid out again.
    pub fn text(&mut self, label: &mut OverlayText, text: &str, center: Vec2<f32>) {
        self.measure(label, text);
        let font = label.layout.font(self.info.font);
        let mut batch = self
            .resources
            .overlay
            .batch_data::<MSDFVertex>(font.material(), &self.info);
        let color = label.color;
        label
            .layout
            .push_glyphs(&mut batch, font, center - label.layout.size * 0.5, |_| {
                color
            });
    }

    pub fn line(&mut self, a: Vec2<f32>, b: Vec2<f32>, stroke: Stroke) {
        self.segment(a, b, stroke, 0.0);
    }

    /// Connected segments; a dash pattern runs on across the corners.
    pub fn polyline(&mut self, points: &[Vec2<f32>], stroke: Stroke) {
        let mut phase = 0.0;
        for pair in points.windows(2) {
            phase = self.segment(pair[0], pair[1], stroke, phase);
        }
    }

    /// The arc around `center` from angle `start` over `sweep`, in radians
    /// with y down, so a positive sweep turns clockwise on screen.
    pub fn arc(&mut self, center: Vec2<f32>, radius: f32, start: f32, sweep: f32, stroke: Stroke) {
        arc(&mut self.resources.overlay, &self.info, center, radius, start, sweep, stroke);
    }

    /// Triangles over `points` (physical pixels) in one colour, each as three
    /// indices into them; not antialiased, so an outline belongs on top.
    pub fn fill(&mut self, points: &[Vec2<f32>], triangles: &[[u32; 3]], color: RGBA) {
        if color.a == 0 || triangles.is_empty() {
            return;
        }
        let vertices = points.iter().map(|&pos| FillVertex { pos, color });
        self.resources
            .overlay
            .batch_data::<FillVertex>(MatType::Fill, &self.info)
            .push_triangles(vertices, triangles);
    }

    /// `shape` around `center`, `half` physical pixels from its middle to its
    /// edge.
    pub fn icon(&mut self, shape: &[IconStroke], center: Vec2<f32>, half: f32, color: RGBA) {
        draw_icon(&mut self.resources.overlay, &self.info, shape, center, half, color);
    }

    /// A line from `from` with an open head at `to`, `head` long. The head is
    /// always solid, so it reads as one even on a dashed line.
    pub fn arrow(&mut self, from: Vec2<f32>, to: Vec2<f32>, head: f32, stroke: Stroke) {
        self.segment(from, to, stroke, 0.0);
        let d = to - from;
        let len = (d.x * d.x + d.y * d.y).sqrt();
        if len == 0.0 {
            return;
        }
        let back = d * (-head * self.info.scale_factor / len);
        let side = Vec2::new(-back.y, back.x) * ARROW_SPREAD;
        let solid = Stroke {
            dash: 0.0,
            ..stroke
        };
        self.segment(to, to + back + side, solid, 0.0);
        self.segment(to, to + back - side, solid, 0.0);
    }

    /// Returns the dash phase at `b`.
    fn segment(&mut self, a: Vec2<f32>, b: Vec2<f32>, stroke: Stroke, phase: f32) -> f32 {
        segment(&mut self.resources.overlay, &self.info, a, b, stroke, phase)
    }

    pub fn finish(self, base: &VkBase) {
        let resources = self.resources;
        resources.overlay.upload(base, &resources.materials);
    }
}

/// Draws the segment `a` to `b` into `list`, its dash pattern starting at
/// `phase`, and returns the phase at `b`. Positions are physical pixels.
pub(crate) fn segment(
    list: &mut DrawList,
    info: &DrawInfo,
    a: Vec2<f32>,
    b: Vec2<f32>,
    stroke: Stroke,
    phase: f32,
) -> f32 {
    let scale = info.scale_factor;
    list.add(
        MatType::Line,
        LineInstance {
            a,
            b,
            color: stroke.color,
            width: stroke.width * scale,
            dash: stroke.dash * scale,
            gap: stroke.gap * scale,
            phase,
        },
        info,
    );
    let d = b - a;
    phase + (d.x * d.x + d.y * d.y).sqrt()
}

/// The arc around `center` from angle `start` over `sweep` into `list`, as
/// [`Overlay::arc`] draws it.
pub(crate) fn arc(
    list: &mut DrawList,
    info: &DrawInfo,
    center: Vec2<f32>,
    radius: f32,
    start: f32,
    sweep: f32,
    stroke: Stroke,
) {
    // Segments short enough that the chord stays within a quarter pixel of
    // the circle.
    let step = 2.0 * (1.0 - ARC_TOLERANCE / radius.max(ARC_TOLERANCE)).acos();
    let count = ((sweep.abs() / step.max(0.01)).ceil() as usize).clamp(1, 512);
    let at = |i: usize| {
        let angle = start + sweep * i as f32 / count as f32;
        center + Vec2::new(angle.cos(), angle.sin()) * radius
    };
    let mut phase = 0.0;
    for i in 0..count {
        phase = segment(list, info, at(i), at(i + 1), stroke, phase);
    }
}

/// A part of an icon drawn in lines, in units of the icon's half size
/// around its middle, y down: an icon spans -1 to 1 on each axis.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum IconStroke {
    Line([f32; 2], [f32; 2]),
    /// A circle's outline.
    Ring { center: [f32; 2], radius: f32 },
    /// A filled circle.
    Dot { center: [f32; 2], radius: f32 },
    /// An arc from angle `start` over `sweep`, radians, clockwise on screen.
    Arc { center: [f32; 2], radius: f32, start: f32, sweep: f32 },
}

/// The width of an icon's lines, in logical pixels.
const ICON_LINE: f32 = 1.5;

/// `shape` around `center` into `list`, `half` physical pixels from its
/// middle to its edge.
pub(crate) fn draw_icon(
    list: &mut DrawList,
    info: &DrawInfo,
    shape: &[IconStroke],
    center: Vec2<f32>,
    half: f32,
    color: RGBA,
) {
    let at = |[x, y]: [f32; 2]| center + Vec2::new(x, y) * half;
    let stroke = Stroke::solid(color, ICON_LINE);
    for &part in shape {
        match part {
            IconStroke::Line(a, b) => {
                segment(list, info, at(a), at(b), stroke, 0.0);
            }
            IconStroke::Ring { center, radius } => {
                arc(list, info, at(center), radius * half, 0.0, TAU, stroke);
            }
            IconStroke::Dot { center, radius } => {
                // A ring as wide as the dot's radius, around half of it.
                let width = radius * half / info.scale_factor;
                arc(list, info, at(center), radius * half * 0.5, 0.0, TAU, Stroke::solid(color, width));
            }
            IconStroke::Arc { center, radius, start, sweep } => {
                arc(list, info, at(center), radius * half, start, sweep, stroke);
            }
        }
    }
}

/// How a line is drawn. Widths and dashes are in logical pixels.
#[derive(Clone, Copy, Debug)]
pub struct Stroke {
    pub color: RGBA,
    pub width: f32,
    /// Dash length; 0 draws the line solid.
    pub dash: f32,
    pub gap: f32,
}

impl Stroke {
    pub const fn solid(color: RGBA, width: f32) -> Self {
        Self {
            color,
            width,
            dash: 0.0,
            gap: 0.0,
        }
    }

    pub const fn dashed(color: RGBA, width: f32, dash: f32, gap: f32) -> Self {
        Self {
            color,
            width,
            dash,
            gap,
        }
    }
}

/// A label for [`Overlay::text`].
pub struct OverlayText {
    pub color: RGBA,
    pub layout: TextLayout,
    text: String,
}

impl OverlayText {
    pub fn new(font_size: FontSize, color: RGBA) -> Self {
        Self {
            color,
            layout: TextLayout {
                font_size,
                ..Default::default()
            },
            text: String::new(),
        }
    }
}
