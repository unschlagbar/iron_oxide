//! What the dialogs that search a list share: a panel of a title, a field,
//! a list filtered by what is typed and a line of keys, over a scrim that
//! takes the pointer everywhere in the window. The file dialog and the
//! command search are built on it.

use winit::keyboard::{Key, NamedKey};

use crate::{
    graphics::{Resources, formats::RGBA},
    primitives::Vec2,
    ui::{
        BuildContext, Container, DrawInfo, ElementBuilder, FlexAxis, ListView, Shadow, Text,
        TextInput, TextInputContext, Theme, Ui, UiElement, UiRect, UiRef, UiUnit,
        materials::{MatType, UiInstance},
        units::FlexAlign,
    },
};

/// The panel's margin to the window, its padding and the gaps between its
/// parts, in logical pixels.
const MARGIN: f32 = 24.0;
const PADDING: f32 = 14.0;
const GAP: f32 = 10.0;
const SHADOW_OFFSET: i16 = 4;
const SHADOW_BLUR: u16 = 24;

/// The children of the panel, the dialog's one child, after the title.
pub(crate) const FIELD: usize = 1;
pub(crate) const LIST: usize = 2;
pub(crate) const HINT: usize = 3;

/// Where the panel stands in the window.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Placement {
    Center,
    /// Centred across, `MARGIN` from the top, as a palette opens.
    Top,
}

/// The panel's tree: the title, the field, the list and the hint.
pub(crate) fn panel(title: &str, placeholder: &'static str, hint: &str, theme: &Theme) -> UiElement {
    let colors = &theme.colors;
    let metrics = &theme.metrics;
    let text = |text: &str, color: RGBA| Text {
        text: text.into(),
        color,
        ..Default::default()
    };
    let title = text(title, colors.text).wrap_transparent("");
    let mut input = TextInput::default();
    input.color = colors.text;
    input.placeholder = placeholder;
    input.placeholder_color = colors.disabled;
    input.on_input = Some(field_keys);
    let field = Container {
        width: UiUnit::FILL,
        height: UiUnit::Fit,
        margin: UiRect {
            top: UiUnit::Px(GAP),
            ..Default::default()
        },
        padding: UiRect::axes(UiUnit::Px(7.0), UiUnit::Px(9.0)),
        color: colors.surface_hover,
        border_color: colors.focus,
        border: [1; 4],
        corner: [UiUnit::Px(metrics.corner); 4],
        ..Default::default()
    }
    .wrap_childs_transparent("", vec![input.wrap()]);
    let list = Container {
        width: UiUnit::FILL,
        height: UiUnit::Fill(1.0),
        margin: UiRect {
            top: UiUnit::Px(GAP),
            ..Default::default()
        },
        border_color: colors.border,
        border: [1; 4],
        corner: [UiUnit::Px(metrics.corner); 4],
        ..Default::default()
    }
    .wrap_childs_transparent("", vec![ListView::default().wrap()]);
    let hint = Text {
        margin: UiRect {
            top: UiUnit::Px(GAP),
            ..Default::default()
        },
        ..text(hint, colors.dim)
    }
    .wrap_transparent("");
    Container {
        width: UiUnit::FILL,
        height: UiUnit::FILL,
        padding: UiRect::all(UiUnit::Px(PADDING)),
        flex_axis: FlexAxis::Vertical,
        color: colors.surface,
        border_color: colors.border,
        border: [1; 4],
        corner: [UiUnit::Px(metrics.popup_corner); 4],
        shadow: Shadow {
            offset: Vec2::new(0, SHADOW_OFFSET),
            blur: SHADOW_BLUR,
            color: colors.shadow,
        },
        ..Default::default()
    }
    .wrap_childs("", vec![title, field, list, hint])
}

/// Once the dialog is a root: its field and list report to it, and the
/// field takes the focus.
pub(crate) fn opened(ui: &mut Ui, root: UiRef) {
    let id = root.id;
    let mut list = part(root, LIST);
    unsafe { list.as_mut() }.downcast_mut::<ListView>().owner = Some(id);
    let mut field = part(root, FIELD);
    unsafe { field.as_mut() }.downcast_mut::<TextInput>().owner = Some(id);
    focus_field(ui, root);
}

/// A part of the panel, by its index there; the field and the list are the
/// ones inside their frames.
pub(crate) fn part(root: UiRef, index: usize) -> UiRef {
    let panel = &root.as_ref().childs[0];
    let element = &panel.childs[index];
    match index {
        FIELD | LIST => UiRef::new_ref(&element.childs[0]),
        _ => UiRef::new_ref(element),
    }
}

/// What is typed in the field.
pub(crate) fn typed(root: UiRef) -> String {
    part(root, FIELD)
        .as_ref()
        .downcast_ref::<TextInput>()
        .map(|input| input.text.clone())
        .unwrap_or_default()
}

/// The highlighted row of the list.
pub(crate) fn highlighted(root: UiRef) -> Option<usize> {
    part(root, LIST).as_ref().downcast_ref::<ListView>()?.highlighted()
}

/// Gives the field the focus, with the caret at its end, unless it has it:
/// the field keeps the focus while the dialog is open.
pub(crate) fn focus_field(ui: &mut Ui, root: UiRef) {
    let mut field = part(root, FIELD);
    if ui.selection.focused.is_some_and(|f| f.as_ref().id == field.id) {
        return;
    }
    let input = unsafe { field.as_mut() }.downcast_mut::<TextInput>();
    input.focus(ui, field);
    input.set_new_cursor();
    ui.color_changed();
}

/// Shows `hint` in the line of keys.
pub(crate) fn set_hint(ui: &mut Ui, root: UiRef, hint: &str) {
    let mut element = part(root, HINT);
    if unsafe { element.as_mut() }.downcast_mut::<Text>().set_text(hint) {
        ui.layout_changed();
    }
}

/// The indices of the `keys` that match `typed` (lower case): those that
/// start with it, then those that contain it.
pub(crate) fn matching<'a>(keys: impl Iterator<Item = &'a str> + Clone, typed: &str) -> Vec<usize> {
    let starts = keys.clone().enumerate().filter(|(_, k)| k.starts_with(typed));
    let contains = keys
        .enumerate()
        .filter(|(_, k)| !k.starts_with(typed) && k.contains(typed));
    starts.chain(contains).map(|(i, _)| i).collect()
}

/// The keys the dialog acts on pass the field.
fn field_keys(ctx: &mut TextInputContext) {
    if let Key::Named(
        NamedKey::Enter
        | NamedKey::Escape
        | NamedKey::Tab
        | NamedKey::ArrowUp
        | NamedKey::ArrowDown
        | NamedKey::PageUp
        | NamedKey::PageDown,
    ) = ctx.event.logical_key
    {
        ctx.ingore = true;
    }
}

/// The panel's size, at most `size` (logical pixels), in a window of
/// `window` (physical pixels).
fn panel_size(size: Vec2<f32>, window: Vec2<f32>, scale: f32) -> Vec2<f32> {
    let margin = 2.0 * MARGIN * scale;
    Vec2::new(
        (size.x * scale).min(window.x - margin).max(0.0),
        (size.y * scale).min(window.y - margin).max(0.0),
    )
    .floor()
}

/// Sizes the dialog to the window and its panel to at most `size`.
pub(crate) fn build_size(childs: &mut [UiElement], ctx: &mut BuildContext, size: Vec2<f32>) {
    let window = ctx.available_space;
    let panel = panel_size(size, window, ctx.scale_factor);
    let mut child_ctx = ctx.child(panel, Vec2::zero(), FlexAxis::Vertical, FlexAlign::Start);
    for child in &mut *childs {
        child.predict_size(&mut child_ctx);
    }
    child_ctx.next();
    for child in childs {
        child.build_size(&mut child_ctx);
    }
    ctx.apply_size(window);
}

/// Lays the panel out where `placement` puts it.
pub(crate) fn build_layout(
    childs: &mut [UiElement],
    ctx: &mut BuildContext,
    size: Vec2<f32>,
    placement: Placement,
) {
    let window = ctx.element_size;
    let pos = ctx.child_start_pos;
    let panel = panel_size(size, window, ctx.scale_factor);
    let start = match placement {
        Placement::Center => pos + (window - panel) * 0.5,
        Placement::Top => pos + Vec2::new((window.x - panel.x) * 0.5, MARGIN * ctx.scale_factor),
    }
    .round();
    let mut child_ctx = ctx.child(panel, start, FlexAxis::Vertical, FlexAlign::Start);
    for child in childs {
        child.build(&mut child_ctx);
    }
    ctx.apply_pos(pos);
}

/// A scrim over the window, under the panel.
pub(crate) fn draw_scrim(element: UiRef, resources: &mut Resources, info: &mut DrawInfo) {
    resources.ui.add(
        MatType::Basic,
        UiInstance {
            color: info.theme.colors.shadow,
            border_color: RGBA::ZERO,
            border: [0; 4],
            pos: element.pos.into_i16(),
            size: element.size,
            corner: 0,
        },
        info,
    );
}
