// RecovMe — Copyright © 2026 Dhan Denvert Asuncion
// SPDX-License-Identifier: GPL-3.0-or-later (with additional terms: see NOTICE.md)
use std::path::{Path, PathBuf};
use std::process::Command;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
/// Other programs go first when the processor is busy.
#[cfg(windows)]
const BELOW_NORMAL_PRIORITY_CLASS: u32 = 0x0000_4000;

/// A Command that never flashes a console window on Windows.
pub fn cmd(program: &str) -> Command {
    #[allow(unused_mut)]
    let mut c = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(CREATE_NO_WINDOW);
    }
    c
}

/// Like `cmd`, for the hours of searching: the computer stays usable meanwhile.
/// (On a Mac the scan's script does the same with `nice`.)
#[cfg(windows)]
pub fn cmd_in_background(program: &str) -> Command {
    use std::os::windows::process::CommandExt;
    let mut c = cmd(program);
    c.creation_flags(CREATE_NO_WINDOW | BELOW_NORMAL_PRIORITY_CLASS);
    c
}

/// Run a command and return stdout as a String (Err with stderr on failure).
pub fn run_capture(program: &str, args: &[&str]) -> Result<String, String> {
    let out = cmd(program)
        .args(args)
        .output()
        .map_err(|e| format!("Could not run {program}: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "{program} failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(String::from_utf8_lossy(&out.stdout).to_string())
}

/// Quote a string for /bin/sh using single quotes.
pub fn shq(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

pub fn human_size(bytes: u64) -> String {
    const UNITS: [&str; 6] = ["B", "KB", "MB", "GB", "TB", "PB"];
    let mut v = bytes as f64;
    let mut i = 0;
    while v >= 1000.0 && i < UNITS.len() - 1 {
        v /= 1000.0;
        i += 1;
    }
    if i == 0 {
        format!("{bytes} B")
    } else if v >= 100.0 {
        format!("{v:.0} {}", UNITS[i])
    } else {
        format!("{v:.1} {}", UNITS[i])
    }
}

/// Make a string safe to use as a file or folder name on every OS.
pub fn safe_name(s: &str) -> String {
    let cleaned: String = s
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '-',
            c if c.is_control() => '-',
            c => c,
        })
        .collect();
    let t = cleaned.trim().trim_matches('.').to_string();
    if t.is_empty() {
        "Drive".to_string()
    } else {
        t.chars().take(60).collect()
    }
}

/// Run a command, giving up (and killing it) after `limit`. Output is read on
/// separate threads so a chatty program can't fill the pipe and stall.
pub fn output_with_timeout(
    mut c: Command,
    limit: std::time::Duration,
) -> Result<std::process::Output, String> {
    use std::io::Read;
    use std::process::Stdio;
    let mut child = c
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    let mut out = child.stdout.take();
    let mut err = child.stderr.take();
    let t_out = std::thread::spawn(move || {
        let mut v = Vec::new();
        if let Some(o) = out.as_mut() {
            let _ = o.read_to_end(&mut v);
        }
        v
    });
    let t_err = std::thread::spawn(move || {
        let mut v = Vec::new();
        if let Some(e) = err.as_mut() {
            let _ = e.read_to_end(&mut v);
        }
        v
    });
    let started = std::time::Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break s,
            Ok(None) if started.elapsed() > limit => {
                let _ = child.kill();
                let _ = child.wait();
                return Err("timed out".into());
            }
            Ok(None) => std::thread::sleep(std::time::Duration::from_millis(50)),
            Err(e) => return Err(e.to_string()),
        }
    };
    Ok(std::process::Output {
        status,
        stdout: t_out.join().unwrap_or_default(),
        stderr: t_err.join().unwrap_or_default(),
    })
}

/// Makes a new folder that only this user can open (macOS, Linux: mode 700).
/// Refuses a name that already exists, links included, so nothing planted
/// in its place is ever written through.
pub fn make_private_dir(p: &Path) -> std::io::Result<()> {
    #[allow(unused_mut)]
    let mut b = std::fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        b.mode(0o700);
    }
    b.create(p)
}

/// Windows writes resolved paths as \\?\C:\… or \\?\UNC\server\…; the plain
/// form (C:\…, \\server\…) is what everything else compares against.
pub fn plain_path(p: &Path) -> PathBuf {
    let s = p.to_string_lossy();
    if let Some(rest) = s.strip_prefix(r"\\?\UNC\") {
        PathBuf::from(format!(r"\\{rest}"))
    } else if let Some(rest) = s.strip_prefix(r"\\?\") {
        PathBuf::from(rest)
    } else {
        p.to_path_buf()
    }
}

/// Windows' own System32 folder, as Windows itself reports it (never from an
/// environment variable, which other programs can change).
#[cfg(windows)]
pub fn system32() -> PathBuf {
    use std::os::windows::ffi::OsStringExt;
    #[link(name = "kernel32")]
    extern "system" {
        fn GetSystemDirectoryW(buffer: *mut u16, size: u32) -> u32;
    }
    let mut buf = [0u16; 520];
    let n = unsafe { GetSystemDirectoryW(buf.as_mut_ptr(), buf.len() as u32) } as usize;
    if n > 0 && n < buf.len() {
        PathBuf::from(std::ffi::OsString::from_wide(&buf[..n]))
    } else {
        PathBuf::from(r"C:\Windows\System32")
    }
}

/// Windows PowerShell, which every Windows 10 and 11 has, by its full path.
#[cfg(windows)]
pub fn powershell() -> String {
    system32().join(r"WindowsPowerShell\v1.0\powershell.exe").to_string_lossy().into_owned()
}

/// Whether a scan may start after trying to close its results folder: not when
/// the folder had to be closed (see `FolderGuard`) and couldn't be.
#[cfg_attr(not(windows), allow(dead_code))]
fn may_go_on(needed: bool, closed: bool) -> Result<(), &'static str> {
    if needed && !closed {
        Err("RecovMe couldn't protect the results folder from changes by other programs, so the scan didn't start. \
Please try again. If it keeps happening, choose a save folder on another drive.")
    } else {
        Ok(())
    }
}

/// Keeps a results folder closed while the scan writes into it.
///
/// On Windows RecovMe runs as administrator, so a folder the user's other
/// programs can change would let them steer its writes (a folder swapped for
/// a link to somewhere else). While the guard lives, the folder is held open so
/// that neither it nor a folder above it can be renamed or replaced, and only
/// administrators and the system can change what is inside; the user can read
/// it. If that can't be done on a drive that keeps permissions, the scan
/// doesn't start. Afterwards the folder takes the save folder's permissions
/// again, as any new folder there would, and the user who started the scan
/// keeps full control.
/// On macOS and Linux the folder is made private when it is created
/// (`make_private_dir`), and the engines' runner checks it itself.
pub struct FolderGuard {
    #[cfg(windows)]
    dir: PathBuf,
    #[cfg(windows)]
    sid: Option<String>,
    #[cfg(windows)]
    _handle: std::fs::File,
}

impl FolderGuard {
    #[cfg(not(windows))]
    pub fn lock(_dir: &Path) -> Result<FolderGuard, String> {
        Ok(FolderGuard {})
    }

    #[cfg(windows)]
    pub fn lock(dir: &Path) -> Result<FolderGuard, String> {
        use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
        const FILE_SHARE_READ: u32 = 0x1;
        const FILE_SHARE_WRITE: u32 = 0x2;
        const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
        const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
        const CHANGED: &str = "The save folder changed while RecovMe was preparing it. Please try again.";
        // Open without sharing the right to rename or delete it, and without
        // following a link: what is checked below is what stays in place.
        let handle = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
            .open(dir)
            .map_err(|e| format!("Can't use the save folder: {e}"))?;
        let real_dir = handle
            .metadata()
            .is_ok_and(|m| m.is_dir() && m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0);
        if !real_dir {
            return Err(CHANGED.into());
        }
        // A drive without permissions (FAT, exFAT) has nothing to close and no
        // links to follow, and a network folder can't lead back into this
        // computer's own folders. On any other drive the folder must be
        // closed, or the scan doesn't start.
        let keeps = win_acl::keeps_permissions(&handle);
        let real = std::fs::canonicalize(dir).map(|p| plain_path(&p)).unwrap_or_else(|_| dir.to_path_buf());
        let network = real.to_string_lossy().starts_with(r"\\");
        let sid = if keeps { win_acl::user_sid() } else { None };
        let closed = sid.as_deref().is_some_and(|s| {
            win_acl::icacls(
                dir,
                &[
                    "/inheritance:r",
                    "/grant:r",
                    "*S-1-5-32-544:(OI)(CI)F",
                    "*S-1-5-18:(OI)(CI)F",
                    &format!("*{s}:(OI)(CI)RX"),
                ],
            )
        });
        let guard = FolderGuard { dir: dir.to_path_buf(), sid, _handle: handle };
        if let Err(e) = may_go_on(keeps && !network, closed) {
            drop(guard);
            return Err(e.into());
        }
        // Made a moment ago: nothing may have been put in it before it was closed.
        if !std::fs::read_dir(dir).is_ok_and(|mut it| it.next().is_none()) {
            drop(guard);
            return Err(CHANGED.into());
        }
        Ok(guard)
    }
}

impl Drop for FolderGuard {
    fn drop(&mut self) {
        #[cfg(windows)]
        if let Some(s) = &self.sid {
            win_acl::icacls(&self.dir, &["/inheritance:e", "/grant:r", &format!("*{s}:(OI)(CI)F"), "/C"]);
        }
    }
}

#[cfg(windows)]
mod win_acl {
    use std::path::{Path, PathBuf};

    fn system_tool(name: &str) -> PathBuf {
        super::system32().join(name)
    }

    /// The account this app runs as ("S-1-5-21-…").
    pub fn user_sid() -> Option<String> {
        let out = super::cmd(&system_tool("whoami.exe").to_string_lossy())
            .args(["/user", "/fo", "csv", "/nh"])
            .output()
            .ok()?;
        let text = String::from_utf8_lossy(&out.stdout).to_string();
        super::sid_from_whoami(&text)
    }

    /// Changes the folder's permissions; true when Windows says it worked.
    pub fn icacls(dir: &Path, args: &[&str]) -> bool {
        super::cmd(&system_tool("icacls.exe").to_string_lossy())
            .arg(dir)
            .args(args)
            .arg("/Q")
            .output()
            .is_ok_and(|o| o.status.success())
    }

    /// Whether the drive holding this open folder keeps permissions (NTFS,
    /// ReFS), unlike FAT and exFAT. When Windows can't say, it counts as yes.
    pub fn keeps_permissions(f: &std::fs::File) -> bool {
        use std::os::windows::io::{AsRawHandle, RawHandle};
        #[link(name = "kernel32")]
        extern "system" {
            fn GetVolumeInformationByHandleW(
                file: RawHandle,
                volume_name: *mut u16,
                volume_name_size: u32,
                serial: *mut u32,
                max_component: *mut u32,
                flags: *mut u32,
                fs_name: *mut u16,
                fs_name_size: u32,
            ) -> i32;
        }
        const FILE_PERSISTENT_ACLS: u32 = 0x0000_0008;
        let mut flags = 0u32;
        let ok = unsafe {
            GetVolumeInformationByHandleW(
                f.as_raw_handle(),
                std::ptr::null_mut(),
                0,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                &mut flags,
                std::ptr::null_mut(),
                0,
            )
        };
        ok == 0 || flags & FILE_PERSISTENT_ACLS != 0
    }
}

/// The SID in `whoami /user /fo csv /nh` output: "pc\name","S-1-5-21-…".
#[cfg_attr(not(windows), allow(dead_code))]
fn sid_from_whoami(text: &str) -> Option<String> {
    let sid = text.trim().rsplit(',').next()?.trim().trim_matches('"').to_string();
    let ok = sid.starts_with("S-1-") && sid.len() > 6 && sid[4..].chars().all(|c| c.is_ascii_digit() || c == '-');
    ok.then_some(sid)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_sid_and_plain_paths() {
        assert_eq!(
            sid_from_whoami("\"desktop-1\\\\ann\",\"S-1-5-21-111-222-333-1001\"\r\n").as_deref(),
            Some("S-1-5-21-111-222-333-1001")
        );
        assert_eq!(sid_from_whoami("\"x\",\"S-1-5-21-1 & calc\""), None);
        assert_eq!(sid_from_whoami(""), None);
        assert_eq!(plain_path(Path::new(r"\\?\E:\Photos")), PathBuf::from(r"E:\Photos"));
        assert_eq!(plain_path(Path::new(r"\\?\UNC\nas\share")), PathBuf::from(r"\\nas\share"));
        assert_eq!(plain_path(Path::new("/Users/ann")), PathBuf::from("/Users/ann"));
    }

    #[test]
    fn a_scan_never_starts_with_an_open_results_folder_where_it_matters() {
        assert!(may_go_on(true, false).is_err());
        assert!(may_go_on(true, true).is_ok());
        // FAT, exFAT and network folders: nothing to close.
        assert!(may_go_on(false, false).is_ok());
    }

    #[cfg(windows)]
    #[test]
    fn a_results_folder_is_closed_while_scanning_and_given_back() {
        let base = std::env::temp_dir().join(format!("recovme-guard-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        // Something was put in it before it could be closed: refused.
        let used = base.join("used");
        make_private_dir(&used).unwrap();
        std::fs::write(used.join("x.txt"), b"x").unwrap();
        assert!(FolderGuard::lock(&used).is_err());
        // A new, empty folder can't be moved away while the scan runs...
        let dir = base.join("new");
        make_private_dir(&dir).unwrap();
        let guard = FolderGuard::lock(&dir).expect("the results folder should be closed");
        assert!(std::fs::rename(&dir, base.join("moved")).is_err());
        // ...and is free again afterwards.
        drop(guard);
        let moved = base.join("moved");
        std::fs::rename(&dir, &moved).unwrap();
        std::fs::write(moved.join("after.txt"), b"ok").unwrap();
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn a_private_folder_is_new_and_closed() {
        let p = std::env::temp_dir().join(format!("recovme-private-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        make_private_dir(&p).unwrap();
        // A name that already exists is refused, never reused.
        assert!(make_private_dir(&p).is_err());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&p).unwrap().permissions().mode() & 0o777, 0o700);
        }
        let _ = std::fs::remove_dir_all(&p);
    }
}
