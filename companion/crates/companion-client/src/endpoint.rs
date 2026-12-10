//! Where the daemon keeps its data and listens, as in `internal/paths` and `internal/ipc/transport_windows.go`.

use std::{
    env,
    ffi::OsString,
    fs, io,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    path::{Path, PathBuf, absolute},
    ptr,
};

use sha2::{Digest, Sha256};
use windows_sys::Win32::{
    Foundation::LocalFree,
    Security::{
        Authorization::ConvertSidToStringSidW, GetTokenInformation, TOKEN_QUERY, TOKEN_USER, TokenUser,
    },
    System::Threading::{GetCurrentProcess, OpenProcessToken},
};

/// The data folder of this user, or `OROLE_HOME`. It is created when it does not exist.
pub fn data_dir() -> io::Result<PathBuf> {
    let dir = choose_dir(|name| env::var_os(name))?;
    fs::create_dir_all(&dir)?;
    Ok(dir)
}

fn choose_dir(var: impl Fn(&str) -> Option<OsString>) -> io::Result<PathBuf> {
    let var = |name| var(name).filter(|value| !value.is_empty()).map(PathBuf::from);
    let dir = var("OROLE_HOME")
        .or_else(|| Some(var("LOCALAPPDATA")?.join("Orole")))
        .or_else(|| Some(var("USERPROFILE")?.join("AppData\\Local\\Orole")))
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "Windows gives no folder for app data."))?;
    full_path(&dir)
}

/// The name of the pipe of the daemon that uses this data folder.
pub fn endpoint(dir: &Path) -> io::Result<String> {
    Ok(format!(r"\\.\pipe\orole-daemon-{}-{}", user_sid()?, folder_hash(dir)?))
}

fn folder_hash(dir: &Path) -> io::Result<String> {
    let dir = full_path(dir)?;
    // Go lowers each character to one other; only `İ` has a second one in Rust.
    let lower: String = dir.to_string_lossy().chars().filter_map(|c| c.to_lowercase().next()).collect();
    Ok(Sha256::digest(lower)[..6].iter().map(|byte| format!("{byte:02x}")).collect())
}

/// Go's `filepath.Abs`: like [`absolute`], but without the `\` at the end of a folder.
pub(crate) fn full_path(dir: &Path) -> io::Result<PathBuf> {
    let path = absolute(dir)?;
    match path.to_str().and_then(|text| text.strip_suffix('\\')) {
        Some(trimmed) if path.parent().is_some() => Ok(trimmed.into()),
        _ => Ok(path),
    }
}

fn user_sid() -> io::Result<String> {
    let check = |ok: i32| if ok == 0 { Err(io::Error::last_os_error()) } else { Ok(()) };
    // SAFETY: every pointer is valid for its call, and the two results are freed exactly once.
    unsafe {
        let mut token = ptr::null_mut();
        check(OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token))?;
        let token = OwnedHandle::from_raw_handle(token);
        // Holds a TOKEN_USER and the longest SID behind it (68 bytes); u64 for its alignment.
        let mut buffer = [0_u64; 16];
        let mut length = 0;
        check(GetTokenInformation(
            token.as_raw_handle(),
            TokenUser,
            buffer.as_mut_ptr().cast(),
            size_of_val(&buffer) as u32,
            &mut length,
        ))?;
        let user = &*buffer.as_ptr().cast::<TOKEN_USER>();
        let mut text = ptr::null_mut();
        check(ConvertSidToStringSidW(user.User.Sid, &mut text))?;
        let length = (0..).take_while(|&at| *text.add(at) != 0).count();
        let sid = String::from_utf16_lossy(std::slice::from_raw_parts(text, length));
        LocalFree(text.cast());
        Ok(sid)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn endpoint_matches_go() {
        let fixtures = concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures/endpoints.json");
        let fixtures: serde_json::Value = serde_json::from_slice(&fs::read(fixtures).unwrap()).unwrap();
        let sid = user_sid().unwrap();
        assert!(sid.starts_with("S-1-5-"), "{sid}");
        let folders = fixtures["folders"].as_array().unwrap();
        assert!(folders.len() >= 10);
        for folder in folders {
            let (dir, hash) = (folder["dir"].as_str().unwrap(), folder["hash"].as_str().unwrap());
            let name = fixtures["pipe"].as_str().unwrap().replace("<SID>", &sid).replace("<hash>", hash);
            assert_eq!(endpoint(Path::new(dir)).unwrap(), name, "{dir}");
        }
    }

    /// What Go 1.27 gives for folders that are not in the fixtures.
    #[test]
    fn roots_and_devices_match_go() {
        for (dir, hash) in [
            (r"C:\", "3dc8472eaebe"),
            ("c:/", "3dc8472eaebe"),
            (r"\\s\sh", "894b7bdd7b3c"),
            (r"\\s\sh\", "1d5f69e8360b"),
            (r"\\s\sh\x\..\..\y\", "065c1d53d92d"),
            (r"\\?\C:\Orole\", "e4c55700c942"),
            (r"\\?\C:\", "738f6446f4df"),
            (r"\\.\C:\Orole\", "269d23ed0224"),
            (r"\\?\UNC\s\sh\x\", "d0dab9f155a8"),
            (r"C:\a \b. \c\ ", "9758021de169"),
            (r"C:\ẞ\Σ", "6f7bc8e878cc"),
        ] {
            assert_eq!(folder_hash(Path::new(dir)).unwrap(), hash, "{dir}");
        }
        let here = folder_hash(&env::current_dir().unwrap().join("x")).unwrap();
        assert_eq!(folder_hash(Path::new(r"y\..\X\")).unwrap(), here);
    }

    #[test]
    fn data_folder_follows_the_environment() {
        let chosen = |set: &[(&str, &str)]| {
            let dir =
                choose_dir(|name| set.iter().find(|(key, _)| *key == name).map(|(_, value)| value.into()));
            dir.map(|dir| dir.to_str().unwrap().to_owned())
        };
        let all = [("OROLE_HOME", r"D:\x\..\dev\"), ("LOCALAPPDATA", r"C:\L"), ("USERPROFILE", r"C:\U")];
        assert_eq!(chosen(&all).unwrap(), r"D:\dev");
        assert_eq!(chosen(&all[1..]).unwrap(), r"C:\L\Orole");
        assert_eq!(chosen(&all[2..]).unwrap(), r"C:\U\AppData\Local\Orole");
        assert_eq!(chosen(&[("OROLE_HOME", ""), ("LOCALAPPDATA", r"C:\L")]).unwrap(), r"C:\L\Orole");
        assert!(chosen(&[]).is_err());
    }
}
