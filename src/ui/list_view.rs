//! A list of rows that lays out and draws only the rows in view, so it holds
//! any number of them. Its rows can be a tree whose parents fold.

use std::{ops::Range, time::Instant};

use winit::{
    event::{ElementState, KeyEvent, MouseButton},
    keyboard::{Key, NamedKey},
    window::CursorIcon,
};

use crate::{
    graphics::{Resources, formats::RGBA},
    primitives::Vec2,
    ui::{
        BuildContext, DrawInfo, FontSize, InputResult, Ui, UiElement, UiEvent, UiRef, UiUnit,
        click::ClickCounter,
        control,
        events::Recipient,
        materials::{MatType, UiInstance},
        menu::{chevron_down, chevron_right},
        popup::{LabelRow, Tooltip},
        tool_button::{IconView, ToolIcon},
        scrollbar::{Bar, wheel_pixels},
        style::line_px,
        text_layout::TextOverflow,
        widget::Widget,
    },
};

/// Logical pixels.
const PADDING: f32 = 4.0;
const INSET: f32 = 10.0;
/// The least room between a row's label and its detail.
const DETAIL_GAP: f32 = 24.0;
/// The accent bar at the start of the highlighted row.
const HIGHLIGHT_BAR: f32 = 2.0;
/// How far each level of a tree is indented, and the columns of the fold's
/// chevron and of an icon.
const INDENT: f32 = 16.0;
const CHEVRON: f32 = 16.0;
const ICON: f32 = 22.0;
/// How far the pointer moves before a pressed row is dragged.
const DRAG_SLOP: f32 = 4.0;
/// The line where a dragged row drops.
const DROP_LINE: f32 = 2.0;

/// One row: an icon, a label, and dimmed beside it at the right end a detail.
/// In a tree a row's children are the deeper rows right after it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ListRow {
    pub label: String,
    pub detail: String,
    pub icon: Option<ToolIcon>,
    /// The colour of its label and icon.
    pub tone: Tone,
    /// Shown when the pointer rests on the row; none when empty.
    pub tooltip: String,
    pub depth: u16,
    /// Whether its children are hidden.
    pub folded: bool,
    /// Whether it can be dragged to another place.
    pub draggable: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tone {
    #[default]
    Normal,
    /// Something left out or not in effect.
    Dimmed,
    Error,
}

/// Rows of the theme's row height in a column that scrolls. One row can be
/// highlighted: a click highlights it and reports `UiEvent::Choice` with its
/// index among all rows, a double click reports `UiEvent::Submit`, and Up,
/// Down, Page Up and Page Down move the highlight, reporting `Choice`.
///
/// Rows of a depth above 0 make a tree: each parent has a chevron, a click
/// on which folds or opens it, as Left and Right do on the highlighted row
/// (else they highlight its parent or its first child); a fold reports
/// `UiEvent::Fold`.
///
/// A `draggable` row follows the pointer once it is dragged, with a line
/// where it would drop, and the drop reports `UiEvent::MoveRow`; Escape puts
/// it back.
pub struct ListView {
    pub width: UiUnit,
    pub height: UiUnit,
    pub message: u16,
    /// The element its reports go to instead of the application.
    pub(crate) owner: Option<usize>,
    rows: Vec<ListRow>,
    /// The rows whose ancestors are all open, in order.
    shown: Vec<usize>,
    /// Whether any row has a depth, so parents get a chevron's column.
    tree: bool,
    highlight: Option<usize>,
    hovered: Option<usize>,
    /// How far the rows are scrolled up, in physical pixels.
    pub(crate) scroll: f32,
    /// The size laid out, the row height, the padding above and below the
    /// rows and the scrollbar's strip, in physical pixels.
    view: Vec2<f32>,
    row: f32,
    pad: f32,
    gutter: f32,
    bar_hovered: bool,
    /// Where on the thumb it was taken, while it is dragged.
    drag: Option<f32>,
    /// The pressed row that can be dragged.
    moving: Option<Moving>,
    clicks: ClickCounter,
    /// The laid-out texts of the rows drawn last.
    texts: Vec<RowText>,
    /// Counts the row sets, so a text of an earlier set is never drawn.
    generation: u64,
}

#[derive(Clone, Copy)]
struct Moving {
    row: usize,
    /// Where it was pressed, and how far below the row's top.
    pressed: Vec2<f32>,
    grab: f32,
    /// The pointer's height, once it is dragged.
    at: Option<f32>,
}

struct RowText {
    row: usize,
    generation: u64,
    /// The row's room after its indent and icon, in physical pixels.
    width: f32,
    text: LabelRow,
    icon: IconView,
}

impl Default for ListView {
    fn default() -> Self {
        Self {
            width: UiUnit::FILL,
            height: UiUnit::FILL,
            message: 0,
            owner: None,
            rows: Vec::new(),
            shown: Vec::new(),
            tree: false,
            highlight: None,
            hovered: None,
            scroll: 0.0,
            view: Vec2::zero(),
            row: 0.0,
            pad: 0.0,
            gutter: 0.0,
            bar_hovered: false,
            drag: None,
            moving: None,
            clicks: ClickCounter::default(),
            texts: Vec::new(),
            generation: 0,
        }
    }
}

impl ListView {
    pub fn new(message: u16) -> Self {
        Self {
            message,
            ..Default::default()
        }
    }

    pub fn highlighted(&self) -> Option<usize> {
        self.highlight
    }

    pub fn rows(&self) -> &[ListRow] {
        &self.rows
    }

    /// Replaces the rows with `rows`, kept scrolled where they are and with
    /// the same row highlighted, its index clamped; equal rows change nothing.
    /// For rows that are the same list made again, such as after its source
    /// changed.
    pub fn replace_rows(ui: &mut Ui, mut element: UiRef, rows: Vec<ListRow>) {
        let this = unsafe { element.as_mut() }.downcast_mut::<Self>();
        if this.rows == rows {
            return;
        }
        this.take_rows(rows);
        this.scroll = this.scroll.clamp(0.0, this.max_scroll());
        this.highlight = this
            .highlight
            .filter(|_| !this.rows.is_empty())
            .map(|i| this.shown_around(i.min(this.rows.len() - 1)));
        ui.color_changed();
        ui.rehover = true;
    }

    /// The rows shown, as indices among all rows.
    pub fn shown(&self) -> &[usize] {
        &self.shown
    }

    /// Shows `rows` from the top, with `highlight` highlighted and scrolled
    /// into view, without reporting it; a highlight inside a folded row
    /// highlights the outermost folded row around it. `element` is the list.
    pub fn set_rows(
        ui: &mut Ui,
        mut element: UiRef,
        rows: Vec<ListRow>,
        highlight: Option<usize>,
    ) {
        let this = unsafe { element.as_mut() }.downcast_mut::<Self>();
        this.take_rows(rows);
        this.scroll = 0.0;
        this.hovered = None;
        this.highlight = highlight
            .filter(|&i| i < this.rows.len())
            .map(|i| this.shown_around(i));
        if let Some(i) = this.highlight {
            this.reveal(i);
        }
        ui.color_changed();
        ui.rehover = true;
    }

    /// Highlights `highlight` and scrolls it into view, without reporting
    /// it; a row inside a folded one highlights the outermost folded row
    /// around it. Changes nothing when it is highlighted already.
    pub fn set_highlight(ui: &mut Ui, mut element: UiRef, highlight: Option<usize>) {
        let this = unsafe { element.as_mut() }.downcast_mut::<Self>();
        let highlight = highlight
            .filter(|&i| i < this.rows.len())
            .map(|i| this.shown_around(i));
        if this.highlight == highlight {
            return;
        }
        this.highlight = highlight;
        if let Some(i) = highlight {
            this.reveal(i);
        }
        ui.color_changed();
        ui.rehover = true;
    }

    fn take_rows(&mut self, rows: Vec<ListRow>) {
        // A drag goes on while the rows only show something else.
        if rows.len() != self.rows.len() {
            self.moving = None;
        }
        self.rows = rows;
        self.tree = self.rows.iter().any(|row| row.depth > 0);
        self.show();
        self.generation += 1;
    }

    /// Collects the rows whose ancestors are all open.
    fn show(&mut self) {
        self.shown.clear();
        let mut hidden_below = None;
        for (i, row) in self.rows.iter().enumerate() {
            if let Some(depth) = hidden_below {
                if row.depth > depth {
                    continue;
                }
                hidden_below = None;
            }
            self.shown.push(i);
            if row.folded {
                hidden_below = Some(row.depth);
            }
        }
    }

    /// Where `row` is among the rows shown.
    fn position(&self, row: usize) -> Option<usize> {
        self.shown.binary_search(&row).ok()
    }

    /// `row`, or the shown row it is folded into.
    fn shown_around(&self, row: usize) -> usize {
        let at = self.shown.partition_point(|&i| i <= row);
        self.shown[at - 1]
    }

    fn has_children(&self, row: usize) -> bool {
        self.rows
            .get(row + 1)
            .is_some_and(|next| next.depth > self.rows[row].depth)
    }

    fn parent(&self, row: usize) -> Option<usize> {
        let depth = self.rows[row].depth;
        self.rows[..row].iter().rposition(|other| other.depth < depth)
    }

    /// Folds or opens `row`, reporting it; a highlight it hides moves to it.
    fn fold(&mut self, element: UiRef, ui: &mut Ui, row: usize, folded: bool) {
        self.rows[row].folded = folded;
        self.show();
        self.scroll = self.scroll.clamp(0.0, self.max_scroll());
        ui.color_changed();
        ui.rehover = true;
        self.report(element, ui, UiEvent::Fold { row, folded });
        if self.highlight.is_some_and(|i| self.position(i).is_none()) {
            self.highlight_row(element, ui, row);
        }
    }

    fn lead(&self, row: usize, scale: f32) -> f32 {
        lead(&self.rows[row], self.tree, scale)
    }

    /// The middle of `row`'s chevron, from the row's left after the inset.
    fn chevron_middle(&self, row: usize, scale: f32) -> f32 {
        ((self.rows[row].depth as f32 * INDENT + CHEVRON * 0.5) * scale).round()
    }

    fn content(&self) -> f32 {
        self.shown.len() as f32 * self.row + 2.0 * self.pad
    }

    fn overflows(&self) -> bool {
        self.content() > self.view.y
    }

    /// The rows' width, without the scrollbar's strip.
    fn rows_width(&self) -> f32 {
        match self.overflows() {
            true => self.view.x - self.gutter,
            false => self.view.x,
        }
    }

    /// The top of the row shown at `position`.
    fn top_of(&self, element: UiRef, position: usize) -> f32 {
        element.pos.y + self.pad + position as f32 * self.row - self.scroll
    }

    fn max_scroll(&self) -> f32 {
        (self.content() - self.view.y).max(0.0)
    }

    /// Scrolls to `scroll`, clamped. Returns whether it moved.
    fn scroll_to(&mut self, ui: &mut Ui, scroll: f32) -> bool {
        let scroll = scroll.round().clamp(0.0, self.max_scroll());
        if scroll == self.scroll {
            return false;
        }
        self.scroll = scroll;
        ui.color_changed();
        ui.rehover = true;
        true
    }

    /// Scrolls by the least that shows `row`, which is shown.
    fn reveal(&mut self, row: usize) {
        let Some(position) = self.position(row) else {
            return;
        };
        let top = self.pad + position as f32 * self.row;
        if top - self.pad < self.scroll {
            self.scroll = top - self.pad;
        } else if top + self.row + self.pad > self.scroll + self.view.y {
            self.scroll = top + self.row + self.pad - self.view.y;
        }
        self.scroll = self.scroll.clamp(0.0, self.max_scroll());
    }

    /// The positions among the rows shown wholly or partly in view.
    fn visible(&self) -> Range<usize> {
        if self.row <= 0.0 {
            return 0..0;
        }
        let first = ((self.scroll - self.pad) / self.row).floor().max(0.0) as usize;
        let end = ((self.scroll + self.view.y - self.pad) / self.row).ceil().max(0.0) as usize;
        first.min(self.shown.len())..end.min(self.shown.len())
    }

    fn row_at(&self, element: &UiElement, at: Vec2<f32>) -> Option<usize> {
        let local = at - element.pos;
        if local.x < 0.0 || local.x >= self.rows_width() || local.y < 0.0 {
            return None;
        }
        if local.y >= self.view.y {
            return None;
        }
        let y = local.y + self.scroll - self.pad;
        let position = (y / self.row).floor();
        (position >= 0.0)
            .then(|| self.shown.get(position as usize).copied())
            .flatten()
    }

    /// The place among the rows shown a dragged row drops at with the
    /// pointer at the height `y`: before the row shown there, or after all.
    fn gap_at(&self, element: UiRef, y: f32) -> usize {
        let at = ((y - self.top_of(element, 0)) / self.row).round().max(0.0);
        (at as usize).min(self.shown.len())
    }

    /// The index the dragged row `moving` has once dropped, `None` where it
    /// stays or is not dragged yet.
    fn dropped(&self, element: UiRef, moving: Moving) -> Option<usize> {
        let gap = self.gap_at(element, moving.at?);
        let before = self.shown.get(gap).copied().unwrap_or(self.rows.len());
        let to = before - usize::from(before > moving.row);
        (to != moving.row).then_some(to)
    }

    /// The pointer moved with a draggable row pressed: drags it past the
    /// slop, scrolling by a row where the pointer is past the list's edges.
    fn drag_row(&mut self, element: UiRef, ui: &mut Ui, at: Vec2<f32>) {
        let Some(moving) = &mut self.moving else {
            return;
        };
        let moved = at - moving.pressed;
        let slop = DRAG_SLOP * ui.scale_factor;
        if moving.at.is_none() && moved.x.abs().max(moved.y.abs()) < slop {
            return;
        }
        moving.at = Some(at.y);
        ui.cursor_icon = CursorIcon::Grabbing;
        ui.color_changed();
        let (top, row) = (element.pos.y, self.row);
        if at.y < top {
            self.scroll_to(ui, self.scroll - row);
        } else if at.y > top + self.view.y {
            self.scroll_to(ui, self.scroll + row);
        }
    }

    /// Whether `at` is on `row`'s chevron.
    fn on_chevron(&self, element: UiRef, row: usize, at: Vec2<f32>, scale: f32) -> bool {
        if !self.tree || !self.has_children(row) {
            return false;
        }
        let inset = (INSET * scale).round();
        let middle = element.pos.x + inset + self.chevron_middle(row, scale);
        (at.x - middle).abs() <= CHEVRON * 0.5 * scale
    }

    fn bar(&self, element: UiRef, scale: f32) -> Option<Bar> {
        self.overflows()
            .then(|| Bar::new(element.pos.y, self.view.y, self.content(), self.scroll, scale))
    }

    fn on_bar(&self, element: UiRef, at: Vec2<f32>) -> bool {
        let local = at - element.pos;
        self.overflows()
            && local.x >= self.rows_width()
            && local.x < self.view.x
            && local.y >= 0.0
            && local.y < self.view.y
    }

    /// Highlights `row`, scrolls it into view and reports it.
    fn highlight_row(&mut self, element: UiRef, ui: &mut Ui, row: usize) {
        if self.highlight != Some(row) {
            self.highlight = Some(row);
            ui.color_changed();
        }
        let before = self.scroll;
        self.reveal(row);
        if self.scroll != before {
            ui.color_changed();
            ui.rehover = true;
        }
        self.report(element, ui, UiEvent::Choice(row));
    }

    fn report(&self, element: UiRef, ui: &mut Ui, event: UiEvent) {
        Recipient::of(self.message, self.owner).send(ui, &element, event);
    }

    /// The row that follows the pointer, and the pointer's height.
    fn dragged(&self) -> Option<(Moving, f32)> {
        let moving = self.moving?;
        Some((moving, moving.at?))
    }

    /// Lays out the texts of the rows shown at `range`, and of the dragged
    /// one, that have none yet, in the slots of rows out of view. `width` is
    /// the rows' room.
    fn lay_out(&mut self, range: Range<usize>, width: f32, info: &DrawInfo) {
        let size = FontSize::Body.resolve(&info.theme.metrics);
        let physical = size * info.scale_factor;
        let generation = self.generation;
        let dragged = self.dragged().map(|(moving, _)| moving.row);
        let (rows, shown, tree) = (&self.rows, &self.shown, self.tree);
        let room = |row: usize| width - lead(&rows[row], tree, info.scale_factor);
        let current = |text: &RowText| {
            text.generation == generation
                && text.width == room(text.row)
                && text.text.label.built_font_size == physical
        };
        let in_view = |row: usize| {
            dragged == Some(row) || shown.binary_search(&row).is_ok_and(|at| range.contains(&at))
        };
        let gap = DETAIL_GAP * info.scale_factor;
        for row in shown[range.clone()].iter().copied().chain(dragged) {
            if self.texts.iter().any(|text| text.row == row && current(text)) {
                continue;
            }
            let width = room(row);
            let free = self
                .texts
                .iter()
                .position(|text| !in_view(text.row) || !current(text));
            let slot = match free {
                Some(i) => &mut self.texts[i],
                None => self.texts.push_mut(RowText {
                    row,
                    generation,
                    width,
                    text: row_text(),
                    icon: IconView::default(),
                }),
            };
            slot.row = row;
            slot.generation = generation;
            slot.width = width;
            let ListRow {
                label,
                detail,
                icon,
                ..
            } = &rows[row];
            if let Some(icon) = icon {
                slot.icon.build_with(*icon, info);
            }
            let text = &mut slot.text;
            let space = Vec2::new(width, f32::MAX);
            text.shortcut
                .build_with(detail, info.font, size, info.scale_factor, space);
            let room = Vec2::new((width - text.shortcut.size.x - gap).max(0.0), f32::MAX);
            text.label
                .build_with(label, info.font, size, info.scale_factor, room);
        }
    }

    fn text_of(&self, row: usize) -> Option<&RowText> {
        self.texts
            .iter()
            .find(|text| text.row == row && text.generation == self.generation)
    }

    /// Draws `row`'s chevron, icon and texts with its top at `top`.
    fn draw_row(
        &self,
        element: UiRef,
        row: usize,
        top: f32,
        resources: &mut Resources,
        info: &DrawInfo,
    ) {
        let scale = info.scale_factor;
        let colors = &info.theme.colors;
        let inset = (INSET * scale).round();
        let left = element.pos.x + inset;
        let middle = top + self.row * 0.5;
        if self.tree && self.has_children(row) {
            let center = Vec2::new(left + self.chevron_middle(row, scale), middle);
            let mark = control::mark_size(info);
            match self.rows[row].folded {
                true => chevron_right(&mut resources.ui, info, center, mark, colors.dim),
                false => chevron_down(&mut resources.ui, info, center, mark, colors.dim),
            }
        }
        let Some(text) = self.text_of(row) else {
            return;
        };
        let label = left + self.lead(row, scale);
        let color = match self.rows[row].tone {
            Tone::Normal => colors.text,
            Tone::Dimmed => colors.dim,
            Tone::Error => colors.error,
        };
        if let Some(icon) = self.rows[row].icon {
            let center = Vec2::new(label - (ICON * 0.5 * scale).round(), middle);
            text.icon.draw(resources, info, icon, center, color);
        }
        let right = element.pos.x + self.rows_width() - inset;
        text.text.draw(
            resources,
            info,
            label,
            right,
            top,
            self.row,
            (color, colors.dim),
        );
    }

    /// Draws the dragged row under the pointer, over the others, and the
    /// line where it would drop.
    fn draw_dragged(&self, element: UiRef, resources: &mut Resources, info: &DrawInfo) {
        let Some((moving, at)) = self.dragged() else {
            return;
        };
        let colors = &info.theme.colors;
        let left = element.pos.x;
        let width = self.rows_width();
        let mut fill = |info: &DrawInfo, color, top: f32, height: f32| {
            let instance = UiInstance {
                color,
                border_color: RGBA::ZERO,
                border: [0; 4],
                pos: Vec2::new(left, top).into_i16(),
                size: Vec2::new(width, height).into_i16(),
                corner: 0,
            };
            resources.ui.add(MatType::Basic, instance, info);
        };
        let mut over = info.inner(info.z_index + 1);
        over.clip = info.clip;
        let top = (at - moving.grab)
            .clamp(element.pos.y, element.pos.y + (self.view.y - self.row).max(0.0))
            .round();
        fill(&over, colors.surface_hover, top, self.row);
        if self.dropped(element, moving).is_some() {
            let mut line = info.inner(info.z_index + 2);
            line.clip = info.clip;
            let height = line_px(DROP_LINE, info.scale_factor);
            let gap = self.top_of(element, self.gap_at(element, at));
            fill(&line, colors.accent, (gap - height * 0.5).round(), height);
        }
        self.draw_row(element, moving.row, top, resources, &over);
    }
}

/// The room before a row's label: its indent, its chevron and its icon.
fn lead(row: &ListRow, tree: bool, scale: f32) -> f32 {
    let mut lead = row.depth as f32 * INDENT;
    if tree {
        lead += CHEVRON;
    }
    if row.icon.is_some() {
        lead += ICON;
    }
    (lead * scale).round()
}

fn row_text() -> LabelRow {
    let mut text = LabelRow::new(FontSize::Body);
    text.label.overflow = TextOverflow::Ellipsis;
    text
}

impl Widget for ListView {
    fn predict_size(&mut self, context: &mut BuildContext) {
        let size = Vec2::new(
            self.width.pre_size_x(context),
            self.height.pre_size_y(context),
        );
        context.predict(size);
    }

    fn build_size(&mut self, _: &mut [UiElement], context: &mut BuildContext) {
        let size = Vec2::new(
            self.width.size_x(context, 0.0),
            self.height.size_y(context, 0.0),
        )
        .floor();
        self.view = size;
        self.row = (context.theme.metrics.row_height * context.scale_factor).round();
        self.pad = (PADDING * context.scale_factor).round();
        self.gutter = (context.theme.metrics.scrollbar * context.scale_factor).round();
        self.scroll = self.scroll.clamp(0.0, self.max_scroll());
        context.place(size, Vec2::zero());
        context.apply_size(size);
    }

    fn build_layout(&mut self, _: &mut [UiElement], context: &mut BuildContext) {
        let pos = context.pos_child(Default::default(), context.element_size);
        context.place(context.element_size, Vec2::zero());
        context.apply_pos(pos);
    }

    fn draw_data(&mut self, element: UiRef, resources: &mut Resources, info: &mut DrawInfo) {
        let scale = info.scale_factor;
        let colors = &info.theme.colors;
        let width = self.rows_width();
        let inset = (INSET * scale).round();
        let range = self.visible();
        self.lay_out(range.clone(), width - 2.0 * inset, info);

        let mut rows = info.inner(info.z_index);
        rows.clip(element.pos, Vec2::new(width, self.view.y));
        for at in range {
            let row = self.shown[at];
            let top = self.top_of(element, at);
            // It is under the pointer; its place stays empty.
            if self.dragged().is_some_and(|(moving, _)| moving.row == row) {
                continue;
            }
            let highlighted = self.highlight == Some(row);
            if highlighted || self.hovered == Some(row) {
                resources.ui.add(
                    MatType::Basic,
                    UiInstance {
                        color: colors.surface_hover,
                        border_color: RGBA::ZERO,
                        border: [0; 4],
                        pos: Vec2::new(element.pos.x, top).into_i16(),
                        size: Vec2::new(width, self.row).into_i16(),
                        corner: 0,
                    },
                    &rows,
                );
            }
            if highlighted {
                resources.ui.add(
                    MatType::Basic,
                    UiInstance {
                        color: colors.accent,
                        border_color: RGBA::ZERO,
                        border: [0; 4],
                        pos: Vec2::new(element.pos.x, top).into_i16(),
                        size: Vec2::new(line_px(HIGHLIGHT_BAR, scale), self.row).into_i16(),
                        corner: 0,
                    },
                    &rows,
                );
            }
            self.draw_row(element, row, top, resources, &rows);
        }
        self.draw_dragged(element, resources, &rows);

        if let Some(bar) = self.bar(element, scale) {
            let active = self.bar_hovered || self.drag.is_some();
            bar.draw(1, element.pos.x + width, active, resources, info);
        }
    }

    fn interaction(&mut self, element: UiRef, ui: &mut Ui, event: UiEvent) -> InputResult {
        let scale = ui.scale_factor;
        let at = ui.cursor_pos.into_f32();
        if let UiEvent::Scroll(delta) = event {
            let delta = wheel_pixels(delta, scale);
            return match self.scroll_to(ui, self.scroll - delta.y) {
                true => {
                    ui.selection.latch_scroll(element);
                    InputResult::New
                }
                false => InputResult::None,
            };
        }
        if let Some(grab) = self.drag {
            match event {
                UiEvent::Move => {
                    if let Some(bar) = self.bar(element, scale) {
                        let scrolled = bar.scrolled_at(at.y, grab, self.content());
                        self.scroll_to(ui, scrolled);
                    }
                }
                UiEvent::Release(MouseButton::Left) | UiEvent::CaptureLost => {
                    self.drag = None;
                    ui.color_changed();
                }
                _ => {}
            }
            return InputResult::New;
        }

        if self.moving.is_some() {
            match event {
                UiEvent::Move => self.drag_row(element, ui, at),
                UiEvent::Release(MouseButton::Left) => {
                    if let Some(moving) = self.moving.take()
                        && let Some(to) = self.dropped(element, moving)
                    {
                        let row = moving.row;
                        self.report(element, ui, UiEvent::MoveRow { row, to });
                    }
                    ui.color_changed();
                    ui.rehover = true;
                }
                UiEvent::CaptureLost => {
                    self.moving = None;
                    ui.color_changed();
                }
                _ => {}
            }
            return InputResult::New;
        }

        let (hovered, bar_hovered) = match event {
            UiEvent::HoverEnd => (None, false),
            _ => (
                self.row_at(&element, at),
                self.on_bar(element, at),
            ),
        };
        if hovered != self.hovered || bar_hovered != self.bar_hovered {
            self.hovered = hovered;
            self.bar_hovered = bar_hovered;
            ui.color_changed();
            if event != UiEvent::HoverEnd {
                ui.tooltip_hover(Some(element));
            }
        }
        match event {
            UiEvent::Press(MouseButton::Left) if bar_hovered => {
                let Some(bar) = self.bar(element, scale) else {
                    return InputResult::None;
                };
                if bar.on_thumb(at.y) {
                    self.drag = Some(at.y - bar.thumb);
                    ui.selection.set_capture(element);
                    ui.color_changed();
                } else {
                    let page = if at.y < bar.thumb { -1.0 } else { 1.0 } * self.view.y;
                    self.scroll_to(ui, self.scroll + page);
                }
                InputResult::New
            }
            UiEvent::Press(MouseButton::Left) => {
                let Some(row) = hovered else {
                    return InputResult::New;
                };
                if self.on_chevron(element, row, at, scale) {
                    let folded = !self.rows[row].folded;
                    self.fold(element, ui, row, folded);
                    return InputResult::New;
                }
                let clicks = self.clicks.click(at, Instant::now());
                // Before the highlight can scroll the row.
                let top = self.position(row).map(|at| self.top_of(element, at));
                self.highlight_row(element, ui, row);
                if clicks == 2 {
                    self.report(element, ui, UiEvent::Submit);
                } else if let Some(top) = top.filter(|_| self.rows[row].draggable) {
                    self.moving = Some(Moving {
                        row,
                        pressed: at,
                        grab: at.y - top,
                        at: None,
                    });
                    ui.selection.set_capture(element);
                }
                InputResult::New
            }
            UiEvent::Move => {
                if hovered.is_some_and(|row| self.rows[row].draggable) {
                    ui.cursor_icon = CursorIcon::Grab;
                }
                InputResult::New
            }
            UiEvent::HoverEnd => InputResult::New,
            _ => InputResult::None,
        }
    }

    fn tooltip_at(&self, element: &UiElement, at: Vec2<f32>) -> Option<(usize, Tooltip)> {
        let row = self.row_at(element, at)?;
        let text = &self.rows[row].tooltip;
        (!text.is_empty()).then(|| {
            let tooltip = Tooltip {
                text: text.clone().into(),
                shortcut: "".into(),
            };
            (row, tooltip)
        })
    }

    fn key_event(&mut self, element: UiRef, ui: &mut Ui, event: &KeyEvent) -> InputResult {
        if event.state != ElementState::Pressed {
            return InputResult::None;
        }
        self.key(element, ui, &event.logical_key)
    }
}

impl ListView {
    /// Takes a pressed key.
    pub(crate) fn key(&mut self, element: UiRef, ui: &mut Ui, key: &Key) -> InputResult {
        if self.shown.is_empty() {
            return InputResult::None;
        }
        if self.moving.is_some() {
            if *key == Key::Named(NamedKey::Escape) {
                self.moving = None;
                ui.selection.captured = None;
                ui.color_changed();
            }
            return InputResult::New;
        }
        if let (Key::Named(NamedKey::ArrowLeft | NamedKey::ArrowRight), Some(row)) =
            (key, self.highlight)
        {
            let open = self.has_children(row) && !self.rows[row].folded;
            match key {
                Key::Named(NamedKey::ArrowLeft) if open => self.fold(element, ui, row, true),
                Key::Named(NamedKey::ArrowLeft) => match self.parent(row) {
                    Some(parent) => self.highlight_row(element, ui, parent),
                    None => return InputResult::None,
                },
                _ if open => self.highlight_row(element, ui, row + 1),
                _ if self.has_children(row) => self.fold(element, ui, row, false),
                _ => return InputResult::None,
            }
            return InputResult::New;
        }
        let last = self.shown.len() - 1;
        let page = ((self.view.y - 2.0 * self.pad) / self.row).floor().max(1.0) as usize;
        let at = self.highlight.and_then(|row| self.position(row));
        let target = match (key, at) {
            (Key::Named(NamedKey::ArrowDown), None) => 0,
            (Key::Named(NamedKey::ArrowUp), None) => last,
            (Key::Named(NamedKey::PageDown), None) => page.min(last),
            (Key::Named(NamedKey::PageUp), None) => 0,
            (Key::Named(NamedKey::ArrowDown), Some(i)) => (i + 1).min(last),
            (Key::Named(NamedKey::ArrowUp), Some(i)) => i.saturating_sub(1),
            (Key::Named(NamedKey::PageDown), Some(i)) => (i + page).min(last),
            (Key::Named(NamedKey::PageUp), Some(i)) => i.saturating_sub(page),
            _ => return InputResult::None,
        };
        self.highlight_row(element, ui, self.shown[target]);
        InputResult::New
    }
}
