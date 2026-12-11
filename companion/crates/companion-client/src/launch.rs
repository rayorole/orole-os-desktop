//! Starting the daemon, and knowing whether a process has ended.

use std::{
    env,
    ffi::{OsStr, OsString},
    io, iter,
    os::windows::{
        ffi::OsStrExt,
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
    },
    path::Path,
    ptr,
};

use windows_sys::Win32::{
    Foundation::WAIT_TIMEOUT,
    System::Threading::{
        CREATE_NEW_PROCESS_GROUP, CREATE_NO_WINDOW, CREATE_UNICODE_ENVIRONMENT, CreateProcessW, OpenProcess,
        PROCESS_INFORMATION, PROCESS_SYNCHRONIZE, STARTUPINFOW, WaitForSingleObject,
    },
};

/// A process this app keeps an eye on. Dropping this does not end it.
pub(crate) struct Process(OwnedHandle);

impl Process {
    /// Starts the daemon for this data folder so that it outlives the app and shows no console.
    /// The standard library always hands down inheritable handles, hence the plain Windows call.
    pub fn start(exe: &Path, data_dir: &Path) -> io::Result<Self> {
        let mut command = OsString::from("\"");
        command.push(exe);
        command.push("\"");
        let mut command = wide(&command);
        let exe = wide(exe.as_os_str());
        let environment = environment(data_dir);
        // Not DETACHED_PROCESS: without a console to share, each program the daemon runs opens a window.
        let flags = CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP | CREATE_UNICODE_ENVIRONMENT;
        let startup = STARTUPINFOW { cb: size_of::<STARTUPINFOW>() as u32, ..Default::default() };
        let mut started = PROCESS_INFORMATION::default();
        // SAFETY: all texts end with a zero and outlive the call; both new handles get one owner.
        unsafe {
            let ok = CreateProcessW(
                exe.as_ptr(),
                command.as_mut_ptr(),
                ptr::null(),
                ptr::null(),
                0,
                flags,
                environment.as_ptr().cast(),
                ptr::null(),
                &startup,
                &mut started,
            );
            if ok == 0 {
                return Err(io::Error::last_os_error());
            }
            drop(OwnedHandle::from_raw_handle(started.hThread));
            Ok(Self(OwnedHandle::from_raw_handle(started.hProcess)))
        }
    }

    /// `None` when there is no such process, or when Windows does not let us watch it.
    pub fn open(pid: u32) -> Option<Self> {
        // SAFETY: a handle that is not null is new and gets one owner.
        unsafe {
            let handle = OpenProcess(PROCESS_SYNCHRONIZE, 0, pid);
            (!handle.is_null()).then(|| Self(OwnedHandle::from_raw_handle(handle)))
        }
    }

    pub fn is_running(&self) -> bool {
        // SAFETY: the handle is open, and no time is spent waiting.
        unsafe { WaitForSingleObject(self.0.as_raw_handle(), 0) == WAIT_TIMEOUT }
    }
}

/// The variables of this process with the data folder as `OROLE_HOME`, sorted as Windows wants them.
fn environment(data_dir: &Path) -> Vec<u16> {
    let mut variables: Vec<_> =
        env::vars_os().filter(|(name, _)| !name.eq_ignore_ascii_case("OROLE_HOME")).collect();
    variables.push(("OROLE_HOME".into(), data_dir.into()));
    variables.sort_by_cached_key(|(name, _)| name.to_ascii_uppercase());
    let mut block = Vec::new();
    for (mut line, value) in variables {
        line.push("=");
        line.push(value);
        block.extend(wide(&line));
    }
    block.push(0);
    block
}

fn wide(text: &OsStr) -> Vec<u16> {
    text.encode_wide().chain(iter::once(0)).collect()
}

#[cfg(test)]
mod tests {
    use std::{
        fs::{self, OpenOptions},
        os::windows::fs::OpenOptionsExt,
        thread::sleep,
        time::{Duration, Instant},
    };

    use windows_sys::{
        Win32::{
            Foundation::{HANDLE_FLAG_INHERIT, HWND, LPARAM, SetHandleInformation},
            UI::WindowsAndMessaging::{EnumWindows, GetWindowTextW, IsWindowVisible},
        },
        core::BOOL,
    };

    use super::*;

    /// A console window has the command line of its program in its title.
    fn shows_window(title_part: &str) -> bool {
        unsafe extern "system" fn add(window: HWND, titles: LPARAM) -> BOOL {
            let mut title = [0_u16; 512];
            // SAFETY: `titles` is the list below, and the length of `title` is passed along.
            unsafe {
                if IsWindowVisible(window) != 0 {
                    let len = GetWindowTextW(window, title.as_mut_ptr(), title.len() as i32);
                    (*(titles as *mut Vec<String>)).push(String::from_utf16_lossy(&title[..len as usize]));
                }
            }
            1
        }
        let mut titles = Vec::<String>::new();
        // SAFETY: the list outlives the call.
        unsafe { EnumWindows(Some(add), &raw mut titles as LPARAM) };
        titles.iter().any(|title| title.contains(title_part))
    }

    #[test]
    fn started_process_gets_its_folder_but_no_handles_or_windows() {
        let dir = env::temp_dir().join(format!("companion launch é {}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let script = dir.join("service.cmd");
        let lines = "@cd /d \"%OROLE_HOME%\"\r\n@echo 1 >started\r\n@ping -n 4 -w {MARK} 127.0.0.1 >nul\r\n";
        let mark = format!("-w {}", 100_000 + std::process::id());
        fs::write(&script, lines.replace("-w {MARK}", &mark)).unwrap();

        // Only one handle at a time can have this file open.
        let open_alone = || {
            let mut options = OpenOptions::new();
            options.write(true).create(true).truncate(true).share_mode(0).open(dir.join("alone"))
        };
        let file = open_alone().unwrap();
        let inherit = HANDLE_FLAG_INHERIT;
        // SAFETY: the file is open.
        assert_ne!(unsafe { SetHandleInformation(file.as_raw_handle(), inherit, inherit) }, 0);

        let process = Process::start(&script, &dir).unwrap();
        drop(file);
        let began = Instant::now();
        while !dir.join("started").exists() {
            assert!(began.elapsed() < Duration::from_secs(10), "the script did not run in its folder");
            sleep(Duration::from_millis(20));
        }
        assert!(process.is_running());
        open_alone().expect("the started process holds our file");

        while process.is_running() {
            assert!(began.elapsed() < Duration::from_secs(20));
            assert!(!shows_window(&mark), "a program started by the service opened a window");
            sleep(Duration::from_millis(50));
        }
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_missing_program_is_an_error() {
        let missing = env::temp_dir().join("no such program.exe");
        let error = Process::start(&missing, &env::temp_dir()).err().unwrap();
        assert_eq!(error.kind(), io::ErrorKind::NotFound);
    }
}
