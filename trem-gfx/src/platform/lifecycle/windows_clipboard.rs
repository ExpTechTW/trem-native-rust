//! Writing the Windows clipboard through Win32, not `clip`.
//!
//! `clip` is a console program: started from a GUI app it opens a console window of
//! its own, and it reads its input in the console's code page, not UTF-8, so text
//! outside ASCII comes out garbled.
//!
//! The clipboard is opened with no owner window, as arboard and clipboard-win do.
//!
//! Only std and windows-sys here, so it can be type-checked on its own from another
//! system.

use std::time::Duration;

use windows_sys::Win32::Foundation::GlobalFree;
use windows_sys::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
};
use windows_sys::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
use windows_sys::Win32::System::Ole::CF_UNICODETEXT;

/// Another program can hold the clipboard for a moment. A few short tries, then give
/// up: the caller is usually the UI thread.
const OPEN_TRIES: usize = 4;
const OPEN_WAIT: Duration = Duration::from_millis(10);

/// Closes the clipboard when dropped, on every return path.
struct Open;

impl Open {
    fn new() -> Result<Self, String> {
        for attempt in 0..OPEN_TRIES {
            // SAFETY: no owner window; paired with CloseClipboard in Drop.
            if unsafe { OpenClipboard(std::ptr::null_mut()) } != 0 {
                return Ok(Open);
            }
            if attempt + 1 < OPEN_TRIES {
                std::thread::sleep(OPEN_WAIT);
            }
        }
        Err(format!(
            "剪貼簿被別的程式占用：{}",
            std::io::Error::last_os_error()
        ))
    }
}

impl Drop for Open {
    fn drop(&mut self) {
        // SAFETY: this thread opened it in `Open::new`.
        unsafe {
            CloseClipboard();
        }
    }
}

/// Put text on the clipboard with what the system has for it.
pub fn copy_text(text: &str) -> Result<(), String> {
    let wide: Vec<u16> = text.encode_utf16().chain(Some(0)).collect();
    let _open = Open::new()?;
    // SAFETY: the clipboard is open on this thread. `memory` is ours until
    // SetClipboardData succeeds, and freed on every path before that.
    unsafe {
        if EmptyClipboard() == 0 {
            return Err(last_error("清空剪貼簿"));
        }
        let memory = GlobalAlloc(GMEM_MOVEABLE, std::mem::size_of_val(wide.as_slice()));
        if memory.is_null() {
            return Err(last_error("配置記憶體"));
        }
        let data = GlobalLock(memory) as *mut u16;
        if data.is_null() {
            let error = last_error("鎖定記憶體");
            GlobalFree(memory);
            return Err(error);
        }
        std::ptr::copy_nonoverlapping(wide.as_ptr(), data, wide.len());
        GlobalUnlock(memory);
        if SetClipboardData(u32::from(CF_UNICODETEXT), memory).is_null() {
            let error = last_error("寫入剪貼簿");
            GlobalFree(memory);
            return Err(error);
        }
        // The system owns `memory` now.
    }
    Ok(())
}

fn last_error(step: &str) -> String {
    format!("{step}失敗：{}", std::io::Error::last_os_error())
}
