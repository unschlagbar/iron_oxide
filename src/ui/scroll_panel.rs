use winit::event::{MouseButton, MouseScrollDelta};

use super::{BuildContext, UiElement};
use crate::{
    graphics::{Resources, formats::RGBA},
    primitives::Vec2,
    ui::{
        DrawInfo, ElementFlags, FlexAxis, KeyModifiers, Ui, UiEvent, UiRect, UiRef, UiUnit,
        materials::{MatType, UiInstance},
        system::InputResult,
        units::FlexAlign,
        widget::Widget,
    },
};

/// Logical pixels.
const LINE: f32 = 48.0;
const THUMB_MIN: f32 = 24.0;
/// Room kept around an element scrolled into view, for its focus ring.
const REVEAL_MARGIN: f32 = 6.0;
/// The thumb's thickness, as a share of the scrollbar's strip.
const THUMB: f32 = 0.6;
const THUMB_HOVER: f32 = 0.8;

/// The axes a [`ScrollPanel`] scrolls along.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ScrollAxes {
    #[default]
    Vertical,
    Horizontal,
    Both,
}

impl ScrollAxes {
    fn along(self, axis: usize) -> bool {
        match self {
            Self::Vertical => axis == 1,
            Self::Horizontal => axis == 0,
            Self::Both => true,
        }
    }
}

/// Its children in a column that scrolls when it does not fit. A scrollbar
/// takes a strip of its own beside the content on each axis that overflows,
/// so it never covers the content.
///
/// The wheel scrolls the innermost area under the pointer that can still move
/// that way, and one gesture stays with the area that took its first step.
/// Shift turns the wheel horizontal.
pub struct ScrollPanel {
    /// `Fit` has no content to fit: the area takes the space it is given.
    pub width: UiUnit,
    pub height: UiUnit,
    pub padding: UiRect,
    pub axes: ScrollAxes,
    /// How far the content is moved, zero or negative, in physical pixels.
    /// Layout clamps it to the content, so `f32::MIN` shows the end.
    pub scroll_offset: Vec2<f32>,
    pub state: ScrollState,
}

/// What a [`ScrollPanel`] keeps between layout and input.
#[derive(Default)]
pub struct ScrollState {
    /// The content's size, padding included.
    content: Vec2<f32>,
    /// The part of the area the content shows in, without the scrollbars.
    view: Vec2<f32>,
    /// Per axis, x then y: whether the content overflows and a bar shows.
    overflow: [bool; 2],
    hovered_bar: Option<usize>,
    /// The axis of the thumb being dragged and where on the thumb it was taken.
    drag: Option<(usize, f32)>,
}

impl Default for ScrollPanel {
    fn default() -> Self {
        Self {
            width: UiUnit::Fill(1.0),
            height: UiUnit::Fill(1.0),
            padding: UiRect::default(),
            axes: ScrollAxes::default(),
            scroll_offset: Vec2::zero(),
            state: ScrollState::default(),
        }
    }
}

/// A scrollbar along one axis, in physical pixels along that axis.
struct Bar {
    track: f32,
    length: f32,
    thumb: f32,
    thumb_length: f32,
}

fn get(v: Vec2<f32>, axis: usize) -> f32 {
    if axis == 0 { v.x } else { v.y }
}

fn set(v: &mut Vec2<f32>, axis: usize, value: f32) {
    if axis == 0 { v.x = value } else { v.y = value }
}

impl ScrollPanel {
    /// Scrolls `panel` by the least that shows the rectangle, or its start
    /// if it is larger than the view.
    pub fn reveal(ui: &mut Ui, mut panel: UiRef, pos: Vec2<f32>, size: Vec2<f32>) {
        let this = unsafe { panel.as_mut() }.downcast_mut::<Self>();
        let view_start = panel.pos;
        let mut shift = Vec2::zero();
        for axis in 0..2 {
            let start = get(pos, axis) - get(view_start, axis);
            let delta = reveal_shift(start, get(size, axis), get(this.state.view, axis));
            set(&mut shift, axis, delta);
        }
        this.scroll_by(panel, ui, shift);
    }

    fn gutter(&self, ctx: &BuildContext) -> Vec2<f32> {
        let gutter = (ctx.theme.metrics.scrollbar * ctx.scale_factor).round();
        Vec2::new(
            if self.state.overflow[1] { gutter } else { 0.0 },
            if self.state.overflow[0] { gutter } else { 0.0 },
        )
    }

    /// Lays the children out in `inner` and returns their size.
    fn measure(childs: &mut [UiElement], context: &BuildContext, inner: Vec2<f32>) -> Vec2<f32> {
        let mut child_ctx =
            context.child(inner, Vec2::zero(), FlexAxis::Vertical, FlexAlign::Start);
        for child in &mut *childs {
            child.predict_size(&mut child_ctx);
        }
        child_ctx.next();
        for child in childs {
            child.build_size(&mut child_ctx);
        }
        child_ctx.final_size()
    }

    fn clamp(&self, offset: Vec2<f32>) -> Vec2<f32> {
        let mut clamped = Vec2::zero();
        for axis in 0..2 {
            if self.state.overflow[axis] {
                let min = get(self.state.view, axis) - get(self.state.content, axis);
                set(
                    &mut clamped,
                    axis,
                    get(offset, axis).round().clamp(min, 0.0),
                );
            }
        }
        clamped
    }

    /// Moves the content without a layout pass. Returns whether it moved.
    fn scroll_by(&mut self, element: UiRef, ui: &mut Ui, delta: Vec2<f32>) -> bool {
        let target = self.clamp(self.scroll_offset + delta);
        let shift = target - self.scroll_offset;
        if shift == Vec2::zero() {
            return false;
        }
        self.scroll_offset = target;
        let (pos, view) = (element.pos, self.state.view);
        for child in element.childs_mut(ui) {
            child.offset_element(shift);
            cull(child, pos, view);
        }
        ui.color_changed();
        ui.rehover = true;
        true
    }

    fn bar(&self, element: UiRef, axis: usize, scale: f32) -> Option<Bar> {
        if !self.state.overflow[axis] {
            return None;
        }
        let length = get(self.state.view, axis);
        let content = get(self.state.content, axis);
        let thumb_length = (length * length / content)
            .max(THUMB_MIN * scale)
            .min(length)
            .round();
        let track = get(element.pos, axis);
        let progress = -get(self.scroll_offset, axis) / (content - length);
        Some(Bar {
            track,
            length,
            thumb: (track + progress * (length - thumb_length)).round(),
            thumb_length,
        })
    }

    /// The axis of the scrollbar under `at`.
    fn bar_at(&self, element: UiRef, at: Vec2<i16>) -> Option<usize> {
        let at = at.into_f32() - element.pos;
        let size = element.size.into_f32();
        if self.state.overflow[1]
            && at.x >= self.state.view.x
            && at.x < size.x
            && at.y < self.state.view.y
        {
            Some(1)
        } else if self.state.overflow[0]
            && at.y >= self.state.view.y
            && at.y < size.y
            && at.x < self.state.view.x
        {
            Some(0)
        } else {
            None
        }
    }

    /// Moves the dragged thumb so the point taken stays under the cursor.
    fn drag_to(&mut self, element: UiRef, ui: &mut Ui, axis: usize, grab: f32) {
        let Some(bar) = self.bar(element, axis, ui.scale_factor) else {
            return;
        };
        let cursor = get(ui.cursor_pos.into_f32(), axis);
        let room = (bar.length - bar.thumb_length).max(1.0);
        let progress = ((cursor - grab - bar.track) / room).clamp(0.0, 1.0);
        let range = get(self.state.content, axis) - get(self.state.view, axis);
        let mut target = self.scroll_offset;
        set(&mut target, axis, -progress * range);
        self.scroll_by(element, ui, target - self.scroll_offset);
    }

    fn wheel(&mut self, element: UiRef, ui: &mut Ui, delta: MouseScrollDelta) -> InputResult {
        let line = LINE * ui.scale_factor;
        let mut delta = match delta {
            MouseScrollDelta::LineDelta(x, y) => Vec2::new(x * line, y * line),
            MouseScrollDelta::PixelDelta(pos) => Vec2::new(pos.x as f32, pos.y as f32),
        };
        let sideways =
            ui.modifiers.contains(KeyModifiers::Shift) || self.axes == ScrollAxes::Horizontal;
        if sideways && delta.x == 0.0 {
            delta = Vec2::new(delta.y, 0.0);
        }
        if self.scroll_by(element, ui, delta) {
            ui.selection.latch_scroll(element);
            InputResult::New
        } else {
            InputResult::None
        }
    }
}

/// How far to move content so that a span at `start` of `length`, relative to
/// a view of `view`, shows: the least that does, or to its start if it is
/// larger than the view.
pub(crate) fn reveal_shift(start: f32, length: f32, view: f32) -> f32 {
    if start < 0.0 || length > view {
        -start
    } else if start + length > view {
        view - start - length
    } else {
        0.0
    }
}

/// Hides a child that lies wholly outside the view, so it is not drawn.
fn cull(child: &mut UiElement, pos: Vec2<f32>, view: Vec2<f32>) {
    let start = child.pos;
    let end = start + child.size.into_f32();
    let end_view = pos + view;
    let visible = end.x > pos.x && start.x < end_view.x && end.y > pos.y && start.y < end_view.y;
    child.flags.set(ElementFlags::Invisible, !visible);
}

impl Widget for ScrollPanel {
    fn predict_size(&mut self, context: &mut BuildContext) {
        let size = Vec2::new(
            self.width.pre_size_x(context),
            self.height.pre_size_y(context),
        );
        context.predict(size);
    }

    fn build_size(&mut self, childs: &mut [UiElement], context: &mut BuildContext) {
        let size = Vec2::new(
            self.width.size_x(context, 0.0),
            self.height.size_y(context, 0.0),
        )
        .floor();
        let padding = self.padding.size(context);

        // A bar on one axis narrows the other, which may then overflow too,
        // so a bar is only ever added; that ends after both are in.
        self.state.overflow = [false; 2];
        loop {
            self.state.view = size - self.gutter(context);
            self.state.content =
                Self::measure(childs, context, self.state.view - padding) + padding;
            let mut grew = false;
            for axis in 0..2 {
                if !self.state.overflow[axis]
                    && self.axes.along(axis)
                    && get(self.state.content, axis) > get(self.state.view, axis)
                {
                    self.state.overflow[axis] = true;
                    grew = true;
                }
            }
            if !grew {
                break;
            }
        }
        self.scroll_offset = self.clamp(self.scroll_offset);

        context.place(size, Vec2::zero());
        context.apply_size(size);
    }

    fn build_layout(&mut self, childs: &mut [UiElement], context: &mut BuildContext) {
        let size = context.element_size;
        let pos = context.pos_child(FlexAlign::default(), size);
        let start = pos + self.padding.start(context) + self.scroll_offset;
        let inner = self.state.view - self.padding.size(context);

        let mut child_ctx = context.child(inner, start, FlexAxis::Vertical, FlexAlign::Start);
        for child in &mut *childs {
            child.build(&mut child_ctx);
        }
        for child in childs {
            cull(child, pos, self.state.view);
        }

        context.place(size, Vec2::zero());
        context.apply_pos(pos);
    }

    fn draw_data(&mut self, element: UiRef, resources: &mut Resources, info: &mut DrawInfo) {
        let scale = info.scale_factor;
        for axis in 0..2 {
            let Some(bar) = self.bar(element, axis, scale) else {
                continue;
            };
            let active = self.state.hovered_bar == Some(axis)
                || self.state.drag.is_some_and(|d| d.0 == axis);
            let gutter = (info.theme.metrics.scrollbar * scale).round();
            let thickness = (if active { THUMB_HOVER } else { THUMB } * gutter).round();
            let cross = get(element.pos, 1 - axis)
                + get(self.state.view, 1 - axis)
                + ((gutter - thickness) * 0.5).round();
            let (pos, size) = match axis {
                0 => (
                    Vec2::new(bar.thumb, cross),
                    Vec2::new(bar.thumb_length, thickness),
                ),
                _ => (
                    Vec2::new(cross, bar.thumb),
                    Vec2::new(thickness, bar.thumb_length),
                ),
            };
            resources.ui.add(
                MatType::Basic,
                UiInstance {
                    color: if active {
                        info.theme.colors.dim
                    } else {
                        info.theme.colors.border_hover
                    },
                    border_color: RGBA::ZERO,
                    border: [0; 4],
                    pos: pos.into_i16(),
                    size: size.into_i16(),
                    corner: (thickness * 0.5) as u16,
                },
                info,
            );
        }
    }

    fn child_clip(&self, element: &UiElement) -> Option<(Vec2<f32>, Vec2<f32>)> {
        Some((element.pos, self.state.view))
    }

    fn interaction(&mut self, element: UiRef, ui: &mut Ui, event: UiEvent) -> InputResult {
        if let UiEvent::Scroll(delta) = event {
            return self.wheel(element, ui, delta);
        }
        if let Some((axis, grab)) = self.state.drag {
            match event {
                UiEvent::Move => self.drag_to(element, ui, axis, grab),
                UiEvent::Release(MouseButton::Left) | UiEvent::CaptureLost => {
                    self.state.drag = None;
                    ui.color_changed();
                }
                _ => {}
            }
            return InputResult::New;
        }

        let hovered = match event {
            UiEvent::HoverEnd => None,
            _ => self.bar_at(element, ui.cursor_pos),
        };
        if hovered != self.state.hovered_bar {
            self.state.hovered_bar = hovered;
            ui.color_changed();
        }
        match (event, hovered) {
            (UiEvent::Press(MouseButton::Left), Some(axis)) => {
                let Some(bar) = self.bar(element, axis, ui.scale_factor) else {
                    return InputResult::None;
                };
                let cursor = get(ui.cursor_pos.into_f32(), axis);
                if cursor >= bar.thumb && cursor < bar.thumb + bar.thumb_length {
                    self.state.drag = Some((axis, cursor - bar.thumb));
                    ui.selection.set_capture(element);
                    ui.color_changed();
                } else {
                    // A page towards the click.
                    let page =
                        get(self.state.view, axis) * if cursor < bar.thumb { 1.0 } else { -1.0 };
                    let mut delta = Vec2::zero();
                    set(&mut delta, axis, page);
                    self.scroll_by(element, ui, delta);
                }
                InputResult::New
            }
            (UiEvent::Move, Some(_)) => InputResult::New,
            _ => InputResult::None,
        }
    }
}

impl Ui {
    /// Scrolls every scroll area around `element` so that it shows, with a
    /// little room around it.
    pub fn scroll_into_view(&mut self, element: UiRef) {
        let margin = Vec2::new(REVEAL_MARGIN, REVEAL_MARGIN) * self.scale_factor;
        let mut at = element.parent;
        while let Some(panel) = at {
            if panel.as_ref().type_of::<ScrollPanel>() {
                let target = element.as_ref();
                let size = target.size.into_f32() + margin * 2.0;
                ScrollPanel::reveal(self, panel, target.pos - margin, size);
            }
            at = panel.parent;
        }
    }
}
