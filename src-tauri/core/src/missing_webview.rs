//! What the app says when Windows has no WebView2 runtime. It can start at
//! sign-in, when nothing else tells which app has the problem.

pub const TITLE: &str = "Token Huddle";
pub const HEADING: &str = "Token Huddle cannot start";
/// Microsoft's official download page, in the user's language.
pub const LINK: &str = "https://developer.microsoft.com/microsoft-edge/webview2/";
/// With the link as a Windows task dialog reads it.
pub const DETAIL: &str = "Windows could not find the Microsoft Edge WebView2 Runtime, which Token Huddle needs to show its windows.

Install it from Microsoft's download page, then start Token Huddle again:
<a href=\"https://developer.microsoft.com/microsoft-edge/webview2/\">https://developer.microsoft.com/microsoft-edge/webview2/</a>";
