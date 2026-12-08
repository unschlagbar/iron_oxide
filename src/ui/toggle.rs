use winit::{
    event::{ElementState, KeyEvent, MouseButton},
    keyboard::{Key, NamedKey},
};

use crate::ui::style::line_px;
use crate::{
    graphics::{Resources, formats::RGBA},
    primitives::Vec2,
    ui::{
        BuildContext, DrawInfo, InputResult, QueuedEvent, Ui, UiElement, UiEvent, UiRef, control,
        materials::{MSDFVertex, MatType, UiInstance},
        menu::check_mark,
        popup::build_text,
        text_layout::TextLayout,
        widget::{Focusable, Widget},
    },
};

/// Proportions of the theme's font size.
const BOX: f32 = 1.1;
const TRACK: Vec2<f32> = Vec2 { x: 2.15, y: 1.25 };
const KNOB_INSET: f32 = 0.23;
const GAP: f32 = 0.6;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToggleStyle {
    Checkbox,
    Switch,
}

/// A checkbox or a switch with its label. Clicking it or Space flips it and
/// reports `UiEvent::Toggle`.
pub struct Toggle {
    pub on: bool,
    pub style: ToggleStyle,
    pub label: String,
    pub message: u16,
    layout: TextLayout,
    hovered: bool,
    pressed: bool,
}

impl Toggle {
    pub fn checkbox(label: impl Into<String>, on: bool) -> Self {
        Self::new(label.into(), on, ToggleStyle::Checkbox)
    }

    pub fn switch(label: impl Into<String>, on: bool) -> Self {
        Self::new(label.into(), on, ToggleStyle::Switch)
    }

    fn new(label: String, on: bool, style: ToggleStyle) -> Self {
        Self {
            on,
            style,
            label,
            message: 0,
            layout: TextLayout::default(),
            hovered: false,
            pressed: false,
        }
    }

    /// Shows `on` without reporting it, for a change that came from elsewhere.
    pub fn set_on(ui: &mut Ui, mut element: UiRef, on: bool) {
        let this = unsafe { element.as_mut() }.downcast_mut::<Self>();
        if this.on != on {
            this.on = on;
            ui.color_changed();
        }
    }

    /// The width of the box or track and the gap after it, in font sizes.
    fn mark_width(&self) -> f32 {
        GAP + match self.style {
            ToggleStyle::Checkbox => BOX,
            ToggleStyle::Switch => TRACK.x,
        }
    }

    fn flip(&mut self, element: UiRef, ui: &mut Ui) {
        self.on = !self.on;
        ui.color_changed();
        ui.push_event(QueuedEvent::new(
            &element,
            UiEvent::Toggle(self.on),
            self.message,
        ));
    }

    fn natural_size(&self, ctx: &BuildContext) -> Vec2<f32> {
        let metrics = &ctx.theme.metrics;
        let width = self.mark_width() * metrics.font_size * ctx.scale_factor + self.layout.size.x;
        Vec2::new(width.ceil(), metrics.row_height * ctx.scale_factor)
    }
}

impl Widget for Toggle {
    fn predict_size(&mut self, ctx: &mut BuildContext) {
        build_text(&mut self.layout, &self.label, ctx);
        let size = self.natural_size(ctx);
        control::predict(ctx, crate::ui::UiUnit::Fit, size.x, size.y);
    }

    fn build_size(&mut self, _: &mut [UiElement], ctx: &mut BuildContext) {
        let size = self.natural_size(ctx);
        control::size(ctx, crate::ui::UiUnit::Fit, size.x, size.y);
    }

    fn build_layout(&mut self, _: &mut [UiElement], ctx: &mut BuildContext) {
        control::layout(ctx);
    }

    fn draw_data(&mut self, element: UiRef, resources: &mut Resources, info: &mut DrawInfo) {
        let theme = info.theme;
        let (colors, metrics) = (&theme.colors, &theme.metrics);
        // One font size, in physical pixels.
        let em = metrics.font_size * info.scale_factor;
        let pos = element.pos;
        let middle = pos.y + element.size.y as f32 * 0.5;
        match self.style {
            ToggleStyle::Checkbox => {
                let size = (BOX * em).round();
                let top = (middle - size * 0.5).round();
                let (fill, border) = match (self.on, self.hovered) {
                    (true, _) => (colors.accent, colors.accent),
                    (false, true) => (colors.surface_hover, colors.border_hover),
                    (false, false) => (colors.surface, colors.border),
                };
                resources.ui.add(
                    MatType::Basic,
                    UiInstance {
                        color: fill,
                        border_color: border,
                        border: [line_px(1.0, info.scale_factor) as u8; 4],
                        pos: Vec2::new(pos.x, top).into_i16(),
                        size: Vec2::new(size, size).into_i16(),
                        corner: (metrics.corner * info.scale_factor * 0.75) as u16,
                    },
                    info,
                );
                if self.on {
                    let center = Vec2::new(pos.x + size * 0.5, top + size * 0.5);
                    check_mark(
                        &mut resources.ui,
                        info,
                        center,
                        size * 0.25,
                        colors.on_accent,
                    );
                }
            }
            ToggleStyle::Switch => {
                let track = (TRACK * em).round();
                let top = (middle - track.y * 0.5).round();
                let fill = match (self.on, self.hovered) {
                    (true, _) => colors.accent,
                    (false, true) => colors.border_hover,
                    (false, false) => colors.track,
                };
                resources.ui.add(
                    MatType::Basic,
                    UiInstance {
                        color: fill,
                        border_color: RGBA::ZERO,
                        border: [0; 4],
                        pos: Vec2::new(pos.x, top).into_i16(),
                        size: track.into_i16(),
                        corner: (track.y * 0.5) as u16,
                    },
                    info,
                );
                let inset = (KNOB_INSET * em).round();
                let knob = track.y - inset * 2.0;
                let x = if self.on {
                    pos.x + track.x - inset - knob
                } else {
                    pos.x + inset
                };
                resources.ui.add(
                    MatType::Basic,
                    UiInstance {
                        color: colors.on_accent,
                        border_color: RGBA::ZERO,
                        border: [0; 4],
                        pos: Vec2::new(x, top + inset).into_i16(),
                        size: Vec2::new(knob, knob).into_i16(),
                        corner: (knob * 0.5) as u16,
                    },
                    info,
                );
            }
        }

        let font = self.layout.font(info.font);
        let mut batch = resources.ui.batch_data::<MSDFVertex>(font.material(), info);
        let text = Vec2::new(
            pos.x + self.mark_width() * em,
            (middle - self.layout.size.y * 0.5).round(),
        );
        let color = colors.text;
        self.layout.push_glyphs(&mut batch, font, text, |_| color);
    }

    fn interaction(&mut self, element: UiRef, ui: &mut Ui, event: UiEvent) -> InputResult {
        control::hover(&mut self.hovered, element, ui, event);
        match event {
            UiEvent::Press(MouseButton::Left) => {
                ui.selection.set_capture(element);
                self.pressed = true;
            }
            UiEvent::Release(MouseButton::Left) => {
                if std::mem::take(&mut self.pressed) && element.is_in(ui.cursor_pos) {
                    self.flip(element, ui);
                }
            }
            UiEvent::CaptureLost => self.pressed = false,
            UiEvent::HoverEnd | UiEvent::Scroll(_) => return InputResult::None,
            _ => {}
        }
        InputResult::New
    }

    fn key_event(&mut self, element: UiRef, ui: &mut Ui, event: &KeyEvent) -> InputResult {
        if event.logical_key != Key::Named(NamedKey::Space) {
            return InputResult::None;
        }
        if event.state == ElementState::Pressed && !event.repeat {
            self.flip(element, ui);
        }
        InputResult::New
    }

    fn focusable(&self) -> Focusable {
        Focusable::Ring
    }
}
