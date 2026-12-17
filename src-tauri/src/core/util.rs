// RecovMe — Copyright © 2026 Dhan Denvert Asuncion
// SPDX-License-Identifier: GPL-3.0-or-later (with additional terms: see NOTICE.md)
use std::path::{Path, PathBuf};
use std::process::Command;

/// A Command that never flashes a console window on Windows.
pub fn cmd(program: &str) -> Command {
    #[allow(unused_mut)]
    let mut c = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        c.creation_flags(CREATE_NO_WINDOW);
    }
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

/// Keeps a results folder closed while the scan writes into it.
///
/// On Windows RecovMe runs as administrator, so a folder the user's other
/// programs can change would let them steer its writes (a folder swapped for
/// a link to somewhere else). While the guard lives, the folder is held open so
/// that neither it nor a folder above it can be renamed or replaced, and only
/// administrators and the system can change what is inside; the user can read
/// it. Afterwards the folder takes the save folder's permissions again, as any
/// new folder there would, and the user who started the scan keeps full control.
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
        let sid = win_acl::user_sid();
        if let Some(s) = &sid {
            win_acl::icacls(
                dir,
                &[
                    "/inheritance:r",
                    "/grant:r",
                    "*S-1-5-32-544:(OI)(CI)F",
                    "*S-1-5-18:(OI)(CI)F",
                    &format!("*{s}:(OI)(CI)RX"),
                ],
            );
        }
        let guard = FolderGuard { dir: dir.to_path_buf(), sid, _handle: handle };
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
        let root = std::env::var_os("SystemRoot").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
        root.join("System32").join(name)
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

    pub fn icacls(dir: &Path, args: &[&str]) {
        let _ = super::cmd(&system_tool("icacls.exe").to_string_lossy()).arg(dir).args(args).arg("/Q").output();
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
