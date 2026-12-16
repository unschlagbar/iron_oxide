use winit::event::MouseButton;

use super::{BuildContext, DrawInfo, UiElement};
use crate::{
    graphics::{Resources, formats::RGBA},
    primitives::Vec2,
    ui::{
        FontSize, QueuedEvent, Ui, UiEvent, UiRef,
        materials::{MSDFVertex, MatType, UiInstance},
        overlay::{IconStroke, draw_icon},
        popup::build_text,
        style::line_px,
        system::InputResult,
        text_layout::TextLayout,
        units::FlexAlign,
        widget::Widget,
    },
};

/// The accent bar under an active button, in logical pixels.
const ACTIVE_BAR: f32 = 2.0;
/// A line icon's half size against the theme's icon size.
const LINE_ICON: f32 = 0.45;

/// An icon: a glyph of the UI font, or lines. A tool button, a menu item and
/// a list row show one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ToolIcon {
    Glyph(char),
    Lines(&'static [IconStroke]),
}

/// A `ToolIcon` laid out and drawn.
pub(crate) struct IconView {
    glyph: TextLayout,
}

impl Default for IconView {
    fn default() -> Self {
        Self {
            glyph: TextLayout {
                font_size: FontSize::Icon,
                ..Default::default()
            },
        }
    }
}

impl IconView {
    pub fn build(&mut self, icon: ToolIcon, ctx: &mut BuildContext) {
        if let ToolIcon::Glyph(glyph) = icon {
            build_text(&mut self.glyph, glyph.encode_utf8(&mut [0; 4]), ctx);
        }
    }

    /// Lays it out while drawing, where no `BuildContext` is at hand.
    pub fn build_with(&mut self, icon: ToolIcon, info: &DrawInfo) {
        if let ToolIcon::Glyph(glyph) = icon {
            let size = FontSize::Icon.resolve(&info.theme.metrics);
            let space = Vec2::new(f32::MAX, f32::MAX);
            let mut bytes = [0; 4];
            let text = glyph.encode_utf8(&mut bytes);
            self.glyph
                .build_with(text, info.font, size, info.scale_factor, space);
        }
    }

    /// Draws `icon`, laid out last, around `center`.
    pub fn draw(
        &self,
        resources: &mut Resources,
        info: &DrawInfo,
        icon: ToolIcon,
        center: Vec2<f32>,
        color: RGBA,
    ) {
        if let ToolIcon::Lines(shape) = icon {
            let half = info.theme.metrics.icon_size * LINE_ICON * info.scale_factor;
            draw_icon(&mut resources.ui, info, shape, center, half, color);
            return;
        }
        // Centred on its ink: an icon's line box says nothing about where it sits.
        let Some(glyph) = self.glyph.glyphs.first() else {
            return;
        };
        let at = (center - glyph.pos - glyph.size * 0.5).round();
        let font = self.glyph.font(info.font);
        let mut batch = resources.ui.batch_data::<MSDFVertex>(font.material(), info);
        self.glyph.push_glyphs(&mut batch, font, at, |_| color);
    }
}

/// A square toolbar button showing an icon, the
/// theme's `tool_button` wide. It lights up on hover, shows the accent while
/// `active` (its tool runs), and is dimmed and does nothing while disabled.
/// A click reports `UiEvent::Release` with `message`, as `Button` does.
pub struct ToolButton {
    pub message: u16,
    icon: ToolIcon,
    view: IconView,
    active: bool,
    enabled: bool,
    hovered: bool,
    pressed: bool,
}

impl ToolButton {
    pub fn new(icon: ToolIcon, message: u16) -> Self {
        Self {
            message,
            icon,
            view: IconView::default(),
            active: false,
            enabled: true,
            hovered: false,
            pressed: false,
        }
    }

    /// Shows whether its tool runs and whether it can act, without reporting.
    pub fn set_state(ui: &mut Ui, mut element: UiRef, active: bool, enabled: bool) {
        let this = unsafe { element.as_mut() }.downcast_mut::<Self>();
        if (this.active, this.enabled) != (active, enabled) {
            this.active = active;
            this.enabled = enabled;
            if !enabled {
                this.pressed = false;
            }
            ui.color_changed();
        }
    }

    fn side(ctx: &BuildContext) -> f32 {
        (ctx.theme.metrics.tool_button * ctx.scale_factor).round()
    }
}

impl Widget for ToolButton {
    fn predict_size(&mut self, ctx: &mut BuildContext) {
        let side = Self::side(ctx);
        ctx.predict(Vec2::new(side, side));
    }

    fn build_size(&mut self, _: &mut [UiElement], ctx: &mut BuildContext) {
        self.view.build(self.icon, ctx);
        let side = Self::side(ctx);
        let size = Vec2::new(side, side);
        ctx.place(size, Vec2::zero());
        ctx.apply_size(size);
    }

    fn build_layout(&mut self, _: &mut [UiElement], ctx: &mut BuildContext) {
        let size = ctx.element_size;
        let pos = ctx.pos_child(FlexAlign::default(), size);
        ctx.place(size, Vec2::zero());
        ctx.apply_pos(pos);
    }

    fn draw_data(&mut self, element: UiRef, resources: &mut Resources, info: &mut DrawInfo) {
        let scale = info.scale_factor;
        let colors = &info.theme.colors;
        let lit = self.enabled && (self.hovered || self.pressed);
        let fill = match (self.active, lit) {
            (true, _) | (false, true) => colors.surface_hover,
            (false, false) => RGBA::ZERO,
        };
        let corner = (info.theme.metrics.corner * scale) as u16;
        if fill != RGBA::ZERO {
            resources.ui.add(
                MatType::Basic,
                UiInstance {
                    color: fill,
                    border_color: RGBA::ZERO,
                    border: [0; 4],
                    pos: element.pos.into_i16(),
                    size: element.size,
                    corner,
                },
                info,
            );
        }
        if self.active {
            let bar = line_px(ACTIVE_BAR, scale);
            let inset = (element.size.x as f32 * 0.25).round();
            let pos = element.pos + Vec2::new(inset, element.size.y as f32 - bar);
            resources.ui.add(
                MatType::Basic,
                UiInstance {
                    color: colors.accent,
                    border_color: RGBA::ZERO,
                    border: [0; 4],
                    pos: pos.into_i16(),
                    size: Vec2::new(element.size.x as f32 - inset * 2.0, bar).into_i16(),
                    corner: 0,
                },
                info,
            );
        }

        let color = match self.enabled {
            true => colors.text,
            false => colors.disabled,
        };
        let center = element.pos + element.size.into_f32() * 0.5;
        self.view.draw(resources, info, self.icon, center, color);
    }

    fn interaction(&mut self, element: UiRef, ui: &mut Ui, event: UiEvent) -> InputResult {
        let over = event != UiEvent::HoverEnd && element.is_in(ui.cursor_pos);
        if over != self.hovered {
            self.hovered = over;
            ui.color_changed();
        }
        match event {
            UiEvent::Press(MouseButton::Left) if self.enabled => {
                ui.selection.set_capture(element);
                self.pressed = true;
                ui.color_changed();
            }
            UiEvent::Release(MouseButton::Left) => {
                if std::mem::take(&mut self.pressed) {
                    ui.color_changed();
                    if over && self.enabled {
                        ui.push_event(QueuedEvent::new(element.as_ref(), event, self.message));
                    }
                }
            }
            UiEvent::CaptureLost => {
                self.pressed = false;
                ui.color_changed();
            }
            UiEvent::HoverEnd | UiEvent::Scroll(_) => return InputResult::None,
            _ => {}
        }
        InputResult::New
    }
}
