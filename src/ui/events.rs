use std::time::Instant;

use winit::event::{ElementState, MouseButton, MouseScrollDelta};

use crate::ui::{Ui, UiElement, UiRef};

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum UiEvent {
    /// Touch arrives as the left button.
    Press(MouseButton),
    Release(MouseButton),
    Move,
    /// Raw pointer motion in device units, sent to the captured element while
    /// the application holds a pointer lock; see [`Ui::request_pointer_lock`].
    ///
    /// [`Ui::request_pointer_lock`]: crate::ui::Ui::request_pointer_lock
    Motion(f64, f64),
    Scroll(MouseScrollDelta),
    HoverEnd,
    /// The captured element loses the pointer without a release, e.g. when
    /// the window loses focus; see [`Ui::cancel_capture`].
    ///
    /// [`Ui::cancel_capture`]: crate::ui::Ui::cancel_capture
    CaptureLost,
    /// The element loses the keyboard focus.
    End,
    /// The element got the keyboard focus from Tab.
    Focus,
    Submit,
    UnFocus,
    TextInput,
    Value(ValueChange),
    /// A checkbox or switch was set.
    Toggle(bool),
    /// An option of a segmented control or dropdown was chosen, by index.
    Choice(usize),
    /// A menu item was chosen, by its id.
    Menu(u16),
    /// A row of a tree list was folded or opened, by its index among all rows.
    Fold { row: usize, folded: bool },
    /// A row of a list was dragged to another place: its index among all
    /// rows, and the one it has once it is there. The list keeps its rows
    /// until the application gives it the new ones.
    MoveRow { row: usize, to: usize },
    /// The file dialog chose a file; [`Ui::take_chosen_file`] has it.
    ///
    /// [`Ui::take_chosen_file`]: crate::ui::Ui::take_chosen_file
    FileChosen,
}

/// A value being changed by dragging or typing. Every `Begin` is followed by
/// `Preview`s and then exactly one `Commit` or `Cancel`, so the application
/// can show the change live and record it once.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ValueChange {
    /// The value before the change.
    Begin(f64),
    Preview(f64),
    Commit(f64),
    /// The value from `Begin`, restored.
    Cancel(f64),
}

impl UiEvent {
    pub const fn is_primary_press(&self) -> bool {
        matches!(self, Self::Press(MouseButton::Left))
    }

    /// The left button ending a capture.
    pub const fn is_primary_release(&self) -> bool {
        matches!(self, Self::Release(MouseButton::Left))
    }
}

impl From<(ElementState, MouseButton)> for UiEvent {
    fn from((state, button): (ElementState, MouseButton)) -> Self {
        match state {
            ElementState::Pressed => Self::Press(button),
            ElementState::Released => Self::Release(button),
        }
    }
}

#[derive(Debug)]
pub struct Timer {
    pub element: UiRef,
    pub at: Instant,
}

#[derive(Debug)]
pub struct QueuedEvent {
    pub element_id: usize,
    pub element_ref: UiRef,
    pub element_name: &'static str,
    pub event: UiEvent,
    pub message: u16,
}

impl QueuedEvent {
    pub fn new(element: &UiElement, event: UiEvent, message: u16) -> Self {
        Self {
            element_id: element.id,
            element_ref: element.as_ui_ref(),
            element_name: element.name,
            event,
            message,
        }
    }
}

/// Where a widget's reports go.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Recipient {
    /// To the application, with this message.
    App { message: u16 },
    /// To this element's widget, once the input that caused the report is
    /// done; see [`Ui::deliver`].
    Element(usize),
}

impl Recipient {
    /// The element `owner` if there is one, else the application.
    pub fn of(message: u16, owner: Option<usize>) -> Self {
        match owner {
            Some(id) => Self::Element(id),
            None => Self::App { message },
        }
    }

    pub fn send(self, ui: &mut Ui, from: &UiElement, event: UiEvent) {
        match self {
            Self::App { message } => ui.push_event(QueuedEvent::new(from, event, message)),
            Self::Element(id) => ui.deliver(id, event),
        }
    }
}
