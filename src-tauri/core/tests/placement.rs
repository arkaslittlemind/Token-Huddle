// Ported from test/placement.test.js.
use huddle_core::placement::{Rect, SNAP_PX, contain, corner, is_visible, snap};

// A 1920x1080 primary with a 40 px taskbar, and a 1280x1024 monitor to its left.
const PRIMARY: Rect = Rect::new(0, 0, 1920, 1040);
const LEFT: Rect = Rect::new(-1280, 0, 1280, 984);

fn widget(x: i32, y: i32) -> Rect {
    Rect::new(x, y, 316, 300)
}

fn tall(x: i32, y: i32, height: i32) -> Rect {
    Rect::new(x, y, 316, height)
}

#[test]
fn is_visible_needs_60_px_of_width_and_the_top_strip_on_some_work_area() {
    assert!(is_visible(widget(100, 100), &[PRIMARY]));
    // Exactly 60 px in view on the left.
    assert!(is_visible(widget(-256, 100), &[PRIMARY]));
    assert!(!is_visible(widget(-257, 100), &[PRIMARY]));
    // Exactly 60 px in view on the right.
    assert!(is_visible(widget(1860, 100), &[PRIMARY]));
    assert!(!is_visible(widget(1861, 100), &[PRIMARY]));
    // The top strip above the work area.
    assert!(!is_visible(widget(100, -1), &[PRIMARY]));
    // The top 40 px still on screen.
    assert!(is_visible(widget(100, 1000), &[PRIMARY]));
    assert!(!is_visible(widget(100, 1001), &[PRIMARY]));
    // On a monitor left of the primary, then with that monitor removed.
    assert!(is_visible(widget(-900, 200), &[PRIMARY, LEFT]));
    assert!(!is_visible(widget(-900, 200), &[PRIMARY]));
    assert!(!is_visible(widget(100, 100), &[]));
}

#[test]
fn corner_is_bottom_right_with_a_16_px_margin() {
    assert_eq!(corner(PRIMARY, 316, 300), widget(1588, 724));
    assert_eq!(corner(LEFT, 316, 300), widget(-332, 668));
}

#[test]
fn snap_moves_an_edge_within_the_distance_flush_to_the_work_area() {
    assert_eq!(SNAP_PX, 16);
    assert_eq!(snap(widget(10, 500), PRIMARY), widget(0, 500), "left");
    assert_eq!(
        snap(widget(500, 16), PRIMARY),
        widget(500, 0),
        "top, exactly 16 px away"
    );
    assert_eq!(snap(widget(1600, 500), PRIMARY), widget(1604, 500), "right");
    assert_eq!(snap(widget(500, 735), PRIMARY), widget(500, 740), "bottom");
    assert_eq!(
        snap(widget(5, 730), PRIMARY),
        widget(0, 740),
        "a corner snaps both edges"
    );
    assert_eq!(
        snap(widget(17, 17), PRIMARY),
        widget(17, 17),
        "just outside the distance"
    );
    assert_eq!(
        snap(widget(-1272, 500), LEFT),
        widget(-1280, 500),
        "negative coordinates"
    );
    let snapped = snap(widget(10, 500), PRIMARY);
    assert_eq!(
        snap(snapped, PRIMARY),
        snapped,
        "snapping twice changes nothing"
    );
}

#[test]
fn contain_moves_the_widget_inside_without_resizing_it() {
    assert_eq!(contain(widget(500, 500), PRIMARY), widget(500, 500));
    assert_eq!(contain(widget(-50, 500), PRIMARY), widget(0, 500));
    assert_eq!(contain(widget(1800, 500), PRIMARY), widget(1604, 500));
    assert_eq!(contain(widget(500, -20), PRIMARY), widget(500, 0));
    assert_eq!(
        contain(widget(500, 900), PRIMARY),
        widget(500, 740),
        "pushed up above the taskbar"
    );
    // Snapped to the bottom, then the full view makes it taller: it grows upward.
    assert_eq!(contain(tall(500, 940, 400), PRIMARY), tall(500, 640, 400));
    // Taller than the work area: the top stays on screen so the drag strip can be reached.
    assert_eq!(contain(tall(500, 200, 1200), PRIMARY), tall(500, 0, 1200));
}

#[test]
fn a_work_area_that_shrinks_pushes_the_widget_back_inside() {
    let taskbar_taller = Rect::new(0, 0, 1920, 1000);
    assert_eq!(
        contain(widget(1604, 740), taskbar_taller),
        widget(1604, 700)
    );
}
