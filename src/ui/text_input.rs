use std::{
    range::Range,
    time::{Duration, Instant},
};

use winit::{
    event::{ElementState, KeyEvent, MouseButton},
    keyboard::{Key, KeyCode, NamedKey},
    window::CursorIcon,
};

use crate::{
    graphics::{Resources, formats::RGBA},
    hex_rgba,
    primitives::Vec2,
    ui::{
        Align, BuildContext, DrawInfo, InputResult, Text, TextInputContext, Ui, UiElement, UiEvent,
        UiRef,
        callback::StateChangeCtx,
        events::Recipient,
        click::ClickCounter,
        keys::shortcut_key,
        materials::{MSDFVertex, MatType, UiInstance},
        system::KeyModifiers,
        text_edit::{EditKind, History, Snapshot, word_at, word_left, word_right},
        text_layout::{TextLayout, TextLine},
        units::FlexAlign,
        widget::{Focusable, Widget},
    },
};

/// How long the caret stays on, and then off.
const CARET_BLINK: Duration = Duration::from_millis(500);

pub struct TextInput {
    pub placeholder: &'static str,
    pub placeholder_color: RGBA,

    pub text: String,
    pub color: RGBA,
    pub layout: TextLayout,
    pub align: Align,

    pub selectable: bool,
    pub focus_on_click: bool,
    /// Enter writes a line break instead of submitting. A field the user is
    /// meant to compose a paragraph in, rather than one line they send.
    pub multiline: bool,
    /// Losing the focus leaves the selection standing. A control outside the
    /// field can then act on what is selected in it — which it could not if the
    /// click that reached the control had already cleared it.
    pub keep_selection: bool,
    pub cursor: Option<InputCursor>,
    pub selection: Option<Selection>,
    /// The column a run of up/down keeps, in the pen's own units. Held across
    /// the run and dropped by every other cursor move, so crossing a short line
    /// does not pull the cursor left for the rest of the run.
    goal_x: Option<f32>,
    /// Ranges tinted behind the text, drawn like a selection but owned by the
    /// caller: what the field says *about* its content, not what the pointer is
    /// doing to it.
    pub highlights: Vec<Highlight>,
    history: History,
    clicks: ClickCounter,
    /// How far a line that does not wrap is moved left to keep the caret in
    /// view, in pixels.
    scroll: f32,

    pub message: u16,
    /// The element its reports go to instead of the application.
    pub(crate) owner: Option<usize>,
    pub on_input: Option<fn(&mut TextInputContext)>,
    pub state_change: Option<fn(StateChangeCtx)>,

    pub dirty: bool,
}

/// Every index this widget takes or hands out — the cursor, a selection, a
/// highlight — counts **characters of `text`**. Glyphs are not the same count:
/// a line break and a collapsed space lay out none, so a glyph index is one
/// character short per break before it. Glyph indices live inside drawing and
/// hit testing only, and a glyph's own `index` and [`TextInput::glyph_of_char`]
/// are the only way across.
impl TextInput {
    pub fn from(text: Text) -> Self {
        Self {
            placeholder: "Text",
            placeholder_color: RGBA::grey(150),

            text: text.text,
            color: text.color,
            layout: text.layout,
            align: text.align,
            selectable: text.selectable,
            focus_on_click: false,
            multiline: false,
            keep_selection: false,
            cursor: None,
            selection: None,
            goal_x: None,
            highlights: Vec::new(),
            history: History::default(),
            clicks: ClickCounter::default(),
            scroll: 0.0,

            message: 0,
            owner: None,
            on_input: Some(default_on_input),
            state_change: None,
            dirty: false,
        }
    }
    /// Paints `range` line by line, the way a selection is painted: a run that
    /// continues past the end of a line fills to the field's right edge, so a
    /// wrapped range reads as one block rather than as ragged pieces.
    fn fill_range(
        &self,
        range: Range<usize>,
        color: RGBA,
        element: UiRef,
        line_height: i16,
        resources: &mut Resources,
        info: &mut DrawInfo,
    ) {
        let gl_len = self.layout.glyphs.len();
        if range.start >= range.end || gl_len == 0 {
            return;
        }

        for (line_idx, line) in self.layout.lines.iter().enumerate() {
            let line_start = line.start_char;
            let line_end = self.line_char_end(line);
            if line_end <= range.start || line_start >= range.end {
                continue;
            }

            let x_start = self.caret_x(line, range.start.max(line_start)) as i16;

            // A run that carries on past this line fills to the field's right
            // edge, so a wrapped range reads as one block and not as pieces.
            let x_end = if range.end >= line_end && line.end < gl_len {
                (element.pos.x as i16 + element.size.x) as f32
            } else {
                self.caret_x(line, range.end.min(line_end))
            }
            .ceil() as i16;

            let y = self.line_y(line_idx) as i16;
            resources.ui.add(
                MatType::Basic,
                UiInstance {
                    color,
                    border_color: RGBA::ZERO,
                    border: [0; 4],
                    pos: Vec2::new(x_start, y),
                    size: Vec2::new((x_end - x_start).max(1), line_height),
                    corner: 0,
                },
                info,
            );
        }
    }

    /// The first glyph at or after character `at`. The layout is built in
    /// character order, so this is a binary search rather than a scan.
    fn glyph_of_char(&self, at: usize) -> usize {
        self.layout
            .glyphs
            .partition_point(|g| (g.index as usize) < at)
    }

    /// One past the last character of `line` — where a click past the end of
    /// that line lands, which is the break itself rather than the first
    /// character of the next line.
    fn line_char_end(&self, line: &TextLine) -> usize {
        match line
            .end
            .checked_sub(1)
            .filter(|i| *i >= line.start)
            .and_then(|i| self.layout.glyphs.get(i))
        {
            Some(glyph) => glyph.index as usize + 1,
            // A line that laid out nothing begins and ends at the same
            // character: the break that opened it is the one that closes it.
            None => line.start_char,
        }
    }

    /// The top left corner of the caret for character `ci`, in the same screen
    /// space the glyphs are placed in. What a field has to know to scroll the
    /// caret into view, and the one place the line a character sits on and the
    /// column it sits at are answered together.
    pub fn caret_pos(&self, ci: usize) -> Vec2<f32> {
        let line_idx = self.cursor_line_idx(ci);
        let y = self.line_y(line_idx);
        match self.layout.lines.get(line_idx) {
            Some(line) => Vec2::new(self.caret_x(line, ci), y),
            None => Vec2::new(0.0, y),
        }
    }

    /// Where the pen starts on `line`: the sum [`TextLayout::place`] moved its
    /// glyphs by, read back instead of stored — a line that laid out no glyph
    /// at all has none to read it off.
    fn line_x(&self, line: &TextLine) -> f32 {
        let (offset, space) = self.layout.applied.unwrap_or_default();
        self.align.get_x(space.x, line.width, offset.x)
    }

    /// The top of line `line_idx`. Lines are one box high and tile from the
    /// offset the glyphs were placed at.
    fn line_y(&self, line_idx: usize) -> f32 {
        let offset_y = self.layout.applied.map_or(0.0, |(offset, _)| offset.y);
        offset_y + line_idx as f32 * self.layout.line_height
    }

    /// The character a click at `x` on `line` lands before, snapping at the
    /// midpoints between glyphs — the same borders the caret is drawn on.
    fn char_at_x(&self, line: &TextLine, x: f32) -> usize {
        let glyphs = &self.layout.glyphs;
        let end = line.end.min(glyphs.len());
        let origin = self.line_x(line);
        let mut left = origin;

        for i in line.start..end {
            let right = if i + 1 < end {
                glyphs[i + 1].pos.x
            } else {
                origin + line.width
            };
            if x < (left + right) * 0.5 {
                return glyphs[i].index as usize;
            }
            left = right;
        }
        self.line_char_end(line)
    }

    /// Where the caret stands for character `ci` on `line`: the pen before the
    /// glyph it points at, or the end of the line when it points past the last
    /// one. An empty line has no glyph to measure at all, and its caret would
    /// otherwise be left standing where the line above ended.
    fn caret_x(&self, line: &TextLine, ci: usize) -> f32 {
        let gi = self.glyph_of_char(ci);
        if gi > line.start && gi < line.end {
            self.layout.glyphs[gi].pos.x
        } else if gi <= line.start {
            self.line_x(line)
        } else {
            self.line_x(line) + line.width
        }
    }

    fn char_len(&self) -> usize {
        self.text.chars().count()
    }

    /// Replaces the text from outside; what was typed before cannot be undone.
    pub fn set_new(&mut self, text: String) {
        self.text = text;
        self.history.clear();
        self.dirty = true;
    }

    pub fn push_text(&mut self, text: &str) {
        self.text += text;
        self.history.clear();
        self.dirty = true;
    }

    /// Takes the keyboard focus, as a click on the field does.
    pub fn focus(&mut self, ui: &mut Ui, element: UiRef) {
        ui.set_focus(element);
        self.begin_editing(ui, element);
    }

    fn begin_editing(&mut self, ui: &mut Ui, element: UiRef) {
        if let Some(state_change) = self.state_change {
            let cxt = StateChangeCtx::new(ui, element, StateChange::Focus);
            state_change(cxt);
        }
        ui.schedule(element, Instant::now());
    }

    fn set_cursor(&mut self, index: usize) {
        // Every move but up/down sets the column afresh.
        self.goal_x = None;
        self.cursor = Some(InputCursor {
            index,
            start_time: Instant::now(),
            is_on: true,
        });
    }

    /// Selects the whole text and puts the cursor at its end.
    pub fn select_all(&mut self) {
        let len = self.char_len();
        self.set_cursor(len);
        self.selection = (len > 0).then_some(Selection {
            anchor: 0,
            range: len,
        });
    }

    pub fn set_new_cursor(&mut self) {
        let index = self.char_len();
        self.set_cursor(index);
    }

    pub fn unfocus(ui: &mut Ui, mut element: UiRef, change: StateChange) {
        let this: &mut Self = unsafe { element.as_mut().downcast_mut() };

        if let Some(cursor) = &this.cursor
            && cursor.is_on
        {
            ui.color_changed();
        } else if this.selection.is_some() {
            ui.color_changed();
        }
        this.cursor = None;
        if !this.keep_selection {
            this.selection = None;
        }

        if let Some(state_change) = this.state_change {
            let cxt = StateChangeCtx::new(ui, element, change);
            state_change(cxt);
        }

        ui.cancel(element.id);
        let event = if matches!(change, StateChange::Submit) {
            UiEvent::Submit
        } else {
            UiEvent::UnFocus
        };

        Recipient::of(this.message, this.owner).send(ui, &element, event);
    }

    pub fn try_select(&mut self, ui: &mut Ui) {
        if self.text.is_empty() {
            return;
        }

        let cursor_pos = ui.cursor_pos.into_f32();
        let new_range = self.hit_test(cursor_pos);
        let Some(anchor) = self
            .selection
            .map(|s| s.anchor)
            .or_else(|| self.cursor.as_ref().map(|c| c.index))
        else {
            return;
        };

        // Dragged back onto the anchor is no selection at all — leaving an
        // empty one standing would swallow the next arrow key, which reads a
        // selection as something to step out of.
        self.selection = (anchor != new_range).then_some(Selection {
            anchor,
            range: new_range,
        });
        // The cursor follows the dragging end, so shift-arrow carries on from
        // where the drag stopped rather than from where it started.
        if self.cursor.is_some() {
            self.set_cursor(new_range);
        }

        ui.color_changed();
    }

    pub fn point_cursor(&mut self, ui: &mut Ui) {
        let cursor_pos: Vec2<f32> = ui.cursor_pos.into_f32();
        let new_i = self.hit_test(cursor_pos);

        // A field with no cursor is not being edited: a click must not leave a
        // caret standing in one that nothing blinks and nothing clears.
        if self.cursor.as_ref().is_some_and(|c| c.index != new_i) {
            self.set_cursor(new_i);
            ui.color_changed();
        }
    }

    /// Returns the character index closest to `cursor_pos` in screen space:
    /// the line whose box the click falls in — clamped to the first and the
    /// last, so a click above or below the run still lands in it — and then the
    /// insertion point by pen midpoint within that line. Lines are found by
    /// their box and not by glyph ink, which is the only thing an empty line
    /// between two breaks has.
    pub fn hit_test(&self, cursor_pos: Vec2<f32>) -> usize {
        if self.layout.lines.is_empty() {
            return 0;
        }
        if self.text.is_empty() {
            // What is laid out is the placeholder, not the text.
            return 0;
        }

        let height = self.layout.line_height.max(1.0);
        let top = self.line_y(0);
        let line_idx = ((cursor_pos.y - top) / height)
            .max(0.0)
            .min(self.layout.lines.len() as f32 - 1.0) as usize;

        self.char_at_x(&self.layout.lines[line_idx], cursor_pos.x)
    }

    /// Extends or starts a selection from the current cursor to `index`.
    pub fn extend_selection_to(&mut self, index: usize) {
        let cursor_i = self.cursor.as_ref().unwrap().index;
        let anchor = self.selection.map(|s| s.anchor).unwrap_or(cursor_i);
        self.selection = if anchor != index {
            Some(Selection {
                anchor,
                range: index,
            })
        } else {
            None
        };

        if self.cursor.is_some() {
            self.set_cursor(index);
        }
    }

    /// The first character of the line the cursor is on.
    fn line_start_for(&self, cursor_i: usize) -> usize {
        for line in &self.layout.lines {
            if cursor_i <= self.line_char_end(line) {
                return line.start_char;
            }
        }
        0
    }

    /// The last character of the line the cursor is on, the break excluded.
    fn line_end_for(&self, cursor_i: usize) -> usize {
        for line in &self.layout.lines {
            if cursor_i <= self.line_char_end(line) {
                return self.line_char_end(line);
            }
        }
        self.char_len()
    }

    /// Which line the cursor is on.
    fn cursor_line_idx(&self, cursor_i: usize) -> usize {
        for (i, line) in self.layout.lines.iter().enumerate() {
            if cursor_i <= self.line_char_end(line) {
                return i;
            }
        }
        self.layout.lines.len().saturating_sub(1)
    }

    /// Moves the cursor to `target`, extending the selection with `extend`.
    fn step(&mut self, target: usize, extend: bool) {
        if extend {
            self.extend_selection_to(target);
        } else {
            self.selection = None;
            self.set_cursor(target);
        }
    }

    /// The selected characters, if any are.
    fn selected(&self) -> Option<Range<usize>> {
        self.selection
            .map(|s| s.range())
            .filter(|r| r.start != r.end)
    }

    fn cursor_index(&self) -> usize {
        self.cursor.as_ref().map_or(0, |c| c.index)
    }

    /// Writes `text` where the cursor is, over the selection if there is one.
    /// One typed character and a whole pasted paragraph are the same edit.
    fn insert(&mut self, ui: &mut Ui, element: UiRef, text: &str) {
        let at = self.cursor_index();
        let range = self.selected().unwrap_or(Range { start: at, end: at });
        let single = text.chars().count() == 1 && range.start == range.end;
        let kind = if single {
            EditKind::Type
        } else {
            EditKind::Replace
        };
        let before_is_space = self.text[..char_to_byte(&self.text, at)]
            .chars()
            .next_back()
            .is_some_and(char::is_whitespace);
        let word_start = before_is_space && !text.starts_with(char::is_whitespace);
        self.edit(ui, element, range, text, kind, word_start);
    }

    /// Deletes the selection, or what `range` gives for the cursor: the one
    /// edit every deleting key makes.
    fn erase(
        &mut self,
        ui: &mut Ui,
        element: UiRef,
        range: impl FnOnce(&Self, usize) -> Range<usize>,
    ) {
        let range = match self.selected() {
            Some(selected) => selected,
            None => range(self, self.cursor_index()),
        };
        if range.start == range.end {
            return;
        }
        let kind = if range.end - range.start == 1 && self.selected().is_none() {
            EditKind::Erase
        } else {
            EditKind::Replace
        };
        self.edit(ui, element, range, "", kind, false);
    }

    /// Replaces the characters in `range` with `text`, as one undoable edit.
    fn edit(
        &mut self,
        ui: &mut Ui,
        element: UiRef,
        range: Range<usize>,
        text: &str,
        kind: EditKind,
        word_start: bool,
    ) {
        let (text_now, cursor, selection) = (&self.text, &self.cursor, self.selection);
        self.history
            .record(kind, word_start, || snapshot(text_now, cursor, selection));
        let start = char_to_byte(&self.text, range.start);
        let end = char_to_byte(&self.text, range.end);
        self.text.replace_range(start..end, text);
        self.selection = None;
        self.set_cursor(range.start + text.chars().count());
        self.changed(ui, element);
    }

    fn changed(&mut self, ui: &mut Ui, element: UiRef) {
        self.dirty = true;
        ui.layout_changed();
        Recipient::of(self.message, self.owner).send(ui, &element, UiEvent::TextInput);
    }

    fn undo(&mut self, ui: &mut Ui, element: UiRef) {
        let (text, cursor, selection) = (&self.text, &self.cursor, self.selection);
        if let Some(previous) = self.history.undo(|| snapshot(text, cursor, selection)) {
            self.restore(ui, element, previous);
        }
    }

    fn redo(&mut self, ui: &mut Ui, element: UiRef) {
        let (text, cursor, selection) = (&self.text, &self.cursor, self.selection);
        if let Some(next) = self.history.redo(|| snapshot(text, cursor, selection)) {
            self.restore(ui, element, next);
        }
    }

    fn restore(&mut self, ui: &mut Ui, element: UiRef, state: Snapshot) {
        self.text = state.text;
        self.set_cursor(state.cursor);
        self.selection = state.selection;
        self.changed(ui, element);
    }

    /// Scrolls a line that does not wrap so the caret is inside the field,
    /// which spans `left` to `left + width`. Returns whether it moved.
    fn reveal_caret(&mut self, left: f32, width: f32) -> bool {
        if self.layout.white_space.wrap() {
            return false;
        }
        let caret_width = (self.layout.line_height / 12.0).max(1.0);
        let mut scroll = self.scroll;
        if let Some(cursor) = &self.cursor {
            let x = self.caret_pos(cursor.index).x;
            if x < left {
                scroll -= left - x;
            } else if x + caret_width > left + width {
                scroll += x + caret_width - (left + width);
            }
        }
        // Never past either end of the text.
        let overflow = self.layout.size.x + caret_width - width;
        scroll = scroll.clamp(0.0, overflow.max(0.0));
        let by = scroll - self.scroll;
        if by == 0.0 {
            return false;
        }
        self.scroll = scroll;
        self.layout.shift(Vec2::new(-by, 0.0));
        true
    }

    fn reveal_caret_in(&mut self, ui: &mut Ui, element: UiRef) {
        if self.reveal_caret(element.pos.x, element.size.x as f32) {
            ui.color_changed();
        }
    }

    /// What is selected, or nothing when the selection is empty — an anchor
    /// the user set and then never dragged off is a cursor, not a selection.
    pub fn selected_text(&self) -> Option<String> {
        let range = self.selection.as_ref()?.range();
        (range.end > range.start).then(|| {
            self.text
                .chars()
                .skip(range.start)
                .take(range.end - range.start)
                .collect()
        })
    }

    /// Puts the selection on the clipboard. Nothing selected is nothing
    /// copied — a field does not fall back to handing over the whole line.
    #[cfg(feature = "clipboard")]
    fn copy(&self) {
        if let Some(text) = self.selected_text() {
            crate::clipboard::set_text(text);
        }
    }

    #[cfg(feature = "clipboard")]
    fn cut(&mut self, ui: &mut Ui, element: UiRef) {
        if let Some(text) = self.selected_text() {
            crate::clipboard::set_text(text);
            self.erase(ui, element, |_, at| Range { start: at, end: at });
        }
    }

    #[cfg(feature = "clipboard")]
    fn paste(&mut self, ui: &mut Ui, element: UiRef) {
        if let Some(mut text) = crate::clipboard::text() {
            if !self.multiline {
                // One line takes the first line of what was copied.
                text.truncate(text.find('\n').unwrap_or(text.len()));
            }
            if !text.is_empty() {
                self.insert(ui, element, &text);
            }
        }
    }
}

impl Widget for TextInput {
    fn build_layout(&mut self, _: &mut [UiElement], context: &mut BuildContext) {
        let mut offset = context.pos_child(FlexAlign::default(), Vec2::zero());
        let align_size = context.space();

        context.place(context.element_size, Vec2::zero());

        offset.y = self.align.get_y(align_size.y, self.layout.size.y, offset.y);

        context.apply_pos(offset);
        // A fitted box is slightly shorter than the line, so this can be just below 0.
        offset.y = offset.y.round();

        let left = offset.x;
        if !self.layout.white_space.wrap() {
            offset.x -= self.scroll;
        }
        self.layout.place(self.align, align_size, offset);
        // The text may have changed under the caret.
        self.reveal_caret(left, context.element_size.x);
    }

    fn build_size(&mut self, _: &mut [UiElement], context: &mut BuildContext) {
        let size = Vec2::new(context.fill_size_x(1.0), self.layout.size.y);
        context.place(size, Vec2::zero());
        context.apply_size(size);
    }

    fn predict_size(&mut self, context: &mut BuildContext) {
        context.fill_x(1.0);

        let text = if self.text.is_empty() {
            if self.placeholder.is_empty() {
                "\u{200B}"
            } else {
                self.placeholder
            }
        } else {
            &self.text
        };

        // A layout pass asks every element in the tree, and one keystroke marks
        // exactly one of them dirty; the rest already hold the glyphs the
        // rebuild would produce.
        if self.dirty || !self.layout.is_current(text, context) {
            self.layout.build(text, context);
        }
        self.dirty = false;

        context.predict(Vec2::new(0.0, self.layout.size.y));
    }

    fn draw_data(&mut self, element: UiRef, resources: &mut Resources, info: &mut DrawInfo) {
        let font = self.layout.font(info.font);
        let color = if self.text.is_empty() {
            self.placeholder_color
        } else {
            self.color
        };
        if !self.layout.white_space.wrap() {
            let size = Vec2::new(element.size.x as f32, element.size.y as f32);
            info.clip(element.pos, size);
        }
        let mat = font.material();
        let mut batch = resources.ui.batch_data::<MSDFVertex>(mat, info);

        self.layout
            .push_glyphs(&mut batch, font, Vec2::zero(), |_| color);
        drop(batch);

        let line_height = self.layout.line_height as i16;

        // Behind the pointer's own selection: a highlight says something about
        // the text that outlives the click, so the selection has to stay
        // readable on top of it.
        for hl in &self.highlights {
            self.fill_range(hl.range, hl.color, element, line_height, resources, info);
        }

        if let Some(selection) = &self.selection {
            let range = selection.range();

            if range.start != range.end {
                self.fill_range(
                    range,
                    hex_rgba!("#ff6b35a1"),
                    element,
                    line_height,
                    resources,
                    info,
                );
            }
        } else if let Some(cursor) = &self.cursor
            && cursor.is_on
        {
            let caret = self.caret_pos(cursor.index);
            let posx = caret.x as i16;
            let y = caret.y as i16;

            resources.ui.add(
                MatType::Basic,
                UiInstance {
                    color: self.color,
                    border_color: RGBA::ZERO,
                    border: [0; 4],
                    pos: Vec2::new(posx, y),
                    size: Vec2::new((line_height / 12).max(1), line_height),
                    corner: 0,
                },
                info,
            );
        }
    }

    /// The caret blink. A cursor move restarts the phase without rescheduling,
    /// so the next tick can come early; it then only sets the right deadline.
    fn tick(&mut self, _: UiRef, ui: &mut Ui, now: Instant) -> Option<Instant> {
        let cursor = self.cursor.as_mut()?;
        let phase = (now.saturating_duration_since(cursor.start_time).as_millis()
            / CARET_BLINK.as_millis()) as u32;
        let should_be_on = phase.is_multiple_of(2);
        if cursor.is_on != should_be_on {
            cursor.is_on = should_be_on;
            ui.color_changed();
        }
        Some(cursor.start_time + CARET_BLINK * (phase + 1))
    }

    fn interaction(&mut self, element: UiRef, ui: &mut Ui, event: UiEvent) -> InputResult {
        match event {
            // Losing the focus is not submitting: a click elsewhere, or another
            // input taking over, must not read as the user having pressed enter.
            UiEvent::End if self.cursor.is_some() => {
                Self::unfocus(ui, element, StateChange::ClickOutside);
                return InputResult::None;
            }
            // Tab arrived here: the whole text is selected, ready to be typed over.
            UiEvent::Focus => {
                if self.cursor.is_none() {
                    self.begin_editing(ui, element);
                }
                self.select_all();
                ui.color_changed();
            }
            UiEvent::Press(MouseButton::Left) if self.selectable => {
                ui.selection.set_capture(element);
                self.history.break_run();
                if self.focus_on_click && self.cursor.is_none() {
                    self.focus(ui, element);
                    self.set_new_cursor();
                    ui.color_changed();
                }
                let at = ui.cursor_pos.into_f32();
                let clicks = self.clicks.click(at, Instant::now());
                // Shift-clicking extends what is already selected to the click,
                // so the anchor stays where the selection was started and the
                // drag that may follow carries on from there.
                if ui.modifiers.contains(KeyModifiers::Shift) && self.cursor.is_some() {
                    let target = self.hit_test(at);
                    self.extend_selection_to(target);
                } else if clicks == 2 && self.cursor.is_some() {
                    let word = word_at(&self.text, self.hit_test(at));
                    self.set_cursor(word.end);
                    self.selection = Some(Selection {
                        anchor: word.start,
                        range: word.end,
                    });
                } else if clicks == 3 && self.cursor.is_some() {
                    self.select_all();
                } else {
                    self.selection = None;
                    self.point_cursor(ui);
                }
                ui.color_changed();
            }
            UiEvent::Move if ui.selection.is_captured(element) => {
                self.try_select(ui);
            }
            // A field has no scroll of its own — it is laid out at the height of
            // its text — so the wheel belongs to whatever is behind it. Claiming
            // it here stops the panel a field sits in from scrolling whenever
            // the pointer happens to rest on one.
            UiEvent::Scroll(_) => return InputResult::None,
            _ => (),
        };

        if self.selectable {
            ui.cursor_icon = CursorIcon::Text;
        }
        self.reveal_caret_in(ui, element);

        InputResult::New
    }

    /// Returns `None` for keys the field has no use for, such as Tab or an
    /// application's Ctrl shortcuts, so they reach whoever is next.
    fn key_event(&mut self, element: UiRef, ui: &mut Ui, event: &KeyEvent) -> InputResult {
        if event.state != ElementState::Pressed {
            return InputResult::None;
        }

        let result = self.key(element, ui, event);
        if self.cursor.is_some() {
            self.reveal_caret_in(ui, element);
        }
        result
    }

    fn focusable(&self) -> Focusable {
        if self.selectable && self.focus_on_click {
            Focusable::Caret
        } else {
            Focusable::No
        }
    }
}

impl TextInput {
    fn key(&mut self, element: UiRef, ui: &mut Ui, event: &KeyEvent) -> InputResult {
        let shift = ui.modifiers.contains(KeyModifiers::Shift);
        let ctrl = ui.modifiers.contains(KeyModifiers::Ctrl);

        if self.multiline && event.logical_key == Key::Named(NamedKey::Enter) && !ctrl {
            self.insert(ui, element, "\n");
            return InputResult::New;
        }

        if let Some(call) = self.on_input {
            let mut context = TextInputContext::new(ui, element, event);
            call(&mut context);

            if !matches!(context.submit, StateChange::None) {
                let reason = context.submit;
                Self::unfocus(ui, element, reason);
                ui.selection.focused = None;
                return InputResult::New;
            }

            if context.ingore {
                return InputResult::None;
            }
            if context.used {
                return InputResult::New;
            }
        }

        if ctrl && let Some(code) = shortcut_key(event) {
            let used = match code {
                KeyCode::KeyA => {
                    self.select_all();
                    ui.color_changed();
                    true
                }
                KeyCode::KeyZ if shift => {
                    self.redo(ui, element);
                    true
                }
                KeyCode::KeyZ => {
                    self.undo(ui, element);
                    true
                }
                KeyCode::KeyY => {
                    self.redo(ui, element);
                    true
                }
                #[cfg(feature = "clipboard")]
                KeyCode::KeyC => {
                    self.copy();
                    true
                }
                #[cfg(feature = "clipboard")]
                KeyCode::KeyX => {
                    self.cut(ui, element);
                    true
                }
                #[cfg(feature = "clipboard")]
                KeyCode::KeyV => {
                    self.paste(ui, element);
                    true
                }
                // Ctrl with an arrow or an erase key moves by words, below.
                _ => false,
            };
            if used {
                return InputResult::New;
            }
        }

        let Key::Named(name) = event.logical_key else {
            return self.type_text(ui, element, event, ctrl);
        };
        let cursor = self.cursor_index();
        match name {
            // The dedicated editing keys, on a keyboard that has them.
            #[cfg(feature = "clipboard")]
            NamedKey::Copy => self.copy(),
            #[cfg(feature = "clipboard")]
            NamedKey::Cut => self.cut(ui, element),
            #[cfg(feature = "clipboard")]
            NamedKey::Paste => self.paste(ui, element),
            NamedKey::ArrowLeft | NamedKey::ArrowRight => {
                let right = name == NamedKey::ArrowRight;
                self.history.break_run();
                match self.selected() {
                    // An arrow steps out of a selection to its side.
                    Some(range) if !shift && !ctrl => {
                        self.step(if right { range.end } else { range.start }, false);
                    }
                    _ => {
                        let target = match (right, ctrl) {
                            (true, true) => word_right(&self.text, cursor),
                            (false, true) => word_left(&self.text, cursor),
                            (true, false) => (cursor + 1).min(self.char_len()),
                            (false, false) => cursor.saturating_sub(1),
                        };
                        self.step(target, shift);
                    }
                }
                ui.color_changed();
            }
            NamedKey::ArrowUp | NamedKey::ArrowDown => {
                let up = name == NamedKey::ArrowUp;
                self.history.break_run();
                let line_idx = self.cursor_line_idx(cursor);
                let goal = match self.goal_x {
                    Some(x) => x,
                    None => match self.layout.lines.get(line_idx) {
                        Some(line) => self.caret_x(line, cursor),
                        None => 0.0,
                    },
                };

                // Off either end of the text the cursor goes to that end,
                // which is what a single-line field does with up and down.
                let target = if up {
                    match line_idx.checked_sub(1) {
                        Some(above) => self.char_at_x(&self.layout.lines[above], goal),
                        None => 0,
                    }
                } else {
                    match self.layout.lines.get(line_idx + 1) {
                        Some(below) => self.char_at_x(below, goal),
                        None => self.char_len(),
                    }
                };

                self.step(target, shift);
                self.goal_x = Some(goal);
                ui.color_changed();
            }
            NamedKey::Home | NamedKey::End => {
                self.history.break_run();
                let target = match (name == NamedKey::Home, ctrl) {
                    (true, true) => 0,
                    (false, true) => self.char_len(),
                    (true, false) => self.line_start_for(cursor),
                    (false, false) => self.line_end_for(cursor),
                };
                self.step(target, shift);
                ui.color_changed();
            }
            NamedKey::Backspace => self.erase(ui, element, |this, at| {
                let start = if ctrl {
                    word_left(&this.text, at)
                } else {
                    at.saturating_sub(1)
                };
                Range { start, end: at }
            }),
            NamedKey::Delete => self.erase(ui, element, |this, at| {
                let end = if ctrl {
                    word_right(&this.text, at)
                } else {
                    (at + 1).min(this.char_len())
                };
                Range { start: at, end }
            }),
            NamedKey::Tab => return InputResult::None,
            _ => return self.type_text(ui, element, event, ctrl),
        }
        InputResult::New
    }

    /// The text a key writes, such as a letter or a space.
    fn type_text(
        &mut self,
        ui: &mut Ui,
        element: UiRef,
        event: &KeyEvent,
        ctrl: bool,
    ) -> InputResult {
        match &event.text {
            Some(text) if !text.is_empty() && !ctrl && !text.chars().any(char::is_control) => {
                self.insert(ui, element, text);
                InputResult::New
            }
            _ => InputResult::None,
        }
    }
}

impl Default for TextInput {
    fn default() -> Self {
        Self {
            placeholder: "text eingeben",
            placeholder_color: RGBA::grey(150),

            text: String::new(),
            color: RGBA::WHITE,
            layout: TextLayout::default(),
            align: Align::Left,

            selectable: true,
            focus_on_click: true,
            multiline: false,
            keep_selection: false,
            cursor: None,
            selection: None,
            goal_x: None,
            highlights: Vec::new(),
            history: History::default(),
            clicks: ClickCounter::default(),
            scroll: 0.0,

            message: 0,
            owner: None,
            on_input: Some(default_on_input),
            state_change: None,

            dirty: true,
        }
    }
}

/// A range of the field's text tinted behind the glyphs. Indices are char
/// positions, the same unit the cursor and the selection count in.
#[derive(Clone, Debug)]
pub struct Highlight {
    pub range: Range<usize>,
    pub color: RGBA,
}

#[derive(Debug)]
pub struct InputCursor {
    /// The index into chars
    pub index: usize,
    pub start_time: Instant,
    pub is_on: bool,
}

fn snapshot(text: &str, cursor: &Option<InputCursor>, selection: Option<Selection>) -> Snapshot {
    Snapshot {
        text: text.to_string(),
        cursor: cursor.as_ref().map_or(0, |c| c.index),
        selection,
    }
}

fn char_to_byte(s: &str, char_idx: usize) -> usize {
    s.char_indices()
        .nth(char_idx)
        .map(|(i, _)| i)
        .unwrap_or(s.len())
}

fn default_on_input(ctx: &mut TextInputContext) {
    if ctx.event.logical_key == Key::Named(NamedKey::Enter) {
        ctx.submit = StateChange::Submit;
    } else if ctx.event.logical_key == Key::Named(NamedKey::Escape) {
        ctx.submit = StateChange::Escape
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Selection {
    pub range: usize,
    pub anchor: usize,
}

impl Selection {
    pub fn start(index: usize) -> Self {
        Self {
            range: index,
            anchor: index,
        }
    }

    pub fn update(&mut self, index: usize) {
        self.range = index;
    }

    pub fn range(&self) -> Range<usize> {
        if self.anchor <= self.range {
            Range {
                start: self.anchor,
                end: self.range,
            }
        } else {
            Range {
                start: self.range,
                end: self.anchor,
            }
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub enum StateChange {
    Focus,
    Submit,
    ClickOutside,
    Escape,
    None,
}
