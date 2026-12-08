use std::time::{Duration, Instant};

use crate::{
    primitives::Vec2,
    ui::click::{ClickCounter, DOUBLE_CLICK},
};

#[test]
fn counts_up_to_three_then_starts_over() {
    let mut clicks = ClickCounter::default();
    let now = Instant::now();
    let at = Vec2::new(10.0, 10.0);
    let counts: Vec<u8> = (0..4)
        .map(|i| clicks.click(at, now + Duration::from_millis(100 * i)))
        .collect();
    assert_eq!(counts, [1, 2, 3, 1]);
}

#[test]
fn a_late_or_distant_click_is_a_first_click() {
    let mut clicks = ClickCounter::default();
    let now = Instant::now();
    clicks.click(Vec2::new(10.0, 10.0), now);
    assert_eq!(clicks.click(Vec2::new(30.0, 10.0), now), 1);
    assert_eq!(
        clicks.click(Vec2::new(30.0, 10.0), now + DOUBLE_CLICK * 2),
        1
    );
}
