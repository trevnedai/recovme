// RecovMe — Copyright © 2026 Dhan Denvert Asuncion
// SPDX-License-Identifier: GPL-3.0-or-later (with additional terms: see NOTICE.md)
//! The name the Deep Scan engine needs for a drive.
//!
//! PhotoRec for Windows is a Cygwin program. A drive given on its command line
//! is opened by Cygwin, which knows drives as /dev/sdb (the second disk) and
//! /dev/sdb1 (its first partition), not as \\.\E: or \\.\PhysicalDrive1.
//! Windows itself is asked which disk and partition the drive is, right before
//! the engine starts. Without an answer there is no name: it is never guessed,
//! because another name would be another drive.

/// Cygwin's name for a partition of a disk, or for the whole disk (partition 0).
#[cfg_attr(not(windows), allow(dead_code))]
fn cygwin_name(disk: u32, partition: u32) -> Option<String> {
    // Cygwin knows 128 disks (sda to sddx) with up to 63 partitions.
    if disk > 127 || partition > 63 {
        return None;
    }
    let letter = |n: u32| char::from(b'a' + n as u8);
    let mut name = String::from("/dev/sd");
    if disk >= 26 {
        name.push(letter(disk / 26 - 1));
    }
    name.push(letter(disk % 26));
    if partition > 0 {
        name.push_str(&partition.to_string());
    }
    Some(name)
}

/// The name of this drive (`\\.\E:` or `\\.\PhysicalDrive1`) for the engine.
/// None when Windows can't say which one disk it is on: a volume spread over
/// several disks, a network drive, or a drive that is gone.
#[cfg(windows)]
pub fn for_engine(device: &str) -> Option<String> {
    use std::os::windows::fs::OpenOptionsExt;
    use std::os::windows::io::{AsRawHandle, RawHandle};
    #[link(name = "kernel32")]
    extern "system" {
        fn DeviceIoControl(
            device: RawHandle,
            code: u32,
            in_buf: *const core::ffi::c_void,
            in_size: u32,
            out_buf: *mut core::ffi::c_void,
            out_size: u32,
            returned: *mut u32,
            overlapped: *mut core::ffi::c_void,
        ) -> i32;
    }
    const IOCTL_STORAGE_GET_DEVICE_NUMBER: u32 = 0x002D_1080;
    const FILE_DEVICE_DISK: u32 = 7;
    // Opened only to ask, not to read (access 0).
    let drive = std::fs::OpenOptions::new().access_mode(0).open(device).ok()?;
    // STORAGE_DEVICE_NUMBER: the kind of device, the disk, the partition.
    let mut answer = [0u32; 3];
    let mut got = 0u32;
    let ok = unsafe {
        DeviceIoControl(
            drive.as_raw_handle(),
            IOCTL_STORAGE_GET_DEVICE_NUMBER,
            std::ptr::null(),
            0,
            answer.as_mut_ptr().cast(),
            std::mem::size_of_val(&answer) as u32,
            &mut got,
            std::ptr::null_mut(),
        )
    };
    let [kind, disk, partition] = answer;
    if ok == 0 || got as usize != std::mem::size_of_val(&answer) || kind != FILE_DEVICE_DISK {
        return None;
    }
    cygwin_name(disk, partition)
}

/// macOS and Linux: the engine takes the drive's own name.
#[cfg(not(windows))]
pub fn for_engine(device: &str) -> Option<String> {
    Some(device.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disks_get_cygwin_letters() {
        let disk = |n| cygwin_name(n, 0).unwrap();
        assert_eq!(disk(0), "/dev/sda");
        assert_eq!(disk(1), "/dev/sdb");
        assert_eq!(disk(25), "/dev/sdz");
        assert_eq!(disk(26), "/dev/sdaa");
        assert_eq!(disk(51), "/dev/sdaz");
        assert_eq!(disk(52), "/dev/sdba");
        assert_eq!(disk(127), "/dev/sddx");
        assert_eq!(cygwin_name(128, 0), None);
    }

    #[test]
    fn partitions_keep_their_number() {
        assert_eq!(cygwin_name(0, 1).unwrap(), "/dev/sda1");
        assert_eq!(cygwin_name(2, 12).unwrap(), "/dev/sdc12");
        assert_eq!(cygwin_name(26, 3).unwrap(), "/dev/sdaa3");
        // Windows says -1 when there is no partition number.
        assert_eq!(cygwin_name(1, u32::MAX), None);
        assert_eq!(cygwin_name(u32::MAX, 1), None);
    }

    #[cfg(windows)]
    #[test]
    fn windows_says_where_its_own_drive_is() {
        let windows = std::env::var("SystemDrive").unwrap();
        let name = for_engine(&format!(r"\\.\{windows}")).unwrap();
        assert!(name.starts_with("/dev/sd") && name.ends_with(|c: char| c.is_ascii_digit()), "{name}");
        // The whole disk has the same letter and no number.
        let letters = name.trim_start_matches("/dev/sd").trim_end_matches(|c: char| c.is_ascii_digit());
        if letters.len() == 1 {
            let disk = letters.as_bytes()[0] - b'a';
            assert_eq!(for_engine(&format!(r"\\.\PhysicalDrive{disk}")).unwrap(), format!("/dev/sd{letters}"));
        }
        assert_eq!(for_engine(r"\\.\PhysicalDrive120"), None);
    }
}
