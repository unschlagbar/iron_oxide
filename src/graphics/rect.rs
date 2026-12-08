use pyronyx::vk::{Extent2D, Offset2D, Rect2D};

/// The overlap of two rectangles, if they overlap at all.
pub fn intersect(a: Rect2D, b: Rect2D) -> Option<Rect2D> {
    let x0 = a.offset.x.max(b.offset.x);
    let y0 = a.offset.y.max(b.offset.y);
    let x1 = (a.offset.x + a.extent.width as i32).min(b.offset.x + b.extent.width as i32);
    let y1 = (a.offset.y + a.extent.height as i32).min(b.offset.y + b.extent.height as i32);
    (x1 > x0 && y1 > y0).then(|| Rect2D {
        offset: Offset2D { x: x0, y: y0 },
        extent: Extent2D {
            width: (x1 - x0) as u32,
            height: (y1 - y0) as u32,
        },
    })
}
