use crate::{
    primitives::Vec2,
    ui::popup::{Anchor, Side},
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
