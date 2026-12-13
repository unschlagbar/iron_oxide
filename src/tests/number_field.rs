use std::rc::Rc;

use crate::{
    primitives::Vec2,
    ui::{Font, Layer, NumberField, TextInput, Ui, UiEvent, UiRef, ValueChange},
};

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
