//! Captures the real windows to PNG files, then ends the app. Only debug
//! builds have it; scripts/tauri-screenshot.js starts it and sets up the
//! profile. No tray icon, hotkey or single instance, so it works beside a
//! running Token Huddle.

use std::{
    fs,
    path::{Path, PathBuf},
    process,
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

use huddle_core::snapshot::Launch;
use tauri::{AppHandle, Builder, Context, Manager, WebviewWindow, Wry};
use webview2_com::{
    CapturePreviewCompletedHandler,
    Microsoft::Web::WebView2::Win32::COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_PNG,
};
use windows::Win32::{
    System::Com::{IStream, STREAM_SEEK_CUR, STREAM_SEEK_SET},
    UI::Shell::SHCreateMemStream,
};

use crate::{Shared, WIDGET, builder, create_widget, lock, refresh, settings_window};

const SETTINGS: &str = "settings";
/// For a window to load and for one capture.
const STEP: Duration = Duration::from_secs(20);
/// For everything, also when the main thread hangs.
const LIMIT: Duration = Duration::from_secs(60);
/// The meters fill with an animation.
const SETTLE: Duration = Duration::from_secs(2);

type Outcome<T> = Result<T, String>;

pub(crate) struct Options {
    out: PathBuf,
    /// Holds the settings file, which is never the user's own.
    profile: PathBuf,
    /// Also capture the settings window.
    settings_out: Option<PathBuf>,
}

impl Options {
    /// `None` when the app was not started to take a screenshot.
    pub(crate) fn from_args(args: &[String]) -> Option<Outcome<Self>> {
        let value = |name: &str| {
            args.iter()
                .find_map(|a| a.strip_prefix(name))
                .map(Into::into)
        };
        let out = value("--screenshot=")?;
        let profile = value("--screenshot-profile=").ok_or_else(|| {
            "The screenshot mode needs --screenshot-profile, so that it never uses your settings"
                .to_owned()
        });
        Some(profile.map(|profile| Self {
            out,
            profile,
            settings_out: value("--screenshot-settings="),
        }))
    }
}

pub(crate) fn run(options: Outcome<Options>, launch: Launch, context: Context<Wry>) {
    let options = options.unwrap_or_else(|error| fail(&error));
    let settings_file = options.profile.join("settings.json");
    builder(Builder::default(), settings_file, launch)
        .setup(move |app| {
            create_widget(app.handle())?;
            refresh::start(app.handle(), refresh::EVERY);
            supervise(app.handle(), options);
            Ok(())
        })
        .run(context)
        .expect("The screenshot mode failed to start");
}

fn fail(error: &str) -> ! {
    eprintln!("Screenshot failed: {error}");
    process::exit(1);
}

/// Ends the app after the captures, a failure or [`LIMIT`].
fn supervise(app: &AppHandle, options: Options) {
    let app = app.clone();
    thread::spawn(move || {
        let (done, outcome) = mpsc::channel();
        let worker = app.clone();
        thread::spawn(move || done.send(capture_all(&worker, &options)));
        match outcome.recv_timeout(LIMIT) {
            Ok(Ok(())) => {
                app.exit(0);
                thread::sleep(STEP);
                fail("the app did not end");
            }
            Ok(Err(error)) => fail(&error),
            Err(error) => fail(&format!("no result ({error})")),
        }
    });
}

fn capture_all(app: &AppHandle, options: &Options) -> Outcome<()> {
    wait_for("the first reading", || {
        lock(&app.state::<Shared>()).ready.then_some(())
    })?;
    save(app, WIDGET, &options.out)?;
    if let Some(out) = &options.settings_out {
        settings_window::open(app);
        save(app, SETTINGS, out)?;
    }
    Ok(())
}

fn save(app: &AppHandle, label: &str, file: &Path) -> Outcome<()> {
    let window = wait_for(&format!("the {label} window"), || {
        app.get_webview_window(label)
            .filter(|window| window.is_visible().unwrap_or(false))
    })?;
    thread::sleep(SETTLE);
    let shown = file.display();
    fs::write(file, capture(&window)?).map_err(|error| format!("{shown}: {error}"))?;
    println!("saved {shown} {}", bounds(&window)?);
    Ok(())
}

fn wait_for<T>(what: &str, probe: impl Fn() -> Option<T>) -> Outcome<T> {
    let deadline = Instant::now() + STEP;
    while Instant::now() < deadline {
        if let Some(found) = probe() {
            return Ok(found);
        }
        thread::sleep(Duration::from_millis(50));
    }
    Err(format!("{what} did not come within {} s", STEP.as_secs()))
}

/// In DIPs, as Electron's `getBounds` gives them.
fn bounds(window: &WebviewWindow) -> Outcome<String> {
    let read = || -> tauri::Result<String> {
        let scale = window.scale_factor()?;
        let at = window.outer_position()?.to_logical::<f64>(scale);
        let size = window.outer_size()?.to_logical::<f64>(scale);
        Ok(format!(
            r#"{{"x":{:.0},"y":{:.0},"width":{:.0},"height":{:.0}}} at {scale}x"#,
            at.x, at.y, size.width, size.height
        ))
    };
    read().map_err(|error| error.to_string())
}

/// The page as WebView2 shows it, as a PNG. Never call it on the main thread,
/// which has to run for the capture to finish.
fn capture(window: &WebviewWindow) -> Outcome<Vec<u8>> {
    let (done, outcome) = mpsc::channel();
    window
        .with_webview(move |webview| {
            let failed = done.clone();
            let start = || -> windows::core::Result<()> {
                // SAFETY: this runs on the main thread, which owns the webview;
                // the stream lives as long as the handler that reads it.
                unsafe {
                    let stream =
                        SHCreateMemStream(None).ok_or_else(windows::core::Error::from_thread)?;
                    let written = stream.clone();
                    let handler = CapturePreviewCompletedHandler::create(Box::new(move |result| {
                        let _ = done.send(result.and_then(|()| read(&written)));
                        Ok(())
                    }));
                    webview.controller().CoreWebView2()?.CapturePreview(
                        COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_PNG,
                        &stream,
                        &handler,
                    )
                }
            };
            if let Err(error) = start() {
                let _ = failed.send(Err(error));
            }
        })
        .map_err(|error| error.to_string())?;
    outcome
        .recv_timeout(STEP)
        .map_err(|error| format!("WebView2 returned no image ({error})"))?
        .map_err(|error| error.to_string())
}

/// The whole stream, which WebView2 has just written.
unsafe fn read(stream: &IStream) -> windows::core::Result<Vec<u8>> {
    let mut size = 0;
    // SAFETY: `size`, `count` and `bytes` outlive the calls, and `bytes` has room for `size`.
    unsafe {
        stream.Seek(0, STREAM_SEEK_CUR, Some(&mut size))?;
        stream.Seek(0, STREAM_SEEK_SET, None)?;
        let mut bytes = vec![0; size as usize];
        let mut count = 0;
        stream
            .Read(bytes.as_mut_ptr().cast(), size as u32, Some(&mut count))
            .ok()?;
        bytes.truncate(count as usize);
        Ok(bytes)
    }
}
