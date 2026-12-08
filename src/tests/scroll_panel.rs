use crate::ui::scroll_panel::reveal_shift;

#[test]
fn reveal_moves_the_least_that_shows_the_span() {
    assert_eq!(reveal_shift(20.0, 30.0, 100.0), 0.0);
    assert_eq!(reveal_shift(-15.0, 30.0, 100.0), 15.0);
    assert_eq!(reveal_shift(90.0, 30.0, 100.0), -20.0);
}

#[test]
fn reveal_shows_the_start_of_a_span_larger_than_the_view() {
    assert_eq!(reveal_shift(40.0, 300.0, 100.0), -40.0);
    assert_eq!(reveal_shift(-40.0, 300.0, 100.0), 40.0);
}
