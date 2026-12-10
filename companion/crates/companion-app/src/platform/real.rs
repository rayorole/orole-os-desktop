//! The desktop of the owner: Explorer, the tray and the window itself.

use std::{os::windows::ffi::OsStrExt, path::PathBuf, ptr};

use gpui_kit::{App, Window};
use windows_sys::Win32::{
    System::{
        StationsAndDesktops::{GetThreadDesktop, GetUserObjectInformationW, UOI_NAME},
        Threading::GetCurrentThreadId,
    },
    UI::{
        Shell::ShellExecuteW,
        WindowsAndMessaging::{
            IsIconic, SW_HIDE, SW_MINIMIZE, SW_RESTORE, SW_SHOW, SW_SHOWNORMAL, SetForegroundWindow,
            ShowWindowAsync,
        },
    },
};

use super::{Desktop, windows::handle};
use crate::tray::Tray;

pub struct Windows {
    logs: PathBuf,
    tray: Option<Tray>,
}

impl Windows {
    /// `data` is the data folder of the service. Without a tray, Close minimises the window.
    pub fn new(data: PathBuf, tray: Option<Tray>) -> Self {
        Self { logs: data.join("logs"), tray }
    }
}

fn wide(text: &std::ffi::OsStr) -> Vec<u16> {
    text.encode_wide().chain([0]).collect()
}

impl Desktop for Windows {
    fn open_logs(&self) {
        let folder = if self.logs.is_dir() { &self.logs } else { self.logs.parent().unwrap_or(&self.logs) };
        let (verb, folder) = (wide("open".as_ref()), wide(folder.as_os_str()));
        // SAFETY: both texts end with a zero and live until the call returns.
        unsafe {
            ShellExecuteW(
                ptr::null_mut(),
                verb.as_ptr(),
                folder.as_ptr(),
                ptr::null(),
                ptr::null(),
                SW_SHOWNORMAL,
            )
        };
    }

    fn tray_shown(&self) -> bool {
        self.tray.as_ref().is_some_and(Tray::shown)
    }

    fn hide(&self, window: &Window) {
        if let Some(hwnd) = handle(window) {
            // SAFETY: the window's own handle. Async, because this runs inside the window's messages.
            unsafe { ShowWindowAsync(hwnd, SW_HIDE) };
        }
    }

    fn minimise(&self, window: &Window) {
        if let Some(hwnd) = handle(window) {
            // SAFETY: as in `hide`.
            unsafe { ShowWindowAsync(hwnd, SW_MINIMIZE) };
        }
    }

    fn show(&self, window: &Window) {
        let Some(hwnd) = handle(window) else { return };
        // SAFETY: the window's own handle.
        unsafe {
            ShowWindowAsync(hwnd, if IsIconic(hwnd) != 0 { SW_RESTORE } else { SW_SHOW });
            // On another desktop, such as the one tests use, the owner's focus is left alone.
            if on_default_desktop() {
                SetForegroundWindow(hwnd);
            }
        }
    }

    fn quit(&self, cx: &App) {
        cx.quit();
    }
}

/// Whether this thread runs on the desktop that the owner sees and uses.
pub fn on_default_desktop() -> bool {
    let mut name = [0u16; 64];
    let mut length = 0;
    // SAFETY: the desktop handle of this thread needs no closing; the buffer and its size match.
    let read = unsafe {
        let desktop = GetThreadDesktop(GetCurrentThreadId());
        !desktop.is_null()
            && GetUserObjectInformationW(
                desktop,
                UOI_NAME,
                name.as_mut_ptr().cast(),
                size_of_val(&name) as u32,
                &mut length,
            ) != 0
    };
    let name = String::from_utf16_lossy(&name[..name.iter().position(|c| *c == 0).unwrap_or(name.len())]);
    read && name.eq_ignore_ascii_case("Default")
}
