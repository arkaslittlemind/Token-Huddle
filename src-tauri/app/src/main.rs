// No console window in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    // The uninstaller starts the app with this flag. It comes before anything
    // else: the cleanup also has to run beside an open Token Huddle.
    if std::env::args_os().any(|arg| arg == "--uninstall-cleanup") {
        return token_huddle::cleanup::run();
    }
    token_huddle::run();
}
