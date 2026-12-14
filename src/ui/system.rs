use bitflags::bitflags;
use pyronyx::vk;
use std::{
    collections::VecDeque,
    ops::Range,
    ptr,
    rc::Rc,
    sync::atomic::{AtomicUsize, Ordering},
    time::{Duration, Instant},
};
use winit::window::CursorIcon;

use super::{BuildContext, Canvas, Font, Layer, Theme, UiElement, UiEvent};
use crate::{
    graphics::{Resources, VkBase, formats::RGBA},
    primitives::Vec2,
    ui::{
        DrawInfo, ElementFlags, QueuedEvent, UiRef,
        events::Timer,
        popup::{Popups, TOOLTIP_DELAY},
        selection::{Select, Selection},
    },
};

pub struct Ui {
    pub size: Vec2<f32>,
    pub scale_factor: f32,
    pub cursor_pos: Vec2<i16>,

    /// Set of common modifiers for input events
    pub modifiers: KeyModifiers,

    /// Target Cursor.
    /// Should only be used from hovered Elements
    pub cursor_icon: CursorIcon,
    /// current Cursor.
    pub current_cursor_icon: CursorIcon,

    pub font: Rc<Font>,
    pub(crate) theme: Theme,
    pub visible: bool,
    pub(crate) dirty: DirtyFlags,
    /// A root above the base layer was added and may cover the hovered
    /// element: the next input runs the hover test.
    pub(crate) recheck_hover: bool,
    /// Content moved under the cursor, as a scroll does: the hover test runs
    /// right after the event.
    pub(crate) rehover: bool,

    // Check all this before removing a Node!
    // If not checked this will result in undefined behavior!
    pub(crate) selection: Selection,
    /// The focus came from the keyboard, so it is shown with a ring.
    pub(crate) focus_visible: bool,
    pub(crate) popups: Popups,
    /// How long the pointer rests on an element before its tooltip shows.
    pub tooltip_delay: Duration,
    /// Whether Tab with nothing focused focuses the first element; when
    /// false, such a Tab belongs to the application.
    pub tab_enters_focus: bool,
    /// Events for the application, oldest first; see [`Ui::pop_event`].
    events: VecDeque<QueuedEvent>,
    /// At most one per element; see [`Ui::schedule`].
    timers: Vec<Timer>,
    /// Reports for elements, delivered by [`Ui::settle`]; see [`Ui::deliver`].
    reports: Vec<(usize, UiEvent)>,
    pointer_lock: PointerLock,

    pub(crate) id_gen: AtomicUsize,
    pub(crate) elements: Vec<UiElement>,
    /// Roots laid out over an element of another root; see [`Ui::place_over`].
    anchors: Vec<Anchor>,
}

/// Lays the roots in `roots` that `keep` takes out in `context`.
fn lay_out(context: &mut BuildContext, roots: &mut [UiElement], keep: impl Fn(&UiElement) -> bool) {
    for root in roots.iter_mut().filter(|root| keep(root)) {
        root.predict_size(context);
    }
    context.next();
    for root in roots.iter_mut().filter(|root| keep(root)) {
        root.build_size(context);
    }
    context.used_main = 0.0;
    context.used_cross = 0.0;
    for root in roots.iter_mut().filter(|root| keep(root)) {
        root.build(context);
    }
}

#[derive(Clone, Copy)]
struct Anchor {
    root: usize,
    over: &'static str,
}

impl Ui {
    pub fn create(visible: bool, font: Rc<Font>, theme: Theme) -> Self {
        Self {
            size: Vec2::zero(),
            scale_factor: 1.0,
            cursor_pos: Vec2::default(),

            modifiers: KeyModifiers::default(),

            font,
            theme,
            visible,
            dirty: DirtyFlags::Layout,
            recheck_hover: false,
            rehover: false,

            cursor_icon: CursorIcon::Default,
            current_cursor_icon: CursorIcon::Default,

            selection: Selection::default(),
            focus_visible: false,
            popups: Popups::default(),
            tooltip_delay: TOOLTIP_DELAY,
            tab_enters_focus: true,
            events: VecDeque::new(),
            timers: Vec::new(),
            reports: Vec::new(),
            pointer_lock: PointerLock::Off,

            // 0 is reserved for invalid UiRef
            id_gen: AtomicUsize::new(1),
            elements: Vec::new(),
            anchors: Vec::new(),
        }
    }

    /// Adds a root element. Roots draw in their layer's order, and within a
    /// layer in the order they were added.
    pub fn add_child_to_root(&mut self, mut element: UiElement, layer: Layer) -> UiRef {
        if layer != Layer::Base {
            self.recheck_hover = true;
        }
        element.id = self.get_id();
        element.z_index = layer.root_z();
        element.parent = None;

        let ptr = self.elements.as_ptr();
        let pushed = self.elements.push_mut(element);
        #[cfg(ui_ref_check)]
        super::ref_check::register(pushed);
        let mut element = UiRef::new(pushed);
        // A realloc moves every root element, so their childs' parent pointers must follow.
        if ptr != self.elements.as_ptr() {
            let elements = unsafe { &mut *(self.elements.as_mut_slice() as *mut [UiElement]) };
            for moved in elements {
                moved.update_ptrs(self);
            }
        }
        unsafe { element.as_mut().init(self) };

        self.layout_changed();
        element
    }

    fn element_to_ref<T: Into<Element>>(&mut self, element: T) -> Option<UiRef> {
        match element.into() {
            Element::Id(id) => self.get_element(id),
            Element::Ref(ui_ref) => Some(ui_ref),
        }
    }

    pub fn add_child<T: Into<Element>>(
        &mut self,
        mut child: UiElement,
        parent: T,
    ) -> Option<UiRef> {
        let mut parent = self.element_to_ref(parent)?;

        child.id = self.get_id();
        child.z_index = parent.z_index + 10;
        child.parent = Some(parent);

        let child = unsafe { parent.as_mut().add_child(child, self) };

        if let Some(mut child) = child {
            let child_mut = unsafe { child.as_mut() };
            child_mut.init(self);

            self.layout_changed();
            Some(child)
        } else {
            None
        }
    }

    pub fn insert_child<T: Into<Element>>(
        &mut self,
        mut child: UiElement,
        parent: T,
        idx: usize,
    ) -> Option<UiRef> {
        let mut parent = self.element_to_ref(parent)?;

        self.layout_changed();

        child.id = self.get_id();
        child.z_index = parent.z_index + 10;
        child.parent = Some(parent);

        let child = unsafe { parent.as_mut().insert_child(child, self, idx) };

        if let Some(mut child) = child {
            let child_mut = unsafe { child.as_mut() };
            child_mut.init(self);

            self.layout_changed();
            Some(child)
        } else {
            None
        }
    }

    pub fn remove_element<T: Into<Element>>(&mut self, element: T) -> Option<UiElement> {
        let element = self.element_to_ref(element)?;

        if let Some(mut parent) = element.parent {
            let parent = unsafe { parent.as_mut() };

            let i = parent.childs.element_offset(&element).unwrap();

            element.remove_residue(self);
            self.layout_changed();
            let removed = parent.childs.remove(i);

            for shifted in &mut parent.childs[i..] {
                shifted.update_ptrs(self);
            }
            Some(removed)
        } else {
            let i = self.elements.element_offset(&element).unwrap();
            element.remove_residue(self);
            let removed = self.elements.remove(i);
            self.anchors.retain(|anchor| anchor.root != removed.id);

            let elements = unsafe { &mut *(self.elements[i..].as_mut() as *mut [UiElement]) };

            for shifted in elements {
                shifted.update_ptrs(self);
            }
            Some(removed)
        }
    }

    pub fn remove_elements(&mut self, mut parent: UiRef, range: Range<usize>) {
        let i = range.start;
        let parent = unsafe { parent.as_mut() };

        if range.start != range.end {
            self.layout_changed();
        }

        for element in parent.childs.drain(range) {
            element.remove_residue(self);
        }

        // Not tested for safety
        for shifted in &mut parent.childs[i..] {
            shifted.update_ptrs(self);
        }
    }

    pub fn remove_all_elements(&mut self, parent: UiRef) {
        self.remove_elements(parent, 0..parent.childs.len())
    }

    pub fn remove_all(&mut self) {
        while !self.elements.is_empty() {
            let element = UiRef::new(self.elements.last_mut().unwrap());
            self.remove_element(element);
        }
        self.clear_popups();
    }

    pub(crate) fn get_id(&self) -> usize {
        self.id_gen.fetch_add(1, Ordering::Relaxed)
    }

    /// Lays the root `root` out over the element named `over` instead of
    /// the window: that element's rect is the space the root aligns in, so a
    /// floating panel follows the part of the UI it belongs to. `over` must
    /// be in a root that is not itself placed over another; while it is
    /// hidden or missing, the root is laid out over the window.
    pub fn place_over(&mut self, root: UiRef, over: &'static str) {
        let root = root.as_ref().id;
        self.anchors.retain(|anchor| anchor.root != root);
        self.anchors.push(Anchor { root, over });
        self.layout_changed();
    }

    pub(crate) fn build(&mut self) {
        let anchors = &self.anchors;
        let mut context =
            BuildContext::default(&self.font, &self.theme, self.size, self.scale_factor);
        lay_out(&mut context, &mut self.elements, |root| {
            anchors.iter().all(|anchor| anchor.root != root.id)
        });

        for i in 0..self.anchors.len() {
            let Anchor { root, over } = self.anchors[i];
            let (pos, size) = match self.get_element_by_name(over) {
                Some(anchor) if !anchor.flags.contains(ElementFlags::Disabled) => {
                    (anchor.pos, anchor.size.into_f32())
                }
                _ => (Vec2::zero(), self.size),
            };
            let Some(element) = self.elements.iter_mut().find(|e| e.id == root) else {
                continue;
            };
            let mut context =
                BuildContext::default(&self.font, &self.theme, size, self.scale_factor);
            context.child_start_pos = pos;
            lay_out(&mut context, std::slice::from_mut(element), |_| true);
        }
    }

    pub(crate) fn get_instaces(&mut self, resources: &mut Resources) {
        self.dirty = DirtyFlags::None;

        if !self.visible || self.elements.is_empty() {
            return;
        }

        let info = DrawInfo {
            clip: None,
            scale_factor: self.scale_factor,
            z_index: 0,
            z_start: 0,
            z_end: i16::MAX,
            font: &self.font,
            theme: &self.theme,
            bg: RGBA::ZERO,
        };

        for layer in Layer::ALL {
            for root in self.elements.iter_mut().filter(|e| e.layer() == layer) {
                root.get_draw_data(resources, info);
            }
        }
        self.draw_focus_ring(resources, info);
    }

    /// UiRef
    #[track_caller]
    pub fn get_element(&mut self, id: usize) -> Option<UiRef> {
        debug_assert_ne!(id, 0, "0 is reserved for invalid UiRef");
        debug_assert_ne!(
            id,
            usize::MAX,
            "The element has not initialized yet, so it has id of u32::MAX"
        );
        for element in &mut self.elements {
            if element.id == id {
                return Some(UiRef::new(element));
            } else if let Some(result) = element.get_child(id) {
                return Some(result);
            }
        }
        None
    }

    /// UiRef
    #[track_caller]
    pub fn get_element_by_name(&mut self, name: &str) -> Option<UiRef> {
        for element in &mut self.elements {
            if element.name == name {
                return Some(UiRef::new(element));
            } else if let Some(result) = element.get_child_by_name(name) {
                return Some(UiRef::new(result));
            }
        }
        None
    }

    pub fn get_element_mut(&mut self, id: usize) -> Option<&mut UiElement> {
        for element in &mut self.elements {
            if element.id == id {
                return Some(element);
            } else {
                let result = element.get_child_mut(id);
                if result.is_some() {
                    return result;
                }
            }
        }
        None
    }

    /// Whether an element — a text field — holds the keyboard focus.
    pub fn has_focus(&self) -> bool {
        self.selection.focused.is_some()
    }

    pub fn set_focus(&mut self, element: UiRef) {
        if let Some(input) = &mut self.selection.focused {
            input.as_mut().interaction(self, UiEvent::End);
        }
        self.selection.focused = Some(Select::new(element))
    }

    /// Ends a running drag without a release: the captured element gets
    /// `CaptureLost`.
    pub fn cancel_capture(&mut self) {
        if let Some(mut captured) = self.selection.captured.take() {
            captured.as_mut().interaction(self, UiEvent::CaptureLost);
        }
    }

    /// The captured element asks for relative motion: the cursor hidden and
    /// held, so a drag never ends at the screen edge. An application that
    /// grants it reports so with [`Ui::set_pointer_locked`] and forwards raw
    /// motion through [`Ui::pointer_motion`]. Without that, the element keeps
    /// getting `Move`.
    pub fn request_pointer_lock(&mut self) {
        if self.pointer_lock == PointerLock::Off {
            self.pointer_lock = PointerLock::Requested;
        }
    }

    pub fn release_pointer_lock(&mut self) {
        self.pointer_lock = PointerLock::Off;
    }

    pub fn pointer_lock_requested(&self) -> bool {
        self.pointer_lock != PointerLock::Off
    }

    /// While locked, cursor moves are dropped: the cursor is held, and the
    /// motion arrives through [`Ui::pointer_motion`] instead.
    pub fn set_pointer_locked(&mut self, locked: bool) {
        if self.pointer_lock != PointerLock::Off {
            self.pointer_lock = if locked {
                PointerLock::Locked
            } else {
                PointerLock::Requested
            };
        }
    }

    pub(crate) fn pointer_locked(&self) -> bool {
        self.pointer_lock == PointerLock::Locked
    }

    /// Raw motion for the captured element while the pointer is locked.
    pub fn pointer_motion(&mut self, dx: f64, dy: f64) -> InputResult {
        match self.selection.captured {
            Some(mut captured) if self.pointer_locked() => {
                captured.as_mut().interaction(self, UiEvent::Motion(dx, dy))
            }
            _ => InputResult::None,
        }
    }

    /// Shows or hides an element with everything inside it. A hidden element
    /// takes no space and gets no input; the focus, the pointer capture and
    /// the hover inside it end.
    pub fn set_shown(&mut self, mut element: UiRef, shown: bool) {
        let target = unsafe { element.as_mut() };
        if target.flags.contains(ElementFlags::Disabled) != shown {
            return;
        }
        target.flags.set(ElementFlags::Disabled, !shown);
        if !shown {
            let id = target.id;
            if let Some(mut focused) = self.selection.focused
                && focused.as_ref().is_inside(id)
            {
                self.selection.focused = None;
                focused.as_mut().interaction(self, UiEvent::End);
            }
            if let Some(mut captured) = self.selection.captured
                && captured.as_ref().is_inside(id)
            {
                self.selection.captured = None;
                captured.as_mut().interaction(self, UiEvent::CaptureLost);
            }
            if let Some(mut hovered) = self.selection.hovered
                && hovered.as_ref().is_inside(id)
            {
                self.selection.hovered = None;
                hovered.as_mut().interaction(self, UiEvent::HoverEnd);
            }
        }
        self.layout_hover_changed();
    }

    /// Ends the focus like a click outside would.
    pub fn clear_focus(&mut self) {
        if let Some(mut focused) = self.selection.focused.take() {
            focused.as_mut().interaction(self, UiEvent::End);
        }
    }

    pub fn handle_input(&mut self, cursor_pos: Vec2<i16>, event: UiEvent) -> InputResult {
        let result = self.dispatch(cursor_pos, event);
        if std::mem::take(&mut self.rehover) {
            self.handle_move(UiEvent::Move, true);
        }
        self.settle();
        result
    }

    fn dispatch(&mut self, cursor_pos: Vec2<i16>, event: UiEvent) -> InputResult {
        let ui = unsafe { &mut *ptr::from_mut(self) };
        self.cursor_pos = cursor_pos;

        if let UiEvent::Press(_) = event {
            self.hide_tooltip();
            if self.focus_visible {
                self.focus_visible = false;
                self.color_changed();
            }
            // A press with nothing hovered, such as a tap, or after a popup
            // opened over the hover, finds its target first, so a press on
            // a menu is not taken for one outside it.
            if self.selection.hovered.is_none() || self.recheck_hover {
                self.handle_move(UiEvent::Move, true);
            }
            // A press outside the open menus closes them and goes no further.
            if self.menu_shown() && self.selection.captured.is_none() && !self.hovering_menu() {
                self.close_menus();
                return InputResult::New;
            }
        }

        if let UiEvent::Scroll(_) = event
            && let Some(mut latched) = self.selection.scroll_latch(cursor_pos)
        {
            latched.as_mut().interaction(ui, event);
            return InputResult::New;
        }

        // 1. Check and update Captured
        if let Some(captured) = &mut self.selection.captured {
            let mut captured = captured.as_ui_ref();

            if event.is_primary_release() {
                self.selection.captured = None;
            }

            if captured.get_mut(self).interaction(ui, event).is_new() {
                return InputResult::New;
            }
        } else if let UiEvent::Press(_) = event {
            let mut exit = false;
            if let Some(focused) = &mut self.selection.focused
                && !focused.as_ref().is_in(ui.cursor_pos)
            {
                focused.as_mut().interaction(self, UiEvent::End);
                exit = true;
            }

            if exit {
                self.selection.focused = None
            }
        }

        // A wheel with nothing hovered finds its target first; a press did above.
        let unaimed = matches!(event, UiEvent::Scroll(_))
            && self.selection.hovered.is_none();
        self.handle_move(
            event,
            self.recheck_hover || unaimed || event == UiEvent::Move,
        )
    }

    fn handle_move(&mut self, event: UiEvent, check_new: bool) -> InputResult {
        let ui = unsafe { &mut *ptr::from_mut(self) };

        let last_hovered = self.selection.hovered;

        if check_new {
            self.selection.hovered = None;
            // In draw order, so the topmost element hit keeps the hover.
            for layer in Layer::ALL {
                for root in self.elements.iter_mut().filter(|e| e.layer() == layer) {
                    if root.is_in(ui.cursor_pos) {
                        root.update_hover(ui);
                    }
                }
            }
            self.recheck_hover = false;
            if self.selection.hovered.map(|h| h.as_ui_ref().id)
                != last_hovered.map(|h| h.as_ui_ref().id)
            {
                self.tooltip_hover(self.selection.hovered.map(|h| h.as_ui_ref()));
            }
        }

        let entered = match (last_hovered, self.selection.hovered) {
            (Some(mut last), Some(mut new)) if last != new => {
                last.as_mut().interaction(self, UiEvent::HoverEnd);
                new.as_mut().handle_hover(ui, UiEvent::Move)
            }
            (Some(mut last), None) => {
                last.as_mut().interaction(self, UiEvent::HoverEnd);
                return InputResult::None;
            }
            // The last hovered element was removed, e.g. by a rebuild under the cursor.
            (None, Some(mut new)) => new.as_mut().handle_hover(ui, UiEvent::Move),
            (Some(mut last), _) => return last.as_mut().handle_hover(ui, event),
            (None, None) => return InputResult::None,
        };
        // An event that found a new hover, other than the move, goes to it too.
        match self.selection.hovered {
            Some(mut new) if event != UiEvent::Move => new.as_mut().handle_hover(ui, event),
            _ => entered,
        }
    }

    pub fn get_hovered(&mut self) -> Option<&mut UiElement> {
        self.selection.get_hovered()
    }

    /// The id of the [`Canvas`] under the cursor, if the cursor is over one and
    /// no element above it. Input there belongs to the application.
    pub fn hovered_canvas(&self) -> Option<u16> {
        let hovered = self.selection.hovered.as_ref()?;
        hovered
            .as_ref()
            .downcast_ref::<Canvas>()
            .map(|canvas| canvas.id)
    }

    /// Ends the hover, as the cursor leaving the window does. The next `Move`
    /// finds it again.
    pub fn clear_hover(&mut self) {
        if let Some(mut hovered) = self.selection.hovered.take() {
            hovered.as_mut().interaction(self, UiEvent::HoverEnd);
        }
        self.tooltip_hover(None);
        self.settle();
    }

    /// Makes sure the element's [`Widget::tick`] runs no later than `at`. An
    /// earlier deadline already set for it stays.
    ///
    /// [`Widget::tick`]: crate::ui::widget::Widget::tick
    pub fn schedule(&mut self, element: UiRef, at: Instant) {
        match self.timers.iter_mut().find(|t| t.element.id == element.id) {
            Some(timer) => timer.at = timer.at.min(at),
            None => self.timers.push(Timer { element, at }),
        }
    }

    pub fn cancel(&mut self, id: usize) {
        self.timers.retain(|t| t.element.id != id);
    }

    /// When [`Ui::run_due`] has to run next, if anything is scheduled.
    pub fn next_deadline(&self) -> Option<Instant> {
        let timers = self.timers.iter().map(|t| t.at).min();
        match (timers, self.tooltip_due()) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        }
    }

    /// Ticks every element whose deadline is not after `now`.
    pub fn run_due(&mut self, now: Instant) {
        // Bounded, so a widget returning a deadline that is already due runs
        // again on the next call instead of looping here.
        for _ in 0..self.timers.len() {
            let Some(pos) = self.timers.iter().position(|t| t.at <= now) else {
                break;
            };
            let mut element = self.timers.swap_remove(pos).element;
            let ui = unsafe { &mut *ptr::from_mut(self) };
            if let Some(next) = unsafe { element.as_mut() }.widget.tick(element, ui, now) {
                self.schedule(element, next);
            }
        }
        self.run_tooltip(now);
        self.settle();
    }

    pub(crate) fn update_timer_ptr(&mut self, element: UiRef) {
        if let Some(timer) = self.timers.iter_mut().find(|t| t.element.id == element.id) {
            timer.element = element;
        }
    }

    pub fn theme(&self) -> &Theme {
        &self.theme
    }

    /// Restyles every widget at the next update.
    pub fn set_theme(&mut self, theme: Theme) {
        self.theme = theme;
        self.layout_changed();
    }

    /// Physical pixels per logical pixel, as the window's monitor has it.
    pub fn set_scale_factor(&mut self, scale_factor: f32) {
        if scale_factor != self.scale_factor {
            self.scale_factor = scale_factor;
            self.layout_changed();
        }
    }

    pub fn resize(&mut self, new_size: Vec2<f32>) {
        self.layout_changed();
        self.size = new_size;
    }

    /// Queues `event` for the element `id`. It arrives through the widget's
    /// `interaction` once the input that caused it is done, so a widget can
    /// report to another that is busy with the same input, or to one that
    /// changes the reporter in answer. An element removed by then gets nothing.
    pub(crate) fn deliver(&mut self, id: usize, event: UiEvent) {
        self.reports.push((id, event));
    }

    /// Delivers the queued reports, oldest first. Returns whether there were any.
    pub(crate) fn deliver_reports(&mut self) -> bool {
        if self.reports.is_empty() {
            return false;
        }
        let mut reports = std::mem::take(&mut self.reports);
        for (id, event) in reports.drain(..) {
            if let Some(mut element) = self.get_element(id) {
                unsafe { element.as_mut() }.interaction(self, event);
            }
        }
        // Handed back for its capacity, unless a report queued another.
        if self.reports.is_empty() {
            self.reports = reports;
        }
        true
    }

    pub fn push_event(&mut self, event: QueuedEvent) {
        self.events.push_back(event);
    }

    /// The queue is unbounded: the application drains it after every batch
    /// of input, or it grows with every event a widget reports.
    pub fn pop_event(&mut self) -> Option<QueuedEvent> {
        self.events.pop_front()
    }

    pub fn color_changed(&mut self) {
        if !matches!(self.dirty, DirtyFlags::Layout | DirtyFlags::HoverLayout) {
            self.dirty = DirtyFlags::Color;
        }
    }

    pub fn layout_changed(&mut self) {
        if !matches!(self.dirty, DirtyFlags::HoverLayout) {
            self.dirty = DirtyFlags::Layout;
        }
    }

    pub fn layout_hover_changed(&mut self) {
        self.dirty = DirtyFlags::HoverLayout;
    }

    pub const fn is_dirty(&self) -> bool {
        !matches!(self.dirty, DirtyFlags::None)
    }

    pub fn update(&mut self, base: &VkBase, resources: &mut Resources) {
        self.settle();
        if !self.visible || !self.is_dirty() {
            return;
        }

        if matches!(self.dirty, DirtyFlags::Layout | DirtyFlags::HoverLayout) {
            self.build();
        }

        if matches!(self.dirty, DirtyFlags::HoverLayout) {
            self.handle_move(UiEvent::Move, true);
        }

        resources.ui.clear();
        self.get_instaces(resources);
        resources.ui.upload(base, &resources.materials);
    }
}

//Vulkan & graphics Stuff!!
impl Ui {
    pub fn create_ubo_desc_layout(device: &vk::Device) -> vk::DescriptorSetLayout {
        let layout_binding = vk::DescriptorSetLayoutBinding {
            binding: 0,
            descriptor_type: vk::DescriptorType::UniformBuffer,
            descriptor_count: 1,
            stage_flags: vk::ShaderStageFlags::Vertex,
            ..Default::default()
        };

        let layout_info = vk::DescriptorSetLayoutCreateInfo {
            binding_count: 1,
            bindings: &layout_binding,
            ..Default::default()
        };

        device
            .create_descriptor_set_layout(&layout_info, None)
            .unwrap()
    }

    pub fn create_img_desc_layout(device: &vk::Device) -> vk::DescriptorSetLayout {
        let layout_binding = vk::DescriptorSetLayoutBinding {
            binding: 0,
            descriptor_type: vk::DescriptorType::CombinedImageSampler,
            descriptor_count: 1,
            stage_flags: vk::ShaderStageFlags::Fragment,
            ..Default::default()
        };

        let layout_info = vk::DescriptorSetLayoutCreateInfo {
            binding_count: 1,
            bindings: &layout_binding,
            ..Default::default()
        };

        device
            .create_descriptor_set_layout(&layout_info, None)
            .unwrap()
    }
}

#[derive(Debug, PartialEq)]
pub enum InputResult {
    None,
    New,
}

impl InputResult {
    pub const fn is_none(&self) -> bool {
        matches!(self, Self::None)
    }

    pub const fn is_new(&self) -> bool {
        matches!(self, Self::New)
    }
}

#[repr(u8)]
#[derive(Debug, Clone, Copy)]
pub enum DirtyFlags {
    None,
    Layout,
    HoverLayout,
    Color,
}

pub enum Element {
    Id(usize),
    Ref(UiRef),
}

impl From<usize> for Element {
    fn from(value: usize) -> Self {
        Self::Id(value)
    }
}

impl From<UiRef> for Element {
    fn from(value: UiRef) -> Self {
        Self::Ref(value)
    }
}

bitflags! {
    /// Represents a set of flags.
    #[derive(Debug, Clone, Copy, Default)]
    pub struct KeyModifiers: u8 {
        const Shift = 0b00000001;
        const Ctrl = 0b00000010;
        const Alt = 0b00000100;
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum PointerLock {
    Off,
    Requested,
    Locked,
}
