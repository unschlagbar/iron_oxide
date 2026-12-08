use std::time::{Duration, Instant};

use crate::{
    primitives::Vec2,
    ui::{UiElement, UiRef},
};

/// Scroll events closer together than this are one gesture, which stays
/// with the area that took its first step.
const SCROLL_GESTURE: Duration = Duration::from_millis(250);

#[derive(Default, Debug)]
pub(crate) struct Selection {
    /// Represents the element the cursor points at
    pub hovered: Option<Select>,
    /// Receives all inputs
    pub focused: Option<Select>,
    /// Blocks all other interactions
    pub captured: Option<Select>,
    /// The scroll area the running scroll gesture belongs to, and when it last
    /// got a step.
    pub scrolling: Option<(Select, Instant)>,
}
impl Selection {
    pub fn update_ptr(&mut self, element: UiRef) {
        if let Some(hovered) = &mut self.hovered {
            hovered.update_ptr(element);
        }

        if let Some(focused) = &mut self.focused {
            focused.update_ptr(element);
        }

        if let Some(captured) = &mut self.captured {
            captured.update_ptr(element);
        }

        if let Some((scrolling, _)) = &mut self.scrolling {
            scrolling.update_ptr(element);
        }
    }

    /// Ties the running scroll gesture to `element`.
    pub fn latch_scroll(&mut self, element: UiRef) {
        self.scrolling = Some((Select::new(element), Instant::now()));
    }

    /// The area the running scroll gesture belongs to, while the cursor is
    /// still over it. Each call counts as a step of the gesture.
    pub fn scroll_latch(&mut self, cursor: Vec2<i16>) -> Option<Select> {
        let now = Instant::now();
        match &mut self.scrolling {
            Some((element, at)) if now - *at < SCROLL_GESTURE && element.as_ref().is_in(cursor) => {
                *at = now;
                Some(*element)
            }
            _ => {
                self.scrolling = None;
                None
            }
        }
    }

    pub fn get_hovered(&mut self) -> Option<&mut UiElement> {
        self.hovered.as_mut().map(|x| x.as_mut())
    }

    pub fn set_hover(&mut self, element: UiRef) {
        self.hovered = Some(Select::new(element));
    }

    pub fn set_capture(&mut self, element: UiRef) {
        self.captured = Some(Select::new(element));
    }

    pub fn is_captured(&mut self, element: UiRef) -> bool {
        if let Some(capture) = self.captured
            && capture.id == element.id
        {
            true
        } else {
            false
        }
    }

    pub fn check_removed(&mut self, id: usize) -> bool {
        let was_hover;

        if let Some(hovered) = &self.hovered
            && hovered.id == id
        {
            self.hovered = None;
            was_hover = true;
        } else {
            was_hover = false;
        }

        if let Some(focused) = &self.focused
            && focused.id == id
        {
            self.focused = None;
        }

        if let Some(captured) = &self.captured
            && captured.id == id
        {
            self.captured = None;
        }

        if let Some((scrolling, _)) = &self.scrolling
            && scrolling.id == id
        {
            self.scrolling = None;
        }

        was_hover
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Select {
    ptr: UiRef,
    id: usize,
}

impl Select {
    pub(crate) fn new(element: UiRef) -> Self {
        Self {
            id: element.as_ref().id,
            ptr: element,
        }
    }

    pub(crate) fn update_ptr(&mut self, element: UiRef) {
        if self.id == element.id {
            self.ptr = element;
        }
    }

    pub(crate) fn as_mut<'b>(&mut self) -> &'b mut UiElement {
        unsafe { self.ptr.as_mut() }
    }

    pub(crate) fn as_ref(&self) -> &UiElement {
        self.ptr.as_ref()
    }

    pub(crate) const fn as_ui_ref(&self) -> UiRef {
        self.ptr
    }
}

impl PartialEq for Select {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}
