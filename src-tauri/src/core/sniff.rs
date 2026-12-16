// RecovMe — Copyright © 2026 Dhan Denvert Asuncion
// SPDX-License-Identifier: GPL-3.0-or-later (with additional terms: see NOTICE.md)
//! Tells which file system a drive or disk image starts with, from its first
//! sector, and names it for the Quick Scan engine.
//!
//! Quick Scan (The Sleuth Kit) is only ever started on FAT, exFAT or NTFS, and
//! is always told which one. It is never left to guess: guessing makes it try
//! every format it knows on data that may be damaged or made up.

use std::io::Read;

/// What the first sector says the volume is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BootFs {
    Ntfs,
    Exfat,
    Fat,
    /// A BitLocker volume that is still locked (Windows shows "-FVE-FS-").
    BitLocker,
}

impl BootFs {
    /// The name `tsk_recover -f` takes, if Quick Scan can read this format.
    pub fn tsk_name(self) -> Option<&'static str> {
        match self {
            BootFs::Ntfs => Some("ntfs"),
            BootFs::Exfat => Some("exfat"),
            BootFs::Fat => Some("fat"),
            BootFs::BitLocker => None,
        }
    }
}

/// The Quick Scan format name for a file-system name the system reported
/// ("msdos", "FAT32", "exfat", "NTFS", "vfat", "ntfs3", "tuxera_ntfs"…).
/// None for every other format, and for no name at all.
pub fn tsk_name_for(filesystem: Option<&str>) -> Option<&'static str> {
    let f = filesystem?.trim().to_ascii_lowercase();
    if f.is_empty() {
        None
    } else if f.contains("exfat") {
        Some("exfat")
    } else if f.contains("ntfs") {
        Some("ntfs")
    } else if f.contains("fat") || f.contains("msdos") {
        Some("fat")
    } else {
        None
    }
}

/// Recognise the file system from the first sector (at least 512 bytes).
pub fn sniff_boot(sector: &[u8]) -> Option<BootFs> {
    if sector.len() < 512 {
        return None;
    }
    let oem = &sector[3..11];
    if oem == b"-FVE-FS-" {
        return Some(BootFs::BitLocker);
    }
    if oem == b"NTFS    " {
        return Some(BootFs::Ntfs);
    }
    if oem == b"EXFAT   " {
        return Some(BootFs::Exfat);
    }
    // FAT: the boot signature, a sane sector and cluster size, and the type label.
    if sector[510] != 0x55 || sector[511] != 0xAA {
        return None;
    }
    let bytes_per_sector = u16::from_le_bytes([sector[11], sector[12]]);
    let sectors_per_cluster = sector[13];
    let sane = matches!(bytes_per_sector, 512 | 1024 | 2048 | 4096)
        && sectors_per_cluster != 0
        && sectors_per_cluster.is_power_of_two();
    if !sane {
        return None;
    }
    if &sector[82..87] == b"FAT32" || &sector[54..57] == b"FAT" {
        return Some(BootFs::Fat);
    }
    None
}

/// Read the first sector of a drive or image, if this program is allowed to.
/// Raw devices only take whole-sector reads, so one 4096-byte read is used.
pub fn read_boot(device: &str) -> Option<Vec<u8>> {
    let mut f = std::fs::File::open(device).ok()?;
    let mut buf = vec![0u8; 4096];
    let n = f.read(&mut buf).ok()?;
    if n < 512 {
        return None;
    }
    buf.truncate(n);
    Some(buf)
}

/// The file system at the start of a drive or image, when it can be read.
pub fn sniff_device(device: &str) -> Option<BootFs> {
    sniff_boot(&read_boot(device)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sector(oem: &[u8; 8]) -> Vec<u8> {
        let mut s = vec![0u8; 512];
        s[3..11].copy_from_slice(oem);
        s[510] = 0x55;
        s[511] = 0xAA;
        s
    }

    #[test]
    fn recognises_ntfs_exfat_bitlocker() {
        assert_eq!(sniff_boot(&sector(b"NTFS    ")), Some(BootFs::Ntfs));
        assert_eq!(sniff_boot(&sector(b"EXFAT   ")), Some(BootFs::Exfat));
        assert_eq!(sniff_boot(&sector(b"-FVE-FS-")), Some(BootFs::BitLocker));
    }

    #[test]
    fn recognises_fat_only_when_sane() {
        let mut s = sector(b"MSDOS5.0");
        s[11..13].copy_from_slice(&512u16.to_le_bytes());
        s[13] = 8;
        s[82..87].copy_from_slice(b"FAT32");
        assert_eq!(sniff_boot(&s), Some(BootFs::Fat));
        let mut old = sector(b"mkfs.fat");
        old[11..13].copy_from_slice(&512u16.to_le_bytes());
        old[13] = 4;
        old[54..59].copy_from_slice(b"FAT16");
        assert_eq!(sniff_boot(&old), Some(BootFs::Fat));
        // Cluster size that is not a power of two: not a FAT boot sector.
        s[13] = 3;
        assert_eq!(sniff_boot(&s), None);
    }

    #[test]
    fn unknown_data_is_not_guessed() {
        // A partition table (MBR) has the 55AA mark but no file-system label.
        assert_eq!(sniff_boot(&sector(&[0u8; 8])), None);
        assert_eq!(sniff_boot(&[0u8; 100]), None);
        assert_eq!(sniff_boot(&vec![0xFFu8; 4096]), None);
    }

    #[test]
    fn maps_system_names() {
        assert_eq!(tsk_name_for(Some("msdos")), Some("fat"));
        assert_eq!(tsk_name_for(Some("FAT32")), Some("fat"));
        assert_eq!(tsk_name_for(Some("vfat")), Some("fat"));
        assert_eq!(tsk_name_for(Some("exFAT")), Some("exfat"));
        assert_eq!(tsk_name_for(Some("ntfs3")), Some("ntfs"));
        assert_eq!(tsk_name_for(Some("tuxera_ntfs")), Some("ntfs"));
        assert_eq!(tsk_name_for(Some("apfs")), None);
        assert_eq!(tsk_name_for(Some("hfs")), None);
        assert_eq!(tsk_name_for(Some("ext4")), None);
        assert_eq!(tsk_name_for(Some("")), None);
        assert_eq!(tsk_name_for(None), None);
    }
}
