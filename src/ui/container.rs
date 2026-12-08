use super::{BuildContext, UiElement, UiRect, UiUnit};
use crate::{
    graphics::{Resources, formats::RGBA},
    primitives::Vec2,
    ui::{
        DrawInfo, FlexAxis, Shadow, UiRef,
        materials::{MatType, UiInstance},
        style::border_px,
        units::FlexAlign,
        widget::Widget,
    },
};

pub struct Container {
    pub margin: UiRect,
    pub padding: UiRect,
    pub width: UiUnit,
    pub height: UiUnit,
    pub color: RGBA,
    pub border_color: RGBA,
    pub flex_axis: FlexAxis,
    /// Where this container sits on its parent's cross axis.
    pub align_self: FlexAlign,
    pub flex_start: FlexAlign,
    pub border: [u8; 4],
    pub corner: [UiUnit; 4],
    pub shadow: Shadow,
}

impl Widget for Container {
    fn build_layout(&mut self, childs: &mut [UiElement], context: &mut BuildContext) {
        let margin = self.margin.size(context);
        let padding = self.padding.size(context);

        let size = context.element_size;

        let pos = context.pos_child(self.align_self, size) + self.margin.start(context);
        let child_start = pos + self.padding.start(context);

        let mut child_ctx =
            context.child(size - padding, child_start, self.flex_axis, self.flex_start);

        for child in childs {
            child.build(&mut child_ctx);
        }

        context.place(size, margin);
        context.apply_pos(pos);
    }

    fn build_size(&mut self, childs: &mut [UiElement], context: &mut BuildContext) {
        let margin = self.margin.size(context);
        let padding = self.padding.size(context);

        let mut size = Vec2::new(
            self.width.size_x(context, margin.x),
            self.height.size_y(context, margin.y),
        );

        let mut child_ctx = context.child(
            size - padding,
            Vec2::zero(),
            self.flex_axis,
            self.flex_start,
        );

        for child in &mut *childs {
            child.predict_size(&mut child_ctx);
        }

        child_ctx.next();

        for child in childs {
            child.build_size(&mut child_ctx);
        }

        if matches!(self.width, UiUnit::Fit) {
            size.x = child_ctx.final_size().x + padding.x;
        }

        if matches!(self.height, UiUnit::Fit) {
            size.y = child_ctx.final_size().y + padding.y;
        }

        context.place(size, margin);
        context.apply_size(size);
    }

    fn predict_size(&mut self, context: &mut BuildContext) {
        let size = Vec2::new(
            self.width.pre_size_x(context),
            self.height.pre_size_y(context),
        );
        let margin = self.margin.size(context);

        context.predict(size + margin);
    }

    fn draw_data(&mut self, element: UiRef, resources: &mut Resources, info: &mut DrawInfo) {
        draw_box(
            element,
            resources,
            info,
            BoxStyle {
                color: self.color,
                border_color: self.border_color,
                border: self.border,
                corner: self.corner[0],
                shadow: &self.shadow,
            },
        );
    }
}

/// What [`draw_box`] draws. `border` is in logical pixels.
pub(crate) struct BoxStyle<'a> {
    pub color: RGBA,
    pub border_color: RGBA,
    pub border: [u8; 4],
    pub corner: UiUnit,
    pub shadow: &'a Shadow,
}

/// Draws a box over the element: its shadow, then its fill and border.
pub(crate) fn draw_box(
    element: UiRef,
    resources: &mut Resources,
    info: &mut DrawInfo,
    style: BoxStyle,
) {
    let scale = info.scale_factor;
    let corner = style.corner.px_16(element.size, scale);
    let shadowed = style.shadow.color != RGBA::ZERO;
    if shadowed {
        let shadow = style
            .shadow
            .instance(element.pos.into_i16(), element.size, corner, scale);
        resources.ui.add(MatType::Shadow, shadow, info);
    }

    let body = UiInstance {
        color: info.fill(style.color, shadowed),
        border_color: style.border_color,
        border: border_px(style.border, scale),
        pos: element.pos.into_i16(),
        size: element.size,
        corner,
    };
    if body.shows() {
        resources.ui.add(MatType::Basic, body, info);
    }
}

impl Default for Container {
    fn default() -> Self {
        Self {
            margin: UiRect::default(),
            padding: UiRect::default(),
            width: UiUnit::Px(100.0),
            height: UiUnit::Px(100.0),
            color: RGBA::ZERO,
            border_color: RGBA::WHITE,
            flex_axis: FlexAxis::default(),
            align_self: FlexAlign::default(),
            flex_start: FlexAlign::default(),
            border: [0; 4],
            corner: [UiUnit::Zero; 4],
            shadow: Shadow::default(),
        }
    }
}
