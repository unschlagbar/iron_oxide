use crate::ui::splitter::fixed_pane;

#[test]
fn fixed_pane_keeps_its_wish_when_it_fits() {
    assert_eq!(fixed_pane(280.0, 120.0, 1000.0), 280.0);
}

#[test]
fn fixed_pane_leaves_the_other_pane_its_minimum() {
    assert_eq!(fixed_pane(900.0, 120.0, 1000.0), 880.0);
    assert_eq!(fixed_pane(50.0, 120.0, 1000.0), 120.0);
}

#[test]
fn fixed_pane_never_exceeds_the_space() {
    assert_eq!(fixed_pane(280.0, 120.0, 100.0), 100.0);
}
