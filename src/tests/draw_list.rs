use pyronyx::vk::{Extent2D, Offset2D, Rect2D};

use crate::{
    graphics::{DrawList, formats::RGBA},
    primitives::Vec2,
    ui::{
        DrawInfo, Font, Layer,
        materials::{MSDFVertex, MatType, UiInstance},
    },
};

use MatType::{Basic, MSDF};

fn info<'a>(font: &'a Font, theme: &'a crate::ui::Theme) -> DrawInfo<'a> {
    DrawInfo {
        clip: None,
        scale_factor: 1.0,
        layer: Layer::Base,
        font,
        theme,
        bg: RGBA::ZERO,
    }
}

fn boxed(list: &mut DrawList, info: &DrawInfo, x: i16, y: i16, w: i16, h: i16) {
    let instance = UiInstance {
        color: RGBA::BLACK,
        pos: Vec2::new(x, y),
        size: Vec2::new(w, h),
        ..Default::default()
    };
    list.add(Basic, instance, info);
}

/// A glyph quad from `x, y` to `x + w, y + h`.
fn text(list: &mut DrawList, info: &DrawInfo, x: f32, y: f32, w: f32, h: f32) {
    let vertex = |x, y| MSDFVertex {
        pos: Vec2::new(x, y),
        color: RGBA::ZERO,
        uv_pos: Vec2::new(0.0, 0.0),
        px_range: 1.0,
    };
    list.batch_data::<MSDFVertex>(MSDF, info).push_rect(&[
        vertex(x, y),
        vertex(x + w, y),
        vertex(x, y + h),
        vertex(x + w, y + h),
    ]);
}

fn draws(list: &DrawList) -> Vec<Option<MatType>> {
    list.draws().collect()
}

/// Labels on buttons, added button by button, take one draw for the buttons
/// and one for the labels.
#[test]
fn items_that_do_not_overlap_share_a_draw_whatever_lies_between() {
    let (font, theme) = (Font::empty(), super::theme());
    let info = info(&font, &theme);
    let mut list = DrawList::new();
    for row in 0..5 {
        let y = row * 30;
        boxed(&mut list, &info, 0, y, 100, 24);
        text(&mut list, &info, 10.0, y as f32 + 4.0, 50.0, 16.0);
    }
    assert_eq!(draws(&list), [Some(Basic), Some(MSDF)]);
}

/// A box over a label is drawn after it, so it cannot join the box under the
/// label.
#[test]
fn an_item_over_another_is_drawn_after_it() {
    let (font, theme) = (Font::empty(), super::theme());
    let info = info(&font, &theme);
    let mut list = DrawList::new();
    boxed(&mut list, &info, 0, 0, 100, 24);
    text(&mut list, &info, 10.0, 4.0, 50.0, 16.0);
    boxed(&mut list, &info, 40, 10, 100, 24);
    assert_eq!(draws(&list), [Some(Basic), Some(MSDF), Some(Basic)]);
}

/// A new kind of item goes in front of earlier draws it does not overlap, so
/// a label after it can still join the first labels.
#[test]
fn a_new_draw_goes_right_after_the_last_one_it_overlaps() {
    let (font, theme) = (Font::empty(), super::theme());
    let info = info(&font, &theme);
    let mut list = DrawList::new();
    text(&mut list, &info, 0.0, 0.0, 50.0, 16.0);
    boxed(&mut list, &info, 0, 30, 100, 24);
    text(&mut list, &info, 10.0, 34.0, 50.0, 16.0);
    assert_eq!(draws(&list), [Some(Basic), Some(MSDF)]);
}

/// Nothing merges across a custom draw where it overlaps it.
#[test]
fn a_custom_draw_keeps_what_overlaps_it_on_its_side() {
    let (font, theme) = (Font::empty(), super::theme());
    let info = info(&font, &theme);
    let mut list = DrawList::new();
    boxed(&mut list, &info, 0, 0, 200, 200);
    let area = Rect2D {
        offset: Offset2D { x: 10, y: 10 },
        extent: Extent2D {
            width: 100,
            height: 100,
        },
    };
    list.mark(0, area, &info);
    boxed(&mut list, &info, 20, 20, 10, 10);
    boxed(&mut list, &info, 150, 150, 10, 10);
    assert_eq!(draws(&list), [Some(Basic), None, Some(Basic)]);
}

/// An item its clip hides entirely is left out.
#[test]
fn an_item_outside_its_clip_draws_nothing() {
    let (font, theme) = (Font::empty(), super::theme());
    let mut info = info(&font, &theme);
    info.clip = Some(Rect2D {
        offset: Offset2D { x: 0, y: 0 },
        extent: Extent2D {
            width: 50,
            height: 50,
        },
    });
    let mut list = DrawList::new();
    boxed(&mut list, &info, 60, 60, 10, 10);
    text(&mut list, &info, 0.0, 80.0, 20.0, 10.0);
    assert!(draws(&list).is_empty());
}

/// Each layer is drawn in a pass of its own, so batches never span layers.
#[test]
fn layers_never_share_a_draw() {
    let (font, theme) = (Font::empty(), super::theme());
    let base = info(&font, &theme);
    let popup = DrawInfo {
        layer: Layer::Popup,
        ..base
    };
    let mut list = DrawList::new();
    boxed(&mut list, &base, 0, 0, 10, 10);
    boxed(&mut list, &popup, 20, 0, 10, 10);
    boxed(&mut list, &base, 40, 0, 10, 10);
    assert_eq!(draws(&list), [Some(Basic), Some(Basic), Some(Basic)]);
}
