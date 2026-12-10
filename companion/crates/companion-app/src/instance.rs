//! One running copy per data folder: a named mutex says who is first, and a pipe of this user tells the first copy
//! to show its window. Both names hold the hash of the data folder, the same as the service's pipe.

use std::{
    io,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    path::Path,
    ptr,
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use async_channel::{Receiver, Sender};
use windows_sys::Win32::{
    Foundation::{
        ERROR_ALREADY_EXISTS, ERROR_PIPE_BUSY, ERROR_PIPE_CONNECTED, GENERIC_READ, GENERIC_WRITE,
        GetLastError, INVALID_HANDLE_VALUE, LocalFree,
    },
    Security::{Authorization::ConvertStringSecurityDescriptorToSecurityDescriptorW, SECURITY_ATTRIBUTES},
    Storage::FileSystem::{
        CreateFileW, FILE_FLAG_FIRST_PIPE_INSTANCE, OPEN_EXISTING, PIPE_ACCESS_DUPLEX, ReadFile, WriteFile,
    },
    System::{
        Pipes::{
            ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, PIPE_READMODE_BYTE,
            PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_WAIT, WaitNamedPipeW,
        },
        Threading::CreateMutexW,
    },
    UI::WindowsAndMessaging::{ASFW_ANY, AllowSetForegroundWindow},
};

const SHOW: &[u8] = b"show";
const STOP: &[u8] = b"stop";
/// The answer that it was heard. Until then the one who tells keeps the pipe open, so nothing is lost.
const HEARD: &[u8] = b"k";
/// How long a second copy waits for the first to listen, just after that one started.
const PATIENCE: Duration = Duration::from_secs(5);

/// The first copy for its data folder. Keep it for as long as the app runs.
pub struct First {
    _mutex: OwnedHandle,
    pipe: Vec<u16>,
    listening: Option<JoinHandle<()>>,
    /// Each message is a second start, which wants the window.
    pub shown: Receiver<()>,
}

pub enum Claim {
    First(First),
    /// Another copy runs for this data folder and was told to show its window.
    Second,
}

/// The names of this data folder's mutex and pipe, and the user.
fn names(dir: &Path) -> io::Result<(String, String, String)> {
    let service = companion_client::endpoint(dir)?;
    let own = service.replace("orole-daemon-", "orole-companion-");
    let key = own.trim_start_matches(r"\\.\pipe\").to_owned();
    Ok((format!(r"Local\{key}"), own, sid(&service)))
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

pub fn claim(dir: &Path) -> io::Result<Claim> {
    let (mutex, pipe, user) = names(dir)?;
    // SAFETY: the name ends with a zero; the handle is owned at once.
    let (handle, existed) = unsafe {
        let handle = CreateMutexW(ptr::null(), 0, wide(&mutex).as_ptr());
        (handle, GetLastError() == ERROR_ALREADY_EXISTS)
    };
    if handle.is_null() {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: a new handle that nothing else owns.
    let mutex = unsafe { OwnedHandle::from_raw_handle(handle) };
    let pipe = wide(&pipe);
    if existed {
        drop(mutex);
        // It may let its window come to the front: this start came from the owner.
        // SAFETY: changes no window, only allows it.
        unsafe { AllowSetForegroundWindow(ASFW_ANY) };
        tell(&pipe, SHOW)?;
        return Ok(Claim::Second);
    }
    let (sender, shown) = async_channel::unbounded();
    let listen = serve(&pipe, &user)?;
    let listening =
        thread::Builder::new().name("one copy".into()).spawn(move || listen_for(listen, sender))?;
    Ok(Claim::First(First { _mutex: mutex, pipe, listening: Some(listening), shown }))
}

/// The SID in `\\.\pipe\orole-daemon-<SID>-<hash>`.
fn sid(endpoint: &str) -> String {
    let rest = endpoint.trim_start_matches(r"\\.\pipe\orole-daemon-");
    rest.rsplit_once('-').map_or(rest, |(sid, _)| sid).to_owned()
}

impl Drop for First {
    /// The pipe is gone before the mutex is, so the next first copy can make it again.
    fn drop(&mut self) {
        if tell(&self.pipe, STOP).is_ok()
            && let Some(listening) = self.listening.take()
        {
            let _ = listening.join();
        }
    }
}

/// The first instance of the pipe, for this user only and never from another computer.
fn serve(pipe: &[u16], sid: &str) -> io::Result<OwnedHandle> {
    let rules = wide(&format!("D:P(A;;GA;;;{sid})"));
    let mut descriptor = ptr::null_mut();
    // SAFETY: the text ends with a zero; the descriptor is freed after the pipe was made.
    unsafe {
        if ConvertStringSecurityDescriptorToSecurityDescriptorW(
            rules.as_ptr(),
            1,
            &mut descriptor,
            ptr::null_mut(),
        ) == 0
        {
            return Err(io::Error::last_os_error());
        }
        let attributes = SECURITY_ATTRIBUTES {
            nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: descriptor,
            bInheritHandle: 0,
        };
        let handle = CreateNamedPipeW(
            pipe.as_ptr(),
            PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE,
            PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
            1,
            64,
            64,
            0,
            &attributes,
        );
        LocalFree(descriptor);
        if handle == INVALID_HANDLE_VALUE {
            return Err(io::Error::last_os_error());
        }
        Ok(OwnedHandle::from_raw_handle(handle))
    }
}

/// One message per connection, until `stop`.
fn listen_for(pipe: OwnedHandle, shown: Sender<()>) {
    let handle = pipe.as_raw_handle();
    loop {
        let mut said = [0u8; 16];
        let mut read = 0;
        // SAFETY: the pipe lives until this returns; the buffer and its length match.
        let got = unsafe {
            let connected =
                ConnectNamedPipe(handle, ptr::null_mut()) != 0 || GetLastError() == ERROR_PIPE_CONNECTED;
            let got = connected
                && ReadFile(handle, said.as_mut_ptr(), said.len() as u32, &mut read, ptr::null_mut()) != 0;
            if got {
                let mut written = 0;
                WriteFile(handle, HEARD.as_ptr(), HEARD.len() as u32, &mut written, ptr::null_mut());
            }
            DisconnectNamedPipe(handle);
            got
        };
        match &said[..read as usize] {
            _ if !got => {}
            STOP => return,
            SHOW if shown.try_send(()).is_err() => return,
            _ => {}
        }
    }
}

/// Writes `what` to the first copy, which may be just starting.
fn tell(pipe: &[u16], what: &[u8]) -> io::Result<()> {
    let start = Instant::now();
    loop {
        // SAFETY: the name ends with a zero; the handle is owned at once.
        let handle = unsafe {
            let access = GENERIC_READ | GENERIC_WRITE;
            CreateFileW(pipe.as_ptr(), access, 0, ptr::null(), OPEN_EXISTING, 0, ptr::null_mut())
        };
        if handle != INVALID_HANDLE_VALUE {
            // SAFETY: a new handle that nothing else owns.
            let handle = unsafe { OwnedHandle::from_raw_handle(handle) };
            let (mut written, mut heard, mut read) = (0, [0u8; 1], 0);
            // SAFETY: the buffers and their lengths match.
            let ok = unsafe {
                let raw = handle.as_raw_handle();
                WriteFile(raw, what.as_ptr(), what.len() as u32, &mut written, ptr::null_mut()) != 0
                    && ReadFile(raw, heard.as_mut_ptr(), 1, &mut read, ptr::null_mut()) != 0
            };
            return if ok && heard == HEARD { Ok(()) } else { Err(io::Error::last_os_error()) };
        }
        let error = io::Error::last_os_error();
        if start.elapsed() > PATIENCE {
            return Err(error);
        }
        if error.raw_os_error() == Some(ERROR_PIPE_BUSY as i32) {
            // SAFETY: the name ends with a zero.
            unsafe { WaitNamedPipeW(pipe.as_ptr(), 500) };
        } else {
            thread::sleep(Duration::from_millis(50));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!("companion-instance-{name}-{}", std::process::id()))
    }

    fn first(claim: Claim) -> First {
        match claim {
            Claim::First(first) => first,
            Claim::Second => panic!("not the first copy"),
        }
    }

    fn wait(first: &First) -> bool {
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(5) {
            if first.shown.try_recv().is_ok() {
                return true;
            }
            thread::sleep(Duration::from_millis(10));
        }
        false
    }

    #[test]
    fn a_second_start_shows_the_first_and_ends() {
        let dir = folder("second");
        let one = first(claim(&dir).unwrap());
        assert!(matches!(claim(&dir).unwrap(), Claim::Second));
        assert!(wait(&one), "the first copy heard of it");
        assert!(matches!(claim(&dir).unwrap(), Claim::Second), "and again");
        assert!(wait(&one));
    }

    #[test]
    fn another_spelling_of_the_folder_is_the_same_folder() {
        let dir = folder("spelling");
        let _one = first(claim(&dir).unwrap());
        let other = format!("{}\\", dir.display().to_string().to_uppercase());
        assert!(matches!(claim(Path::new(&other)).unwrap(), Claim::Second));
    }

    #[test]
    fn two_data_folders_run_side_by_side() {
        let _one = first(claim(&folder("left")).unwrap());
        let _two = first(claim(&folder("right")).unwrap());
    }

    #[test]
    fn after_the_first_ends_the_next_start_is_first() {
        let dir = folder("after");
        drop(first(claim(&dir).unwrap()));
        let again = first(claim(&dir).unwrap());
        assert!(matches!(claim(&dir).unwrap(), Claim::Second));
        assert!(wait(&again));
    }

    #[test]
    fn the_user_is_read_from_the_service_pipe() {
        assert_eq!(sid(r"\\.\pipe\orole-daemon-S-1-5-21-1-2-3-1001-0a1b2c3d4e5f"), "S-1-5-21-1-2-3-1001");
    }
}
