use winit::event::KeyEvent;

use crate::ui::{Button, Ui, UiRef, text_input::StateChange};

use super::UiEvent;

pub struct CallbackResult {
    pub rebuild: bool,
}

impl CallbackResult {
    pub const fn new(rebuild: bool) -> CallbackResult {
        CallbackResult { rebuild }
    }

    pub const fn rebuild() -> CallbackResult {
        CallbackResult { rebuild: true }
    }

    pub const fn no_rebuild() -> CallbackResult {
        CallbackResult { rebuild: false }
    }
}

pub struct ButtonContext<'a> {
    pub ui: &'a mut Ui,
    pub element: UiRef,
    pub event: UiEvent,
}

impl<'a> ButtonContext<'a> {
    pub fn new(ui: &'a mut Ui, element: UiRef, event: UiEvent) -> Self {
        Self { ui, element, event }
    }

    pub fn get_button(&mut self) -> &mut Button {
        self.element.get_mut(self.ui).downcast_mut()
    }
}

pub struct TextInputContext<'a> {
    pub ui: &'a mut Ui,
    pub element: UiRef,
    pub event: &'a KeyEvent,
    pub ingore: bool,
    /// The key is used up: the input neither edits with it nor passes it on.
    pub used: bool,
    pub submit: StateChange,
}

impl<'a> TextInputContext<'a> {
    pub fn new(ui: &'a mut Ui, element: UiRef, event: &'a KeyEvent) -> Self {
        Self {
            ui,
            element,
            event,
            ingore: false,
            used: false,
            submit: StateChange::None,
        }
    }
}

pub struct StateChangeCtx<'a> {
    pub ui: &'a mut Ui,
    pub element: UiRef,
    pub change: StateChange,
}

impl<'a> StateChangeCtx<'a> {
    pub fn new(ui: &'a mut Ui, element: UiRef, reason: StateChange) -> Self {
        Self {
            ui,
            element,
            change: reason,
        }
    }
}
