//! Context menus and their submenus, also the list a dropdown opens.

use std::time::{Duration, Instant};

use winit::{
    event::{ElementState, KeyEvent, MouseButton},
    keyboard::{Key, NamedKey},
};

use crate::{
    graphics::{Resources, formats::RGBA},
    primitives::Vec2,
    ui::{
        BuildContext, DrawInfo, FontSize, InputResult, QueuedEvent, Shadow, Ui, UiElement, UiEvent,
        UiRef, control,
        materials::MSDFVertex,
        materials::{MatType, UiInstance},
        overlay::{Stroke, segment},
        popup::{Anchor, LabelRow, Side, build_text},
        style::line_px,
        text_layout::TextLayout,
        widget::Widget,
    },
};

/// Sizes in logical pixels.
const SEPARATOR: f32 = 9.0;
const PADDING: f32 = 4.0;
/// The accent bar at the start of the highlighted entry.
const HIGHLIGHT_BAR: f32 = 2.0;
/// Room left of the label for a check mark, and right of it for an arrow.
const INSET_LEFT: f32 = 26.0;
const INSET_RIGHT: f32 = 26.0;
const SHORTCUT_GAP: f32 = 32.0;
const MIN_WIDTH: f32 = 140.0;
const SHADOW_OFFSET: i16 = 2;
const SHADOW_BLUR: u16 = 12;

/// How long the pointer may rest on another row while it heads for the open
/// submenu before that row takes over.
const AIM_GRACE: Duration = Duration::from_millis(300);
/// Extra height of the target the pointer aims at, above and below the
/// submenu, in logical pixels.
const AIM_SLACK: f32 = 6.0;

/// One line of a menu.
#[derive(Clone, Debug)]
pub enum MenuEntry {
    Item {
        label: String,
        shortcut: String,
        id: u16,
        enabled: bool,
        checked: bool,
        icon: Option<char>,
    },
    Submenu {
        label: String,
        entries: Vec<MenuEntry>,
        icon: Option<char>,
    },
    Separator,
}

impl MenuEntry {
    /// An item reporting `id` when chosen.
    pub fn item(label: impl Into<String>, id: u16) -> Self {
        Self::Item {
            label: label.into(),
            shortcut: String::new(),
            id,
            enabled: true,
            checked: false,
            icon: None,
        }
    }

    pub fn submenu(label: impl Into<String>, entries: Vec<MenuEntry>) -> Self {
        Self::Submenu {
            label: label.into(),
            entries,
            icon: None,
        }
    }

    /// The key that does the same, shown beside an item.
    pub fn shortcut(mut self, keys: impl Into<String>) -> Self {
        if let Self::Item { shortcut, .. } = &mut self {
            *shortcut = keys.into();
        }
        self
    }

    pub fn enabled(mut self, on: bool) -> Self {
        if let Self::Item { enabled, .. } = &mut self {
            *enabled = on;
        }
        self
    }

    pub fn checked(mut self, on: bool) -> Self {
        if let Self::Item { checked, .. } = &mut self {
            *checked = on;
        }
        self
    }

    /// A glyph of the menu's font, such as an icon, shown left of the label
    /// where a check mark would be; a checked item shows the check instead.
    pub fn icon(mut self, glyph: char) -> Self {
        if let Self::Item { icon, .. } | Self::Submenu { icon, .. } = &mut self {
            *icon = Some(glyph);
        }
        self
    }

    /// The icon to draw: none while a check mark stands in its place.
    fn shown_icon(&self) -> Option<char> {
        match self {
            Self::Item { checked: true, .. } | Self::Separator => None,
            Self::Item { icon, .. } | Self::Submenu { icon, .. } => *icon,
        }
    }

    fn selectable(&self) -> bool {
        match self {
            Self::Item { enabled, .. } => *enabled,
            Self::Submenu { .. } => true,
            Self::Separator => false,
        }
    }

    fn texts(&self) -> (&str, &str) {
        match self {
            Self::Item {
                label, shortcut, ..
            } => (label, shortcut),
            Self::Submenu { label, .. } => (label, ""),
            Self::Separator => ("", ""),
        }
    }

    /// Height in physical pixels, for rows `row` high.
    fn height(&self, row: f32, scale: f32) -> f32 {
        match self {
            Self::Separator => SEPARATOR * scale,
            _ => row,
        }
    }
}

/// Where a menu's choice goes.
#[derive(Clone, Copy, Debug)]
pub(crate) enum MenuOwner {
    /// To the application, as `UiEvent::Menu` with this message.
    App { message: u16 },
    /// To this element's widget, as `UiEvent::Menu`.
    Element(usize),
}

pub(crate) struct MenuPanel {
    entries: Vec<MenuEntry>,
    rows: Vec<MenuRow>,
    anchor: Anchor,
    /// In physical pixels; a dropdown's list is at least as wide as the dropdown.
    min_width: f32,
    /// The theme's row height when laid out, in physical pixels.
    row: f32,
    depth: usize,
    owner: MenuOwner,
    hovered: Option<usize>,
    /// The entry whose submenu is open.
    open: Option<usize>,
    pressed: Option<usize>,
    last_pointer: Option<Vec2<f32>>,
    /// The row under the pointer while it heads for the open submenu.
    aiming_over: Option<usize>,
}

impl MenuPanel {
    pub fn new(
        entries: Vec<MenuEntry>,
        anchor: Anchor,
        depth: usize,
        owner: MenuOwner,
        min_width: f32,
    ) -> Self {
        Self {
            rows: entries.iter().map(|_| MenuRow::default()).collect(),
            entries,
            anchor,
            min_width,
            row: 0.0,
            depth,
            owner,
            hovered: None,
            open: None,
            pressed: None,
            last_pointer: None,
            aiming_over: None,
        }
    }

    /// Starts with `entry` highlighted, as when opened from the keyboard.
    pub fn highlighting(mut self, entry: Option<usize>) -> Self {
        self.hovered = entry.or_else(|| self.next_selectable(None, false));
        self
    }

    pub fn submenu_closed(&mut self) {
        self.open = None;
    }

    /// The top of each entry and its height, in physical pixels.
    fn row_spans(&self, top: f32, scale: f32) -> impl Iterator<Item = (f32, f32)> + '_ {
        let mut y = top + PADDING * scale;
        self.entries.iter().map(move |entry| {
            let height = entry.height(self.row, scale);
            let span = (y, height);
            y += height;
            span
        })
    }

    fn entry_at(&self, element: UiRef, scale: f32, at: Vec2<f32>) -> Option<usize> {
        if !element.is_in(at.into_i16()) {
            return None;
        }
        self.row_spans(element.pos.y, scale)
            .position(|(top, height)| at.y >= top && at.y < top + height)
            .filter(|&i| self.entries[i].selectable())
    }

    fn next_selectable(&self, from: Option<usize>, backwards: bool) -> Option<usize> {
        let len = self.entries.len();
        let mut i = from;
        for _ in 0..len {
            i = Some(match (i, backwards) {
                (None, false) => 0,
                (None, true) => len - 1,
                (Some(i), false) => (i + 1) % len,
                (Some(i), true) => (i + len - 1) % len,
            });
            if self.entries[i.unwrap()].selectable() {
                return i;
            }
        }
        None
    }

    /// Highlights `entry`; the pointer opens a submenu right away, the keyboard
    /// only with Right or Enter.
    fn highlight(&mut self, element: UiRef, ui: &mut Ui, entry: Option<usize>, open: bool) {
        self.aiming_over = None;
        if entry == self.hovered && (!open || self.open == entry) {
            return;
        }
        self.hovered = entry;
        ui.color_changed();
        if self.open.is_some() && self.open != entry {
            ui.close_menus_from(self.depth + 1);
            self.open = None;
        }
        if open && let Some(i) = entry {
            self.open_submenu(element, ui, i, false);
        }
    }

    fn open_submenu(&mut self, element: UiRef, ui: &mut Ui, entry: usize, keyboard: bool) {
        let MenuEntry::Submenu { entries, .. } = &self.entries[entry] else {
            return;
        };
        if self.open == Some(entry) {
            return;
        }
        let scale = ui.scale_factor;
        let (top, height) = self.row_spans(element.pos.y, scale).nth(entry).unwrap();
        let anchor = Anchor {
            pos: Vec2::new(element.pos.x, top - PADDING * scale),
            size: Vec2::new(element.size.x as f32, height),
            side: Side::Right,
        };
        let mut panel = MenuPanel::new(entries.clone(), anchor, self.depth + 1, self.owner, 0.0);
        if keyboard {
            panel = panel.highlighting(None);
        }
        ui.queue_menu(panel, self.depth + 1);
        self.open = Some(entry);
    }

    fn activate(&mut self, element: UiRef, ui: &mut Ui, entry: usize) {
        match &self.entries[entry] {
            MenuEntry::Item {
                id, enabled: true, ..
            } => {
                let id = *id;
                ui.close_menus();
                match self.owner {
                    MenuOwner::App { message } => {
                        ui.push_event(QueuedEvent::new(&element, UiEvent::Menu(id), message));
                    }
                    MenuOwner::Element(owner) => {
                        if let Some(mut owner) = ui.get_element(owner) {
                            unsafe { owner.as_mut() }.interaction(ui, UiEvent::Menu(id));
                        }
                    }
                }
            }
            MenuEntry::Submenu { .. } => self.open_submenu(element, ui, entry, true),
            _ => {}
        }
    }

    /// Whether the pointer, moving from where it last was to `at`, heads for
    /// the open submenu: it lies inside the triangle between its last position
    /// and the submenu's near edge.
    fn aiming(&self, ui: &mut Ui, at: Vec2<f32>) -> bool {
        let (Some(last), Some(_)) = (self.last_pointer, self.open) else {
            return false;
        };
        let Some(sub) = ui.menu_at(self.depth + 1) else {
            return false;
        };
        if sub.size.y == 0 || at == last {
            return false;
        }
        let slack = AIM_SLACK * ui.scale_factor;
        let right = sub.pos.x >= last.x;
        let x = if right {
            sub.pos.x
        } else {
            sub.pos.x + sub.size.x as f32
        };
        let a = Vec2::new(x, sub.pos.y - slack);
        let b = Vec2::new(x, sub.pos.y + sub.size.y as f32 + slack);
        in_triangle(at, last, a, b)
    }
}

/// The laid-out texts of one entry.
struct MenuRow {
    text: LabelRow,
    icon: TextLayout,
}

impl Default for MenuRow {
    fn default() -> Self {
        Self {
            text: LabelRow::new(FontSize::Body),
            icon: TextLayout {
                font_size: FontSize::Icon,
                ..Default::default()
            },
        }
    }
}

impl MenuRow {
    fn build(&mut self, icon: Option<char>, label: &str, shortcut: &str, ctx: &mut BuildContext) {
        self.text.build(label, shortcut, ctx);
        if let Some(icon) = icon {
            build_text(&mut self.icon, icon.encode_utf8(&mut [0; 4]), ctx);
        }
    }

    fn draw_icon(
        &self,
        resources: &mut Resources,
        info: &DrawInfo,
        center: Vec2<f32>,
        color: RGBA,
    ) {
        // Centred on its ink: an icon's line box says nothing about where it sits.
        let Some(glyph) = self.icon.glyphs.first() else {
            return;
        };
        let at = (center - glyph.pos - glyph.size * 0.5).round();
        let font = self.icon.font(info.font);
        let mut batch = resources.ui.batch_data::<MSDFVertex>(font.material(), info);
        self.icon.push_glyphs(&mut batch, font, at, |_| color);
    }
}

fn in_triangle(p: Vec2<f32>, a: Vec2<f32>, b: Vec2<f32>, c: Vec2<f32>) -> bool {
    let side = |p: Vec2<f32>, q: Vec2<f32>, r: Vec2<f32>| {
        (p.x - r.x) * (q.y - r.y) - (q.x - r.x) * (p.y - r.y)
    };
    let d1 = side(p, a, b);
    let d2 = side(p, b, c);
    let d3 = side(p, c, a);
    let negative = d1 < 0.0 || d2 < 0.0 || d3 < 0.0;
    let positive = d1 > 0.0 || d2 > 0.0 || d3 > 0.0;
    !(negative && positive)
}

impl Widget for MenuPanel {
    fn build_size(&mut self, _: &mut [UiElement], ctx: &mut BuildContext) {
        let scale = ctx.scale_factor;
        self.row = (ctx.theme.metrics.row_height * scale).round();
        let mut width: f32 = 0.0;
        let mut height = PADDING * 2.0 * scale;
        for (entry, row) in self.entries.iter().zip(&mut self.rows) {
            let (label, shortcut) = entry.texts();
            row.build(entry.shown_icon(), label, shortcut, ctx);
            let row = &row.text;
            let shortcut = match shortcut.is_empty() {
                true => 0.0,
                false => SHORTCUT_GAP * scale + row.shortcut.size.x,
            };
            width = width.max(row.label.size.x + shortcut);
            height += entry.height(self.row, scale);
        }
        width += (INSET_LEFT + INSET_RIGHT) * scale;
        let width = width.max(MIN_WIDTH * scale).max(self.min_width).ceil();
        ctx.apply_size(Vec2::new(width, height));
    }

    fn build_layout(&mut self, _: &mut [UiElement], ctx: &mut BuildContext) {
        let pos = self.anchor.place(ctx.element_size, ctx.available_space);
        ctx.apply_pos(pos);
    }

    fn draw_data(&mut self, element: UiRef, resources: &mut Resources, info: &mut DrawInfo) {
        let scale = info.scale_factor;
        let theme = info.theme;
        let colors = &theme.colors;
        let pos = element.pos;
        let size = element.size.into_f32();
        let corner = (theme.metrics.popup_corner * scale) as u16;
        let shadow = Shadow {
            offset: Vec2::new(0, SHADOW_OFFSET),
            blur: SHADOW_BLUR,
            color: colors.shadow,
        };
        resources.ui.add(
            MatType::Shadow,
            shadow.instance(pos.into_i16(), element.size, corner, scale),
            info,
        );
        resources.ui.add(
            MatType::Basic,
            UiInstance {
                color: colors.surface,
                border_color: colors.border,
                border: [line_px(1.0, scale) as u8; 4],
                pos: pos.into_i16(),
                size: element.size,
                corner,
            },
            info,
        );

        let inset = (PADDING * scale).round();
        let spans: Vec<(f32, f32)> = self.row_spans(pos.y, scale).collect();
        for (i, (top, height)) in spans.iter().copied().enumerate() {
            let highlighted = self.hovered == Some(i) || self.open == Some(i);
            if highlighted && self.entries[i].selectable() {
                // A quiet field with the accent only as a bar at its start,
                // so a menu never turns into a block of accent.
                let row = Vec2::new(pos.x + inset, top);
                resources.ui.add(
                    MatType::Basic,
                    UiInstance {
                        color: colors.surface_hover,
                        border_color: RGBA::ZERO,
                        border: [0; 4],
                        pos: row.into_i16(),
                        size: Vec2::new(size.x - inset * 2.0, height).into_i16(),
                        corner: (theme.metrics.corner * scale) as u16,
                    },
                    info,
                );
                resources.ui.add(
                    MatType::Basic,
                    UiInstance {
                        color: colors.accent,
                        border_color: RGBA::ZERO,
                        border: [0; 4],
                        pos: row.into_i16(),
                        size: Vec2::new(line_px(HIGHLIGHT_BAR, scale), height).into_i16(),
                        corner: 0,
                    },
                    info,
                );
            }
            if let MenuEntry::Separator = self.entries[i] {
                let y = (top + height * 0.5).floor();
                resources.ui.add(
                    MatType::Basic,
                    UiInstance {
                        color: colors.border,
                        border_color: RGBA::ZERO,
                        border: [0; 4],
                        pos: Vec2::new(pos.x + inset, y).into_i16(),
                        size: Vec2::new(size.x - inset * 2.0, line_px(1.0, scale)).into_i16(),
                        corner: 0,
                    },
                    info,
                );
            }
        }

        let mark = control::mark_size(info);
        let list = &mut resources.ui;
        for (entry, (top, height)) in self.entries.iter().zip(spans.iter().copied()) {
            let middle = top + height * 0.5;
            match entry {
                MenuEntry::Item { checked: true, .. } => {
                    let x = pos.x + INSET_LEFT * 0.5 * scale;
                    check_mark(list, info, Vec2::new(x, middle), mark * 1.15, colors.text);
                }
                MenuEntry::Submenu { .. } => {
                    let x = pos.x + size.x - INSET_RIGHT * 0.5 * scale;
                    chevron_right(list, info, Vec2::new(x, middle), mark, colors.dim);
                }
                _ => {}
            }
        }

        for ((entry, row), (top, height)) in self.entries.iter().zip(&self.rows).zip(spans) {
            if let MenuEntry::Separator = entry {
                continue;
            }
            let label = match entry.selectable() {
                true => colors.text,
                false => colors.disabled,
            };
            if entry.shown_icon().is_some() {
                let center = Vec2::new(pos.x + INSET_LEFT * 0.5 * scale, top + height * 0.5);
                row.draw_icon(resources, info, center, label);
            }
            row.text.draw(
                resources,
                info,
                pos.x + INSET_LEFT * scale,
                pos.x + size.x - INSET_RIGHT * scale,
                top,
                height,
                (label, colors.dim),
            );
        }
    }

    fn interaction(&mut self, element: UiRef, ui: &mut Ui, event: UiEvent) -> InputResult {
        let at = ui.cursor_pos.into_f32();
        let scale = ui.scale_factor;
        match event {
            UiEvent::Move => {
                let entry = self.entry_at(element, scale, at);
                if entry != self.hovered && entry != self.open {
                    if self.aiming(ui, at) {
                        self.aiming_over = entry;
                        ui.schedule(element, Instant::now() + AIM_GRACE);
                    } else {
                        self.highlight(element, ui, entry, true);
                    }
                } else if entry == self.open {
                    self.aiming_over = None;
                }
                self.last_pointer = Some(at);
            }
            UiEvent::HoverEnd => {
                self.last_pointer = None;
                if self.open.is_none() && self.hovered.is_some() {
                    self.hovered = None;
                    ui.color_changed();
                }
            }
            UiEvent::Press(MouseButton::Left) => {
                self.pressed = self.entry_at(element, scale, at);
            }
            UiEvent::Release(MouseButton::Left) => {
                let pressed = self.pressed.take();
                if let Some(entry) = self.entry_at(element, scale, at)
                    && Some(entry) == pressed
                {
                    self.activate(element, ui, entry);
                }
            }
            _ => {}
        }
        InputResult::New
    }

    /// The pointer rested on a row while heading for the submenu: that row
    /// takes over if the pointer is still on it.
    fn tick(&mut self, element: UiRef, ui: &mut Ui, _: Instant) -> Option<Instant> {
        if let Some(entry) = self.aiming_over.take()
            && self.entry_at(element, ui.scale_factor, ui.cursor_pos.into_f32()) == Some(entry)
        {
            self.highlight(element, ui, Some(entry), true);
        }
        None
    }

    fn key_event(&mut self, element: UiRef, ui: &mut Ui, event: &KeyEvent) -> InputResult {
        if event.state != ElementState::Pressed {
            return InputResult::New;
        }
        match &event.logical_key {
            Key::Named(NamedKey::ArrowDown) => {
                let next = self.next_selectable(self.hovered, false);
                self.highlight(element, ui, next, false);
            }
            Key::Named(NamedKey::ArrowUp) => {
                let next = self.next_selectable(self.hovered, true);
                self.highlight(element, ui, next, false);
            }
            Key::Named(NamedKey::ArrowRight) => {
                if let Some(i) = self.hovered {
                    self.open_submenu(element, ui, i, true);
                }
            }
            Key::Named(NamedKey::Enter | NamedKey::Space) => {
                if let Some(i) = self.hovered {
                    self.activate(element, ui, i);
                }
            }
            Key::Named(NamedKey::ArrowLeft) if self.depth > 0 => {
                ui.close_menus_from(self.depth);
            }
            Key::Named(NamedKey::Escape) => ui.close_menus_from(self.depth),
            _ => {}
        }
        // An open menu takes every key, as the system's menus do.
        InputResult::New
    }
}

/// A check mark centred on `center`, `size` from its middle to its ends.
pub(crate) fn check_mark(
    list: &mut crate::graphics::DrawList,
    info: &DrawInfo,
    center: Vec2<f32>,
    size: f32,
    color: RGBA,
) {
    let stroke = Stroke::solid(color, 1.6);
    let a = center + Vec2::new(-size, 0.0);
    let b = center + Vec2::new(-size * 0.3, size * 0.7);
    let c = center + Vec2::new(size, -size * 0.8);
    segment(list, info, a, b, stroke, 0.0);
    segment(list, info, b, c, stroke, 0.0);
}

pub(crate) fn chevron_right(
    list: &mut crate::graphics::DrawList,
    info: &DrawInfo,
    center: Vec2<f32>,
    size: f32,
    color: RGBA,
) {
    let stroke = Stroke::solid(color, 1.4);
    let tip = center + Vec2::new(size * 0.5, 0.0);
    segment(list, info, tip + Vec2::new(-size, -size), tip, stroke, 0.0);
    segment(list, info, tip + Vec2::new(-size, size), tip, stroke, 0.0);
}

/// A downward chevron, as on a dropdown.
pub(crate) fn chevron_down(
    list: &mut crate::graphics::DrawList,
    info: &DrawInfo,
    center: Vec2<f32>,
    size: f32,
    color: RGBA,
) {
    let stroke = Stroke::solid(color, 1.4);
    let tip = center + Vec2::new(0.0, size * 0.5);
    segment(list, info, tip + Vec2::new(-size, -size), tip, stroke, 0.0);
    segment(list, info, tip + Vec2::new(size, -size), tip, stroke, 0.0);
}
