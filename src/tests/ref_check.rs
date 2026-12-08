use std::rc::Rc;

use crate::ui::{Container, ElementBuilder, Font, Layer, Ui};

fn ui() -> Ui {
    Ui::create(true, Rc::new(Font::empty()), super::theme())
}

#[test]
fn fresh_ref_is_fine() {
    let mut ui = ui();
    let root = ui.add_child_to_root(Container::default().wrap(), Layer::Base);
    let child = ui.add_child(Container::default().wrap(), root).unwrap();
    assert_eq!(child.parent.unwrap().id(), root.id());
}

#[test]
#[should_panic(expected = "element moved")]
fn ref_dangles_after_sibling_realloc() {
    let mut ui = ui();
    let root = ui.add_child_to_root(Container::default().wrap(), Layer::Base);
    let first = ui.add_child(Container::default().wrap(), root).unwrap();
    for _ in 0..64 {
        ui.add_child(Container::default().wrap(), root);
    }
    let _ = first.id();
}

#[test]
#[should_panic(expected = "element moved")]
fn ref_dangles_after_sibling_insert() {
    let mut ui = ui();
    let root = ui.add_child_to_root(Container::default().wrap(), Layer::Base);
    for _ in 0..4 {
        ui.add_child(Container::default().wrap(), root);
    }
    let last = ui.add_child(Container::default().wrap(), root).unwrap();
    ui.insert_child(Container::default().wrap(), root, 0);
    let _ = last.id();
}

#[test]
#[should_panic(expected = "was removed")]
fn ref_dangles_after_remove() {
    let mut ui = ui();
    let root = ui.add_child_to_root(Container::default().wrap(), Layer::Base);
    let child = ui.add_child(Container::default().wrap(), root).unwrap();
    ui.remove_element(child);
    let _ = child.id();
}

#[test]
fn parent_ptrs_follow_moves() {
    let mut ui = ui();
    let root = ui.add_child_to_root(Container::default().wrap(), Layer::Base);
    let a = ui.add_child(Container::default().wrap(), root).unwrap();
    ui.add_child(Container::default().wrap(), a);
    let a_id = a.id();
    for _ in 0..64 {
        ui.add_child(Container::default().wrap(), root);
    }
    let a = ui.get_element(a_id).unwrap();
    let grandchild = &a.childs[0];
    assert_eq!(grandchild.parent.unwrap().id(), a_id);
}
