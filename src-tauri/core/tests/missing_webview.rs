//! What the app says when Windows has no WebView2 runtime.
use huddle_core::missing_webview::{DETAIL, HEADING, LINK, TITLE};

#[test]
fn the_message_names_the_app_what_is_missing_and_where_to_get_it() {
    assert_eq!(TITLE, "Token Huddle");
    assert_eq!(HEADING, "Token Huddle cannot start");
    assert!(DETAIL.contains("Microsoft Edge WebView2 Runtime"));
    assert_eq!(
        LINK,
        "https://developer.microsoft.com/microsoft-edge/webview2/"
    );
    // The task dialog's own markup; the text shows the address too.
    assert!(DETAIL.ends_with(&format!("<a href=\"{LINK}\">{LINK}</a>")));
}
