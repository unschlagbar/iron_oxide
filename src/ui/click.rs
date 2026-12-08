use std::time::{Duration, Instant};

use crate::primitives::Vec2;

/// The longest gap between the clicks of a double click; the Windows default.
pub const DOUBLE_CLICK: Duration = Duration::from_millis(500);
/// How far apart, in pixels, the clicks of a double click may land.
const SLOP: f32 = 4.0;

/// Counts the clicks of a double or triple click.
#[derive(Default, Debug)]
pub struct ClickCounter {
    last: Option<(Instant, Vec2<f32>)>,
    count: u8,
}

impl ClickCounter {
    /// Counts a click at `at`: 1, 2 or 3, and after a triple click 1 again.
    pub fn click(&mut self, at: Vec2<f32>, now: Instant) -> u8 {
        let follows = self.last.is_some_and(|(time, pos)| {
            now.duration_since(time) <= DOUBLE_CLICK
                && (at.x - pos.x).abs() <= SLOP
                && (at.y - pos.y).abs() <= SLOP
        });
        self.count = if follows { self.count % 3 + 1 } else { 1 };
        self.last = Some((now, at));
        self.count
    }
}
