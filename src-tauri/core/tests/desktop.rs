// The placement decisions of src/main/main.js (startPosition, huddle:resize,
// moved and keepInView), and the DIP coordinates that Electron saved.
use huddle_core::{
    desktop::{Desktop, Placed, Screen, widget_width},
    placement::Rect,
};

/// A 1920x1080 screen with a 48 DIP taskbar at 125 %: 1536x864, of which 816 is free.
const LAPTOP: Screen = Screen {
    bounds: Rect::new(0, 0, 1920, 1080),
    work_area: Rect::new(0, 0, 1920, 1020),
    scale: 1.25,
};
/// The same screen at 100 %, with a 40 px taskbar.
const PLAIN: Screen = Screen {
    bounds: Rect::new(0, 0, 1920, 1080),
    work_area: Rect::new(0, 0, 1920, 1040),
    scale: 1.0,
};

fn desktop(screens: &[Screen]) -> Desktop {
    Desktop::new(screens).unwrap()
}

fn screen(x: i32, y: i32, width: i32, height: i32, scale: f64) -> Screen {
    let bounds = Rect::new(x, y, width, height);
    Screen {
        bounds,
        work_area: bounds,
        scale,
    }
}

fn placed(x: i32, y: i32, height: i32, saved: Option<(i32, i32)>) -> Placed {
    Placed {
        bounds: Rect::new(x, y, 316, height),
        saved,
    }
}

#[test]
fn the_size_option_scales_the_widget_width() {
    assert_eq!(widget_width(100), 316);
    assert_eq!(widget_width(115), 363);
    assert_eq!(widget_width(130), 411);
}

#[test]
fn without_a_saved_position_it_opens_in_the_corner_of_the_primary_screen() {
    let left = screen(-1280, 0, 1280, 1024, 1.0);
    let desktop = desktop(&[left, PLAIN]);
    assert_eq!(desktop.open(None, 316, 320), placed(1588, 704, 320, None));
}

#[test]
fn it_opens_at_the_saved_position_while_that_is_on_a_screen() {
    let left = screen(-1280, 0, 1280, 1024, 1.0);
    let saved = Some((-900, 200));
    assert_eq!(
        desktop(&[PLAIN, left]).open(saved, 316, 320),
        placed(-900, 200, 320, saved)
    );
    // That monitor is gone: the position is forgotten.
    assert_eq!(
        desktop(&[PLAIN]).open(saved, 316, 320),
        placed(1588, 704, 320, None)
    );
}

#[test]
fn a_new_height_keeps_a_pinned_widget_in_the_corner() {
    let at = Rect::new(1588, 704, 316, 500);
    assert_eq!(
        desktop(&[PLAIN]).resize(at, None),
        placed(1588, 524, 500, None)
    );
}

#[test]
fn a_taller_placed_widget_grows_upward_from_the_bottom_edge() {
    let desktop = desktop(&[PLAIN]);
    // 300 high at the bottom edge (y 740), now 400 high.
    assert_eq!(
        desktop.resize(Rect::new(500, 740, 316, 400), Some((500, 740))),
        placed(500, 640, 400, Some((500, 640)))
    );
    // With room below, it stays where it is.
    assert_eq!(
        desktop.resize(Rect::new(500, 100, 316, 400), Some((500, 100))),
        placed(500, 100, 400, Some((500, 100)))
    );
}

#[test]
fn a_drop_snaps_stays_on_its_screen_and_is_saved() {
    let left = screen(-1280, 0, 1280, 1024, 1.0);
    let desktop = desktop(&[PLAIN, left]);
    assert_eq!(
        desktop.dropped(Rect::new(10, 500, 316, 300), None),
        placed(0, 500, 300, Some((0, 500)))
    );
    // Mostly on the primary: back inside it, not split over two screens.
    assert_eq!(
        desktop.dropped(Rect::new(-100, 500, 316, 300), Some((0, 0))),
        placed(0, 500, 300, Some((0, 500)))
    );
    // Mostly on the left monitor.
    assert_eq!(
        desktop.dropped(Rect::new(-200, 500, 316, 300), Some((0, 0))),
        placed(-316, 500, 300, Some((-316, 500)))
    );
}

#[test]
fn a_press_on_the_header_without_a_move_keeps_the_widget_pinned() {
    // Its corner is 16 px from the edges, so a drop here would snap and save it.
    let at = Rect::new(1588, 724, 316, 300);
    assert_eq!(
        desktop(&[PLAIN]).dropped(at, None),
        placed(1588, 724, 300, None)
    );
}

#[test]
fn after_a_display_change_a_pinned_widget_follows_the_corner() {
    let at = Rect::new(1588, 704, 316, 320);
    assert_eq!(
        desktop(&[LAPTOP]).keep_in_view(at, None),
        placed(1204, 480, 320, None)
    );
}

#[test]
fn after_a_display_change_a_placed_widget_stays_inside_its_screen() {
    // The taskbar grew: the work area is now 816 high.
    let at = Rect::new(1220, 700, 316, 300);
    assert_eq!(
        desktop(&[LAPTOP]).keep_in_view(at, Some((1220, 700))),
        placed(1220, 516, 300, Some((1220, 516)))
    );
}

#[test]
fn after_a_display_change_a_lost_position_is_forgotten() {
    let at = Rect::new(-900, 200, 316, 320);
    assert_eq!(
        desktop(&[PLAIN]).keep_in_view(at, Some((-900, 200))),
        placed(1588, 704, 320, None)
    );
}

#[test]
fn no_screens_gives_no_desktop_so_nothing_is_forgotten() {
    assert!(Desktop::new(&[]).is_none());
}

#[test]
fn physical_pixels_are_scaled_to_dips_and_back() {
    let desktop = desktop(&[LAPTOP]);
    let dips = Rect::new(1204, 480, 316, 320);
    let pixels = Rect::new(1505, 600, 395, 400);
    assert_eq!(desktop.to_physical(dips), pixels);
    assert_eq!(desktop.to_dips(pixels), dips);
}

#[test]
fn a_position_survives_the_round_trip_at_every_scale() {
    for scale in [1.0, 1.25, 1.5, 1.75, 2.0] {
        let desktop = desktop(&[screen(0, 0, 3840, 2160, scale)]);
        for x in 0..1500 {
            let at = Rect::new(x, 700, 316, 321);
            assert_eq!(desktop.to_dips(desktop.to_physical(at)), at, "at {scale}");
        }
    }
}

/// Where the top left corner of each screen is in DIPs, by placing a widget on it.
fn origin(desktop: &Desktop, pixels: Rect) -> (i32, i32) {
    let at = desktop.to_dips(Rect::new(pixels.x, pixels.y, 400, 400));
    (at.x, at.y)
}

// Expected values follow Chromium's CalculateDisplayPlacement
// (ui/display/win/scaling_util.cc), which Electron 0.1.x used.
#[test]
fn screens_with_different_scaling_touch_in_dips_as_they_do_in_pixels() {
    // To the right of a 1536 DIP wide laptop screen.
    let right = screen(1920, 0, 1920, 1080, 1.0);
    let two = desktop(&[LAPTOP, right]);
    assert_eq!(origin(&two, right.bounds), (1536, 0));
    assert_eq!(
        two.to_physical(Rect::new(1636, 100, 316, 320)),
        Rect::new(2020, 100, 316, 320)
    );

    // To the left: 2880 px at 150 % is 1920 DIPs.
    let left = screen(-2880, 0, 2880, 1620, 1.5);
    assert_eq!(origin(&desktop(&[PLAIN, left]), left.bounds), (-1920, 0));

    // Starting lower than the laptop: 270 px of its 125 % edge.
    let lower = screen(1920, 270, 1920, 1080, 1.0);
    assert_eq!(
        origin(&desktop(&[LAPTOP, lower]), lower.bounds),
        (1536, 216)
    );

    // Bottom edges level: they stay level (864 - 1200).
    let level = screen(1920, -120, 1920, 1200, 1.0);
    assert_eq!(
        origin(&desktop(&[LAPTOP, level]), level.bounds),
        (1536, -336)
    );

    // Above, starting left of the laptop and ending past it: 480 px at 150 %.
    let above = screen(-480, -1440, 2880, 1440, 1.5);
    assert_eq!(
        origin(&desktop(&[LAPTOP, above]), above.bounds),
        (-320, -960)
    );

    // A third screen is placed against the second.
    let third = screen(3840, 0, 1920, 1080, 1.5);
    assert_eq!(
        origin(&desktop(&[third, right, LAPTOP]), third.bounds),
        (3456, 0)
    );
}
