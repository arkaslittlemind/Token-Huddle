//! The connected screens, and where the widget goes on them.
//!
//! Tauri reports physical pixels; the settings file and `placement` use DIPs,
//! as Electron did. `Desktop` lays the screens out in DIPs the same way as
//! Chromium, so a position that 0.1.x saved is the same spot here.

use std::collections::VecDeque;

use crate::placement::{Rect, contain, corner, is_visible, snap};

/// The widget's width at 100 %; the Size option scales it with the page zoom.
const WIDTH: f64 = 316.0;

pub fn widget_width(size: u32) -> i32 {
    (WIDTH * f64::from(size) / 100.0).round() as i32
}

/// A screen in physical pixels, as Windows reports it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Screen {
    pub bounds: Rect,
    pub work_area: Rect,
    /// 1.25 for 125 %.
    pub scale: f64,
}

/// Where the widget goes, and the position to save: `None` pins it to the corner.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Placed {
    pub bounds: Rect,
    pub saved: Option<(i32, i32)>,
}

impl Placed {
    fn at(bounds: Rect) -> Self {
        Self {
            bounds,
            saved: Some((bounds.x, bounds.y)),
        }
    }
}

struct Laid {
    pixels: Screen,
    bounds: Rect,
    work_area: Rect,
}

pub struct Desktop {
    /// The primary screen is first.
    screens: Vec<Laid>,
}

impl Desktop {
    /// `None` without screens, for example while the last monitor is off.
    pub fn new(screens: &[Screen]) -> Option<Self> {
        // Windows puts the primary screen at the origin.
        let primary = screens
            .iter()
            .position(|s| (s.bounds.x, s.bounds.y) == (0, 0))
            .unwrap_or(0);
        let mut left = screens.to_vec();
        if left.is_empty() {
            return None;
        }
        let first = left.remove(primary);
        let mut laid = vec![lay(first, scaled_origin(first))];
        let mut parents = VecDeque::from([0]);
        while let Some(parent) = parents.pop_front() {
            for screen in std::mem::take(&mut left) {
                match beside(&laid[parent], screen) {
                    Some(origin) => {
                        parents.push_back(laid.len());
                        laid.push(lay(screen, origin));
                    }
                    None => left.push(screen),
                }
            }
        }
        // Windows keeps screens touching, so this is only a safe default.
        laid.extend(left.into_iter().map(|s| lay(s, scaled_origin(s))));
        Some(Self { screens: laid })
    }

    /// Where the widget opens: the saved spot if it is still on a screen, otherwise the corner.
    pub fn open(&self, saved: Option<(i32, i32)>, width: i32, height: i32) -> Placed {
        let spot = saved
            .map(|(x, y)| Rect::new(x, y, width, height))
            .filter(|bounds| self.shows(*bounds));
        spot.map_or_else(|| self.pinned(width, height), Placed::at)
    }

    /// The widget has a new size. Until the user drags it somewhere it stays in
    /// the corner; after that a taller view grows upward from the bottom edge.
    pub fn resize(&self, bounds: Rect, saved: Option<(i32, i32)>) -> Placed {
        match saved {
            None => self.pinned(bounds.width, bounds.height),
            Some(_) => Placed::at(contain(bounds, self.nearest(bounds).work_area)),
        }
    }

    /// The end of a drag: snap to a near edge and stay on that screen. A press
    /// on the header without a move also ends here, and changes nothing.
    pub fn dropped(&self, bounds: Rect, saved: Option<(i32, i32)>) -> Placed {
        let before = saved.unwrap_or_else(|| {
            let corner = self.pinned(bounds.width, bounds.height).bounds;
            (corner.x, corner.y)
        });
        if before == (bounds.x, bounds.y) {
            return self.resize(bounds, saved);
        }
        let area = self.nearest(bounds).work_area;
        Placed::at(contain(snap(bounds, area), area))
    }

    /// After a monitor, resolution, scaling or taskbar change, and before the
    /// widget is shown: a pinned widget follows the corner, a lost one goes
    /// back to it, and any other stays inside its screen.
    pub fn keep_in_view(&self, bounds: Rect, saved: Option<(i32, i32)>) -> Placed {
        self.resize(bounds, saved.filter(|_| self.shows(bounds)))
    }

    pub fn to_dips(&self, pixels: Rect) -> Rect {
        let screen = most_covered(&self.screens, pixels, |s| s.pixels.bounds);
        let (from, to, scale) = (screen.pixels.bounds, screen.bounds, screen.pixels.scale);
        Rect::new(
            to.x + div(pixels.x - from.x, scale),
            to.y + div(pixels.y - from.y, scale),
            div(pixels.width, scale),
            div(pixels.height, scale),
        )
    }

    pub fn to_physical(&self, dips: Rect) -> Rect {
        let screen = self.nearest(dips);
        let (from, to, scale) = (screen.bounds, screen.pixels.bounds, screen.pixels.scale);
        let mul = |n: i32| (f64::from(n) * scale).round() as i32;
        Rect::new(
            to.x + mul(dips.x - from.x),
            to.y + mul(dips.y - from.y),
            mul(dips.width),
            mul(dips.height),
        )
    }

    fn pinned(&self, width: i32, height: i32) -> Placed {
        Placed {
            bounds: corner(self.screens[0].work_area, width, height),
            saved: None,
        }
    }

    fn shows(&self, bounds: Rect) -> bool {
        let areas: Vec<Rect> = self.screens.iter().map(|s| s.work_area).collect();
        is_visible(bounds, &areas)
    }

    fn nearest(&self, bounds: Rect) -> &Laid {
        most_covered(&self.screens, bounds, |s| s.bounds)
    }
}

/// To the nearest whole DIP: rounding down would move the widget a little on every resize.
fn div(pixels: i32, scale: f64) -> i32 {
    (f64::from(pixels) / scale).round() as i32
}

/// The screen that holds most of the widget, or else the closest one.
fn most_covered(screens: &[Laid], widget: Rect, bounds: impl Fn(&Laid) -> Rect) -> &Laid {
    let overlap = |(from, to): (i32, i32), (start, end): (i32, i32)| {
        i64::from(to.min(end)) - i64::from(from.max(start))
    };
    screens
        .iter()
        .min_by_key(|screen| {
            let b = bounds(screen);
            let x = overlap((widget.x, widget.right()), (b.x, b.right()));
            let y = overlap((widget.y, widget.bottom()), (b.y, b.bottom()));
            if x > 0 && y > 0 {
                -(x * y)
            } else {
                x.min(0).pow(2) + y.min(0).pow(2)
            }
        })
        .expect("a desktop has a screen")
}

fn scaled_origin(screen: Screen) -> (i32, i32) {
    (
        div(screen.bounds.x, screen.scale),
        div(screen.bounds.y, screen.scale),
    )
}

/// A length in DIPs, with a part of a DIP counted as a whole one.
fn length(pixels: i32, scale: f64) -> i32 {
    (f64::from(pixels) / scale).ceil() as i32
}

fn lay(pixels: Screen, (x, y): (i32, i32)) -> Laid {
    let Screen {
        bounds,
        work_area,
        scale,
    } = pixels;
    let floor = |n: i32| (f64::from(n) / scale).floor() as i32;
    let (left, top) = (work_area.x - bounds.x, work_area.y - bounds.y);
    Laid {
        pixels,
        bounds: Rect::new(
            x,
            y,
            length(bounds.width, scale),
            length(bounds.height, scale),
        ),
        work_area: Rect::new(
            x + floor(left),
            y + floor(top),
            length(left + work_area.width, scale) - floor(left),
            length(top + work_area.height, scale) - floor(top),
        ),
    }
}

/// The DIP origin of `screen` when it touches `parent`, so that they still
/// touch in DIPs: Chromium's CalculateDisplayPlacement (scaling_util.cc).
fn beside(parent: &Laid, screen: Screen) -> Option<(i32, i32)> {
    let (p, s) = (parent.pixels.bounds, screen.bounds);
    let width = length(s.width, screen.scale);
    let height = length(s.height, screen.scale);
    let along_x = p.x <= s.right() && s.x <= p.right();
    let along_y = p.y <= s.bottom() && s.y <= p.bottom();
    let x = || {
        let edge = (parent.bounds.x, parent.bounds.right());
        along(
            edge,
            (p.x, p.right()),
            (s.x, s.right()),
            width,
            parent,
            screen,
        )
    };
    let y = || {
        let edge = (parent.bounds.y, parent.bounds.bottom());
        along(
            edge,
            (p.y, p.bottom()),
            (s.y, s.bottom()),
            height,
            parent,
            screen,
        )
    };
    if along_x && s.y == p.bottom() {
        Some((x(), parent.bounds.bottom()))
    } else if along_x && s.bottom() == p.y {
        Some((x(), parent.bounds.y - height))
    } else if along_y && s.x == p.right() {
        Some((parent.bounds.right(), y()))
    } else if along_y && s.right() == p.x {
        Some((parent.bounds.x - width, y()))
    } else {
        None
    }
}

/// Where the screen starts along the edge it shares with its parent. The
/// distance is scaled by the screen that it lies on.
fn along(
    dips: (i32, i32),
    parent: (i32, i32),
    child: (i32, i32),
    length: i32,
    on: &Laid,
    screen: Screen,
) -> i32 {
    let scaled = |n: i32, scale: f64| (f64::from(n) / scale).floor() as i32;
    let within = |n: i32| (parent.0..=parent.1).contains(&n);
    if child.1 == parent.1 && child.0 != parent.0 {
        dips.1 - length
    } else if within(child.0) {
        dips.0 + scaled(child.0 - parent.0, on.pixels.scale)
    } else if within(child.1) {
        dips.1 - scaled(parent.1 - child.1, on.pixels.scale) - length
    } else {
        dips.0 + scaled(child.0 - parent.0, screen.scale)
    }
}
