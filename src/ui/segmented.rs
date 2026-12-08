use winit::{
    event::{ElementState, KeyEvent, MouseButton},
    keyboard::{Key, NamedKey},
    window::CursorIcon,
};

use crate::ui::style::line_px;
use crate::{
    graphics::{Resources, formats::RGBA},
    primitives::Vec2,
    ui::{
        BuildContext, DrawInfo, InputResult, QueuedEvent, Ui, UiElement, UiEvent, UiRef, UiUnit,
        control,
        materials::{MSDFVertex, MatType, UiInstance},
        popup::build_text,
        text_layout::TextLayout,
        widget::{Focusable, Widget},
    },
};

/// Sizes in logical pixels.
const PADDING: f32 = 12.0;
/// The selected segment sits this far inside the frame.
const INSET: f32 = 2.0;

/// One of a few options, side by side; the segments share the width equally.
/// Clicking one, or Left and Right while focused, reports `UiEvent::Choice`.
pub struct Segmented {
    pub options: Vec<String>,
    pub selected: usize,
    pub width: UiUnit,
    pub message: u16,
    labels: Vec<TextLayout>,
    hovered: Option<usize>,
}

impl Segmented {
    pub fn new(options: &[&str], selected: usize) -> Self {
        Self {
            options: options.iter().map(|o| o.to_string()).collect(),
            selected,
            width: UiUnit::Fit,
            message: 0,
            labels: options.iter().map(|_| TextLayout::default()).collect(),
            hovered: None,
        }
    }

    /// Shows `selected` without reporting it.
    pub fn set_selected(ui: &mut Ui, mut element: UiRef, selected: usize) {
        let this = unsafe { element.as_mut() }.downcast_mut::<Self>();
        if this.selected != selected {
            this.selected = selected;
            ui.color_changed();
        }
    }

    fn natural_width(&self, scale: f32) -> f32 {
        let widest = self.labels.iter().map(|l| l.size.x).fold(0.0, f32::max);
        ((widest + PADDING * 2.0 * scale) * self.labels.len() as f32).ceil()
    }

    fn segment_at(&self, element: UiRef, at: Vec2<i16>) -> Option<usize> {
        if !element.is_in(at) || self.options.is_empty() {
            return None;
        }
        let width = element.size.x as f32 / self.options.len() as f32;
        let i = ((at.x as f32 - element.pos.x) / width) as usize;
        Some(i.min(self.options.len() - 1))
    }

    fn choose(&mut self, element: UiRef, ui: &mut Ui, i: usize) {
        if i == self.selected {
            return;
        }
        self.selected = i;
        ui.color_changed();
        ui.push_event(QueuedEvent::new(&element, UiEvent::Choice(i), self.message));
    }
}

impl Widget for Segmented {
    fn predict_size(&mut self, ctx: &mut BuildContext) {
        for (label, text) in self.labels.iter_mut().zip(&self.options) {
            build_text(label, text, ctx);
        }
        let natural = self.natural_width(ctx.scale_factor);
        let height = ctx.theme.metrics.control_height * ctx.scale_factor;
        control::predict(ctx, self.width, natural, height);
    }

    fn build_size(&mut self, _: &mut [UiElement], ctx: &mut BuildContext) {
        let natural = self.natural_width(ctx.scale_factor);
        let height = ctx.theme.metrics.control_height * ctx.scale_factor;
        control::size(ctx, self.width, natural, height);
    }

    fn build_layout(&mut self, _: &mut [UiElement], ctx: &mut BuildContext) {
        control::layout(ctx);
    }

    fn draw_data(&mut self, element: UiRef, resources: &mut Resources, info: &mut DrawInfo) {
        let scale = info.scale_factor;
        let theme = info.theme;
        let (colors, corner) = (&theme.colors, theme.metrics.corner);
        let pos = element.pos;
        let size = element.size.into_f32();
        resources.ui.add(
            MatType::Basic,
            UiInstance {
                color: colors.surface,
                border_color: colors.border,
                border: [line_px(1.0, scale) as u8; 4],
                pos: pos.into_i16(),
                size: element.size,
                corner: (corner * scale) as u16,
            },
            info,
        );
        let count = self.options.len().max(1) as f32;
        let segment = size.x / count;
        let inset = (INSET * scale).round();
        for i in 0..self.options.len() {
            let fill = if i == self.selected {
                colors.accent
            } else if self.hovered == Some(i) {
                colors.surface_hover
            } else {
                continue;
            };
            let left = (pos.x + segment * i as f32).round();
            let right = (pos.x + segment * (i + 1) as f32).round();
            resources.ui.add(
                MatType::Basic,
                UiInstance {
                    color: fill,
                    border_color: RGBA::ZERO,
                    border: [0; 4],
                    pos: Vec2::new(left + inset, pos.y + inset).into_i16(),
                    size: Vec2::new(right - left - inset * 2.0, size.y - inset * 2.0).into_i16(),
                    corner: ((corner - INSET * 0.5) * scale) as u16,
                },
                info,
            );
        }

        let font = info.font;
        let mut batch = resources.ui.batch_data::<MSDFVertex>(font.material(), info);
        for (i, label) in self.labels.iter().enumerate() {
            let center = pos.x + segment * (i as f32 + 0.5);
            let at = Vec2::new(
                (center - label.size.x * 0.5).round(),
                (pos.y + (size.y - label.size.y) * 0.5).round(),
            );
            label.push_glyphs(&mut batch, label.font(font), at, |_| colors.text);
        }
    }

    fn interaction(&mut self, element: UiRef, ui: &mut Ui, event: UiEvent) -> InputResult {
        let hovered = match event {
            UiEvent::HoverEnd => None,
            _ => self.segment_at(element, ui.cursor_pos),
        };
        if hovered != self.hovered {
            self.hovered = hovered;
            ui.color_changed();
        }
        if hovered.is_some() {
            ui.cursor_icon = CursorIcon::Pointer;
        }
        match event {
            UiEvent::Press(MouseButton::Left) => {
                if let Some(i) = hovered {
                    self.choose(element, ui, i);
                }
                InputResult::New
            }
            UiEvent::HoverEnd | UiEvent::Scroll(_) => InputResult::None,
            _ => InputResult::New,
        }
    }

    fn key_event(&mut self, element: UiRef, ui: &mut Ui, event: &KeyEvent) -> InputResult {
        let step = match event.logical_key {
            Key::Named(NamedKey::ArrowLeft) => -1,
            Key::Named(NamedKey::ArrowRight) => 1,
            _ => return InputResult::None,
        };
        if event.state == ElementState::Pressed {
            let i = self.selected.saturating_add_signed(step);
            if i < self.options.len() {
                self.choose(element, ui, i);
            }
        }
        InputResult::New
    }

    fn focusable(&self) -> Focusable {
        Focusable::Ring
    }
}
