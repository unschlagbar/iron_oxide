use std::rc::Rc;

use winit::event::MouseButton;

use crate::{
    primitives::Vec2,
    ui::{Font, ListRow, ListView, Text, TextInput, Ui, UiEvent, UiRef},
};

const MESSAGE: u16 = 9;

fn open() -> Ui {
    let mut ui = Ui::create(true, Rc::new(Font::empty()), super::theme());
    ui.resize(Vec2::new(1000.0, 800.0));
    let row = |label: &str, key: &str| ListRow {
        label: label.into(),
        detail: key.into(),
        ..Default::default()
    };
    let rows = vec![row("Line", "L"), row("Circle", "C"), row("Box select", "B"), row("Select all", "Ctrl+A")];
    ui.open_search("Commands", rows, MESSAGE);
    ui.settle();
    ui.build();
    ui
}

fn dialog(ui: &mut Ui) -> UiRef {
    ui.dialog().expect("the search is open")
}

fn labels(ui: &mut Ui) -> Vec<String> {
    let root = dialog(ui);
    let list = root.as_ref().childs[0].childs[2].childs[0].downcast_ref::<ListView>().unwrap();
    list.rows().iter().map(|row| row.label.clone()).collect()
}

fn hint(ui: &mut Ui) -> String {
    let root = dialog(ui);
    root.as_ref().childs[0].childs[3].downcast_ref::<Text>().unwrap().text.to_string()
}

/// Types `text` into the field, as it reports an edit.
fn type_text(ui: &mut Ui, text: &str) {
    let root = dialog(ui);
    let mut field = UiRef::new_ref(&root.as_ref().childs[0].childs[1].childs[0]);
    unsafe { field.as_mut() }.downcast_mut::<TextInput>().set_new(text.into());
    ui.deliver(root.id, UiEvent::TextInput);
    ui.settle();
}

/// Rows whose label starts with what is typed come first, then those that
/// contain it, case blind; Enter reports the row's index among all rows.
#[test]
fn typing_filters_and_enter_chooses() {
    let mut ui = open();
    assert_eq!(labels(&mut ui), ["Line", "Circle", "Box select", "Select all"]);
    type_text(&mut ui, "SEL");
    assert_eq!(labels(&mut ui), ["Select all", "Box select"]);

    let root = dialog(&mut ui).id;
    ui.deliver(root, UiEvent::Submit);
    ui.settle();
    let event = ui.pop_event().expect("a choice is reported");
    assert_eq!((event.event, event.message), (UiEvent::Choice(3), MESSAGE));
    assert!(!ui.dialog_open());
}

#[test]
fn nothing_matching_is_said() {
    let mut ui = open();
    type_text(&mut ui, "extrude");
    assert!(labels(&mut ui).is_empty());
    assert_eq!(hint(&mut ui), "Nothing matches");
    let root = dialog(&mut ui).id;
    ui.deliver(root, UiEvent::Submit);
    ui.settle();
    assert!(ui.pop_event().is_none());
    assert!(ui.dialog_open());
}

#[test]
fn a_press_outside_the_panel_closes_it() {
    let mut ui = open();
    let at = Vec2::new(10, 790);
    ui.handle_input(at, UiEvent::Move);
    ui.handle_input(at, UiEvent::Press(MouseButton::Left));
    assert!(!ui.dialog_open());
    assert!(ui.pop_event().is_none());
}
