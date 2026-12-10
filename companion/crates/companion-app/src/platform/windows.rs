use std::mem::size_of;

use gpui_kit::{App, Hsla, Rgba, Window, base};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
    Graphics::{
        Dwm::{
            DWMWA_BORDER_COLOR, DWMWA_CLOAKED, DWMWA_USE_IMMERSIVE_DARK_MODE, DwmGetWindowAttribute,
            DwmSetWindowAttribute,
        },
        Gdi::ScreenToClient,
    },
    UI::{
        HiDpi::GetDpiForWindow,
        Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
        WindowsAndMessaging::{
            GA_ROOT, GetAncestor, GetClientRect, GetForegroundWindow, GetWindowRect, HTCLOSE, HTMAXBUTTON,
            HTMINBUTTON, IsIconic, IsWindowVisible, WM_NCDESTROY, WM_NCHITTEST, WM_SETTINGCHANGE,
            WindowFromPoint,
        },
    },
};

use super::Seen;
use crate::title_bar::{BUTTON_HEIGHT, BUTTON_WIDTH};

/// `None` in tests, where no real window exists.
pub(super) fn handle(window: &Window) -> Option<HWND> {
    match HasWindowHandle::window_handle(window).ok()?.as_raw() {
        RawWindowHandle::Win32(handle) => Some(handle.hwnd.get() as HWND),
        _ => None,
    }
}

pub fn seen(window: &Window) -> Seen {
    // Nothing is in front on the desktop that nobody sees, where the app is looked at and measured.
    #[cfg(debug_assertions)]
    if std::env::var_os("COMPANION_IN_FRONT").is_some() {
        return Seen::Front;
    }
    match handle(window) {
        Some(hwnd) => look(hwnd),
        None if window.is_window_active() => Seen::Front,
        None => Seen::Visible,
    }
}

fn look(hwnd: HWND) -> Seen {
    // SAFETY: the handle belongs to the window that was just asked for it, and every pointer is to a local.
    unsafe {
        if GetForegroundWindow() == hwnd {
            return Seen::Front;
        }
        let mut cloaked = 0u32;
        let size = size_of::<u32>() as u32;
        DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED as u32, (&raw mut cloaked).cast(), size);
        let mut area = RECT::default();
        if cloaked != 0
            || IsIconic(hwnd) != 0
            || IsWindowVisible(hwnd) == 0
            || GetWindowRect(hwnd, &mut area) == 0
        {
            return Seen::Hidden;
        }
        // Windows does not say whether a window is covered: ask which window is at 25 points of it.
        let shows = (1..6).flat_map(|x| (1..6).map(move |y| (x, y))).any(|(x, y)| {
            let point = POINT {
                x: area.left + (area.right - area.left) * x / 6,
                y: area.top + (area.bottom - area.top) * y / 6,
            };
            GetAncestor(WindowFromPoint(point), GA_ROOT) == hwnd
        });
        if shows { Seen::Visible } else { Seen::Hidden }
    }
}

/// Makes the caption buttons work over their whole height, and follows the Windows setting for motion.
pub fn follow_windows(window: &Window, cx: &mut App) {
    let Some(hwnd) = handle(window) else { return };
    let (changed, changes) = async_channel::bounded::<()>(1);
    let data = Box::into_raw(Box::new(changed));
    // SAFETY: called on the window's own thread. `on_message` frees the sender with the window.
    if unsafe { SetWindowSubclass(hwnd, Some(on_message), 1, data as usize) } == 0 {
        // SAFETY: the window did not take it.
        drop(unsafe { Box::from_raw(data) });
        return;
    }
    cx.spawn(async move |cx| {
        while changes.recv().await.is_ok() {
            cx.update(base::apply_system_reduce_motion);
        }
    })
    .detach();
}

/// The thin line and the corners that Windows draws around the window.
pub fn paint_frame(window: &Window, dark: bool, border: Hsla) {
    let Some(hwnd) = handle(window) else { return };
    let Rgba { r, g, b, .. } = border.into();
    let [r, g, b] = [r, g, b].map(|part| (part * 255.).round() as u32);
    let set = |name: i32, value: u32| {
        // SAFETY: the value is a local of the size that is passed. Older Windows refuses it without harm.
        unsafe {
            DwmSetWindowAttribute(hwnd, name as u32, (&raw const value).cast(), size_of::<u32>() as u32)
        };
    };
    set(DWMWA_USE_IMMERSIVE_DARK_MODE, dark as u32);
    set(DWMWA_BORDER_COLOR, b << 16 | g << 8 | r);
}

unsafe extern "system" fn on_message(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    id: usize,
    data: usize,
) -> LRESULT {
    let changed = data as *mut async_channel::Sender<()>;
    // SAFETY: Windows calls this on the window's thread with what `follow_windows` gave it, until WM_NCDESTROY.
    unsafe {
        match message {
            WM_SETTINGCHANGE => {
                let _ = (*changed).try_send(());
            }
            WM_NCHITTEST => {
                // GPUI gives the top 8 px to resizing, and nothing to the buttons under a dialog.
                if let Some(button) = button_at(hwnd, lparam) {
                    return button;
                }
            }
            WM_NCDESTROY => {
                RemoveWindowSubclass(hwnd, Some(on_message), id);
                drop(Box::from_raw(changed));
            }
            _ => {}
        }
        DefSubclassProc(hwnd, message, wparam, lparam)
    }
}

fn button_at(hwnd: HWND, lparam: LPARAM) -> Option<LRESULT> {
    let mut point = POINT { x: lparam as i16 as i32, y: (lparam >> 16) as i16 as i32 };
    let mut area = RECT::default();
    // SAFETY: both pointers are to locals.
    let (known, dpi) = unsafe {
        let known = ScreenToClient(hwnd, &mut point) != 0 && GetClientRect(hwnd, &mut area) != 0;
        (known, GetDpiForWindow(hwnd))
    };
    let scale = dpi as f32 / 96.;
    known.then(|| caption_button((area.right - point.x) as f32 / scale, point.y as f32 / scale))?
}

/// The caption button at this distance from the window's right and top edges.
fn caption_button(from_right: f32, y: f32) -> Option<LRESULT> {
    let button = (from_right > 0. && (0. ..BUTTON_HEIGHT).contains(&y))
        .then(|| ((from_right - 0.01) / BUTTON_WIDTH) as usize)?;
    [HTCLOSE, HTMAXBUTTON, HTMINBUTTON].get(button).map(|hit| *hit as LRESULT)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_whole_height_of_a_caption_button_counts() {
        let at = |right, y| caption_button(right, y).map(|hit| hit as u32);
        assert_eq!(at(1., 0.), Some(HTCLOSE), "the very corner");
        assert_eq!(at(42., 39.), Some(HTCLOSE));
        assert_eq!(at(43., 3.), Some(HTMAXBUTTON));
        assert_eq!(at(100., 3.), Some(HTMINBUTTON));
        assert_eq!(at(127., 3.), None, "beside the buttons the edge still resizes");
        assert_eq!(at(10., 40.), None);
        assert_eq!(at(0., 3.), None);
    }

    #[test]
    fn a_window_that_is_gone_cannot_be_seen() {
        assert_eq!(look(1 as HWND), Seen::Hidden);
    }
}
