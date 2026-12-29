// RecovMe — Copyright © 2026 Dhan Denvert Asuncion
// SPDX-License-Identifier: GPL-3.0-or-later (with additional terms: see NOTICE.md)
//! Turns raw engine output into a tidy folder:
//!   Original names/…      Quick Scan results with their real names and folders
//!   Photos/2024-07/2024-07-12 14.33.02.jpg   (renamed by the date the photo was taken)
//!   Videos/MP4/…  Audio/MP3/…  Documents/PDF/…  Archives/ZIP/…  Other/…
//! Duplicates are removed (size first, then BLAKE3 only when sizes collide),
//! empty files are dropped, tiny embedded thumbnails are set aside, files whose
//! content the drive already wiped (all zeros) are set aside, and only the kinds
//! of file the user asked for are kept. Files found by name in old folders
//! (see `fatnames`) join the Quick Scan results, and a damaged camera RAW photo
//! gives up the full-size JPEG picture it carries inside.

use super::categories::{category_of, folder_name, has_exif, is_structure, previewable, ORDER};
use super::fatnames::NAMES_DIR;
use super::health::{self, Report, Status};
use super::progress::is_engine_report;
use super::types::{CategoryCount, FoundFile, Summary};
use chrono::{Datelike, NaiveDateTime};
use std::collections::HashMap;
use std::fs;
use std::io::{BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

pub struct OrgOptions {
    pub skip_small: bool,
    pub dedupe: bool,
    pub rename_photos: bool,
    /// "photos", "videos", … or "everything".
    pub categories: Vec<String>,
    /// Where the scanned drive is mounted. When set, recovered files that are
    /// identical to a file still on the drive are left out (they were never lost).
    pub existing_roots: Vec<PathBuf>,
    /// Read each file's structure and set damaged ones aside (see `health`).
    pub check_health: bool,
    /// Set system and cache files aside.
    pub hide_clutter: bool,
    /// Folders already holding whole, named files (Windows' saved copies): the
    /// scans' copies of the same files are left out as duplicates.
    pub recovered_roots: Vec<PathBuf>,
}

impl OrgOptions {
    pub(crate) fn wants(&self, cat: &str) -> bool {
        self.categories.is_empty()
            || self.categories.iter().any(|c| c == "everything" || c == cat)
    }
}

/// Image files smaller than this are almost always thumbnails embedded in other files.
const SMALL_IMAGE_BYTES: u64 = 25 * 1024;
pub const ORIGINAL_NAMES: &str = "Original names";
const SMALL_FOLDER: &str = "_Small images (probably thumbnails)";
pub const ERASED_FOLDER: &str = "_Empty files (erased by the drive)";
pub const PARTIAL_FOLDER: &str = "_Partly damaged (may open with parts missing)";
pub const BROKEN_FOLDER: &str = "_Cannot be opened";
const CLUTTER_FOLDER: &str = "_System and cache files";
/// Files that couldn't be sorted (a name too long for the save drive, a file
/// another program holds open). They are kept, never deleted.
pub const UNSORTED_FOLDER: &str = "_Not sorted";
const DAMAGED_LIST: &str = "Damaged files.txt";
/// Added to the name of the picture saved from inside a damaged RAW photo.
pub const FROM_RAW: &str = " (from RAW)";
/// The picture inside a RAW photo is only saved when it is at least this big
/// on its longer side (smaller ones are thumbnails, not a copy of the photo).
const MIN_INNER_SIDE: u32 = 640;
/// Pictures no bigger than this on their longer side are previews, not photos.
const SMALL_IMAGE_SIDE: u32 = 320;

/// Quick Scan puts files whose folder is gone in "$OrphanFiles".
fn is_orphan(rel: &Path) -> bool {
    rel.components().any(|c| c.as_os_str() == "$OrphanFiles")
}

/// The "._name" files a Mac adds to cards and sticks, told by their content:
/// a deleted one may have lost the start of its name (_IMG_0001.JPG,
/// _NOT~3.TXT), and Deep Scan finds them without any. They are no photos, so
/// they must not count as damaged ones.
fn is_apple_double(p: &Path) -> bool {
    let mut head = [0u8; 8];
    fs::File::open(p).and_then(|mut f| f.read_exact(&mut head)).is_ok() && head == [0, 5, 0x16, 7, 0, 2, 0, 0]
}

/// A Mac's own log of changes on a card (.fseventsd), when that folder's name is
/// gone: 16 hex digits for a name, and packed with gzip.
fn is_mac_change_log(p: &Path) -> bool {
    let name = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let mut head = [0u8; 3];
    name.len() == 16
        && name.bytes().all(|b| b.is_ascii_hexdigit())
        && fs::File::open(p).and_then(|mut f| f.read_exact(&mut head)).is_ok()
        && head == [0x1f, 0x8b, 8]
}

/// Files the system or an app made for itself, which nobody wants back: Finder
/// and Explorer settings, thumbnail caches, search indexes. The Trash and the
/// Recycle Bin are not in this list: what is in them is exactly what was lost.
pub fn is_clutter(rel: &Path) -> bool {
    const FOLDERS: [&str; 7] = [
        "system volume information",
        ".spotlight-v100",
        ".fseventsd",
        ".temporaryitems",
        ".documentrevisions-v100",
        ".thumbnails",
        "$extend",
    ];
    const FILES: [&str; 7] = [
        ".ds_store",
        "thumbs.db",
        "ehthumbs.db",
        "desktop.ini",
        "indexervolumeguid",
        "wpsettings.dat",
        "fseventsd-uuid",
    ];
    let mut parts: Vec<String> =
        rel.components().map(|c| c.as_os_str().to_string_lossy().to_ascii_lowercase()).collect();
    let Some(name) = parts.pop() else { return false };
    name.starts_with("._") || FILES.contains(&name.as_str()) || parts.iter().any(|d| FOLDERS.contains(&d.as_str()))
}

/// Keeps the health check's findings: counts for the summary and one line per
/// damaged file for the list saved next to the results.
#[derive(Default)]
struct Damage {
    lines: Vec<String>,
}

impl Damage {
    /// Where a damaged file goes, or None when the file is fine or wasn't checked.
    fn folder(rep: &Report) -> Option<&'static str> {
        match rep.status {
            Status::Partial => Some(PARTIAL_FOLDER),
            Status::Broken => Some(BROKEN_FOLDER),
            Status::Fine | Status::Unchecked => None,
        }
    }
    fn note(&mut self, session: &Path, dest: &Path, rep: &Report, summary: &mut Summary) {
        match rep.status {
            Status::Partial => summary.partly_damaged += 1,
            _ => summary.cant_open += 1,
        }
        if self.lines.len() < 20_000 {
            let shown = dest.strip_prefix(session).unwrap_or(dest).to_string_lossy().to_string();
            let how_much = match (rep.status, rep.percent) {
                (Status::Partial, Some(p)) => format!(" (about {p}% of it comes before the damage)"),
                _ => String::new(),
            };
            self.lines.push(format!("{shown}\n    {}{how_much}", rep.reason));
        }
    }
    fn save(&self, session: &Path) {
        if self.lines.is_empty() {
            return;
        }
        let mut t = String::from(
            "RecovMe: damaged files\n======================\n\n\
RecovMe read the structure of each recovered file. These did not pass and were set aside.\n\
\"Partly damaged\" files may still open with parts missing. Files that passed can still have\n\
damage only the eye can see, so open the important ones.\n\n",
        );
        for l in &self.lines {
            t.push_str(l);
            t.push_str("\n");
        }
        let _ = fs::write(session.join(DAMAGED_LIST), t);
    }
}

/// True when every byte is 0x00 (or every byte 0xFF): what an SSD returns for
/// space it has already wiped (TRIM). Small files are read fully, big ones sampled.
fn is_blank(p: &Path, size: u64) -> bool {
    use std::io::{Seek, SeekFrom};
    let Ok(mut f) = fs::File::open(p) else { return false };
    const CHUNK: usize = 64 * 1024;
    let mut buf = vec![0u8; CHUNK];
    let mut fill: Option<u8> = None;
    let mut uniform = |data: &[u8]| -> bool {
        let Some(&first) = data.first() else { return true };
        if first != 0x00 && first != 0xFF {
            return false;
        }
        if *fill.get_or_insert(first) != first {
            return false;
        }
        data.iter().all(|&b| b == first)
    };
    if size <= 8 * 1024 * 1024 {
        loop {
            let n = match f.read(&mut buf) {
                Ok(0) => return true,
                Ok(n) => n,
                Err(_) => return false,
            };
            if !uniform(&buf[..n]) {
                return false;
            }
        }
    }
    for at in [0, size / 3, size * 2 / 3, size.saturating_sub(CHUNK as u64)] {
        if f.seek(SeekFrom::Start(at)).is_err() {
            return false;
        }
        let n = f.read(&mut buf).unwrap_or(0);
        if !uniform(&buf[..n]) {
            return false;
        }
    }
    true
}

type Hash = [u8; 32];

fn full_hash(p: &Path) -> Option<Hash> {
    let f = fs::File::open(p).ok()?;
    let mut h = blake3::Hasher::new();
    let mut r = BufReader::with_capacity(1 << 20, f);
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = r.read(&mut buf).ok()?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Some(*h.finalize().as_bytes())
}

/// Two-stage duplicate finder: files only get hashed when another file has the same size.
#[derive(Default)]
struct Deduper {
    by_size: HashMap<u64, Vec<(PathBuf, Option<Hash>)>>,
}

impl Deduper {
    fn is_duplicate(&mut self, candidate: &Path, size: u64) -> (bool, Option<Hash>) {
        let Some(entries) = self.by_size.get_mut(&size) else { return (false, None) };
        let Some(ch) = full_hash(candidate) else { return (false, None) };
        for (p, h) in entries.iter_mut() {
            if h.is_none() {
                *h = full_hash(p);
            }
            if *h == Some(ch) {
                return (true, Some(ch));
            }
        }
        (false, Some(ch))
    }
    fn add(&mut self, path: PathBuf, size: u64, hash: Option<Hash>) {
        self.by_size.entry(size).or_default().push((path, hash));
    }
}

/// The files still on the scanned drive, to tell a recovered file that was
/// never lost: sizes first, contents compared only when a size matches.
pub(crate) struct OnDrive(Deduper);

impl OnDrive {
    /// `skip_dir` leaves folders out of the index (by their path under a root).
    pub(crate) fn index(roots: &[PathBuf], skip_dir: &dyn Fn(&Path) -> bool) -> OnDrive {
        OnDrive(index_existing(roots, skip_dir))
    }
    pub(crate) fn has(&mut self, p: &Path, size: u64) -> bool {
        !self.0.by_size.is_empty() && self.0.is_duplicate(p, size).0
    }
}

/// Sizes of the files still on the scanned drive (hashed later, only on a size match).
/// Capped so a huge drive can't stall the end of a scan.
fn index_existing(roots: &[PathBuf], skip_dir: &dyn Fn(&Path) -> bool) -> Deduper {
    const SKIP: [&str; 6] = [
        ".Spotlight-V100",
        ".fseventsd",
        ".DocumentRevisions-V100",
        ".TemporaryItems",
        "System Volume Information",
        ".recovme",
    ];
    let mut idx = Deduper::default();
    let started = std::time::Instant::now();
    let mut n = 0u32;
    for root in roots.iter().filter(|r| r.is_dir()) {
        let walk = walkdir::WalkDir::new(root)
            .same_file_system(true)
            .into_iter()
            .filter_entry(|e| {
                !SKIP.iter().any(|s| e.file_name() == *s)
                    && !(e.depth() > 0
                        && e.file_type().is_dir()
                        && skip_dir(e.path().strip_prefix(root).unwrap_or(e.path())))
            });
        for e in walk.filter_map(|e| e.ok()) {
            if !e.file_type().is_file() {
                continue;
            }
            if let Ok(m) = e.metadata() {
                if m.len() > 0 {
                    idx.add(e.into_path(), m.len(), None);
                }
            }
            n += 1;
            if n >= 400_000 || started.elapsed().as_secs() > 60 {
                return idx;
            }
        }
    }
    idx
}

/// The kinds shown by name on the results screen, in this order. Photos are shown as pictures.
const FIND_KINDS: [&str; 4] = ["videos", "audio", "documents", "archives"];
const FINDS_PER_KIND: usize = 3;

/// A few files to show by name: those that kept their own name first, then the biggest.
#[derive(Default)]
struct Finds(Vec<(bool, u64, &'static str, PathBuf)>);

impl Finds {
    fn add(&mut self, named: bool, size: u64, cat: &'static str, p: &Path) {
        if !FIND_KINDS.contains(&cat) {
            return;
        }
        self.0.push((named, size, cat, p.to_path_buf()));
        // Only the best of a kind are kept: a drive can hold a million files.
        let same: Vec<usize> = (0..self.0.len()).filter(|i| self.0[*i].2 == cat).collect();
        if same.len() > FINDS_PER_KIND {
            if let Some(last) = same.into_iter().min_by_key(|i| (self.0[*i].0, self.0[*i].1)) {
                self.0.swap_remove(last);
            }
        }
    }

    fn list(mut self) -> Vec<FoundFile> {
        let kind = |cat: &str| FIND_KINDS.iter().position(|k| *k == cat);
        self.0.sort_by(|a, b| kind(a.2).cmp(&kind(b.2)).then((b.0, b.1).cmp(&(a.0, a.1))));
        self.0
            .into_iter()
            .map(|(_, size, cat, p)| FoundFile {
                name: p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default(),
                path: p.to_string_lossy().to_string(),
                category: cat.to_string(),
                size,
            })
            .collect()
    }
}

fn ext_of(p: &Path) -> String {
    p.extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default()
}

/// When a photo or video was taken, read from inside the file itself (the
/// drive's own dates are lost once a file is deleted or the drive formatted):
/// EXIF for photos, the movie header for MP4/MOV-style videos.
fn content_date(p: &Path, ext: &str) -> Option<NaiveDateTime> {
    if has_exif(ext) {
        photo_date(p)
    } else if matches!(ext, "mp4" | "mov" | "m4v" | "3gp" | "3g2" | "mj2") {
        video_date(p)
    } else {
        None
    }
}

fn plausible(dt: NaiveDateTime) -> Option<NaiveDateTime> {
    (1990..=2100).contains(&dt.year()).then_some(dt)
}

/// "2024:07:12 14:33:02" from EXIF (already local camera time).
fn photo_date(p: &Path) -> Option<NaiveDateTime> {
    let f = fs::File::open(p).ok()?;
    let mut r = BufReader::new(f);
    let exif = exif::Reader::new().read_from_container(&mut r).ok()?;
    let field = exif
        .get_field(exif::Tag::DateTimeOriginal, exif::In::PRIMARY)
        .or_else(|| exif.get_field(exif::Tag::DateTimeDigitized, exif::In::PRIMARY))
        .or_else(|| exif.get_field(exif::Tag::DateTime, exif::In::PRIMARY))?;
    let raw = match &field.value {
        exif::Value::Ascii(v) => String::from_utf8_lossy(v.first()?).to_string(),
        _ => return None,
    };
    let raw = raw.get(0..19)?;
    plausible(NaiveDateTime::parse_from_str(raw, "%Y:%m:%d %H:%M:%S").ok()?)
}

/// Creation time from the MP4/MOV movie header (moov → mvhd), stored as
/// seconds since 1904 in UTC; returned in this computer's local time.
fn video_date(p: &Path) -> Option<NaiveDateTime> {
    use std::io::{Seek, SeekFrom};
    let mut f = fs::File::open(p).ok()?;
    let len = f.metadata().ok()?.len();
    let mut find = |start: u64, end: u64, name: &[u8; 4]| -> Option<(u64, u64)> {
        let mut pos = start;
        for _ in 0..4096 {
            if pos + 8 > end {
                return None;
            }
            f.seek(SeekFrom::Start(pos)).ok()?;
            let mut h = [0u8; 8];
            f.read_exact(&mut h).ok()?;
            let size32 = u32::from_be_bytes([h[0], h[1], h[2], h[3]]) as u64;
            let (hdr, size) = match size32 {
                1 => {
                    let mut b = [0u8; 8];
                    f.read_exact(&mut b).ok()?;
                    (16, u64::from_be_bytes(b))
                }
                0 => (8, end - pos),
                n => (8, n),
            };
            if size < hdr || pos + size > end {
                return None;
            }
            if &h[4..8] == name {
                return Some((pos + hdr, pos + size));
            }
            pos += size;
        }
        None
    };
    let moov = find(0, len, b"moov")?;
    let mvhd = find(moov.0, moov.1, b"mvhd")?;
    f.seek(SeekFrom::Start(mvhd.0)).ok()?;
    let mut b = [0u8; 12];
    f.read_exact(&mut b).ok()?;
    let secs_1904 = if b[0] == 1 {
        u64::from_be_bytes([b[4], b[5], b[6], b[7], b[8], b[9], b[10], b[11]])
    } else {
        u32::from_be_bytes([b[4], b[5], b[6], b[7]]) as u64
    };
    let unix = secs_1904.checked_sub(2_082_844_800)? as i64;
    let utc = chrono::DateTime::from_timestamp(unix, 0)?;
    plausible(utc.with_timezone(&chrono::Local).naive_local())
}

fn month_folder(dt: NaiveDateTime) -> String {
    dt.format("%Y-%m").to_string()
}

fn date_name(dt: NaiveDateTime) -> String {
    dt.format("%Y-%m-%d %H.%M.%S").to_string()
}

/// Gives the recovered file its original "created" and "modified" dates, so
/// Finder, Explorer and photo apps sort it by when it was taken, not by today.
fn set_file_dates(p: &Path, dt: NaiveDateTime) {
    use chrono::TimeZone;
    let Some(local) = chrono::Local.from_local_datetime(&dt).earliest() else { return };
    let Ok(secs) = u64::try_from(local.timestamp()) else { return };
    let when = std::time::UNIX_EPOCH + std::time::Duration::from_secs(secs);
    let times = fs::FileTimes::new().set_accessed(when).set_modified(when);
    #[cfg(target_os = "macos")]
    let times = {
        use std::os::macos::fs::FileTimesExt;
        times.set_created(when)
    };
    #[cfg(windows)]
    let times = {
        use std::os::windows::fs::FileTimesExt;
        times.set_created(when)
    };
    if let Ok(f) = fs::OpenOptions::new().write(true).open(p) {
        let _ = f.set_times(times);
    }
}

/// A damaged camera RAW photo often still holds a whole, full-size JPEG copy of
/// the picture. It is saved next to the RAW (the RAW itself is not changed),
/// and its path is returned.
fn save_inner_picture(raw: &Path) -> Option<PathBuf> {
    let (at, len, _) = health::inner_picture(raw, MIN_INNER_SIDE)?;
    let stem = raw.file_stem()?.to_string_lossy().to_string();
    let out = unique(raw.with_file_name(format!("{stem}{FROM_RAW}.jpg")));
    let mut src = fs::File::open(raw).ok()?;
    src.seek(SeekFrom::Start(at)).ok()?;
    let mut dst = fs::OpenOptions::new().write(true).create_new(true).open(&out).ok()?;
    let copied = std::io::copy(&mut src.take(len), &mut dst).ok();
    drop(dst);
    if copied != Some(len) {
        let _ = fs::remove_file(&out);
        return None;
    }
    Some(out)
}

pub(crate) fn unique(dest: PathBuf) -> PathBuf {
    if !dest.exists() {
        return dest;
    }
    let stem = dest.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    let ext = dest.extension().map(|s| format!(".{}", s.to_string_lossy())).unwrap_or_default();
    let parent = dest.parent().map(|p| p.to_path_buf()).unwrap_or_default();
    for i in 2..100_000 {
        let c = parent.join(format!("{stem} ({i}){ext}"));
        if !c.exists() {
            return c;
        }
    }
    dest
}

pub(crate) fn move_file(src: &Path, dest: &Path) -> std::io::Result<()> {
    if let Some(p) = dest.parent() {
        fs::create_dir_all(p)?;
    }
    match fs::rename(src, dest) {
        Ok(()) => Ok(()),
        Err(_) => {
            fs::copy(src, dest)?;
            fs::remove_file(src)
        }
    }
}

pub fn organize(
    session: &Path,
    work: &Path,
    opts: &OrgOptions,
    progress: &dyn Fn(u64, u64),
) -> Summary {
    let quick_dir = work.join("quick");
    let deep_dir = work.join("deep");
    let names_dir = work.join(NAMES_DIR);

    // Quick Scan's files first, then those found by name in old folders (so a
    // file both found is kept once, from Quick Scan). What Quick Scan found
    // without its folder comes last: after a format that is everything, often
    // under a short name (LETTE~3.DOC), and the old folders have the full one.
    let files_in = |dir: &Path, old: bool| -> Vec<(PathBuf, PathBuf, bool)> {
        walkdir::WalkDir::new(dir)
            .sort_by_file_name()
            .into_iter()
            .filter_map(|e| e.ok())
            .filter(|e| e.file_type().is_file())
            .map(|e| {
                let p = e.into_path();
                let rel = p.strip_prefix(dir).unwrap_or(&p).to_path_buf();
                (p, rel, old)
            })
            .collect()
    };
    let (orphans, mut quick_files): (Vec<_>, Vec<_>) =
        files_in(&quick_dir, false).into_iter().partition(|(_, rel, _)| is_orphan(rel));
    let named = files_in(&names_dir, true);
    let any_named = !named.is_empty();
    quick_files.extend(named);
    quick_files.extend(orphans);
    let mut deep_files: Vec<PathBuf> = walkdir::WalkDir::new(&deep_dir)
        .sort_by_file_name()
        .into_iter()
        .filter_map(|e| e.ok())
        .filter(|e| e.file_type().is_file() && !is_engine_report(&e.file_name().to_string_lossy()))
        .map(|e| e.into_path())
        .collect();
    deep_files.sort();
    let total = (quick_files.len() + deep_files.len()) as u64;

    let mut dedupe = Deduper::default();
    let mut existing = index_existing(&opts.existing_roots, &|_| false);
    let mut counts: HashMap<&'static str, (u64, u64)> = HashMap::new();
    let mut summary = Summary {
        session_dir: session.to_string_lossy().to_string(),
        original_names_path: session.join(ORIGINAL_NAMES).to_string_lossy().to_string(),
        ..Default::default()
    };
    summary.partly_damaged_path = session.join(PARTIAL_FOLDER).to_string_lossy().to_string();
    summary.cant_open_path = session.join(BROKEN_FOLDER).to_string_lossy().to_string();
    let mut damage = Damage::default();
    let inspect = |p: &Path, ext: &str| -> Report {
        if opts.check_health {
            health::inspect(p, ext)
        } else {
            Report::unchecked()
        }
    };
    let mut photos_for_preview: Vec<(u64, PathBuf)> = Vec::new();
    let mut finds = Finds::default();
    let mut done = 0u64;

    // 0) Files brought back from Windows' saved copies are whole and named
    // already: copies of them that the scans find again are left out.
    let mut saved = Deduper::default();
    for root in &opts.recovered_roots {
        for e in walkdir::WalkDir::new(root).into_iter().filter_map(|e| e.ok()) {
            if !e.file_type().is_file() {
                continue;
            }
            let size = e.metadata().map(|m| m.len()).unwrap_or(0);
            let p = e.into_path();
            let ext = ext_of(&p);
            if category_of(&ext) == "photos" && previewable(&ext) && size >= SMALL_IMAGE_BYTES {
                photos_for_preview.push((size, p.clone()));
            }
            if size > 0 {
                finds.add(true, size, category_of(&ext), &p);
                saved.add(p, size, None);
            }
        }
    }

    // 1) Quick Scan results keep their real names and folder structure, and so
    // do the files found in old folders.
    let orig_root = session.join(ORIGINAL_NAMES);
    // Files without a folder are only compared with those that have one, never
    // with each other: the first of two could be the one with the short name.
    let mut no_folder: Vec<(PathBuf, u64)> = Vec::new();
    for (src, rel, old) in quick_files {
        done += 1;
        if done % 200 == 0 {
            progress(done, total);
        }
        let size = fs::metadata(&src).map(|m| m.len()).unwrap_or(0);
        if size == 0 || !opts.wants(category_of(&ext_of(&src))) {
            let _ = fs::remove_file(&src);
            continue;
        }
        if opts.dedupe && !saved.by_size.is_empty() && saved.is_duplicate(&src, size).0 {
            let _ = fs::remove_file(&src);
            summary.duplicates_removed += 1;
            continue;
        }
        let orphan = any_named && is_orphan(&rel);
        if (old || orphan) && opts.dedupe && dedupe.is_duplicate(&src, size).0 {
            let _ = fs::remove_file(&src);
            summary.duplicates_removed += 1;
            continue;
        }
        if is_blank(&src, size) {
            // Name survived but the drive already erased the content (typical on SSDs).
            if move_file(&src, &unique(session.join(ERASED_FOLDER).join(&rel))).is_ok() {
                summary.erased += 1;
            }
            continue;
        }
        if opts.hide_clutter && (is_clutter(&rel) || is_apple_double(&src) || is_mac_change_log(&src)) {
            if move_file(&src, &unique(session.join(CLUTTER_FOLDER).join(&rel))).is_ok() {
                summary.clutter += 1;
            }
            continue;
        }
        // A name can outlive its content: the space may hold something else now.
        let rep = inspect(&src, &ext_of(&src));
        if rep.status != Status::Unchecked {
            summary.health_checked += 1;
        }
        if let Some(folder) = Damage::folder(&rep) {
            if rep.status == Status::Partial && health::is_raw(&ext_of(&src)) {
                if let Some(pic) = save_inner_picture(&src) {
                    let name = pic.file_name().map(PathBuf::from).unwrap_or_default();
                    let dest = unique(orig_root.join(&rel).with_file_name(name));
                    let pic_size = fs::metadata(&pic).map(|m| m.len()).unwrap_or(0);
                    if move_file(&pic, &dest).is_ok() {
                        if let Some(dt) = content_date(&dest, "jpg") {
                            set_file_dates(&dest, dt);
                        }
                        if opts.dedupe {
                            // Deep Scan often finds the same RAW again.
                            if orphan {
                                no_folder.push((dest.clone(), pic_size));
                            } else {
                                dedupe.add(dest.clone(), pic_size, None);
                            }
                        }
                        summary.raw_pictures += 1;
                        summary.original_names += 1;
                        summary.total_bytes += pic_size;
                        photos_for_preview.push((pic_size, dest));
                    } else {
                        let _ = fs::remove_file(&pic);
                    }
                }
            }
            let dest = unique(session.join(folder).join(ORIGINAL_NAMES).join(&rel));
            if move_file(&src, &dest).is_ok() {
                damage.note(session, &dest, &rep, &mut summary);
            }
            continue;
        }
        let dest = unique(orig_root.join(rel));
        if move_file(&src, &dest).is_ok() {
            if let Some(dt) = content_date(&dest, &ext_of(&dest)) {
                set_file_dates(&dest, dt);
            }
            if opts.dedupe {
                // Hashed lazily, only if a Deep Scan file turns up with the same size.
                if orphan {
                    no_folder.push((dest.clone(), size));
                } else {
                    dedupe.add(dest.clone(), size, None);
                }
            }
            summary.original_names += 1;
            if old {
                summary.old_names += 1;
            }
            summary.total_bytes += size;
            let ext = ext_of(&dest);
            finds.add(true, size, category_of(&ext), &dest);
            if category_of(&ext) == "photos" && previewable(&ext) && size >= SMALL_IMAGE_BYTES {
                photos_for_preview.push((size, dest));
            }
        }
    }
    for (p, size) in no_folder {
        dedupe.add(p, size, None);
    }

    // 2) Deep Scan results get sorted, renamed and de-duplicated.
    // Pictures saved from inside damaged RAW photos, sorted after the loop.
    let mut from_raw: Vec<PathBuf> = Vec::new();
    for src in deep_files {
        done += 1;
        if done % 200 == 0 {
            progress(done, total);
        }
        let size = fs::metadata(&src).map(|m| m.len()).unwrap_or(0);
        if size == 0 || is_structure(&ext_of(&src)) || !opts.wants(category_of(&ext_of(&src))) {
            let _ = fs::remove_file(&src);
            continue;
        }
        if !existing.by_size.is_empty() && existing.is_duplicate(&src, size).0 {
            let _ = fs::remove_file(&src);
            summary.still_on_drive += 1;
            continue;
        }
        let mut hash = None;
        if opts.dedupe && !saved.by_size.is_empty() && saved.is_duplicate(&src, size).0 {
            let _ = fs::remove_file(&src);
            summary.duplicates_removed += 1;
            continue;
        }
        if opts.dedupe {
            let (dup, h) = dedupe.is_duplicate(&src, size);
            if dup {
                let _ = fs::remove_file(&src);
                summary.duplicates_removed += 1;
                continue;
            }
            hash = h;
        }
        let ext = ext_of(&src);
        let cat = category_of(&ext);
        let name = src.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        let cat_dir = session.join(folder_name(cat));
        if opts.hide_clutter && is_apple_double(&src) {
            if move_file(&src, &unique(session.join(CLUTTER_FOLDER).join(&name))).is_ok() {
                summary.clutter += 1;
            }
            continue;
        }
        let rep = inspect(&src, &ext);
        if rep.status != Status::Unchecked {
            summary.health_checked += 1;
        }
        // A preview is small in bytes, or small in pixels (read from its header).
        let tiny = rep.dims.is_some_and(|(w, h)| w.max(h) <= SMALL_IMAGE_SIDE);
        let small = opts.skip_small
            && cat == "photos"
            && (tiny
                || (size < SMALL_IMAGE_BYTES
                    && matches!(ext.as_str(), "jpg" | "jpeg" | "png" | "gif" | "bmp" | "ico")));
        if let Some(folder) = Damage::folder(&rep).filter(|_| !small) {
            if rep.status == Status::Partial && health::is_raw(&ext) {
                from_raw.extend(save_inner_picture(&src));
            }
            let dest = unique(session.join(folder).join(folder_name(cat)).join(&name));
            if move_file(&src, &dest).is_ok() {
                if opts.dedupe {
                    dedupe.add(dest.clone(), size, hash);
                }
                damage.note(session, &dest, &rep, &mut summary);
            }
            continue;
        }
        let dated = if matches!(cat, "photos" | "videos") { content_date(&src, &ext) } else { None };
        let dest = if small {
            summary.small_set_aside += 1;
            cat_dir.join(SMALL_FOLDER).join(&name)
        } else if cat == "photos" || (cat == "videos" && opts.rename_photos && dated.is_some()) {
            match dated.filter(|_| opts.rename_photos) {
                Some(dt) => cat_dir.join(month_folder(dt)).join(format!("{}.{ext}", date_name(dt))),
                None => cat_dir.join("No date").join(&name),
            }
        } else {
            let sub = if ext.is_empty() { "Unknown".to_string() } else { ext.to_ascii_uppercase() };
            cat_dir.join(sub).join(&name)
        };
        let dest = unique(dest);
        if move_file(&src, &dest).is_ok() {
            if let Some(dt) = dated {
                set_file_dates(&dest, dt);
            }
            if opts.dedupe {
                dedupe.add(dest.clone(), size, hash);
            }
            if !small {
                let e = counts.entry(cat).or_default();
                e.0 += 1;
                e.1 += size;
                finds.add(false, size, cat, &dest);
                if cat == "photos" && previewable(&ext) {
                    photos_for_preview.push((size, dest));
                }
            }
            summary.total_bytes += size;
        }
    }
    // The pictures from inside damaged RAW photos join the other photos.
    let photos_dir = session.join(folder_name("photos"));
    for pic in from_raw {
        let size = fs::metadata(&pic).map(|m| m.len()).unwrap_or(0);
        if opts.dedupe && dedupe.is_duplicate(&pic, size).0 {
            let _ = fs::remove_file(&pic);
            continue;
        }
        let name = pic.file_name().map(PathBuf::from).unwrap_or_default();
        let dated = content_date(&pic, "jpg");
        let dest = match dated.filter(|_| opts.rename_photos) {
            Some(dt) => photos_dir.join(month_folder(dt)).join(format!("{}{FROM_RAW}.jpg", date_name(dt))),
            None => photos_dir.join("No date").join(name),
        };
        let dest = unique(dest);
        if move_file(&pic, &dest).is_ok() {
            if let Some(dt) = dated {
                set_file_dates(&dest, dt);
            }
            if opts.dedupe {
                dedupe.add(dest.clone(), size, None);
            }
            let e = counts.entry("photos").or_default();
            e.0 += 1;
            e.1 += size;
            summary.raw_pictures += 1;
            summary.total_bytes += size;
            photos_for_preview.push((size, dest));
        } else {
            let _ = fs::remove_file(&pic);
        }
    }

    progress(total, total);
    damage.save(session);

    // Whatever is left in the engines' folders couldn't be moved where it
    // belongs. It is never deleted: it goes into its own folder, under its
    // bare name (the shorter path is often what makes the move work).
    for dir in [&quick_dir, &names_dir, &deep_dir] {
        let left: Vec<PathBuf> = walkdir::WalkDir::new(dir)
            .into_iter()
            .filter_map(|e| e.ok())
            .filter(|e| e.file_type().is_file() && !is_engine_report(&e.file_name().to_string_lossy()))
            .map(|e| e.into_path())
            .collect();
        for src in left {
            let size = fs::metadata(&src).map(|m| m.len()).unwrap_or(0);
            let name = src.file_name().map(PathBuf::from).unwrap_or_default();
            if move_file(&src, &unique(session.join(UNSORTED_FOLDER).join(name))).is_ok() {
                summary.unsorted += 1;
                summary.total_bytes += size;
            } else {
                summary.unsorted_left_in_work += 1;
            }
        }
    }

    for (key, label) in ORDER {
        if let Some((c, b)) = counts.get(key) {
            summary.categories.push(CategoryCount {
                key: key.to_string(),
                label: label.to_string(),
                count: *c,
                bytes: *b,
                path: session.join(label).to_string_lossy().to_string(),
            });
        }
    }
    summary.total = summary.original_names + summary.unsorted + counts.values().map(|v| v.0).sum::<u64>();

    // Biggest images first: those are the real photos, not icons.
    photos_for_preview.sort_by(|a, b| b.0.cmp(&a.0));
    summary.sample_photos = photos_for_preview
        .into_iter()
        .take(24)
        .map(|(_, p)| p.to_string_lossy().to_string())
        .collect();
    summary.sample_files = finds.list();

    // Keep the engine logs, drop the now-empty raw folders.
    if let Some(r) = walkdir::WalkDir::new(&deep_dir)
        .into_iter()
        .filter_map(|e| e.ok())
        .find(|e| e.file_name() == "report.xml")
    {
        let _ = fs::rename(r.path(), work.join("photorec-report.xml"));
    }
    // Only empty folders are removed: a file that couldn't be moved stays.
    remove_empty_dirs(&deep_dir);
    remove_empty_dirs(&quick_dir);
    remove_empty_dirs(&names_dir);
    summary
}

/// Removes the empty folders under `dir`, and `dir` itself when it ends up empty.
fn remove_empty_dirs(dir: &Path) {
    for e in walkdir::WalkDir::new(dir).contents_first(true).into_iter().filter_map(|e| e.ok()) {
        if e.file_type().is_dir() {
            let _ = fs::remove_dir(e.path());
        }
    }
}

/// Plain words for files that couldn't be sorted (see `UNSORTED_FOLDER`).
pub fn unsorted_notes(s: &Summary) -> Vec<String> {
    let mut v = Vec::new();
    let n = s.unsorted;
    if n > 0 {
        v.push(format!(
            "{n} file{} couldn't be sorted (often a name too long for the save drive) and {} in the “{UNSORTED_FOLDER}” folder.",
            if n == 1 { "" } else { "s" },
            if n == 1 { "is" } else { "are" }
        ));
    }
    let k = s.unsorted_left_in_work;
    if k > 0 {
        v.push(format!(
            "{k} file{} couldn't be moved at all and {} still in the hidden “.recovme” folder inside the results folder.",
            if k == 1 { "" } else { "s" },
            if k == 1 { "is" } else { "are" }
        ));
    }
    v
}

pub fn write_report(session: &Path, s: &Summary, device_label: &str) {
    let mut t = String::new();
    t.push_str("RecovMe recovery report\n=======================\n\n");
    t.push_str(&format!("Drive: {device_label}\n"));
    t.push_str(&format!("Finished: {}\n", chrono::Local::now().format("%Y-%m-%d %H:%M")));
    t.push_str(&format!("Time taken: {} min\n", s.elapsed_secs / 60));
    if s.stopped {
        t.push_str("Stopped early: yes (results below are what was found until then)\n");
    }
    t.push_str(&format!("\nFiles recovered: {}\n", s.total));
    if s.original_names > 0 || s.categories.is_empty() {
        t.push_str(&format!("  With original names: {}\n", s.original_names));
    }
    if s.old_names > 0 {
        t.push_str(&format!("    of which found in old folders (for example from before a format): {}\n", s.old_names));
    }
    for c in &s.categories {
        t.push_str(&format!("  {}: {}\n", c.label, c.count));
    }
    t.push_str(&format!("Duplicates removed: {}\n", s.duplicates_removed));
    t.push_str(&format!("Small thumbnails set aside: {}\n", s.small_set_aside));
    if s.still_on_drive > 0 {
        t.push_str(&format!("Left out because they are still on the drive: {}\n", s.still_on_drive));
    }
    if s.erased > 0 {
        t.push_str(&format!("Empty files (already erased by the drive): {}\n", s.erased));
    }
    if s.clutter > 0 {
        t.push_str(&format!("System and cache files set aside: {}\n", s.clutter));
    }
    if s.saved_copies > 0 {
        t.push_str(&format!("Brought back from Windows' saved copies (with their names): {}\n", s.saved_copies));
    }
    if s.unsorted > 0 {
        t.push_str(&format!("Couldn't be sorted, kept in \"{UNSORTED_FOLDER}\": {}\n", s.unsorted));
    }
    if s.raw_pictures > 0 {
        t.push_str(&format!(
            "Pictures saved from inside damaged RAW photos (named \"…{FROM_RAW}.jpg\"): {}\n",
            s.raw_pictures
        ));
    }
    if s.health_checked > 0 {
        t.push_str(&format!(
            "\nHealth check: {} files had their structure read.\n  Partly damaged, set aside: {}\n  Cannot be opened, set aside: {}\n",
            s.health_checked, s.partly_damaged, s.cant_open
        ));
        if s.partly_damaged + s.cant_open > 0 {
            t.push_str(&format!("  The reason for each one is in \"{DAMAGED_LIST}\".\n"));
        }
        t.push_str("  A file that passed has a complete structure. Damage that only the eye can see is not found by this check.\n");
    }
    for n in &s.notes {
        t.push_str(&format!("\nNote: {n}\n"));
    }
    t.push_str("\nTip: recovered files can be damaged if parts of them were overwritten.\nOpen the important ones and copy them to a safe place (and a backup).\n");
    let _ = fs::write(session.join("Recovery report.txt"), t);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn opts() -> OrgOptions {
        OrgOptions {
            skip_small: true,
            dedupe: true,
            rename_photos: true,
            categories: Vec::new(),
            existing_roots: Vec::new(),
            check_health: true,
            hide_clutter: true,
            recovered_roots: Vec::new(),
        }
    }

    /// A results folder and its work folder.
    fn session(tag: &str) -> (PathBuf, PathBuf) {
        let s = std::env::temp_dir().join(format!("recovme-org-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&s);
        let w = s.join(".recovme");
        fs::create_dir_all(&w).unwrap();
        (s, w)
    }

    fn put(p: &Path, bytes: &[u8]) {
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, bytes).unwrap();
    }

    #[test]
    fn a_cut_raw_photo_gives_up_the_picture_inside() {
        let (session, work) = session("raw");
        let raw = health::tests::raw_bytes(5000);
        let cut = &raw[..raw.len() - 3000];
        put(&work.join("quick/DCIM/IMG_1.CR2"), cut);
        // Deep Scan found the same RAW again.
        put(&work.join("deep/recup_dir.1/f0001.cr2"), cut);
        let s = organize(&session, &work, &opts(), &|_, _| {});
        let pic = session.join(ORIGINAL_NAMES).join("DCIM").join(format!("IMG_1{FROM_RAW}.jpg"));
        assert_eq!(fs::read(&pic).unwrap(), health::tests::jpeg_bytes());
        assert!(session.join(PARTIAL_FOLDER).join(ORIGINAL_NAMES).join("DCIM/IMG_1.CR2").exists());
        assert!(session.join(PARTIAL_FOLDER).join(folder_name("photos")).join("f0001.cr2").exists());
        // The second copy of the same picture was left out.
        assert!(!session.join(folder_name("photos")).join("No date").exists());
        assert_eq!((s.raw_pictures, s.partly_damaged, s.unsorted), (1, 2, 0));
        let _ = fs::remove_dir_all(&session);
    }

    #[test]
    fn files_from_old_folders_join_the_original_names() {
        let (session, work) = session("names");
        put(&work.join("quick/x.txt"), b"hello");
        put(&work.join(NAMES_DIR).join("Lost folder 1/a.txt"), b"hello"); // Quick Scan has it already
        put(&work.join(NAMES_DIR).join("DCIM/100CANON/b.txt"), b"world!");
        let s = organize(&session, &work, &opts(), &|_, _| {});
        let names = session.join(ORIGINAL_NAMES);
        assert!(names.join("x.txt").exists());
        assert_eq!(fs::read(names.join("DCIM/100CANON/b.txt")).unwrap(), b"world!");
        assert!(!names.join("Lost folder 1").exists());
        assert_eq!((s.original_names, s.old_names, s.duplicates_removed), (2, 1, 1));
        let _ = fs::remove_dir_all(&session);
    }

    #[test]
    fn after_a_format_the_old_folders_names_win() {
        let (session, work) = session("orphans");
        let orphans = work.join("quick/$OrphanFiles");
        put(&orphans.join("LETTE~3.DOC"), b"dear reader");
        put(&orphans.join("only here.txt"), b"kept");
        put(&orphans.join("_NOT~3.TXT"), &[0, 5, 0x16, 7, 0, 2, 0, 0, 1, 2, 3]);
        put(&work.join(NAMES_DIR).join("Lost folder 1/letter.docx"), b"dear reader");
        let o = OrgOptions { check_health: false, ..opts() };
        let s = organize(&session, &work, &o, &|_, _| {});
        let names = session.join(ORIGINAL_NAMES);
        assert!(names.join("Lost folder 1/letter.docx").exists());
        assert!(!names.join("$OrphanFiles/LETTE~3.DOC").exists());
        assert!(names.join("$OrphanFiles/only here.txt").exists());
        assert!(!names.join("$OrphanFiles/_NOT~3.TXT").exists());
        assert_eq!((s.original_names, s.duplicates_removed, s.clutter), (2, 1, 1));
        let _ = fs::remove_dir_all(&session);
    }

    #[test]
    fn a_macs_own_files_are_not_damaged_photos() {
        let (session, work) = session("double");
        let mac = |n: u8| [&[0, 5, 0x16, 7, 0, 2, 0, 0][..], &[n; 40][..]].concat();
        put(&work.join("quick/DCIM/_00CANON/_MG_0001.JPG"), &health::tests::jpeg_bytes());
        put(&work.join("quick/DCIM/_00CANON/._IMG_0001.JPG"), &mac(1));
        // The same kind of file, with the start of its name lost, or no name at all.
        put(&work.join(NAMES_DIR).join("Lost folder 1/_IMG_0001.JPG"), &mac(2));
        put(&work.join("deep/recup_dir.1/f0002080.apple"), &mac(3));
        // The Mac's log of changes, in a folder without its name.
        put(&work.join(NAMES_DIR).join("Lost folder 2/0000000021fa5056"), &[0x1f, 0x8b, 8, 0, 1, 2]);
        put(&work.join(NAMES_DIR).join("Lost folder 2/fseventsd-uuid"), b"9590C1B2");
        put(&work.join(NAMES_DIR).join("Lost folder 2/00000000deadbeef"), b"somebody's notes");
        let s = organize(&session, &work, &opts(), &|_, _| {});
        assert!(session.join(ORIGINAL_NAMES).join("DCIM/_00CANON/_MG_0001.JPG").exists());
        assert!(session.join(CLUTTER_FOLDER).join("Lost folder 1/_IMG_0001.JPG").exists());
        assert!(session.join(CLUTTER_FOLDER).join("f0002080.apple").exists());
        assert!(session.join(ORIGINAL_NAMES).join("Lost folder 2/00000000deadbeef").exists());
        assert!(!session.join(BROKEN_FOLDER).exists());
        assert_eq!((s.original_names, s.clutter, s.cant_open, s.health_checked), (2, 5, 0, 1));
        let _ = fs::remove_dir_all(&session);
    }

    #[test]
    fn a_few_files_of_each_kind_are_shown_by_name() {
        let (session, work) = session("finds");
        put(&work.join("quick/Papers/Letter.txt"), b"a short letter");
        for n in 1..=5u8 {
            put(&work.join(format!("deep/recup.1/f000000{n}.txt")), &vec![b'a' + n; 100 * n as usize]);
        }
        put(&work.join("deep/recup.1/f0000009.mp3"), b"not a real song, but a file");
        let o = OrgOptions { check_health: false, ..opts() };
        let s = organize(&session, &work, &o, &|_, _| {});
        let shown: Vec<_> = s.sample_files.iter().map(|f| (f.category.as_str(), f.name.as_str())).collect();
        // Sounds before documents; its own name first, then the biggest.
        assert_eq!(
            shown,
            [("audio", "f0000009.mp3"), ("documents", "Letter.txt"), ("documents", "f0000005.txt"), ("documents", "f0000004.txt")]
        );
        assert!(s.sample_files.iter().all(|f| Path::new(&f.path).exists()));
        let _ = fs::remove_dir_all(&session);
    }

    #[test]
    fn two_copies_without_a_folder_are_both_kept() {
        let (session, work) = session("twins");
        put(&work.join("quick/$OrphanFiles/LETTE~3.DOC"), b"dear reader");
        put(&work.join("quick/$OrphanFiles/letter.docx"), b"dear reader");
        put(&work.join(NAMES_DIR).join("Lost folder 1/other.txt"), b"something else");
        put(&work.join("deep/recup.1/f0000001.txt"), b"dear reader"); // left out: it has a name already
        let o = OrgOptions { check_health: false, ..opts() };
        let s = organize(&session, &work, &o, &|_, _| {});
        let names = session.join(ORIGINAL_NAMES);
        assert!(names.join("$OrphanFiles/letter.docx").exists());
        assert!(names.join("$OrphanFiles/LETTE~3.DOC").exists());
        assert!(names.join("Lost folder 1/other.txt").exists());
        assert_eq!((s.original_names, s.duplicates_removed), (3, 1));
        let _ = fs::remove_dir_all(&session);
    }
}
