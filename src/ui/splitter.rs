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
        BuildContext, DrawInfo, FlexAxis, InputResult, Ui, UiElement, UiEvent, UiRef, UiUnit,
        materials::{MatType, UiInstance},
        units::FlexAlign,
        widget::Widget,
    },
};

/// The line drawn in the gap between the panes, in logical pixels.
const LINE: f32 = 1.0;
const LINE_ACTIVE: f32 = 2.0;

/// Which of the two panes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Pane {
    #[default]
    Start,
    End,
}

impl Pane {
    fn index(self) -> usize {
        self as usize
    }
}

/// Two panes, its two children, side by side (`FlexAxis::Horizontal`) or
/// stacked, with a divider between them that is dragged to resize them.
/// One pane keeps its size when the splitter's size changes; the other takes
/// the rest. The fixed pane can be collapsed, which hides it and the divider.
pub struct Splitter {
    pub axis: FlexAxis,
    pub width: UiUnit,
    pub height: UiUnit,
    /// The pane that keeps its size.
    pub fixed: Pane,
    /// The fixed pane's size along the axis, in logical pixels.
    pub size: f32,
    /// The smallest either pane gets, in logical pixels.
    pub min: f32,
    pub state: SplitterState,
}

/// What a [`Splitter`] keeps between layout and input.
#[derive(Default)]
pub struct SplitterState {
    collapsed: bool,
    /// The space between the panes, physical; zero while collapsed.
    gap: f32,
    /// Both panes' sizes along the axis, in physical pixels.
    panes: [f32; 2],
    hovered: bool,
    drag: Option<Drag>,
}

#[derive(Clone, Copy)]
struct Drag {
    /// The cursor along the axis where the drag started, physical.
    cursor: f32,
    /// The fixed pane's size as drawn when it started, logical.
    from: f32,
    /// `size` before the drag, which Escape restores.
    before: f32,
}

impl Default for Splitter {
    fn default() -> Self {
        Self {
            axis: FlexAxis::Horizontal,
            width: UiUnit::Fill(1.0),
            height: UiUnit::Fill(1.0),
            fixed: Pane::Start,
            size: 280.0,
            min: 120.0,
            state: SplitterState::default(),
        }
    }
}

impl Splitter {
    /// Hides or shows the fixed pane.
    pub fn set_collapsed(ui: &mut Ui, mut element: UiRef, collapsed: bool) {
        let this = unsafe { element.as_mut() }.downcast_mut::<Self>();
        if this.state.collapsed == collapsed {
            return;
        }
        this.state.collapsed = collapsed;
        this.state.hovered = false;
        if let Some(pane) = element.child(this.fixed.index()) {
            ui.set_shown(pane, !collapsed);
        }
    }

    pub fn is_collapsed(element: UiRef) -> bool {
        element
            .as_ref()
            .downcast_ref::<Self>()
            .unwrap()
            .state
            .collapsed
    }

    fn along(&self, v: Vec2<f32>) -> f32 {
        match self.axis {
            FlexAxis::Horizontal => v.x,
            FlexAxis::Vertical => v.y,
        }
    }

    fn vec(&self, along: f32, cross: f32) -> Vec2<f32> {
        match self.axis {
            FlexAxis::Horizontal => Vec2::new(along, cross),
            FlexAxis::Vertical => Vec2::new(cross, along),
        }
    }

    /// The divider's start along the axis and its length, physical.
    fn divider(&self, element: UiRef) -> (f32, f32) {
        (
            self.along(element.pos) + self.state.panes[0],
            self.state.gap,
        )
    }

    fn on_divider(&self, element: UiRef, ui: &Ui) -> bool {
        let (start, length) = self.divider(element);
        let at = self.along(ui.cursor_pos.into_f32());
        !self.state.collapsed && element.is_in(ui.cursor_pos) && at >= start && at < start + length
    }

    fn cursor_icon(&self) -> CursorIcon {
        match self.axis {
            FlexAxis::Horizontal => CursorIcon::ColResize,
            FlexAxis::Vertical => CursorIcon::RowResize,
        }
    }

    fn set_size(&mut self, ui: &mut Ui, size: f32) {
        if size != self.size {
            self.size = size;
            ui.layout_changed();
        }
    }
}

/// The fixed pane's size: as wished, but leaving the other pane `min`, and
/// never below `min` itself unless `space` is smaller.
pub(crate) fn fixed_pane(wish: f32, min: f32, space: f32) -> f32 {
    wish.min(space - min).max(min).min(space)
}

impl Widget for Splitter {
    fn predict_size(&mut self, context: &mut BuildContext) {
        let size = Vec2::new(
            self.width.pre_size_x(context),
            self.height.pre_size_y(context),
        );
        context.predict(size);
    }

    fn build_size(&mut self, childs: &mut [UiElement], context: &mut BuildContext) {
        let scale = context.scale_factor;
        let size = Vec2::new(
            self.width.size_x(context, 0.0),
            self.height.size_y(context, 0.0),
        )
        .floor();
        let total = self.along(size);
        let cross = match self.axis {
            FlexAxis::Horizontal => size.y,
            FlexAxis::Vertical => size.x,
        };
        self.state.gap = match self.state.collapsed {
            true => 0.0,
            false => (context.theme.metrics.divider * scale).round(),
        };
        let space = total - self.state.gap;
        let min = self.min * scale;
        let fixed = match self.state.collapsed {
            true => 0.0,
            false => fixed_pane(self.size * scale, min, space).round(),
        };
        let fixed_index = self.fixed.index();
        self.state.panes[fixed_index] = fixed;
        self.state.panes[1 - fixed_index] = space - fixed;

        for (child, along) in childs.iter_mut().zip(self.state.panes) {
            let pane = self.vec(along, cross);
            let mut child_ctx =
                context.child(pane, Vec2::zero(), FlexAxis::Vertical, FlexAlign::Start);
            child.predict_size(&mut child_ctx);
            child_ctx.next();
            child.build_size(&mut child_ctx);
        }

        context.place(size, Vec2::zero());
        context.apply_size(size);
    }

    fn build_layout(&mut self, childs: &mut [UiElement], context: &mut BuildContext) {
        let size = context.element_size;
        let pos = context.pos_child(FlexAlign::default(), size);
        let cross = match self.axis {
            FlexAxis::Horizontal => size.y,
            FlexAxis::Vertical => size.x,
        };
        let starts = [0.0, self.state.panes[0] + self.state.gap];
        for ((child, along), start) in childs.iter_mut().zip(self.state.panes).zip(starts) {
            let pane = self.vec(along, cross);
            let child_pos = pos + self.vec(start, 0.0);
            let mut child_ctx =
                context.child(pane, child_pos, FlexAxis::Vertical, FlexAlign::Start);
            child.build(&mut child_ctx);
        }

        context.place(size, Vec2::zero());
        context.apply_pos(pos);
    }

    fn draw_data(&mut self, element: UiRef, resources: &mut Resources, info: &mut DrawInfo) {
        if self.state.collapsed {
            return;
        }
        let scale = info.scale_factor;
        let active = self.state.hovered || self.state.drag.is_some();
        let width = line_px(if active { LINE_ACTIVE } else { LINE }, scale);
        let (start, gap) = self.divider(element);
        let along = start + ((gap - width) * 0.5).round();
        let cross_size = match self.axis {
            FlexAxis::Horizontal => element.size.y as f32,
            FlexAxis::Vertical => element.size.x as f32,
        };
        let cross_start = match self.axis {
            FlexAxis::Horizontal => element.pos.y,
            FlexAxis::Vertical => element.pos.x,
        };
        resources.ui.add(
            MatType::Basic,
            UiInstance {
                color: if active {
                    info.theme.colors.accent
                } else {
                    info.theme.colors.border
                },
                border_color: RGBA::ZERO,
                border: [0; 4],
                pos: self.vec(along, cross_start).into_i16(),
                size: self.vec(width, cross_size).into_i16(),
                corner: 0,
            },
            info,
        );
    }

    fn interaction(&mut self, element: UiRef, ui: &mut Ui, event: UiEvent) -> InputResult {
        if let Some(drag) = self.state.drag {
            ui.cursor_icon = self.cursor_icon();
            match event {
                UiEvent::Move => {
                    let delta =
                        (self.along(ui.cursor_pos.into_f32()) - drag.cursor) / ui.scale_factor;
                    let delta = match self.fixed {
                        Pane::Start => delta,
                        Pane::End => -delta,
                    };
                    let min = self.min;
                    let max = (self.along(element.size.into_f32()) / ui.scale_factor
                        - self.state.gap / ui.scale_factor
                        - self.min)
                        .max(min);
                    let size = (drag.from + delta).round().clamp(min, max);
                    self.set_size(ui, size);
                }
                UiEvent::Release(MouseButton::Left) | UiEvent::CaptureLost => {
                    self.state.drag = None;
                    ui.color_changed();
                }
                _ => {}
            }
            return InputResult::New;
        }

        let hovered = event != UiEvent::HoverEnd && self.on_divider(element, ui);
        if hovered != self.state.hovered {
            self.state.hovered = hovered;
            ui.color_changed();
        }
        if !hovered {
            return InputResult::None;
        }
        ui.cursor_icon = self.cursor_icon();
        if event == UiEvent::Press(MouseButton::Left) {
            // The size as drawn, which a small window may have clamped.
            self.state.drag = Some(Drag {
                cursor: self.along(ui.cursor_pos.into_f32()),
                from: self.state.panes[self.fixed.index()] / ui.scale_factor,
                before: self.size,
            });
            ui.selection.set_capture(element);
        }
        InputResult::New
    }

    fn key_event(&mut self, _: UiRef, ui: &mut Ui, event: &KeyEvent) -> InputResult {
        let Some(Drag { before, .. }) = self.state.drag else {
            return InputResult::None;
        };
        if event.logical_key != Key::Named(NamedKey::Escape) {
            return InputResult::None;
        }
        if event.state == ElementState::Pressed {
            self.state.drag = None;
            ui.selection.captured = None;
            self.set_size(ui, before);
            ui.color_changed();
        }
        InputResult::New
    }
}
