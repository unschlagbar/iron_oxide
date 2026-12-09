use std::rc::Rc;

use crate::{
    primitives::Vec2,
    ui::{Absolute, Align, Container, ElementBuilder, Font, Layer, Ui, UiEvent, UiUnit},
};

/// A panel placed on a higher layer takes the hover over the full-window
/// panel beneath it.
#[test]
fn an_absolute_overlay_root_takes_the_hover() {
    let mut ui = Ui::create(true, Rc::new(Font::empty()), super::theme());
    ui.resize(Vec2::new(800.0, 600.0));
    let base = Container {
        width: UiUnit::FILL,
        height: UiUnit::FILL,
        ..Default::default()
    };
    ui.add_child_to_root(base.wrap(), Layer::Base);
    let panel = Absolute {
        align: Align::TopRight,
        width: UiUnit::Px(100.0),
        height: UiUnit::Fit,
        ..Default::default()
    };
    let field = Container {
        width: UiUnit::FILL,
        height: UiUnit::Px(40.0),
        ..Default::default()
    };
    let panel = ui.add_child_to_root(panel.wrap(), Layer::Overlay);
    // Hidden first, filled, then shown, as a panel that comes and goes.
    ui.set_shown(panel, false);
    ui.build();
    let field = ui.add_child(field.wrap(), panel).unwrap().id();
    ui.set_shown(panel, true);
    ui.build();
    ui.handle_input(Vec2::new(750, 20), UiEvent::Move);
    assert_eq!(ui.get_hovered().map(|e| e.id()), Some(field));
}

/// A root placed over an element aligns in that element's rect, not the
/// window's, and follows it when the layout moves it.
#[test]
fn a_root_placed_over_an_element_aligns_in_it() {
    let mut ui = Ui::create(true, Rc::new(Font::empty()), super::theme());
    ui.resize(Vec2::new(800.0, 600.0));
    let bar = Container {
        width: UiUnit::FILL,
        height: UiUnit::Px(36.0),
        ..Default::default()
    };
    let area = Container {
        width: UiUnit::FILL,
        height: UiUnit::Fill(1.0),
        ..Default::default()
    };
    let column = Container {
        width: UiUnit::FILL,
        height: UiUnit::FILL,
        ..Default::default()
    };
    let column = ui.add_child_to_root(column.wrap(), Layer::Base);
    let bar = ui.add_child(bar.wrap(), column).unwrap();
    ui.add_child(area.wrap_name("area"), column).unwrap();
    let panel = Absolute {
        align: Align::TopRight,
        offset: Vec2::new(10.0, 10.0),
        width: UiUnit::Px(100.0),
        height: UiUnit::Px(50.0),
        ..Default::default()
    };
    let panel = ui.add_child_to_root(panel.wrap(), Layer::Overlay);
    ui.place_over(panel, "area");
    ui.build();
    assert_eq!(panel.pos, Vec2::new(690.0, 46.0));

    ui.set_shown(bar, false);
    ui.build();
    assert_eq!(panel.pos, Vec2::new(690.0, 10.0));
}
