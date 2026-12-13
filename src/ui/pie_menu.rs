//! A pie menu: items around the point it opens at, chosen by the pointer's
//! direction from there.
//!
//! Held down, the key that opened it chooses the item the pointer points at
//! when it is released; tapped, the pie stays open and a click chooses.

use std::f32::consts::{PI, TAU};

use winit::{
    event::{ElementState, KeyEvent, MouseButton},
    keyboard::{Key, NamedKey},
};

use crate::{
    graphics::{Resources, formats::RGBA},
    primitives::Vec2,
    ui::{
        BuildContext, DrawInfo, FontSize, InputResult, Shadow, Ui, UiElement, UiEvent, UiRef,
        events::Recipient,
        materials::{MSDFVertex, MatType, UiInstance},
        menu::MenuEntry,
        overlay::{Stroke, arc},
        popup::build_text,
        style::line_px,
        text_layout::TextLayout,
        widget::Widget,
    },
};

/// Sizes in logical pixels.
const RADIUS: f32 = 84.0;
/// Within this distance of the centre the pointer points at nothing.
const DEAD_ZONE: f32 = 18.0;
const LABEL_PADDING: Vec2<f32> = Vec2 { x: 10.0, y: 5.0 };
/// Space kept between the labels and the window's edges.
const MARGIN: f32 = 8.0;
const SHADOW_OFFSET: i16 = 2;
const SHADOW_BLUR: u16 = 12;
/// The part of the ring that shows the pointer's direction, in radians.
const POINTER_ARC: f32 = PI / 4.0;

/// What a key does to the pie.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PieKey {
    Choose(usize),
    Close,
    Nothing,
}

pub(crate) struct PieMenu {
    /// Only items; a pie has no submenus or separators.
    entries: Vec<MenuEntry>,
    labels: Vec<TextLayout>,
    /// Where it was asked to open, and the centre it got there, kept so
    /// every label fits in the window; physical pixels.
    at: Vec2<f32>,
    center: Vec2<f32>,
    owner: Recipient,
    highlighted: Option<usize>,
    /// The first key release came: from then on only a click chooses.
    released: bool,
    pressed: bool,
}

impl PieMenu {
    pub fn new(entries: Vec<MenuEntry>, at: Vec2<f32>, owner: Recipient) -> Self {
        let entries: Vec<MenuEntry> = entries
            .into_iter()
            .filter(|entry| matches!(entry, MenuEntry::Item { .. }))
            .collect();
        Self {
            labels: entries
                .iter()
                .map(|_| TextLayout {
                    font_size: FontSize::Body,
                    ..Default::default()
                })
                .collect(),
            entries,
            at,
            center: at,
            owner,
            highlighted: None,
            released: false,
            pressed: false,
        }
    }

    /// The direction of entry `i` from the centre, y down: the first points
    /// left, the others follow clockwise.
    pub fn direction(&self, i: usize) -> Vec2<f32> {
        let angle = PI + TAU * i as f32 / self.entries.len() as f32;
        Vec2::new(angle.cos(), angle.sin())
    }

    /// The enabled entry whose direction is nearest the pointer's at
    /// `offset` from the centre; none within `dead_zone` of it.
    pub fn entry_toward(&self, offset: Vec2<f32>, dead_zone: f32) -> Option<usize> {
        let length = (offset.x * offset.x + offset.y * offset.y).sqrt();
        if length <= dead_zone {
            return None;
        }
        let toward = |i: usize| {
            let d = self.direction(i);
            (d.x * offset.x + d.y * offset.y) / length
        };
        (0..self.entries.len())
            .filter(|&i| enabled(&self.entries[i]))
            .max_by(|&a, &b| toward(a).total_cmp(&toward(b)))
    }

    /// Points the pie at the pointer at `offset` from its centre; returns
    /// whether the highlighted entry changed.
    pub fn point(&mut self, offset: Vec2<f32>, scale: f32) -> bool {
        let entry = self.entry_toward(offset, DEAD_ZONE * scale);
        let changed = entry != self.highlighted;
        self.highlighted = entry;
        changed
    }

    /// The first release of a key other than a modifier chooses what the
    /// pointer points at; without one the pie stays open for a click.
    pub fn key(&mut self, key: &Key, state: ElementState, repeat: bool) -> PieKey {
        match (state, key) {
            (ElementState::Pressed, Key::Named(NamedKey::Escape)) => PieKey::Close,
            (ElementState::Pressed, Key::Named(NamedKey::Enter)) if !repeat => {
                self.highlighted.map_or(PieKey::Nothing, PieKey::Choose)
            }
            (ElementState::Released, key) if !self.released && !is_modifier(key) => {
                self.released = true;
                self.highlighted.map_or(PieKey::Nothing, PieKey::Choose)
            }
            _ => PieKey::Nothing,
        }
    }

    /// The centre of entry `i`'s label and its size, around `center`: the
    /// label lies beyond its point on the circle, on its direction's side.
    fn label_box(&self, i: usize, center: Vec2<f32>, scale: f32) -> (Vec2<f32>, Vec2<f32>) {
        let size = self.labels[i].size + LABEL_PADDING * (2.0 * scale);
        let d = self.direction(i);
        let at = center + d * (RADIUS * scale);
        (at + Vec2::new(d.x * size.x, d.y * size.y) * 0.5, size)
    }

    fn choose(&mut self, element: UiRef, ui: &mut Ui, entry: usize) {
        let MenuEntry::Item { id, .. } = self.entries[entry] else {
            return;
        };
        ui.close_menus();
        self.owner.send(ui, &element, UiEvent::Menu(id));
    }
}

fn enabled(entry: &MenuEntry) -> bool {
    matches!(entry, MenuEntry::Item { enabled: true, .. })
}

fn is_modifier(key: &Key) -> bool {
    matches!(
        key,
        Key::Named(
            NamedKey::Shift | NamedKey::Control | NamedKey::Alt | NamedKey::Super | NamedKey::Meta
        )
    )
}

impl Widget for PieMenu {
    fn predict_size(&mut self, ctx: &mut BuildContext) {
        ctx.predict(ctx.available_space);
    }

    /// The whole window, so the pointer points anywhere and a press
    /// anywhere belongs to the pie.
    fn build_size(&mut self, _: &mut [UiElement], ctx: &mut BuildContext) {
        for (entry, label) in self.entries.iter().zip(&mut self.labels) {
            if let MenuEntry::Item { label: text, .. } = entry {
                build_text(label, text, ctx);
            }
        }
        ctx.apply_size(ctx.available_space);
    }

    fn build_layout(&mut self, _: &mut [UiElement], ctx: &mut BuildContext) {
        let scale = ctx.scale_factor;
        let window = ctx.element_size;
        let (mut min, mut max) = (Vec2::zero(), Vec2::zero());
        for i in 0..self.entries.len() {
            let (at, size) = self.label_box(i, Vec2::zero(), scale);
            min = Vec2::new(min.x.min(at.x - size.x * 0.5), min.y.min(at.y - size.y * 0.5));
            max = Vec2::new(max.x.max(at.x + size.x * 0.5), max.y.max(at.y + size.y * 0.5));
        }
        let margin = MARGIN * scale;
        let fit = |at: f32, low: f32, high: f32, room: f32| {
            let (from, to) = (margin - low, room - margin - high);
            if from > to { room * 0.5 } else { at.clamp(from, to) }
        };
        self.center = Vec2::new(
            fit(self.at.x, min.x, max.x, window.x),
            fit(self.at.y, min.y, max.y, window.y),
        )
        .round();
        ctx.apply_pos(ctx.child_start_pos);
    }

    fn draw_data(&mut self, _: UiRef, resources: &mut Resources, info: &mut DrawInfo) {
        let scale = info.scale_factor;
        let theme = info.theme;
        let colors = &theme.colors;
        let center = self.center;

        let ring = (DEAD_ZONE * scale).round();
        resources.ui.add(
            MatType::Basic,
            UiInstance {
                color: colors.surface,
                border_color: colors.border,
                border: [line_px(1.0, scale) as u8; 4],
                pos: (center - Vec2::new(ring, ring)).into_i16(),
                size: Vec2::new(ring * 2.0, ring * 2.0).into_i16(),
                corner: ring as u16,
            },
            info,
        );
        if let Some(i) = self.highlighted {
            let d = self.direction(i);
            let angle = d.y.atan2(d.x);
            let stroke = Stroke::solid(colors.accent, 3.0);
            arc(&mut resources.ui, info, center, ring, angle - POINTER_ARC * 0.5, POINTER_ARC, stroke);
        }

        let corner = (theme.metrics.corner * scale) as u16;
        let shadow = Shadow {
            offset: Vec2::new(0, SHADOW_OFFSET),
            blur: SHADOW_BLUR,
            color: colors.shadow,
        };
        let boxes: Vec<_> = (0..self.entries.len())
            .map(|i| {
                let (at, size) = self.label_box(i, center, scale);
                ((at - size * 0.5).round(), size.round())
            })
            .collect();
        for (i, &(pos, size)) in boxes.iter().enumerate() {
            let highlighted = self.highlighted == Some(i);
            resources.ui.add(
                MatType::Shadow,
                shadow.instance(pos.into_i16(), size.into_i16(), corner, scale),
                info,
            );
            resources.ui.add(
                MatType::Basic,
                UiInstance {
                    color: if highlighted { colors.surface_hover } else { colors.surface },
                    border_color: if highlighted { colors.accent } else { colors.border },
                    border: [line_px(1.0, scale) as u8; 4],
                    pos: pos.into_i16(),
                    size: size.into_i16(),
                    corner,
                },
                info,
            );
        }

        for ((entry, label), (pos, size)) in self.entries.iter().zip(&self.labels).zip(boxes) {
            let color: RGBA = if enabled(entry) { colors.text } else { colors.disabled };
            let font = label.font(info.font);
            let mut batch = resources.ui.batch_data::<MSDFVertex>(font.material(), info);
            let at = (pos + (size - label.size) * 0.5).round();
            label.push_glyphs(&mut batch, font, at, |_| color);
        }
    }

    fn interaction(&mut self, element: UiRef, ui: &mut Ui, event: UiEvent) -> InputResult {
        let offset = ui.cursor_pos.into_f32() - self.center;
        match event {
            UiEvent::Move => {
                if self.point(offset, ui.scale_factor) {
                    ui.color_changed();
                }
            }
            UiEvent::Press(MouseButton::Left) => self.pressed = true,
            UiEvent::Release(MouseButton::Left) if self.pressed => {
                self.pressed = false;
                self.point(offset, ui.scale_factor);
                match self.highlighted {
                    Some(entry) => self.choose(element, ui, entry),
                    None => ui.close_menus(),
                }
            }
            UiEvent::Press(MouseButton::Right) => ui.close_menus(),
            _ => {}
        }
        InputResult::New
    }

    fn key_event(&mut self, element: UiRef, ui: &mut Ui, event: &KeyEvent) -> InputResult {
        match self.key(&event.logical_key, event.state, event.repeat) {
            PieKey::Choose(entry) => self.choose(element, ui, entry),
            PieKey::Close => ui.close_menus(),
            PieKey::Nothing => {}
        }
        // An open pie takes every key, as a menu does.
        InputResult::New
    }
}
