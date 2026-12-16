//! Roots that float above the panels and close on their own: menus,
//! tooltips and the file dialog.
//!
//! Opening or closing one adds or removes a root, which moves the other roots
//! in memory, and a menu closes from inside its own handler. So changes are
//! queued and applied once the input that caused them is done
//! ([`Ui::settle`]).

use std::{
    borrow::Cow,
    path::PathBuf,
    ptr,
    time::{Duration, Instant},
};

use crate::{
    graphics::{Resources, formats::RGBA},
    primitives::Vec2,
    ui::{
        BuildContext, DrawInfo, ElementFlags, FontSize, Layer, ListRow, Ui, UiElement, UiRef,
        materials::MSDFVertex,
        events::Recipient,
        command_search::CommandSearch,
        file_dialog::{FileDialog, FileRequest},
        menu::{MenuEntry, MenuPanel},
        pie_menu::PieMenu,
        text_layout::TextLayout,
        tooltip::TooltipPanel,
        widget::Widget,
    },
};

/// How long the pointer rests on an element before its tooltip shows.
pub const TOOLTIP_DELAY: Duration = Duration::from_millis(600);
/// Moving on to the next element soon after a tooltip closed shows its
/// tooltip after this instead: the user is reading along the toolbar.
const TOOLTIP_FOLLOW: Duration = Duration::from_millis(80);
const TOOLTIP_FOLLOW_WINDOW: Duration = Duration::from_millis(400);

#[derive(Default)]
pub(crate) struct Popups {
    /// The ids of the open menu panels, outermost first.
    menus: Vec<usize>,
    pending: Vec<PopupOp>,
    tooltip: TooltipState,
    /// The id of the open file dialog.
    dialog: Option<usize>,
    /// What the file dialog chose last, until the application takes it.
    pub chosen: Option<PathBuf>,
}

enum PopupOp {
    /// Replaces the menus from `depth` on with `panel`.
    OpenMenu {
        panel: UiElement,
        depth: usize,
    },
    CloseMenus {
        depth: usize,
    },
    ShowTooltip(UiElement),
    HideTooltip,
    /// A dialog, and what runs once it is a root.
    OpenDialog(UiElement, fn(&mut Ui, UiRef)),
    CloseDialog,
}

#[derive(Default)]
struct TooltipState {
    /// The element whose tooltip is waiting or shown.
    owner: Option<usize>,
    due: Option<Instant>,
    shown: Option<usize>,
    hidden_at: Option<Instant>,
}

/// Text shown when the pointer rests on an element; see
/// [`UiElement::with_tooltip`].
#[derive(Clone, Debug)]
pub struct Tooltip {
    pub text: Cow<'static, str>,
    /// The key that does the same, shown dimmed beside the text.
    pub shortcut: Cow<'static, str>,
}

/// Where a popup goes: beside `pos`/`size`, flipped to the other side when it
/// does not fit, and kept inside the window.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Anchor {
    pub pos: Vec2<f32>,
    pub size: Vec2<f32>,
    pub side: Side,
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum Side {
    Below,
    Right,
}

impl Anchor {
    pub fn below(pos: Vec2<f32>, size: Vec2<f32>) -> Self {
        Self {
            pos,
            size,
            side: Side::Below,
        }
    }

    /// The top left corner of a popup of `size` in a window of `window`.
    pub fn place(&self, size: Vec2<f32>, window: Vec2<f32>) -> Vec2<f32> {
        let (mut x, mut y) = match self.side {
            Side::Below => {
                let below = self.pos.y + self.size.y;
                let y = if below + size.y > window.y && self.pos.y - size.y >= 0.0 {
                    self.pos.y - size.y
                } else {
                    below
                };
                (self.pos.x, y)
            }
            Side::Right => {
                let right = self.pos.x + self.size.x;
                let x = if right + size.x > window.x && self.pos.x - size.x >= 0.0 {
                    self.pos.x - size.x
                } else {
                    right
                };
                (x, self.pos.y)
            }
        };
        x = x.min(window.x - size.x).max(0.0);
        y = y.min(window.y - size.y).max(0.0);
        Vec2::new(x.round(), y.round())
    }
}

/// A label with an optional shortcut beside it: a menu row or a tooltip.
pub(crate) struct LabelRow {
    pub label: TextLayout,
    pub shortcut: TextLayout,
}

impl LabelRow {
    pub fn new(font_size: FontSize) -> Self {
        let layout = || TextLayout {
            font_size,
            ..Default::default()
        };
        Self {
            label: layout(),
            shortcut: layout(),
        }
    }

    pub fn build(&mut self, label: &str, shortcut: &str, ctx: &mut BuildContext) {
        build_text(&mut self.label, label, ctx);
        build_text(&mut self.shortcut, shortcut, ctx);
    }

    pub fn height(&self) -> f32 {
        self.label.line_height
    }

    /// Draws the label from `left` and the shortcut ending at `right`, both
    /// centred on the row from `top`, `height` high.
    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &self,
        resources: &mut Resources,
        info: &DrawInfo,
        left: f32,
        right: f32,
        top: f32,
        height: f32,
        colors: (RGBA, RGBA),
    ) {
        let font = self.label.font(info.font);
        let mut batch = resources.ui.batch_data::<MSDFVertex>(font.material(), info);
        let y = |layout: &TextLayout| (top + (height - layout.size.y) * 0.5).round();
        self.label
            .push_glyphs(&mut batch, font, Vec2::new(left, y(&self.label)), |_| {
                colors.0
            });
        let x = right - self.shortcut.size.x;
        self.shortcut
            .push_glyphs(&mut batch, font, Vec2::new(x, y(&self.shortcut)), |_| {
                colors.1
            });
    }
}

/// One glyph of the font shown as an icon: a menu's or a list row's.
pub(crate) struct GlyphIcon {
    layout: TextLayout,
}

impl Default for GlyphIcon {
    fn default() -> Self {
        Self {
            layout: TextLayout {
                font_size: FontSize::Icon,
                ..Default::default()
            },
        }
    }
}

impl GlyphIcon {
    pub fn build(&mut self, icon: char, ctx: &mut BuildContext) {
        build_text(&mut self.layout, icon.encode_utf8(&mut [0; 4]), ctx);
    }

    /// Lays it out while drawing, where no `BuildContext` is at hand.
    pub fn build_with(&mut self, icon: char, info: &DrawInfo) {
        let size = FontSize::Icon.resolve(&info.theme.metrics);
        let space = Vec2::new(f32::MAX, f32::MAX);
        let mut bytes = [0; 4];
        let text = icon.encode_utf8(&mut bytes);
        self.layout
            .build_with(text, info.font, size, info.scale_factor, space);
    }

    pub fn draw(&self, resources: &mut Resources, info: &DrawInfo, center: Vec2<f32>, color: RGBA) {
        // Centred on its ink: an icon's line box says nothing about where it sits.
        let Some(glyph) = self.layout.glyphs.first() else {
            return;
        };
        let at = (center - glyph.pos - glyph.size * 0.5).round();
        let font = self.layout.font(info.font);
        let mut batch = resources.ui.batch_data::<MSDFVertex>(font.material(), info);
        self.layout.push_glyphs(&mut batch, font, at, |_| color);
    }
}

/// Lays `text` out unless the glyphs standing already are its layout.
pub(crate) fn build_text(layout: &mut TextLayout, text: &str, ctx: &mut BuildContext) {
    if !layout.is_current(text, ctx) || layout.built_len == 0 {
        layout.build(text, ctx);
    }
}

impl Ui {
    /// Opens a context menu at `at`, in physical pixels, replacing any open
    /// menu. Choosing an item sends `UiEvent::Menu` with the item's id and
    /// `message`; a click outside, or Esc, closes it.
    pub fn open_menu(&mut self, entries: Vec<MenuEntry>, at: Vec2<f32>, message: u16) {
        let panel = MenuPanel::new(
            entries,
            Anchor::below(at, Vec2::zero()),
            0,
            Recipient::App { message },
            0.0,
        );
        self.queue_menu(panel, 0);
    }

    /// Opens a pie menu of `entries`' items around `at`, in physical pixels,
    /// replacing any open menu. The pointer's direction from there picks an
    /// item; releasing the key that opened it, or a click, chooses it and
    /// sends `UiEvent::Menu` with its id and `message`. A click on no item,
    /// a right click or Esc closes it.
    pub fn open_pie(&mut self, entries: Vec<MenuEntry>, at: Vec2<f32>, message: u16) {
        self.queue_menu(PieMenu::new(entries, at, Recipient::App { message }), 0);
    }

    pub fn close_menus(&mut self) {
        self.close_menus_from(0);
    }

    /// Whether a menu is open, or will be once the queued popup changes
    /// are applied: a menu opened during this wakeup counts.
    pub fn menu_open(&self) -> bool {
        self.popups.pending.iter().fold(!self.popups.menus.is_empty(), |open, op| match op {
            PopupOp::OpenMenu { .. } => true,
            PopupOp::CloseMenus { depth: 0 } => false,
            _ => open,
        })
    }

    /// Whether a menu is open now, queued changes aside.
    pub(crate) fn menu_shown(&self) -> bool {
        !self.popups.menus.is_empty()
    }

    pub(crate) fn queue_menu(&mut self, panel: impl Widget, depth: usize) {
        self.popups.pending.push(PopupOp::OpenMenu {
            panel: UiElement::from_raw(
                "",
                ElementFlags::empty(),
                ptr::null_mut(),
                Vec::new(),
                panel,
            ),
            depth,
        });
        self.layout_changed();
    }

    pub(crate) fn close_menus_from(&mut self, depth: usize) {
        self.popups.pending.push(PopupOp::CloseMenus { depth });
        self.layout_changed();
    }

    /// The panel of the innermost open menu.
    pub(crate) fn top_menu(&mut self) -> Option<UiRef> {
        let id = *self.popups.menus.last()?;
        self.root(id)
    }

    pub(crate) fn menu_at(&mut self, depth: usize) -> Option<UiRef> {
        let id = *self.popups.menus.get(depth)?;
        self.root(id)
    }

    /// Whether the hovered element belongs to an open menu.
    pub(crate) fn hovering_menu(&self) -> bool {
        let Some(hovered) = &self.selection.hovered else {
            return false;
        };
        let mut root = hovered.as_ui_ref();
        while let Some(parent) = root.parent {
            root = parent;
        }
        self.popups.menus.contains(&root.id)
    }

    fn root(&mut self, id: usize) -> Option<UiRef> {
        self.elements
            .iter_mut()
            .find(|e| e.id == id)
            .map(UiRef::new)
    }

    /// Opens the file dialog, replacing a dialog already open. Choosing a
    /// file closes it and sends `UiEvent::FileChosen` with `message`; Esc
    /// closes it without a choice. While a dialog is open, it takes every key
    /// and the pointer everywhere in the window.
    pub fn open_file_dialog(&mut self, request: FileRequest, message: u16) {
        let dialog = FileDialog::element(request, message, &self.theme);
        self.open_dialog(dialog, FileDialog::opened);
    }

    /// Opens a search over `rows`, replacing a dialog already open: typing
    /// filters them by label, Enter or a double click chooses the
    /// highlighted one and sends `UiEvent::Choice` with its index in `rows`
    /// and `message`. Esc or a click outside closes it.
    pub fn open_search(&mut self, title: &str, rows: Vec<ListRow>, message: u16) {
        let dialog = CommandSearch::element(title, rows, message, &self.theme);
        self.open_dialog(dialog, CommandSearch::opened);
    }

    fn open_dialog(&mut self, dialog: UiElement, opened: fn(&mut Ui, UiRef)) {
        self.close_dialog();
        self.popups.pending.push(PopupOp::OpenDialog(dialog, opened));
        self.layout_changed();
    }

    pub fn close_dialog(&mut self) {
        self.popups.pending.push(PopupOp::CloseDialog);
        self.layout_changed();
    }

    /// Whether a dialog is open, or will be once the queued popup changes
    /// are applied.
    pub fn dialog_open(&self) -> bool {
        self.popups.pending.iter().fold(self.popups.dialog.is_some(), |open, op| match op {
            PopupOp::OpenDialog(..) => true,
            PopupOp::CloseDialog => false,
            _ => open,
        })
    }

    /// The file the dialog chose, once, after `UiEvent::FileChosen`.
    pub fn take_chosen_file(&mut self) -> Option<PathBuf> {
        self.popups.chosen.take()
    }

    pub(crate) fn dialog(&mut self) -> Option<UiRef> {
        let id = self.popups.dialog?;
        self.root(id)
    }

    /// Applies the queued popup changes and delivers the queued reports
    /// ([`Ui::deliver`]), until neither queues more. Runs after each input,
    /// after due timers, and before a frame's layout.
    pub(crate) fn settle(&mut self) {
        // Bounded: a report answered with another, forever, stops here.
        for _ in 0..8 {
            self.apply_popups();
            if !self.deliver_reports() {
                break;
            }
        }
    }

    fn apply_popups(&mut self) {
        if self.popups.pending.is_empty() {
            return;
        }
        let mut ops = std::mem::take(&mut self.popups.pending);
        for op in ops.drain(..) {
            match op {
                PopupOp::OpenMenu { panel, depth } => {
                    self.remove_menus(depth);
                    let panel = self.add_child_to_root(panel, Layer::Popup);
                    self.popups.menus.push(panel.id);
                }
                PopupOp::CloseMenus { depth } => self.remove_menus(depth),
                PopupOp::ShowTooltip(panel) => {
                    self.remove_tooltip();
                    let panel = self.add_child_to_root(panel, Layer::Tooltip);
                    self.popups.tooltip.shown = Some(panel.id);
                }
                PopupOp::HideTooltip => self.remove_tooltip(),
                PopupOp::OpenDialog(dialog, opened) => {
                    self.remove_menus(0);
                    let dialog = self.add_child_to_root(dialog, Layer::Popup);
                    self.popups.dialog = Some(dialog.id);
                    opened(self, dialog);
                }
                PopupOp::CloseDialog => {
                    if let Some(id) = self.popups.dialog.take() {
                        self.remove_element(id);
                        self.recheck_hover = true;
                    }
                }
            }
        }
        // Handed back for its capacity.
        self.popups.pending = ops;
    }

    fn remove_menus(&mut self, depth: usize) {
        if self.popups.menus.len() <= depth {
            return;
        }
        while self.popups.menus.len() > depth {
            let id = self.popups.menus.pop().unwrap();
            self.remove_element(id);
        }
        if let Some(mut parent) = depth.checked_sub(1).and_then(|d| self.menu_at(d)) {
            unsafe { parent.as_mut() }
                .downcast_mut::<MenuPanel>()
                .submenu_closed();
        }
        self.recheck_hover = true;
        self.layout_changed();
    }

    fn remove_tooltip(&mut self) {
        if let Some(id) = self.popups.tooltip.shown.take() {
            self.remove_element(id);
            self.layout_changed();
        }
    }

    /// The hover moved to `hovered`: its tooltip, or its nearest ancestor's,
    /// starts waiting, and a tooltip shown for another element closes.
    pub(crate) fn tooltip_hover(&mut self, hovered: Option<UiRef>) {
        let mut owner = hovered;
        while let Some(element) = owner
            && element.tooltip.is_none()
        {
            owner = element.parent;
        }
        let owner = owner.map(|o| o.id);
        let state = &mut self.popups.tooltip;
        if owner == state.owner {
            return;
        }
        let now = Instant::now();
        let following = state
            .hidden_at
            .is_some_and(|at| now.duration_since(at) < TOOLTIP_FOLLOW_WINDOW);
        self.hide_tooltip();
        let state = &mut self.popups.tooltip;
        state.owner = owner;
        let delay = if following {
            TOOLTIP_FOLLOW
        } else {
            self.tooltip_delay
        };
        state.due = owner.map(|_| now + delay);
    }

    /// Closes the tooltip, and keeps a waiting one from showing until the
    /// hover moves on.
    pub(crate) fn hide_tooltip(&mut self) {
        let state = &mut self.popups.tooltip;
        state.due = None;
        if state.shown.is_some() {
            state.hidden_at = Some(Instant::now());
            self.popups.pending.push(PopupOp::HideTooltip);
            self.layout_changed();
        }
    }

    pub(crate) fn tooltip_due(&self) -> Option<Instant> {
        self.popups.tooltip.due
    }

    /// Shows the waiting tooltip if it is due.
    pub(crate) fn run_tooltip(&mut self, now: Instant) {
        let state = &mut self.popups.tooltip;
        if state.due.is_none_or(|due| due > now) {
            return;
        }
        state.due = None;
        let Some(owner) = state.owner.and_then(|id| self.get_element(id)) else {
            return;
        };
        let Some(tooltip) = owner.tooltip.as_deref().cloned() else {
            return;
        };
        let panel = TooltipPanel::new(tooltip, self.cursor_pos.into_f32(), self.scale_factor);
        // Under the pointer, it must not take the hover from its owner.
        let flags = ElementFlags::Transparent;
        let panel = UiElement::from_raw("", flags, ptr::null_mut(), Vec::new(), panel);
        self.popups.pending.push(PopupOp::ShowTooltip(panel));
        self.layout_changed();
    }

    pub(crate) fn clear_popups(&mut self) {
        self.popups = Popups::default();
    }
}
