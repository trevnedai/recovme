// RecovMe — Copyright © 2026 Dhan Denvert Asuncion
// SPDX-License-Identifier: GPL-3.0-or-later (with additional terms: see NOTICE.md)
//! The chances check: before a scan, say honestly how likely it is to find
//! anything on this drive, why, and what to try first.
//!
//! The main fact behind it is TRIM. A hard disk, a memory card or a USB stick
//! keeps a deleted file's content until something new is saved over it. An SSD
//! is told which blocks are free and wipes them by itself, so on a computer's
//! built-in SSD deleted files are usually gone within minutes, and no app can
//! bring them back. The verdict is a likelihood, never a promise.

use super::types::{Chance, Drive};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Os {
    Mac,
    Windows,
    Linux,
}

/// What the computer says about itself.
#[derive(Debug, Clone, Copy)]
pub struct Env {
    pub os: Os,
    /// Windows: TRIM is switched off for the whole PC (None when unknown).
    pub trim_off: Option<bool>,
}

impl Env {
    pub fn current() -> Env {
        let os = if cfg!(target_os = "macos") {
            Os::Mac
        } else if cfg!(windows) {
            Os::Windows
        } else {
            Os::Linux
        };
        Env { os, trim_off: if os == Os::Windows { windows_trim_off() } else { None } }
    }
}

/// Reads "DisableDeleteNotify = 1" from `fsutil behavior query DisableDeleteNotify`.
/// 1 means Windows does not send TRIM; the first line is the one for NTFS.
pub fn parse_trim_off(text: &str) -> Option<bool> {
    let at = text.find("DisableDeleteNotify")?;
    let rest = &text[at..];
    let value = rest.split('=').nth(1)?.trim_start();
    match value.chars().next()? {
        '1' => Some(true),
        '0' => Some(false),
        _ => None,
    }
}

fn windows_trim_off() -> Option<bool> {
    let out = super::util::run_capture("fsutil", &["behavior", "query", "DisableDeleteNotify"]).ok()?;
    parse_trim_off(&out)
}

fn chance(level: &str, headline: &str, reason: &str, tips: &[&str]) -> Chance {
    Chance {
        level: level.into(),
        headline: headline.into(),
        reason: reason.into(),
        tips: tips.iter().map(|t| t.to_string()).collect(),
        failing: false,
    }
}

/// The computer reports the drive itself as failing (Windows: the disk's
/// health is "Warning" or "Unhealthy"). The verdict stays what it was, with
/// the most important thing to do first.
pub fn failing(mut c: Chance) -> Chance {
    c.failing = true;
    c.tips.insert(
        0,
        "Windows reports that this drive is failing, and every read can make it worse. Safe Copy is turned on under More Options: it reads the drive once, skips damaged areas, and searches the copy instead.".into(),
    );
    c
}

/// A BitLocker drive that is still locked.
pub fn locked_bitlocker() -> Chance {
    chance(
        "locked",
        "Locked With BitLocker",
        "This drive is encrypted and still locked, so a scan would only see scrambled data.",
        &[
            "Unlock it first: open it in File Explorer and enter its password or its 48-digit recovery key, then press refresh here.",
            "Without the password or the recovery key, nothing can be recovered from it, by any app.",
        ],
    )
}

/// One disk taken out of a NAS or a RAID set.
pub fn nas_member() -> Chance {
    chance(
        "low",
        "Part of a NAS or RAID Set",
        "This disk comes from a NAS or a RAID set, where files are spread over several disks. Scanned alone, one disk gives back few whole files.",
        &[
            "If the NAS still works, put the disk back and look in the NAS's own Recycle Bin and snapshots.",
            "Deep Scan can still find smaller files, such as photos, without their names.",
        ],
    )
}

fn is_card_format(fs: Option<&str>) -> bool {
    fs.map(|f| f.to_ascii_lowercase()).is_some_and(|f| f.contains("fat") || f.contains("msdos"))
}

fn is_apple_format(fs: Option<&str>) -> bool {
    fs.map(|f| f.to_ascii_lowercase()).is_some_and(|f| f.contains("apfs") || f.contains("hfs"))
}

const NO_COPY: &str = "Don't copy anything onto this drive until you have your files back.";

/// The verdict for a drive, a volume or a disk image. None for phones and
/// phone backups, which have their own "what to expect" text.
pub fn assess(d: &Drive, env: &Env) -> Option<Chance> {
    let fs = d.filesystem.as_deref();
    Some(match d.kind.as_str() {
        "image" => chance(
            "good",
            "Good Chance",
            "A disk image is a frozen copy of a drive: scanning it is safe and can be repeated as often as you like.",
            &[],
        ),
        "removable" => chance(
            "good",
            "Good Chance",
            "Memory cards and USB sticks keep deleted files until something new is saved over them.",
            &[
                "Don't take new photos or copy anything onto it until you have your files back.",
                // On Windows, the folders left from before a format still give the
                // names (FAT and exFAT). A Mac reads them only from a disk image.
                if env.os == Os::Windows && is_card_format(fs) {
                    "After a format, RecovMe looks for the old folders and brings back the names it can. Keep “Search the whole drive” turned on."
                } else {
                    "After a format, files come back without their names. Keep “Search the whole drive” turned on."
                },
            ],
        ),
        "external" => {
            if is_apple_format(fs) {
                chance(
                    "fair",
                    "Fair Chance",
                    "On Apple-format drives, files come back by their content, without their names. If this is an SSD, it may already have wiped them.",
                    &[NO_COPY, "If you use Time Machine with this drive, look there first."],
                )
            } else if d.solid_state == Some(true) && !(env.os == Os::Mac && is_card_format(fs)) {
                chance(
                    "fair",
                    "Fair Chance",
                    "This is an SSD. Some SSDs wipe deleted files by themselves, even over USB, and many don't. A scan is the only way to know.",
                    &["Scan as soon as you can.", NO_COPY],
                )
            } else {
                chance(
                    "good",
                    "Good Chance",
                    "An external drive like this one keeps deleted files until something new is saved over them.",
                    &[NO_COPY],
                )
            }
        }
        "internal" => match (env.os, d.solid_state) {
            (Os::Mac, _) => chance(
                "verylow",
                "Very Low Chance",
                "A Mac's built-in drive is encrypted and wipes deleted files by itself (TRIM), so a scan almost never finds them.",
                &[
                    "Look in the Trash.",
                    "If you use Time Machine, open it from the menu bar: a Mac keeps hourly copies for about a day, even with the backup drive unplugged.",
                    "Check Recently Deleted in Photos and in iCloud Drive (kept 30 days).",
                ],
            ),
            (_, Some(true)) if env.trim_off == Some(true) => chance(
                "fair",
                "Fair Chance",
                "This is the computer's built-in SSD, but TRIM is switched off on this PC, so deleted files are not wiped right away.",
                &["Use this computer as little as possible until the scan is done.", "Save the recovered files to another drive."],
            ),
            (_, Some(true)) => chance(
                "low",
                "Low Chance",
                "A computer's built-in SSD wipes deleted files by itself (TRIM), usually within minutes. A scan often finds nothing.",
                &[
                    "Look in the Recycle Bin.",
                    "Right-click the folder the files were in, choose Properties, then Previous Versions.",
                    "If the folder was synced, check the Recycle Bin on onedrive.com (kept 30 days).",
                ],
            ),
            (_, Some(false)) => chance(
                if d.is_system { "fair" } else { "good" },
                if d.is_system { "Fair Chance" } else { "Good Chance" },
                if d.is_system {
                    "A hard disk keeps deleted files until something new is saved over them, but this is the drive the computer runs from, so it is written to all the time. The sooner you scan, the more comes back."
                } else {
                    "A hard disk keeps deleted files until something new is saved over them."
                },
                &["Use this computer as little as possible until the scan is done.", "Save the recovered files to another drive."],
            ),
            (_, None) => chance(
                "fair",
                "Fair Chance",
                "RecovMe can't tell whether this built-in drive is an SSD. If it is, deleted files may already be wiped.",
                &["Look in the Recycle Bin or Trash first.", "Save the recovered files to another drive."],
            ),
        },
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn drive(kind: &str, ssd: Option<bool>, fs: Option<&str>) -> Drive {
        Drive { kind: kind.into(), solid_state: ssd, filesystem: fs.map(|s| s.to_string()), ..Default::default() }
    }
    fn level(d: &Drive, os: Os, trim_off: Option<bool>) -> String {
        assess(d, &Env { os, trim_off }).map(|c| c.level).unwrap_or_default()
    }

    #[test]
    fn cards_and_hard_disks_are_good() {
        assert_eq!(level(&drive("removable", None, Some("exfat")), Os::Mac, None), "good");
        assert_eq!(level(&drive("external", Some(false), Some("ntfs")), Os::Windows, None), "good");
        assert_eq!(level(&drive("image", None, None), Os::Linux, None), "good");
    }

    #[test]
    fn names_after_a_format_are_promised_only_where_they_come_back() {
        let tip = |os, fs| {
            assess(&drive("removable", None, Some(fs)), &Env { os, trim_off: None }).unwrap().tips[1].clone()
        };
        assert!(tip(Os::Windows, "exFAT").contains("brings back the names"));
        assert!(tip(Os::Windows, "FAT32").contains("brings back the names"));
        assert!(tip(Os::Windows, "NTFS").contains("without their names"));
        assert!(tip(Os::Mac, "exfat").contains("without their names"));
    }

    #[test]
    fn built_in_ssds_are_low() {
        assert_eq!(level(&drive("internal", Some(true), Some("apfs")), Os::Mac, None), "verylow");
        assert_eq!(level(&drive("internal", Some(false), Some("hfs")), Os::Mac, None), "verylow");
        assert_eq!(level(&drive("internal", Some(true), Some("NTFS")), Os::Windows, Some(false)), "low");
        assert_eq!(level(&drive("internal", Some(true), Some("NTFS")), Os::Windows, None), "low");
        assert_eq!(level(&drive("internal", Some(true), Some("NTFS")), Os::Windows, Some(true)), "fair");
    }

    #[test]
    fn the_running_system_disk_is_only_fair() {
        let mut d = drive("internal", Some(false), Some("NTFS"));
        assert_eq!(level(&d, Os::Windows, None), "good");
        d.is_system = true;
        assert_eq!(level(&d, Os::Windows, None), "fair");
    }

    #[test]
    fn external_ssds_depend_on_format_and_system() {
        assert_eq!(level(&drive("external", Some(true), Some("ntfs")), Os::Mac, None), "fair");
        assert_eq!(level(&drive("external", Some(true), Some("exfat")), Os::Mac, None), "good");
        assert_eq!(level(&drive("external", Some(true), Some("exFAT")), Os::Windows, None), "fair");
        assert_eq!(level(&drive("external", Some(false), Some("apfs")), Os::Mac, None), "fair");
    }

    #[test]
    fn phones_have_no_verdict() {
        assert!(assess(&drive("android", None, None), &Env { os: Os::Mac, trim_off: None }).is_none());
        assert!(assess(&drive("ios-backup", None, None), &Env { os: Os::Windows, trim_off: None }).is_none());
    }

    #[test]
    fn reads_the_windows_trim_switch() {
        assert_eq!(parse_trim_off("NTFS DisableDeleteNotify = 0  (Allows TRIM operations to be sent to the storage device)\r\nReFS DisableDeleteNotify = 1"), Some(false));
        assert_eq!(parse_trim_off("DisableDeleteNotify = 1"), Some(true));
        assert_eq!(parse_trim_off("Access is denied."), None);
        assert_eq!(parse_trim_off(""), None);
    }
}
