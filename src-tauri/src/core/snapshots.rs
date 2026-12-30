// RecovMe — Copyright © 2026 Dhan Denvert Asuncion
// SPDX-License-Identifier: GPL-3.0-or-later (with additional terms: see NOTICE.md)
//! Windows' saved copies of a drive (Volume Shadow Copies). System Restore,
//! Windows Backup and many backup apps make them. A file deleted after such a
//! copy was made is still whole inside it, with its name and its folder, even
//! on an SSD that has wiped the original.
//!
//! RecovMe only reads saved copies: it never makes, changes or deletes one.
//! What it brings back are the files that are in a saved copy but are no longer
//! on the drive: not in the same place, and (as far as a quick look can tell)
//! not moved or renamed either. Folders that hold Windows itself, installed
//! programs and app caches are left out: what disappears there is the system's
//! own housekeeping, not anyone's files.

use serde::Serialize;
use std::collections::HashSet;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SavedCopy {
    /// Drive letter of the volume it is a copy of ("C").
    pub letter: String,
    /// Where Windows serves it (\\?\GLOBALROOT\Device\HarddiskVolumeShadowCopy3).
    pub device: String,
    /// When it was made, in local time ("2026-12-12 10:10").
    pub made: String,
    /// The same moment in seconds since 1970, for sorting.
    pub stamp: i64,
}

impl SavedCopy {
    /// The folder at the top of the saved copy.
    pub fn root(&self) -> PathBuf {
        PathBuf::from(format!("{}\\", self.device))
    }
}

/// Drive letter of a mount point such as "E:\" or "E:".
pub fn letter_of(mount: &str) -> Option<char> {
    let mut c = mount.chars();
    let l = c.next()?;
    (l.is_ascii_alphabetic() && c.next() == Some(':')).then(|| l.to_ascii_uppercase())
}

/// The saved copies Windows keeps of the volumes mounted at `mounts`, newest first.
pub fn list(mounts: &[String]) -> Vec<SavedCopy> {
    let mut letters: Vec<char> = mounts.iter().filter_map(|m| letter_of(m)).collect();
    letters.sort_unstable();
    letters.dedup();
    if letters.is_empty() {
        return Vec::new();
    }
    #[cfg(windows)]
    {
        let mut v = parse(&win::query(&letters));
        v.retain(|c| c.letter.chars().next().is_some_and(|l| letters.contains(&l)));
        v.sort_by(|a, b| b.stamp.cmp(&a.stamp));
        v
    }
    #[cfg(not(windows))]
    {
        Vec::new()
    }
}

/// Reads PowerShell's answer: one object or a list of them. Anything that is
/// not plainly a saved copy's device is dropped, since it will be read from.
pub fn parse(json: &str) -> Vec<SavedCopy> {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(json.trim()) else { return Vec::new() };
    let items = match v {
        serde_json::Value::Array(a) => a,
        o @ serde_json::Value::Object(_) => vec![o],
        _ => Vec::new(),
    };
    let text = |o: &serde_json::Value, k: &str| o.get(k).and_then(|x| x.as_str()).unwrap_or("").to_string();
    items
        .iter()
        .filter_map(|o| {
            let device = text(o, "Dev");
            let n = device.strip_prefix(r"\\?\GLOBALROOT\Device\HarddiskVolumeShadowCopy")?;
            if n.is_empty() || !n.chars().all(|c| c.is_ascii_digit()) {
                return None;
            }
            let letter = letter_of(&text(o, "Letter"))?.to_string();
            let made = text(o, "Made").chars().filter(|c| c.is_ascii_digit() || matches!(c, '-' | ':' | ' ')).take(16).collect();
            let stamp = o.get("Stamp").and_then(|x| x.as_i64()).unwrap_or(0);
            Some(SavedCopy { letter, device, made, stamp })
        })
        .collect()
}

#[cfg(windows)]
mod win {
    /// Asks Windows (WMI) for the saved copies of the given volumes. The letters
    /// are plain A–Z, checked before they get here.
    pub fn query(letters: &[char]) -> String {
        let want: Vec<String> = letters.iter().filter(|c| c.is_ascii_alphabetic()).map(|c| format!("'{c}:'")).collect();
        let script = format!(
            r#"$ErrorActionPreference='SilentlyContinue'
$want=@({})
$out=@(foreach ($v in @(Get-CimInstance Win32_Volume | Where-Object {{ $want -contains $_.DriveLetter }})) {{
  foreach ($s in @(Get-CimInstance Win32_ShadowCopy | Where-Object {{ $_.VolumeName -eq $v.DeviceID }})) {{
    [pscustomobject]@{{ Letter="$($v.DriveLetter)"; Dev="$($s.DeviceObject)"; Made=$s.InstallDate.ToString('yyyy-MM-dd HH:mm'); Stamp=([DateTimeOffset]$s.InstallDate).ToUnixTimeSeconds() }}
  }}
}})
ConvertTo-Json -InputObject $out -Compress"#,
            want.join(",")
        );
        super::super::util::run_capture(
            &super::super::util::powershell(),
            &["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", &script],
        )
        .unwrap_or_default()
    }
}

/// Folders that hold Windows itself, installed programs and app caches.
pub(crate) fn skipped_folder(rel: &Path) -> bool {
    const TOP: [&str; 24] = [
        "windows",
        "program files",
        "program files (x86)",
        "programdata",
        "$recycle.bin",
        "system volume information",
        "recovery",
        "$winreagent",
        "perflogs",
        "windows.old",
        "$windows.~bt",
        "$windows.~ws",
        "$sysreset",
        "$getcurrent",
        "config.msi",
        "msocache",
        "boot",
        "documents and settings",
        "onedrivetemp",
        "$extend",
        "intel",
        "amd",
        "nvidia",
        "drivers",
    ];
    const ANYWHERE: [&str; 5] = ["appdata", "$recycle.bin", "system volume information", "node_modules", "__pycache__"];
    let mut parts = rel.components().map(|c| c.as_os_str().to_string_lossy().to_lowercase());
    let Some(first) = parts.next() else { return false };
    TOP.contains(&first.as_str()) || std::iter::once(first).chain(parts).any(|p| ANYWHERE.contains(&p.as_str()))
}

/// Windows' own files at the top of a drive.
fn skipped_file(rel: &Path) -> bool {
    const TOP_FILES: [&str; 7] =
        ["pagefile.sys", "hiberfil.sys", "swapfile.sys", "dumpstack.log", "dumpstack.log.tmp", "bootmgr", "bootnxt"];
    rel.components().count() == 1
        && TOP_FILES.contains(&rel.to_string_lossy().to_lowercase().as_str())
}

/// The file is gone from the drive (not merely unreadable right now).
fn missing(p: &Path) -> bool {
    matches!(fs::symlink_metadata(p), Err(e) if e.kind() == ErrorKind::NotFound)
}

/// What the progress display reads while files are copied.
#[derive(Default)]
pub struct Counters {
    /// Files looked at in the saved copies.
    pub looked: AtomicU64,
    /// Deleted files brought back.
    pub found: AtomicU64,
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Outcome {
    pub copied: u64,
    pub bytes: u64,
    /// Files left out because the same file is still on the drive, elsewhere
    /// or under another name (moved or renamed, not lost).
    pub moved: u64,
    /// Files that could not be read or written.
    pub failed: u64,
    /// Copying stopped because the save drive was nearly full.
    pub full: bool,
    pub stopped: bool,
}

/// Room kept free on the save drive.
const RESERVE: u64 = 1 << 30;

/// One saved copy to look through.
pub struct Source {
    /// The top folder of the saved copy.
    pub root: PathBuf,
    /// The same volume as it is now.
    pub live: PathBuf,
    /// Where its files go.
    pub dest: PathBuf,
}

/// Copies the files that are in a saved copy but no longer in the same place on
/// the live volume. `sources` come newest first: a file found in a newer copy
/// is not copied again from an older one. `keep` says which files are wanted
/// (by their path inside the copy), `still_there` whether the same file is
/// still on the drive somewhere else (given its full path and size), and
/// `room_left` how much space the save drive has left.
pub fn bring_back(
    sources: &[Source],
    keep: &dyn Fn(&Path) -> bool,
    still_there: &mut dyn FnMut(&Path, u64) -> bool,
    stop: &dyn Fn() -> bool,
    room_left: &dyn Fn() -> Option<u64>,
    counters: &Counters,
) -> Outcome {
    let mut out = Outcome::default();
    let mut done: HashSet<(PathBuf, String)> = HashSet::new();
    for src in sources {
        let walk = walkdir::WalkDir::new(&src.root)
            .follow_links(false)
            .into_iter()
            .filter_entry(|e| {
                e.depth() == 0
                    || !e.file_type().is_dir()
                    || !skipped_folder(e.path().strip_prefix(&src.root).unwrap_or(e.path()))
            });
        for e in walk.filter_map(|e| e.ok()) {
            if !e.file_type().is_file() {
                continue; // folders, and links (never followed out of the copy)
            }
            if stop() {
                out.stopped = true;
                return out;
            }
            counters.looked.fetch_add(1, Ordering::Relaxed);
            let Ok(rel) = e.path().strip_prefix(&src.root) else { continue };
            let rel = rel.to_path_buf();
            if skipped_file(&rel) || !keep(&rel) {
                continue;
            }
            let key = (src.live.clone(), rel.to_string_lossy().to_lowercase());
            if done.contains(&key) || !missing(&src.live.join(&rel)) {
                continue;
            }
            let size = e.metadata().map(|m| m.len()).unwrap_or(0);
            if size > 0 && still_there(e.path(), size) {
                done.insert(key);
                out.moved += 1;
                continue;
            }
            if room_left().is_some_and(|free| free < size.saturating_add(RESERVE)) {
                out.full = true;
                return out;
            }
            let dest = super::organize::unique(src.dest.join(&rel));
            let copied = dest
                .parent()
                .map_or(Ok(()), fs::create_dir_all)
                .and_then(|_| fs::copy(e.path(), &dest));
            match copied {
                Ok(n) => {
                    done.insert(key);
                    out.copied += 1;
                    out.bytes += n;
                    counters.found.fetch_add(1, Ordering::Relaxed);
                }
                Err(_) => {
                    let _ = fs::remove_file(&dest);
                    out.failed += 1;
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!("recovme-snap-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&p);
        fs::create_dir_all(&p).unwrap();
        p
    }

    fn put(root: &Path, rel: &str, body: &str) {
        let p = root.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, body).unwrap();
    }

    #[test]
    fn reads_powershells_answer() {
        let one = r#"{"Letter":"C:","Dev":"\\\\?\\GLOBALROOT\\Device\\HarddiskVolumeShadowCopy3","Made":"2026-12-12 10:10","Stamp":1797066600}"#;
        let v = parse(one);
        assert_eq!(v.len(), 1);
        assert_eq!(v[0].letter, "C");
        assert_eq!(v[0].device, r"\\?\GLOBALROOT\Device\HarddiskVolumeShadowCopy3");
        assert_eq!(v[0].root(), PathBuf::from(r"\\?\GLOBALROOT\Device\HarddiskVolumeShadowCopy3\"));
        assert_eq!(v[0].made, "2026-12-12 10:10");
        let two = format!("[{one},{}]", one.replace("Copy3", "Copy4"));
        assert_eq!(parse(&two).len(), 2);
        assert!(parse("[]").is_empty());
        assert!(parse("").is_empty());
        // Only a saved copy's device is ever read from.
        assert!(parse(&one.replace("HarddiskVolumeShadowCopy3", "HarddiskVolume3")).is_empty());
        assert!(parse(&one.replace("Copy3", "Copy3\\\\..\\\\x")).is_empty());
        assert!(parse(&one.replace("\"C:\"", "\"C:; rm\"")).len() == 1); // letter_of only takes "C"
    }

    #[test]
    fn brings_back_only_what_was_deleted() {
        let snap = tmp("a-snap");
        let live = tmp("a-live");
        let dest = tmp("a-dest");
        put(&snap, "Users/Ann/Pictures/beach.jpg", "photo");
        put(&snap, "Users/Ann/Documents/kept.docx", "still here");
        put(&live, "Users/Ann/Documents/kept.docx", "still here");
        put(&snap, "Users/Ann/AppData/Local/cache.jpg", "cache");
        put(&snap, "Windows/Temp/old.jpg", "system");
        put(&snap, "Program Files/App/logo.png", "program");
        put(&snap, "pagefile.sys", "swap");
        put(&snap, "Users/Ann/notes.xyz", "unwanted kind");
        let src = [Source { root: snap.clone(), live: live.clone(), dest: dest.clone() }];
        let keep = |rel: &Path| rel.extension().is_some_and(|e| e != "xyz");
        let c = Counters::default();
        let o = bring_back(&src, &keep, &mut |_, _| false, &|| false, &|| None, &c);
        assert_eq!((o.copied, o.failed, o.full, o.stopped), (1, 0, false, false));
        assert_eq!(fs::read_to_string(dest.join("Users/Ann/Pictures/beach.jpg")).unwrap(), "photo");
        assert!(!dest.join("Users/Ann/Documents/kept.docx").exists());
        assert!(!dest.join("Users/Ann/AppData").exists());
        assert!(!dest.join("Windows").exists());
        assert!(!dest.join("pagefile.sys").exists());
        assert_eq!(c.found.load(Ordering::Relaxed), 1);
        for d in [snap, live, dest] {
            let _ = fs::remove_dir_all(d);
        }
    }

    #[test]
    fn newest_copy_wins_and_nothing_is_overwritten() {
        let newer = tmp("b-new");
        let older = tmp("b-old");
        let live = tmp("b-live");
        let dest = tmp("b-dest");
        put(&newer, "Docs/report.pdf", "version 2");
        put(&older, "Docs/report.pdf", "version 1");
        put(&older, "Docs/old.pdf", "only in the older copy");
        put(&dest, "Docs/report.pdf", "something already there");
        let src = [
            Source { root: newer.clone(), live: live.clone(), dest: dest.clone() },
            Source { root: older.clone(), live: live.clone(), dest: dest.clone() },
        ];
        let o = bring_back(&src, &|_| true, &mut |_, _| false, &|| false, &|| None, &Counters::default());
        assert_eq!(o.copied, 2);
        // The file already in the results folder is untouched; the copy gets its own name.
        assert_eq!(fs::read_to_string(dest.join("Docs/report.pdf")).unwrap(), "something already there");
        assert_eq!(fs::read_to_string(dest.join("Docs/report (2).pdf")).unwrap(), "version 2");
        assert_eq!(fs::read_to_string(dest.join("Docs/old.pdf")).unwrap(), "only in the older copy");
        for d in [newer, older, live, dest] {
            let _ = fs::remove_dir_all(d);
        }
    }

    #[test]
    fn stops_when_the_save_drive_is_full_or_asked() {
        let snap = tmp("c-snap");
        let live = tmp("c-live");
        let dest = tmp("c-dest");
        put(&snap, "a.jpg", "x");
        let src = [Source { root: snap.clone(), live: live.clone(), dest: dest.clone() }];
        let o = bring_back(&src, &|_| true, &mut |_, _| false, &|| false, &|| Some(RESERVE / 2), &Counters::default());
        assert!(o.full && o.copied == 0);
        let o = bring_back(&src, &|_| true, &mut |_, _| false, &|| true, &|| None, &Counters::default());
        assert!(o.stopped && o.copied == 0);
        for d in [snap, live, dest] {
            let _ = fs::remove_dir_all(d);
        }
    }

    #[test]
    fn moved_or_renamed_files_are_not_brought_back() {
        let snap = tmp("d-snap");
        let live = tmp("d-live");
        let dest = tmp("d-dest");
        put(&snap, "Photos/old-name.jpg", "same picture");
        put(&live, "Photos/2026/new-name.jpg", "same picture");
        put(&snap, "Photos/gone.jpg", "deleted picture");
        let src = [Source { root: snap.clone(), live: live.clone(), dest: dest.clone() }];
        let mut on_drive = crate::core::organize::OnDrive::index(&[live.clone()], &|_| false);
        let o = bring_back(&src, &|_| true, &mut |p, size| on_drive.has(p, size), &|| false, &|| None, &Counters::default());
        assert_eq!((o.copied, o.moved), (1, 1));
        assert!(dest.join("Photos/gone.jpg").exists());
        assert!(!dest.join("Photos/old-name.jpg").exists());
        for d in [snap, live, dest] {
            let _ = fs::remove_dir_all(d);
        }
    }

    #[test]
    fn letters_and_skips() {
        assert_eq!(letter_of("e:\\"), Some('E'));
        assert_eq!(letter_of("E:"), Some('E'));
        assert_eq!(letter_of("/Volumes/E"), None);
        assert_eq!(letter_of("1:"), None);
        assert!(skipped_folder(Path::new("Windows")));
        assert!(skipped_folder(Path::new("Users/Ann/AppData")));
        assert!(skipped_folder(Path::new("Program Files (x86)/App")));
        assert!(!skipped_folder(Path::new("Users/Ann/Documents")));
        assert!(!skipped_folder(Path::new("Photos/Windows")));
        assert!(skipped_file(Path::new("hiberfil.sys")));
        assert!(!skipped_file(Path::new("Users/hiberfil.sys")));
    }
}
