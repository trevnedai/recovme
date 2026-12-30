// RecovMe — Copyright © 2026 Dhan Denvert Asuncion
// SPDX-License-Identifier: GPL-3.0-or-later (with additional terms: see NOTICE.md)
//! Runs a scan: Quick Scan (tsk_recover, original names) then Deep Scan
//! (PhotoRec carving), then, on FAT and exFAT drives the app may read itself,
//! the files in old folders (`fatnames`), with live progress, Stop, and tidy
//! results.
//!
//! The engines need raw disk access:
//!   macOS   – one password prompt (osascript "with administrator privileges")
//!             runs a small shell runner as root in the background.
//!   Windows – the app itself runs as administrator (manifest), engines run directly.
//!   Linux   – runs directly as root, otherwise through pkexec.
//! Every runner writes the same status file, so one monitor loop drives the UI.

use super::categories::{category_of, photorec_fileopt, previewable};
use super::drives::check_output_not_on_source;
use super::engines::Engines;
use super::fatnames;
use super::imaging;
use super::organize::{
    is_clutter, organize, unsorted_notes, write_report, OnDrive, OrgOptions, FROM_RAW, ORIGINAL_NAMES,
};
use super::progress::{count_tree, parse_deep, read_status, tail, DeepTracker, Screen};
use super::snapshots;
use super::sniff;
use super::types::{FoundFile, ScanEvent, ScanMode, ScanOptions};
use super::util::{human_size, make_private_dir, safe_name, FolderGuard};
#[allow(unused_imports)]
use super::util::{cmd, shq};
#[cfg(windows)]
use super::util::cmd_in_background;
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[cfg(unix)]
const OWNERLESS: &str = "This save folder is on a drive that doesn't keep track of file owners (such as exFAT or FAT32), \
and RecovMe can't keep the scan inside that folder on this Mac. Choose a folder on your Mac's own drive.";

/// Windows can't say which one disk a volume is on (see `drivename`).
const NO_DRIVE_NAME: &str = "Windows can't say which disk this volume is on (it may be spread over several disks), \
so Deep Scan can't read it directly. Turn on “Safe Copy” in More Options and start again: \
RecovMe then copies the drive once and searches the copy.";

/// Where Windows' saved copies' files go in the results folder.
pub const SAVED_FOLDER: &str = "From Windows saved copies";
/// Safe Copy's copy of the drive, and its map, in the results folder.
pub const IMAGE_NAME: &str = "Copy of the drive.img";
pub const MAP_NAME: &str = "Copy of the drive.map";

pub type Emit = Arc<dyn Fn(ScanEvent) + Send + Sync>;

pub struct Job {
    pub session: PathBuf,
    stop_file: PathBuf,
    stop_flag: Arc<AtomicBool>,
    finished: Arc<AtomicBool>,
}

impl Job {
    pub(crate) fn new(session: PathBuf, stop_file: PathBuf, stop_flag: Arc<AtomicBool>, finished: Arc<AtomicBool>) -> Self {
        Job { session, stop_file, stop_flag, finished }
    }
    pub fn stop(&self) {
        self.stop_flag.store(true, Ordering::SeqCst);
        let _ = fs::write(&self.stop_file, b"stop");
    }
    pub fn is_finished(&self) -> bool {
        self.finished.load(Ordering::SeqCst)
    }
}

struct Step {
    phase: &'static str,
    program: PathBuf,
    args: Vec<String>,
    out: PathBuf,
    /// The disk image being scanned, if it is one: checked again right before
    /// the engine starts (see `runner_script`).
    #[cfg_attr(windows, allow(dead_code))]
    image: Option<PathBuf>,
    /// Windows: the drive in `args` that this engine knows by another name. It
    /// is looked up right before the engine starts (see `drivename`).
    #[cfg_attr(not(windows), allow(dead_code))]
    drive: Option<String>,
}

/// Work the app does itself before the engines run (Windows: Safe Copy, and
/// Windows' saved copies). It reports its phase in the same status file as the
/// engines, so one monitor drives the screen. Returns false when what comes
/// after it must not run.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) struct Task {
    phase: &'static str,
    run: Box<dyn FnOnce(&dyn Fn() -> bool) -> bool + Send>,
}

pub fn start(opts: ScanOptions, engines: Engines, emit: Emit) -> Result<Job, String> {
    // Phones and phone backups are copied from, not scanned block by block.
    if super::devices::is_device(&opts.device) {
        return super::devices::start(opts, engines, emit);
    }
    // ── Decide which engines run ──
    let mut notes: Vec<String> = Vec::new();
    let want_quick = matches!(opts.mode, ScanMode::Smart | ScanMode::Quick);
    let want_deep = matches!(opts.mode, ScanMode::Smart | ScanMode::Deep);
    // Quick Scan only ever reads FAT, exFAT or NTFS, and is told which one
    // (see `sniff`). When the system didn't name the format, the first sector
    // is looked at, if this program may read it (a disk image, or Windows).
    let fs_known = opts.filesystem.as_deref().is_some_and(|f| !f.trim().is_empty());
    let quick_fs: Option<&'static str> = if !want_quick {
        None
    } else if fs_known {
        sniff::tsk_name_for(opts.filesystem.as_deref())
    } else {
        sniff::sniff_device(&opts.device).and_then(|b| b.tsk_name())
    };
    let fs_ok = quick_fs.is_some();
    let do_quick = want_quick && fs_ok && engines.tsk_recover.is_some();
    let do_deep = want_deep && engines.photorec.is_some();
    if opts.mode == ScanMode::Quick && !do_quick {
        return Err(if !fs_ok {
            "Quick Scan can't read deleted file names on this kind of drive. Use Deep Scan instead.".into()
        } else {
            "The Quick Scan engine is missing from this copy of the app.".into()
        });
    }
    if opts.mode == ScanMode::Deep && !do_deep {
        return Err("The Deep Scan engine (PhotoRec) is missing from this copy of the app.".into());
    }
    if !do_quick && !do_deep {
        return Err("No recovery engine is available. Please reinstall the app.".into());
    }
    if want_quick && !do_quick && do_deep {
        notes.push(if fs_known {
            "This drive's file system doesn't keep deleted file names, so only Deep Scan ran.".to_string()
        } else if Path::new(&opts.device).is_file() {
            "This disk image holds a whole drive, not one volume, so Quick Scan (original names) was skipped. \
Deep Scan still searched all of it."
                .to_string()
        } else if opts.is_whole_disk {
            "Quick Scan reads one volume at a time, so it skipped this whole drive. \
To get original names, scan a volume listed under the drive. Deep Scan still searched all of it."
                .to_string()
        } else {
            "RecovMe couldn't tell which format this drive uses, so Quick Scan (original names) was skipped. \
Deep Scan still searched it."
                .to_string()
        });
    }

    // The runner works inside the save folder, so image paths must be absolute.
    // On macOS and Linux a disk image is also used by its real path (no links),
    // because the root runner checks it again before each engine starts.
    let mut opts = opts;
    let canon = {
        let p = Path::new(&opts.device);
        (p.is_relative() || (cfg!(unix) && p.is_file())) && p.exists()
    };
    if canon {
        if let Ok(abs) = fs::canonicalize(&opts.device) {
            opts.device = abs.to_string_lossy().to_string();
        }
    }
    let image = Path::new(&opts.device).is_file().then(|| PathBuf::from(&opts.device));
    // Old folders on FAT and exFAT drives (names from before a format): the app
    // reads the drive itself for these, so only where it may, a disk image or
    // any drive on Windows. On a Mac drive it would need the root runner.
    let do_names = want_quick && matches!(quick_fs, Some("fat" | "exfat")) && (cfg!(windows) || image.is_some());

    // Deep Scan's engine knows a drive on Windows by another name. If Windows
    // can't say which disk it is, nothing is started: another name would be
    // another drive. A safe copy is a file, and needs no such name.
    if do_deep && image.is_none() && !(opts.safe_copy && cfg!(windows)) && super::drivename::for_engine(&opts.device).is_none() {
        return Err(NO_DRIVE_NAME.into());
    }

    // Free space belongs to one volume. A whole drive that holds volumes is
    // searched completely, also between and after them.
    if do_deep && !opts.whole_area && opts.is_whole_disk && !fs_known && image.is_none() {
        opts.whole_area = true;
        notes.push("You chose a whole drive, so RecovMe searched all of it, not only its free space.".into());
    }

    // A drive that is almost full (security cameras and dashcams fill their
    // cards with pre-made recording files) has no free space worth searching:
    // search all of it instead, or the Deep Scan finds nothing.
    if do_deep && !opts.whole_area {
        let (free, total) = opts
            .source_mounts
            .iter()
            .filter_map(|m| disk_space(m))
            .fold((0u64, 0u64), |(f, t), (f2, t2)| (f + f2, t + t2));
        if total > 0 && free * 10 < total {
            opts.whole_area = true;
            notes.push(
                "This drive is almost full (security cameras and dashcams fill their cards like this), \
so RecovMe searched the whole drive instead of only its free space."
                    .into(),
            );
        }
    }

    // ── Output folder checks ──
    let session = new_session(&opts)?;
    // Windows: closed to other programs while the scan writes into it.
    let guard = match FolderGuard::lock(&session) {
        Ok(g) => g,
        Err(e) => {
            remove_if_empty(&session);
            return Err(e);
        }
    };
    // macOS: a save folder on a drive that doesn't keep file owners (exFAT,
    // FAT32, "Ignore ownership") can't be closed to other programs, so there
    // the scan runs inside a sandbox that only lets it write into the folder.
    #[cfg(unix)]
    let jail: Option<PathBuf> = if cfg!(target_os = "macos") && owners_ignored(&session) {
        let real = fs::canonicalize(&session).ok().filter(|_| Path::new("/usr/bin/sandbox-exec").exists());
        match real {
            Some(p) => Some(p),
            None => {
                discard(guard, &session);
                return Err(OWNERLESS.into());
            }
        }
    } else {
        None
    };
    #[cfg(not(unix))]
    let jail: Option<PathBuf> = None;
    let mut tasks: Vec<Task> = Vec::new();

    // ── Safe Copy (Windows): the drive is copied once, the engines search the copy ──
    let mut source_path = opts.device.clone();
    let img_prog = Arc::new(imaging::Progress::default());
    let img_result: Arc<Mutex<Option<Result<imaging::Outcome, String>>>> = Arc::new(Mutex::new(None));
    let mut img_size = 0u64;
    let mut img_path: Option<PathBuf> = None;
    if opts.safe_copy && cfg!(windows) && image.is_none() {
        let (src, size) = match imaging::open_drive(&opts.device) {
            Ok(x) => x,
            Err(e) => {
                discard(guard, &session);
                return Err(e);
            }
        };
        if let Some((free, _)) = disk_space(&session.to_string_lossy()) {
            if free < size.saturating_add(1 << 30) {
                discard(guard, &session);
                return Err(format!(
                    "Safe Copy needs room for a copy of the whole drive ({}) plus some space for the files it finds, \
but the save folder's drive has {} free. Choose a folder on a bigger drive, or turn Safe Copy off.",
                    human_size(size),
                    human_size(free)
                ));
            }
        }
        let path = session.join(IMAGE_NAME);
        let out = match imaging::create_copy(&path, size) {
            Ok(f) => f,
            Err(e) => {
                discard(guard, &session);
                return Err(e);
            }
        };
        img_size = size;
        source_path = path.to_string_lossy().to_string();
        img_path = Some(path);
        let (prog, result, device, map) = (img_prog.clone(), img_result.clone(), opts.device.clone(), session.join(MAP_NAME));
        tasks.push(Task {
            phase: "image",
            run: Box::new(move |stopped: &dyn Fn() -> bool| {
                let r = imaging::run(src, out, size, &device, &map, stopped, &prog);
                let go_on = matches!(&r, Ok(o) if !o.stopped && o.good > 0);
                *result.lock().unwrap() = Some(r);
                go_on
            }),
        });
    }

    // ── Windows' saved copies: deleted files come back whole, with their names ──
    let saved_counters = Arc::new(snapshots::Counters::default());
    let saved_result: Arc<Mutex<Option<snapshots::Outcome>>> = Arc::new(Mutex::new(None));
    let saved_dir = session.join(SAVED_FOLDER);
    let mut saved_info: Option<(usize, String)> = None;
    if opts.saved_copies && cfg!(windows) && image.is_none() {
        let copies = snapshots::list(&opts.source_mounts);
        if let Some(newest) = copies.first() {
            saved_info = Some((copies.len(), newest.made.clone()));
            let letters: Vec<String> = {
                let mut l: Vec<String> = copies.iter().map(|c| c.letter.clone()).collect();
                l.sort();
                l.dedup();
                l
            };
            let several = letters.len() > 1;
            let sources: Vec<snapshots::Source> = copies
                .iter()
                .map(|c| snapshots::Source {
                    root: c.root(),
                    live: PathBuf::from(format!("{}:\\", c.letter)),
                    dest: if several { saved_dir.join(&c.letter) } else { saved_dir.clone() },
                })
                .collect();
            let lives: Vec<PathBuf> = letters.iter().map(|l| PathBuf::from(format!("{l}:\\"))).collect();
            let (cats, hide) = (opts.categories.clone(), opts.hide_clutter);
            let (counters, result, room_at) = (saved_counters.clone(), saved_result.clone(), session.clone());
            tasks.push(Task {
                phase: "saved",
                run: Box::new(move |stopped: &dyn Fn() -> bool| {
                    let keep = |rel: &Path| {
                        let ext = rel.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
                        let cat = category_of(&ext);
                        (cats.is_empty() || cats.iter().any(|c| c == "everything" || c == cat)) && !(hide && is_clutter(rel))
                    };
                    // Files that were only moved or renamed are still on the drive.
                    let mut on_drive = OnDrive::index(&lives, &snapshots::skipped_folder);
                    let room = || disk_space(&room_at.to_string_lossy()).map(|(free, _)| free);
                    let o = snapshots::bring_back(&sources, &keep, &mut |p, size| on_drive.has(p, size), stopped, &room, &counters);
                    *result.lock().unwrap() = Some(o);
                    true
                }),
            });
        }
    }
    let work = session.join(".recovme");
    let quick_dir = work.join("quick");
    let deep_dir = work.join("deep");
    // On macOS (and Linux) the root runner makes the work folder itself and
    // owns it while the engines run (see `runner_script`), so the stop file the
    // app writes sits next to it instead of inside it.
    let made = if cfg!(unix) { Ok(()) } else { fs::create_dir_all(&quick_dir).and_then(|_| fs::create_dir_all(&deep_dir)) };
    if let Err(e) = made {
        discard(guard, &session);
        return Err(format!("Can't write to the save folder: {e}"));
    }
    let stop_file = if cfg!(unix) { session.join(".recovme-stop") } else { work.join("stop") };
    let status_file = work.join("status");
    let _ = fs::remove_file(&status_file);
    let _ = fs::remove_file(&stop_file);
    // The root runner gives the engines paths relative to its work folder.
    let out_arg = |dir: &Path, rel: &str, for_photorec: bool| {
        if cfg!(unix) {
            rel.to_string()
        } else {
            path_arg(dir, for_photorec)
        }
    };

    // ── Build the engine commands ──
    let mut steps: Vec<Step> = Vec::new();
    if do_quick {
        steps.push(Step {
            phase: "quick",
            program: engines.tsk_recover.clone().unwrap(),
            args: vec![
                "-f".into(),
                quick_fs.unwrap_or("fat").to_string(),
                source_path.clone(),
                out_arg(&quick_dir, "quick", false),
            ],
            out: work.join("quick.out"),
            image: image.clone(),
            drive: None,
        });
    }
    if do_deep {
        let cmdline = deep_command(opts.whole_area, &opts.categories);
        steps.push(Step {
            phase: "deep",
            program: engines.photorec.clone().unwrap(),
            args: vec![
                "/log".into(),
                "/d".into(),
                out_arg(&deep_dir.join("recup"), "deep/recup", true),
                "/cmd".into(),
                source_path.clone(),
                cmdline,
            ],
            out: work.join("deep.out"),
            image: image.clone(),
            drive: (source_path == opts.device && image.is_none()).then(|| source_path.clone()),
        });
    }

    // ── Protect the drive (macOS): unmount so the system stops writing to it ──
    let (remount, unmount_note) = unmount_if_wanted(&opts);
    notes.extend(unmount_note);

    // ── Launch ──
    let stop_flag = Arc::new(AtomicBool::new(false));
    let finished = Arc::new(AtomicBool::new(false));
    let launch_failed: Arc<std::sync::Mutex<Option<String>>> = Arc::new(Default::default());
    // Set once permission was given and the runner was started.
    let launched_at: Arc<std::sync::Mutex<Option<Instant>>> = Arc::new(Default::default());
    // macOS asks the person once whether RecovMe may read a removable drive, and
    // it asks the app they can see, not a tool started for it. Trying to open the
    // drive here brings that question up before the scan (the open itself is
    // expected to be refused: only the engines get the rights to read it).
    #[cfg(target_os = "macos")]
    if image.is_none() {
        let _ = fs::File::open(&opts.device);
    }
    emit(ScanEvent::Progress {
        phase: "starting".into(),
        label: "Getting ready…".into(),
        percent: None,
        files_found: 0,
        eta_secs: None,
        pass: None,
        detail: "Asking for permission to read the drive (read-only).".into(),
    });
    if let Err(e) = launch(
        &steps,
        &work,
        &status_file,
        &stop_file,
        stop_flag.clone(),
        launch_failed.clone(),
        launched_at.clone(),
        tasks,
        jail,
    ) {
        remount_now(&remount);
        discard(guard, &session);
        return Err(e);
    }

    // ── Monitor ──
    let job = Job {
        session: session.clone(),
        stop_file: stop_file.clone(),
        stop_flag: stop_flag.clone(),
        finished: finished.clone(),
    };
    let org = OrgOptions {
        skip_small: opts.skip_small,
        dedupe: opts.dedupe,
        rename_photos: opts.rename_photos,
        categories: opts.categories.clone(),
        // Searching the whole drive also finds files that were never deleted;
        // leave those out by comparing with what is still on the drive (not
        // with Safe Copy, which is there so a failing drive is read only once).
        existing_roots: if opts.whole_area && img_path.is_none() {
            opts.source_mounts.iter().map(PathBuf::from).collect()
        } else {
            Vec::new()
        },
        check_health: opts.check_health,
        hide_clutter: opts.hide_clutter,
        recovered_roots: Vec::new(),
    };
    // After Safe Copy, the copy is read instead of the drive.
    let names_source = do_names.then(|| source_path.clone());
    let label = opts.device_label.clone();
    let whole_disk = opts.is_whole_disk;
    let whole_area = opts.whole_area;
    std::thread::spawn(move || {
        // `guard` gives the user full control of the results folder back when it
        // is dropped: before the end is reported, or when this thread ends.
        let mut org = org;
        let mut img_since: Option<Instant> = None;
        let t0 = Instant::now();
        let mut tracker = DeepTracker::default();
        let mut screen = Screen::default();
        let mut seen: HashSet<PathBuf> = HashSet::new();
        let mut last_files = Instant::now() - Duration::from_secs(10);
        let mut waiting_since: Option<Instant> = None;
        let mut deep_since: Option<Instant> = None;
        let mut deep_seen = false;
        let fail_msg: Option<String>;
        loop {
            std::thread::sleep(Duration::from_millis(700));
            if let Some(msg) = launch_failed.lock().unwrap().clone() {
                remount_now(&remount);
                discard(guard, &session);
                emit(ScanEvent::Error { message: msg });
                finished.store(true, Ordering::SeqCst);
                return;
            }
            let st = read_status(&status_file);
            if !st.started {
                // The runner starts as soon as permission is given.
                let w = waiting_since.get_or_insert_with(Instant::now);
                // Permission was given, yet the runner never reported in: it was
                // kept out of the save folder. Say so now instead of after ten
                // silent minutes (and another password prompt on the next try).
                let blocked = launched_at.lock().unwrap().is_some_and(|t| t.elapsed() > Duration::from_secs(60));
                if blocked {
                    let _ = fs::write(&stop_file, b"stop");
                    remount_now(&remount);
                    discard(guard, &session);
                    emit(ScanEvent::Error { message: NOT_STARTED.into() });
                    finished.store(true, Ordering::SeqCst);
                    return;
                }
                if w.elapsed() > Duration::from_secs(600) {
                    // Make sure a late password entry can't start an unwatched scan.
                    let _ = fs::write(&stop_file, b"stop");
                    remount_now(&remount);
                    discard(guard, &session);
                    emit(ScanEvent::Error { message: "The scan didn't start. Please try again.".into() });
                    finished.store(true, Ordering::SeqCst);
                    return;
                }
                continue;
            }
            let quick_count = count_tree(&quick_dir);
            let (deep_count, deep_dirs) = tracker.scan(&deep_dir);
            let saved_found = saved_counters.found.load(Ordering::Relaxed);
            let files_found = quick_count + deep_count + saved_found;
            let stopping = stop_flag.load(Ordering::SeqCst) || stop_file.exists();
            let ev = match st.phase.as_deref() {
                Some("saved") => ScanEvent::Progress {
                    phase: "saved".into(),
                    label: "Looking in Windows' saved copies".into(),
                    percent: None,
                    files_found,
                    eta_secs: None,
                    pass: None,
                    detail: if stopping {
                        "Stopping…".into()
                    } else {
                        format!(
                            "{} files looked at · {} deleted file{} found",
                            saved_counters.looked.load(Ordering::Relaxed),
                            saved_found,
                            if saved_found == 1 { "" } else { "s" }
                        )
                    },
                },
                Some("image") => {
                    let since = *img_since.get_or_insert_with(Instant::now);
                    let pass = img_prog.pass.load(Ordering::Relaxed);
                    let done = img_prog.done.load(Ordering::Relaxed);
                    let todo = img_prog.todo.load(Ordering::Relaxed).max(1);
                    let good = img_prog.good.load(Ordering::Relaxed);
                    let areas = img_prog.damaged_areas.load(Ordering::Relaxed);
                    let secs = since.elapsed().as_secs_f64();
                    ScanEvent::Progress {
                        phase: "image".into(),
                        label: match pass {
                            3 => "Safe Copy — going back over the damaged areas".into(),
                            2 => "Safe Copy — copying around the damaged areas".into(),
                            _ => "Safe Copy — copying the drive once, skipping damaged areas".into(),
                        },
                        percent: Some((done as f32 / todo as f32 * 100.0).min(100.0)),
                        files_found,
                        eta_secs: (pass == 1 && done > 0 && secs > 5.0)
                            .then(|| ((todo.saturating_sub(done)) as f64 * secs / done as f64) as u64),
                        pass: Some(pass),
                        detail: if stopping {
                            "Stopping…".into()
                        } else {
                            format!(
                                "{} of {} copied{}",
                                human_size(good),
                                human_size(img_size),
                                if areas > 0 {
                                    format!(" · {areas} damaged area{} so far", if areas == 1 { "" } else { "s" })
                                } else {
                                    String::new()
                                }
                            )
                        },
                    }
                }
                Some("quick") => ScanEvent::Progress {
                    phase: "quick".into(),
                    label: "Quick Scan — finding deleted files with their names".into(),
                    percent: None,
                    files_found,
                    eta_secs: None,
                    pass: None,
                    detail: if stopping { "Stopping…".into() } else { "Reading the drive's file table".into() },
                },
                Some("deep") => {
                    screen.feed_file(&work.join("deep.out"));
                    let p = parse_deep(&screen.text());
                    deep_seen |= p.is_some();
                    let percent = p.as_ref().and_then(|p| {
                        if p.total > 0 { Some((p.sector as f32 / p.total as f32 * 100.0).min(100.0)) } else { None }
                    });
                    ScanEvent::Progress {
                        phase: "deep".into(),
                        label: "Deep Scan — searching every block for lost files".into(),
                        percent,
                        files_found,
                        eta_secs: p.as_ref().and_then(|p| p.eta_secs),
                        pass: p.as_ref().map(|p| p.pass),
                        detail: if stopping {
                            "Stopping…".into()
                        } else if let Some(p) = &p {
                            format!("Pass {} · {} of {} read", p.pass, human_size(p.sector * 512), human_size(p.total * 512))
                        } else if !deep_seen
                            && deep_since.get_or_insert_with(Instant::now).elapsed() > Duration::from_secs(120)
                        {
                            // Only while nothing has been read yet: once the search
                            // has shown progress, a quiet moment is normal.
                            NO_PROGRESS.into()
                        } else if deep_seen {
                            "Working on the deep search".into()
                        } else {
                            "Starting the deep search".into()
                        },
                    }
                }
                _ => ScanEvent::Progress {
                    phase: "starting".into(),
                    label: "Starting…".into(),
                    percent: None,
                    files_found,
                    eta_secs: None,
                    pass: None,
                    detail: String::new(),
                },
            };
            emit(ev);

            if last_files.elapsed() > Duration::from_millis(1800) || st.done {
                last_files = Instant::now();
                let mut fresh = new_previews(&quick_dir, &mut seen, true);
                // Only the two newest PhotoRec folders can have new files.
                for (_, d) in deep_dirs.iter().rev().take(2) {
                    fresh.extend(new_previews(d, &mut seen, false));
                }
                if !fresh.is_empty() {
                    fresh.truncate(48);
                    emit(ScanEvent::Files { files: fresh });
                }
            }

            if st.done || st.fail.is_some() {
                fail_msg = st.fail.clone();
                break;
            }
        }

        // 3) Remember whether the user stopped the scan before organizing starts.
        let stopped = stop_flag.load(Ordering::SeqCst) || stop_file.exists();
        let _ = fs::remove_file(&stop_file);
        remount_now(&remount);
        if let Some(f) = fail_msg {
            discard(guard, &session);
            finished.store(true, Ordering::SeqCst);
            emit(ScanEvent::Error {
                message: format!(
                    "The scan couldn't use the save folder ({f}). Choose a folder on this computer, not a network or cloud drive."
                ),
            });
            return;
        }
        // Safe Copy couldn't write its copy: nothing was searched.
        let img_outcome = img_result.lock().unwrap().take();
        if let Some(Err(msg)) = &img_outcome {
            if !stopped {
                drop(guard);
                finished.store(true, Ordering::SeqCst);
                emit(ScanEvent::Error {
                    message: format!(
                        "{msg} The part already copied is in “{IMAGE_NAME}” in the results folder; delete it if you don't need it."
                    ),
                });
                return;
            }
        }
        if let Some(Ok(o)) = &img_outcome {
            if o.good == 0 && !o.stopped && !stopped {
                // The copy holds nothing but zeros: it isn't kept.
                let _ = fs::remove_file(session.join(IMAGE_NAME));
                let _ = fs::remove_file(session.join(MAP_NAME));
                discard(guard, &session);
                finished.store(true, Ordering::SeqCst);
                emit(ScanEvent::Error {
                    message: "Safe Copy couldn't read anything from the drive. Make sure it is still connected, then try again. \
A drive that doesn't answer at all may need a data recovery lab."
                        .into(),
                });
                return;
            }
        }
        // ── Old folders (FAT, exFAT): files with their names from before a format ──
        let names_dir = work.join(fatnames::NAMES_DIR);
        let mut names_outcome: Option<fatnames::Outcome> = None;
        if let Some(source) = names_source.as_deref().filter(|_| !stopped) {
            let counters = fatnames::Counters::default();
            let base_found = count_tree(&quick_dir) + tracker.scan(&deep_dir).0;
            let hide = org.hide_clutter;
            let keep = |rel: &Path| {
                let ext = rel.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
                org.wants(category_of(&ext)) && !(hide && is_clutter(rel))
            };
            let stop_now = || stop_flag.load(Ordering::SeqCst) || stop_file.exists();
            let room = || disk_space(&session.to_string_lossy()).map(|(free, _)| free);
            let since = Instant::now();
            let o = std::thread::scope(|sc| {
                let h = sc.spawn(|| fatnames::find(source, &names_dir, &keep, &stop_now, &room, &counters));
                while !h.is_finished() {
                    std::thread::sleep(Duration::from_millis(700));
                    emit(names_progress(&counters, base_found, since, stop_now()));
                }
                h.join().unwrap_or_default()
            });
            let mut fresh = new_previews(&names_dir, &mut seen, true);
            if !fresh.is_empty() {
                fresh.truncate(48);
                emit(ScanEvent::Files { files: fresh });
            }
            names_outcome = Some(o);
        }
        let stopped = stopped || names_outcome.as_ref().is_some_and(|o| o.stopped);
        let _ = fs::remove_file(&stop_file);

        let saved_outcome = saved_result.lock().unwrap().take();
        if saved_outcome.as_ref().is_some_and(|o| o.copied > 0) {
            org.recovered_roots.push(saved_dir.clone());
        }
        let total_raw = count_tree(&quick_dir) + count_tree(&names_dir) + tracker.scan(&deep_dir).0;
        let em = emit.clone();
        let progress = move |done: u64, total: u64| {
            em(ScanEvent::Progress {
                phase: "organize".into(),
                label: "Organizing your files".into(),
                percent: if total > 0 { Some(done as f32 / total as f32 * 100.0) } else { None },
                files_found: total,
                eta_secs: None,
                pass: None,
                detail: "Sorting by type, naming photos by date, removing duplicates".into(),
            });
        };
        progress(0, total_raw);
        let mut summary = organize(&session, &work, &org, &progress);
        summary.stopped = stopped;
        summary.elapsed_secs = t0.elapsed().as_secs();
        summary.notes = notes;
        if let (Some(o), Some((n, made))) = (&saved_outcome, &saved_info) {
            summary.saved_copies = o.copied;
            summary.saved_copies_path = saved_dir.to_string_lossy().to_string();
            summary.total += o.copied;
            summary.total_bytes += o.bytes;
            summary.still_on_drive += o.moved;
            let copies = if *n == 1 { "1 saved copy".to_string() } else { format!("{n} saved copies") };
            if o.copied > 0 {
                summary.notes.push(format!(
                    "Windows had kept {copies} of this drive (the latest from {made}). {} deleted file{} came back from {} whole, with {} names and folders, in “{SAVED_FOLDER}”.",
                    o.copied,
                    if o.copied == 1 { "" } else { "s" },
                    if *n == 1 { "it" } else { "them" },
                    if o.copied == 1 { "its" } else { "their" },
                ));
            } else if !o.stopped {
                summary.notes.push(format!(
                    "Windows had kept {copies} of this drive (the latest from {made}), but {} none of the deleted files you chose.",
                    if *n == 1 { "it holds" } else { "they hold" }
                ));
            }
            if o.failed > 0 {
                summary.notes.push(format!(
                    "{} file{} in Windows' saved copies couldn't be read.",
                    o.failed,
                    if o.failed == 1 { "" } else { "s" }
                ));
            }
            if o.full {
                summary.notes.push(
                    "Bringing back files from Windows' saved copies stopped early because the save drive is almost full."
                        .into(),
                );
            }
        }
        if let Some(o) = &names_outcome {
            let plural = |n: u64| if n == 1 { "" } else { "s" };
            let n = summary.old_names;
            if n > 0 {
                summary.notes.push(format!(
                    "{n} file{} came back with {} real name{} from folders left on the drive (from before it was formatted, or from deleted folders). {} in “{ORIGINAL_NAMES}”{}.",
                    plural(n),
                    if n == 1 { "its" } else { "their" },
                    plural(n),
                    if n == 1 { "It is" } else { "They are" },
                    if o.lost_folders > 0 { ", in folders called “Lost folder” where a folder's own name was gone" } else { "" }
                ));
            }
            if o.overwritten > 0 {
                summary.notes.push(format!(
                    "{} more file{} {} listed in those folders, but other files have been saved over {} since.",
                    o.overwritten,
                    plural(o.overwritten),
                    if o.overwritten == 1 { "was" } else { "were" },
                    if o.overwritten == 1 { "it" } else { "them" }
                ));
            }
            if o.failed > 0 {
                summary.notes.push(format!(
                    "{} file{} in old folders couldn't be read from the drive.",
                    o.failed,
                    plural(o.failed)
                ));
            }
            if o.full {
                summary.notes.push(
                    "Copying files from old folders stopped early because the save drive is almost full.".into(),
                );
            }
            if o.left_out > 0 {
                summary.notes.push(format!(
                    "{} more file{} listed in old folders {} left out: in all they would be more than the drive can hold, \
which happens when folders from several formats list the same space.",
                    o.left_out,
                    plural(o.left_out),
                    if o.left_out == 1 { "was" } else { "were" }
                ));
            }
            if o.not_searched {
                summary.notes.push(format!(
                    "Old folders on this drive weren't looked through: the drive's own record of which space is in use couldn't be read{}.",
                    if o.unreadable > 0 { ". If the drive is failing, make a Safe Copy of it first, then scan the copy" } else { "" }
                ));
            } else if o.gave_up {
                summary.notes.push(
                    "Looking through old folders stopped early: too many places on this drive couldn't be read, and \
reading it more could wear it further. Make a Safe Copy of the drive first, then scan the copy."
                        .into(),
                );
            } else if o.unreadable > 0 {
                summary.notes.push(format!(
                    "{} place{} on the drive couldn't be read while looking through old folders, and {} stepped over. \
If the drive is failing, a Safe Copy first keeps it from wearing further.",
                    o.unreadable,
                    plural(o.unreadable),
                    if o.unreadable == 1 { "was" } else { "were" }
                ));
            }
        }
        if summary.raw_pictures > 0 {
            let n = summary.raw_pictures;
            summary.notes.push(format!(
                "{n} damaged camera RAW photo{} still held a whole, full-size JPEG copy of the picture. {} saved with your photos, named “…{FROM_RAW}.jpg”.",
                if n == 1 { "" } else { "s" },
                if n == 1 { "It was" } else { "They were" }
            ));
        }
        if let (Some(Ok(o)), Some(path)) = (&img_outcome, &img_path) {
            summary.image_path = path.to_string_lossy().to_string();
            if whole_area {
                summary.notes.push(
                    "So that the drive is read only once, files that are still on it were not left out of the results."
                        .into(),
                );
            }
            summary.notes.push(if o.stopped {
                format!(
                    "Safe Copy was stopped after {} had been copied, so “{IMAGE_NAME}” is incomplete. Delete it if you don't need it.",
                    human_size(o.good)
                )
            } else if o.vanished {
                format!(
                    "The drive stopped answering after {} had been copied. The search ran on the part that was copied, in “{IMAGE_NAME}”.",
                    human_size(o.good)
                )
            } else if o.bad > 0 {
                format!(
                    "Safe Copy read the drive once and copied it to “{IMAGE_NAME}” ({}), and the search ran on that copy. {} couldn't be read: those parts are zeros in the copy, and “{MAP_NAME}” lists where they are. Keep the copy until you have checked your files; then you can delete it to free the space.",
                    human_size(o.size),
                    human_size(o.bad)
                )
            } else {
                format!(
                    "Safe Copy read the drive once and copied all of it to “{IMAGE_NAME}” ({}), and the search ran on that copy. Keep the copy until you have checked your files; then you can delete it to free the space.",
                    human_size(o.size)
                )
            });
        }

        // Explain engine problems in plain words instead of silently showing "0 files".
        let st = read_status(&status_file);
        let mut failures = Vec::new();
        if !summary.stopped {
            for (phase, rc) in &st.ended {
                if *rc == 0 {
                    continue;
                }
                if matches!(phase.as_str(), "saved" | "image") {
                    continue; // explained above, from their own results
                }
                let reason = engine_error(&work.join(format!("{phase}.out")));
                match phase.as_str() {
                    "quick" => summary.notes.push(
                        if whole_disk && reason.as_deref().is_some_and(|r| r.contains("file system type")) {
                            "Quick Scan reads one volume at a time, so it skipped this whole drive. \
To get original names, scan a volume listed under the drive. Deep Scan still searched all of it."
                                .to_string()
                        } else {
                            format!(
                                "Quick Scan couldn't read this drive's file table{}. Deep Scan still searched it.",
                                reason.as_deref().map(|r| format!(" ({r})")).unwrap_or_default()
                            )
                        },
                    ),
                    _ => failures.push(reason.unwrap_or_else(|| "the drive could not be read".into())),
                }
            }
        }
        if summary.total == 0 && !failures.is_empty() {
            write_report(&session, &summary, &label);
            drop(guard);
            finished.store(true, Ordering::SeqCst);
            emit(ScanEvent::Error {
                message: format!(
                    "The scan couldn't read the drive: {}. Make sure it is still connected, then try again.{}",
                    failures[0],
                    if cfg!(target_os = "macos") {
                        " If it keeps happening, allow RecovMe in System Settings → Privacy & Security → Full Disk Access."
                    } else {
                        ""
                    }
                ),
            });
            return;
        }
        if summary.total > 0 && !failures.is_empty() {
            summary.notes.push(format!(
                "Deep Scan stopped because of a problem ({}). The files below were found before that.",
                failures[0]
            ));
        }
        let damaged = summary.partly_damaged + summary.cant_open;
        if damaged > 0 {
            summary.notes.push(format!(
                "{damaged} file{} came back damaged and {} set aside in {} own folder{}. “Damaged files.txt” in the results folder says what is wrong with each one.",
                if damaged == 1 { "" } else { "s" },
                if damaged == 1 { "was" } else { "were" },
                if damaged == 1 { "its" } else { "their" },
                if damaged == 1 { "" } else { "s" },
            ));
        }
        if summary.total == 0 && damaged == 0 && !summary.stopped && do_deep && !whole_area {
            summary.notes.push(
                "Nothing was found. If the drive was formatted, try again with “Search the whole drive” turned on."
                    .into(),
            );
        }
        let left = unsorted_notes(&summary);
        summary.notes.extend(left);
        if summary.erased > 0 {
            summary.notes.push(format!(
                "{} file{} came back with {} name but no content: the drive had already erased {}. This is common on SSDs. {} in the “{}” folder.",
                summary.erased,
                if summary.erased == 1 { "" } else { "s" },
                if summary.erased == 1 { "its" } else { "their" },
                if summary.erased == 1 { "it" } else { "them" },
                if summary.erased == 1 { "It is" } else { "They are" },
                super::organize::ERASED_FOLDER
            ));
        }
        write_report(&session, &summary, &label);
        drop(guard);
        finished.store(true, Ordering::SeqCst);
        emit(ScanEvent::Done(summary));
    });
    Ok(job)
}

/// Progress while old folders are looked for, then copied out.
fn names_progress(c: &fatnames::Counters, base: u64, since: Instant, stopping: bool) -> ScanEvent {
    let (looked, to_look) = (c.looked.load(Ordering::Relaxed), c.to_look.load(Ordering::Relaxed));
    let (copied, to_copy) = (c.copied.load(Ordering::Relaxed), c.to_copy.load(Ordering::Relaxed));
    let folders = c.folders.load(Ordering::Relaxed);
    let copying = to_copy > 0;
    let percent = if copying {
        Some((copied as f32 / to_copy as f32 * 100.0).min(100.0))
    } else if to_look > 0 {
        Some((looked as f32 / to_look as f32 * 100.0).min(100.0))
    } else {
        None
    };
    let secs = since.elapsed().as_secs_f64();
    let eta = (!copying && looked > 0 && secs > 5.0)
        .then(|| (to_look.saturating_sub(looked) as f64 * secs / looked as f64) as u64);
    ScanEvent::Progress {
        phase: "names".into(),
        label: "Old folders — finding files with their real names".into(),
        percent,
        files_found: base + copied,
        eta_secs: eta,
        pass: None,
        detail: if stopping {
            "Stopping…".into()
        } else if copying {
            format!("Copying {copied} of {to_copy} file{} with {} name{}", plural_s(to_copy), if to_copy == 1 { "its" } else { "their" }, plural_s(to_copy))
        } else {
            format!(
                "{} of {} of free space looked through · {folders} old folder{} found",
                human_size(looked),
                human_size(to_look),
                plural_s(folders)
            )
        },
    }
}

fn plural_s(n: u64) -> &'static str {
    if n == 1 {
        ""
    } else {
        "s"
    }
}

/// Shown when permission was given but the scan never reported in.
const NOT_STARTED: &str = if cfg!(target_os = "macos") {
    "Your password was accepted, but the scan couldn't start in the save folder. \
Choose a save folder on this Mac's own drive (for example your home folder), or allow RecovMe in \
System Settings → Privacy & Security → Full Disk Access, then try again. Nothing on the drive was changed."
} else {
    "Permission was given, but the scan couldn't start in the save folder. \
Choose another save folder on this computer, then try again. Nothing on the drive was changed."
};

/// Shown when Deep Scan has run for two minutes and has not read anything yet.
const NO_PROGRESS: &str = if cfg!(target_os = "macos") {
    "Still getting ready. A very large drive can take several minutes. If nothing changes after ten minutes, \
press Stop, check the cable, and allow RecovMe in System Settings → Privacy & Security → Full Disk Access."
} else {
    "Still getting ready. A very large drive can take several minutes. If nothing changes after ten minutes, \
press Stop and check that the drive is still connected."
};

/// Checks the save folder and picks a fresh "Recovered - <drive> - <date>" folder in it
/// (not created yet).
pub(crate) fn new_session(opts: &ScanOptions) -> Result<PathBuf, String> {
    let mut out_root = PathBuf::from(&opts.output_dir);
    if out_root.is_relative() {
        if let Ok(abs) = fs::canonicalize(&out_root) {
            out_root = abs;
        }
    }
    if !out_root.is_dir() {
        return Err("The save folder doesn't exist. Please pick another one.".into());
    }
    check_output_not_on_source(
        &opts.output_dir,
        &opts.device,
        opts.bsd_name.as_deref(),
        &opts.source_mounts,
    )?;
    let stamp = chrono::Local::now().format("%Y-%m-%d %H.%M");
    let base = format!("Recovered - {} - {stamp}", safe_name(&opts.device_label));
    // The folder is made here, new and private: a name that already exists
    // (a link included) is never reused.
    let mut name = base.clone();
    let mut n = 2;
    loop {
        let session = out_root.join(&name);
        match make_private_dir(&session) {
            Ok(()) => return Ok(session),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists && n < 10_000 => {
                name = format!("{base} ({n})");
                n += 1;
            }
            Err(e) => return Err(format!("Can't write to the save folder: {e}")),
        }
    }
}

/// Gives the results folder back to the user, then removes it if the scan
/// left nothing in it.
fn discard(guard: FolderGuard, session: &Path) {
    drop(guard);
    remove_if_empty(session);
}

/// Remove a session folder that holds nothing but the engines' work files
/// (".recovme" and the ".recovme-stop" file).
pub(crate) fn remove_if_empty(session: &Path) {
    let has_results = fs::read_dir(session)
        .map(|it| it.flatten().any(|e| !e.file_name().to_string_lossy().starts_with(".recovme")))
        .unwrap_or(true);
    if !has_results {
        let _ = fs::remove_dir_all(session);
    }
}

/// First meaningful error line from an engine's output.
fn engine_error(out: &Path) -> Option<String> {
    let text = tail(out, 16 * 1024);
    text.split(['\n', '\r'])
        .map(|l| l.trim())
        .find(|l| {
            let low = l.to_ascii_lowercase();
            (low.contains("unable to") || low.contains("cannot") || low.contains("error") || low.contains("permission denied"))
                && l.len() < 200
        })
        .map(|l| l.trim_end_matches('.').to_string())
}

/// What PhotoRec is told to do with the drive it is given. "partition_none":
/// what is searched is the drive or volume itself, from its first to its last
/// byte. Without it, PhotoRec looks for a list of partitions and then searches
/// only the first one, so a whole drive would be searched in part.
/// "blocksize,512": a file may begin at any sector. Without it, PhotoRec guesses
/// larger steps from the first ten files it finds, and skips every file that
/// begins between two steps, as on a second partition, without saying so.
fn deep_command(whole_area: bool, categories: &[String]) -> String {
    let area = if whole_area { "wholespace" } else { "freespace" };
    format!("partition_none,blocksize,512,{area},options,keep_corrupted_file_no,{},search", photorec_fileopt(categories))
}

/// PhotoRec on Windows is a Cygwin program: give it forward slashes.
fn path_arg(p: &Path, for_photorec: bool) -> String {
    let s = p.to_string_lossy().to_string();
    if cfg!(windows) && for_photorec {
        s.replace('\\', "/")
    } else {
        s
    }
}

fn new_previews(dir: &Path, seen: &mut HashSet<PathBuf>, recursive: bool) -> Vec<FoundFile> {
    let mut out = Vec::new();
    let walker = walkdir::WalkDir::new(dir).max_depth(if recursive { 64 } else { 1 });
    for e in walker.into_iter().filter_map(|e| e.ok()) {
        if !e.file_type().is_file() {
            continue;
        }
        let p = e.path().to_path_buf();
        if seen.contains(&p) {
            continue;
        }
        let ext = p.extension().map(|x| x.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
        let size = e.metadata().map(|m| m.len()).unwrap_or(0);
        // Wait until a file looks complete and is big enough to be a real photo.
        if !previewable(&ext) || size < 20 * 1024 {
            continue;
        }
        seen.insert(p.clone());
        out.push(FoundFile {
            name: e.file_name().to_string_lossy().to_string(),
            path: p.to_string_lossy().to_string(),
            category: "photos".into(),
            size,
        });
    }
    out
}

// ───────────── unmount / remount (macOS) ─────────────

#[derive(Clone)]
struct Remount {
    #[allow(dead_code)]
    bsd: Option<String>,
    #[allow(dead_code)]
    whole: bool,
}

/// macOS: unmount every volume on the physical disk being scanned (this also covers
/// APFS volumes, which live on a separate synthesized disk). Saving to the same
/// physical disk is refused earlier, so nothing the app needs is unmounted.
fn unmount_if_wanted(opts: &ScanOptions) -> (Remount, Option<String>) {
    #[cfg(target_os = "macos")]
    if opts.unmount {
        if let Some(b) = &opts.bsd_name {
            let whole = whole_disk_id(b);
            let out = cmd("diskutil").args(["unmountDisk", &whole]).output();
            return match out {
                Ok(o) if o.status.success() => (Remount { bsd: Some(whole), whole: true }, None),
                _ => (
                    Remount { bsd: None, whole: false },
                    Some("The drive couldn't be unmounted (something may be using it), so it was scanned while mounted. Avoid copying anything onto it.".into()),
                ),
            };
        }
    }
    let _ = opts;
    (Remount { bsd: None, whole: false }, None)
}

#[cfg(target_os = "macos")]
fn whole_disk_id(id: &str) -> String {
    let id = id.trim_start_matches("/dev/").trim_start_matches('r');
    match id.strip_prefix("disk").and_then(|rest| rest.find('s').map(|i| 4 + i)) {
        Some(cut) => id[..cut].to_string(),
        None => id.to_string(),
    }
}

fn remount_now(r: &Remount) {
    #[cfg(target_os = "macos")]
    if let Some(b) = &r.bsd {
        let verb = if r.whole { "mountDisk" } else { "mount" };
        let _ = cmd("diskutil").args([verb, b]).output();
    }
    let _ = r;
}

// ───────────── runners ─────────────

/// Standard base64 (no external crate needed for this one use).
#[cfg(unix)]
fn base64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity((data.len() + 2) / 3 * 4);
    for c in data.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        out.push(T[(n >> 18) as usize & 63] as char);
        out.push(T[(n >> 12) as usize & 63] as char);
        out.push(if c.len() > 1 { T[(n >> 6) as usize & 63] as char } else { '=' });
        out.push(if c.len() > 2 { T[n as usize & 63] as char } else { '=' });
    }
    out
}

/// Extra codesign requirement for the engines: when this copy of RecovMe is the
/// official build (signed by the developer's Team ID), the engines must be signed
/// by the same team. Self-built copies only get the integrity check.
#[cfg(target_os = "macos")]
fn engine_requirement() -> String {
    const OFFICIAL_TEAM: &str = "GH6TUBY83F";
    let own_team = std::env::current_exe()
        .ok()
        .and_then(|exe| cmd("/usr/bin/codesign").args(["-dv", "--verbose=2"]).arg(exe).output().ok())
        .map(|o| String::from_utf8_lossy(&o.stderr).to_string())
        .and_then(|txt| txt.lines().find_map(|l| l.strip_prefix("TeamIdentifier=").map(|t| t.trim().to_string())));
    if own_team.as_deref() == Some(OFFICIAL_TEAM) {
        format!(" -R={}", shq(&format!("anchor apple generic and certificate leaf[subject.OU] = \"{OFFICIAL_TEAM}\"")))
    } else {
        String::new()
    }
}
#[cfg(all(unix, not(target_os = "macos")))]
fn engine_requirement() -> String {
    String::new()
}

/// The shell script the scan runs as root (macOS: one password prompt).
///
/// Root never writes through a path the user's other software could change:
///   - it makes the work folder itself (`mkdir` refuses a name that already
///     exists, links included), steps into it, and checks it really is inside the
///     session folder (same device and inode as the app saw) and still empty;
///   - from then on every write is relative to that folder, or goes to the status
///     file it opened once (fd 3), so renaming or swapping folders above it
///     changes nothing;
///   - the stop file is only looked at, never written;
///   - each engine (macOS: its signature) and a disk image (the same plain
///     file) are checked right before the engine starts;
///   - at the end the work folder is handed back to the user before "DONE".
/// Drives that don't keep file owners (exFAT, FAT, or "Ignore ownership" turned
/// on) can't close the folder to other programs. That is accepted rather than
/// refusing such drives: it needs software already running as the user, during
/// a scan the user started and gave the password for.
#[cfg(unix)]
fn runner_script(steps: &[Step], work: &Path, stop: &Path, jail: Option<&Path>) -> String {
    use std::os::unix::fs::MetadataExt;
    let uid = unsafe { libc::getuid() };
    let gid = unsafe { libc::getgid() };
    let session = work.parent().unwrap_or(work);
    let work_name = work.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| ".recovme".into());
    // The folder itself, never what a link in its place points to.
    let want = fs::symlink_metadata(session).map(|m| format!("{}:{}", m.dev(), m.ino())).unwrap_or_default();
    let mac = cfg!(target_os = "macos");
    let stat_id = if mac { "stat -f %d:%i" } else { "stat -c %d:%i" };
    let no_acl = if mac { "chmod -N . 2>/dev/null" } else { ":" };
    // -P -h: a link inside the folder is changed itself, never what it points to.
    let hand_back = if uid != 0 { format!("chown -R -P -h {uid}:{gid} . 2>/dev/null") } else { ":".into() };
    let mut s = format!("#!/bin/sh\n{SYSTEM_PATH}\n# RecovMe scan runner (read-only on the source drive)\n");
    s.push_str(&format!(
        "SESSION={}\nWORK={}\nSTOP={}\nWANT={}\nE=\nREADY=\nHANDED=\n",
        shq(&session.to_string_lossy()),
        shq(&work_name),
        shq(&stop.to_string_lossy()),
        shq(&want)
    ));
    s.push_str(&format!(
        r#"umask 022
export TERM=xterm-256color
hand_back() {{
  if [ -n "$READY" ] && [ -z "$HANDED" ]; then {hand_back}; HANDED=1; fi
}}
cleanup() {{
  hand_back
  if [ -n "$E" ]; then /bin/rm -rf "$E"; fi
}}
trap cleanup EXIT
fail() {{ hand_back; echo "FAIL $*" >&3; exit 1; }}
same_file() {{ [ -f "$1" ] && [ ! -L "$1" ] && [ "$({stat_id} "$1")" = "$2" ]; }}
run_step() {{
  phase="$1"; out="$2"; shift 2
  echo "PHASE $phase" >&3
  nice -n 10 "$@" </dev/null >"$out" 2>&1 3>&- &
  pid=$!
  while kill -0 "$pid" 2>/dev/null; do
    if [ -f "$STOP" ]; then kill "$pid" 2>/dev/null; sleep 2; kill -9 "$pid" 2>/dev/null; break; fi
    sleep 1
  done
  wait "$pid"; rc=$?
  echo "END $phase $rc" >&3
}}
cd "$SESSION" && [ "$({stat_id} .)" = "$WANT" ] && mkdir "$WORK" && cd "$WORK" || exit 1
[ "$({stat_id} ..)" = "$WANT" ] || exit 1
chown 0:0 . 2>/dev/null; chmod 755 . 2>/dev/null; {no_acl}
[ -z "$(ls -A .)" ] || exit 1
READY=1
set -C
exec 3>status || exit 1
echo START >&3
mkdir quick deep || fail "cannot create the work folder"
"#
    ));
    // On macOS each engine is checked right before it starts: intact and, in the
    // official build, signed by the same developer as RecovMe. It runs from inside
    // the app (not a copy), so macOS keeps treating it as RecovMe for the folders
    // and drives the user gave RecovMe access to (a copy elsewhere loses that).
    let req = if mac { engine_requirement() } else { String::new() };
    for st in steps {
        let program = shq(&st.program.to_string_lossy());
        // The engine's screen output goes next to the status file, by name only.
        let out = st.out.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| format!("{}.out", st.phase));
        let mut line = format!("run_step {} {} {}", st.phase, shq(&out), program);
        for a in &st.args {
            line.push(' ');
            line.push_str(&shq(a));
        }
        // A disk image must still be the same plain file the app picked (not
        // swapped for a link to something else) right before root reads it.
        let mut check = String::new();
        if mac {
            // A downloaded app is quarantined; clear it on the engine so macOS lets it run.
            check.push_str(&format!(
                "/usr/bin/xattr -d com.apple.quarantine {program} 2>/dev/null; \
                 /usr/bin/codesign --verify --strict{req} {program} 2>/dev/null || \
                 fail \"A recovery engine failed its safety check. Download RecovMe again from recovme.app.\"; "
            ));
        }
        if let Some(img) = &st.image {
            let id = fs::metadata(img).map(|m| format!("{}:{}", m.dev(), m.ino())).unwrap_or_default();
            check.push_str(&format!(
                "same_file {} {} || fail \"the disk image changed while the scan was starting\"; ",
                shq(&img.to_string_lossy()),
                shq(&id)
            ));
        }
        s.push_str(&format!("[ -f \"$STOP\" ] || {{ {check}{line}; }}\n"));
    }
    // The app starts tidying the results as soon as it sees DONE.
    s.push_str("hand_back\necho DONE >&3\n");
    match jail {
        None => s,
        Some(dir) => sandboxed(&s, dir, steps),
    }
}

/// The first line of the scan's scripts: only the system's own tools.
#[cfg(unix)]
const SYSTEM_PATH: &str = "PATH=/usr/bin:/bin:/usr/sbin:/sbin; export PATH";

/// How a Mac starts the script: in a shell with a clean environment.
#[cfg(any(target_os = "macos", all(unix, test)))]
fn mac_start(b64: &str) -> String {
    format!(
        "do shell script \"/bin/echo {b64} | /usr/bin/base64 -D | /usr/bin/env -i PATH=/usr/bin:/bin:/usr/sbin:/sbin /bin/sh >/dev/null 2>&1 &\" with administrator privileges with prompt \"RecovMe needs your password to read the drive. Nothing on the drive will be changed.\""
    )
}

/// The same script, run inside a macOS sandbox that lets it write only into
/// the results folder (and /dev/null): every other write is refused, links
/// included, since the sandbox judges the real path. The engines are taken out
/// of quarantine first, which the sandbox wouldn't allow.
#[cfg(unix)]
fn sandboxed(script: &str, dir: &Path, steps: &[Step]) -> String {
    let lit = |s: &str| s.replace('\\', "\\\\").replace('"', "\\\"");
    let profile = format!(
        "(version 1)(allow default)(deny file-write*)(allow file-write* (subpath \"{}\") (literal \"/dev/null\"))",
        lit(&dir.to_string_lossy())
    );
    let mut s = format!("#!/bin/sh\n{SYSTEM_PATH}\n# RecovMe scan runner, in a sandbox that only writes into the results folder\n");
    for st in steps {
        s.push_str(&format!("/usr/bin/xattr -d com.apple.quarantine {} 2>/dev/null\n", shq(&st.program.to_string_lossy())));
    }
    s.push_str(&format!("exec /usr/bin/sandbox-exec -p {} /bin/sh -c {}\n", shq(&profile), shq(script)));
    s
}

/// The results folder is on a drive that doesn't keep file owners: FAT32,
/// exFAT, NTFS, a network share, or "Ignore ownership on this volume" turned
/// on. Anything the system can't vouch for counts as such.
#[cfg(unix)]
fn owners_ignored(dir: &Path) -> bool {
    let real = fs::canonicalize(dir).unwrap_or_else(|_| dir.to_path_buf());
    match cmd("/sbin/mount").output() {
        Ok(o) if o.status.success() => mount_ignores_owners(&String::from_utf8_lossy(&o.stdout), &real),
        _ => true,
    }
}

/// Reads `mount`'s list (macOS: "dev on /path (apfs, local, noowners)",
/// Linux: "dev on /path type ext4 (rw,relatime)") for the volume that holds
/// `path`: the one with the longest mount point above it.
#[cfg_attr(windows, allow(dead_code))]
pub(crate) fn mount_ignores_owners(list: &str, path: &Path) -> bool {
    const KEEPS_OWNERS: [&str; 9] = ["apfs", "hfs", "ufs", "zfs", "ext2", "ext3", "ext4", "xfs", "btrfs"];
    let mut best: Option<(usize, bool)> = None;
    for line in list.lines() {
        let Some((_, rest)) = line.split_once(" on ") else { continue };
        let Some(open) = rest.rfind(" (") else { continue };
        let (head, opts) = (&rest[..open], rest[open + 2..].trim_end().trim_end_matches(')'));
        let (point, fstype, options): (&str, String, Vec<String>) = match head.rfind(" type ") {
            Some(i) => (
                &head[..i],
                head[i + 6..].trim().to_ascii_lowercase(),
                opts.split(',').map(|o| o.trim().to_ascii_lowercase()).collect(),
            ),
            None => {
                let mut parts = opts.split(',').map(|o| o.trim().to_ascii_lowercase());
                let fstype = parts.next().unwrap_or_default();
                (head, fstype, parts.collect())
            }
        };
        if !path.starts_with(point) {
            continue;
        }
        let ignored = !KEEPS_OWNERS.contains(&fstype.as_str()) || options.iter().any(|o| o == "noowners");
        if best.map_or(true, |(len, _)| point.len() > len) {
            best = Some((point.len(), ignored));
        }
    }
    best.map_or(true, |(_, ignored)| ignored)
}

#[cfg(unix)]
#[allow(clippy::too_many_arguments)]
fn launch(
    steps: &[Step],
    work: &Path,
    _status: &Path,
    stop: &Path,
    _stop_flag: Arc<AtomicBool>,
    launch_failed: Arc<std::sync::Mutex<Option<String>>>,
    launched_at: Arc<std::sync::Mutex<Option<Instant>>>,
    tasks: Vec<Task>,
    jail: Option<PathBuf>,
) -> Result<(), String> {
    // The app's own work before the engines is Windows-only for now.
    if !tasks.is_empty() {
        return Err("This option is only available on Windows.".into());
    }
    // The script is handed straight to the root shell, never written to a file:
    // a file in a folder the user owns could be swapped by other software between
    // being written and being run as root. Base64 keeps it free of quoting issues.
    // It writes the status file as "<work>/status" (see `runner_script`).
    let script = runner_script(steps, work, stop, jail.as_deref());
    let b64 = base64(script.as_bytes());
    let is_root = unsafe { libc::geteuid() } == 0;

    #[cfg(target_os = "macos")]
    let mut child_cmd = {
        if is_root {
            let mut c = cmd("/bin/sh");
            c.args(["-c", &script]);
            c
        } else {
            let mut c = cmd("/usr/bin/osascript");
            c.args(["-e", &mac_start(&b64)]);
            c
        }
    };
    #[cfg(not(target_os = "macos"))]
    let mut child_cmd = {
        let _ = &b64;
        if is_root {
            let mut c = cmd("/bin/sh");
            c.args(["-c", &script]);
            c
        } else {
            let mut c = cmd("pkexec");
            c.args(["/bin/sh", "-c", &script]);
            c
        }
    };
    child_cmd.stdin(std::process::Stdio::null());
    child_cmd.stdout(std::process::Stdio::null());
    child_cmd.stderr(std::process::Stdio::piped());
    let child = child_cmd.spawn().map_err(|e| format!("Couldn't start the scan: {e}"))?;
    std::thread::spawn(move || {
        let out = child.wait_with_output();
        match out {
            Ok(o) if o.status.success() => *launched_at.lock().unwrap() = Some(Instant::now()),
            Ok(o) => {
                let err = String::from_utf8_lossy(&o.stderr).to_string();
                let msg = if err.contains("-128") || err.to_lowercase().contains("cancel") || o.status.code() == Some(126) {
                    "Permission wasn't given. Your password is needed so the app can read the drive (it never changes anything on it).".to_string()
                } else {
                    format!("Couldn't start the scan: {}", err.trim())
                };
                *launch_failed.lock().unwrap() = Some(msg);
            }
            Err(e) => *launch_failed.lock().unwrap() = Some(format!("Couldn't start the scan: {e}")),
        }
    });
    Ok(())
}

#[cfg(windows)]
#[allow(clippy::too_many_arguments)]
fn launch(
    steps: &[Step],
    work: &Path,
    status: &Path,
    stop: &Path,
    stop_flag: Arc<AtomicBool>,
    _launch_failed: Arc<std::sync::Mutex<Option<String>>>,
    _launched_at: Arc<std::sync::Mutex<Option<Instant>>>,
    tasks: Vec<Task>,
    _jail: Option<PathBuf>,
) -> Result<(), String> {
    use std::io::Write;
    let steps: Vec<(String, PathBuf, Vec<String>, PathBuf, Option<String>)> = steps
        .iter()
        .map(|s| (s.phase.to_string(), s.program.clone(), s.args.clone(), s.out.clone(), s.drive.clone()))
        .collect();
    let work = work.to_path_buf();
    let status = status.to_path_buf();
    let stop = stop.to_path_buf();
    let append = move |line: &str| {
        if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(&status) {
            let _ = writeln!(f, "{line}");
        }
    };
    // The engines find their own libraries next to them, then Windows' own:
    // never in folders from the user's PATH, which other programs can change.
    let sys32 = super::util::system32();
    let windir = sys32.parent().map(Path::to_path_buf).unwrap_or_else(|| sys32.clone());
    std::thread::spawn(move || {
        append("START");
        let stopped = || stop_flag.load(Ordering::SeqCst) || stop.exists();
        let mut go_on = true;
        for task in tasks {
            if stopped() {
                break;
            }
            append(&format!("PHASE {}", task.phase));
            let ok = (task.run)(&stopped);
            append(&format!("END {} {}", task.phase, if ok { 0 } else { 1 }));
            if !ok {
                go_on = false;
                break;
            }
        }
        for (phase, program, mut args, out, drive) in steps {
            if !go_on || stopped() {
                break;
            }
            append(&format!("PHASE {phase}"));
            if let Some(drive) = drive {
                let Some(name) = super::drivename::for_engine(&drive) else {
                    let _ = fs::write(&out, "Windows was unable to say which disk it is on");
                    append(&format!("END {phase} -1"));
                    continue;
                };
                for a in args.iter_mut().filter(|a| **a == drive) {
                    a.clone_from(&name);
                }
            }
            let Ok(outf) = fs::File::create(&out) else {
                append(&format!("END {phase} -1"));
                continue;
            };
            let errf = outf.try_clone().ok();
            let mut c = cmd_in_background(&program.to_string_lossy());
            c.args(&args).current_dir(&work).stdin(std::process::Stdio::null()).stdout(outf);
            if let Some(e) = errf {
                c.stderr(e);
            }
            if let Some(dir) = program.parent() {
                // Cygwin / TSK DLLs sit next to the engine.
                c.env("PATH", format!("{};{};{}", dir.to_string_lossy(), sys32.display(), windir.display()));
            }
            match c.spawn() {
                Ok(mut child) => {
                    let rc = loop {
                        if stop_flag.load(Ordering::SeqCst) {
                            let _ = child.kill();
                            let _ = child.wait();
                            break -1;
                        }
                        match child.try_wait() {
                            Ok(Some(s)) => break s.code().unwrap_or(-1),
                            Ok(None) => std::thread::sleep(Duration::from_millis(400)),
                            Err(_) => break -1,
                        }
                    };
                    append(&format!("END {phase} {rc}"));
                }
                Err(e) => append(&format!("END {phase} -1 {e}")),
            }
        }
        append("DONE");
    });
    Ok(())
}

/// (free bytes, total bytes) of the volume mounted at `path`.
#[cfg(unix)]
fn disk_space(path: &str) -> Option<(u64, u64)> {
    let c = std::ffi::CString::new(path).ok()?;
    let mut st: libc::statvfs = unsafe { std::mem::zeroed() };
    if unsafe { libc::statvfs(c.as_ptr(), &mut st) } != 0 {
        return None;
    }
    let unit = st.f_frsize as u64;
    Some((st.f_bfree as u64 * unit, st.f_blocks as u64 * unit))
}

#[cfg(windows)]
fn disk_space(path: &str) -> Option<(u64, u64)> {
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "kernel32")]
    extern "system" {
        fn GetDiskFreeSpaceExW(dir: *const u16, avail: *mut u64, total: *mut u64, free: *mut u64) -> i32;
    }
    let wide: Vec<u16> = std::ffi::OsStr::new(path).encode_wide().chain(Some(0)).collect();
    let (mut avail, mut total, mut free) = (0u64, 0u64, 0u64);
    let ok = unsafe { GetDiskFreeSpaceExW(wide.as_ptr(), &mut avail, &mut total, &mut free) };
    (ok != 0).then_some((free, total))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_which_drives_keep_file_owners() {
        let mac = "/dev/disk3s1s1 on / (apfs, sealed, local, read-only, journaled)\n\
/dev/disk3s5 on /System/Volumes/Data (apfs, local, journaled, nobrowse, protect, root data)\n\
/dev/disk4s1 on /Volumes/Card (exfat, local, nodev, nosuid, noowners, noatime, fskit)\n\
/dev/disk5s1 on /Volumes/Backup (apfs, local, nodev, nosuid, journaled, noowners)\n\
/dev/disk6s2 on /Volumes/Work (apfs, local, nodev, nosuid, journaled)\n\
//ann@nas/share on /Volumes/share (smbfs, nodev, nosuid, mounted by ann)\n";
        assert!(!mount_ignores_owners(mac, Path::new("/Users/ann/Recovered - Card")));
        assert!(mount_ignores_owners(mac, Path::new("/Volumes/Card/Recovered")));
        assert!(mount_ignores_owners(mac, Path::new("/Volumes/Backup/Recovered")));
        assert!(!mount_ignores_owners(mac, Path::new("/Volumes/Work/Recovered")));
        assert!(mount_ignores_owners(mac, Path::new("/Volumes/share/x")));
        // "/Volumes/Card 2" is not on "/Volumes/Card".
        assert!(!mount_ignores_owners(mac, Path::new("/Volumes/Card 2/x")));
        let linux = "/dev/sda2 on / type ext4 (rw,relatime)\n/dev/sdb1 on /media/ann/CARD type vfat (rw,nosuid,uid=1000)\n";
        assert!(!mount_ignores_owners(linux, Path::new("/home/ann/x")));
        assert!(mount_ignores_owners(linux, Path::new("/media/ann/CARD/x")));
        // Nothing known about it: treated as not keeping owners.
        assert!(mount_ignores_owners("", Path::new("/x")));
    }

    #[cfg(unix)]
    #[test]
    fn the_sandbox_only_lets_the_scan_write_into_the_results_folder() {
        let steps = vec![Step {
            phase: "deep",
            program: PathBuf::from("/Applications/RecovMe.app/Contents/Resources/photorec"),
            args: vec!["/d".into()],
            out: PathBuf::from("deep.out"),
            image: None,
            drive: None,
        }];
        let s = sandboxed("echo hi", Path::new("/Volumes/Card/Recovered \"x\""), &steps);
        assert!(s.contains("xattr -d com.apple.quarantine '/Applications/RecovMe.app/Contents/Resources/photorec'"));
        assert!(s.contains(r#"(subpath "/Volumes/Card/Recovered \"x\"")"#));
        assert!(s.contains("exec /usr/bin/sandbox-exec -p '(version 1)(allow default)(deny file-write*)"));
        assert!(s.trim_end().ends_with("/bin/sh -c 'echo hi'"));
    }

    #[test]
    fn deep_scan_searches_the_drive_itself_not_its_first_partition() {
        let photos = vec!["photos".to_string()];
        assert!(deep_command(true, &photos).starts_with("partition_none,blocksize,512,wholespace,options,"));
        assert!(deep_command(false, &photos).starts_with("partition_none,blocksize,512,freespace,options,"));
        assert!(deep_command(true, &[]).ends_with(",search"));
    }

    #[cfg(unix)]
    #[test]
    fn the_scan_starts_with_a_clean_environment() {
        let start = mac_start("QUJD");
        assert!(start.contains("| /usr/bin/base64 -D | /usr/bin/env -i PATH=/usr/bin:/bin:/usr/sbin:/sbin /bin/sh >/dev/null"));
        let work = std::env::temp_dir().join("recovme-clean/.recovme");
        let plain = runner_script(&[], &work, &work.join("stop"), None);
        let jailed = runner_script(&[], &work, &work.join("stop"), Some(Path::new("/Volumes/Card/Recovered")));
        for s in [&plain, &jailed] {
            assert_eq!(s.lines().nth(1), Some(SYSTEM_PATH));
        }
        // The script inside the sandbox sets it too.
        assert_eq!(jailed.matches(SYSTEM_PATH).count(), 2);
    }
}
