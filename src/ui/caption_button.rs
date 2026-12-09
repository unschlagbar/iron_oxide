use winit::event::MouseButton;

use super::{BuildContext, DrawInfo, UiElement, UiUnit};
use crate::{
    graphics::{Resources, formats::RGBA},
    primitives::Vec2,
    ui::{
        QueuedEvent, Ui, UiEvent, UiRef,
        materials::{MatType, UiInstance},
        overlay::{Stroke, segment},
        system::InputResult,
        units::FlexAlign,
        widget::Widget,
    },
};

/// Half the size of a caption glyph, in logical pixels.
const GLYPH: f32 = 5.0;
/// How far the restore glyph's back square sits up and right of the front one.
const RESTORE_OFFSET: f32 = 2.0;

/// What a caption button does; the application carries it out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CaptionAction {
    Minimize,
    /// Maximizes, or restores a maximized window.
    Maximize,
    Close,
}

/// A button of a custom title bar (see `WindowCaption`): a line glyph on a
/// flat field that lights up on hover, the close button in the accent.
/// A click reports `UiEvent::Release` with `message`, as `Button` does.
#[derive(Debug)]
pub struct CaptionButton {
    pub action: CaptionAction,
    pub width: UiUnit,
    pub height: UiUnit,
    pub message: u16,
    /// Draws the maximize button as restore.
    maximized: bool,
    hovered: bool,
    pressed: bool,
}

impl CaptionButton {
    pub fn new(action: CaptionAction, width: UiUnit, height: UiUnit, message: u16) -> Self {
        Self {
            action,
            width,
            height,
            message,
            maximized: false,
            hovered: false,
            pressed: false,
        }
    }

    /// Shows whether the window is maximized, without reporting anything.
    pub fn set_maximized(ui: &mut Ui, mut element: UiRef, maximized: bool) {
        let this = unsafe { element.as_mut() }.downcast_mut::<Self>();
        if this.maximized != maximized {
            this.maximized = maximized;
            ui.color_changed();
        }
    }
}

impl Widget for CaptionButton {
    fn build_layout(&mut self, _: &mut [UiElement], context: &mut BuildContext) {
        let size = context.element_size;
        let pos = context.pos_child(FlexAlign::default(), size);
        context.place(size, Vec2::zero());
        context.apply_pos(pos);
    }

    fn build_size(&mut self, _: &mut [UiElement], context: &mut BuildContext) {
        let size = Vec2::new(
            self.width.size_x(context, 0.0),
            self.height.size_y(context, 0.0),
        );
        context.place(size, Vec2::zero());
        context.apply_size(size);
    }

    fn predict_size(&mut self, context: &mut BuildContext) {
        let size = Vec2::new(
            self.width.pre_size_x(context),
            self.height.pre_size_y(context),
        );
        context.predict(size);
    }

    fn draw_data(&mut self, element: UiRef, resources: &mut Resources, info: &mut DrawInfo) {
        let colors = &info.theme.colors;
        let lit = self.hovered || self.pressed;
        let (fill, glyph) = match (lit, self.action) {
            (true, CaptionAction::Close) => (colors.accent, colors.on_accent),
            (true, _) => (colors.surface_hover, colors.text),
            (false, _) => (RGBA::ZERO, colors.dim),
        };
        if fill != RGBA::ZERO {
            resources.ui.add(
                MatType::Basic,
                UiInstance {
                    color: fill,
                    border_color: fill,
                    border: [0; 4],
                    pos: element.pos.into_i16(),
                    size: element.size,
                    corner: 0,
                },
                info,
            );
        }

        let scale = info.scale_factor;
        let size = element.size.into_f32();
        // On pixel centres, so a 1 px line covers one row of pixels.
        let center = (element.pos + size * 0.5).floor() + Vec2::new(0.5, 0.5);
        let r = (GLYPH * scale).round();
        let stroke = Stroke::solid(glyph, 1.0);
        let list = &mut resources.ui;
        let mut line = |a: Vec2<f32>, b: Vec2<f32>| {
            segment(list, info, center + a, center + b, stroke, 0.0);
        };
        match (self.action, self.maximized) {
            (CaptionAction::Minimize, _) => line(Vec2::new(-r, 0.0), Vec2::new(r, 0.0)),
            (CaptionAction::Maximize, false) => square(&mut line, Vec2::zero(), r),
            (CaptionAction::Maximize, true) => {
                let o = (RESTORE_OFFSET * scale).round();
                let front = r - o * 0.5;
                square(&mut line, Vec2::new(-o * 0.5, o * 0.5), front);
                // The back square, where the front one does not cover it.
                let (left, top) = (-front + o * 0.5, -front - o * 0.5);
                let (right, bottom) = (front + o * 0.5, front - o * 0.5);
                line(Vec2::new(left, top + o), Vec2::new(left, top));
                line(Vec2::new(left, top), Vec2::new(right, top));
                line(Vec2::new(right, top), Vec2::new(right, bottom));
                line(Vec2::new(right, bottom), Vec2::new(right - o, bottom));
            }
            (CaptionAction::Close, _) => {
                line(Vec2::new(-r, -r), Vec2::new(r, r));
                line(Vec2::new(r, -r), Vec2::new(-r, r));
            }
        }
    }

    fn interaction(&mut self, element: UiRef, ui: &mut Ui, event: UiEvent) -> InputResult {
        let over = event != UiEvent::HoverEnd && element.is_in(ui.cursor_pos);
        if over != self.hovered {
            self.hovered = over;
            ui.color_changed();
        }
        match event {
            UiEvent::Press(MouseButton::Left) => {
                ui.selection.set_capture(element);
                self.pressed = true;
                ui.color_changed();
            }
            UiEvent::Release(MouseButton::Left) => {
                if std::mem::take(&mut self.pressed) {
                    ui.color_changed();
                    if over {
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

/// The outline of the square of half size `r` around `center`.
fn square(line: &mut impl FnMut(Vec2<f32>, Vec2<f32>), center: Vec2<f32>, r: f32) {
    let corners = [
        Vec2::new(-r, -r),
        Vec2::new(r, -r),
        Vec2::new(r, r),
        Vec2::new(-r, r),
    ];
    for i in 0..4 {
        line(center + corners[i], center + corners[(i + 1) % 4]);
    }
}
