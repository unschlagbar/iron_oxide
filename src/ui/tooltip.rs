use crate::ui::style::line_px;
use crate::{
    graphics::Resources,
    primitives::Vec2,
    ui::{
        BuildContext, DrawInfo, FontSize, UiElement, UiRef,
        materials::{MatType, UiInstance},
        popup::{Anchor, LabelRow, Tooltip},
        widget::Widget,
    },
};

/// Sizes in logical pixels.
const PADDING_X: f32 = 8.0;
const PADDING_Y: f32 = 5.0;
const SHORTCUT_GAP: f32 = 12.0;
/// How far below the pointer the tooltip starts, clear of the cursor image.
const BELOW_POINTER: f32 = 22.0;

/// The popup [`Ui`](crate::ui::Ui) shows for an element's [`Tooltip`].
pub(crate) struct TooltipPanel {
    pub(crate) tooltip: Tooltip,
    row: LabelRow,
    anchor: Anchor,
}

impl TooltipPanel {
    pub fn new(tooltip: Tooltip, pointer: Vec2<f32>, scale: f32) -> Self {
        Self {
            tooltip,
            row: LabelRow::new(FontSize::Small),
            anchor: Anchor::below(pointer, Vec2::new(0.0, BELOW_POINTER * scale)),
        }
    }
}

impl Widget for TooltipPanel {
    fn build_size(&mut self, _: &mut [UiElement], ctx: &mut BuildContext) {
        let scale = ctx.scale_factor;
        self.row
            .build(&self.tooltip.text, &self.tooltip.shortcut, ctx);
        let mut width = self.row.label.size.x;
        if !self.tooltip.shortcut.is_empty() {
            width += SHORTCUT_GAP * scale + self.row.shortcut.size.x;
        }
        let size = Vec2::new(
            width + PADDING_X * 2.0 * scale,
            self.row.height() + PADDING_Y * 2.0 * scale,
        );
        ctx.apply_size(size.ceil());
    }

    fn build_layout(&mut self, _: &mut [UiElement], ctx: &mut BuildContext) {
        let pos = self.anchor.place(ctx.element_size, ctx.available_space);
        ctx.apply_pos(pos);
    }

    fn draw_data(&mut self, element: UiRef, resources: &mut Resources, info: &mut DrawInfo) {
        let scale = info.scale_factor;
        let theme = info.theme;
        let colors = &theme.colors;
        resources.ui.add(
            MatType::Basic,
            UiInstance {
                color: colors.tooltip,
                border_color: colors.tooltip_border,
                border: [line_px(1.0, scale) as u8; 4],
                pos: element.pos.into_i16(),
                size: element.size,
                corner: (theme.metrics.popup_corner * scale) as u16,
            },
            info,
        );
        let padding = PADDING_X * scale;
        self.row.draw(
            resources,
            info,
            element.pos.x + padding,
            element.pos.x + element.size.x as f32 - padding,
            element.pos.y,
            element.size.y as f32,
            (colors.text, colors.dim),
        );
    }
}
