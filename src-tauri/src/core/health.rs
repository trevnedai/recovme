// RecovMe — Copyright © 2026 Dhan Denvert Asuncion
// SPDX-License-Identifier: GPL-3.0-or-later (with additional terms: see NOTICE.md)
//! File health check: reads a recovered file's own structure and says whether
//! it is whole, cut short, or not what its name says.
//!
//! A recovered file is often damaged: the end is missing because something was
//! saved over it, or the middle holds a piece of another file. Each format
//! carries its own proof of being whole (an end mark, checksums, a table of
//! where every part sits), and this module reads exactly that. Nothing is
//! guessed and nothing is changed: a file only gets a verdict when its format
//! gives a definite answer, and everything else is reported as not checked.
//!
//! What a pass means: the file's structure is complete. It does not prove every
//! pixel or word is right; damage that keeps the structure intact can only be
//! seen by opening the file.

use std::collections::HashSet;
use std::fs::File;
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom};
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    /// The structure is complete.
    Fine,
    /// Part of the file is there; it may open with parts missing.
    Partial,
    /// The file can't be opened as what it claims to be.
    Broken,
    /// This format has no check here.
    Unchecked,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Report {
    pub status: Status,
    /// For a damaged file: roughly how much of it comes before the damage.
    pub percent: Option<u8>,
    /// Plain-language reason, for the recovery report.
    pub reason: &'static str,
    /// Pixel size of a picture, when the header gives it.
    pub dims: Option<(u32, u32)>,
}

impl Report {
    fn new(status: Status, reason: &'static str) -> Self {
        Report { status, percent: None, reason, dims: None }
    }
    fn fine() -> Self {
        Report::new(Status::Fine, "")
    }
    pub fn unchecked() -> Self {
        Report::new(Status::Unchecked, "")
    }
    fn with_dims(mut self, dims: Option<(u32, u32)>) -> Self {
        self.dims = dims;
        self
    }
    fn with_percent(mut self, done: u64, of: u64) -> Self {
        if of > 0 {
            self.percent = Some((done.min(of) * 100 / of) as u8);
        }
        self
    }
    pub fn is_damaged(&self) -> bool {
        matches!(self.status, Status::Partial | Status::Broken)
    }
}

/// A file read front to back, with its position and length known. It can
/// also be the end part of a file (from `base` on), read as if it were a file
/// of its own: a picture stored inside a camera RAW photo.
struct Src {
    r: BufReader<File>,
    base: u64,
    pos: u64,
    len: u64,
}

impl Src {
    fn open(p: &Path) -> Option<Src> {
        Src::open_from(p, 0)
    }
    /// The file from `base` to its end.
    fn open_from(p: &Path, base: u64) -> Option<Src> {
        let mut f = File::open(p).ok()?;
        let len = f.metadata().ok()?.len().checked_sub(base)?;
        f.seek(SeekFrom::Start(base)).ok()?;
        Some(Src { r: BufReader::with_capacity(64 * 1024, f), base, pos: 0, len })
    }
    /// Skip forward to just past the next 0xFF byte; false at the end of the file.
    fn past_ff(&mut self) -> bool {
        loop {
            let (found, n) = match self.r.fill_buf() {
                Ok(buf) if !buf.is_empty() => (buf.iter().position(|&b| b == 0xFF), buf.len()),
                _ => return false,
            };
            let used = found.map_or(n, |i| i + 1);
            self.r.consume(used);
            self.pos += used as u64;
            if found.is_some() {
                return true;
            }
        }
    }
    /// A few bytes from anywhere in the file, read without filling the buffer.
    fn at(&mut self, off: u64, n: usize) -> Option<Vec<u8>> {
        if off.checked_add(n as u64)? > self.len {
            return None;
        }
        self.r.seek(SeekFrom::Start(self.base + off)).ok()?;
        let mut v = vec![0u8; n];
        self.r.get_mut().read_exact(&mut v).ok()?;
        self.pos = off + n as u64;
        Some(v)
    }
    fn byte(&mut self) -> Option<u8> {
        let b = *self.r.fill_buf().ok()?.first()?;
        self.r.consume(1);
        self.pos += 1;
        Some(b)
    }
    fn take(&mut self, n: usize) -> Option<Vec<u8>> {
        if self.pos + n as u64 > self.len {
            return None;
        }
        let mut v = vec![0u8; n];
        self.r.read_exact(&mut v).ok()?;
        self.pos += n as u64;
        Some(v)
    }
    /// Move forward; false when that would pass the end of the file.
    fn skip(&mut self, n: u64) -> bool {
        match self.pos.checked_add(n) {
            // Stays inside the read buffer when the step is small.
            Some(to) if to <= self.len && n <= i64::MAX as u64 => {
                if self.r.seek_relative(n as i64).is_err() {
                    return false;
                }
                self.pos = to;
                true
            }
            _ => false,
        }
    }
    fn seek(&mut self, to: u64) -> bool {
        if to > self.len || self.r.seek(SeekFrom::Start(self.base + to)).is_err() {
            return false;
        }
        self.pos = to;
        true
    }
}

fn be16(b: &[u8]) -> u32 {
    u16::from_be_bytes([b[0], b[1]]) as u32
}
fn be32(b: &[u8]) -> u32 {
    u32::from_be_bytes([b[0], b[1], b[2], b[3]])
}
fn be64(b: &[u8]) -> u64 {
    u64::from_be_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]])
}
fn le16(b: &[u8]) -> u32 {
    u16::from_le_bytes([b[0], b[1]]) as u32
}
fn le32(b: &[u8]) -> u32 {
    u32::from_le_bytes([b[0], b[1], b[2], b[3]])
}

const NOT_THIS_KIND: &str = "the content is not what the file's name says (something else was saved over it)";
const CUT_SHORT: &str = "the end of the file is missing";
const MIXED: &str = "part of the file holds other data";
const NO_INDEX: &str = "the video was cut off before it finished saving, so its index is missing";

/// Check one file. `ext` is its extension in lowercase, without the dot.
pub fn inspect(path: &Path, ext: &str) -> Report {
    let Some(mut s) = Src::open(path) else { return Report::unchecked() };
    if s.len == 0 {
        return Report::new(Status::Broken, "the file is empty");
    }
    let named = match ext {
        "jpg" | "jpeg" | "jpe" => Kind::Jpeg,
        "png" => Kind::Png,
        "gif" => Kind::Gif,
        "bmp" => Kind::Bmp,
        "mp4" | "mov" | "m4v" | "3gp" | "3g2" | "m4a" | "m4b" | "mj2" => Kind::Video,
        "heic" | "heif" | "avif" | "cr3" => Kind::BoxPicture,
        "pdf" => Kind::Pdf,
        "zip" | "docx" | "xlsx" | "pptx" | "odt" | "ods" | "odp" | "odg" | "epub" | "apk" | "jar" => Kind::Zip,
        "wav" | "avi" | "webp" => Kind::Riff,
        "sqlite" => Kind::Sqlite,
        "tif" | "tiff" => Kind::Tiff,
        e if is_tiff_raw(e) => Kind::Tiff,
        "raf" => Kind::Raf,
        _ => return Report::unchecked(),
    };
    // A whole file under the wrong name (a PNG saved as .jpg, an iPhone HEIC
    // renamed .jpg) is not damaged: it is checked as what it really is. A
    // format with no check here (an older or password-protected Office file,
    // an MKV named .mp4, a very large WAV) is left alone.
    let head = s.at(0, s.len.min(16) as usize).unwrap_or_default();
    if !s.seek(0) {
        return Report::unchecked();
    }
    let kind = match kind_of_head(&head) {
        Some(Kind::Other) => return Report::unchecked(),
        // Videos and Apple pictures share one container: the name says which.
        Some(Kind::Video) if matches!(named, Kind::Video | Kind::BoxPicture) => named,
        Some(Kind::Video) => Kind::BoxPicture,
        Some(real) => real,
        None => named,
    };
    match kind {
        Kind::Jpeg => jpeg(&mut s),
        Kind::Png => png(&mut s),
        Kind::Gif => gif(&mut s),
        Kind::Bmp => bmp(&mut s),
        Kind::Video => bmff(&mut s, true),
        Kind::BoxPicture => bmff(&mut s, false),
        Kind::Pdf => pdf(&mut s),
        Kind::Zip => zip(&mut s),
        Kind::Riff => riff(&mut s),
        Kind::Sqlite => sqlite(&mut s),
        Kind::Tiff => tiff(&mut s),
        Kind::Raf => raf(&mut s),
        Kind::Other => Report::unchecked(),
    }
}

/// Camera RAW photos built like a TIFF file (the header says "II*" or "MM*",
/// or a maker's own variant of it).
fn is_tiff_raw(ext: &str) -> bool {
    matches!(
        ext,
        "cr2" | "nef" | "nrw" | "arw" | "srf" | "sr2" | "dng" | "pef" | "orf" | "rw2" | "rwl" | "srw" | "3fr" | "erf"
            | "mef" | "mos" | "iiq" | "dcr" | "kdc"
    )
}

/// Camera RAW photos that carry a full-size JPEG copy of the picture inside
/// (for the camera's own screen), which can be saved when the RAW is damaged.
pub fn is_raw(ext: &str) -> bool {
    is_tiff_raw(ext) || matches!(ext, "cr3" | "raf")
}

/// The formats this module can check, plus "a known format without a check".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Jpeg,
    Png,
    Gif,
    Bmp,
    Video,
    BoxPicture,
    Pdf,
    Zip,
    Riff,
    Sqlite,
    Tiff,
    Raf,
    Other,
}

/// What a file's first bytes say it is. None when they say nothing definite
/// (then the file's name decides which check runs).
fn kind_of_head(h: &[u8]) -> Option<Kind> {
    let starts = |sig: &[u8]| h.len() >= sig.len() && &h[..sig.len()] == sig;
    if starts(&[0xFF, 0xD8, 0xFF]) {
        Some(Kind::Jpeg)
    } else if starts(b"\x89PNG\r\n\x1a\n") {
        Some(Kind::Png)
    } else if starts(b"GIF87a") || starts(b"GIF89a") {
        Some(Kind::Gif)
    } else if h.len() >= 12 && &h[4..8] == b"ftyp" {
        Some(Kind::Video)
    } else if starts(b"%PDF-") {
        Some(Kind::Pdf)
    } else if starts(b"PK\x03\x04") || starts(b"PK\x05\x06") {
        Some(Kind::Zip)
    } else if starts(b"RIFF") {
        Some(Kind::Riff)
    } else if starts(b"SQLite format 3\0") {
        Some(Kind::Sqlite)
    } else if starts(b"II*\0") || starts(b"MM\0*") // TIFF and most camera RAW
        || starts(b"IIRO") || starts(b"IIRS") // Olympus
        || starts(b"IIU\0") // Panasonic
    {
        Some(Kind::Tiff)
    } else if starts(b"FUJIFILMCCD-RAW") {
        Some(Kind::Raf)
    } else if starts(&[0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1]) // older and protected Office files
        || starts(&[0x1A, 0x45, 0xDF, 0xA3]) // MKV, WebM
        || starts(b"RF64") || starts(b"BW64") // WAV over 4 GB
        || starts(b"OggS")
        || starts(b"fLaC")
        || starts(b"ID3")
        || starts(b"II+\0") || starts(b"MM\0+") // BigTIFF
        || starts(b"Rar!")
        || starts(&[0x37, 0x7A, 0xBC, 0xAF, 0x27, 0x1C]) // 7z
        || starts(&[0x1F, 0x8B, 0x08]) // gzip
        || starts(&[0x30, 0x26, 0xB2, 0x75, 0x8E, 0x66, 0xCF, 0x11]) // WMV, WMA
    {
        Some(Kind::Other)
    } else {
        None
    }
}

// ───────────── TIFF and camera RAW ─────────────

/// Reads TIFF and the camera RAW formats built like it (CR2, NEF, ARW, DNG,
/// ORF, RW2, PEF…). The header points to tables that say where each piece of
/// picture data sits (the sensor data, the full-size preview, the thumbnail).
/// A piece that should sit past the end of the file proves the file was cut
/// short; the pieces before it (often the full-size preview) are still there.
fn tiff(s: &mut Src) -> Report {
    let Some(h) = s.take(8) else { return Report::new(Status::Broken, NOT_THIS_KIND) };
    let le = match &h[0..2] {
        b"II" => true,
        b"MM" => false,
        _ => return Report::new(Status::Broken, NOT_THIS_KIND),
    };
    let u16_of = |b: &[u8]| if le { le16(b) } else { be16(b) };
    let u32_of = |b: &[u8]| if le { le32(b) } else { be32(b) };
    // 42 is TIFF's own number; Olympus and Panasonic use their own.
    if !matches!(u16_of(&h[2..4]), 42 | 0x4F52 | 0x5352 | 0x55) {
        return Report::new(Status::Broken, NOT_THIS_KIND);
    }
    let first = u32_of(&h[4..8]) as u64;
    if first < 8 {
        return Report::new(Status::Broken, NOT_THIS_KIND);
    }
    // (where a piece starts, how long it is), for every piece the tables name.
    let mut pieces: Vec<(u64, u64)> = Vec::new();
    let mut dims: Option<(u32, u32)> = None;
    let mut queue = vec![first];
    let mut seen: HashSet<u64> = HashSet::new();
    let mut tables = 0u32;
    while let Some(at) = queue.pop() {
        if !seen.insert(at) || tables >= 64 {
            continue;
        }
        tables += 1;
        let Some(c) = s.at(at, 2) else {
            if tables == 1 {
                return Report::new(Status::Broken, CUT_SHORT);
            }
            pieces.push((at, 2));
            continue;
        };
        let n = u16_of(&c) as u64;
        if n == 0 || n > 1000 {
            if tables == 1 {
                return Report::new(Status::Broken, MIXED);
            }
            continue;
        }
        let Some(e) = s.at(at + 2, (n * 12 + 4) as usize) else {
            if tables == 1 {
                return Report::new(Status::Broken, CUT_SHORT);
            }
            pieces.push((at, n * 12 + 6));
            continue;
        };
        let (mut w, mut hgt) = (0u32, 0u32);
        let mut values: [Vec<u64>; 6] = Default::default();
        for i in 0..n as usize {
            let x = &e[i * 12..i * 12 + 12];
            let (tag, typ, count) = (u16_of(&x[0..2]), u16_of(&x[2..4]), u32_of(&x[4..8]) as u64);
            let size: u64 = match typ {
                3 => 2,
                4 | 13 => 4,
                _ => continue,
            };
            let slot = match tag {
                0x0100 | 0x0101 => {
                    if count == 1 {
                        let v = if size == 2 { u16_of(&x[8..10]) } else { u32_of(&x[8..12]) };
                        if tag == 0x0100 { w = v } else { hgt = v }
                    }
                    continue;
                }
                0x0111 => 0, // where the picture strips are
                0x0117 => 1, // how long each strip is
                0x0144 => 2, // where the tiles are
                0x0145 => 3, // how long each tile is
                0x0201 => 4, // a JPEG picture: where it starts…
                0x0202 => 5, // …and how long it is
                0x014A => {
                    // More tables (camera RAW keeps its sensor data and previews in them).
                    for v in read_values(s, x, count.min(64), size, &u16_of, &u32_of, &mut pieces) {
                        queue.push(v);
                    }
                    continue;
                }
                _ => continue,
            };
            if count == 0 || count > 100_000 {
                continue;
            }
            values[slot] = read_values(s, x, count, size, &u16_of, &u32_of, &mut pieces);
        }
        let next = u32_of(&e[n as usize * 12..n as usize * 12 + 4]) as u64;
        if next != 0 {
            queue.push(next);
        }
        for (offs, lens) in [(0, 1), (2, 3), (4, 5)] {
            for (&o, &l) in values[offs].iter().zip(values[lens].iter()) {
                if l > 0 {
                    pieces.push((o, l));
                }
            }
        }
        if w > 0 && hgt > 0 && dims.is_none_or(|(a, b)| (w as u64 * hgt as u64) > (a as u64 * b as u64)) {
            dims = Some((w, hgt));
        }
    }
    if pieces.is_empty() {
        return Report::unchecked().with_dims(dims);
    }
    let end = pieces.iter().map(|&(o, l)| o.saturating_add(l)).max().unwrap_or(0);
    if end > s.len {
        Report::new(Status::Partial, CUT_SHORT).with_percent(s.len, end).with_dims(dims)
    } else {
        Report::fine().with_dims(dims)
    }
}

/// The values of one table entry: in the entry itself when they fit in four
/// bytes, otherwise at the place it points to. A place past the end of the
/// file is noted as a piece (so the file counts as cut short).
fn read_values(
    s: &mut Src,
    x: &[u8],
    count: u64,
    size: u64,
    u16_of: &dyn Fn(&[u8]) -> u32,
    u32_of: &dyn Fn(&[u8]) -> u32,
    pieces: &mut Vec<(u64, u64)>,
) -> Vec<u64> {
    let bytes = count * size;
    let data = if bytes <= 4 {
        x[8..8 + bytes as usize].to_vec()
    } else {
        let at = u32_of(&x[8..12]) as u64;
        match s.at(at, bytes as usize) {
            Some(d) => d,
            None => {
                pieces.push((at, bytes));
                return Vec::new();
            }
        }
    };
    data.chunks_exact(size as usize)
        .map(|c| if size == 2 { u16_of(c) as u64 } else { u32_of(c) as u64 })
        .collect()
}

/// Fujifilm RAF: a fixed header that says where the JPEG preview and the
/// sensor data are.
fn raf(s: &mut Src) -> Report {
    let Some(h) = s.take(108) else { return Report::new(Status::Broken, CUT_SHORT) };
    if &h[0..15] != b"FUJIFILMCCD-RAW" {
        return Report::new(Status::Broken, NOT_THIS_KIND);
    }
    let end = [84usize, 92, 100]
        .iter()
        .map(|&i| (be32(&h[i..i + 4]) as u64).saturating_add(be32(&h[i + 4..i + 8]) as u64))
        .max()
        .unwrap_or(0);
    if end > s.len {
        Report::new(Status::Partial, CUT_SHORT).with_percent(s.len, end)
    } else {
        Report::fine()
    }
}

/// The biggest whole JPEG picture stored inside a file, at least `min_side`
/// pixels on its longer side. Camera RAW photos carry one for the camera's own
/// screen, usually as big as the photo itself and stored before the sensor
/// data, so it is often still whole when the end of the RAW is lost.
/// Returns where it starts, how long it is, and its size in pixels.
pub fn inner_picture(path: &Path, min_side: u32) -> Option<(u64, u64, (u32, u32))> {
    let f = File::open(path).ok()?;
    let mut r = BufReader::with_capacity(1 << 20, f);
    // Every place where a JPEG could start: FF D8 FF and a mark that can come first.
    let mut starts: Vec<u64> = Vec::new();
    let mut window: Vec<u8> = Vec::with_capacity((1 << 20) + 3);
    let mut window_at = 0u64;
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = match r.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => n,
            Err(_) => return None,
        };
        window.extend_from_slice(&buf[..n]);
        for i in 0..window.len().saturating_sub(3) {
            if window[i] == 0xFF
                && window[i + 1] == 0xD8
                && window[i + 2] == 0xFF
                && matches!(window[i + 3], 0xE0..=0xEF | 0xDB | 0xC4 | 0xC0 | 0xFE | 0xDD)
            {
                starts.push(window_at + i as u64);
            }
        }
        if starts.len() >= 64 {
            break;
        }
        // The last three bytes are looked at again with what follows them.
        let keep = window.len().min(3);
        window_at += (window.len() - keep) as u64;
        window.drain(..window.len() - keep);
    }
    let mut best: Option<(u64, u64, (u32, u32))> = None;
    for at in starts.into_iter().take(64) {
        let Some(mut s) = Src::open_from(path, at) else { continue };
        let rep = jpeg(&mut s);
        let Some((w, h)) = rep.dims.filter(|_| rep.status == Status::Fine) else { continue };
        if w.max(h) < min_side {
            continue;
        }
        let area = w as u64 * h as u64;
        if best.is_none_or(|(_, _, (bw, bh))| area > bw as u64 * bh as u64) {
            best = Some((at, s.pos, (w, h)));
        }
    }
    best
}

// ───────────── JPEG ─────────────

/// Markers that may sit between two scans of one picture.
fn between_scans(m: u8) -> bool {
    matches!(m, 0xC4 | 0xCC | 0xDA | 0xDB | 0xDC | 0xDD | 0xFE | 0xE0..=0xEF)
}

fn is_sof(m: u8) -> bool {
    matches!(m, 0xC0..=0xC3 | 0xC5..=0xC7 | 0xC9..=0xCB | 0xCD..=0xCF)
}

/// Walks the markers of a JPEG: the header, every scan of picture data, and the
/// end mark. Inside picture data a 0xFF byte may only be followed by 0x00, a
/// restart mark in the right order, or a mark that starts the next part;
/// anything else means other data sits there.
fn jpeg(s: &mut Src) -> Report {
    if s.take(2).as_deref() != Some(&[0xFF, 0xD8][..]) {
        return Report::new(Status::Broken, NOT_THIS_KIND);
    }
    let mut dims: Option<(u32, u32)> = None;
    let mut scans = 0u32;
    let mut pending: Option<u8> = None;
    // The file ends, or goes wrong, at the current position.
    let stop = |s: &Src, scans: u32, dims: Option<(u32, u32)>, reason: &'static str, mid: bool| -> Report {
        if scans == 0 || dims.is_none() {
            return Report::new(Status::Broken, reason).with_dims(dims);
        }
        let r = Report::new(Status::Partial, reason).with_dims(dims);
        if mid {
            r.with_percent(s.pos, s.len)
        } else {
            r
        }
    };
    loop {
        let m = match pending.take() {
            Some(m) => m,
            None => {
                match s.byte() {
                    None => return stop(s, scans, dims, CUT_SHORT, false),
                    Some(0xFF) => {}
                    Some(_) => return stop(s, scans, dims, MIXED, true),
                }
                loop {
                    match s.byte() {
                        None => return stop(s, scans, dims, CUT_SHORT, false),
                        Some(0xFF) => continue,
                        Some(m) => break m,
                    }
                }
            }
        };
        match m {
            0xD9 => {
                return if scans > 0 && dims.is_some() {
                    Report::fine().with_dims(dims)
                } else {
                    Report::new(Status::Broken, "the picture has no picture data").with_dims(dims)
                };
            }
            // Marks without a length.
            0x01 | 0xD0..=0xD7 => continue,
            0x00 | 0xD8 => return stop(s, scans, dims, MIXED, true),
            _ => {}
        }
        let Some(l) = s.take(2) else { return stop(s, scans, dims, CUT_SHORT, false) };
        let seg = be16(&l) as u64;
        if seg < 2 {
            return stop(s, scans, dims, MIXED, true);
        }
        let mut rest = seg - 2;
        if is_sof(m) && rest >= 5 {
            let Some(h) = s.take(5) else { return stop(s, scans, dims, CUT_SHORT, false) };
            let (height, width) = (be16(&h[1..3]), be16(&h[3..5]));
            if width > 0 {
                dims = Some((width, height));
            }
            rest -= 5;
        }
        if !s.skip(rest) {
            return stop(s, scans, dims, CUT_SHORT, false);
        }
        if m != 0xDA {
            continue;
        }
        // Picture data of one scan.
        scans += 1;
        let mut next_restart = 0u8;
        loop {
            if !s.past_ff() {
                return stop(s, scans, dims, CUT_SHORT, false);
            }
            let mut n = s.byte();
            while n == Some(0xFF) {
                n = s.byte();
            }
            match n {
                None => return stop(s, scans, dims, CUT_SHORT, false),
                Some(0x00) => {}
                Some(r @ 0xD0..=0xD7) => {
                    if r - 0xD0 != next_restart {
                        return stop(s, scans, dims, MIXED, true);
                    }
                    next_restart = (next_restart + 1) % 8;
                }
                Some(k) if k == 0xD9 || between_scans(k) => {
                    pending = Some(k);
                    break;
                }
                Some(_) => return stop(s, scans, dims, MIXED, true),
            }
        }
    }
}

// ───────────── PNG ─────────────

const fn crc_table() -> [u32; 256] {
    let mut t = [0u32; 256];
    let mut n = 0;
    while n < 256 {
        let mut c = n as u32;
        let mut k = 0;
        while k < 8 {
            c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
            k += 1;
        }
        t[n] = c;
        n += 1;
    }
    t
}
static CRC: [u32; 256] = crc_table();

fn crc_update(mut c: u32, data: &[u8]) -> u32 {
    for &b in data {
        c = CRC[((c ^ b as u32) & 0xFF) as usize] ^ (c >> 8);
    }
    c
}

/// CRC-32 as used by PNG and ZIP.
pub fn crc32(data: &[u8]) -> u32 {
    crc_update(0xFFFF_FFFF, data) ^ 0xFFFF_FFFF
}

/// Every part of a PNG carries its own checksum, so damage anywhere shows.
fn png(s: &mut Src) -> Report {
    if s.take(8).as_deref() != Some(&b"\x89PNG\r\n\x1a\n"[..]) {
        return Report::new(Status::Broken, NOT_THIS_KIND);
    }
    let mut dims: Option<(u32, u32)> = None;
    let mut data_ok = false;
    let stop = |s: &Src, data_ok: bool, dims: Option<(u32, u32)>, reason: &'static str, mid: bool| -> Report {
        let r = Report::new(if data_ok { Status::Partial } else { Status::Broken }, reason).with_dims(dims);
        if mid && data_ok {
            r.with_percent(s.pos, s.len)
        } else {
            r
        }
    };
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let at = s.pos;
        let Some(h) = s.take(8) else { return stop(s, data_ok, dims, CUT_SHORT, false) };
        let len = be32(&h[0..4]) as u64;
        let kind = [h[4], h[5], h[6], h[7]];
        if len > 0x7FFF_FFFF || !kind.iter().all(|c| c.is_ascii_alphabetic()) {
            s.pos = at;
            return stop(s, data_ok, dims, MIXED, true);
        }
        if at == 8 && (&kind != b"IHDR" || len != 13) {
            return Report::new(Status::Broken, "the picture's header is damaged");
        }
        let mut c = crc_update(0xFFFF_FFFF, &kind);
        let mut left = len;
        let mut first: Vec<u8> = Vec::new();
        while left > 0 {
            let n = left.min(buf.len() as u64) as usize;
            if s.pos + n as u64 > s.len || s.r.read_exact(&mut buf[..n]).is_err() {
                return stop(s, data_ok, dims, CUT_SHORT, false);
            }
            s.pos += n as u64;
            if first.is_empty() {
                first.extend_from_slice(&buf[..n.min(16)]);
            }
            c = crc_update(c, &buf[..n]);
            left -= n as u64;
        }
        let Some(want) = s.take(4) else { return stop(s, data_ok, dims, CUT_SHORT, false) };
        // A lowercase first letter marks an optional part (text, colour profile).
        // Picture viewers ignore a bad checksum there, and so does this check.
        let optional = kind[0].is_ascii_lowercase();
        if be32(&want) != c ^ 0xFFFF_FFFF && !optional {
            s.pos = at;
            return stop(s, data_ok, dims, MIXED, true);
        }
        match &kind {
            b"IHDR" if first.len() >= 8 => {
                let (w, hgt) = (be32(&first[0..4]), be32(&first[4..8]));
                if w == 0 || hgt == 0 {
                    return Report::new(Status::Broken, "the picture's header is damaged");
                }
                dims = Some((w, hgt));
            }
            b"IDAT" => data_ok = true,
            b"IEND" => {
                return if data_ok {
                    Report::fine().with_dims(dims)
                } else {
                    Report::new(Status::Broken, "the picture has no picture data").with_dims(dims)
                };
            }
            _ => {}
        }
    }
}

// ───────────── GIF ─────────────

fn gif(s: &mut Src) -> Report {
    let Some(h) = s.take(13) else { return Report::new(Status::Broken, CUT_SHORT) };
    if &h[0..6] != b"GIF87a" && &h[0..6] != b"GIF89a" {
        return Report::new(Status::Broken, NOT_THIS_KIND);
    }
    let dims = Some((le16(&h[6..8]), le16(&h[8..10])));
    let table = |packed: u8| if packed & 0x80 != 0 { 3u64 << ((packed & 7) + 1) } else { 0 };
    let mut images = 0u32;
    let stop = |s: &Src, images: u32, reason: &'static str, mid: bool| -> Report {
        let r = Report::new(if images > 0 { Status::Partial } else { Status::Broken }, reason).with_dims(dims);
        if mid && images > 0 {
            r.with_percent(s.pos, s.len)
        } else {
            r
        }
    };
    if !s.skip(table(h[10])) {
        return stop(s, images, CUT_SHORT, false);
    }
    // Data comes in blocks of up to 255 bytes, ended by an empty block.
    fn blocks(s: &mut Src) -> bool {
        loop {
            match s.byte() {
                None => return false,
                Some(0) => return true,
                Some(n) => {
                    if !s.skip(n as u64) {
                        return false;
                    }
                }
            }
        }
    }
    loop {
        match s.byte() {
            // Some programs leave the end mark out; every picture before it is whole.
            None if images > 0 => return Report::fine().with_dims(dims),
            None => return stop(s, images, CUT_SHORT, false),
            Some(0) => {}
            Some(0x3B) => {
                return if images > 0 {
                    Report::fine().with_dims(dims)
                } else {
                    Report::new(Status::Broken, "the picture has no picture data").with_dims(dims)
                };
            }
            Some(0x21) => {
                if s.byte().is_none() || !blocks(s) {
                    return stop(s, images, CUT_SHORT, false);
                }
            }
            Some(0x2C) => {
                let Some(d) = s.take(9) else { return stop(s, images, CUT_SHORT, false) };
                // Colour table, then one byte of code size, then the data blocks.
                if !s.skip(table(d[8]) + 1) || !blocks(s) {
                    return stop(s, images, CUT_SHORT, false);
                }
                images += 1;
            }
            Some(_) => return stop(s, images, MIXED, true),
        }
    }
}

// ───────────── BMP ─────────────

fn bmp(s: &mut Src) -> Report {
    let Some(h) = s.take(26) else { return Report::new(Status::Broken, CUT_SHORT) };
    if &h[0..2] != b"BM" {
        return Report::new(Status::Broken, NOT_THIS_KIND);
    }
    let size = le32(&h[2..6]) as u64;
    let dims = Some((le32(&h[18..22]), (le32(&h[22..26]) as i32).unsigned_abs()));
    if size > s.len {
        return Report::new(Status::Partial, CUT_SHORT).with_dims(dims).with_percent(s.len, size);
    }
    // Some writers leave the size field empty; that proves nothing either way.
    if size < 26 {
        return Report::unchecked().with_dims(dims);
    }
    Report::fine().with_dims(dims)
}

// ───────────── MP4 / MOV / HEIC (boxes) ─────────────

/// One box header at `pos`: (name, header length, whole length).
fn box_at(s: &mut Src, pos: u64, end: u64) -> Option<([u8; 4], u64, u64)> {
    if pos.checked_add(8)? > end {
        return None;
    }
    let h = s.at(pos, 8)?;
    let name = [h[4], h[5], h[6], h[7]];
    let (hdr, size): (u64, u64) = match be32(&h[0..4]) {
        1 => {
            if pos + 16 > end {
                return None;
            }
            (16, be64(&s.at(pos + 8, 8)?))
        }
        0 => (8, end - pos),
        n => (8, n as u64),
    };
    let named = name.iter().all(|c| c.is_ascii_alphanumeric() || *c == b' ' || *c == 0xA9 || *c == b'_');
    // A size no file can have is treated as not a box at all.
    if size < hdr || size > (1 << 56) || !named {
        return None;
    }
    Some((name, hdr, size))
}

/// How many of the video's data chunks start inside the file: (inside, all).
fn chunks_inside(s: &mut Src, moov: (u64, u64)) -> (u64, u64) {
    let len = s.len;
    let (mut inside, mut all) = (0u64, 0u64);
    let mut stack = vec![moov];
    let mut guard = 0u32;
    while let Some((mut p, end)) = stack.pop() {
        while let Some((name, hdr, size)) = box_at(s, p, end) {
            guard += 1;
            if guard > 20_000 || p + size > end {
                return (inside, all);
            }
            match &name {
                b"trak" | b"mdia" | b"minf" | b"stbl" => stack.push((p + hdr, p + size)),
                b"stco" | b"co64" => {
                    let wide = &name == b"co64";
                    let each = if wide { 8u64 } else { 4 };
                    if s.seek(p + hdr) {
                        if let Some(v) = s.take(8) {
                            let room = (size - hdr).saturating_sub(8) / each;
                            let mut left = (be32(&v[4..8]) as u64).min(room);
                            while left > 0 {
                                let n = left.min(8192);
                                let Some(d) = s.take((n * each) as usize) else { break };
                                for e in d.chunks_exact(each as usize) {
                                    let off = if wide { be64(e) } else { be32(e) as u64 };
                                    all += 1;
                                    if off < len {
                                        inside += 1;
                                    }
                                }
                                left -= n;
                            }
                        }
                    }
                }
                _ => {}
            }
            p += size;
        }
    }
    (inside, all)
}

/// Videos and Apple pictures are made of boxes. A video needs its index
/// ("moov") and its data ("mdat") whole, and the index must point inside the file.
fn bmff(s: &mut Src, video: bool) -> Report {
    let len = s.len;
    let mut pos = 0u64;
    let mut boxes = 0u32;
    let mut moov: Option<(u64, u64)> = None;
    let mut moov_cut = false;
    let mut mdat = false;
    let mut mdat_end: Option<u64> = None; // where a cut-off mdat should have ended
    let mut meta = false;
    while pos < len && boxes < 10_000 {
        let Some((name, hdr, size)) = box_at(s, pos, len) else { break };
        boxes += 1;
        let end = pos + size;
        match &name {
            b"moov" if end <= len => moov = Some((pos + hdr, end)),
            b"moov" => moov_cut = true,
            b"mdat" => {
                mdat = true;
                if end > len {
                    mdat_end = Some(end);
                }
            }
            b"meta" => meta = end <= len,
            _ => {}
        }
        if end > len {
            break;
        }
        pos = end;
    }
    if boxes == 0 {
        return Report::new(Status::Broken, NOT_THIS_KIND);
    }
    if !video {
        // Pictures: only a definite cut is reported; a pass is not claimed.
        return match mdat_end {
            Some(end) => Report::new(Status::Partial, CUT_SHORT).with_percent(len, end),
            None if !meta && moov.is_none() => Report::new(Status::Broken, "the picture's index is missing"),
            None => Report::unchecked(),
        };
    }
    if moov_cut {
        return Report::new(Status::Broken, "the video's index is cut off");
    }
    let Some(moov) = moov else {
        return Report::new(Status::Broken, if mdat { NO_INDEX } else { CUT_SHORT });
    };
    if let Some(end) = mdat_end {
        return Report::new(Status::Partial, "the end of the video is missing").with_percent(len, end);
    }
    let (inside, all) = chunks_inside(s, moov);
    if all > 0 && inside < all {
        return Report::new(Status::Partial, "the end of the video is missing").with_percent(inside, all);
    }
    if !mdat && all > 0 {
        return Report::new(Status::Broken, "the video has an index but no picture or sound data");
    }
    Report::fine()
}

// ───────────── PDF ─────────────

fn pdf(s: &mut Src) -> Report {
    let head = s.take(s.len.min(1024) as usize).unwrap_or_default();
    if !head.windows(5).any(|w| w == b"%PDF-") {
        return Report::new(Status::Broken, NOT_THIS_KIND);
    }
    let tail_len = s.len.min(2048);
    if !s.seek(s.len - tail_len) {
        return Report::unchecked();
    }
    let tail = s.take(tail_len as usize).unwrap_or_default();
    if tail.windows(5).any(|w| w == b"%%EOF") {
        Report::fine()
    } else {
        Report::new(Status::Partial, "the end of the document is missing; some pages may still open")
    }
}

// ───────────── ZIP and Office files ─────────────

/// A ZIP (and every Word, Excel or PowerPoint file since 2007) ends with a list
/// of its contents. The list must be there, and each entry must point at a
/// file header inside the archive.
fn zip(s: &mut Src) -> Report {
    let Some(head) = s.take(s.len.min(4) as usize) else { return Report::unchecked() };
    if head == b"PK\x05\x06" {
        return Report::fine(); // an empty archive is only the end record
    }
    let r = zip_list(s);
    if head == b"PK\x03\x04" {
        return r;
    }
    // Something else sits in front (a self-extracting archive, a program's
    // start-up script). It is an archive only if its list of contents proves it.
    match r.status {
        Status::Fine | Status::Unchecked => r,
        _ => Report::new(Status::Broken, NOT_THIS_KIND),
    }
}

fn zip_list(s: &mut Src) -> Report {
    const NO_LIST: &str = "the list of contents at the end is missing; some files inside may still be extractable";
    let tail_len = s.len.min(66 * 1024);
    let tail_at = s.len - tail_len;
    if !s.seek(tail_at) {
        return Report::unchecked();
    }
    let tail = s.take(tail_len as usize).unwrap_or_default();
    let Some(i) = tail.windows(4).rposition(|w| w == b"PK\x05\x06") else {
        return Report::new(Status::Partial, NO_LIST);
    };
    if i + 22 > tail.len() {
        return Report::new(Status::Partial, NO_LIST);
    }
    let e = &tail[i..i + 22];
    let entries = le16(&e[10..12]) as u64;
    let cd_size = le32(&e[12..16]) as u64;
    let cd_off = le32(&e[16..20]) as u64;
    if entries == 0xFFFF || cd_size == 0xFFFF_FFFF || cd_off == 0xFFFF_FFFF {
        return Report::unchecked(); // ZIP64: larger than this check reads
    }
    let eocd_at = tail_at + i as u64;
    if cd_off + cd_size > eocd_at {
        return Report::new(Status::Partial, NO_LIST);
    }
    // Carved archives can have data in front; the list then sits later than it says.
    let shift = eocd_at - (cd_off + cd_size);
    if cd_size > 16 * 1024 * 1024 || !s.seek(cd_off + shift) {
        return Report::unchecked();
    }
    let Some(cd) = s.take(cd_size as usize) else { return Report::new(Status::Partial, NO_LIST) };
    let mut p = 0usize;
    let mut seen = 0u64;
    let mut offsets: Vec<u64> = Vec::new();
    while p + 46 <= cd.len() && &cd[p..p + 4] == b"PK\x01\x02" {
        let name = le16(&cd[p + 28..p + 30]) as usize;
        let extra = le16(&cd[p + 30..p + 32]) as usize;
        let comment = le16(&cd[p + 32..p + 34]) as usize;
        let off = le32(&cd[p + 42..p + 46]) as u64;
        if off != 0xFFFF_FFFF && offsets.len() < 2000 {
            offsets.push(off + shift);
        }
        seen += 1;
        p += 46 + name + extra + comment;
    }
    if seen != entries {
        return Report::new(Status::Partial, "the list of contents is damaged; some files inside may still be extractable");
    }
    let mut good = 0u64;
    for off in &offsets {
        if s.at(*off, 4).as_deref() == Some(&b"PK\x03\x04"[..]) {
            good += 1;
        }
    }
    if good < offsets.len() as u64 {
        return Report::new(Status::Partial, "some of the files inside are missing or overwritten")
            .with_percent(good, offsets.len() as u64);
    }
    Report::fine()
}

// ───────────── WAV / AVI / WebP ─────────────

fn riff(s: &mut Src) -> Report {
    let Some(h) = s.take(12) else { return Report::new(Status::Broken, CUT_SHORT) };
    if &h[0..4] != b"RIFF" {
        return Report::new(Status::Broken, NOT_THIS_KIND);
    }
    let want = le32(&h[4..8]) as u64 + 8;
    // Recorders that lost power leave the size empty or at its maximum.
    if want <= 12 || want >= 0xFFFF_FFF0 {
        return Report::unchecked();
    }
    // Some programs store the whole file's length here, eight bytes too many.
    if want > s.len.saturating_add(8) {
        Report::new(Status::Partial, CUT_SHORT).with_percent(s.len, want)
    } else {
        Report::fine()
    }
}

// ───────────── SQLite ─────────────

fn sqlite(s: &mut Src) -> Report {
    let Some(h) = s.take(32) else { return Report::new(Status::Broken, CUT_SHORT) };
    if &h[0..16] != b"SQLite format 3\0" {
        // A password-protected database looks like random data from its first byte.
        return Report::unchecked();
    }
    let page = match be16(&h[16..18]) {
        1 => 65536u64,
        n => n as u64,
    };
    let pages = be32(&h[28..32]) as u64;
    if page < 512 || pages == 0 {
        return Report::unchecked();
    }
    if page * pages > s.len {
        Report::new(Status::Partial, CUT_SHORT).with_percent(s.len, page * pages)
    } else {
        Report::fine()
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU32, Ordering};

    static N: AtomicU32 = AtomicU32::new(0);

    fn check(ext: &str, bytes: &[u8]) -> Report {
        let p: PathBuf = std::env::temp_dir().join(format!(
            "recovme-health-{}-{}.{ext}",
            std::process::id(),
            N.fetch_add(1, Ordering::SeqCst)
        ));
        std::fs::write(&p, bytes).unwrap();
        let r = inspect(&p, ext);
        let _ = std::fs::remove_file(&p);
        r
    }

    // A small but structurally complete JPEG: header, size, one scan with
    // stuffed bytes and two restart marks, end mark.
    pub(crate) fn jpeg_bytes() -> Vec<u8> {
        let mut v = vec![0xFF, 0xD8];
        v.extend([0xFF, 0xE0, 0x00, 0x04, 0x4A, 0x46]); // APP0
        v.extend([0xFF, 0xC0, 0x00, 0x0B, 8, 0x01, 0xE0, 0x02, 0x80, 1, 1, 0x11, 0]); // 640×480
        v.extend([0xFF, 0xDA, 0x00, 0x08, 1, 1, 0, 0, 63, 0]); // SOS
        v.extend([0x12, 0x34, 0xFF, 0x00, 0x56]);
        v.extend([0xFF, 0xD0, 0x9A, 0xBC, 0xFF, 0xD1, 0xDE]);
        v.extend([0xFF, 0xD9]);
        v
    }

    #[test]
    fn jpeg_whole_is_fine_with_size() {
        let r = check("jpg", &jpeg_bytes());
        assert_eq!(r.status, Status::Fine);
        assert_eq!(r.dims, Some((640, 480)));
    }

    #[test]
    fn jpeg_cut_short_is_partial() {
        let v = jpeg_bytes();
        let r = check("jpg", &v[..v.len() - 4]);
        assert_eq!(r.status, Status::Partial);
        assert_eq!(r.reason, CUT_SHORT);
    }

    #[test]
    fn jpeg_with_other_data_inside_is_partial() {
        let mut v = jpeg_bytes();
        let n = v.len();
        v[n - 4] = 0xD5; // restart marks out of order
        assert_eq!(check("jpg", &v).status, Status::Partial);
        let mut w = jpeg_bytes();
        let at = w.len() - 9;
        w.insert(at, 0x4F); // FF 4F: a mark that can't be inside picture data
        w.insert(at, 0xFF);
        let r = check("jpg", &w);
        assert_eq!(r.status, Status::Partial);
        assert!(r.percent.is_some());
    }

    #[test]
    fn jpeg_without_picture_or_wrong_content_is_broken() {
        assert_eq!(check("jpg", &[0xFF, 0xD8, 0xFF, 0xD9]).status, Status::Broken);
        assert_eq!(check("jpg", b"this is a text file, not a photo").status, Status::Broken);
        assert_eq!(check("jpg", &jpeg_bytes()[..12]).status, Status::Broken);
    }

    fn chunk(kind: &[u8; 4], data: &[u8]) -> Vec<u8> {
        let mut v = (data.len() as u32).to_be_bytes().to_vec();
        v.extend(kind);
        v.extend(data);
        let mut both = kind.to_vec();
        both.extend(data);
        v.extend(crc32(&both).to_be_bytes());
        v
    }

    fn png_bytes() -> Vec<u8> {
        let mut v = b"\x89PNG\r\n\x1a\n".to_vec();
        let mut ihdr = 800u32.to_be_bytes().to_vec();
        ihdr.extend(600u32.to_be_bytes());
        ihdr.extend([8, 2, 0, 0, 0]);
        v.extend(chunk(b"IHDR", &ihdr));
        v.extend(chunk(b"IDAT", &[1, 2, 3, 4, 5, 6, 7, 8, 9, 10]));
        v.extend(chunk(b"IDAT", &[11, 12, 13, 14]));
        v.extend(chunk(b"IEND", &[]));
        v
    }

    #[test]
    fn crc_matches_the_known_png_end_mark() {
        assert_eq!(crc32(b"IEND"), 0xAE42_6082);
    }

    #[test]
    fn png_whole_cut_and_damaged() {
        let v = png_bytes();
        let r = check("png", &v);
        assert_eq!((r.status, r.dims), (Status::Fine, Some((800, 600))));
        assert_eq!(check("png", &v[..v.len() - 6]).status, Status::Partial);
        // Damage in the second data part: the first part still counts.
        let mut bad = v.clone();
        let n = bad.len();
        bad[n - 18] ^= 0x40;
        let r = check("png", &bad);
        assert_eq!(r.status, Status::Partial);
        assert!(r.percent.is_some());
        // Damage in the first data part: nothing usable.
        let mut worse = v.clone();
        worse[8 + 25 + 10] ^= 0x40;
        assert_eq!(check("png", &worse).status, Status::Broken);
        assert_eq!(check("png", &v[..30]).status, Status::Broken);
    }

    #[test]
    fn gif_whole_and_cut() {
        let mut v = b"GIF89a".to_vec();
        v.extend([1u8, 0, 1, 0, 0x80, 0, 0]); // 1×1, with a colour table
        v.extend([0u8, 0, 0, 255, 255, 255]);
        v.extend([0x2Cu8, 0, 0, 0, 0, 1, 0, 1, 0, 0]);
        v.extend([2u8, 2, 0x44, 1, 0]);
        v.push(0x3B);
        let r = check("gif", &v);
        assert_eq!((r.status, r.dims), (Status::Fine, Some((1, 1))));
        // No end mark: still whole. Cut inside the only picture: nothing to show.
        assert_eq!(check("gif", &v[..v.len() - 1]).status, Status::Fine);
        assert_eq!(check("gif", &v[..v.len() - 4]).status, Status::Broken);
        // A second picture that is cut off: the first one still opens.
        let mut two = v[..v.len() - 1].to_vec();
        two.extend([0x2Cu8, 0, 0, 0, 0, 1, 0, 1, 0, 0]);
        two.extend([2u8, 2, 0x44]);
        assert_eq!(check("gif", &two).status, Status::Partial);
    }

    fn bx(name: &[u8; 4], body: &[u8]) -> Vec<u8> {
        let mut v = ((body.len() + 8) as u32).to_be_bytes().to_vec();
        v.extend(name);
        v.extend(body);
        v
    }

    /// ftyp + mdat + moov whose index points at `offsets`.
    fn mp4_bytes(offsets: &[u32], mdat_len: usize) -> Vec<u8> {
        let mut stco = vec![0, 0, 0, 0];
        stco.extend((offsets.len() as u32).to_be_bytes());
        for o in offsets {
            stco.extend(o.to_be_bytes());
        }
        let stbl = bx(b"stbl", &bx(b"stco", &stco));
        let moov = bx(b"moov", &bx(b"trak", &bx(b"mdia", &bx(b"minf", &stbl))));
        let mut v = bx(b"ftyp", b"isom\0\0\0\0isom");
        v.extend(bx(b"mdat", &vec![7u8; mdat_len]));
        v.extend(moov);
        v
    }

    #[test]
    fn video_whole_is_fine() {
        assert_eq!(check("mp4", &mp4_bytes(&[28, 60, 100], 200)).status, Status::Fine);
    }

    #[test]
    fn video_without_index_is_broken() {
        let v = mp4_bytes(&[28], 200);
        let cut = &v[..20 + 8 + 150]; // ends inside mdat: the index never got written
        let r = check("mp4", cut);
        assert_eq!(r.status, Status::Broken);
        assert_eq!(r.reason, NO_INDEX);
    }

    #[test]
    fn video_index_pointing_past_the_end_is_partial() {
        let r = check("mov", &mp4_bytes(&[28, 60, 5000, 9000], 200));
        assert_eq!(r.status, Status::Partial);
        assert_eq!(r.percent, Some(50));
    }

    #[test]
    fn video_with_wrong_content_is_broken() {
        assert_eq!(check("mp4", &[0u8; 64]).status, Status::Broken);
    }

    fn zip_bytes() -> Vec<u8> {
        let name = b"a.txt";
        let data = b"hello";
        let mut v = b"PK\x03\x04".to_vec();
        v.extend([0u8; 22]);
        v.extend((name.len() as u16).to_le_bytes());
        v.extend([0u8; 2]);
        v.extend(name);
        v.extend(data);
        let cd_off = v.len() as u32;
        let mut cd = b"PK\x01\x02".to_vec();
        cd.extend([0u8; 24]);
        cd.extend((name.len() as u16).to_le_bytes());
        cd.extend([0u8; 12]);
        cd.extend(0u32.to_le_bytes()); // the file's header is at the start
        cd.extend(name);
        v.extend(&cd);
        v.extend(b"PK\x05\x06");
        v.extend([0u8; 4]);
        v.extend(1u16.to_le_bytes());
        v.extend(1u16.to_le_bytes());
        v.extend((cd.len() as u32).to_le_bytes());
        v.extend(cd_off.to_le_bytes());
        v.extend([0u8; 2]);
        v
    }

    #[test]
    fn zip_whole_cut_and_overwritten() {
        let v = zip_bytes();
        assert_eq!(check("docx", &v).status, Status::Fine);
        assert_eq!(check("zip", &v[..v.len() - 30]).status, Status::Partial);
        assert_eq!(check("xlsx", b"not an archive at all").status, Status::Broken);
        // Data in front (as carving can leave): the list is still found.
        let mut shifted = b"PK\x03\x04".to_vec();
        shifted.extend([0u8; 60]);
        shifted.extend(&v);
        assert_eq!(check("zip", &shifted).status, Status::Fine);
        // A start-up script in front (a runnable .jar): still a whole archive.
        let mut script = b"#!/bin/sh\nexec java -jar \"$0\" \"$@\"\n".to_vec();
        script.extend(&v);
        assert_eq!(check("jar", &script).status, Status::Fine);
    }

    #[test]
    fn whole_files_under_the_wrong_name_are_not_called_damaged() {
        // A PNG saved as .jpg is checked as a PNG.
        let r = check("jpg", &png_bytes());
        assert_eq!((r.status, r.dims.is_some()), (Status::Fine, true));
        assert_eq!(check("png", &jpeg_bytes()).status, Status::Fine);
        // A cut-off PNG is still caught under the wrong name.
        let p = png_bytes();
        assert_ne!(check("jpg", &p[..p.len() - 6]).status, Status::Fine);
        // Formats without a check here are left alone, whatever they are named.
        let ole = [0xD0u8, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1, 0, 0, 0, 0, 0, 0, 0, 0];
        assert_eq!(check("docx", &ole).status, Status::Unchecked);
        assert_eq!(check("mp4", &[0x1A, 0x45, 0xDF, 0xA3, 1, 2, 3, 4]).status, Status::Unchecked);
        assert_eq!(check("wav", b"RF64\xff\xff\xff\xffWAVEds64").status, Status::Unchecked);
        assert_eq!(check("sqlite", &[0x5Au8; 64]).status, Status::Unchecked);
        // An iPhone picture renamed .jpg: only a definite cut would be reported.
        let mut heic = bx(b"ftyp", b"heic\0\0\0\0");
        heic.extend(bx(b"meta", &[0u8; 8]));
        assert_eq!(check("jpg", &heic).status, Status::Unchecked);
    }

    fn ifd_entry(v: &mut Vec<u8>, tag: u16, typ: u16, value: u32) {
        v.extend(tag.to_le_bytes());
        v.extend(typ.to_le_bytes());
        v.extend(1u32.to_le_bytes());
        v.extend(value.to_le_bytes());
    }

    /// A small camera RAW: one table with the picture size, a full-size JPEG
    /// preview, then the sensor data (one strip of `raw_len` bytes).
    pub(crate) fn raw_bytes(raw_len: usize) -> Vec<u8> {
        let jpg = jpeg_bytes();
        let jpeg_at = 8 + 2 + 6 * 12 + 4;
        let strip_at = jpeg_at + jpg.len() as u32;
        let mut v = b"II*\0".to_vec();
        v.extend(8u32.to_le_bytes());
        v.extend(6u16.to_le_bytes());
        ifd_entry(&mut v, 0x0100, 3, 4000);
        ifd_entry(&mut v, 0x0101, 3, 3000);
        ifd_entry(&mut v, 0x0111, 4, strip_at);
        ifd_entry(&mut v, 0x0117, 4, raw_len as u32);
        ifd_entry(&mut v, 0x0201, 4, jpeg_at);
        ifd_entry(&mut v, 0x0202, 4, jpg.len() as u32);
        v.extend(0u32.to_le_bytes());
        assert_eq!(v.len() as u32, jpeg_at);
        v.extend(&jpg);
        // Sensor data never holds 0xFF here, so no false JPEG start.
        v.extend((0..raw_len).map(|i| (i * 7 % 251) as u8));
        v
    }

    #[test]
    fn raw_whole_and_cut_short() {
        let v = raw_bytes(5000);
        let r = check("cr2", &v);
        assert_eq!((r.status, r.dims), (Status::Fine, Some((4000, 3000))));
        let r = check("nef", &v[..v.len() - 3000]);
        assert_eq!((r.status, r.reason), (Status::Partial, CUT_SHORT));
        assert!(r.percent.is_some_and(|p| p < 100));
        // Cut inside the first table: nothing to show.
        assert_eq!(check("dng", &v[..30]).status, Status::Broken);
        // A TIFF under another name is checked as what it is.
        assert_eq!(check("jpg", &v).status, Status::Fine);
        // Something else saved over a RAW.
        assert_eq!(check("arw", b"this is not a photo, just some words").status, Status::Broken);
        // Big-endian TIFF ("MM").
        let mut be = b"MM\0*".to_vec();
        be.extend(8u32.to_be_bytes());
        be.extend(1u16.to_be_bytes());
        be.extend(0x0111u16.to_be_bytes());
        be.extend(4u16.to_be_bytes());
        be.extend(1u32.to_be_bytes());
        be.extend(4000u32.to_be_bytes());
        be.extend(0u32.to_be_bytes());
        assert_eq!(check("tif", &be).status, Status::Unchecked); // no lengths: nothing to judge
    }

    #[test]
    fn raf_whole_and_cut_short() {
        let mut v = b"FUJIFILMCCD-RAW 0201FF383501".to_vec();
        v.resize(84, b' ');
        for (at, len) in [(108u32, 100u32), (208, 0), (208, 500)] {
            v.extend(at.to_be_bytes());
            v.extend(len.to_be_bytes());
        }
        v.resize(708, 1);
        assert_eq!(check("raf", &v).status, Status::Fine);
        assert_eq!(check("raf", &v[..400]).status, Status::Partial);
    }

    #[test]
    fn the_picture_inside_a_cut_raw_is_found() {
        let v = raw_bytes(5000);
        let cut = &v[..v.len() - 3000];
        let p = std::env::temp_dir().join(format!("recovme-inner-{}.cr2", std::process::id()));
        std::fs::write(&p, cut).unwrap();
        let found = inner_picture(&p, 640);
        let too_big = inner_picture(&p, 1000);
        let _ = std::fs::remove_file(&p);
        let (at, len, dims) = found.unwrap();
        assert_eq!(&cut[at as usize..(at + len) as usize], &jpeg_bytes()[..]);
        assert_eq!(dims, (640, 480));
        assert!(too_big.is_none());
    }

    #[test]
    fn small_slips_by_the_writing_program_are_forgiven() {
        // WAV whose size field holds the whole file's length.
        let mut wav = b"RIFF".to_vec();
        wav.extend(48u32.to_le_bytes());
        wav.extend(b"WAVE");
        wav.extend([0u8; 36]);
        assert_eq!(check("wav", &wav).status, Status::Fine);
        // PNG with a bad checksum on an optional text part.
        let mut p = b"\x89PNG\r\n\x1a\n".to_vec();
        let whole = png_bytes();
        let ihdr_end = 8 + 12 + 13;
        p.extend(&whole[8..ihdr_end]);
        let mut text = chunk(b"tEXt", b"note");
        let last = text.len() - 1;
        text[last] ^= 0xFF;
        p.extend(&text);
        p.extend(&whole[ihdr_end..]);
        assert_eq!(check("png", &p).status, Status::Fine);
    }

    #[test]
    fn pdf_riff_bmp_sqlite() {
        assert_eq!(check("pdf", b"%PDF-1.7\n1 0 obj\nendobj\nstartxref\n9\n%%EOF\n").status, Status::Fine);
        assert_eq!(check("pdf", b"%PDF-1.7\n1 0 obj\nendobj\n").status, Status::Partial);
        assert_eq!(check("pdf", b"plain words").status, Status::Broken);

        let mut wav = b"RIFF".to_vec();
        wav.extend(36u32.to_le_bytes());
        wav.extend(b"WAVE");
        wav.extend([0u8; 32]);
        assert_eq!(check("wav", &wav).status, Status::Fine);
        let r = check("wav", &wav[..22]);
        assert_eq!((r.status, r.percent), (Status::Partial, Some(50)));

        let mut b = b"BM".to_vec();
        b.extend(1000u32.to_le_bytes());
        b.extend([0u8; 12]);
        b.extend(10u32.to_le_bytes());
        b.extend(20u32.to_le_bytes());
        b.extend([0u8; 100]);
        let r = check("bmp", &b);
        assert_eq!((r.status, r.dims), (Status::Partial, Some((10, 20))));

        let mut db = b"SQLite format 3\0".to_vec();
        db.extend(4096u16.to_be_bytes());
        db.extend([0u8; 10]);
        db.extend(2u32.to_be_bytes());
        db.resize(8192, 0);
        assert_eq!(check("sqlite", &db).status, Status::Fine);
        assert_eq!(check("sqlite", &db[..5000]).status, Status::Partial);
    }

    #[test]
    fn unknown_kinds_and_empty_files() {
        assert_eq!(check("mkv", b"anything").status, Status::Unchecked);
        assert_eq!(check("jpg", b"").status, Status::Broken);
    }
}
