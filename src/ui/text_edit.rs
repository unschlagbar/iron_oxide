//! What a text field keeps beside its text: the undo history and the word
//! boundaries the Ctrl keys move by. Indices count characters, like every
//! index of a [`TextInput`](crate::ui::TextInput).

use std::ops::Range;

use crate::ui::text_input::Selection;

/// Undo steps kept per field.
const LIMIT: usize = 100;

/// The field's state before an edit, and what undo restores.
#[derive(Clone, Debug, PartialEq)]
pub struct Snapshot {
    pub text: String,
    pub cursor: usize,
    pub selection: Option<Selection>,
}

/// How an edit groups with the edits around it into undo steps.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditKind {
    /// One typed character. A run of them is one step, split at word starts.
    Type,
    /// One character deleted. A run of them is one step.
    Erase,
    /// Anything else: a paste, a cut, a replaced selection. Always its own step.
    Replace,
}

#[derive(Default, Debug)]
pub struct History {
    undo: Vec<Snapshot>,
    redo: Vec<Snapshot>,
    /// The kind of the last edit, while the next one of the same kind can
    /// join its step. Cleared by anything that is not an edit.
    run: Option<EditKind>,
}

impl History {
    /// Records the state `before` an edit of `kind`. Starts a new step unless
    /// the edit continues the running one; `word_start` splits a run of typing.
    pub fn record(&mut self, kind: EditKind, word_start: bool, before: impl FnOnce() -> Snapshot) {
        let continues = kind != EditKind::Replace && self.run == Some(kind) && !word_start;
        self.run = Some(kind);
        self.redo.clear();
        if continues {
            return;
        }
        if self.undo.len() == LIMIT {
            self.undo.remove(0);
        }
        self.undo.push(before());
    }

    /// Ends the running step, so the next edit starts its own: the cursor
    /// moved, or the field was clicked.
    pub fn break_run(&mut self) {
        self.run = None;
    }

    /// The state to restore, given the `current` one for redo.
    pub fn undo(&mut self, current: impl FnOnce() -> Snapshot) -> Option<Snapshot> {
        let previous = self.undo.pop()?;
        self.redo.push(current());
        self.run = None;
        Some(previous)
    }

    pub fn redo(&mut self, current: impl FnOnce() -> Snapshot) -> Option<Snapshot> {
        let next = self.redo.pop()?;
        self.undo.push(current());
        self.run = None;
        Some(next)
    }

    pub fn clear(&mut self) {
        self.undo.clear();
        self.redo.clear();
        self.run = None;
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Class {
    Space,
    Word,
    Punctuation,
}

fn class(c: char) -> Class {
    if c.is_whitespace() {
        Class::Space
    } else if c.is_alphanumeric() || c == '_' {
        Class::Word
    } else {
        Class::Punctuation
    }
}

/// Where Ctrl+Left goes from `at`: back over spaces, then to the start of the
/// word or punctuation run before them.
pub fn word_left(text: &str, at: usize) -> usize {
    let chars: Vec<char> = text.chars().collect();
    let mut i = at.min(chars.len());
    while i > 0 && class(chars[i - 1]) == Class::Space {
        i -= 1;
    }
    if let Some(&c) = i.checked_sub(1).and_then(|p| chars.get(p)) {
        let run = class(c);
        while i > 0 && class(chars[i - 1]) == run {
            i -= 1;
        }
    }
    i
}

/// Where Ctrl+Right goes from `at`: past the run it is in, then past the
/// spaces after it, to the start of the next word.
pub fn word_right(text: &str, at: usize) -> usize {
    let chars: Vec<char> = text.chars().collect();
    let mut i = at.min(chars.len());
    if let Some(&c) = chars.get(i) {
        let run = class(c);
        if run != Class::Space {
            while i < chars.len() && class(chars[i]) == run {
                i += 1;
            }
        }
    }
    while i < chars.len() && class(chars[i]) == Class::Space {
        i += 1;
    }
    i
}

/// The run around `at` that a double click selects: a word, a stretch of
/// spaces or of punctuation.
pub fn word_at(text: &str, at: usize) -> Range<usize> {
    let chars: Vec<char> = text.chars().collect();
    if chars.is_empty() {
        return 0..0;
    }
    // Past the end, the click is on the last character.
    let probe = at.min(chars.len() - 1);
    let run = class(chars[probe]);
    let mut start = probe;
    while start > 0 && class(chars[start - 1]) == run {
        start -= 1;
    }
    let mut end = probe + 1;
    while end < chars.len() && class(chars[end]) == run {
        end += 1;
    }
    start..end
}
