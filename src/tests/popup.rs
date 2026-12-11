use std::rc::Rc;

use winit::event::MouseButton;

use crate::{
    primitives::Vec2,
    ui::{
        Font, MenuEntry, Ui, UiEvent,
        popup::{Anchor, Side},
    },
};

const WINDOW: Vec2<f32> = Vec2 { x: 800.0, y: 600.0 };

#[test]
fn below_flips_up_when_it_does_not_fit() {
    let anchor = Anchor::below(Vec2::new(100.0, 500.0), Vec2::new(120.0, 28.0));
    assert_eq!(
        anchor.place(Vec2::new(150.0, 50.0), WINDOW),
        Vec2::new(100.0, 528.0)
    );
    assert_eq!(
        anchor.place(Vec2::new(150.0, 100.0), WINDOW),
        Vec2::new(100.0, 400.0)
    );
}

#[test]
fn right_flips_left_and_stays_in_the_window() {
    let anchor = Anchor {
        pos: Vec2::new(650.0, 580.0),
        size: Vec2::new(100.0, 24.0),
        side: Side::Right,
    };
    assert_eq!(
        anchor.place(Vec2::new(120.0, 80.0), WINDOW),
        Vec2::new(530.0, 520.0)
    );
}

/// A tap arrives with nothing hovered: it still chooses the item under it,
/// rather than closing the menu as a press outside it.
#[test]
fn a_tap_on_a_menu_item_chooses_it() {
    let mut ui = Ui::create(true, Rc::new(Font::empty()), super::theme());
    ui.resize(WINDOW);
    ui.open_menu(vec![MenuEntry::item("Open", 5)], Vec2::new(100.0, 100.0), 3);
    ui.settle();
    ui.build();
    ui.clear_hover();
    let at = Vec2::new(120, 112);
    ui.handle_input(at, UiEvent::Press(MouseButton::Left));
    ui.handle_input(at, UiEvent::Release(MouseButton::Left));
    let event = ui.pop_event().expect("the item is chosen");
    assert_eq!((event.event, event.message), (UiEvent::Menu(5), 3));
    assert!(!ui.menu_open());
}

/// An application that opens a menu and asks at once finds it open, before
/// the queued change is applied.
#[test]
fn a_menu_counts_as_open_from_when_it_is_asked_for() {
    let mut ui = Ui::create(true, Rc::new(Font::empty()), super::theme());
    ui.resize(WINDOW);
    ui.open_menu(vec![MenuEntry::item("Save", 5)], Vec2::new(100.0, 100.0), 3);
    assert!(ui.menu_open());
    ui.settle();
    assert!(ui.menu_open());
    ui.close_menus();
    assert!(!ui.menu_open());
}
