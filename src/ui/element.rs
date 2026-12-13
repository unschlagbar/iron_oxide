use std::{
    borrow::Cow,
    any::{Any, TypeId},
    fmt::{self, Debug},
    ops::Index,
};

use pyronyx::vk::Rect2D;
use winit::{event::KeyEvent, window::CursorIcon};

use super::{BuildContext, Layer, Text, Ui, UiEvent, system::InputResult};
use crate::{
    graphics::{Resources, formats::RGBA, intersect},
    primitives::Vec2,
    ui::{Font, TextInput, Theme, Tooltip, UiRef, build_context::BuildPass, widget::Widget},
};

/// A node in the UI tree. Owns its children and the boxed widget that drives behavior.
pub struct UiElement {
    pub(crate) id: usize,
    #[cfg(ui_ref_check)]
    pub(crate) uid: u64,
    pub name: &'static str,
    pub flags: ElementFlags,
    pub size: Vec2<i16>,
    pub pos: Vec2<f32>,
    pub z_index: i16,
    pub parent: Option<UiRef>,
    pub childs: Vec<Self>,
    /// Written once after the element is placed in the tree; null if the caller does not need a ref.
    pub id_ptr: *mut Option<UiRef>,
    pub tooltip: Option<Box<Tooltip>>,
    pub(crate) widget: Box<dyn Widget>,
}

impl UiElement {
    pub const fn id(&self) -> usize {
        self.id
    }

    pub fn type_of<T: Widget>(&self) -> bool {
        // Through the trait object, never off the box: `Box<dyn Widget>` is
        // itself `Any`, so `self.widget.type_id()` answers with the type id of
        // the *box* and matches nothing anyone can name.
        (self.widget.as_ref() as &dyn Any).type_id() == TypeId::of::<T>()
    }

    pub fn downcast_ref<T: Widget>(&self) -> Option<&T> {
        (self.widget.as_ref() as &dyn Any).downcast_ref::<T>()
    }

    pub fn downcast<T: Widget>(self) -> Option<T> {
        if self.type_of::<T>() {
            let raw = Box::into_raw(self.widget);
            let boxed_t = unsafe { Box::from_raw(raw as *mut T) };
            Some(*boxed_t)
        } else {
            None
        }
    }

    pub fn try_downcast_mut<T: Widget>(&mut self) -> Option<&mut T> {
        (self.widget.as_mut() as &mut dyn Any).downcast_mut::<T>()
    }

    pub fn downcast_mut<T: Widget>(&mut self) -> &mut T {
        (self.widget.as_mut() as &mut dyn Any)
            .downcast_mut::<T>()
            .unwrap()
    }

    pub fn as_ui_ref(&self) -> UiRef {
        UiRef::new_ref(self)
    }

    #[allow(unused)]
    pub fn get_mut<'a>(&self, ui: &'a mut Ui) -> &'a mut UiElement {
        self.as_ui_ref().get_mut(ui)
    }

    pub fn build(&mut self, context: &mut BuildContext) {
        if self.flags.contains(ElementFlags::Disabled) {
            return;
        }

        context.z_index = self.z_index;
        context.element_pos = self.pos;
        context.element_size = Vec2::new(self.size.x as f32, self.size.y as f32);

        let (widget, childs) = (&mut self.widget, &mut self.childs);
        widget.build_layout(childs, context);

        self.pos = context.element_pos;
    }

    #[track_caller]
    pub fn build_size(&mut self, context: &mut BuildContext) {
        if self.flags.contains(ElementFlags::Disabled) {
            return;
        }

        debug_assert_eq!(context.pass, BuildPass::Second);

        if self.flags.contains(ElementFlags::IsFill) {
            self.flags.remove(ElementFlags::IsFill);
        } else {
            return;
        }

        context.z_index = self.z_index;

        let (widget, childs) = (&mut self.widget, &mut self.childs);
        widget.build_size(childs, context);

        self.size = Vec2::new(context.element_size.x as i16, context.element_size.y as i16);
    }

    pub(crate) fn predict_size(&mut self, context: &mut BuildContext) {
        if !self.flags.contains(ElementFlags::Disabled) {
            let widget = &mut self.widget;
            context.is_fill = false;
            widget.predict_size(context);

            if context.is_fill {
                self.flags.set(ElementFlags::IsFill, true);
            } else {
                widget.build_size(&mut self.childs, context);
                self.size = Vec2::new(context.element_size.x as i16, context.element_size.y as i16);
            }
        }
    }

    pub fn get_draw_data(&mut self, resources: &mut Resources, info: DrawInfo) {
        if self.flags.contains(ElementFlags::Disabled)
            || self.flags.contains(ElementFlags::Invisible)
        {
            return;
        }
        let mut inner_info = info.inner(self.z_index);

        let element = UiRef::new(self);
        self.widget.draw_data(element, resources, &mut inner_info);
        if let Some((pos, size)) = self.widget.child_clip(self) {
            inner_info.clip(pos, size);
        }

        for child in &mut self.childs {
            child.get_draw_data(resources, inner_info);
        }
    }

    /// Forwards the event to the widget. Disabled elements still receive `End`/`HoverEnd`
    /// so widgets can clean up hover/pressed state even when disabled mid-interaction.
    pub fn interaction(&mut self, ui: &mut Ui, event: UiEvent) -> InputResult {
        let element = UiRef::new(self);

        if !self.flags.contains(ElementFlags::Disabled)
            || event == UiEvent::End
            || event == UiEvent::HoverEnd
        {
            self.widget.interaction(element, ui, event)
        } else {
            InputResult::None
        }
    }

    pub fn offset_element(&mut self, offset: Vec2<f32>) {
        self.pos += offset;

        if let Some(text) = self.try_downcast_mut::<Text>() {
            text.layout.shift(offset);
        } else if let Some(input) = self.try_downcast_mut::<TextInput>() {
            input.layout.shift(offset);
        }

        for child in &mut self.childs {
            child.offset_element(offset);
        }
    }

    pub fn layer(&self) -> Layer {
        Layer::of_z(self.z_index)
    }

    pub fn is_in(&self, pos: Vec2<i16>) -> bool {
        contains(self.pos, self.size.into_f32(), pos)
    }

    /// Whether this element is `ancestor` or lies inside it.
    pub fn is_inside(&self, ancestor: usize) -> bool {
        let mut at = Some(UiRef::new_ref(self));
        while let Some(element) = at {
            if element.id == ancestor {
                return true;
            }
            at = element.parent;
        }
        false
    }

    /// The clip its ancestors put on it, as `DrawInfo::clip` would build it.
    pub(crate) fn clip_from_ancestors(&self, info: &mut DrawInfo) {
        let mut at = self.parent;
        while let Some(parent) = at {
            let parent = parent.as_ref();
            if let Some((pos, size)) = parent.widget.child_clip(parent) {
                info.clip(pos, size);
            }
            at = parent.parent;
        }
    }

    pub fn get_text(&self) -> Option<&str> {
        self.get_text_at_pos(0)
    }

    pub fn get_text_at_pos(&self, pos: usize) -> Option<&str> {
        let child = self.childs.get(pos)?;
        if let Some(text) = child.downcast_ref::<Text>() {
            Some(&text.text)
        } else {
            None
        }
    }

    pub fn update_hover(&mut self, ui: &mut Ui) -> InputResult {
        if self.flags.contains(ElementFlags::Invisible)
            || self.flags.contains(ElementFlags::Disabled)
        {
            return InputResult::None;
        }

        if self.is_in(ui.cursor_pos) {
            let in_clip = self
                .widget
                .child_clip(self)
                .is_none_or(|(pos, size)| contains(pos, size, ui.cursor_pos));
            if in_clip {
                for child in &mut self.childs {
                    if child.update_hover(ui) == InputResult::New {
                        return InputResult::New;
                    }
                }
            }

            if self.flags.contains(ElementFlags::Transparent) {
                InputResult::None
            } else {
                ui.selection.set_hover(UiRef::new(self));
                InputResult::New
            }
        } else {
            InputResult::None
        }
    }

    /// Handles a hover-related event and bubbles it up the parent chain.
    /// `Move` and `HoverEnd` are not bubbled — only click-like events propagate.
    pub fn handle_hover(&mut self, ui: &mut Ui, event: UiEvent) -> InputResult {
        let element = UiRef::new(self);

        let propagate = event != UiEvent::Move && event != UiEvent::HoverEnd;
        let result = self.widget.interaction(element, ui, event);

        if result == InputResult::New || !propagate {
            return InputResult::New;
        }

        if let Some(mut parent) = self.parent {
            unsafe { parent.as_mut().handle_hover(ui, event) }
        } else {
            InputResult::None
        }
    }

    pub fn handle_key(&mut self, ui: &mut Ui, event: &KeyEvent) -> InputResult {
        let element = UiRef::new(self);
        self.widget.key_event(element, ui, event)
    }

    /// Adds a child to self and returns a weak reference to it
    pub(crate) fn add_child(&mut self, child: UiElement, ui: &mut Ui) -> Option<UiRef> {
        let childs = &mut self.childs;
        let ptr = childs.as_ptr();

        let child = childs.push_mut(child);
        #[cfg(ui_ref_check)]
        super::ref_check::register(child);
        if !child.id_ptr.is_null() {
            unsafe { *child.id_ptr = Some(UiRef::new(child)) };
        }
        let child = UiRef::new(child);

        // if a realloc happens we need to update the child pointers
        if ptr != childs.as_ptr() {
            for child in childs.iter_mut() {
                child.update_ptrs(ui);
            }
        }
        Some(child)
    }

    /// Inserts a child to self and returns a weak reference to it
    pub(crate) fn insert_child(
        &mut self,
        child: UiElement,
        ui: &mut Ui,
        idx: usize,
    ) -> Option<UiRef> {
        let childs = &mut self.childs;
        let ptr = childs.as_ptr();

        childs.insert(idx, child);

        // if a realloc happens we need to update the child pointers
        if ptr != childs.as_ptr() {
            for child in childs.iter_mut() {
                child.update_ptrs(ui);
            }
        } else {
            for child in &mut childs[idx..] {
                child.update_ptrs(ui);
            }
        }

        childs.get_mut(idx).map(UiRef::new)
    }

    /// Removes all pointers that point to the element to prevent invalid dereferencing
    pub(crate) fn remove_residue(&self, ui: &mut Ui) {
        #[cfg(ui_ref_check)]
        super::ref_check::unregister(self.uid);
        ui.cancel(self.id);
        if ui.selection.check_removed(self.id) {
            ui.cursor_icon = CursorIcon::Default;
        }

        for child in &self.childs {
            child.remove_residue(ui);
        }
    }

    pub(crate) fn update_ptrs(&mut self, ui: &mut Ui) {
        #[cfg(ui_ref_check)]
        super::ref_check::register(self);
        ui.update_timer_ptr(UiRef::new(self));
        ui.selection.update_ptr(UiRef::new(self));

        let element = UiRef::new(self);

        for child in &mut self.childs {
            child.parent = Some(element);
        }
    }

    /// Sets id, parent and z-index for all childs
    pub(crate) fn init(&mut self, ui: &Ui) {
        let parent = Some(UiRef::new(self));
        let z_index = self.z_index + 10;
        for child in &mut self.childs {
            #[cfg(ui_ref_check)]
            super::ref_check::register(child);
            if !child.id_ptr.is_null() {
                unsafe { *child.id_ptr = Some(UiRef::new(child)) };
            }

            let id = ui.get_id();
            child.parent = parent;
            child.id = id;
            child.z_index = z_index;
            child.init(ui);
        }
    }

    /// Returns a ref to the child
    /// Searches for childs with the id
    pub fn get_child(&self, id: usize) -> Option<UiRef> {
        for child in &self.childs {
            if child.id == id {
                return Some(child.as_ui_ref());
            } else if let Some(child) = child.get_child(id) {
                return Some(child);
            }
        }
        None
    }

    /// Returns the child at the index
    pub fn child(&self, idx: usize) -> Option<UiRef> {
        self.childs.get(idx).map(UiRef::new_ref)
    }

    pub fn get_child_mut(&mut self, id: usize) -> Option<&mut UiElement> {
        for child in &mut self.childs {
            if child.id == id {
                return Some(child);
            } else if let Some(child) = child.get_child_mut(id) {
                return Some(child);
            }
        }
        None
    }

    pub fn get_child_by_name(&mut self, name: &str) -> Option<&mut UiElement> {
        for child in &mut self.childs {
            if child.name == name {
                return Some(child);
            } else if let Some(child) = child.get_child_by_name(name) {
                return Some(child);
            }
        }
        None
    }

    pub fn from_raw<T: Widget>(
        name: &'static str,
        flags: ElementFlags,
        id_ptr: *mut Option<UiRef>,
        childs: Vec<Self>,
        widget: T,
    ) -> Self {
        Self {
            id: usize::MAX,
            #[cfg(ui_ref_check)]
            uid: super::ref_check::next_uid(),
            name,
            flags,
            size: Vec2::default(),
            pos: Vec2::default(),
            parent: None,
            childs,
            widget: Box::new(widget),
            id_ptr,
            z_index: 0,
            tooltip: None,
        }
    }

    /// Shows `text`, and the `shortcut` that does the same, when the pointer
    /// rests on this element; `shortcut` may be empty.
    pub fn with_tooltip(
        mut self,
        text: impl Into<Cow<'static, str>>,
        shortcut: impl Into<Cow<'static, str>>,
    ) -> Self {
        self.tooltip = Some(Box::new(Tooltip {
            text: text.into(),
            shortcut: shortcut.into(),
        }));
        self
    }

    pub fn disable(&mut self) {
        self.flags.set(ElementFlags::Disabled, true);
    }

    pub fn enable(&mut self) {
        self.flags.remove(ElementFlags::Disabled);
    }
}

fn contains(pos: Vec2<f32>, size: Vec2<f32>, point: Vec2<i16>) -> bool {
    let point = point.into_f32();
    pos <= point && pos.x + size.x >= point.x && pos.y + size.y >= point.y
}

impl Index<usize> for UiElement {
    type Output = UiElement;

    fn index(&self, index: usize) -> &Self::Output {
        &self.childs[index]
    }
}

impl Debug for UiElement {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("UiElement")
            .field("id", &self.id)
            .field("name", &self.name)
            .field("flags", &self.flags)
            .field("size", &self.size)
            .field("pos", &self.pos)
            .finish()
    }
}

bitflags::bitflags! {
    #[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
    pub struct ElementFlags: u8 {
        /// Skipped during draw; still participates in layout and input.
        const Invisible = 0b00000001;
        /// Skipped during draw, layout, and input (except End/HoverEnd cleanup).
        const Disabled = 0b00000010;
        /// Does not capture hover; events fall through to children or siblings.
        const Transparent = 0b00000100;
        /// Set during size prediction when the widget requested fill sizing; cleared after `build_size`.
        const IsFill = 0b00001000;
    }
}

/// Passed down the draw tree; carries clipping, z-range, and global render state.
#[derive(Clone, Copy)]
pub struct DrawInfo<'a> {
    pub clip: Option<Rect2D>,
    pub scale_factor: f32,
    pub z_index: i16,
    pub z_start: i16,
    pub z_end: i16,
    pub font: &'a Font,
    pub theme: &'a Theme,
    /// The opaque fill the element sits on, or ZERO when unknown.
    pub bg: RGBA,
}

impl<'a> DrawInfo<'a> {
    pub fn inner(&self, z_index: i16) -> Self {
        Self {
            clip: self.clip,
            scale_factor: self.scale_factor,
            z_index,
            z_start: self.z_start,
            z_end: self.z_end,
            font: self.font,
            theme: self.theme,
            bg: self.bg,
        }
    }

    /// The fill to draw; one equal to the opaque fill below is skipped so it can't cover borders.
    pub fn fill(&mut self, color: RGBA, shadow: bool) -> RGBA {
        let skip = color.a == 255 && color == self.bg && !shadow;
        match color.a {
            255 => self.bg = color,
            0 => (),
            _ => self.bg = RGBA::ZERO,
        }
        if skip { RGBA::ZERO } else { color }
    }

    /// Clips to the rectangle, within the clip already in place.
    pub fn clip(&mut self, offset: Vec2<f32>, extent: Vec2<f32>) {
        let rect = Rect2D {
            offset: offset.into(),
            extent: extent.into(),
        };
        self.clip = Some(match self.clip {
            Some(outer) => intersect(outer, rect).unwrap_or(Rect2D {
                offset: rect.offset,
                extent: Default::default(),
            }),
            None => rect,
        });
    }
}
