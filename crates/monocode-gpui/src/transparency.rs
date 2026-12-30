//! The system's "Reduce transparency" setting, which turns the app solid.
use std::cell::Cell;

thread_local! {
    /// The setting as last read, on the UI thread.
    static REDUCED: Cell<bool> = const { Cell::new(false) };
}

/// Whether the user asked the system for solid windows.
pub(crate) fn reduced() -> bool {
    REDUCED.get()
}

/// Read the setting again. Tests set it themselves, whatever this computer uses.
pub(crate) fn refresh() {
    #[cfg(not(test))]
    REDUCED.set(system_setting());
}

#[cfg(test)]
pub(crate) fn set_reduced(reduced: bool) {
    REDUCED.set(reduced);
}

#[cfg(all(target_os = "macos", not(test)))]
fn system_setting() -> bool {
    objc2_app_kit::NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceTransparency()
}

/// Windows turns this off with "Transparency effects".
#[cfg(all(target_os = "windows", not(test)))]
fn system_setting() -> bool {
    windows::UI::ViewManagement::UISettings::new()
        .and_then(|settings| settings.AdvancedEffectsEnabled())
        .is_ok_and(|enabled| !enabled)
}

/// The app is always solid here.
#[cfg(all(not(any(target_os = "macos", target_os = "windows")), not(test)))]
fn system_setting() -> bool {
    false
}
