//! Refuse raw MTD writes while a mounted filesystem or attached UBI owns it.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum GuardError {
    Busy,
    Io,
}

pub(super) fn check(number: u32, name: &str) -> Result<(), GuardError> {
    check_at("", number, name)
}

extern crate alloc;
use crate::nostd::SmallFd;
use alloc::vec::Vec;
use core::ffi::CStr;

const MOUNTINFO_LIMIT: usize = 64 * 1024;
type Dev = (u32, u32);

fn path(root: &str, suffix: &str) -> Result<heapless::String<512>, GuardError> {
    heapless::format!(512; "{root}{suffix}").map_err(|_| GuardError::Io)
}

fn errno() -> libc::c_int {
    unsafe { *libc::__errno_location() }
}

fn read_bounded(path: &str, limit: usize) -> Result<Vec<u8>, GuardError> {
    let fd = match SmallFd::open_with_flags(path, libc::O_RDONLY | libc::O_CLOEXEC) {
        Ok(fd) => fd,
        Err(_) => return Err(GuardError::Io),
    };
    // Read one extra byte to distinguish an exact-size file from truncation.
    let mut bytes = Vec::new();
    bytes
        .try_reserve_exact(limit + 1)
        .map_err(|_| GuardError::Io)?;
    bytes.resize(limit + 1, 0);
    let mut used = 0;
    loop {
        match fd.read(&mut bytes[used..]) {
            Ok(0) => break,
            Ok(n) => {
                used += n;
                if used > limit {
                    return Err(GuardError::Io);
                }
            }
            Err(_) if errno() == libc::EINTR => continue,
            Err(_) => return Err(GuardError::Io),
        }
    }
    bytes.truncate(used);
    Ok(bytes)
}

fn text(bytes: &[u8]) -> Result<&str, GuardError> {
    core::str::from_utf8(bytes).map_err(|_| GuardError::Io)
}
fn number(value: &str) -> Result<u32, GuardError> {
    if value.is_empty() || !value.bytes().all(|b| b.is_ascii_digit()) {
        return Err(GuardError::Io);
    }
    value.parse().map_err(|_| GuardError::Io)
}
fn dev(value: &str) -> Result<Dev, GuardError> {
    let (major, minor) = value.split_once(':').ok_or(GuardError::Io)?;
    Ok((number(major)?, number(minor)?))
}

fn check_at(root: &str, selected: u32, name: &str) -> Result<(), GuardError> {
    let mut devices = heapless::Vec::<Dev, 3>::new();
    for alias in ["mtdblock", "mtdblock_bbt_ro", "mtdfitro"] {
        let suffix = heapless::format!(128; "/sys/class/block/{alias}{selected}")
            .map_err(|_| GuardError::Io)?;
        // A driver may not expose this alias. Once present, its dev attribute
        // is required; disappearing/malformed attributes fail closed.
        match SmallFd::open_with_flags(
            &path(root, &suffix)?,
            libc::O_RDONLY | libc::O_DIRECTORY | libc::O_CLOEXEC,
        ) {
            Ok(_) => {}
            Err(_) if errno() == libc::ENOENT => continue,
            Err(_) => return Err(GuardError::Io),
        }
        let attribute = heapless::format!(160; "{suffix}/dev").map_err(|_| GuardError::Io)?;
        let bytes = read_bounded(&path(root, &attribute)?, 64)?;
        devices
            .push(dev(text(&bytes)?.trim())?)
            .map_err(|_| GuardError::Io)?;
    }
    let bytes = read_bounded(&path(root, "/proc/self/mountinfo")?, MOUNTINFO_LIMIT)?;
    let mounts = text(&bytes)?;
    // A running process must have at least its root mount. An empty read cannot
    // establish that a raw target is unused.
    if mounts.trim().is_empty() {
        return Err(GuardError::Io);
    }
    for line in mounts.lines() {
        let (left, right) = line.split_once(" - ").ok_or(GuardError::Io)?;
        let mut fields = left.split_ascii_whitespace();
        number(fields.next().ok_or(GuardError::Io)?)?; // mount ID
        number(fields.next().ok_or(GuardError::Io)?)?; // parent ID
        let mounted = dev(fields.next().ok_or(GuardError::Io)?)?;
        for _ in 0..3 {
            fields.next().ok_or(GuardError::Io)?;
        } // root, mountpoint, options
        let mut fields = right.split_ascii_whitespace();
        fields.next().ok_or(GuardError::Io)?; // filesystem
        let source = unescape(fields.next().ok_or(GuardError::Io)?)?;
        fields.next().ok_or(GuardError::Io)?; // superblock options
        if devices.contains(&mounted) || direct_source(&source, selected, name)? {
            return Err(GuardError::Busy);
        }
    }
    check_ubi(root, selected)?;
    Ok(())
}

// mountinfo encodes spaces, tabs, newlines and backslashes as octal escapes.
fn unescape(value: &str) -> Result<heapless::String<512>, GuardError> {
    let mut decoded = heapless::Vec::<u8, 512>::new();
    let bytes = value.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let byte = if bytes[i] == b'\\' {
            let digits = bytes.get(i + 1..i + 4).ok_or(GuardError::Io)?;
            if !digits.iter().all(|b| (b'0'..=b'7').contains(b)) {
                return Err(GuardError::Io);
            }
            let octal = (digits[0] - b'0') as u16 * 64
                + (digits[1] - b'0') as u16 * 8
                + (digits[2] - b'0') as u16;
            if octal > 255 {
                return Err(GuardError::Io);
            }
            i += 4;
            octal as u8
        } else {
            let byte = bytes[i];
            i += 1;
            byte
        };
        decoded.push(byte).map_err(|_| GuardError::Io)?;
    }
    heapless::String::try_from(text(&decoded)?).map_err(|_| GuardError::Io)
}

fn direct_source(source: &str, selected: u32, name: &str) -> Result<bool, GuardError> {
    if source.strip_prefix("mtd:") == Some(name) {
        return Ok(true);
    }
    for alias in ["mtd", "mtdblock", "mtdblock_bbt_ro", "mtdfitro"] {
        let target = heapless::format!(64; "{alias}{selected}").map_err(|_| GuardError::Io)?;
        if source == target.as_str() || source.strip_prefix("/dev/") == Some(target.as_str()) {
            return Ok(true);
        }
    }
    Ok(false)
}

struct Dir(*mut libc::DIR);
impl Drop for Dir {
    fn drop(&mut self) {
        unsafe {
            libc::closedir(self.0);
        }
    }
}

fn check_ubi(root: &str, selected: u32) -> Result<(), GuardError> {
    let directory = path(root, "/sys/class/ubi")?;
    let mut cpath = heapless::CString::<512>::new();
    cpath
        .extend_from_bytes(directory.as_bytes())
        .map_err(|_| GuardError::Io)?;
    let dir = unsafe { libc::opendir(cpath.as_ptr()) };
    if dir.is_null() {
        return if errno() == libc::ENOENT {
            Ok(())
        } else {
            Err(GuardError::Io)
        };
    }
    let dir = Dir(dir);
    loop {
        unsafe {
            *libc::__errno_location() = 0;
        }
        let entry = unsafe { libc::readdir(dir.0) };
        if entry.is_null() {
            return if errno() == 0 {
                Ok(())
            } else {
                Err(GuardError::Io)
            };
        }
        let name = unsafe { CStr::from_ptr((*entry).d_name.as_ptr()) }
            .to_str()
            .map_err(|_| GuardError::Io)?;
        // ubiN_M entries describe volumes, not attached devices.
        let Some(index) = name.strip_prefix("ubi") else {
            continue;
        };
        if index.is_empty() || !index.bytes().all(|b| b.is_ascii_digit()) {
            continue;
        }
        let suffix =
            heapless::format!(128; "/sys/class/ubi/{name}/mtd_num").map_err(|_| GuardError::Io)?;
        let bytes = read_bounded(&path(root, &suffix)?, 64)?;
        if number(text(&bytes)?.trim())? == selected {
            return Err(GuardError::Busy);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        fs,
        path::PathBuf,
        sync::atomic::{AtomicU32, Ordering},
    };
    static NEXT: AtomicU32 = AtomicU32::new(0);
    struct Fixture(PathBuf);
    impl Fixture {
        fn new() -> Self {
            let base = std::env::temp_dir().join(std::format!(
                "otalib-mtd-guard-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir_all(base.join("proc/self")).unwrap();
            fs::write(
                base.join("proc/self/mountinfo"),
                "1 0 0:1 / / rw - rootfs rootfs rw\n",
            )
            .unwrap();
            Self(base)
        }
        fn put(&self, path: &str, value: &str) {
            let path = self.0.join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, value).unwrap();
        }
        fn mount(&self, dev: &str, source: &str) {
            self.put(
                "proc/self/mountinfo",
                &std::format!("1 0 {dev} / / rw - erofs {source} rw\n"),
            );
        }
        fn check(&self) -> Result<(), GuardError> {
            check_at(self.0.to_str().unwrap(), 3, "rootfs")
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn dev_t_blocks_root_alias_for_each_kernel_block_driver() {
        for alias in ["mtdblock3", "mtdblock_bbt_ro3", "mtdfitro3"] {
            let f = Fixture::new();
            f.put(&std::format!("sys/class/block/{alias}/dev"), "31:3\n");
            f.mount("31:3", "/dev/root");
            assert_eq!(f.check(), Err(GuardError::Busy));
        }
    }
    #[test]
    fn direct_mtd_sources_are_busy_without_block_alias_sysfs() {
        for source in [
            "/dev/mtdblock3",
            "/dev/mtdblock_bbt_ro3",
            "/dev/mtdfitro3",
            "/dev/mtd3",
            "mtd3",
            "mtd:rootfs",
        ] {
            let f = Fixture::new();
            f.mount("0:42", source);
            assert_eq!(f.check(), Err(GuardError::Busy));
        }
        let f = Fixture::new();
        f.mount("0:42", "mtd:root\\040fs");
        assert_eq!(
            check_at(f.0.to_str().unwrap(), 3, "root fs"),
            Err(GuardError::Busy)
        );
    }
    #[test]
    fn unrelated_mounts_and_absent_optional_aliases_are_allowed() {
        let f = Fixture::new();
        f.mount("31:4", "/dev/mtdblock4");
        f.put("sys/class/block/mtdblock3/dev", "31:3\n");
        assert_eq!(f.check(), Ok(()));
        f.mount("0:42", "mtd:rootfs-other");
        assert_eq!(f.check(), Ok(()));
    }
    #[test]
    fn attached_ubi_is_busy_even_without_a_mount() {
        let f = Fixture::new();
        f.put("sys/class/ubi/ubi1/mtd_num", "3\n");
        assert_eq!(f.check(), Err(GuardError::Busy));
        f.put("sys/class/ubi/ubi1/mtd_num", "4\n");
        f.put("sys/class/ubi/ubi1_0/mtd_num", "3\n");
        assert_eq!(f.check(), Ok(()));
    }
    #[test]
    fn missing_mountinfo_and_malformed_or_unreadable_metadata_fail_closed() {
        let f = Fixture::new();
        fs::remove_file(f.0.join("proc/self/mountinfo")).unwrap();
        assert_eq!(f.check(), Err(GuardError::Io));
        f.put("proc/self/mountinfo", "malformed\n");
        assert_eq!(f.check(), Err(GuardError::Io));
        f.mount("0:1", "rootfs");
        f.put("sys/class/block/mtdblock3/dev", "bad\n");
        assert_eq!(f.check(), Err(GuardError::Io));
        fs::remove_file(f.0.join("sys/class/block/mtdblock3/dev")).unwrap();
        assert_eq!(f.check(), Err(GuardError::Io));
        fs::remove_dir(f.0.join("sys/class/block/mtdblock3")).unwrap();
        f.put("sys/class/ubi/ubi0/mtd_num", "not a number\n");
        assert_eq!(f.check(), Err(GuardError::Io));
        fs::remove_file(f.0.join("sys/class/ubi/ubi0/mtd_num")).unwrap();
        assert_eq!(f.check(), Err(GuardError::Io));
    }
    #[test]
    fn directory_in_place_of_metadata_is_an_io_failure() {
        let f = Fixture::new();
        fs::create_dir_all(f.0.join("sys/class/block/mtdblock3/dev")).unwrap();
        assert_eq!(f.check(), Err(GuardError::Io));
        fs::remove_dir_all(f.0.join("sys/class/block")).unwrap();
        f.put("sys/class/ubi", "not a directory");
        assert_eq!(f.check(), Err(GuardError::Io));
    }

    #[test]
    fn oversized_mountinfo_fails_closed() {
        let f = Fixture::new();
        f.put("proc/self/mountinfo", &"x".repeat(65537));
        assert_eq!(f.check(), Err(GuardError::Io));
    }
}
