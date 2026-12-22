// RecovMe — Copyright © 2026 Dhan Denvert Asuncion
// SPDX-License-Identifier: GPL-3.0-or-later (with additional terms: see NOTICE.md)
//! Real names from old folders on FAT and exFAT drives: memory cards, USB
//! sticks, camera and phone cards.
//!
//! Formatting such a drive (a "quick format", what cameras and computers do)
//! writes a new, empty list of files but leaves the old folders where they
//! were. Each old folder still lists its files: their names, sizes, dates and
//! where each one starts. Deleting a whole folder leaves the same behind. This
//! module looks through the drive's free space for such folders, puts their
//! tree back together as far as it goes, and copies each file out under its
//! real name. It only ever reads the drive.
//!
//! What it can't know:
//! - Where the pieces of a file stored in several pieces are. exFAT records
//!   when a file was stored in one piece (most photos and videos are); FAT
//!   doesn't, so a FAT file is read as one piece from where it starts, and one
//!   that wasn't comes out damaged (the health check then sets it aside).
//! - The names of the folders that sat in the top folder: the new, empty top
//!   folder is written over the old one. Their files are kept, in folders
//!   called "Lost folder 1", "Lost folder 2"… ("DCIM" when one holds a
//!   camera's numbered folders, such as "100CANON").
//!
//! A file whose space holds a file on the drive now is left out: it was
//! written over.

use super::devices::clean_part;
use super::organize::unique;
use chrono::NaiveDateTime;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

/// Where the files found go, inside the scan's work folder.
pub const NAMES_DIR: &str = "names";

/// Reads start on a block boundary and are whole blocks: raw drives only take
/// reads of whole sectors (512 or 4096 bytes).
const ALIGN: u64 = 4096;
/// Most files a scan copies out (a sanity limit for damaged drives).
const MAX_FILES: usize = 500_000;
/// Copying stops when the save drive has less free space than this left over.
const KEEP_FREE: u64 = 512 << 20;

#[derive(Default)]
pub struct Counters {
    /// Bytes of free space looked through, and how many there are in all.
    pub looked: AtomicU64,
    pub to_look: AtomicU64,
    /// Old folders found so far.
    pub folders: AtomicU64,
    /// Files copied out so far, and how many there are to copy.
    pub copied: AtomicU64,
    pub to_copy: AtomicU64,
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Outcome {
    /// Old folders found.
    pub folders: u64,
    /// Files copied out with their names, and their size.
    pub files: u64,
    pub bytes: u64,
    /// Folders whose own name was gone ("Lost folder N").
    pub lost_folders: u64,
    /// Named files whose space holds another file now (written over).
    pub overwritten: u64,
    /// Files that couldn't be read or written.
    pub failed: u64,
    pub stopped: bool,
    /// Stopped because the save drive was nearly full.
    pub full: bool,
    /// Places on the drive that couldn't be read.
    pub unreadable: u64,
    /// Stopped early because too much of the drive couldn't be read.
    pub gave_up: bool,
    /// Files left out by the limits (too many, or more in all than the drive holds).
    pub left_out: u64,
    /// Not looked through: the drive's record of the space in use couldn't be read.
    pub not_searched: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Fs {
    Fat12,
    Fat16,
    Fat32,
    Exfat,
}

/// Where the parts of the volume are, from its first sector.
#[derive(Debug, Clone)]
struct Geometry {
    fs: Fs,
    /// Where cluster 2 (the first one holding data) starts, in bytes.
    heap: u64,
    /// Bytes per cluster.
    cluster: u64,
    /// Number of data clusters (numbered 2 to clusters + 1).
    clusters: u32,
    /// Where the first FAT starts, in bytes.
    fat: u64,
    /// FAT32 and exFAT: the first cluster of the top folder.
    root: u32,
}

impl Geometry {
    fn at(&self, cluster: u32) -> u64 {
        self.heap + (cluster as u64 - 2) * self.cluster
    }
    fn valid(&self, cluster: u32) -> bool {
        cluster >= 2 && (cluster as u64) < self.clusters as u64 + 2
    }
}

fn le16(b: &[u8]) -> u32 {
    u16::from_le_bytes([b[0], b[1]]) as u32
}
fn le32(b: &[u8]) -> u32 {
    u32::from_le_bytes([b[0], b[1], b[2], b[3]])
}
fn le64(b: &[u8]) -> u64 {
    u64::from_le_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]])
}

fn geometry(b: &[u8], size: u64) -> Option<Geometry> {
    if b.len() < 512 {
        return None;
    }
    let g = if &b[3..11] == b"EXFAT   " {
        let (bps, spc) = (b[108] as u32, b[109] as u32);
        if !(9..=12).contains(&bps) || bps + spc > 25 {
            return None;
        }
        let sector = 1u64 << bps;
        Geometry {
            fs: Fs::Exfat,
            fat: le32(&b[80..84]) as u64 * sector,
            heap: le32(&b[88..92]) as u64 * sector,
            clusters: le32(&b[92..96]),
            root: le32(&b[96..100]),
            cluster: sector << spc,
        }
    } else {
        if b[510] != 0x55 || b[511] != 0xAA {
            return None;
        }
        let bps = le16(&b[11..13]) as u64;
        let spc = b[13] as u64;
        let reserved = le16(&b[14..16]) as u64;
        let fats = b[16] as u64;
        let root_entries = le16(&b[17..19]) as u64;
        let fat_size = match le16(&b[22..24]) as u64 {
            0 => le32(&b[36..40]) as u64,
            n => n,
        };
        let total = match le16(&b[19..21]) as u64 {
            0 => le32(&b[32..36]) as u64,
            n => n,
        };
        if !matches!(bps, 512 | 1024 | 2048 | 4096) || spc == 0 || !spc.is_power_of_two() || reserved == 0 || fats == 0 {
            return None;
        }
        let first_data = reserved + fats * fat_size + (root_entries * 32).div_ceil(bps);
        if fat_size == 0 || first_data >= total {
            return None;
        }
        let clusters = (total - first_data) / spc;
        let fs = if clusters < 4085 {
            Fs::Fat12
        } else if clusters < 65525 {
            Fs::Fat16
        } else {
            Fs::Fat32
        };
        Geometry {
            fs,
            fat: reserved * bps,
            heap: first_data * bps,
            clusters: clusters.min(u32::MAX as u64 - 2) as u32,
            root: if fs == Fs::Fat32 { le32(&b[44..48]) } else { 0 },
            cluster: spc * bps,
        }
    };
    if g.clusters == 0 || g.heap == 0 || g.fat == 0 || g.cluster == 0 || g.heap >= size {
        return None;
    }
    // A disk image can be shorter than the volume it holds: only its clusters count.
    let fit = ((size - g.heap) / g.cluster).min(g.clusters as u64) as u32;
    Some(Geometry { clusters: fit, ..g })
}

/// Places that can't be read, after which a drive counts as dying: looking
/// (and then copying) stops, and the notes suggest Safe Copy.
const MAX_BAD: u32 = 200;
/// Failed reads in a row after which part of a dead stretch is stepped over.
const DEAD_RUN: u32 = 8;
/// The longest step over a dead stretch.
const MAX_SKIP: u64 = 64 << 20;

/// Areas of the drive (start → end), kept apart and in order.
type Areas = BTreeMap<u64, u64>;

/// Whether `off..end` touches one of the areas.
fn touches(areas: &Areas, off: u64, end: u64) -> bool {
    areas.range(..end).next_back().is_some_and(|(_, &e)| e > off)
}

/// Adds `start..end` to the areas, joined with those it touches.
fn add_area(areas: &mut Areas, mut start: u64, mut end: u64) {
    if start >= end {
        return;
    }
    let touching: Vec<(u64, u64)> =
        areas.range(..=end).rev().take_while(|&(_, &e)| e >= start).map(|(&s, &e)| (s, e)).collect();
    for (s, e) in touching {
        areas.remove(&s);
        start = start.min(s);
        end = end.max(e);
    }
    areas.insert(start, end);
}

/// The drive, read in aligned blocks, with the last block kept for the next read.
/// A place that can't be read is read only once: it is remembered and never
/// asked for again, so a failing card isn't worn by the same request over and over.
struct Disk<R> {
    r: R,
    size: u64,
    at: u64,
    cache: Vec<u8>,
    /// How much to read at once (more than asked, when the next read is likely to follow).
    ahead: u64,
    /// Places that couldn't be read, never read again.
    bad: Areas,
    /// While looking (`stepping`): space stepped over after a run of failures,
    /// not tried yet. It is gone back over afterwards, from its end.
    stepping: bool,
    skipped: Areas,
    /// Up to here, only what is asked is read: a read ahead failed, so a bad
    /// place lies before it, and reading ahead again would only hit it again.
    careful_to: u64,
    /// Failed reads in a row, and how far the last step over them went.
    in_row: u32,
    skip: u64,
    /// Places that couldn't be read so far.
    failures: u32,
}

impl<R: Read + Seek> Disk<R> {
    fn new(r: R, size: u64) -> Disk<R> {
        Disk {
            r,
            size,
            at: 0,
            cache: Vec::new(),
            ahead: 1 << 20,
            bad: Areas::new(),
            stepping: false,
            skipped: Areas::new(),
            careful_to: 0,
            in_row: 0,
            skip: 0,
            failures: 0,
        }
    }

    fn raw(&mut self, start: u64, want: u64) -> Option<Vec<u8>> {
        self.r.seek(SeekFrom::Start(start)).ok()?;
        let mut v = vec![0u8; want as usize];
        let mut got = 0;
        while got < v.len() {
            match self.r.read(&mut v[got..]) {
                Ok(0) => break,
                Ok(n) => got += n,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(_) => return None,
            }
        }
        v.truncate(got);
        Some(v)
    }

    /// `len` bytes from `off` (fewer at the end of the volume). None when that
    /// part of the drive can't be read.
    fn read(&mut self, off: u64, len: u64) -> Option<Vec<u8>> {
        if off >= self.size {
            return None;
        }
        let len = len.min(self.size - off);
        let end = off + len;
        if !(off >= self.at && end <= self.at + self.cache.len() as u64) {
            if touches(&self.bad, off, end) || (self.stepping && touches(&self.skipped, off, end)) {
                return None;
            }
            let start = off / ALIGN * ALIGN;
            let need = ((end - start).div_ceil(ALIGN) * ALIGN).min(self.size - start);
            let mut want = if start < self.careful_to { need } else { need.max(self.ahead).div_ceil(ALIGN) * ALIGN };
            want = want.min(self.size - start);
            // Never read ahead into a place known to be bad, or stepped over.
            for areas in [&self.bad, &self.skipped] {
                if let Some((&b, _)) = areas.range(end..).next() {
                    want = want.min(b - start).max(need);
                }
            }
            self.cache = Vec::new();
            let mut got = self.raw(start, want);
            if got.is_none() && want > need {
                // The bad place may lie in the part read ahead: read only what
                // is asked from here to the end of that part.
                self.careful_to = self.careful_to.max(start + want);
                got = self.raw(start, need);
            }
            match got {
                Some(v) => {
                    self.cache = v;
                    self.at = start;
                    self.in_row = 0;
                    self.skip = 0;
                }
                None => {
                    self.failures = self.failures.saturating_add(1);
                    add_area(&mut self.bad, start, start + need);
                    if self.stepping {
                        self.in_row += 1;
                        if self.in_row >= DEAD_RUN {
                            // A dead stretch: step over part of it, further each
                            // time. What is stepped over is only put off.
                            self.skip = (self.skip * 2).clamp(1 << 20, MAX_SKIP);
                            let from = start + need;
                            add_area(&mut self.skipped, from, (from + self.skip).min(self.size));
                        }
                    }
                    return None;
                }
            }
            if end > self.at + self.cache.len() as u64 {
                return None;
            }
        }
        let i = (off - self.at) as usize;
        Some(self.cache[i..i + len as usize].to_vec())
    }
}

/// Which clusters are in use, one bit each.
struct Bits(Vec<u64>);

impl Bits {
    fn new(n: usize) -> Bits {
        Bits(vec![0; n.div_ceil(64)])
    }
    fn get(&self, i: u32) -> bool {
        self.0.get(i as usize / 64).is_some_and(|w| w & (1u64 << (i % 64)) != 0)
    }
    fn set(&mut self, i: u32) {
        if let Some(w) = self.0.get_mut(i as usize / 64) {
            *w |= 1u64 << (i % 64);
        }
    }
}

/// The FAT's entry for cluster `c`: the next cluster of its chain (an end or
/// bad mark is a number past the last cluster).
fn fat_entry<R: Read + Seek>(d: &mut Disk<R>, g: &Geometry, c: u32) -> Option<u32> {
    let c = c as u64;
    match g.fs {
        Fs::Exfat => d.read(g.fat + c * 4, 4).map(|b| le32(&b)),
        Fs::Fat32 => d.read(g.fat + c * 4, 4).map(|b| le32(&b) & 0x0FFF_FFFF),
        Fs::Fat16 => d.read(g.fat + c * 2, 2).map(|b| le16(&b)),
        Fs::Fat12 => d.read(g.fat + c * 3 / 2, 2).map(|b| if c % 2 == 0 { le16(&b) & 0x0FFF } else { le16(&b) >> 4 }),
    }
}

/// The clusters of a chain in the FAT, from `first` (at most `max` of them).
fn chain<R: Read + Seek>(d: &mut Disk<R>, g: &Geometry, first: u32, max: usize) -> Vec<u32> {
    let mut out = Vec::new();
    let mut c = first;
    while g.valid(c) && out.len() < max && !out.contains(&c) {
        out.push(c);
        match fat_entry(d, g, c) {
            Some(n) => c = n,
            None => break,
        }
    }
    out
}

/// Which clusters the file system on the drive uses now, by cluster number.
/// None when that can't be read: then nothing is looked at, because the
/// folders in use couldn't be told from the old ones.
fn in_use<R: Read + Seek>(d: &mut Disk<R>, g: &Geometry) -> Option<Bits> {
    let n = g.clusters + 2;
    let mut used = Bits::new(n as usize);
    used.set(0);
    used.set(1);
    match g.fs {
        Fs::Exfat => {
            // The allocation bitmap is listed in the top folder.
            let mut bitmap: Option<(u32, u64)> = None;
            for c in chain(d, g, g.root, 256) {
                let b = d.read(g.at(c), g.cluster)?;
                bitmap = b.chunks_exact(32).find(|e| e[0] == 0x81 && e[1] & 1 == 0).map(|e| (le32(&e[20..24]), le64(&e[24..32])));
                if bitmap.is_some() {
                    break;
                }
            }
            let (first, len) = bitmap?;
            let need = (g.clusters as u64).div_ceil(8);
            if len < need || !g.valid(first) {
                return None;
            }
            let parts = chain(d, g, first, need.div_ceil(g.cluster) as usize);
            let in_one_piece = parts.windows(2).all(|w| w[1] == w[0] + 1);
            let bits = if in_one_piece || (parts.len() as u64) * g.cluster < need {
                d.read(g.at(first), need)?
            } else {
                let mut v = Vec::with_capacity(need as usize);
                for c in parts {
                    v.extend(d.read(g.at(c), g.cluster)?);
                }
                v
            };
            if (bits.len() as u64) < need {
                return None;
            }
            for k in 0..g.clusters {
                if bits[k as usize / 8] & (1 << (k % 8)) != 0 {
                    used.set(k + 2);
                }
            }
        }
        Fs::Fat32 | Fs::Fat16 | Fs::Fat12 => {
            // Read in pieces: the FAT of a big drive is large.
            let width: u64 = match g.fs {
                Fs::Fat32 => 4,
                Fs::Fat16 => 2,
                _ => 0,
            };
            if width == 0 {
                let fat = d.read(g.fat, (n as u64 * 3).div_ceil(2) + 1)?;
                for c in 2..n {
                    let i = c as usize * 3 / 2;
                    let w = le16(&fat.get(i..i + 2)?);
                    if (if c % 2 == 0 { w & 0x0FFF } else { w >> 4 }) != 0 {
                        used.set(c);
                    }
                }
            } else {
                const STEP: u32 = 1 << 20;
                let mut c = 0u32;
                while c < n {
                    let count = STEP.min(n - c);
                    let b = d.read(g.fat + c as u64 * width, count as u64 * width)?;
                    if (b.len() as u64) < count as u64 * width {
                        return None;
                    }
                    for (j, e) in b.chunks_exact(width as usize).enumerate() {
                        let v = if width == 4 { le32(e) & 0x0FFF_FFFF } else { le16(e) };
                        if v != 0 {
                            used.set(c + j as u32);
                        }
                    }
                    c += count;
                }
            }
        }
    }
    // The top folder of FAT32 and exFAT is always in use.
    if g.valid(g.root) {
        used.set(g.root);
    }
    Some(used)
}

/// One file or folder listed in an old folder.
#[derive(Debug, Clone)]
struct Entry {
    name: String,
    dir: bool,
    first: u32,
    size: u64,
    deleted: bool,
    modified: Option<NaiveDateTime>,
}

/// What one cluster that holds part of a folder lists.
#[derive(Debug, Default)]
struct Part {
    cluster: u32,
    entries: Vec<Entry>,
    /// FAT: the "." and ".." entries (this folder's first cluster, and its parent's).
    dots: Option<(u32, u32)>,
    /// exFAT: a top folder (it lists the allocation bitmap or the up-case table).
    top: bool,
    /// No end mark: the folder goes on in the next cluster.
    open: bool,
}

/// A date and time as FAT and exFAT store them (local time).
fn dos_time(v: u32) -> Option<NaiveDateTime> {
    let (date, time) = (v >> 16, v & 0xFFFF);
    let year = 1980 + (date >> 9) as i32;
    let d = chrono::NaiveDate::from_ymd_opt(year, (date >> 5) & 0xF, date & 0x1F)?;
    let dt = d.and_hms_opt(time >> 11, (time >> 5) & 0x3F, ((time & 0x1F) * 2).min(59))?;
    (1981..=2100).contains(&year).then_some(dt)
}

/// exFAT: the checksum of a file's set of entries (the "in use" bit counts as set).
fn set_checksum(set: &[u8]) -> u16 {
    let mut c: u16 = 0;
    for (j, &byte) in set.iter().enumerate() {
        if j == 2 || j == 3 {
            continue;
        }
        let byte = if j % 32 == 0 { byte | 0x80 } else { byte };
        c = (if c & 1 != 0 { 0x8000u16 } else { 0 }).wrapping_add(c >> 1).wrapping_add(byte as u16);
    }
    c
}

/// exFAT: one file's set of entries (file, stream, names), when its checksum is right.
fn exfat_set(set: &[u8]) -> Option<Entry> {
    let deleted = set[0] & 0x80 == 0;
    let n = set.len() / 32;
    for k in 1..n {
        if (set[k * 32] & 0x80 == 0) != deleted {
            return None;
        }
    }
    if set[32] & 0x7F != 0x40 || set_checksum(set) != le16(&set[2..4]) as u16 {
        return None;
    }
    let st = &set[32..64];
    let name_len = st[3] as usize;
    let (valid_len, first, len) = (le64(&st[8..16]), le32(&st[20..24]), le64(&st[24..32]));
    let mut units: Vec<u16> = Vec::new();
    for k in 2..n {
        let e = &set[k * 32..k * 32 + 32];
        if e[0] & 0x7F != 0x41 {
            break;
        }
        units.extend(e[2..32].chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])));
    }
    if name_len == 0 || units.len() < name_len {
        return None;
    }
    let dir = le16(&set[4..6]) & 0x10 != 0;
    Some(Entry {
        name: String::from_utf16_lossy(&units[..name_len]),
        dir,
        first,
        size: if dir { len } else { valid_len.min(len) },
        deleted,
        modified: dos_time(le32(&set[12..16])),
    })
}

/// exFAT: a cluster that may hold part of a folder. `more` gives the start of
/// the next cluster, for a file whose entries go on there.
fn exfat_part(b: &[u8], cluster: u32, more: &mut dyn FnMut() -> Option<Vec<u8>>) -> Option<Part> {
    let mut p = Part { cluster, open: true, ..Default::default() };
    let mut i = 0;
    while i + 32 <= b.len() {
        match b[i] {
            0x00 => {
                p.open = false;
                break;
            }
            0x81 | 0x82 => {
                p.top = true;
                i += 32;
            }
            0x85 | 0x05 => {
                let count = b[i + 1] as usize;
                let need = (count + 1) * 32;
                if !(2..=18).contains(&count) {
                    i += 32;
                    continue;
                }
                let joined;
                let set: &[u8] = if i + need <= b.len() {
                    &b[i..i + need]
                } else {
                    let Some(next) = more() else {
                        i += 32;
                        continue;
                    };
                    let rest = need - (b.len() - i);
                    if next.len() < rest {
                        i += 32;
                        continue;
                    }
                    joined = [&b[i..], &next[..rest]].concat();
                    &joined
                };
                match exfat_set(set) {
                    Some(e) => {
                        p.entries.push(e);
                        i += need;
                    }
                    None => i += 32,
                }
            }
            _ => i += 32,
        }
    }
    (!p.entries.is_empty()).then_some(p)
}

/// FAT: the checksum a long name keeps of its short name.
fn short_checksum(name: &[u8]) -> u8 {
    name.iter().fold(0u8, |s, &c| (if s & 1 != 0 { 0x80u8 } else { 0 }).wrapping_add(s >> 1).wrapping_add(c))
}

fn fat_first(e: &[u8], fs: Fs) -> u32 {
    let hi = if fs == Fs::Fat32 { le16(&e[20..22]) << 16 } else { 0 };
    hi | le16(&e[26..28])
}

/// FAT: whether 11 bytes can be a short name.
fn short_name_ok(n: &[u8]) -> bool {
    if n[0] == 0x20 {
        return false;
    }
    n.iter().enumerate().all(|(j, &c)| {
        (j == 0 && (c == 0xE5 || c == 0x05))
            || !(c < 0x20 || c.is_ascii_lowercase() || b"\"*+,./:;<=>?[\\]|".contains(&c))
    })
}

fn short_name(e: &[u8]) -> String {
    let text = |b: &[u8], lower: bool| -> String {
        let s: String = b.iter().map(|&c| char::from(c)).collect::<String>().trim_end().to_string();
        if lower { s.to_lowercase() } else { s }
    };
    let mut base = e[0..8].to_vec();
    if base[0] == 0xE5 || base[0] == 0x05 {
        base[0] = b'_';
    }
    let (b, x) = (text(&base, e[12] & 0x08 != 0), text(&e[8..11], e[12] & 0x10 != 0));
    if x.is_empty() { b } else { format!("{b}.{x}") }
}

/// FAT: a cluster that may hold part of a folder. A folder's first cluster
/// starts with "." (pointing to itself) and ".." (its parent): that settles
/// it. Any other cluster counts only when every entry in it is well formed.
fn fat_part(b: &[u8], cluster: u32, fs: Fs) -> Option<Part> {
    let mut p = Part { cluster, open: true, ..Default::default() };
    let dot = |e: &[u8], name: &[u8; 11]| &e[0..11] == name && e[11] & 0x10 != 0;
    let mut start = 0;
    if b.len() >= 64 && dot(&b[0..32], b".          ") && dot(&b[32..64], b"..         ") {
        if fat_first(&b[0..32], fs) == cluster {
            p.dots = Some((cluster, fat_first(&b[32..64], fs)));
            start = 64;
        } else {
            return None;
        }
    }
    let (mut ok, mut bad) = (0u32, 0u32);
    // Long-name parts waiting for their short entry: (checksum, characters), last part first.
    let mut long: Vec<(u8, Vec<u16>)> = Vec::new();
    for e in b[start..].chunks_exact(32) {
        if e[0] == 0x00 {
            p.open = false;
            break;
        }
        let attr = e[11];
        if attr & 0x3F == 0x0F {
            if e[12] != 0 || e[26] != 0 || e[27] != 0 {
                bad += 1;
                long.clear();
                continue;
            }
            let mut u: Vec<u16> = Vec::with_capacity(13);
            for r in [1..11, 14..26, 28..32] {
                u.extend(e[r].chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])));
            }
            long.push((e[13], u));
            continue;
        }
        if attr == 0x08 {
            // A volume name: only the top folder lists one.
            p.top |= p.dots.is_none();
            long.clear();
            continue;
        }
        if attr & 0xC8 != 0 || !short_name_ok(&e[0..11]) {
            bad += 1;
            long.clear();
            continue;
        }
        let deleted = e[0] == 0xE5;
        let sum = short_checksum(&e[0..11]);
        // A deleted entry's first byte is overwritten, so its checksum can't
        // match: then the long-name parts only have to agree with each other.
        let fits = !long.is_empty()
            && if deleted { long.iter().all(|(c, _)| *c == long[0].0) } else { long.iter().all(|(c, _)| *c == sum) };
        let name = if fits {
            let units: Vec<u16> = long.iter().rev().flat_map(|(_, u)| u.iter().copied()).collect();
            let end = units.iter().position(|&c| c == 0).unwrap_or(units.len());
            String::from_utf16_lossy(&units[..end]).trim_end_matches('\u{FFFF}').to_string()
        } else {
            short_name(e)
        };
        long.clear();
        ok += 1;
        p.entries.push(Entry {
            name,
            dir: attr & 0x10 != 0,
            first: fat_first(e, fs),
            size: le32(&e[28..32]) as u64,
            deleted,
            modified: dos_time((le16(&e[24..26]) << 16) | le16(&e[22..24])),
        });
    }
    let sure = p.dots.is_some();
    if (sure && ok > 0) || (!sure && bad == 0 && ok >= 2) {
        Some(p)
    } else {
        None
    }
}

/// Could this cluster start a folder? A cheap look at its first two entries,
/// so that only likely clusters are read whole.
fn maybe_folder(head: &[u8], fs: Fs) -> bool {
    if head.len() < 64 {
        return false;
    }
    if fs == Fs::Exfat {
        return matches!(head[0], 0x85 | 0x05 | 0xC0 | 0x40 | 0xC1 | 0x41 | 0x81 | 0x82 | 0x83 | 0xA0 | 0xA1 | 0xA2 | 0xE0 | 0x60);
    }
    let attr = head[11];
    (attr & 0xC0 == 0) && (attr & 0x3F == 0x0F || short_name_ok(&head[0..11]) || &head[0..2] == b". ")
}

/// A camera's numbered folder ("100CANON", "101MSDCF", "100GOPRO"…), which
/// only ever sits inside "DCIM".
fn camera_folder(name: &str) -> bool {
    let b = name.as_bytes();
    b.len() == 8
        && (b'1'..=b'9').contains(&b[0])
        && b[1..3].iter().all(u8::is_ascii_digit)
        && b[3..].iter().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || *c == b'_')
}

/// An old folder, put together from its parts.
struct Folder {
    entries: Vec<Entry>,
    /// FAT: the parent's first cluster (0 for the top folder).
    parent: Option<u32>,
    top: bool,
}

/// Looks through the drive (or disk image) at `source` and copies the files it
/// finds in old folders into `out`, under their names. `keep` says which files
/// are wanted (by their path), `room` gives the save drive's free space.
pub fn find(
    source: &str,
    out: &Path,
    keep: &dyn Fn(&Path) -> bool,
    stopped: &dyn Fn() -> bool,
    room: &dyn Fn() -> Option<u64>,
    counters: &Counters,
) -> Outcome {
    let Ok((f, size)) = super::imaging::open_drive(source) else {
        return Outcome { not_searched: true, ..Default::default() };
    };
    find_in(f, size, out, keep, stopped, room, counters)
}

pub(crate) fn find_in<R: Read + Seek>(
    r: R,
    size: u64,
    out: &Path,
    keep: &dyn Fn(&Path) -> bool,
    stopped: &dyn Fn() -> bool,
    room: &dyn Fn() -> Option<u64>,
    counters: &Counters,
) -> Outcome {
    let mut o = Outcome::default();
    let mut d = Disk::new(r, size);
    let Some(boot) = d.read(0, 512) else {
        o.not_searched = true;
        o.unreadable = d.failures as u64;
        return o;
    };
    let Some(g) = geometry(&boot, size) else { return o };
    let Some(used) = in_use(&mut d, &g) else {
        // Without the drive's record of the space in use, old folders can't
        // be told from the ones in use.
        o.not_searched = true;
        o.unreadable = d.failures as u64;
        return o;
    };
    // Small clusters: the free space is read front to back. Big ones: only the
    // start of each cluster is read, which is enough to tell a folder.
    d.ahead = if g.cluster < 64 << 10 { 4 << 20 } else { ALIGN };
    let free = (2..g.clusters + 2).filter(|&c| !used.get(c)).count() as u64;
    counters.to_look.store(free * g.cluster, Ordering::Relaxed);

    // 1) Every free cluster that holds part of a folder. A run of places that
    // can't be read (a dead stretch) is stepped over for now.
    let mut parts: Vec<Part> = Vec::new();
    d.stepping = true;
    for c in 2..g.clusters + 2 {
        if used.get(c) {
            continue;
        }
        if d.failures >= MAX_BAD {
            // A dying drive: stop wearing it. What was found so far is still copied.
            o.gave_up = true;
            break;
        }
        counters.looked.fetch_add(g.cluster, Ordering::Relaxed);
        if c % 1024 == 0 && stopped() {
            o.stopped = true;
            o.unreadable = d.failures as u64;
            return o;
        }
        if let Some(p) = look(&mut d, &g, c) {
            parts.push(p);
            counters.folders.fetch_add(1, Ordering::Relaxed);
        }
    }
    d.stepping = false;

    // 1b) Go back over what was stepped over: each piece from its end towards
    // its start, up to the first place in it that can't be read (the dead
    // stretch it followed). Only what is asked is read.
    if !o.gave_up && !d.skipped.is_empty() {
        d.ahead = ALIGN;
        let pieces: Vec<(u64, u64)> = d.skipped.iter().rev().map(|(&s, &e)| (s, e)).collect();
        'pieces: for (s, e) in pieces {
            let Some((lo, hi)) = clusters_in(&g, s, e) else { continue };
            for c in (lo..=hi).rev() {
                if used.get(c) {
                    continue;
                }
                if d.failures >= MAX_BAD {
                    o.gave_up = true;
                    break 'pieces;
                }
                if c % 1024 == 0 && stopped() {
                    o.stopped = true;
                    o.unreadable = d.failures as u64;
                    return o;
                }
                let before = d.failures;
                let part = look(&mut d, &g, c);
                if d.failures > before {
                    continue 'pieces;
                }
                if let Some(p) = part {
                    parts.push(p);
                    counters.folders.fetch_add(1, Ordering::Relaxed);
                }
            }
        }
        // A cluster at the edge of a piece may have been looked at twice.
        parts.sort_by_key(|p| p.cluster);
        parts.dedup_by_key(|p| p.cluster);
    }

    if stopped() {
        o.stopped = true;
        o.unreadable = d.failures as u64;
        return o;
    }

    // 2) Put the folders together. A folder's first cluster is named by the
    // folder above it; a cluster right after an unfinished one, that nothing
    // names, is the next part of that same folder.
    let named: HashSet<u32> = parts.iter().flat_map(|p| p.entries.iter().filter(|e| e.dir).map(|e| e.first)).collect();
    let mut folders: BTreeMap<u32, Folder> = BTreeMap::new();
    let mut open: Option<(u32, u32)> = None; // (folder, its last cluster so far)
    for p in parts {
        let goes_on = open.filter(|&(_, last)| last + 1 == p.cluster && p.dots.is_none() && !named.contains(&p.cluster));
        let key = match goes_on {
            Some((k, _)) => {
                if let Some(f) = folders.get_mut(&k) {
                    f.entries.extend(p.entries);
                }
                k
            }
            None => {
                folders.insert(p.cluster, Folder { entries: p.entries, parent: p.dots.map(|d| d.1), top: p.top });
                p.cluster
            }
        };
        open = p.open.then_some((key, p.cluster));
    }
    o.folders = folders.len() as u64;
    if folders.is_empty() {
        o.unreadable = d.failures as u64;
        return o;
    }

    // 3) Each folder's path. Its name is in the folder above it (FAT's ".."
    // also says which folder that is). A folder whose name is gone is called
    // "Lost folder N", or "DCIM" when it holds a camera's numbered folders.
    let mut parent_of: HashMap<u32, (Option<String>, u32)> = HashMap::new();
    for (&k, f) in &folders {
        for e in f.entries.iter().filter(|e| e.dir && e.first != k && folders.contains_key(&e.first)) {
            parent_of.entry(e.first).or_insert_with(|| (Some(clean_part(&e.name)), k));
        }
    }
    for (&k, f) in &folders {
        if let Some(p) = f.parent.filter(|&p| p != k && folders.contains_key(&p)) {
            parent_of.entry(k).or_insert((None, p));
        }
    }
    let mut paths: HashMap<u32, PathBuf> = HashMap::new();
    let mut dcim_used = false;
    for &k in folders.keys() {
        let mut up: Vec<u32> = Vec::new();
        let mut cur = k;
        let base = loop {
            if let Some(p) = paths.get(&cur) {
                break p.clone();
            }
            if folders[&cur].top {
                paths.insert(cur, PathBuf::new());
                break PathBuf::new();
            }
            if up.contains(&cur) || up.len() > 32 {
                break PathBuf::new(); // a loop, or too deep: cut it here
            }
            up.push(cur);
            match parent_of.get(&cur) {
                Some(&(_, p)) => cur = p,
                None => break PathBuf::new(),
            }
        };
        // Whether the highest folder in `up` hangs under a folder whose path is known.
        let linked = up.last().is_some_and(|&h| cur != h && !up.contains(&cur));
        let mut path = base;
        for (i, &c) in up.iter().enumerate().rev() {
            let name = if i + 1 == up.len() && !linked { None } else { parent_of.get(&c).and_then(|x| x.0.clone()) };
            let name = name.unwrap_or_else(|| {
                let subs: Vec<&Entry> = folders[&c].entries.iter().filter(|e| e.dir).collect();
                if !dcim_used && !subs.is_empty() && subs.iter().all(|e| camera_folder(&e.name)) {
                    dcim_used = true;
                    "DCIM".to_string()
                } else {
                    o.lost_folders += 1;
                    format!("Lost folder {}", o.lost_folders)
                }
            });
            path = path.join(name);
            paths.insert(c, path.clone());
        }
    }

    // 4) The files to copy: inside the volume, and not written over since.
    // Files that were in use when the drive was formatted come first; a
    // deleted file whose space one of them used is left out.
    let mut taken: Vec<(u32, u32)> = folders
        .values()
        .flat_map(|f| f.entries.iter())
        .filter(|e| !e.dir && !e.deleted && e.size > 0)
        .filter_map(|e| last_cluster(&g, e).map(|l| (e.first, l)))
        .collect();
    taken.sort_unstable();
    let overlaps_taken = |a: u32, b: u32| {
        let i = taken.partition_point(|&(s, _)| s <= b);
        taken[..i].iter().rev().take(64).any(|&(_, t)| t >= a)
    };
    let mut plan: Vec<(PathBuf, Entry)> = Vec::new();
    // Old folders from several formats can list the same space twice: never
    // copy out more in all than the drive can hold.
    let budget = g.clusters as u64 * g.cluster;
    let mut planned = 0u64;
    let mut seen: HashSet<(u32, u64)> = HashSet::new();
    for deleted in [false, true] {
        for (k, f) in &folders {
            for e in f.entries.iter().filter(|e| !e.dir && e.size > 0 && e.deleted == deleted) {
                let Some(last) = last_cluster(&g, e) else { continue };
                if !seen.insert((e.first, e.size)) {
                    continue;
                }
                if (e.first..=last).any(|c| used.get(c)) || (deleted && overlaps_taken(e.first, last)) {
                    o.overwritten += 1;
                    continue;
                }
                let rel = paths.get(k).cloned().unwrap_or_default().join(clean_part(&e.name));
                if !keep(&rel) {
                    continue;
                }
                if plan.len() >= MAX_FILES || planned + e.size > budget {
                    o.left_out += 1;
                    continue;
                }
                planned += e.size;
                plan.push((rel, e.clone()));
            }
        }
    }
    counters.to_copy.store(plan.len() as u64, Ordering::Relaxed);

    // 5) Copy them out. Nothing is stepped over now: every file is tried
    // (the limit on failures still protects the drive).
    d.skipped.clear();
    (d.in_row, d.skip, d.careful_to) = (0, 0, 0);
    d.ahead = 1 << 20;
    let failures_before = d.failures;
    for (rel, e) in plan {
        if stopped() {
            o.stopped = true;
            break;
        }
        if d.failures - failures_before >= MAX_BAD {
            o.gave_up = true;
            break;
        }
        if room().is_some_and(|free| free < e.size.saturating_add(KEEP_FREE)) {
            o.full = true;
            break;
        }
        match copy_out(&mut d, &g, &e, &out.join(&rel), stopped) {
            Ok(true) => {
                o.files += 1;
                o.bytes += e.size;
            }
            Ok(false) => {
                o.stopped = true;
                break;
            }
            Err(_) => o.failed += 1,
        }
        counters.copied.fetch_add(1, Ordering::Relaxed);
    }
    o.unreadable = d.failures as u64;
    o
}

/// Whether cluster `c` holds part of a folder. None also when it can't be read.
fn look<R: Read + Seek>(d: &mut Disk<R>, g: &Geometry, c: u32) -> Option<Part> {
    let head = d.read(g.at(c), 64)?;
    if !maybe_folder(&head, g.fs) {
        return None;
    }
    let b = d.read(g.at(c), g.cluster.min(32 << 20))?;
    if g.fs == Fs::Exfat {
        let next = c + 1;
        let mut more = || if g.valid(next) { d.read(g.at(next), 19 * 32) } else { None };
        exfat_part(&b, c, &mut more)
    } else {
        fat_part(&b, c, g.fs)
    }
}

/// The first and last cluster that lie at least partly in `start..end`.
fn clusters_in(g: &Geometry, start: u64, end: u64) -> Option<(u32, u32)> {
    let last_byte = g.at(g.clusters + 1) + g.cluster;
    if end <= g.heap || start >= last_byte || start >= end {
        return None;
    }
    let lo = (start.max(g.heap) - g.heap) / g.cluster + 2;
    let hi = (end.min(last_byte) - 1 - g.heap) / g.cluster + 2;
    Some((lo as u32, hi as u32))
}

/// The last cluster of a file stored in one piece, when all of it is inside the volume.
fn last_cluster(g: &Geometry, e: &Entry) -> Option<u32> {
    if !g.valid(e.first) {
        return None;
    }
    let n = e.size.div_ceil(g.cluster);
    let last = e.first as u64 + n - 1;
    (last < g.clusters as u64 + 2).then_some(last as u32)
}

/// Copies one file out. Ok(false) when stopped partway (the part is removed).
fn copy_out<R: Read + Seek>(d: &mut Disk<R>, g: &Geometry, e: &Entry, dest: &Path, stopped: &dyn Fn() -> bool) -> io::Result<bool> {
    if let Some(dir) = dest.parent() {
        fs::create_dir_all(dir)?;
    }
    let dest = unique(dest.to_path_buf());
    let mut f = OpenOptions::new().write(true).create_new(true).open(&dest)?;
    let start = g.at(e.first);
    let mut done = 0u64;
    let result = (|| -> io::Result<bool> {
        while done < e.size {
            if done % (64 << 20) == 0 && done > 0 && stopped() {
                return Ok(false);
            }
            let n = (e.size - done).min(1 << 20);
            let data = d.read(start + done, n).ok_or_else(|| io::Error::other("the drive couldn't be read there"))?;
            if data.len() as u64 != n {
                return Err(io::Error::other("the drive ended early"));
            }
            f.write_all(&data)?;
            done += n;
        }
        Ok(true)
    })();
    match result {
        Ok(true) => {
            drop(f);
            if let Some(dt) = e.modified {
                set_modified(&dest, dt);
            }
            Ok(true)
        }
        other => {
            drop(f);
            let _ = fs::remove_file(&dest);
            other
        }
    }
}

/// Gives a copied file the "modified" date its old folder recorded.
fn set_modified(p: &Path, dt: NaiveDateTime) {
    use chrono::TimeZone;
    let Some(local) = chrono::Local.from_local_datetime(&dt).earliest() else { return };
    let Ok(secs) = u64::try_from(local.timestamp()) else { return };
    let when = std::time::UNIX_EPOCH + std::time::Duration::from_secs(secs);
    if let Ok(f) = File::options().write(true).open(p) {
        let _ = f.set_times(fs::FileTimes::new().set_accessed(when).set_modified(when));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use std::io::Cursor;
    use std::rc::Rc;

    fn temp_out(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("recovme-names-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    fn data(len: usize, seed: u8) -> Vec<u8> {
        (0..len).map(|i| b'A' + ((i + seed as usize) % 26) as u8).collect()
    }

    const DATE: u16 = ((2024 - 1980) << 9) | (7 << 5) | 12;
    const TIME: u16 = (14 << 11) | (33 << 5) | 1;

    fn put(img: &mut [u8], at: usize, bytes: &[u8]) {
        img[at..at + bytes.len()].copy_from_slice(bytes);
    }

    // ───── FAT ─────

    fn sfn(name: &[u8; 11], attr: u8, first: u32, size: u32) -> Vec<u8> {
        let mut e = vec![0u8; 32];
        e[..11].copy_from_slice(name);
        e[11] = attr;
        e[20..22].copy_from_slice(&((first >> 16) as u16).to_le_bytes());
        e[22..24].copy_from_slice(&TIME.to_le_bytes());
        e[24..26].copy_from_slice(&DATE.to_le_bytes());
        e[26..28].copy_from_slice(&(first as u16).to_le_bytes());
        e[28..32].copy_from_slice(&size.to_le_bytes());
        e
    }

    /// The long-name entries for `name`, in the order they sit on the drive.
    fn lfn(name: &str, sum: u8) -> Vec<u8> {
        let mut units: Vec<u16> = name.encode_utf16().collect();
        units.push(0);
        while units.len() % 13 != 0 {
            units.push(0xFFFF);
        }
        let parts: Vec<&[u16]> = units.chunks(13).collect();
        let at = [1, 3, 5, 7, 9, 14, 16, 18, 20, 22, 24, 28, 30];
        let mut out = Vec::new();
        for (i, part) in parts.iter().enumerate().rev() {
            let mut e = [0u8; 32];
            e[0] = (i as u8 + 1) | if i + 1 == parts.len() { 0x40 } else { 0 };
            e[11] = 0x0F;
            e[13] = sum;
            for (k, u) in part.iter().enumerate() {
                e[at[k]..at[k] + 2].copy_from_slice(&u.to_le_bytes());
            }
            out.extend(e);
        }
        out
    }

    /// A FAT16 or FAT32 drive that was formatted after a camera filled it:
    /// the new FAT is empty, the old folders and files are still in the data area.
    fn fat_card(fat32: bool) -> Vec<u8> {
        let (reserved, root_entries, clusters): (u32, u32, u32) = if fat32 { (32, 0, 66_000) } else { (1, 512, 5_000) };
        let width = if fat32 { 4 } else { 2 };
        let fat_sectors = ((clusters + 2) * width).div_ceil(512);
        let first_data = reserved + 2 * fat_sectors + root_entries * 32 / 512;
        let total = first_data + clusters;
        let mut img = vec![0u8; total as usize * 512];
        let mut b = vec![0u8; 512];
        b[0..3].copy_from_slice(&[0xEB, 0x58, 0x90]);
        b[3..11].copy_from_slice(b"MSDOS5.0");
        b[11..13].copy_from_slice(&512u16.to_le_bytes());
        b[13] = 1;
        b[14..16].copy_from_slice(&(reserved as u16).to_le_bytes());
        b[16] = 2;
        b[17..19].copy_from_slice(&(root_entries as u16).to_le_bytes());
        if fat32 {
            b[32..36].copy_from_slice(&total.to_le_bytes());
            b[36..40].copy_from_slice(&fat_sectors.to_le_bytes());
            b[44..48].copy_from_slice(&2u32.to_le_bytes());
            b[82..90].copy_from_slice(b"FAT32   ");
        } else {
            b[19..21].copy_from_slice(&(total as u16).to_le_bytes());
            b[22..24].copy_from_slice(&(fat_sectors as u16).to_le_bytes());
            b[54..62].copy_from_slice(b"FAT16   ");
        }
        b[510] = 0x55;
        b[511] = 0xAA;
        put(&mut img, 0, &b);
        let fat = reserved as usize * 512;
        let mark = |img: &mut Vec<u8>, c: usize| {
            if fat32 {
                put(img, fat + c * 4, &0x0FFF_FFFFu32.to_le_bytes());
            } else {
                put(img, fat + c * 2, &0xFFFFu16.to_le_bytes());
            }
        };
        mark(&mut img, 0);
        mark(&mut img, 1);
        if fat32 {
            mark(&mut img, 2); // the new, empty top folder
        }
        mark(&mut img, 30); // a new file, saved over an old one
        let at = |c: usize| (first_data as usize + c - 2) * 512;
        // Cluster 3: the old DCIM folder (its own name was in the old top folder).
        let mut dcim = sfn(b".          ", 0x10, 3, 0);
        dcim.extend(sfn(b"..         ", 0x10, 0, 0));
        dcim.extend(sfn(b"100CANON   ", 0x10, 4, 0));
        put(&mut img, at(3), &dcim);
        // Cluster 4: the camera's folder.
        let mut cam = sfn(b".          ", 0x10, 4, 0);
        cam.extend(sfn(b"..         ", 0x10, 3, 0));
        cam.extend(lfn("Holiday photo.jpg", short_checksum(b"HOLIDA~1JPG")));
        cam.extend(sfn(b"HOLIDA~1JPG", 0x20, 10, 700));
        cam.extend(sfn(b"IMG_0001JPG", 0x20, 12, 1000));
        cam.extend(sfn(b"\xE5MG_0002JPG", 0x20, 20, 300));
        cam.extend(sfn(b"IMG_0003JPG", 0x20, 30, 500));
        put(&mut img, at(4), &cam);
        // Cluster 5: words, not a folder.
        put(&mut img, at(5), b"Dear diary, today I took photos at the beach and it was lovely.");
        put(&mut img, at(10), &data(700, 1));
        put(&mut img, at(12), &data(1000, 2));
        put(&mut img, at(20), &data(300, 3));
        put(&mut img, at(30), &data(500, 4));
        img
    }

    fn run(img: Vec<u8>, out: &Path) -> Outcome {
        let len = img.len() as u64;
        find_in(Cursor::new(img), len, out, &|_| true, &|| false, &|| None, &Counters::default())
    }

    #[test]
    fn fat_names_come_back_after_a_format() {
        for fat32 in [false, true] {
            let out = temp_out(if fat32 { "fat32" } else { "fat16" });
            let o = run(fat_card(fat32), &out);
            let cam = out.join("DCIM").join("100CANON");
            assert_eq!(fs::read(cam.join("Holiday photo.jpg")).unwrap(), data(700, 1), "fat32: {fat32}");
            assert_eq!(fs::read(cam.join("IMG_0001.JPG")).unwrap(), data(1000, 2));
            // Deleted before the format: the first letter of its short name is gone.
            assert_eq!(fs::read(cam.join("_MG_0002.JPG")).unwrap(), data(300, 3));
            // Its space holds a new file now.
            assert!(!cam.join("IMG_0003.JPG").exists());
            assert_eq!((o.folders, o.files, o.overwritten, o.lost_folders, o.failed), (2, 3, 1, 0, 0));
            let _ = fs::remove_dir_all(&out);
        }
    }

    #[test]
    fn only_wanted_files_are_copied() {
        let out = temp_out("keep");
        let img = fat_card(false);
        let len = img.len() as u64;
        let keep = |p: &Path| p.to_string_lossy().contains("Holiday");
        let o = find_in(Cursor::new(img), len, &out, &keep, &|| false, &|| None, &Counters::default());
        assert_eq!(o.files, 1);
        assert!(out.join("DCIM/100CANON/Holiday photo.jpg").exists());
        let _ = fs::remove_dir_all(&out);
    }

    #[test]
    fn a_full_save_drive_stops_the_copying() {
        let out = temp_out("full");
        let img = fat_card(false);
        let len = img.len() as u64;
        let o = find_in(Cursor::new(img), len, &out, &|_| true, &|| false, &|| Some(1 << 20), &Counters::default());
        assert!(o.full);
        assert_eq!(o.files, 0);
        let _ = fs::remove_dir_all(&out);
    }

    // ───── exFAT ─────

    fn ex_set(name: &str, dir: bool, first: u32, size: u64, deleted: bool) -> Vec<u8> {
        let units: Vec<u16> = name.encode_utf16().collect();
        let names = units.len().div_ceil(15);
        let mut v = vec![0u8; (2 + names) * 32];
        v[0] = 0x85;
        v[1] = (1 + names) as u8;
        v[4..6].copy_from_slice(&(if dir { 0x10u16 } else { 0x20 }).to_le_bytes());
        v[12..14].copy_from_slice(&TIME.to_le_bytes());
        v[14..16].copy_from_slice(&DATE.to_le_bytes());
        v[32] = 0xC0;
        v[33] = 0x03; // stored in one piece
        v[35] = units.len() as u8;
        v[40..48].copy_from_slice(&size.to_le_bytes());
        v[52..56].copy_from_slice(&first.to_le_bytes());
        v[56..64].copy_from_slice(&size.to_le_bytes());
        for k in 0..names {
            let e = (2 + k) * 32;
            v[e] = 0xC1;
            for j in 0..15 {
                if let Some(u) = units.get(k * 15 + j) {
                    v[e + 2 + j * 2..e + 4 + j * 2].copy_from_slice(&u.to_le_bytes());
                }
            }
        }
        let c = set_checksum(&v);
        v[2..4].copy_from_slice(&c.to_le_bytes());
        if deleted {
            for k in 0..2 + names {
                v[k * 32] &= 0x7F;
            }
        }
        v
    }

    /// An exFAT card formatted after use: 512-byte clusters, a new top folder
    /// at cluster 4, the old folders further on.
    fn exfat_card() -> Vec<u8> {
        let (heap_sector, clusters) = (32usize, 64usize);
        let mut img = vec![0u8; (heap_sector + clusters) * 512];
        let mut b = vec![0u8; 512];
        b[0..3].copy_from_slice(&[0xEB, 0x76, 0x90]);
        b[3..11].copy_from_slice(b"EXFAT   ");
        b[72..80].copy_from_slice(&((heap_sector + clusters) as u64).to_le_bytes());
        b[80..84].copy_from_slice(&24u32.to_le_bytes());
        b[84..88].copy_from_slice(&1u32.to_le_bytes());
        b[88..92].copy_from_slice(&(heap_sector as u32).to_le_bytes());
        b[92..96].copy_from_slice(&(clusters as u32).to_le_bytes());
        b[96..100].copy_from_slice(&4u32.to_le_bytes());
        b[108] = 9;
        b[109] = 0;
        b[110] = 1;
        b[510] = 0x55;
        b[511] = 0xAA;
        put(&mut img, 0, &b);
        for c in [2usize, 3, 4] {
            put(&mut img, 24 * 512 + c * 4, &u32::MAX.to_le_bytes());
        }
        let at = |c: usize| (heap_sector + c - 2) * 512;
        // The new bitmap: clusters 2, 3, 4 and 40 are in use.
        let mut bits = [0u8; 8];
        for c in [2usize, 3, 4, 40] {
            bits[(c - 2) / 8] |= 1 << ((c - 2) % 8);
        }
        put(&mut img, at(2), &bits);
        // The new top folder lists the bitmap and the up-case table.
        let mut root = vec![0u8; 64];
        root[0] = 0x81;
        root[20..24].copy_from_slice(&2u32.to_le_bytes());
        root[24..32].copy_from_slice(&8u64.to_le_bytes());
        root[32] = 0x82;
        root[52..56].copy_from_slice(&3u32.to_le_bytes());
        put(&mut img, at(4), &root);
        // Cluster 10: the old DCIM folder.
        put(&mut img, at(10), &ex_set("100GOPRO", true, 11, 1024, false));
        // Clusters 11 and 12: the camera's folder, in two parts; one file's
        // entries start at the end of cluster 11 and go on in cluster 12.
        let mut cam = Vec::new();
        cam.extend(ex_set("GOPR0001.MP4", false, 20, 900, false));
        cam.extend(ex_set("Ünïcode pic.JPG", false, 25, 100, false));
        cam.extend(ex_set("old.txt", false, 20, 50, true)); // its space went to GOPR0001
        cam.extend(ex_set("gone.jpg", false, 40, 100, false)); // saved over since
        cam.extend(ex_set("small.txt", false, 30, 10, false));
        cam.extend(ex_set("span.txt", false, 31, 20, false));
        cam.extend(ex_set("after.txt", false, 32, 5, false));
        assert_eq!(cam.len(), 7 * 96);
        put(&mut img, at(11), &cam);
        put(&mut img, at(20), &data(900, 5));
        put(&mut img, at(25), &data(100, 6));
        put(&mut img, at(30), &data(10, 7));
        put(&mut img, at(31), &data(20, 8));
        put(&mut img, at(32), &data(5, 9));
        put(&mut img, at(40), &data(100, 10));
        img
    }

    #[test]
    fn exfat_names_come_back_after_a_format() {
        let out = temp_out("exfat");
        let o = run(exfat_card(), &out);
        let cam = out.join("DCIM").join("100GOPRO");
        assert_eq!(fs::read(cam.join("GOPR0001.MP4")).unwrap(), data(900, 5));
        assert_eq!(fs::read(cam.join("Ünïcode pic.JPG")).unwrap(), data(100, 6));
        assert_eq!(fs::read(cam.join("small.txt")).unwrap(), data(10, 7));
        assert_eq!(fs::read(cam.join("span.txt")).unwrap(), data(20, 8));
        assert_eq!(fs::read(cam.join("after.txt")).unwrap(), data(5, 9));
        assert!(!cam.join("old.txt").exists());
        assert!(!cam.join("gone.jpg").exists());
        assert_eq!((o.folders, o.files, o.overwritten, o.lost_folders), (2, 5, 2, 0));
        let _ = fs::remove_dir_all(&out);
    }

    #[test]
    fn a_damaged_entry_set_is_not_trusted() {
        let mut set = ex_set("photo.jpg", false, 20, 100, false);
        assert!(exfat_set(&set).is_some());
        set[70] ^= 0x01; // one letter of the name changed: the checksum no longer fits
        assert!(exfat_set(&set).is_none());
        let deleted = ex_set("photo.jpg", false, 20, 100, true);
        assert!(exfat_set(&deleted).is_some_and(|e| e.deleted && e.name == "photo.jpg"));
    }

    #[test]
    fn a_folder_with_no_name_is_called_lost() {
        let mut img = exfat_card();
        // DCIM now holds a file too, and its subfolder isn't a camera's.
        let at = (32 + 10 - 2) * 512;
        let mut dcim = ex_set("Holiday", true, 11, 1024, false);
        dcim.extend(ex_set("note.txt", false, 33, 3, false));
        img[at..at + dcim.len()].copy_from_slice(&dcim);
        let out = temp_out("lost");
        let o = run(img, &out);
        assert!(out.join("Lost folder 1").join("Holiday").join("GOPR0001.MP4").exists());
        assert!(out.join("Lost folder 1").join("note.txt").exists());
        assert_eq!(o.lost_folders, 1);
        let _ = fs::remove_dir_all(&out);
    }

    #[test]
    fn other_volumes_are_left_alone() {
        let mut ntfs = vec![0u8; 4096];
        ntfs[3..11].copy_from_slice(b"NTFS    ");
        assert!(geometry(&ntfs, 1 << 30).is_none());
        assert!(camera_folder("100CANON") && camera_folder("101MSDCF") && camera_folder("100_FUJI"));
        assert!(!camera_folder("DCIM") && !camera_folder("099ABCDE") && !camera_folder("100canon"));
    }

    // ───── A failing drive ─────

    /// A pretend drive over an image: reads that touch a bad place fail. It
    /// counts every read, and the reads that touched a bad place.
    struct Flaky {
        img: Vec<u8>,
        pos: u64,
        /// (start, length) of each bad place.
        bad: Vec<(u64, u64)>,
        reads: Rc<Cell<u32>>,
        hits: Rc<Cell<u32>>,
    }

    impl Read for Flaky {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            self.reads.set(self.reads.get() + 1);
            let len = self.img.len() as u64;
            if self.pos >= len {
                return Ok(0);
            }
            let end = self.pos + (buf.len() as u64).min(len - self.pos);
            if self.bad.iter().any(|&(s, l)| self.pos < s + l && s < end) {
                self.hits.set(self.hits.get() + 1);
                return Err(io::Error::other("I/O error"));
            }
            let n = (end - self.pos) as usize;
            buf[..n].copy_from_slice(&self.img[self.pos as usize..end as usize]);
            self.pos = end;
            Ok(n)
        }
    }

    impl Seek for Flaky {
        fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
            match to {
                SeekFrom::Start(p) => {
                    self.pos = p;
                    Ok(p)
                }
                _ => Err(io::Error::other("only from the start")),
            }
        }
    }

    /// Runs the search on `img` with bad places; gives the outcome, all reads,
    /// and the reads that touched a bad place.
    fn run_flaky(img: Vec<u8>, bad: Vec<(u64, u64)>, out: &Path) -> (Outcome, u32, u32) {
        let (reads, hits) = (Rc::new(Cell::new(0)), Rc::new(Cell::new(0)));
        let len = img.len() as u64;
        let drive = Flaky { img, pos: 0, bad, reads: reads.clone(), hits: hits.clone() };
        let o = find_in(drive, len, out, &|_| true, &|| false, &|| None, &Counters::default());
        (o, reads.get(), hits.get())
    }

    fn cluster_at(img: &[u8], c: u32) -> u64 {
        geometry(&img[..512], img.len() as u64).unwrap().at(c)
    }

    /// The three files of `fat_card` came back whole, under their names.
    fn all_three_back(out: &Path, o: &Outcome) {
        let cam = out.join("DCIM").join("100CANON");
        assert_eq!(fs::read(cam.join("Holiday photo.jpg")).unwrap(), data(700, 1));
        assert_eq!(fs::read(cam.join("IMG_0001.JPG")).unwrap(), data(1000, 2));
        assert_eq!(fs::read(cam.join("_MG_0002.JPG")).unwrap(), data(300, 3));
        assert_eq!(o.failed, 0);
    }

    #[test]
    fn old_folders_before_a_bad_place_are_still_found() {
        // One bad sector a little after the old folders and files (within
        // the part read ahead): they must still be found, and copied.
        let img = fat_card(false);
        let bad = vec![(cluster_at(&img, 40), 512)];
        let out = temp_out("bad-folder");
        let (o, _, hits) = run_flaky(img, bad, &out);
        all_three_back(&out, &o);
        assert_eq!((o.folders, o.files), (2, 3));
        assert_eq!(o.unreadable, 1);
        assert!(!o.gave_up);
        assert!(hits <= 3, "the bad place was read {hits} times");
        let _ = fs::remove_dir_all(&out);
    }

    #[test]
    fn a_small_file_before_a_bad_place_is_copied() {
        // A bad sector right after a small deleted photo (cluster 20), in
        // space a new file uses now: the search never needs it, so only
        // reading ahead could touch it.
        let mut img = fat_card(false);
        for c in 25..=32usize {
            put(&mut img, 512 + c * 2, &0xFFFFu16.to_le_bytes());
        }
        let bad = vec![(cluster_at(&img, 25), 512)];
        let out = temp_out("bad-file");
        let (o, _, hits) = run_flaky(img, bad, &out);
        all_three_back(&out, &o);
        assert_eq!((o.folders, o.files), (2, 3));
        assert!(hits <= 2, "the bad place was read {hits} times");
        let _ = fs::remove_dir_all(&out);
    }

    #[test]
    fn a_bad_place_is_read_once_not_for_every_cluster() {
        // A 34 MB card with 512-byte clusters and one bad sector at 20 MB.
        // Reading 4 MB ahead for each of the 8,000 clusters before it would
        // ask for it 8,000 times.
        let img = fat_card(true);
        let bad = vec![(20 << 20, 512)];
        let out = temp_out("bad-count");
        let (o, reads, hits) = run_flaky(img, bad, &out);
        all_three_back(&out, &o);
        assert_eq!((o.folders, o.files), (2, 3));
        assert_eq!(o.unreadable, 1);
        assert!(hits <= 3, "the bad place was read {hits} times");
        assert!(reads < 1500, "{reads} reads");
        let _ = fs::remove_dir_all(&out);
    }

    #[test]
    fn a_dead_stretch_is_stepped_over_and_what_follows_is_found() {
        // 16 MB that can't be read (8 to 24 MB of a 34 MB card): stepped over
        // in growing steps, not read 4 KB at a time (4,096 reads). An old
        // folder at 26 MB, past the steps' first landing, must still be found
        // when the stepped-over space is gone back over.
        let mut img = fat_card(true);
        let g = geometry(&img[..512], img.len() as u64).unwrap();
        let k = (((26u64 << 20) - g.heap) / g.cluster) as u32 + 2;
        let mut dir = sfn(b".          ", 0x10, k, 0);
        dir.extend(sfn(b"..         ", 0x10, 0, 0));
        dir.extend(sfn(b"AFTER   JPG", 0x20, k + 8, 600));
        put(&mut img, g.at(k) as usize, &dir);
        put(&mut img, g.at(k + 8) as usize, &data(600, 11));
        let bad = vec![(8 << 20, 16 << 20)];
        let out = temp_out("bad-stretch");
        let (o, _, hits) = run_flaky(img, bad, &out);
        all_three_back(&out, &o);
        assert_eq!(fs::read(out.join("Lost folder 1").join("AFTER.JPG")).unwrap(), data(600, 11));
        assert_eq!((o.folders, o.files, o.lost_folders), (3, 4, 1));
        assert!(!o.gave_up);
        assert!(hits < 40, "the dead stretch was read {hits} times");
        let _ = fs::remove_dir_all(&out);
    }

    #[test]
    fn a_drive_whose_record_of_used_space_cant_be_read_says_so() {
        // A bad sector in the FAT: old folders can't be told from live ones,
        // so nothing is looked through, and the outcome says why.
        let img = fat_card(false);
        let out = temp_out("bad-fat");
        let (o, _, hits) = run_flaky(img, vec![(4096, 512)], &out);
        assert!(o.not_searched);
        assert_eq!((o.unreadable, o.folders, o.files), (1, 0, 0));
        assert!(hits <= 3, "the bad place was read {hits} times");
        let _ = fs::remove_dir_all(&out);
    }

    #[test]
    fn a_dying_drive_is_given_up_on() {
        // A bad sector every 64 KB from 2 MB on: looking stops after MAX_BAD
        // of them; what was found before is still copied.
        let img = fat_card(true);
        let bad: Vec<(u64, u64)> = (0..((img.len() as u64 - (2 << 20)) >> 16)).map(|k| ((2 << 20) + (k << 16), 512)).collect();
        let out = temp_out("bad-dying");
        let (o, _, hits) = run_flaky(img, bad, &out);
        all_three_back(&out, &o);
        assert_eq!((o.folders, o.files), (2, 3));
        assert!(o.gave_up);
        assert_eq!(o.unreadable, MAX_BAD as u64);
        assert!(hits <= MAX_BAD + 20, "bad places were read {hits} times");
        let _ = fs::remove_dir_all(&out);
    }
}
