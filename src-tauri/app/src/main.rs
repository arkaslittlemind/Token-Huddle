// No console window in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    // The uninstaller starts the app with this flag. The cleanup itself comes
    // with #26; until then the flag must not open the widget during an uninstall.
    if std::env::args().any(|arg| arg == "--uninstall-cleanup") {
        return;
    }
    token_huddle::run();
}
