use super::{Align, BuildContext, UiElement, UiRect, UiUnit};
use crate::{
    graphics::{Resources, formats::RGBA},
    primitives::Vec2,
    ui::{
        FlexAlign, FlexAxis, UiRef,
        container::{BoxStyle, draw_box},
        element::DrawInfo,
        materials::{MatType, UiInstance},
        style::Shadow,
        widget::Widget,
    },
};

/// The corner brackets' arms, their width and how far they stand off the
/// panel, in logical pixels.
const BRACKET_ARM: f32 = 12.0;
const BRACKET_WIDTH: f32 = 2.0;
const BRACKET_OUTSET: f32 = 5.0;

pub struct Absolute {
    pub align: Align,
    pub offset: Vec2<f32>,
    pub width: UiUnit,
    pub height: UiUnit,
    pub color: RGBA,
    pub border_color: RGBA,
    pub border: [u8; 4],
    pub corner: [UiUnit; 4],
    pub shadow: Shadow,
    pub padding: UiRect,
    /// Marks the top left and bottom right corners with brackets in the
    /// theme's accent, for a panel that floats over unrelated content.
    pub brackets: bool,
}

impl Widget for Absolute {
    fn build_layout(&mut self, childs: &mut [UiElement], context: &mut BuildContext) {
        let size = context.element_size;
        let space = context.available_space;

        let pos = context.child_start_pos + self.align.get_pos(space, size, self.offset);
        let padding = self.padding.size(context);

        let mut child_ctx = BuildContext::child(
            context,
            size - padding,
            pos + self.padding.start(context),
            FlexAxis::default(),
            FlexAlign::Start,
        );

        for child in childs {
            child.build(&mut child_ctx);
        }
        context.apply_pos(pos);
    }

    fn build_size(&mut self, childs: &mut [UiElement], context: &mut BuildContext) {
        let padding = self.padding.size(context);

        let mut size = Vec2::new(
            self.width.size_x(context, 0.0),
            self.height.size_y(context, 0.0),
        );

        let mut child_ctx = context.child(
            size - padding,
            Vec2::zero(),
            FlexAxis::default(),
            FlexAlign::Start,
        );

        for child in &mut *childs {
            child.predict_size(&mut child_ctx);
        }

        child_ctx.next();

        // Size must be defined in order to work
        for child in childs {
            child.build_size(&mut child_ctx);
        }

        if matches!(self.width, UiUnit::Fit) {
            size.x = child_ctx.final_size().x + padding.x;
        }

        if matches!(self.height, UiUnit::Fit) {
            size.y = child_ctx.final_size().y + padding.y;
        }

        // Out of flow: takes no space from its siblings.
        context.apply_size(size);
    }

    fn draw_data(&mut self, element: UiRef, resources: &mut Resources, info: &mut DrawInfo) {
        // Floats over unrelated content, so it always draws its own fill.
        info.bg = RGBA::ZERO;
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
        if self.brackets {
            draw_brackets(element, resources, info);
        }
    }
}

fn draw_brackets(element: UiRef, resources: &mut Resources, info: &DrawInfo) {
    let scale = info.scale_factor;
    let arm = (BRACKET_ARM * scale).round();
    let width = (BRACKET_WIDTH * scale).round().max(1.0);
    let outset = (BRACKET_OUTSET * scale).round();
    let start = element.pos - Vec2::new(outset, outset);
    let end = element.pos + element.size.into_f32() + Vec2::new(outset, outset);
    let bars = [
        (start, Vec2::new(arm, width)),
        (start, Vec2::new(width, arm)),
        (end - Vec2::new(arm, width), Vec2::new(arm, width)),
        (end - Vec2::new(width, arm), Vec2::new(width, arm)),
    ];
    let color = info.theme.colors.accent;
    for (pos, size) in bars {
        resources.ui.add(
            MatType::Basic,
            UiInstance {
                color,
                border_color: color,
                border: [0; 4],
                pos: pos.into_i16(),
                size: size.into_i16(),
                corner: 0,
            },
            info,
        );
    }
}

impl Default for Absolute {
    fn default() -> Self {
        Self {
            align: Align::default(),
            offset: Vec2::default(),
            width: UiUnit::Px(100.0),
            height: UiUnit::Px(100.0),
            color: RGBA::DARKGREY,
            border_color: RGBA::GREEN,
            border: [0; 4],
            corner: [UiUnit::Zero; 4],
            shadow: Shadow::default(),
            padding: UiRect::default(),
            brackets: false,
        }
    }
}
