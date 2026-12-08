use crate::ui::text_edit::{EditKind, History, Snapshot, word_at, word_left, word_right};

fn state(text: &str) -> Snapshot {
    Snapshot {
        text: text.to_string(),
        cursor: text.chars().count(),
        selection: None,
    }
}

#[test]
fn word_moves_skip_spaces_and_runs() {
    let text = "cube edge, 2.5 mm";
    assert_eq!(word_right(text, 0), 5);
    assert_eq!(word_right(text, 5), 9);
    assert_eq!(word_right(text, 9), 11);
    assert_eq!(word_left(text, 11), 9);
    assert_eq!(word_left(text, 9), 5);
    assert_eq!(word_left(text, 5), 0);
    assert_eq!(word_right(text, 17), 17);
    assert_eq!(word_left(text, 0), 0);
}

#[test]
fn word_moves_count_characters() {
    let text = "größe äußen";
    assert_eq!(word_right(text, 0), 6);
    assert_eq!(word_left(text, 11), 6);
}

#[test]
fn word_at_selects_the_run_under_the_click() {
    let text = "edge  length";
    assert_eq!(word_at(text, 1), 0..4);
    assert_eq!(word_at(text, 5), 4..6);
    assert_eq!(word_at(text, 12), 6..12);
    assert_eq!(word_at("", 0), 0..0);
}

#[test]
fn typing_groups_into_words() {
    let mut history = History::default();
    let mut text = String::new();
    for c in "ab cd".chars() {
        let word_start = text.ends_with(' ') && c != ' ';
        history.record(EditKind::Type, word_start, || state(&text));
        text.push(c);
    }
    let undone = history.undo(|| state(&text)).unwrap();
    assert_eq!(undone.text, "ab ");
    let undone = history.undo(|| state("ab ")).unwrap();
    assert_eq!(undone.text, "");
    assert!(history.undo(|| state("")).is_none());
}

#[test]
fn a_moved_cursor_or_another_kind_starts_a_step() {
    let mut history = History::default();
    history.record(EditKind::Type, false, || state(""));
    history.break_run();
    history.record(EditKind::Type, false, || state("a"));
    history.record(EditKind::Erase, false, || state("ab"));
    history.record(EditKind::Replace, false, || state("a"));
    history.record(EditKind::Replace, false, || state("x"));
    let texts: Vec<String> =
        std::iter::from_fn(|| history.undo(|| state("y")).map(|s| s.text)).collect();
    assert_eq!(texts, ["x", "a", "ab", "a", ""]);
}

#[test]
fn redo_returns_what_undo_took_until_the_next_edit() {
    let mut history = History::default();
    history.record(EditKind::Replace, false, || state("a"));
    assert_eq!(history.undo(|| state("b")).unwrap().text, "a");
    assert_eq!(history.redo(|| state("a")).unwrap().text, "b");
    history.undo(|| state("b"));
    history.record(EditKind::Replace, false, || state("a"));
    assert!(history.redo(|| state("c")).is_none());
}
