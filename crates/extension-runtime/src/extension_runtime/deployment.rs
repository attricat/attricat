//! What every component may know of the deployment it runs in.

use std::sync::OnceLock;

/// The web app's origin (`ATTRICAT_WEB_URL`), without a trailing slash.
static WEB_URL: OnceLock<String> = OnceLock::new();

/// Installs the origin the `deployment` import reports. Later calls are
/// ignored.
pub fn use_web_url(origin: String) {
    let _ = WEB_URL.set(origin);
}

pub(super) fn web_url() -> Option<&'static str> {
    WEB_URL.get().map(String::as_str)
}
