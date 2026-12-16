use std::{any::Any, time::Instant};

use winit::event::KeyEvent;

use crate::{
    graphics::Resources,
    primitives::Vec2,
    ui::{
        BuildContext, InputResult, Tooltip, Ui, UiElement, UiEvent, UiRef,
        element::{DrawInfo, ElementFlags},
    },
};

#[allow(unused)]
pub trait Widget: Any + 'static {
    fn build_layout(&mut self, childs: &mut [UiElement], context: &mut BuildContext) {}

    fn build_size(&mut self, childs: &mut [UiElement], context: &mut BuildContext) {}

    fn predict_size(&mut self, context: &mut BuildContext) {}

    fn draw_data(&mut self, element: UiRef, resources: &mut Resources, info: &mut DrawInfo) {}

    /// The rectangle, as position and size, outside of which its children are
    /// neither drawn nor hit.
    fn child_clip(&self, element: &UiElement) -> Option<(Vec2<f32>, Vec2<f32>)> {
        None
    }

    fn interaction(&mut self, element: UiRef, ui: &mut Ui, event: UiEvent) -> InputResult {
        InputResult::None
    }

    fn key_event(&mut self, element: UiRef, ui: &mut Ui, event: &KeyEvent) -> InputResult {
        InputResult::None
    }

    /// Runs once a deadline set with [`Ui::schedule`] is reached. Returns the
    /// next deadline, or `None` to stop.
    fn tick(&mut self, element: UiRef, ui: &mut Ui, now: Instant) -> Option<Instant> {
        None
    }

    /// Whether Tab can give this element the keyboard focus. It then gets
    /// `UiEvent::Focus`, its keys, and `UiEvent::End` when the focus leaves.
    fn focusable(&self) -> Focusable {
        Focusable::No
    }

    /// A tooltip of the part of it at `at` (a list's row), with a key that
    /// names that part; it goes before the element's own
    /// (`UiElement::with_tooltip`). A widget that has them calls
    /// `Ui::tooltip_hover` when the part under the pointer changes.
    fn tooltip_at(&self, element: &UiElement, at: Vec2<f32>) -> Option<(usize, Tooltip)> {
        None
    }
}

/// How an element takes the keyboard focus.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Focusable {
    No,
    /// The ui draws a ring around it while the focus came from the keyboard.
    Ring,
    /// It shows the focus itself, with a caret.
    Caret,
}

pub trait ElementBuilder: Default + Widget + Sized + 'static {
    fn wrap_childs(self, name: &'static str, childs: Vec<UiElement>) -> UiElement {
        UiElement {
            id: usize::MAX,
            #[cfg(ui_ref_check)]
            uid: super::ref_check::next_uid(),
            name,
            flags: ElementFlags::default(),
            size: Vec2::default(),
            pos: Vec2::default(),
            parent: None,
            childs,
            widget: Box::new(self),
            id_ptr: std::ptr::null_mut(),
            z_index: 0,
            tooltip: None,
        }
    }

    fn wrap_childs_transparent(self, name: &'static str, childs: Vec<UiElement>) -> UiElement {
        UiElement {
            id: usize::MAX,
            #[cfg(ui_ref_check)]
            uid: super::ref_check::next_uid(),
            name,
            flags: ElementFlags::Transparent,
            size: Vec2::default(),
            pos: Vec2::default(),
            parent: None,
            childs,
            widget: Box::new(self),
            id_ptr: std::ptr::null_mut(),
            z_index: 0,
            tooltip: None,
        }
    }

    fn wrap_name(self, name: &'static str) -> UiElement {
        self.wrap_childs(name, Vec::new())
    }

    fn wrap(self) -> UiElement {
        self.wrap_childs("", Vec::new())
    }

    fn wrap_flags(self, name: &'static str, flags: ElementFlags) -> UiElement {
        UiElement {
            id: usize::MAX,
            #[cfg(ui_ref_check)]
            uid: super::ref_check::next_uid(),
            name,
            flags,
            size: Vec2::default(),
            pos: Vec2::default(),
            parent: None,
            childs: Vec::new(),
            widget: Box::new(self),
            id_ptr: std::ptr::null_mut(),
            z_index: 0,
            tooltip: None,
        }
    }

    fn wrap_transparent(self, name: &'static str) -> UiElement {
        self.wrap_childs_transparent(name, Vec::new())
    }
}

impl<T: Default + Widget + Sized + 'static> ElementBuilder for T {}

#[macro_export]
macro_rules! node {
    // --- Einstieg ---
    ($widget:expr $(, $($rest:tt)*)?) => {
        node!(@parse
            widget  = $widget,
            name    = "",
            flags   = iron_oxide::ui::ElementFlags::default(),
            id_ptr  = std::ptr::null_mut(),
            children = [],
            $($($rest)*, )?
        )
    };

    // --- Basisregel (rohe Kinder) ---
    (@parse
        widget   = $widget:expr,
        name     = $name:expr,
        flags    = $flags:expr,
        id_ptr   = $id_ptr:expr,
        children = [$($children:expr),*],
    ) => {
        iron_oxide::ui::UiElement::from_raw(
            $name,
            $flags,
            $id_ptr,
            vec![$($children),*],
            $widget,
        )
    };

    // --- Basisregel (Vec-Modus) ---
    (@vec
        widget = $widget:expr,
        name   = $name:expr,
        flags  = $flags:expr,
        id_ptr = $id_ptr:expr,
        vec    = $vec:expr,
    ) => {
        iron_oxide::ui::UiElement::from_raw(
            $name,
            $flags,
            $id_ptr,
            $vec,
            $widget,
        )
    };

    // --- out(&mut ref) → id_ptr setzen (parse-Modus) ---
    (@parse
        widget   = $widget:expr,
        name     = $name:expr,
        flags    = $flags:expr,
        id_ptr   = $_old:expr,
        children = [$($children:expr),*],
        out($ptr:expr), $($rest:tt)*
    ) => {
        node!(@parse
            widget   = $widget,
            name     = $name,
            flags    = $flags,
            id_ptr   = $ptr,
            children = [$($children),*],
            $($rest)*
        )
    };

    // --- out(&mut ref) → id_ptr setzen (vec-Modus) ---
    (@vec
        widget = $widget:expr,
        name   = $name:expr,
        flags  = $flags:expr,
        id_ptr = $_old:expr,
        vec    = $vec:expr,
        out($ptr:expr), $($rest:tt)*
    ) => {
        node!(@vec
            widget = $widget,
            name   = $name,
            flags  = $flags,
            id_ptr = $ptr,
            vec    = $vec,
            $($rest)*
        )
    };

    // --- vec(n) → Vec::with_capacity(n) ---
    (@parse
        widget   = $widget:expr,
        name     = $name:expr,
        flags    = $flags:expr,
        id_ptr   = $id_ptr:expr,
        children = [],
        vec($vec:expr), $($rest:tt)*
    ) => {
        node!(@vec
            widget = $widget,
            name   = $name,
            flags  = $flags,
            id_ptr = $id_ptr,
            vec    = $vec,
            $($rest)*
        )
    };

    // --- String-Literal → name (parse-Modus) ---
    (@parse
        widget   = $widget:expr,
        name     = $_old_name:expr,
        flags    = $flags:expr,
        id_ptr   = $id_ptr:expr,
        children = [$($children:expr),*],
        $name:literal, $($rest:tt)*
    ) => {
        node!(@parse
            widget   = $widget,
            name     = $name,
            flags    = $flags,
            id_ptr   = $id_ptr,
            children = [$($children),*],
            $($rest)*
        )
    };

    // --- String-Literal → name (vec-Modus) ---
    (@vec
        widget = $widget:expr,
        name   = $_old_name:expr,
        flags  = $flags:expr,
        id_ptr = $id_ptr:expr,
        vec    = $vec:expr,
        $name:literal, $($rest:tt)*
    ) => {
        node!(@vec
            widget = $widget,
            name   = $name,
            flags  = $flags,
            id_ptr = $id_ptr,
            vec    = $vec,
            $($rest)*
        )
    };

    // --- name(expr) → name (parse-Modus) ---
    (@parse
        widget   = $widget:expr,
        name     = $_old_name:expr,
        flags    = $flags:expr,
        id_ptr   = $id_ptr:expr,
        children = [$($children:expr),*],
        name($name:expr), $($rest:tt)*
    ) => {
        node!(@parse
            widget   = $widget,
            name     = $name,
            flags    = $flags,
            id_ptr   = $id_ptr,
            children = [$($children),*],
            $($rest)*
        )
    };

    // --- name(expr) → name (vec-Modus) ---
    (@vec
        widget = $widget:expr,
        name   = $_old_name:expr,
        flags  = $flags:expr,
        id_ptr = $id_ptr:expr,
        vec    = $vec:expr,
        name($name:expr), $($rest:tt)*
    ) => {
        node!(@vec
            widget = $widget,
            name   = $name,
            flags  = $flags,
            id_ptr = $id_ptr,
            vec    = $vec,
            $($rest)*
        )
    };

    // --- flags(...) → flags (parse-Modus) ---
    (@parse
        widget   = $widget:expr,
        name     = $name:expr,
        flags    = $_old_flags:expr,
        id_ptr   = $id_ptr:expr,
        children = [$($children:expr),*],
        flags($new_flags:expr), $($rest:tt)*
    ) => {
        node!(@parse
            widget   = $widget,
            name     = $name,
            flags    = $new_flags,
            id_ptr   = $id_ptr,
            children = [$($children),*],
            $($rest)*
        )
    };

    // --- flags(...) → flags (vec-Modus) ---
    (@vec
        widget = $widget:expr,
        name   = $name:expr,
        flags  = $_old_flags:expr,
        id_ptr = $id_ptr:expr,
        vec    = $vec:expr,
        flags($new_flags:expr), $($rest:tt)*
    ) => {
        node!(@vec
            widget = $widget,
            name   = $name,
            flags  = $new_flags,
            id_ptr = $id_ptr,
            vec    = $vec,
            $($rest)*
        )
    };

    // --- Ausdruck → Kind-Element (parse-Modus) ---
    (@parse
        widget   = $widget:expr,
        name     = $name:expr,
        flags    = $flags:expr,
        id_ptr   = $id_ptr:expr,
        children = [$($children:expr),*],
        $child:expr, $($rest:tt)*
    ) => {
        node!(@parse
            widget   = $widget,
            name     = $name,
            flags    = $flags,
            id_ptr   = $id_ptr,
            children = [$($children,)* $child],
            $($rest)*
        )
    };
}
