use std::{ops::Range, rc::Rc};

use crate::ui::Align;
use crate::{
    graphics::{Batch, formats::RGBA},
    primitives::Vec2,
    ui::{BuildContext, Font, FontSize, font::RawGlyph, materials::MSDFVertex},
};

pub enum TextDirtyFlags {
    None,
    TextChanged,
    AddedChar,
    RemovedChar,
}

#[derive(Default)]
pub enum TextOverflow {
    /// Doesn't handle overflow
    Allow,
    #[default]
    /// Cuts text that goes out of the parent element
    Clip,
    /// Replaces overflowing text with "..."
    Ellipsis,
}

#[derive(Default)]
pub enum WhiteSpace {
    /// Collapses consecutive spaces and allows line wrapping.
    /// Default behavior for normal text content.
    Normal,

    /// Collapses consecutive spaces but prevents line wrapping.
    /// Text stays on a single line until manually broken.
    NoWrap,

    #[default]
    /// Preserves all spaces and line breaks exactly as written.
    /// No automatic wrapping.
    Pre,

    /// Preserves all spaces and line breaks, but also allows wrapping
    /// when the text exceeds the container width.
    PreWrap,

    /// Collapses multiple spaces but preserves line breaks.
    /// Allows wrapping between lines.
    PreLine,

    /// Like `PreWrap`, but allows wrapping even within sequences
    /// of spaces. Used in modern CSS for precise text editors.
    BreakSpaces,
}

impl WhiteSpace {
    pub fn newlines(&self) -> bool {
        matches!(
            self,
            WhiteSpace::Pre | WhiteSpace::PreWrap | WhiteSpace::PreLine | WhiteSpace::BreakSpaces
        )
    }

    pub fn wrap(&self) -> bool {
        !matches!(self, WhiteSpace::NoWrap | WhiteSpace::Pre)
    }

    pub fn collapses_spaces(&self) -> bool {
        matches!(
            self,
            WhiteSpace::Normal | WhiteSpace::NoWrap | WhiteSpace::PreLine
        )
    }
}

#[derive(Default)]
pub enum OverflowWrap {
    #[default]
    None,
    BreakWord,
}

pub struct TextLayout {
    pub font: Option<Rc<Font>>,
    pub font_size: FontSize,
    pub line_spacing: f32,
    pub overflow: TextOverflow,
    pub overflow_wrap: OverflowWrap,
    pub white_space: WhiteSpace,
    /// Gives every digit the same advance, so a changing number keeps its
    /// width and its digits stay in place.
    pub tabular_digits: bool,

    pub lines: Vec<TextLine>,
    pub glyphs: Vec<Glyph>,
    pub size: Vec2<f32>,
    /// The height of one line box, `build`'s own product: everything that has
    /// to sit on a line rather than on ink — the caret, a selection rect, the
    /// line a click lands on — measures in this and not in glyph bounds.
    pub line_height: f32,
    /// Bookkeeping, written by [`TextLayout::build`] and [`TextLayout::place`]
    /// and not meant to be set from outside.
    ///
    /// What the glyphs standing in `glyphs` were built from: the width they
    /// were wrapped to and the byte length of the text. A layout pass asks
    /// every element to lay itself out again, and for almost all of them
    /// nothing has changed — [`TextLayout::is_current`] is what makes that
    /// question free instead of a full rebuild.
    ///
    /// NaN until the first build, which is what makes that first one happen.
    pub built_width: f32,
    pub built_len: usize,
    /// The size in physical pixels the glyphs were laid out at: `font_size`
    /// resolved and scaled, so a theme or scale change rebuilds the text.
    pub built_font_size: f32,
    /// Where the glyphs were last moved to, and the space that placed them.
    /// Glyph positions are absolute — drawing, hit testing and the selection
    /// rects all read them straight — so an element that moves has to move its
    /// glyphs with it. Keeping what was applied is what lets that be a
    /// difference instead of a second full offset on top of the first.
    pub applied: Option<(Vec2<f32>, Vec2<f32>)>,
}

impl TextLayout {
    /// Whether the glyphs standing are the ones `build` would produce. The
    /// text is compared by length, not content: every path that edits a text
    /// marks its widget dirty, and this is the second half of that check.
    pub fn is_current(&self, text: &str, ctx: &BuildContext) -> bool {
        self.built_width == ctx.available_space.x
            && self.built_len == text.len()
            && self.built_font_size == self.font_size.resolve(&ctx.theme.metrics) * ctx.scale_factor
    }

    pub fn build(&mut self, text: &str, ctx: &mut BuildContext) {
        let font_size = self.font_size.resolve(&ctx.theme.metrics);
        self.build_with(
            text,
            ctx.font,
            font_size,
            ctx.scale_factor,
            ctx.available_space,
        );
    }

    /// Lays out `text` at `font_size`, in logical pixels, within `space`, in
    /// physical pixels, outside a ui tree.
    pub fn build_with(
        &mut self,
        text: &str,
        font: &Font,
        font_size: f32,
        scale_factor: f32,
        space: Vec2<f32>,
    ) {
        self.built_font_size = font_size * scale_factor;
        let container_size = space;
        self.built_width = container_size.x;
        self.built_len = text.len();
        // Fresh glyphs are positioned relative to the run itself.
        self.applied = None;

        self.glyphs.clear();
        self.glyphs.reserve(text.len());
        self.lines.clear();

        let font = match &self.font {
            Some(own) => own,
            None => font,
        };
        let font_size = font_size * scale_factor;
        let line_height = font.line_height * self.line_spacing * font_size;
        self.line_height = line_height;

        let mut width: f32 = 0.0;

        let mut cursor = Vec2::new(0.0, -font.ascender * font_size);
        let mut last_whitespace = true;
        let mut prev = None;
        let mut split_point = usize::MAX;
        // Where the pen stood after the break character, so a wrapped run can be
        // moved without reconstructing it from glyph bounds.
        let mut split_x = 0.0;
        let tabular = self.tabular_digits;
        let mut line = self.lines.push_mut(TextLine::default());
        // The line ends in an ellipsis; the rest of it is not laid out.
        let mut cut = false;

        for (index, mut char) in text.chars().enumerate() {
            let whitespace = char.is_whitespace();
            let mut overflowed = false;

            if cut && !(char == '\n' && self.white_space.newlines()) {
                continue;
            }

            if char == '\n' {
                if self.white_space.newlines() {
                    cut = false;
                    line = self.lines.push_mut(TextLine {
                        start: self.glyphs.len(),
                        end: self.glyphs.len(),
                        start_char: index + 1,
                        width: 0.0,
                    });

                    width = width.max(cursor.x);

                    cursor.x = 0.0;
                    cursor.y += line_height;
                    split_point = usize::MAX;
                    prev = None;
                    continue;
                } else {
                    char = ' '
                }
            }

            // Handle space collapsing
            if whitespace && last_whitespace && self.white_space.collapses_spaces() {
                continue;
            }

            // Handle normal text flow
            let glyph = font.get_glyph(char);
            let (kern, advance) = spacing(tabular, font, prev, char);
            let (kern, advance) = (kern * font_size, advance * font_size);
            let mut next_width = cursor.x + advance;

            let would_overflow = next_width > container_size.x;

            if would_overflow {
                if self.white_space.wrap() && !overflowed {
                    // Try to split between words
                    if split_point != usize::MAX {
                        // remove leading spaces in split line (CSS behavior)
                        if self.white_space.collapses_spaces()
                            && let Some(g) = self.glyphs.last()
                            && g.char.is_whitespace()
                        {
                            self.glyphs.pop();
                        }

                        // The space or hyphen the break was taken at closes the
                        // line it sits on; what moves down starts after it.
                        let run_start = (split_point + 1).min(self.glyphs.len());
                        line.end = run_start;

                        // Both the glyphs and the pen move by the pen position the
                        // run began at. Measuring that on ink instead leaves the
                        // two in different frames, which is an overlap of one glyph
                        // right after every break.
                        let moved = cursor.x - split_x;

                        for g in &mut self.glyphs[run_start..] {
                            g.pos.x -= split_x;
                            g.pos.y += line_height;
                        }

                        line.width -= moved;

                        line = self.lines.push_mut(TextLine {
                            start: run_start,
                            end: self.glyphs.len(),
                            start_char: self
                                .glyphs
                                .get(run_start)
                                .map_or(index, |g| g.index as usize),
                            width: moved,
                        });

                        width = width.max(split_x);

                        next_width = moved + advance;
                        cursor.x = moved;
                        cursor.y += line_height;
                        split_point = usize::MAX;

                    // Try split in words
                    } else if matches!(self.overflow_wrap, OverflowWrap::BreakWord) {
                        line = self.lines.push_mut(TextLine {
                            start: self.glyphs.len(),
                            end: self.glyphs.len(),
                            start_char: index,
                            width: 0.0,
                        });

                        width = width.max(cursor.x);

                        cursor.x = 0.0;
                        cursor.y += line_height;
                        split_point = usize::MAX;

                    // Hanlde overflow
                    } else {
                        overflowed = true;
                    }
                } else {
                    overflowed = true;
                }
            }

            if whitespace || char == '-' {
                split_point = self.glyphs.len();
                split_x = next_width;
            }

            if overflowed {
                if let TextOverflow::Ellipsis = self.overflow {
                    // "…" where the atlas has it, else three dots.
                    let (dot, dot_char, count) = match font.glyph('…') {
                        Some(g) => (g, '…', 1),
                        None => (font.get_glyph('.'), '.', 3),
                    };
                    let dot_advance = dot.advance * font_size;
                    let room = container_size.x - dot_advance * count as f32;
                    // Drops glyphs from the line's end until the dots fit, spaces with them.
                    let mut pen = cursor.x;
                    while line.end > line.start {
                        let last = &self.glyphs[line.end - 1];
                        if pen <= room && !last.char.is_whitespace() {
                            break;
                        }
                        let prev =
                            (line.end - 1 > line.start).then(|| self.glyphs[line.end - 2].char);
                        let (kern, _) = spacing(tabular, font, prev, last.char);
                        pen = last.pos.x - (font.get_glyph(last.char).left + kern) * font_size;
                        self.glyphs.pop();
                        line.end -= 1;
                    }
                    for _ in 0..count {
                        let at = Vec2::new(pen, cursor.y);
                        push_glyph(&mut self.glyphs, dot, dot_char, index, at, font_size);
                        pen += dot_advance;
                    }
                    line.end = self.glyphs.len();
                    line.width = pen;
                    cursor.x = pen;
                    cut = true;
                    continue;
                }
            } else {
                let at = Vec2::new(cursor.x + kern, cursor.y);
                push_glyph(&mut self.glyphs, glyph, char, index, at, font_size);
                line.end = self.glyphs.len();
            }

            line.width += advance;
            cursor.x = next_width;
            last_whitespace = whitespace;
            prev = Some(char);
        }

        width = width.max(cursor.x);
        self.size = Vec2::new(width, self.lines.len() as f32 * line_height);
    }

    /// Moves the laid-out glyphs so the run sits at `offset` inside `space`.
    /// Safe to call on a layout that was not rebuilt: what was applied last
    /// time is subtracted, so the glyphs land in the same place a rebuild would
    /// have put them.
    pub fn place(&mut self, align: Align, space: Vec2<f32>, offset: Vec2<f32>) {
        let previous = self.applied;
        self.applied = Some((offset, space));

        for line in &self.lines {
            let new_x = align.get_x(space.x, line.width, offset.x);
            let (dx, dy) = match previous {
                Some((old_offset, old_space)) => (
                    new_x - align.get_x(old_space.x, line.width, old_offset.x),
                    offset.y - old_offset.y,
                ),
                None => (new_x, offset.y),
            };
            if dx == 0.0 && dy == 0.0 {
                continue;
            }
            for glyph in &mut self.glyphs[line.range()] {
                glyph.pos.x += dx;
                glyph.pos.y += dy;
            }
        }
    }

    /// Moves the glyphs *without* a layout pass — what scrolling does, through
    /// [`UiElement::offset_element`](crate::ui::UiElement::offset_element).
    ///
    /// The record of where they were placed moves with them, which is what
    /// makes this exact rather than merely close: the next layout pass asks for
    /// the same position it now holds, computes a difference of zero from the
    /// same inputs, and writes nothing at all. A scrolled field therefore
    /// carries exactly one addition per scroll — no rebuild, and no error that
    /// could accumulate over a long scroll.
    pub fn shift(&mut self, by: Vec2<f32>) {
        let Some((offset, _)) = &mut self.applied else {
            // Never placed: there is no absolute position to move yet, and the
            // pass that places it will use the position it finds then.
            return;
        };
        *offset += by;
        for glyph in &mut self.glyphs {
            glyph.pos += by;
        }
    }

    /// Adds the laid-out glyphs, moved by `offset`, as MSDF quads.
    pub fn push_glyphs(
        &self,
        batch: &mut Batch<MSDFVertex>,
        font: &Font,
        offset: Vec2<f32>,
        mut color: impl FnMut(&Glyph) -> RGBA,
    ) {
        for glyph in &self.glyphs {
            if glyph.size.x == 0.0 {
                continue;
            }
            let color = color(glyph);
            let px_range =
                (glyph.size.y / (glyph.uv_end.y - glyph.uv_start.y)) * font.distance_range;
            let pos = glyph.pos + offset;
            let vertex = |pos: Vec2<f32>, uv_pos: Vec2<f32>| MSDFVertex {
                color,
                pos,
                uv_pos,
                px_range,
            };
            batch.push_rect(&[
                vertex(pos, glyph.uv_start),
                vertex(
                    Vec2::new(pos.x + glyph.size.x, pos.y),
                    Vec2::new(glyph.uv_end.x, glyph.uv_start.y),
                ),
                vertex(
                    Vec2::new(pos.x, pos.y + glyph.size.y),
                    Vec2::new(glyph.uv_start.x, glyph.uv_end.y),
                ),
                vertex(pos + glyph.size, glyph.uv_end),
            ]);
        }
    }

    pub fn font<'a>(&'a self, font: &'a Font) -> &'a Font {
        self.font.as_ref().map_or(font, |f| f)
    }
}

/// Where `char`'s glyph sits after the pen and how far it moves the pen, in
/// em, after `prev`. Tabular digits all take the widest digit's advance,
/// centred in it.
fn spacing(tabular: bool, font: &Font, prev: Option<char>, char: char) -> (f32, f32) {
    let glyph = font.get_glyph(char);
    if tabular && char.is_ascii_digit() {
        let cell = font.digit_advance;
        ((cell - glyph.advance) * 0.5, cell)
    } else {
        let kern = prev.map_or(0.0, |prev| font.kerning(prev, char));
        (kern, glyph.advance + kern)
    }
}

impl Default for TextLayout {
    fn default() -> Self {
        Self {
            font: None,
            font_size: FontSize::default(),
            line_spacing: 1.0,
            overflow: TextOverflow::default(),
            overflow_wrap: OverflowWrap::default(),
            white_space: WhiteSpace::default(),
            tabular_digits: false,
            lines: Vec::default(),
            glyphs: Vec::default(),
            size: Vec2::default(),
            line_height: 0.0,
            built_width: f32::NAN,
            built_len: 0,
            built_font_size: f32::NAN,
            applied: None,
        }
    }
}

/// Represents a single line of processed text after layout.
#[derive(Default, Debug)]
pub struct TextLine {
    pub start: usize,
    pub end: usize,
    /// The first character of the line. A line that laid out no glyph at all —
    /// an empty line between two breaks — is only findable through this: its
    /// glyph range is empty and points at the next line's first glyph.
    pub start_char: usize,
    pub width: f32,
}

impl TextLine {
    pub fn range(&self) -> Range<usize> {
        self.start..self.end
    }
}

/// Adds the glyph for `char` with its pen at `at`, in pixels of `font_size`.
fn push_glyph(
    glyphs: &mut Vec<Glyph>,
    glyph: &RawGlyph,
    char: char,
    index: usize,
    at: Vec2<f32>,
    font_size: f32,
) {
    let right = glyph.right * font_size;
    let left = glyph.left * font_size;
    // this just happend to be the exact number to add to make both '_' and '-' the right size with my tested font_sizes
    let top = (glyph.top * font_size + 0.4).floor();
    let bottom = (glyph.bottom * font_size).floor();

    glyphs.push(Glyph {
        char,
        index: index as u32,
        pos: Vec2::new(left + at.x, top + at.y.floor() + 0.5),
        size: Vec2::new(right - left, (bottom - top).max(2.0)),
        uv_start: glyph.atlas_start,
        uv_end: glyph.atlas_end,
    });
}

#[derive(Debug)]
pub struct Glyph {
    pub char: char,
    /// Which character of the source string this is. Not the same as the
    /// glyph's own index: a line break and a collapsed space lay out without
    /// producing a glyph, so anything that colours or marks a *range of the
    /// text* has to count in this rather than in glyphs.
    ///
    /// 32 bits: a `Glyph` is the memory a laid-out field costs — one per
    /// character — and no field holds four billion of them.
    pub index: u32,
    pub pos: Vec2<f32>,
    pub size: Vec2<f32>,
    pub uv_start: Vec2<f32>,
    pub uv_end: Vec2<f32>,
}
