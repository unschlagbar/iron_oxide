//! Keyboard focus: where keys go, Tab between the elements that take the
//! focus, and the ring that shows it.

use winit::{
    event::{ElementState, KeyEvent},
    keyboard::{Key, NamedKey},
};

use crate::ui::style::line_px;
use crate::{
    graphics::{Resources, formats::RGBA},
    primitives::Vec2,
    ui::{
        DrawInfo, ElementFlags, InputResult, KeyModifiers, Layer, Ui, UiElement, UiEvent, UiRef,
        materials::{MatType, UiInstance},
        widget::Focusable,
    },
};

/// Ring width and its gap to the element, in logical pixels.
const RING_WIDTH: f32 = 2.0;
const RING_GAP: f32 = 2.0;
const RING_CORNER: f32 = 5.0;

impl Ui {
    /// Routes a key: to the innermost open menu, else to the focused element,
    /// else to the element holding the pointer. Tab that none of them used
    /// moves the focus (from nothing only with `tab_enters_focus`). While the file dialog is open, it gets what they did
    /// not use, and nothing passes it. Returns `None` for a key nothing used,
    /// which then belongs to the application.
    pub(crate) fn key_input(&mut self, event: &KeyEvent) -> InputResult {
        if event.state == ElementState::Pressed {
            self.hide_tooltip();
        }
        let target = self
            .top_menu()
            .or(self.selection.focused.map(|f| f.as_ui_ref()))
            .or(self.selection.captured.map(|c| c.as_ui_ref()));
        let mut result = match target {
            Some(mut element) => unsafe { element.as_mut() }.handle_key(self, event),
            None => InputResult::None,
        };
        if result.is_none()
            && let Some(mut dialog) = self.dialog()
        {
            result = unsafe { dialog.as_mut() }.handle_key(self, event);
        }

        if result.is_none()
            && event.state == ElementState::Pressed
            && event.logical_key == Key::Named(NamedKey::Tab)
            && !self
                .modifiers
                .intersects(KeyModifiers::Ctrl | KeyModifiers::Alt)
            && self.top_menu().is_none()
            && (self.tab_enters_focus || self.selection.focused.is_some())
        {
            self.focus_next(self.modifiers.contains(KeyModifiers::Shift));
            result = InputResult::New;
        }
        self.settle();
        result
    }

    /// Moves the focus to the next element that takes it, in tree order, or
    /// the previous one with `backwards`. Wraps around at either end.
    pub fn focus_next(&mut self, backwards: bool) {
        let mut order = Vec::new();
        for layer in Layer::ALL {
            for root in self.elements.iter_mut().filter(|e| e.layer() == layer) {
                collect_focusable(root, &mut order);
            }
        }
        if order.is_empty() {
            return;
        }

        let current = self.selection.focused.and_then(|focused| {
            // A focused element inside a focusable one, such as the text of a
            // number field, stands at its container's place.
            let mut at = Some(focused.as_ui_ref());
            while let Some(element) = at {
                if let Some(i) = order.iter().position(|e| e.id == element.id) {
                    return Some(i);
                }
                at = element.parent;
            }
            None
        });
        let next = match (current, backwards) {
            (Some(i), false) => (i + 1) % order.len(),
            (Some(i), true) => (i + order.len() - 1) % order.len(),
            (None, false) => 0,
            (None, true) => order.len() - 1,
        };

        let target = order[next];
        self.focus_visible = true;
        self.scroll_into_view(target);
        self.focus(target);
    }

    /// Gives `element` the focus as Tab would, without showing the ring: a
    /// number field starts typing.
    pub fn focus(&mut self, mut element: UiRef) {
        self.set_focus(element);
        unsafe { element.as_mut() }.interaction(self, UiEvent::Focus);
        self.color_changed();
    }

    /// The ring around the focused element, while the focus came from the
    /// keyboard.
    pub(crate) fn draw_focus_ring(&self, resources: &mut Resources, info: DrawInfo) {
        let Some(focused) = &self.selection.focused else {
            return;
        };
        let element = focused.as_ref();
        if !self.focus_visible || element.widget.focusable() != Focusable::Ring {
            return;
        }
        let scale = self.scale_factor;
        let mut info = DrawInfo {
            layer: element.layer(),
            ..info
        };
        element.clip_from_ancestors(&mut info);
        let gap = (RING_GAP * scale).round() as i16;
        let width = line_px(RING_WIDTH, scale) as u8;
        resources.ui.add(
            MatType::Basic,
            UiInstance {
                color: RGBA::ZERO,
                border_color: self.theme.colors.focus,
                border: [width; 4],
                pos: element.pos.into_i16() - Vec2::new(gap, gap),
                size: element.size + Vec2::new(gap * 2, gap * 2),
                corner: (RING_CORNER * scale) as u16 + gap as u16,
            },
            &info,
        );
    }
}

fn collect_focusable(element: &mut UiElement, out: &mut Vec<UiRef>) {
    if element
        .flags
        .intersects(ElementFlags::Disabled | ElementFlags::Invisible)
    {
        return;
    }
    if !element.flags.contains(ElementFlags::Transparent)
        && element.widget.focusable() != Focusable::No
    {
        out.push(UiRef::new(element));
        return;
    }
    for child in &mut element.childs {
        collect_focusable(child, out);
    }
}
