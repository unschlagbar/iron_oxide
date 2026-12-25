use std::{
    rc::Rc,
    time::{Duration, Instant},
};

use winit::{
    event::MouseButton,
    keyboard::{Key, NamedKey},
};

use crate::{
    primitives::Vec2,
    ui::{
        ElementBuilder, Font, Layer, ListRow, ListView, Ui, UiEvent, UiRef,
        tooltip::TooltipPanel,
    },
};

const MESSAGE: u16 = 5;
/// The theme's row height and the list's padding above the rows, in pixels.
const ROW: i16 = 24;
const PAD: i16 = 4;

fn row(label: &str, depth: u16) -> ListRow {
    ListRow {
        label: label.into(),
        depth,
        ..Default::default()
    }
}

/// A tree: Body with Sketch and Extrude, Extrude with Profile; then Plane.
fn tree() -> Vec<ListRow> {
    vec![
        row("Body", 0),
        row("Sketch", 1),
        row("Extrude", 1),
        row("Profile", 2),
        row("Plane", 0),
    ]
}

fn open(rows: Vec<ListRow>, highlight: Option<usize>) -> (Ui, UiRef) {
    let mut ui = Ui::create(true, Rc::new(Font::empty()), super::theme());
    ui.resize(Vec2::new(400.0, 300.0));
    let list = ui.add_child_to_root(ListView::new(MESSAGE).wrap(), Layer::Base);
    ui.build();
    ListView::set_rows(&mut ui, list, rows, highlight);
    (ui, list)
}

fn view(list: &UiRef) -> &ListView {
    list.downcast_ref::<ListView>().unwrap()
}

fn shown(list: &UiRef) -> Vec<String> {
    let view = view(list);
    view.shown().iter().map(|&i| view.rows()[i].label.clone()).collect()
}

fn key(ui: &mut Ui, list: &mut UiRef, key: NamedKey) {
    let element = *list;
    unsafe { list.as_mut() }
        .downcast_mut::<ListView>()
        .key(element, ui, &Key::Named(key));
    ui.settle();
}

fn events(ui: &mut Ui) -> Vec<UiEvent> {
    std::iter::from_fn(|| ui.pop_event()).map(|event| event.event).collect()
}

/// A press at `x` on the row shown at `position`.
fn press(ui: &mut Ui, x: i16, position: i16) {
    let at = Vec2::new(x, PAD + position * ROW + ROW / 2);
    ui.handle_input(at, UiEvent::Move);
    ui.handle_input(at, UiEvent::Press(MouseButton::Left));
    ui.handle_input(at, UiEvent::Release(MouseButton::Left));
}

#[test]
fn rows_inside_a_folded_row_are_not_shown() {
    let mut rows = tree();
    rows[2].folded = true;
    let (_ui, list) = open(rows, None);
    assert_eq!(shown(&list), ["Body", "Sketch", "Extrude", "Plane"]);

    let mut rows = tree();
    rows[0].folded = true;
    rows[2].folded = true;
    let (_ui, list) = open(rows, Some(3));
    assert_eq!(shown(&list), ["Body", "Plane"]);
    assert_eq!(view(&list).highlighted(), Some(0), "the highlight is folded into its outermost row");
}

/// Left folds an open parent, else goes to the parent; Right opens a folded
/// parent, else goes to its first child. Choices and folds report the row's
/// index among all rows.
#[test]
fn left_and_right_fold_and_walk_the_tree() {
    let (mut ui, mut list) = open(tree(), Some(3));
    key(&mut ui, &mut list, NamedKey::ArrowLeft);
    assert_eq!(view(&list).highlighted(), Some(2));
    assert_eq!(events(&mut ui), [UiEvent::Choice(2)]);

    key(&mut ui, &mut list, NamedKey::ArrowLeft);
    assert_eq!(shown(&list), ["Body", "Sketch", "Extrude", "Plane"]);
    assert_eq!(events(&mut ui), [UiEvent::Fold { row: 2, folded: true }]);

    key(&mut ui, &mut list, NamedKey::ArrowDown);
    assert_eq!(events(&mut ui), [UiEvent::Choice(4)], "Down skips the folded rows");

    key(&mut ui, &mut list, NamedKey::ArrowUp);
    key(&mut ui, &mut list, NamedKey::ArrowRight);
    assert_eq!(shown(&list).len(), 5);
    key(&mut ui, &mut list, NamedKey::ArrowRight);
    assert_eq!(
        events(&mut ui),
        [UiEvent::Choice(2), UiEvent::Fold { row: 2, folded: false }, UiEvent::Choice(3)]
    );

    key(&mut ui, &mut list, NamedKey::ArrowRight);
    assert!(events(&mut ui).is_empty(), "a row without children has nothing to open");
}

#[test]
fn folding_a_row_around_the_highlight_highlights_it() {
    let (mut ui, list) = open(tree(), Some(3));
    // The chevron of Body, the first row, sits in the column after the inset.
    press(&mut ui, 10 + 8, 0);
    assert_eq!(shown(&list), ["Body", "Plane"]);
    assert_eq!(view(&list).highlighted(), Some(0));
    assert_eq!(
        events(&mut ui),
        [UiEvent::Fold { row: 0, folded: true }, UiEvent::Choice(0)]
    );
}

/// A press on a chevron folds without choosing; one on the label chooses.
#[test]
fn a_press_on_the_chevron_folds_and_one_on_the_label_chooses() {
    let (mut ui, list) = open(tree(), None);
    // Extrude's chevron: one indent, then half the chevron's column.
    press(&mut ui, 10 + 16 + 8, 2);
    assert_eq!(shown(&list), ["Body", "Sketch", "Extrude", "Plane"]);
    assert_eq!(events(&mut ui), [UiEvent::Fold { row: 2, folded: true }]);
    assert_eq!(view(&list).highlighted(), None);

    press(&mut ui, 200, 3);
    assert_eq!(events(&mut ui), [UiEvent::Choice(4)]);
}

/// A list without depth is flat: no chevron, rows by their index.
#[test]
fn a_flat_list_reports_as_before() {
    let rows = vec![row("Line", 0), row("Circle", 0)];
    let (mut ui, mut list) = open(rows, None);
    press(&mut ui, 15, 1);
    assert_eq!(events(&mut ui), [UiEvent::Choice(1)]);
    key(&mut ui, &mut list, NamedKey::ArrowLeft);
    key(&mut ui, &mut list, NamedKey::ArrowUp);
    assert_eq!(events(&mut ui), [UiEvent::Choice(0)]);
}

/// The text of the tooltip shown, if one is.
fn tooltip(ui: &Ui) -> Option<String> {
    ui.elements
        .iter()
        .filter(|root| root.layer() == Layer::Tooltip)
        .find_map(|root| root.downcast_ref::<TooltipPanel>())
        .map(|panel| panel.tooltip.text.to_string())
}

fn rest_on(ui: &mut Ui, position: i16) {
    ui.handle_input(Vec2::new(200, PAD + position * ROW + ROW / 2), UiEvent::Move);
    ui.run_due(Instant::now() + Duration::from_secs(2));
    ui.settle();
}

/// A row with a tooltip shows it where the pointer rests; moving to a row
/// without one hides it.
#[test]
fn a_row_shows_its_own_tooltip() {
    let mut rows = tree();
    rows[2].tooltip = "its sketch is gone".into();
    let (mut ui, _list) = open(rows, None);
    rest_on(&mut ui, 2);
    assert_eq!(tooltip(&ui).as_deref(), Some("its sketch is gone"));
    rest_on(&mut ui, 1);
    assert_eq!(tooltip(&ui), None);
}

/// Rows made again keep the scroll and the highlight.
#[test]
fn replaced_rows_keep_the_scroll_and_the_highlight() {
    let rows = |suffix: &str| (0..50).map(|i| row(&format!("Row {i}{suffix}"), 0)).collect();
    let (mut ui, list) = open(rows(""), Some(40));
    let scrolled = view(&list).scroll;
    assert!(scrolled > 0.0);
    ListView::replace_rows(&mut ui, list, rows(" changed"));
    assert_eq!((view(&list).scroll, view(&list).highlighted()), (scrolled, Some(40)));
    assert_eq!(view(&list).rows()[40].label, "Row 40 changed");

    ListView::replace_rows(&mut ui, list, rows("")[..10].to_vec());
    assert_eq!((view(&list).scroll, view(&list).highlighted()), (0.0, Some(9)));
}

/// The application highlights a row: it scrolls into view, nothing is
/// reported, and none takes the highlight away.
#[test]
fn a_set_highlight_is_revealed_and_not_reported() {
    let (mut ui, list) = open((0..50).map(|i| row(&format!("Row {i}"), 0)).collect(), None);
    while ui.pop_event().is_some() {}
    ListView::set_highlight(&mut ui, list, Some(40));
    let scrolled = view(&list).scroll;
    assert!(scrolled > 0.0);
    assert_eq!(view(&list).highlighted(), Some(40));
    ListView::set_highlight(&mut ui, list, None);
    assert_eq!((view(&list).scroll, view(&list).highlighted()), (scrolled, None));
    assert!(ui.pop_event().is_none());
}
