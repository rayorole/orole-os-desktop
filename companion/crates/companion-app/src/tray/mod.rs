//! The icon in the notification area, with Open and Quit. It runs on its own thread with a window nobody sees,
//! and comes back when Explorer starts again.

mod mark;

use std::{
    ptr,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread::{self, JoinHandle},
};

use async_channel::{Receiver, Sender};
use windows_sys::{
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM},
        Graphics::Gdi::{CreateBitmap, DeleteObject},
        System::LibraryLoader::GetModuleHandleW,
        UI::{
            Shell::{
                NIF_ICON, NIF_MESSAGE, NIF_SHOWTIP, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_SETVERSION, NIN_SELECT,
                NOTIFYICON_VERSION_4, NOTIFYICONDATAW, Shell_NotifyIconW,
            },
            WindowsAndMessaging::{
                AppendMenuW, CreateIconIndirect, CreatePopupMenu, CreateWindowExW, DefWindowProcW,
                DestroyIcon, DestroyMenu, DestroyWindow, DispatchMessageW, GWLP_USERDATA, GetMessageW,
                GetSystemMetrics, GetWindowLongPtrW, HICON, ICONINFO, MF_STRING, MSG, PostMessageW,
                PostQuitMessage, RegisterClassW, RegisterWindowMessageW, SM_CXSMICON, SetForegroundWindow,
                SetMenuDefaultItem, SetWindowLongPtrW, TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenuEx,
                TranslateMessage, WM_APP, WM_CLOSE, WM_CONTEXTMENU, WM_DESTROY, WM_NULL, WNDCLASSW, WS_POPUP,
            },
        },
    },
    w,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrayEvent {
    Open,
    /// Closes the app. The service goes on.
    Quit,
}

const CLICKED: u32 = WM_APP + 1;
/// Enter or Space on the icon.
const KEY_SELECT: u32 = NIN_SELECT + 1;
const OPEN: usize = 1;
const QUIT: usize = 2;

pub struct Tray {
    window: usize,
    shown: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Tray {
    /// `color` is the body of the mark. `None` when Windows gives no window for it.
    pub fn add(color: [u8; 3]) -> Option<(Self, Receiver<TrayEvent>)> {
        let (events, receiver) = async_channel::unbounded();
        let shown = Arc::new(AtomicBool::new(false));
        let (made, window) = mpsc::channel();
        let on = shown.clone();
        let thread = thread::Builder::new()
            .name("tray".into())
            .spawn(move || run(State { events, shown: on, color, icon: ptr::null_mut(), restarted: 0 }, made))
            .ok()?;
        match window.recv() {
            Ok(Some(window)) => Some((Self { window, shown, thread: Some(thread) }, receiver)),
            _ => None,
        }
    }

    /// Whether the icon is there now. Explorer may be starting again.
    pub fn shown(&self) -> bool {
        self.shown.load(Ordering::Relaxed)
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        // SAFETY: the window belongs to the thread that is joined below; a window that is gone ignores it.
        unsafe { PostMessageW(self.window as HWND, WM_CLOSE, 0, 0) };
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

struct State {
    events: Sender<TrayEvent>,
    shown: Arc<AtomicBool>,
    color: [u8; 3],
    icon: HICON,
    /// The message Explorer sends to every window when the taskbar is there again.
    restarted: u32,
}

fn run(mut state: State, made: mpsc::Sender<Option<usize>>) {
    // SAFETY: plain Win32 calls on this thread; the state outlives the window, which is destroyed before it returns.
    unsafe {
        let instance = GetModuleHandleW(ptr::null());
        let class = WNDCLASSW {
            lpfnWndProc: Some(on_message),
            hInstance: instance,
            lpszClassName: w!("CompanionTray"),
            ..Default::default()
        };
        RegisterClassW(&class);
        // A top-level window that is never shown: one for messages only would not hear of Explorer.
        let window = CreateWindowExW(
            0,
            class.lpszClassName,
            w!("Companion"),
            WS_POPUP,
            0,
            0,
            0,
            0,
            ptr::null_mut(),
            ptr::null_mut(),
            instance,
            ptr::null(),
        );
        if window.is_null() {
            let _ = made.send(None);
            return;
        }
        state.restarted = RegisterWindowMessageW(w!("TaskbarCreated"));
        state.icon = icon(state.color);
        SetWindowLongPtrW(window, GWLP_USERDATA, (&raw mut state) as isize);
        add_icon(window, &state);
        let _ = made.send(Some(window as usize));
        let mut message = MSG::default();
        while GetMessageW(&mut message, ptr::null_mut(), 0, 0) > 0 {
            TranslateMessage(&message);
            DispatchMessageW(&message);
        }
        if !state.icon.is_null() {
            DestroyIcon(state.icon);
        }
    }
}

fn data(window: HWND, state: &State) -> NOTIFYICONDATAW {
    let mut data = NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: window,
        uID: 1,
        uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP | NIF_SHOWTIP,
        uCallbackMessage: CLICKED,
        hIcon: state.icon,
        ..Default::default()
    };
    for (to, from) in data.szTip.iter_mut().zip("Companion".encode_utf16()) {
        *to = from;
    }
    data.Anonymous.uVersion = NOTIFYICON_VERSION_4;
    data
}

/// Adds it again after Explorer started anew, too.
fn add_icon(window: HWND, state: &State) {
    let data = data(window, state);
    // SAFETY: the data is complete and lives for the calls.
    let added =
        unsafe { Shell_NotifyIconW(NIM_ADD, &data) != 0 && Shell_NotifyIconW(NIM_SETVERSION, &data) != 0 };
    state.shown.store(added, Ordering::Relaxed);
}

/// The mark at the size of a small icon.
fn icon(color: [u8; 3]) -> HICON {
    // SAFETY: both bitmaps are made from buffers of the size given and deleted once the icon holds its own copy.
    unsafe {
        let size = GetSystemMetrics(SM_CXSMICON).max(16);
        let pixels = mark::pixels(size as usize, color);
        let mask = vec![0u8; (size as usize).div_ceil(16) * 2 * size as usize];
        let color = CreateBitmap(size, size, 1, 32, pixels.as_ptr().cast());
        let mask = CreateBitmap(size, size, 1, 1, mask.as_ptr().cast());
        let info = ICONINFO { fIcon: 1, xHotspot: 0, yHotspot: 0, hbmMask: mask, hbmColor: color };
        let icon = CreateIconIndirect(&info);
        DeleteObject(color);
        DeleteObject(mask);
        icon
    }
}

/// Open and Quit, beside the icon. Gives what was chosen.
fn menu(window: HWND, at: POINT) -> usize {
    // SAFETY: the menu is made, shown and destroyed here; Windows needs the window in front to close it again.
    unsafe {
        let menu = CreatePopupMenu();
        AppendMenuW(menu, MF_STRING, OPEN, w!("Open"));
        AppendMenuW(menu, MF_STRING, QUIT, w!("Quit"));
        SetMenuDefaultItem(menu, OPEN as u32, 0);
        SetForegroundWindow(window);
        let chosen = TrackPopupMenuEx(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON, at.x, at.y, window, ptr::null());
        PostMessageW(window, WM_NULL, 0, 0);
        DestroyMenu(menu);
        chosen as usize
    }
}

unsafe extern "system" fn on_message(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // SAFETY: the pointer was set by `run`, whose state outlives the window.
    let state = unsafe { (GetWindowLongPtrW(window, GWLP_USERDATA) as *const State).as_ref() };
    let Some(state) = state else {
        // SAFETY: what Windows does for every other message.
        return unsafe { DefWindowProcW(window, message, wparam, lparam) };
    };
    match message {
        CLICKED => {
            let send = |event| {
                let _ = state.events.try_send(event);
            };
            match (lparam & 0xffff) as u32 {
                NIN_SELECT | KEY_SELECT => send(TrayEvent::Open),
                WM_CONTEXTMENU => {
                    let at = POINT {
                        x: (wparam & 0xffff) as i16 as i32,
                        y: ((wparam >> 16) & 0xffff) as i16 as i32,
                    };
                    match menu(window, at) {
                        OPEN => send(TrayEvent::Open),
                        QUIT => send(TrayEvent::Quit),
                        _ => {}
                    }
                }
                _ => {}
            }
            0
        }
        WM_CLOSE => {
            // SAFETY: removes our own icon and window.
            unsafe {
                Shell_NotifyIconW(NIM_DELETE, &data(window, state));
                DestroyWindow(window);
            }
            0
        }
        // SAFETY: ends the loop of this thread.
        WM_DESTROY => {
            unsafe { PostQuitMessage(0) };
            0
        }
        _ if message == state.restarted && state.restarted != 0 => {
            add_icon(window, state);
            0
        }
        // SAFETY: what Windows does for every other message.
        _ => unsafe { DefWindowProcW(window, message, wparam, lparam) },
    }
}
