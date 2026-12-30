// RecovMe — Copyright © 2026 Dhan Denvert Asuncion
// SPDX-License-Identifier: GPL-3.0-or-later (with additional terms: see NOTICE.md)
//! Safe Copy: copies a failing drive into an image file once, before any
//! search touches it.
//!
//! A dying drive gets worse every time it is read, and a scan reads some areas
//! more than once. Safe Copy reads every part once, in order, in three passes:
//!   1. forward in big pieces; where a read fails it does not insist, it jumps
//!      ahead, further each time the drive fails again;
//!   2. backward over what pass 1 jumped, in big pieces, so the readable part
//!      just after a damaged area is reached from the other side;
//!   3. over the damaged areas in small pieces, to save what still reads.
//! Everything readable is safe after the first two passes; the third can be cut
//! short at any time. What could not be read stays zeros in the copy, and a map
//! in GNU ddrescue's format says exactly which parts those are (ddrescue can
//! carry on from it).
//!
//! The drive is only ever opened for reading, and the copy is a new file: an
//! existing file is never written over.

use std::fs::{File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::Path;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::time::{Duration, Instant};

/// Bytes read at once in the first two passes.
const CHUNK: u64 = 1 << 20;
/// Bytes read at once when going back over a damaged area.
const PIECE: u64 = 4096;
/// The longest jump past a damaged area.
const MAX_SKIP: u64 = 64 << 20;
/// Failed small pieces in a row after which part of a damaged area is jumped.
const DEAD_RUN: u32 = 32;
/// How often the map is saved while copying.
const SAVE_EVERY: Duration = Duration::from_secs(30);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    /// Read and copied.
    Good,
    /// Tried in small pieces, and the drive could not read it.
    Bad,
    /// Tried once in a big piece, which failed; not yet tried in small pieces.
    Failed,
    /// Not read (yet).
    Untried,
}

impl State {
    /// The letter GNU ddrescue uses for it.
    fn letter(self) -> char {
        match self {
            State::Good => '+',
            State::Bad => '-',
            State::Failed => '*',
            State::Untried => '?',
        }
    }
}

/// What each part of the drive turned out to be: sorted, covering the whole
/// drive without gaps, neighbours with the same state merged.
#[derive(Debug, Clone)]
pub struct Map {
    parts: Vec<(u64, u64, State)>,
    size: u64,
}

impl Map {
    pub fn new(size: u64) -> Map {
        Map { parts: if size > 0 { vec![(0, size, State::Untried)] } else { Vec::new() }, size }
    }

    pub fn size(&self) -> u64 {
        self.size
    }

    /// Mark `len` bytes from `pos` (cut to the drive's size).
    pub fn mark(&mut self, pos: u64, len: u64, state: State) {
        let end = pos.saturating_add(len).min(self.size);
        if pos >= end {
            return;
        }
        // The parts that overlap pos..end: from the first one that ends after
        // pos, up to the last one that starts before end.
        let first = self.parts.partition_point(|&(p, s, _)| p + s <= pos);
        let last = first + self.parts[first..].partition_point(|&(p, _, _)| p < end);
        if first >= last {
            return; // can't happen: the parts cover the whole drive
        }
        let mut new: Vec<(u64, u64, State)> = Vec::with_capacity(3);
        let (p0, _, st0) = self.parts[first];
        if p0 < pos {
            new.push((p0, pos - p0, st0));
        }
        new.push((pos, end - pos, state));
        let (p1, s1, st1) = self.parts[last - 1];
        if p1 + s1 > end {
            new.push((end, p1 + s1 - end, st1));
        }
        let added = new.len();
        self.parts.splice(first..last, new);
        // Merge with the neighbours where the state is the same.
        let mut i = first.saturating_sub(1);
        let mut until = (first + added + 1).min(self.parts.len());
        while i + 1 < until {
            let (a, b) = (self.parts[i], self.parts[i + 1]);
            if a.2 == b.2 && a.0 + a.1 == b.0 {
                self.parts[i].1 += b.1;
                self.parts.remove(i + 1);
                until -= 1;
            } else {
                i += 1;
            }
        }
    }

    /// The drive turned out to end at `size`: forget everything after it.
    pub fn cut(&mut self, size: u64) {
        self.size = self.size.min(size);
        let end = self.size;
        self.parts.retain(|&(p, _, _)| p < end);
        if let Some(last) = self.parts.last_mut() {
            if last.0 + last.1 > end {
                last.1 = end - last.0;
            }
        }
    }

    /// Bytes in a given state.
    pub fn total(&self, state: State) -> u64 {
        self.parts.iter().filter(|p| p.2 == state).map(|p| p.1).sum()
    }

    /// Areas in a given state, as (position, length).
    pub fn areas(&self, state: State) -> Vec<(u64, u64)> {
        self.parts.iter().filter(|p| p.2 == state).map(|p| (p.0, p.1)).collect()
    }

    /// Areas in any of the given states, with touching ones joined.
    fn stretches(&self, states: &[State]) -> Vec<(u64, u64)> {
        let mut v: Vec<(u64, u64)> = Vec::new();
        for &(p, s, st) in &self.parts {
            if !states.contains(&st) {
                continue;
            }
            match v.last_mut() {
                Some(l) if l.0 + l.1 == p => l.1 += s,
                _ => v.push((p, s)),
            }
        }
        v
    }

    /// The map in GNU ddrescue's mapfile format.
    pub fn to_ddrescue(&self, source: &str, started: &str) -> String {
        let status = if self.total(State::Untried) > 0 {
            '?'
        } else if self.total(State::Failed) > 0 {
            '*'
        } else {
            '+'
        };
        let mut t = String::from("# Mapfile. Created by RecovMe Safe Copy, in GNU ddrescue's mapfile format.\n");
        t.push_str(&format!("# Source: {}\n", source.replace(['\n', '\r'], " ")));
        t.push_str(&format!("# Start time: {started}\n"));
        t.push_str("# '+' copied; '-' could not be read; '*' failed once, not retried; '?' not read.\n");
        t.push_str("# Everything but '+' is zeros in the copy.\n");
        t.push_str("# current_pos  current_status  current_pass\n");
        t.push_str(&format!("0x00000000     {status}               1\n"));
        t.push_str("#      pos        size  status\n");
        for &(p, s, st) in &self.parts {
            t.push_str(&format!("0x{p:08X}  0x{s:08X}  {}\n", st.letter()));
        }
        t
    }
}

/// Where Safe Copy is, for the progress display.
#[derive(Default)]
pub struct Progress {
    /// 1 and 2: copying everything readable. 3: going back over damaged areas.
    pub pass: AtomicU32,
    /// Bytes handled in this pass, and how many the pass has to handle.
    pub done: AtomicU64,
    pub todo: AtomicU64,
    /// Bytes copied so far, and bytes found unreadable so far.
    pub good: AtomicU64,
    pub bad: AtomicU64,
    /// Damaged areas met in the first pass.
    pub damaged_areas: AtomicU64,
}

/// Something that can be read at any position: the drive, or a test double.
pub trait Source {
    fn read_at(&mut self, pos: u64, buf: &mut [u8]) -> io::Result<usize>;
}

impl Source for File {
    fn read_at(&mut self, pos: u64, buf: &mut [u8]) -> io::Result<usize> {
        self.seek(SeekFrom::Start(pos))?;
        let mut got = 0;
        while got < buf.len() {
            match self.read(&mut buf[got..]) {
                Ok(0) => break,
                Ok(n) => got += n,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                // What was read before the error is still good.
                Err(_) if got > 0 => break,
                Err(e) => return Err(e),
            }
        }
        Ok(got)
    }
}

/// The drive is no longer there (unplugged, or it stopped answering at all):
/// going on would only mark the rest of it as damaged.
pub fn gone(e: &io::Error) -> bool {
    #[cfg(windows)]
    {
        // FILE_NOT_FOUND, PATH_NOT_FOUND, INVALID_HANDLE, NOT_READY,
        // NO_SUCH_DEVICE, MEDIA_CHANGED, DEVICE_NOT_CONNECTED
        matches!(e.raw_os_error(), Some(2 | 3 | 6 | 21 | 433 | 1110 | 1167))
    }
    #[cfg(unix)]
    {
        matches!(e.raw_os_error(), Some(libc::ENXIO | libc::ENODEV | libc::EBADF))
    }
}

/// How a copy ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outcome {
    /// The drive's real size (smaller than expected if it ended early).
    pub size: u64,
    pub good: u64,
    /// Bytes that could not be read (zeros in the copy).
    pub bad: u64,
    /// Bytes not read at all (stopped, or the drive vanished).
    pub untried: u64,
    pub stopped: bool,
    /// The drive stopped answering part-way.
    pub vanished: bool,
}

fn outcome(map: &Map, stopped: bool) -> Outcome {
    Outcome {
        size: map.size(),
        good: map.total(State::Good),
        bad: map.total(State::Bad) + map.total(State::Failed),
        untried: map.total(State::Untried),
        stopped,
        vanished: false,
    }
}

fn write_at<W: Write + Seek>(out: &mut W, pos: u64, data: &[u8]) -> io::Result<()> {
    out.seek(SeekFrom::Start(pos))?;
    out.write_all(data)
}

/// Copies `map.size()` bytes of `src` into `out`, in three passes (see the
/// module notes). `out` must already be that long and read as zeros where
/// nothing is written. `stop` is asked between reads; `checkpoint` gets the
/// map every 30 seconds. Errors are about the copy itself (the drive vanished,
/// or the copy can't be written); read errors on the drive are not errors.
pub fn copy<W: Write + Seek>(
    src: &mut dyn Source,
    out: &mut W,
    map: &mut Map,
    stop: &dyn Fn() -> bool,
    prog: &Progress,
    checkpoint: &mut dyn FnMut(&Map),
) -> io::Result<Outcome> {
    // Windows reads a drive straight into memory, past its cache, and some
    // drives need that memory to start on a 4 KB boundary.
    let mut raw = vec![0u8; (CHUNK + 4096) as usize];
    let off = match raw.as_ptr().align_offset(4096) {
        o if o < 4096 => o,
        _ => 0,
    };
    let buf = &mut raw[off..off + CHUNK as usize];
    let mut saved = Instant::now();
    let mut tick = |map: &Map| {
        if saved.elapsed() >= SAVE_EVERY {
            checkpoint(map);
            saved = Instant::now();
        }
    };

    // ── Pass 1: forward, big pieces, jumping past trouble ──
    prog.pass.store(1, Ordering::Relaxed);
    prog.todo.store(map.size(), Ordering::Relaxed);
    let mut pos = 0u64;
    let mut skip = CHUNK;
    let mut in_damage = false;
    while pos < map.size() {
        if stop() {
            return Ok(outcome(map, true));
        }
        let len = CHUNK.min(map.size() - pos);
        match src.read_at(pos, &mut buf[..len as usize]) {
            Ok(0) => {
                map.cut(pos); // the drive ends here
                break;
            }
            Ok(n) => {
                let n = n as u64;
                write_at(out, pos, &buf[..n as usize])?;
                map.mark(pos, n, State::Good);
                prog.good.fetch_add(n, Ordering::Relaxed);
                if n < len {
                    // A short read: the end of the drive, or a damaged spot.
                    let probe = PIECE.min(len - n) as usize;
                    if matches!(src.read_at(pos + n, &mut buf[..probe]), Ok(0)) {
                        map.cut(pos + n);
                        break;
                    }
                    map.mark(pos + n, len - n, State::Failed);
                    if !in_damage {
                        prog.damaged_areas.fetch_add(1, Ordering::Relaxed);
                    }
                    in_damage = true;
                } else {
                    in_damage = false;
                    skip = CHUNK;
                }
                pos += len;
            }
            Err(e) if gone(&e) => return Err(e),
            Err(_) => {
                map.mark(pos, len, State::Failed);
                if !in_damage {
                    prog.damaged_areas.fetch_add(1, Ordering::Relaxed);
                }
                in_damage = true;
                // Jump ahead, further each time; what is jumped stays "not read".
                pos += len;
                pos += (skip - CHUNK).min(map.size() - pos);
                skip = (skip * 2).min(MAX_SKIP);
            }
        }
        prog.done.store(pos.min(map.size()), Ordering::Relaxed);
        tick(&*map);
    }

    // ── Pass 2: backward over what pass 1 jumped, big pieces ──
    let jumped = map.areas(State::Untried);
    prog.pass.store(2, Ordering::Relaxed);
    prog.done.store(0, Ordering::Relaxed);
    prog.todo.store(jumped.iter().map(|a| a.1).sum(), Ordering::Relaxed);
    for &(start, len) in jumped.iter().rev() {
        let mut p = start + len; // the next read ends here
        let mut skip = CHUNK;
        while p > start {
            if stop() {
                return Ok(outcome(map, true));
            }
            let n = CHUNK.min(p - start);
            let at = p - n;
            match src.read_at(at, &mut buf[..n as usize]) {
                Ok(got) if got as u64 == n => {
                    write_at(out, at, &buf[..got])?;
                    map.mark(at, n, State::Good);
                    prog.good.fetch_add(n, Ordering::Relaxed);
                    skip = CHUNK;
                    p = at;
                    prog.done.fetch_add(n, Ordering::Relaxed);
                }
                Ok(got) => {
                    // Partly read: keep what came, leave the rest to pass 3.
                    let got = got as u64;
                    if got > 0 {
                        write_at(out, at, &buf[..got as usize])?;
                        map.mark(at, got, State::Good);
                        prog.good.fetch_add(got, Ordering::Relaxed);
                    }
                    map.mark(at + got, n - got, State::Failed);
                    p = at;
                    prog.done.fetch_add(n, Ordering::Relaxed);
                }
                Err(e) if gone(&e) => return Err(e),
                Err(_) => {
                    map.mark(at, n, State::Failed);
                    let extra = (skip - CHUNK).min(at - start);
                    p = at - extra;
                    skip = (skip * 2).min(MAX_SKIP);
                    prog.done.fetch_add(n + extra, Ordering::Relaxed);
                }
            }
            tick(&*map);
        }
    }

    // ── Pass 3: the damaged areas, small pieces ──
    let pending = map.stretches(&[State::Failed, State::Untried]);
    prog.pass.store(3, Ordering::Relaxed);
    prog.done.store(0, Ordering::Relaxed);
    prog.todo.store(pending.iter().map(|a| a.1).sum(), Ordering::Relaxed);
    for (start, len) in pending {
        let end = start + len;
        let mut p = start;
        let mut fails_in_row = 0u32;
        let mut jump = CHUNK;
        while p < end {
            if stop() {
                return Ok(outcome(map, true));
            }
            let n = PIECE.min(end - p);
            match src.read_at(p, &mut buf[..n as usize]) {
                Ok(got) if got > 0 => {
                    let got = got as u64;
                    write_at(out, p, &buf[..got as usize])?;
                    map.mark(p, got, State::Good);
                    prog.good.fetch_add(got, Ordering::Relaxed);
                    if got < n {
                        map.mark(p + got, n - got, State::Bad);
                        prog.bad.fetch_add(n - got, Ordering::Relaxed);
                    }
                    fails_in_row = 0;
                    jump = CHUNK;
                }
                Ok(_) => {
                    map.mark(p, n, State::Bad);
                    prog.bad.fetch_add(n, Ordering::Relaxed);
                    fails_in_row += 1;
                }
                Err(e) if gone(&e) => return Err(e),
                Err(_) => {
                    map.mark(p, n, State::Bad);
                    prog.bad.fetch_add(n, Ordering::Relaxed);
                    fails_in_row += 1;
                }
            }
            p += n;
            prog.done.fetch_add(n, Ordering::Relaxed);
            if fails_in_row >= DEAD_RUN {
                // A dead stretch: jump over part of it (it keeps its state),
                // further each time, and try again beyond it.
                let j = jump.min(end - p);
                p += j;
                prog.done.fetch_add(j, Ordering::Relaxed);
                fails_in_row = 0;
                jump = (jump * 2).min(MAX_SKIP);
            }
            tick(&*map);
        }
    }
    Ok(outcome(map, false))
}

/// Opens a drive for reading only, and says how big it is.
pub fn open_drive(device: &str) -> Result<(File, u64), String> {
    let src = File::open(device).map_err(|e| format!("The drive couldn't be opened for reading ({e})."))?;
    allow_whole_volume(&src);
    let size = device_size(&src)
        .filter(|&s| s > 0)
        .ok_or("RecovMe couldn't read the size of the drive, so it can't copy it.")?;
    Ok((src, size))
}

/// Makes the new, empty copy, as long as the drive. Never writes over a file.
pub fn create_copy(image: &Path, size: u64) -> Result<File, String> {
    let out = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(image)
        .map_err(|e| format!("The copy of the drive couldn't be made in the save folder ({e})."))?;
    if let Err(e) = out.set_len(size) {
        drop(out);
        let _ = std::fs::remove_file(image);
        return Err(format!(
            "There isn't room for a copy of the drive ({}) in the save folder ({e}). Choose a folder on a drive with more free space. A drive formatted as FAT32 can't hold a file over 4 GB.",
            super::util::human_size(size)
        ));
    }
    Ok(out)
}

/// Copies the drive into `out` (made by `create_copy`), saving the map next to
/// it as it goes and at the end, whatever happened.
pub fn run(
    mut src: File,
    mut out: File,
    size: u64,
    device: &str,
    map_file: &Path,
    stop: &dyn Fn() -> bool,
    prog: &Progress,
) -> Result<Outcome, String> {
    let started = chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string();
    let mut map = Map::new(size);
    let mut save = |m: &Map| {
        let _ = std::fs::write(map_file, m.to_ddrescue(device, &started));
    };
    let result = copy(&mut src, &mut out, &mut map, stop, prog, &mut save);
    save(&map);
    if map.size() < size {
        let _ = out.set_len(map.size());
    }
    match result {
        Ok(o) => Ok(o),
        Err(e) if gone(&e) => Ok(Outcome { vanished: true, ..outcome(&map, false) }),
        Err(e) => Err(format!("The copy of the drive couldn't be written ({e}). Check the free space in the save folder.")),
    }
}

#[cfg(windows)]
#[link(name = "kernel32")]
extern "system" {
    fn DeviceIoControl(
        device: std::os::windows::io::RawHandle,
        code: u32,
        in_buf: *mut core::ffi::c_void,
        in_size: u32,
        out_buf: *mut core::ffi::c_void,
        out_size: u32,
        returned: *mut u32,
        overlapped: *mut core::ffi::c_void,
    ) -> i32;
}

/// Windows: a volume's last sectors (outside its file system, such as NTFS's
/// spare boot sector) can only be read after this. A disk ignores it.
#[cfg(windows)]
fn allow_whole_volume(f: &File) {
    use std::os::windows::io::AsRawHandle;
    const FSCTL_ALLOW_EXTENDED_DASD_IO: u32 = 0x0009_0083;
    let mut got = 0u32;
    unsafe {
        DeviceIoControl(
            f.as_raw_handle(),
            FSCTL_ALLOW_EXTENDED_DASD_IO,
            std::ptr::null_mut(),
            0,
            std::ptr::null_mut(),
            0,
            &mut got,
            std::ptr::null_mut(),
        );
    }
}
#[cfg(not(windows))]
fn allow_whole_volume(_f: &File) {}

/// The size of a disk or volume (or of a plain file).
#[cfg(windows)]
fn device_size(f: &File) -> Option<u64> {
    use std::os::windows::io::AsRawHandle;
    const IOCTL_DISK_GET_LENGTH_INFO: u32 = 0x0007_405C;
    let mut len: i64 = 0;
    let mut got = 0u32;
    let ok = unsafe {
        DeviceIoControl(
            f.as_raw_handle(),
            IOCTL_DISK_GET_LENGTH_INFO,
            std::ptr::null_mut(),
            0,
            (&mut len as *mut i64).cast(),
            8,
            &mut got,
            std::ptr::null_mut(),
        )
    };
    if ok != 0 && got == 8 && len > 0 {
        return Some(len as u64);
    }
    f.metadata().ok().map(|m| m.len()).filter(|&n| n > 0)
}
#[cfg(not(windows))]
fn device_size(f: &File) -> Option<u64> {
    let mut f = f;
    let n = f.seek(SeekFrom::End(0)).ok()?;
    let _ = f.seek(SeekFrom::Start(0));
    (n > 0).then_some(n)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    /// A pretend drive: byte i is (i % 251), and reads that touch a bad range fail.
    struct Fake {
        size: u64,
        bad: Vec<(u64, u64)>,
        /// Reads that fail with "drive gone" from this position on.
        gone_at: Option<u64>,
        reads: u32,
    }

    impl Source for Fake {
        fn read_at(&mut self, pos: u64, buf: &mut [u8]) -> io::Result<usize> {
            self.reads += 1;
            if self.gone_at.is_some_and(|g| pos >= g) {
                #[cfg(unix)]
                return Err(io::Error::from_raw_os_error(libc::ENODEV));
                #[cfg(windows)]
                return Err(io::Error::from_raw_os_error(1167));
            }
            if pos >= self.size {
                return Ok(0);
            }
            let n = (buf.len() as u64).min(self.size - pos);
            let end = pos + n;
            if self.bad.iter().any(|&(s, l)| pos < s + l && s < end) {
                return Err(io::Error::new(io::ErrorKind::Other, "I/O error"));
            }
            for (i, b) in buf[..n as usize].iter_mut().enumerate() {
                *b = ((pos + i as u64) % 251) as u8;
            }
            Ok(n as usize)
        }
    }

    fn fake(size: u64, bad: Vec<(u64, u64)>) -> Fake {
        Fake { size, bad, gone_at: None, reads: 0 }
    }

    fn run_fake(src: &mut Fake, size: u64, stop: bool) -> (Vec<u8>, Map, io::Result<Outcome>) {
        let mut out = Cursor::new(vec![0u8; size as usize]);
        let mut map = Map::new(size);
        let r = copy(src, &mut out, &mut map, &|| stop, &Progress::default(), &mut |_| {});
        (out.into_inner(), map, r)
    }

    #[test]
    fn a_healthy_drive_is_copied_exactly() {
        let size = 3 * CHUNK + 12_288;
        let (img, map, o) = run_fake(&mut fake(size, vec![]), size, false);
        let o = o.unwrap();
        assert!(img.iter().enumerate().all(|(i, &b)| b == (i as u64 % 251) as u8));
        assert_eq!((o.good, o.bad, o.untried, o.stopped), (size, 0, 0, false));
        assert_eq!(map.areas(State::Good), vec![(0, size)]);
    }

    #[test]
    fn one_bad_sector_costs_only_its_piece() {
        let size = 4 * CHUNK;
        let bad_at = 2 * CHUNK + 5 * PIECE;
        let (img, map, o) = run_fake(&mut fake(size, vec![(bad_at, 512)]), size, false);
        let o = o.unwrap();
        assert_eq!((o.good, o.bad, o.untried), (size - PIECE, PIECE, 0));
        assert_eq!(map.areas(State::Bad), vec![(bad_at, PIECE)]);
        // Everything around the bad piece is the drive's own data; the piece is zeros.
        for (i, &b) in img.iter().enumerate() {
            let i = i as u64;
            if (bad_at..bad_at + PIECE).contains(&i) {
                assert_eq!(b, 0);
            } else {
                assert_eq!(b, (i % 251) as u8);
            }
        }
    }

    #[test]
    fn a_dead_stretch_is_jumped_not_hammered() {
        // 40 MB that can't be read in the middle of a 100 MB drive.
        let size = 100 * CHUNK;
        let dead = (30 * CHUNK, 40 * CHUNK);
        let mut src = fake(size, vec![dead]);
        let (img, _map, o) = run_fake(&mut src, size, false);
        let o = o.unwrap();
        // All the readable data is safe, even what lies just past the dead stretch.
        assert_eq!(o.good, size - dead.1);
        assert_eq!(o.bad + o.untried, dead.1);
        // Reading every 4 KB piece of the dead stretch would take 10,240 reads.
        assert!(src.reads < 1500, "{} reads", src.reads);
        // An area that wasn't read is zeros, never made-up data.
        assert!(img[dead.0 as usize..(dead.0 + dead.1) as usize].iter().all(|&b| b == 0));
    }

    #[test]
    fn a_drive_smaller_than_reported_ends_cleanly() {
        let mut src = fake(2 * CHUNK + 4096, vec![]);
        let (_, map, o) = run_fake(&mut src, 5 * CHUNK, false);
        let o = o.unwrap();
        assert_eq!(o.size, 2 * CHUNK + 4096);
        assert_eq!((o.good, o.bad, o.untried), (o.size, 0, 0));
        assert_eq!(map.size(), o.size);
    }

    #[test]
    fn an_unplugged_drive_stops_the_copy() {
        let mut src = Fake { size: 8 * CHUNK, bad: vec![], gone_at: Some(3 * CHUNK), reads: 0 };
        let (_, map, r) = run_fake(&mut src, 8 * CHUNK, false);
        assert!(r.is_err_and(|e| gone(&e)));
        assert_eq!(map.total(State::Good), 3 * CHUNK);
    }

    #[test]
    fn stop_keeps_what_was_copied() {
        let (_, _, o) = run_fake(&mut fake(4 * CHUNK, vec![]), 4 * CHUNK, true);
        let o = o.unwrap();
        assert!(o.stopped);
        assert_eq!(o.untried, 4 * CHUNK);
    }

    #[test]
    fn map_marks_split_and_merge() {
        let mut m = Map::new(100);
        m.mark(10, 20, State::Good);
        m.mark(50, 10, State::Bad);
        m.mark(0, 10, State::Good);
        assert_eq!(
            m.parts,
            vec![(0, 30, State::Good), (30, 20, State::Untried), (50, 10, State::Bad), (60, 40, State::Untried)]
        );
        m.mark(25, 40, State::Good);
        assert_eq!(m.parts, vec![(0, 65, State::Good), (65, 35, State::Untried)]);
        m.mark(90, 50, State::Bad); // cut to the drive's end
        assert_eq!(m.parts.last(), Some(&(90, 10, State::Bad)));
        m.cut(80);
        assert_eq!(m.size(), 80);
        assert_eq!(m.parts, vec![(0, 65, State::Good), (65, 15, State::Untried)]);
        m.mark(70, 5, State::Failed);
        assert_eq!(m.stretches(&[State::Failed, State::Untried]), vec![(65, 15)]);
        let text = m.to_ddrescue("\\\\.\\PhysicalDrive2", "2026-12-17 15:00:00");
        assert!(text.contains("0x00000000  0x00000041  +\n"));
        assert!(text.contains("0x00000046  0x00000005  *\n"));
        assert!(text.contains("0x00000000     ?               1\n"));
    }

    #[test]
    fn a_real_file_copies_through_the_public_steps() {
        let dir = std::env::temp_dir().join(format!("recovme-img-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let source = dir.join("card.bin");
        let data: Vec<u8> = (0..(CHUNK + 777)).map(|i| (i % 253) as u8).collect();
        std::fs::write(&source, &data).unwrap();
        let (src, size) = open_drive(&source.to_string_lossy()).unwrap();
        assert_eq!(size, data.len() as u64);
        let image = dir.join("copy.img");
        let out = create_copy(&image, size).unwrap();
        // An existing file is never written over.
        assert!(create_copy(&image, size).is_err());
        let o = run(src, out, size, "card.bin", &dir.join("copy.map"), &|| false, &Progress::default()).unwrap();
        assert_eq!((o.good, o.bad, o.untried), (size, 0, 0));
        assert_eq!(std::fs::read(&image).unwrap(), data);
        assert!(std::fs::read_to_string(dir.join("copy.map")).unwrap().contains("  +\n"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
