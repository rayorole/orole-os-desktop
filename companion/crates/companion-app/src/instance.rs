//! One running copy per data folder: a named mutex says who is first, and a pipe of this user tells the first copy
//! to show its window. Both names hold the hash of the data folder, the same as the service's pipe.

use std::{
    io,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    path::Path,
    ptr,
    sync::Arc,
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use async_channel::{Receiver, Sender};
use windows_sys::Win32::{
    Foundation::{
        ERROR_ACCESS_DENIED, ERROR_ALREADY_EXISTS, ERROR_IO_PENDING, ERROR_PIPE_BUSY, ERROR_PIPE_CONNECTED,
        GENERIC_READ, GENERIC_WRITE, GetLastError, HANDLE, INVALID_HANDLE_VALUE, LocalFree, WAIT_OBJECT_0,
    },
    Security::{Authorization::ConvertStringSecurityDescriptorToSecurityDescriptorW, SECURITY_ATTRIBUTES},
    Storage::FileSystem::{
        CreateFileW, FILE_FLAG_FIRST_PIPE_INSTANCE, FILE_FLAG_OVERLAPPED, OPEN_EXISTING, PIPE_ACCESS_DUPLEX,
        ReadFile, SECURITY_ANONYMOUS, SECURITY_SQOS_PRESENT, WriteFile,
    },
    System::{
        IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED},
        Pipes::{
            ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, PIPE_READMODE_BYTE,
            PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_WAIT, WaitNamedPipeW,
        },
        Threading::{CreateEventW, CreateMutexW, SetEvent, WaitForMultipleObjects, WaitForSingleObject},
    },
    UI::WindowsAndMessaging::{ASFW_ANY, AllowSetForegroundWindow},
};

/// The only thing the pipe carries. The listener is stopped from inside this process, never through the pipe.
const SHOW: &[u8] = b"show";
/// The answer that it was heard. Until then the one who tells keeps the pipe open, so nothing is lost.
const HEARD: &[u8] = b"k";
/// How long a second copy waits for the first to listen, just after that one started.
const PATIENCE: Duration = Duration::from_secs(5);
/// A program on the pipe that is silent for so long is let go, so the next one can come in.
const QUIET_MS: u32 = 500;

/// The first copy for its data folder. Keep it for as long as the app runs.
pub struct First {
    _mutex: OwnedHandle,
    stop: Arc<OwnedHandle>,
    listening: Option<JoinHandle<()>>,
    /// Each message is a second start, which wants the window.
    pub shown: Receiver<()>,
    /// False when another program took the pipe's name: a second start then cannot bring this window back.
    pub reachable: bool,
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

/// A new event, set by hand.
fn event() -> io::Result<OwnedHandle> {
    // SAFETY: no name and no attributes; the handle is owned at once.
    let handle = unsafe { CreateEventW(ptr::null(), 1, 0, ptr::null()) };
    if handle.is_null() {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: a new handle that nothing else owns.
    Ok(unsafe { OwnedHandle::from_raw_handle(handle) })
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
    let stop = Arc::new(event()?);
    let listen = match serve(&pipe, &user) {
        Ok(listen) => listen,
        Err(error) if taken(&error) => {
            return Ok(Claim::First(First { _mutex: mutex, stop, listening: None, shown, reachable: false }));
        }
        Err(error) => return Err(error),
    };
    let stopped = stop.clone();
    let listening =
        thread::Builder::new().name("one copy".into()).spawn(move || listen_for(listen, &stopped, sender))?;
    Ok(Claim::First(First { _mutex: mutex, stop, listening: Some(listening), shown, reachable: true }))
}

/// Whether the pipe's name already belongs to someone.
fn taken(error: &io::Error) -> bool {
    [ERROR_ACCESS_DENIED, ERROR_PIPE_BUSY].iter().any(|code| error.raw_os_error() == Some(*code as i32))
}

/// The SID in `\\.\pipe\orole-daemon-<SID>-<hash>`.
fn sid(endpoint: &str) -> String {
    let rest = endpoint.trim_start_matches(r"\\.\pipe\orole-daemon-");
    rest.rsplit_once('-').map_or(rest, |(sid, _)| sid).to_owned()
}

impl Drop for First {
    /// The pipe is gone before the mutex is, so the next first copy can make it again.
    fn drop(&mut self) {
        // SAFETY: the event lives in `self`.
        unsafe { SetEvent(self.stop.as_raw_handle()) };
        if let Some(listening) = self.listening.take() {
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
            PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE | FILE_FLAG_OVERLAPPED,
            PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
            1,
            64,
            64,
            0,
            &attributes,
        );
        let error = io::Error::last_os_error();
        LocalFree(descriptor);
        if handle == INVALID_HANDLE_VALUE {
            return Err(error);
        }
        Ok(OwnedHandle::from_raw_handle(handle))
    }
}

/// One `show` per connection, until `stop` is set.
fn listen_for(pipe: OwnedHandle, stop: &OwnedHandle, shown: Sender<()>) {
    let Ok(done) = event() else { return };
    let io = Io { pipe: pipe.as_raw_handle(), stop: stop.as_raw_handle(), done: done.as_raw_handle() };
    while !io.stopped() {
        if io.connect() {
            let mut said = [0u8; 16];
            // SAFETY: the buffer outlives the read, which `wait` ends before it returns.
            let read = io.wait(QUIET_MS, |overlapped| unsafe {
                ReadFile(io.pipe, said.as_mut_ptr(), said.len() as u32, ptr::null_mut(), overlapped)
            });
            if read.is_some_and(|read| &said[..read as usize] == SHOW) {
                if shown.try_send(()).is_err() {
                    return;
                }
                // SAFETY: as above, for a constant.
                io.wait(QUIET_MS, |overlapped| unsafe {
                    WriteFile(io.pipe, HEARD.as_ptr(), HEARD.len() as u32, ptr::null_mut(), overlapped)
                });
                // Until the other side has read the answer and closed: letting go earlier throws the answer away.
                let mut rest = [0u8; 1];
                // SAFETY: as above.
                io.wait(QUIET_MS, |overlapped| unsafe {
                    ReadFile(io.pipe, rest.as_mut_ptr(), 1, ptr::null_mut(), overlapped)
                });
            }
        }
        // SAFETY: the pipe lives until this returns.
        unsafe { DisconnectNamedPipe(io.pipe) };
    }
}

/// The handles of the listener: its pipe, the stop from inside the process, and the end of each step.
struct Io {
    pipe: HANDLE,
    stop: HANDLE,
    done: HANDLE,
}

impl Io {
    fn stopped(&self) -> bool {
        // SAFETY: the event lives as long as the listener.
        unsafe { WaitForSingleObject(self.stop, 0) == WAIT_OBJECT_0 }
    }

    /// Waits for the next program, without end, until `stop`.
    fn connect(&self) -> bool {
        let mut overlapped = self.overlapped();
        // SAFETY: `overlapped` outlives the call, and `finish` ends it.
        let started = unsafe { ConnectNamedPipe(self.pipe, &mut overlapped) };
        // SAFETY: a connection made before the call is not pending.
        if started == 0 && unsafe { GetLastError() } == ERROR_PIPE_CONNECTED {
            return true;
        }
        self.finish(started, &mut overlapped, u32::MAX).is_some()
    }

    /// One read or write, given up after `limit_ms` or at `stop`. The bytes moved, or `None`.
    fn wait(&self, limit_ms: u32, start: impl FnOnce(*mut OVERLAPPED) -> i32) -> Option<u32> {
        let mut overlapped = self.overlapped();
        let started = start(&mut overlapped);
        self.finish(started, &mut overlapped, limit_ms)
    }

    fn overlapped(&self) -> OVERLAPPED {
        OVERLAPPED { hEvent: self.done, ..Default::default() }
    }

    /// Ends what `started`: it is complete or cancelled when this returns, so `overlapped` is free again.
    fn finish(&self, started: i32, overlapped: &mut OVERLAPPED, limit_ms: u32) -> Option<u32> {
        // SAFETY: the handles live as long as the listener, and `overlapped` is the one the step was given.
        unsafe {
            if started == 0 && GetLastError() != ERROR_IO_PENDING {
                return None;
            }
            if started == 0 {
                let events = [self.stop, self.done];
                if WaitForMultipleObjects(2, events.as_ptr(), 0, limit_ms) != WAIT_OBJECT_0 + 1 {
                    CancelIoEx(self.pipe, overlapped);
                }
            }
            let mut moved = 0;
            (GetOverlappedResult(self.pipe, overlapped, &mut moved, 1) != 0).then_some(moved)
        }
    }
}

/// Writes `what` to the first copy, which may be just starting.
fn tell(pipe: &[u16], what: &[u8]) -> io::Result<()> {
    let start = Instant::now();
    loop {
        // Whoever listens there cannot act as this user.
        let flags = SECURITY_SQOS_PRESENT | SECURITY_ANONYMOUS | FILE_FLAG_OVERLAPPED;
        // SAFETY: the name ends with a zero; the handle is owned at once.
        let handle = unsafe {
            let access = GENERIC_READ | GENERIC_WRITE;
            CreateFileW(pipe.as_ptr(), access, 0, ptr::null(), OPEN_EXISTING, flags, ptr::null_mut())
        };
        if handle != INVALID_HANDLE_VALUE {
            // SAFETY: a new handle that nothing else owns.
            let handle = unsafe { OwnedHandle::from_raw_handle(handle) };
            return say(&handle, what, PATIENCE.saturating_sub(start.elapsed()));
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

/// Writes `what` and waits for the answer, both within `left`: a program that took the name may never answer.
fn say(pipe: &OwnedHandle, what: &[u8], left: Duration) -> io::Result<()> {
    let (never, done) = (event()?, event()?);
    let io = Io { pipe: pipe.as_raw_handle(), stop: never.as_raw_handle(), done: done.as_raw_handle() };
    let end = Instant::now() + left;
    let left = || end.saturating_duration_since(Instant::now()).as_millis() as u32;
    let mut heard = [0u8; 1];
    // SAFETY: the buffers outlive the steps, which `wait` ends before it returns.
    let said = io.wait(left(), |overlapped| unsafe {
        WriteFile(io.pipe, what.as_ptr(), what.len() as u32, ptr::null_mut(), overlapped)
    });
    let answered = said.is_some()
        && io.wait(left(), |overlapped| unsafe {
            ReadFile(io.pipe, heard.as_mut_ptr(), 1, ptr::null_mut(), overlapped)
        }) == Some(1);
    if answered && heard == HEARD {
        Ok(())
    } else {
        Err(io::Error::new(io::ErrorKind::TimedOut, "the first copy did not answer"))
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

    /// Another program of the same user on the pipe.
    fn client(dir: &Path) -> OwnedHandle {
        let pipe = wide(&names(dir).unwrap().1);
        // SAFETY: the name ends with a zero; the handle is owned at once.
        let handle = unsafe {
            let access = GENERIC_READ | GENERIC_WRITE;
            CreateFileW(pipe.as_ptr(), access, 0, ptr::null(), OPEN_EXISTING, 0, ptr::null_mut())
        };
        assert_ne!(handle, INVALID_HANDLE_VALUE, "{}", io::Error::last_os_error());
        // SAFETY: a new handle that nothing else owns.
        unsafe { OwnedHandle::from_raw_handle(handle) }
    }

    #[test]
    fn stop_from_another_program_is_not_heard() {
        let dir = folder("stop");
        let one = first(claim(&dir).unwrap());
        let _ = tell(&wide(&names(&dir).unwrap().1), b"stop");
        assert!(matches!(claim(&dir).unwrap(), Claim::Second), "a second start still reaches the first");
        assert!(wait(&one));
    }

    #[test]
    fn a_program_that_says_nothing_does_not_block_the_next_start() {
        let dir = folder("silent");
        let one = first(claim(&dir).unwrap());
        let _silent = client(&dir);
        let start = Instant::now();
        assert!(matches!(claim(&dir).unwrap(), Claim::Second));
        assert!(wait(&one));
        assert!(start.elapsed() < Duration::from_secs(2), "{:?}", start.elapsed());
    }

    #[test]
    fn the_first_ends_at_once_while_a_program_holds_the_pipe() {
        let dir = folder("held");
        let one = first(claim(&dir).unwrap());
        let _held = client(&dir);
        let start = Instant::now();
        drop(one);
        assert!(start.elapsed() < Duration::from_millis(500), "{:?}", start.elapsed());
        drop(_held);
        assert!(matches!(claim(&dir).unwrap(), Claim::First(_)), "and the next start is first");
    }

    #[test]
    fn a_pipe_name_taken_by_another_program_still_starts_the_app() {
        let dir = folder("taken");
        let (_, pipe, user) = names(&dir).unwrap();
        let _squatter = serve(&wide(&pipe), &user).unwrap();
        let Claim::First(one) = claim(&dir).unwrap() else { panic!("not the first copy") };
        assert!(!one.reachable, "it knows a second start cannot reach it");
    }

    #[test]
    fn a_second_start_gives_up_on_a_program_that_takes_the_pipe_and_never_answers() {
        let dir = folder("squatted");
        let (_, pipe, user) = names(&dir).unwrap();
        let _squatter = serve(&wide(&pipe), &user).unwrap();
        let _one = first(claim(&dir).unwrap());
        let (said, heard) = std::sync::mpsc::channel();
        thread::spawn(move || said.send(claim(&dir).map(|_| ())));
        let answer = heard.recv_timeout(PATIENCE + Duration::from_secs(2));
        assert!(matches!(answer, Ok(Err(_))), "{answer:?}");
    }

    #[test]
    fn the_user_is_read_from_the_service_pipe() {
        assert_eq!(sid(r"\\.\pipe\orole-daemon-S-1-5-21-1-2-3-1001-0a1b2c3d4e5f"), "S-1-5-21-1-2-3-1001");
    }
}
