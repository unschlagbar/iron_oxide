use winit::{
    event::{ElementState, KeyEvent, MouseButton},
    keyboard::{Key, NamedKey},
    window::CursorIcon,
};

use super::{BuildContext, UiElement, UiRect, UiUnit};
use crate::{
    graphics::{Resources, formats::RGBA},
    primitives::Vec2,
    ui::{
        ButtonContext, DrawInfo, FlexAxis, QueuedEvent, Shadow, Ui, UiEvent, UiRef,
        container::{BoxStyle, draw_box},
        system::InputResult,
        units::FlexAlign,
        widget::{Focusable, Widget},
    },
};

#[derive(Debug)]
pub struct Button {
    pub margin: UiRect,
    pub padding: UiRect,
    pub width: UiUnit,
    pub height: UiUnit,
    pub color: RGBA,
    pub border_color: RGBA,
    pub border: [u8; 4],
    pub corner: [UiUnit; 4],
    pub shadow: Shadow,
    pub state: ButtonState,
    pub callback: Option<fn(ButtonContext)>,
    /// Requests the pointer cursor on hover
    pub cursor: CursorIcon,
    pub message: u16,
}

impl Widget for Button {
    fn build_layout(&mut self, childs: &mut [UiElement], context: &mut BuildContext) {
        let margin = self.margin.size(context);
        let padding = self.padding.size(context);

        let size = context.element_size;

        let pos =
            context.pos_child(FlexAlign::default(), Vec2::zero()) + self.margin.start(context);
        let child_start = pos + self.padding.start(context);

        let mut child_ctx = context.child(
            size - padding,
            child_start,
            FlexAxis::Horizontal,
            FlexAlign::Start,
        );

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
            FlexAxis::Horizontal,
            FlexAlign::Start,
        );

        for child in &mut *childs {
            child.predict_size(&mut child_ctx);
        }

        child_ctx.next();

        // Size must be defined in order to work
        //if any element depends on parent size while parent size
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

    fn interaction(&mut self, element: UiRef, ui: &mut Ui, event: UiEvent) -> InputResult {
        if self.state == ButtonState::Disabled && !ui.selection.is_captured(element) {
            return InputResult::New;
        }

        let mut result = InputResult::New;

        let old_state = self.state;
        let is_in = element.is_in(ui.cursor_pos);

        if is_in {
            ui.push_event(QueuedEvent::new(&element, event, self.message));
        }

        match event {
            UiEvent::Press(MouseButton::Left) => {
                self.state = ButtonState::Pressed;
                ui.selection.set_capture(element);
            }
            UiEvent::Release(MouseButton::Left) => {
                if is_in {
                    self.state = ButtonState::Hovered;
                } else {
                    self.state = ButtonState::Normal;
                }
            }
            UiEvent::Move => {
                if self.state == ButtonState::Normal {
                    self.state = ButtonState::Hovered;
                }
            }
            UiEvent::HoverEnd => {
                result = InputResult::None;
                self.state = ButtonState::Normal;
            }
            _ => return InputResult::None,
        }

        if self.state != ButtonState::Normal && is_in {
            ui.cursor_icon = self.cursor;
        }

        if let Some(call) = self.callback
            && old_state != self.state
        {
            let context = ButtonContext { ui, element, event };
            call(context);
        }

        result
    }

    /// Space or Enter on a focused button clicks it: the same `Press` and
    /// `Release` a click sends.
    fn key_event(&mut self, element: UiRef, ui: &mut Ui, event: &KeyEvent) -> InputResult {
        let activates = matches!(
            event.logical_key,
            Key::Named(NamedKey::Space | NamedKey::Enter)
        );
        if self.state == ButtonState::Disabled || !activates {
            return InputResult::None;
        }
        if event.state == ElementState::Pressed && !event.repeat {
            for event in [
                UiEvent::Press(MouseButton::Left),
                UiEvent::Release(MouseButton::Left),
            ] {
                ui.push_event(QueuedEvent::new(&element, event, self.message));
            }
            if let Some(call) = self.callback {
                let event = UiEvent::Release(MouseButton::Left);
                call(ButtonContext { ui, element, event });
            }
        }
        InputResult::New
    }

    fn focusable(&self) -> Focusable {
        match self.state {
            ButtonState::Disabled => Focusable::No,
            _ => Focusable::Ring,
        }
    }
}

impl Default for Button {
    fn default() -> Self {
        Self {
            margin: UiRect::default(),
            padding: UiRect::px(5.0),
            width: UiUnit::Px(100.0),
            height: UiUnit::Px(100.0),
            color: RGBA::DARKGREY,
            border_color: RGBA::GREEN,
            border: [0; 4],
            corner: [UiUnit::Px(5.0); 4],
            shadow: Shadow::default(),
            state: ButtonState::default(),
            callback: None,
            cursor: CursorIcon::Pointer,
            message: 0,
        }
    }
}

#[derive(PartialEq, Debug, Clone, Copy, Default)]
pub enum ButtonState {
    #[default]
    Normal,
    Hovered,
    Pressed,
    Disabled,
}
