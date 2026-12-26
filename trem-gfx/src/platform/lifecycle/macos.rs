//! What only macOS has an app do: its Dock icon, coming forward, hiding and its Spaces,
//! and an allocator that keeps what is freed.

use objc2::rc::Retained;
use objc2::MainThreadMarker;
use objc2_app_kit::{
    NSApplication, NSApplicationActivationPolicy, NSView, NSWindowCollectionBehavior,
};
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};

/// The Dock icon follows the main window. Closed to the tray, it has none.
pub fn set_dock(visible: bool) {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let policy = if visible {
        NSApplicationActivationPolicy::Regular
    } else {
        NSApplicationActivationPolicy::Accessory
    };
    let app = NSApplication::sharedApplication(mtm);
    if !app.setActivationPolicy(policy) {
        log::warn!(target: "window", "Dock 圖示切換失敗");
    }
}

/// Bring the app forward, whatever else is in front.
pub fn activate_app() {
    if let Some(mtm) = MainThreadMarker::new() {
        NSApplication::sharedApplication(mtm).activate();
    }
}

/// Undo Cmd-H. A hidden app stays hidden whatever its windows are told.
pub fn unhide_app() {
    if let Some(mtm) = MainThreadMarker::new() {
        NSApplication::sharedApplication(mtm).unhide(None);
    }
}

/// A window on every Space, also over full-screen apps. PiP's.
pub fn pin_to_all_spaces(window: &winit::window::Window) {
    let Ok(handle) = window.window_handle() else {
        return;
    };
    let RawWindowHandle::AppKit(appkit) = handle.as_raw() else {
        return;
    };
    // SAFETY: winit hands out a live NSView, on the main thread, for this window.
    let view: Option<Retained<NSView>> =
        unsafe { Retained::retain(appkit.ns_view.as_ptr().cast()) };
    if let Some(ns_window) = view.and_then(|v| v.window()) {
        ns_window.setCollectionBehavior(
            NSWindowCollectionBehavior::CanJoinAllSpaces
                | NSWindowCollectionBehavior::FullScreenAuxiliary,
        );
    }
}

/// Give freed pages back to the system. macOS's allocator keeps them for reuse, and they
/// count against the process until memory is short.
pub fn return_free_memory() {
    extern "C" {
        fn malloc_zone_pressure_relief(zone: *mut std::ffi::c_void, goal: usize) -> usize;
    }
    // SAFETY: a null zone means every zone, and a goal of 0 means as much as possible.
    unsafe {
        malloc_zone_pressure_relief(std::ptr::null_mut(), 0);
    }
}
