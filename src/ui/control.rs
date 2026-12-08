//! What the small controls share: the layout of a leaf that is a fixed
//! height and as wide as asked, or as its content with `Fit`, and the hover.

use winit::window::CursorIcon;

use crate::{
    primitives::Vec2,
    ui::{BuildContext, DrawInfo, Ui, UiEvent, UiRef, UiUnit, units::FlexAlign},
};

/// Half the size of a chevron or check mark, in font sizes.
const MARK: f32 = 0.27;

/// Half the size of a chevron or check mark, in physical pixels: it grows
/// with the theme's text.
pub(crate) fn mark_size(info: &DrawInfo) -> f32 {
    MARK * info.theme.metrics.font_size * info.scale_factor
}

pub(crate) fn predict(ctx: &mut BuildContext, width: UiUnit, natural: f32, height: f32) {
    let width = match width {
        UiUnit::Fit => natural,
        unit => unit.pre_size_x(ctx),
    };
    ctx.predict(Vec2::new(width, height));
}

pub(crate) fn size(ctx: &mut BuildContext, width: UiUnit, natural: f32, height: f32) {
    let width = match width {
        UiUnit::Fit => natural,
        unit => unit.size_x(ctx, 0.0),
    };
    let size = Vec2::new(width, height);
    ctx.place(size, Vec2::zero());
    ctx.apply_size(size);
}

pub(crate) fn layout(ctx: &mut BuildContext) {
    let size = ctx.element_size;
    let pos = ctx.pos_child(FlexAlign::default(), size);
    ctx.place(size, Vec2::zero());
    ctx.apply_pos(pos);
}

/// Tracks whether the pointer is over the control and shows the hand on it.
/// Returns whether the hover changed.
pub(crate) fn hover(hovered: &mut bool, element: UiRef, ui: &mut Ui, event: UiEvent) -> bool {
    let over = match event {
        UiEvent::HoverEnd => false,
        _ => element.is_in(ui.cursor_pos),
    };
    if over {
        ui.cursor_icon = CursorIcon::Pointer;
    }
    let changed = over != *hovered;
    *hovered = over;
    if changed {
        ui.color_changed();
    }
    changed
}
