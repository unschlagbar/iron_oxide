use std::rc::Rc;

use winit::{
    event::{ElementState, MouseButton},
    keyboard::{Key, NamedKey},
};

use crate::{
    primitives::Vec2,
    ui::{
        Font, MenuEntry, Ui, UiEvent,
        events::Recipient,
        pie_menu::{PieKey, PieMenu},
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

fn pie(count: u16) -> PieMenu {
    let entries = (0..count).map(|i| MenuEntry::item(format!("{i}"), i)).collect();
    PieMenu::new(entries, Vec2::new(400.0, 300.0), Recipient::App { message: 0 })
}

/// The first item points left and the others follow clockwise; the pointer
/// picks the one nearest its direction, and nothing near the centre.
#[test]
fn a_pie_picks_the_item_the_pointer_points_at() {
    let pie = pie(4);
    assert_eq!(pie.entry_toward(Vec2::new(-50.0, 5.0), 10.0), Some(0));
    assert_eq!(pie.entry_toward(Vec2::new(3.0, -50.0), 10.0), Some(1));
    assert_eq!(pie.entry_toward(Vec2::new(50.0, -8.0), 10.0), Some(2));
    assert_eq!(pie.entry_toward(Vec2::new(0.0, 50.0), 10.0), Some(3));
    assert_eq!(pie.entry_toward(Vec2::new(4.0, 4.0), 10.0), None);
}

#[test]
fn a_pie_skips_disabled_items() {
    let entries = vec![MenuEntry::item("a", 0).enabled(false), MenuEntry::item("b", 1)];
    let pie = PieMenu::new(entries, Vec2::zero(), Recipient::App { message: 0 });
    assert_eq!(pie.entry_toward(Vec2::new(-50.0, 0.0), 10.0), Some(1));
}

/// Held, the key that opened the pie chooses on release; tapped before the
/// pointer points anywhere, it leaves the pie open, and later releases do
/// nothing. Modifiers never count.
#[test]
fn releasing_the_key_chooses_what_the_pie_points_at() {
    let c = Key::Character("c".into());
    let shift = Key::Named(NamedKey::Shift);

    let mut held = pie(4);
    held.point(Vec2::new(60.0, 0.0), 1.0);
    assert_eq!(held.key(&shift, ElementState::Released, false), PieKey::Nothing);
    assert_eq!(held.key(&c, ElementState::Released, false), PieKey::Choose(2));

    let mut tapped = pie(4);
    assert_eq!(tapped.key(&c, ElementState::Released, false), PieKey::Nothing);
    tapped.point(Vec2::new(60.0, 0.0), 1.0);
    assert_eq!(tapped.key(&c, ElementState::Released, false), PieKey::Nothing);
    assert_eq!(tapped.key(&Key::Named(NamedKey::Enter), ElementState::Pressed, false), PieKey::Choose(2));
    assert_eq!(tapped.key(&Key::Named(NamedKey::Escape), ElementState::Pressed, false), PieKey::Close);
}

/// A click chooses the item the pointer points at, even far past its label,
/// and a click near the centre closes the pie without a choice.
#[test]
fn a_click_chooses_from_a_pie() {
    let mut ui = Ui::create(true, Rc::new(Font::empty()), super::theme());
    ui.resize(WINDOW);
    let entries = vec![MenuEntry::item("Left", 7), MenuEntry::item("Right", 8)];
    ui.open_pie(entries.clone(), Vec2::new(400.0, 300.0), 3);
    ui.settle();
    ui.build();
    let at = Vec2::new(780, 290);
    ui.handle_input(at, UiEvent::Move);
    ui.handle_input(at, UiEvent::Press(MouseButton::Left));
    ui.handle_input(at, UiEvent::Release(MouseButton::Left));
    let event = ui.pop_event().expect("the item is chosen");
    assert_eq!((event.event, event.message), (UiEvent::Menu(8), 3));
    assert!(!ui.menu_open());

    ui.open_pie(entries, Vec2::new(400.0, 300.0), 3);
    ui.settle();
    ui.build();
    let at = Vec2::new(402, 301);
    ui.handle_input(at, UiEvent::Press(MouseButton::Left));
    ui.handle_input(at, UiEvent::Release(MouseButton::Left));
    assert!(ui.pop_event().is_none());
    assert!(!ui.menu_open());
}
