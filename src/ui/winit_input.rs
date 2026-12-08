use winit::{
    dpi::PhysicalPosition,
    event::{MouseButton, TouchPhase, WindowEvent},
    window::{CursorIcon, Window},
};

use crate::{
    primitives::Vec2,
    ui::{
        Ui, UiEvent,
        system::{InputResult, KeyModifiers},
    },
};

impl Ui {
    /// The cursor moved to `position`, in physical pixels. The same as a
    /// `CursorMoved` event, for callers that coalesce or synthesize moves.
    pub fn pointer_moved(&mut self, position: PhysicalPosition<f64>) -> InputResult {
        if self.pointer_locked() {
            return InputResult::None;
        }
        self.cursor_icon = CursorIcon::Default;
        self.handle_input(position.into(), UiEvent::Move)
    }

    /// Feeds a window event to the tree. Never requests a redraw: the caller
    /// checks [`Ui::is_dirty`] and decides when to draw.
    pub fn window_event(&mut self, event: &WindowEvent, window: &Window) -> InputResult {
        if matches!(event, WindowEvent::MouseInput { .. }) {
            self.cursor_icon = CursorIcon::Default;
        }

        let result = match event {
            WindowEvent::CursorMoved {
                device_id: _,
                position,
            } => self.pointer_moved(*position),
            WindowEvent::CursorLeft { device_id: _ } => {
                self.clear_hover();
                InputResult::None
            }
            WindowEvent::MouseWheel {
                device_id: _,
                delta,
                phase: _,
            } => self.handle_input(self.cursor_pos, UiEvent::Scroll(*delta)),
            WindowEvent::MouseInput {
                device_id: _,
                state,
                button,
            } => self.handle_input(self.cursor_pos, (*state, *button).into()),
            //Todo! Implement
            WindowEvent::Touch(touch) => match touch.phase {
                TouchPhase::Started => {
                    self.cursor_pos = touch.location.into();
                    self.handle_input(self.cursor_pos, UiEvent::Move);
                    self.handle_input(self.cursor_pos, UiEvent::Press(MouseButton::Left))
                }
                TouchPhase::Ended => {
                    let result =
                        self.handle_input(self.cursor_pos, UiEvent::Release(MouseButton::Left));
                    self.cursor_pos = Vec2::new(-1, -1);
                    self.clear_hover();
                    result
                }
                TouchPhase::Cancelled => {
                    self.cursor_pos = Vec2::new(-1, -1);
                    self.handle_input(self.cursor_pos, UiEvent::Release(MouseButton::Left))
                }
                TouchPhase::Moved => {
                    self.cursor_pos = touch.location.into();
                    self.handle_input(self.cursor_pos, UiEvent::Move)
                }
            },
            WindowEvent::KeyboardInput {
                device_id: _,
                event,
                is_synthetic: _,
            } => self.key_input(event),
            // Tracked on their own event rather than read off a key press:
            // winit reports a modifier's state, not a keystroke, and a shortcut
            // needs to know what is held while an unrelated key is pressed.
            WindowEvent::ModifiersChanged(modifiers) => {
                let state = modifiers.state();
                self.modifiers = KeyModifiers::empty();
                self.modifiers.set(KeyModifiers::Shift, state.shift_key());
                self.modifiers.set(KeyModifiers::Ctrg, state.control_key());
                self.modifiers.set(KeyModifiers::Alt, state.alt_key());
                InputResult::None
            }
            WindowEvent::ScaleFactorChanged {
                scale_factor,
                inner_size_writer: _,
            } => {
                self.set_scale_factor(*scale_factor as f32);
                InputResult::New
            }
            _ => InputResult::None,
        };

        self.apply_cursor(window);
        result
    }

    /// Hover can also change during `update`, so call this after drawing too.
    pub fn apply_cursor(&mut self, window: &Window) {
        if self.cursor_icon != self.current_cursor_icon {
            window.set_cursor(self.cursor_icon);
            self.current_cursor_icon = self.cursor_icon;
        }
    }
}
