//! HyprCode's own web addresses. Menus and prompts read them from here.

/// Change this when HyprCode has its own domain.
pub const WEBSITE: &str = "https://hyprcode.apienvi.workers.dev";

/// The project HyprCode is built on, for the credit in About.
pub const MONOCODE: &str = "https://github.com/hardbeat920/monocode";
pub const CREDIT: &str = "Built on MonoCode. Copyright 2026 Nick, MIT License.";

/// Remote machines and phones still need MonoCode's own host program and phone
/// app. Until HyprCode has its own (docs/plans/2.6-remote-host.md), nothing in
/// the app leads there.
pub const REMOTE_MACHINES: bool = false;

/// The public repository as `owner/name`. While it is `None`, the GitHub menu
/// items and the "star" prompt stay hidden.
pub const REPOSITORY: Option<&str> = Some("shellhaki/hyprcode");

pub fn repository_url(path: &str) -> Option<String> {
    REPOSITORY.map(|name| format!("https://github.com/{name}{path}"))
}
