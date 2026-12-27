//! Puts the widget where `huddle_core::desktop` says: reads the screens and
//! the window, asks, saves a changed position and moves the window.

use huddle_core::{
    desktop::{Desktop, Placed, Screen},
    placement::Rect,
};
use tauri::{LogicalSize, Manager, PhysicalRect, Runtime, WebviewWindow};

use crate::{Shared, lock, window_events};

pub fn open<R: Runtime>(window: &WebviewWindow<R>) {
    place(window, |desktop, at, saved| {
        desktop.open(saved, at.width, at.height)
    });
}

/// After the page reported a new height, or the Size option changed the width.
pub fn resize<R: Runtime>(window: &WebviewWindow<R>) {
    place_unless_dragged(window, Desktop::resize);
}

/// After a monitor, resolution, scaling or taskbar change, and before the widget is shown.
pub fn keep_in_view<R: Runtime>(window: &WebviewWindow<R>) {
    place_unless_dragged(window, Desktop::keep_in_view);
}

pub fn dropped<R: Runtime>(window: &WebviewWindow<R>) {
    place(window, Desktop::dropped);
}

/// During a drag only the size changes; the drop then places and saves.
fn place_unless_dragged<R: Runtime>(
    window: &WebviewWindow<R>,
    decide: impl FnOnce(&Desktop, Rect, Option<(i32, i32)>) -> Placed,
) {
    if window_events::is_dragged(window) {
        set_size(window);
    } else {
        place(window, decide);
    }
}

fn place<R: Runtime>(
    window: &WebviewWindow<R>,
    decide: impl FnOnce(&Desktop, Rect, Option<(i32, i32)>) -> Placed,
) {
    let Some((desktop, pixels)) = desktop(window) else {
        return set_size(window);
    };
    let state = window.state::<Shared>();
    let bounds = {
        // Not held across window calls: those can wait for the main thread,
        // which can itself be waiting for this lock.
        let mut huddle = lock(&state);
        // The size is what the page asked for. The window can still have the
        // old one, or one from before a scaling change.
        let at = Rect {
            width: huddle.widget_width(),
            height: huddle.height,
            ..desktop.to_dips(pixels)
        };
        let saved = huddle.settings.x.zip(huddle.settings.y);
        let placed = decide(&desktop, at, saved);
        if placed.saved != saved {
            (huddle.settings.x, huddle.settings.y) = placed.saved.unzip();
            huddle.save();
        }
        placed.bounds
    };
    window_events::set_bounds(window, desktop.to_physical(bounds));
}

/// The screens and the window's place on them, in physical pixels.
fn desktop<R: Runtime>(window: &WebviewWindow<R>) -> Option<(Desktop, Rect)> {
    let screens: Vec<Screen> = window
        .available_monitors()
        .ok()?
        .iter()
        .map(|monitor| Screen {
            bounds: rect(PhysicalRect {
                position: *monitor.position(),
                size: *monitor.size(),
            }),
            work_area: rect(*monitor.work_area()),
            scale: monitor.scale_factor(),
        })
        .collect();
    let position = window.outer_position().ok()?;
    let size = window.outer_size().ok()?;
    Some((
        Desktop::new(&screens)?,
        rect(PhysicalRect { position, size }),
    ))
}

fn set_size<R: Runtime>(window: &WebviewWindow<R>) {
    let state = window.state::<Shared>();
    let (width, height) = {
        let huddle = lock(&state);
        (huddle.widget_width(), huddle.height)
    };
    let _ = window.set_size(LogicalSize::new(width, height));
}

fn rect(pixels: PhysicalRect<i32, u32>) -> Rect {
    Rect::new(
        pixels.position.x,
        pixels.position.y,
        pixels.size.width as i32,
        pixels.size.height as i32,
    )
}
