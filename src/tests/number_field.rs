use std::rc::Rc;

use crate::{
    primitives::Vec2,
    ui::{Font, Layer, NumberField, TextInput, Ui, UiEvent, UiRef, ValueChange, parse_number},
};

#[test]
fn parses_point_and_comma_decimals() {
    assert_eq!(parse_number("3.5"), Some(3.5));
    assert_eq!(parse_number(" 3,5 "), Some(3.5));
    assert_eq!(parse_number("-0,25"), Some(-0.25));
    assert_eq!(parse_number("12"), Some(12.0));
}

#[test]
fn rejects_what_is_not_one_finite_number() {
    assert_eq!(parse_number(""), None);
    assert_eq!(parse_number("abc"), None);
    assert_eq!(parse_number("1,000.5"), None);
    assert_eq!(parse_number("1,2,3"), None);
    assert_eq!(parse_number("inf"), None);
    assert_eq!(parse_number("NaN"), None);
}

#[test]
fn focus_starts_typing_and_enter_commits_what_was_typed() {
    let mut ui = Ui::create(true, Rc::new(Font::empty()), super::theme());
    ui.resize(Vec2::new(400.0, 300.0));
    let field = NumberField {
        value: 0.5,
        message: 9,
        ..Default::default()
    };
    let field = ui.add_child_to_root(field.into_element("field", TextInput::default()), Layer::Base);
    ui.build();

    ui.focus(field);
    assert!(matches!(ui.pop_event().map(|e| e.event), Some(UiEvent::Value(ValueChange::Begin(v))) if v == 0.5));
    let mut input = UiRef::new_ref(&field.as_ref().childs[0]);
    let text = unsafe { input.as_mut() }.downcast_mut::<TextInput>();
    text.set_new("5".into());
    ui.set_focus(field);
    let committed = std::iter::from_fn(|| ui.pop_event()).find_map(|e| match e.event {
        UiEvent::Value(ValueChange::Commit(v)) => Some(v),
        _ => None,
    });
    assert_eq!(committed, Some(5.0));
}
