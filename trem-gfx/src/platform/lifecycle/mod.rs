//! The app's place in the system: starting at login, one instance, the Dock, the clipboard.

#[cfg(feature = "autostart")]
mod autostart;
#[cfg(not(target_os = "windows"))]
mod clipboard;
mod instance;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "windows")]
mod windows_clipboard;

#[cfg(feature = "autostart")]
pub use autostart::{set_autostart, sync_autostart, AutostartConfig};
#[cfg(not(target_os = "windows"))]
pub use clipboard::copy_text;
pub use instance::{
    claim_instance, claim_instance_sending, serve_instance, serve_instance_releasable,
    serve_instance_with_args, Instance, InstanceConfig, InstanceServer,
};
#[cfg(target_os = "macos")]
pub use macos::{activate_app, pin_to_all_spaces, return_free_memory, set_dock, unhide_app};
#[cfg(not(target_os = "macos"))]
pub use not_macos::{activate_app, pin_to_all_spaces, return_free_memory, set_dock, unhide_app};
#[cfg(target_os = "windows")]
pub use windows_clipboard::copy_text;

/// Elsewhere there is nothing to do for any of what `macos` does.
#[cfg(not(target_os = "macos"))]
mod not_macos {
    pub fn set_dock(_visible: bool) {}
    pub fn activate_app() {}
    pub fn unhide_app() {}
    pub fn pin_to_all_spaces(_window: &winit::window::Window) {}
    pub fn return_free_memory() {}
}

/// `osType osVersion (arch)`, for a bug report.
pub fn system_description() -> String {
    let info = os_info::get();
    format!(
        "{} {} ({})",
        std::env::consts::OS,
        info.version(),
        std::env::consts::ARCH
    )
}
