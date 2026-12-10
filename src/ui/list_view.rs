//! A list of rows that lays out and draws only the rows in view, so it holds
//! any number of them.

use std::{ops::Range, time::Instant};

use winit::{
    event::{ElementState, KeyEvent, MouseButton},
    keyboard::{Key, NamedKey},
};

use crate::{
    graphics::{Resources, formats::RGBA},
    primitives::Vec2,
    ui::{
        BuildContext, DrawInfo, FontSize, InputResult, Ui, UiElement, UiEvent, UiRef, UiUnit,
        click::ClickCounter,
        events::Recipient,
        materials::{MatType, UiInstance},
        popup::LabelRow,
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

/// One row: a label, and dimmed beside it at the right end a detail.
#[derive(Clone, Debug, Default)]
pub struct ListRow {
    pub label: String,
    pub detail: String,
}

/// Rows of the theme's row height in a column that scrolls. One row can be
/// highlighted: a click highlights it and reports `UiEvent::Choice` with its
/// index, a double click reports `UiEvent::Submit`, and Up, Down, Page Up and
/// Page Down move the highlight, reporting `Choice`.
pub struct ListView {
    pub width: UiUnit,
    pub height: UiUnit,
    pub message: u16,
    /// The element its reports go to instead of the application.
    pub(crate) owner: Option<usize>,
    rows: Vec<ListRow>,
    highlight: Option<usize>,
    hovered: Option<usize>,
    /// How far the rows are scrolled up, in physical pixels.
    scroll: f32,
    /// The size laid out, the row height, the padding above and below the
    /// rows and the scrollbar's strip, in physical pixels.
    view: Vec2<f32>,
    row: f32,
    pad: f32,
    gutter: f32,
    bar_hovered: bool,
    /// Where on the thumb it was taken, while it is dragged.
    drag: Option<f32>,
    clicks: ClickCounter,
    /// The laid-out texts of the rows drawn last.
    texts: Vec<RowText>,
    /// Counts the row sets, so a text of an earlier set is never drawn.
    generation: u64,
}

struct RowText {
    row: usize,
    generation: u64,
    /// The label's room, in physical pixels.
    width: f32,
    text: LabelRow,
}

impl Default for ListView {
    fn default() -> Self {
        Self {
            width: UiUnit::FILL,
            height: UiUnit::FILL,
            message: 0,
            owner: None,
            rows: Vec::new(),
            highlight: None,
            hovered: None,
            scroll: 0.0,
            view: Vec2::zero(),
            row: 0.0,
            pad: 0.0,
            gutter: 0.0,
            bar_hovered: false,
            drag: None,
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

    /// Shows `rows` from the top, with `highlight` highlighted and scrolled
    /// into view, without reporting it. `element` is the list.
    pub fn set_rows(
        ui: &mut Ui,
        mut element: UiRef,
        rows: Vec<ListRow>,
        highlight: Option<usize>,
    ) {
        let this = unsafe { element.as_mut() }.downcast_mut::<Self>();
        this.rows = rows;
        this.generation += 1;
        this.scroll = 0.0;
        this.hovered = None;
        this.highlight = highlight.filter(|&i| i < this.rows.len());
        if let Some(i) = this.highlight {
            this.reveal(i);
        }
        ui.color_changed();
        ui.rehover = true;
    }

    fn content(&self) -> f32 {
        self.rows.len() as f32 * self.row + 2.0 * self.pad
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

    fn top_of(&self, element: UiRef, row: usize) -> f32 {
        element.pos.y + self.pad + row as f32 * self.row - self.scroll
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

    /// Scrolls by the least that shows `row`.
    fn reveal(&mut self, row: usize) {
        let top = self.pad + row as f32 * self.row;
        if top - self.pad < self.scroll {
            self.scroll = top - self.pad;
        } else if top + self.row + self.pad > self.scroll + self.view.y {
            self.scroll = top + self.row + self.pad - self.view.y;
        }
        self.scroll = self.scroll.clamp(0.0, self.max_scroll());
    }

    /// The rows wholly or partly in view.
    fn visible(&self) -> Range<usize> {
        if self.row <= 0.0 {
            return 0..0;
        }
        let first = ((self.scroll - self.pad) / self.row).floor().max(0.0) as usize;
        let end = ((self.scroll + self.view.y - self.pad) / self.row).ceil().max(0.0) as usize;
        first.min(self.rows.len())..end.min(self.rows.len())
    }

    fn row_at(&self, element: UiRef, at: Vec2<f32>) -> Option<usize> {
        let local = at - element.pos;
        if local.x < 0.0 || local.x >= self.rows_width() || local.y < 0.0 {
            return None;
        }
        if local.y >= self.view.y {
            return None;
        }
        let y = local.y + self.scroll - self.pad;
        let row = (y / self.row).floor();
        (row >= 0.0 && (row as usize) < self.rows.len()).then_some(row as usize)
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

    /// Lays out the texts of the rows in `range` that have none yet, in the
    /// slots of rows no longer shown.
    fn lay_out(&mut self, range: Range<usize>, width: f32, info: &DrawInfo) {
        let size = FontSize::Body.resolve(&info.theme.metrics);
        let physical = size * info.scale_factor;
        let generation = self.generation;
        let current = |text: &RowText, row: usize| {
            text.row == row
                && text.generation == generation
                && text.width == width
                && text.text.label.built_font_size == physical
        };
        let gap = DETAIL_GAP * info.scale_factor;
        for row in range.clone() {
            if self.texts.iter().any(|text| current(text, row)) {
                continue;
            }
            let free = self.texts.iter().position(|text| {
                !range.contains(&text.row) || text.generation != generation || text.width != width
            });
            let slot = match free {
                Some(i) => &mut self.texts[i],
                None => self.texts.push_mut(RowText {
                    row,
                    generation,
                    width,
                    text: row_text(),
                }),
            };
            slot.row = row;
            slot.generation = generation;
            slot.width = width;
            let ListRow { label, detail } = &self.rows[row];
            let text = &mut slot.text;
            let space = Vec2::new(width, f32::MAX);
            text.shortcut
                .build_with(detail, info.font, size, info.scale_factor, space);
            let room = Vec2::new((width - text.shortcut.size.x - gap).max(0.0), f32::MAX);
            text.label
                .build_with(label, info.font, size, info.scale_factor, room);
        }
    }

    fn text_of(&self, row: usize) -> Option<&LabelRow> {
        self.texts
            .iter()
            .find(|text| text.row == row && text.generation == self.generation)
            .map(|text| &text.text)
    }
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
        let theme = info.theme;
        let colors = &theme.colors;
        let width = self.rows_width();
        let inset = (INSET * scale).round();
        let range = self.visible();
        self.lay_out(range.clone(), width - 2.0 * inset, info);

        let mut rows = info.inner(info.z_index);
        rows.clip(element.pos, Vec2::new(width, self.view.y));
        for row in range {
            let top = self.top_of(element, row);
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
            if let Some(text) = self.text_of(row) {
                let left = element.pos.x + inset;
                let right = element.pos.x + width - inset;
                text.draw(
                    resources,
                    &rows,
                    left,
                    right,
                    top,
                    self.row,
                    (colors.text, colors.dim),
                );
            }
        }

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

        let (hovered, bar_hovered) = match event {
            UiEvent::HoverEnd => (None, false),
            _ => (
                self.row_at(element, at),
                self.on_bar(element, at),
            ),
        };
        if hovered != self.hovered || bar_hovered != self.bar_hovered {
            self.hovered = hovered;
            self.bar_hovered = bar_hovered;
            ui.color_changed();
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
                let clicks = self.clicks.click(at, Instant::now());
                self.highlight_row(element, ui, row);
                if clicks == 2 {
                    self.report(element, ui, UiEvent::Submit);
                }
                InputResult::New
            }
            UiEvent::Move | UiEvent::HoverEnd => InputResult::New,
            _ => InputResult::None,
        }
    }

    fn key_event(&mut self, element: UiRef, ui: &mut Ui, event: &KeyEvent) -> InputResult {
        if event.state != ElementState::Pressed || self.rows.is_empty() {
            return InputResult::None;
        }
        let last = self.rows.len() - 1;
        let page = ((self.view.y - 2.0 * self.pad) / self.row).floor().max(1.0) as usize;
        let target = match (&event.logical_key, self.highlight) {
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
        self.highlight_row(element, ui, target);
        InputResult::New
    }
}
