//! Where the widget may sit: visibility, the default corner, edge snapping and
//! keeping it on screen. Rectangles are in DIPs, the unit that Electron saved.

/// An edge this close to the matching work-area edge moves flush to it.
pub const SNAP_PX: i32 = 16;
const MARGIN: i32 = 16;
/// The widget counts as visible while this much of it can still be grabbed.
const MIN_VISIBLE_WIDTH: i32 = 60;
const DRAG_STRIP: i32 = 40;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl Rect {
    pub const fn new(x: i32, y: i32, width: i32, height: i32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    pub const fn right(self) -> i32 {
        self.x + self.width
    }

    pub const fn bottom(self) -> i32 {
        self.y + self.height
    }
}

/// True when the widget's drag strip and at least 60 px of its width are on some work area.
pub fn is_visible(bounds: Rect, work_areas: &[Rect]) -> bool {
    work_areas.iter().any(|area| {
        bounds.x >= area.x - bounds.width + MIN_VISIBLE_WIDTH
            && bounds.x <= area.right() - MIN_VISIBLE_WIDTH
            && bounds.y >= area.y
            && bounds.y <= area.bottom() - DRAG_STRIP
    })
}

/// The default spot: bottom-right of the work area, inside a 16 px margin.
pub fn corner(work_area: Rect, width: i32, height: i32) -> Rect {
    Rect::new(
        work_area.right() - width - MARGIN,
        work_area.bottom() - height - MARGIN,
        width,
        height,
    )
}

/// Each edge within `SNAP_PX` of the matching work-area edge moves flush to it.
/// Left and top win a tie.
pub fn snap(bounds: Rect, work_area: Rect) -> Rect {
    let near = |a: i32, b: i32| (a - b).abs() <= SNAP_PX;
    let mut snapped = bounds;
    if near(bounds.x, work_area.x) {
        snapped.x = work_area.x;
    } else if near(bounds.right(), work_area.right()) {
        snapped.x = work_area.right() - bounds.width;
    }
    if near(bounds.y, work_area.y) {
        snapped.y = work_area.y;
    } else if near(bounds.bottom(), work_area.bottom()) {
        snapped.y = work_area.bottom() - bounds.height;
    }
    snapped
}

/// Moves the widget inside the work area without resizing it; if it is too
/// tall, the top stays on screen.
pub fn contain(bounds: Rect, work_area: Rect) -> Rect {
    // Not `clamp`, which panics when the widget is larger than the work area.
    let inside = |value: i32, low: i32, high: i32| value.min(high).max(low);
    Rect {
        x: inside(bounds.x, work_area.x, work_area.right() - bounds.width),
        y: inside(bounds.y, work_area.y, work_area.bottom() - bounds.height),
        ..bounds
    }
}
