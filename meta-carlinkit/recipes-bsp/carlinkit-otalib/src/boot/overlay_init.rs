//! Early root setup, in PID1 without executing an init script.
//!
//! Mount failures remain nonfatal, including pivot_root on initramfs recovery.
//! In particular we must not move proc/sys unless pivot_root succeeded, nor
//! chdir/chroot: callers retain the same cwd semantics as the former helper.
use crate::{
    SystemUtil, dmesg,
    nostd::{FdGuard, SmallFd},
};
use core::{ffi::CStr, ptr, time::Duration};

type Result = core::result::Result<(), &'static str>;

#[derive(Clone, Copy, Debug, PartialEq)]
struct Mount {
    source: Option<&'static CStr>,
    target: &'static CStr,
    fs: Option<&'static CStr>,
    flags: libc::c_ulong,
    data: Option<&'static CStr>,
}

impl Mount {
    const fn new(
        source: &'static CStr,
        target: &'static CStr,
        fs: &'static CStr,
        flags: libc::c_ulong,
        data: Option<&'static CStr>,
    ) -> Self {
        Self {
            source: Some(source),
            target,
            fs: Some(fs),
            flags,
            data,
        }
    }
    const fn special(
        source: Option<&'static CStr>,
        target: &'static CStr,
        flags: libc::c_ulong,
        data: Option<&'static CStr>,
    ) -> Self {
        Self {
            source,
            target,
            fs: None,
            flags,
            data,
        }
    }
}

trait RootSetup {
    fn mkdir(&mut self, path: &'static CStr, mode: libc::mode_t);
    fn mount(&mut self, mount: Mount) -> bool;
    fn pivot(&mut self) -> bool;
    fn copy_etc(&mut self, restore: bool);
}

fn tmpfs(
    ops: &mut impl RootSetup,
    target: &'static CStr,
    data: &'static CStr,
    mode: libc::mode_t,
) -> bool {
    ops.mkdir(target, mode);
    ops.mount(Mount::new(
        c"tmpfs",
        target,
        c"tmpfs",
        libc::MS_NOSUID | libc::MS_NODEV,
        Some(data),
    ))
}

// This sequence is deliberately shared with host tests: a failed operation
// must not short-circuit the remaining mounts needed by recovery daemons.
fn setup_root(ops: &mut impl RootSetup, no_overlay: bool) {
    ops.mkdir(c"/run", 0o755);
    ops.mount(Mount::new(c"tmpfs", c"/run", c"tmpfs", 0, None));
    ops.mkdir(c"/run/newroot", 0o755);
    if no_overlay {
        dmesg!("[c2a-overlay-init] c2a_no_ovl: disabling overlayfs");
        ops.mkdir(c"/run/etc-copy", 0o755);
        ops.copy_etc(false);
        ops.mount(Mount::special(
            Some(c"/"),
            c"/run/newroot",
            libc::MS_BIND,
            None,
        ));
    } else {
        ops.mkdir(c"/run/upper", 0o755);
        ops.mkdir(c"/run/work", 0o755);
        ops.mount(Mount::new(
            c"overlay",
            c"/run/newroot",
            c"overlay",
            0,
            Some(c"lowerdir=/,upperdir=/run/upper,workdir=/run/work"),
        ));
    }
    ops.mkdir(c"/run/newroot/old_root", 0o755);
    dmesg!("[c2a-overlay-init] Performing pivot_root");
    if ops.pivot() {
        ops.mount(Mount::special(
            Some(c"/old_root/sys"),
            c"/sys",
            libc::MS_MOVE,
            None,
        ));
        ops.mount(Mount::special(
            Some(c"/old_root/proc"),
            c"/proc",
            libc::MS_MOVE,
            None,
        ));
    }
    if no_overlay {
        if tmpfs(ops, c"/etc", c"mode=0755,size=2M", 0o755) {
            ops.copy_etc(true);
        }
        tmpfs(ops, c"/var/lib", c"mode=0755,size=4M", 0o755);
        tmpfs(ops, c"/var/cache", c"mode=0755,size=2M", 0o755);
        tmpfs(ops, c"/var/volatile", c"mode=0755,size=8M", 0o755);
    }
    ops.mount(Mount::new(
        c"devtmpfs",
        c"/dev",
        c"devtmpfs",
        libc::MS_NOSUID,
        Some(c"mode=0755"),
    ));
    ops.mkdir(c"/dev/pts", 0o755);
    ops.mount(Mount::new(
        c"devpts",
        c"/dev/pts",
        c"devpts",
        0,
        Some(c"gid=5,mode=620"),
    ));
    tmpfs(ops, c"/var/volatile/lib", c"mode=0755", 0o755);
    tmpfs(ops, c"/var/volatile/log", c"mode=0755,size=4M", 0o755);
    tmpfs(ops, c"/var/volatile/tmp", c"mode=1777", 0o1777);
}

fn has_no_overlay(cmdline: &[u8]) -> bool {
    cmdline
        .split(|b| matches!(b, b' ' | b'\t' | b'\r' | b'\n'))
        .any(|token| token == b"c2a_no_ovl")
}

struct LinuxRoot;

impl RootSetup for LinuxRoot {
    fn mkdir(&mut self, path: &'static CStr, mode: libc::mode_t) {
        report("mkdir", mkdir_p(path, mode));
    }
    fn mount(&mut self, mount: Mount) -> bool {
        let result = unsafe {
            libc::mount(
                mount.source.map_or(ptr::null(), CStr::as_ptr),
                mount.target.as_ptr(),
                mount.fs.map_or(ptr::null(), CStr::as_ptr),
                mount.flags,
                mount.data.map_or(ptr::null(), |s| s.as_ptr().cast()),
            )
        };
        if result != 0 {
            dmesg!(
                "[c2a-overlay-init] mount {:?} failed: errno={}",
                mount.target,
                errno()
            );
        }
        result == 0
    }
    fn pivot(&mut self) -> bool {
        let result = unsafe {
            libc::syscall(
                libc::SYS_pivot_root,
                c"/run/newroot".as_ptr(),
                c"/run/newroot/old_root".as_ptr(),
            )
        };
        if result != 0 {
            dmesg!("[c2a-overlay-init] pivot_root failed: errno={}", errno());
        }
        result == 0
    }
    fn copy_etc(&mut self, restore: bool) {
        let (source, target) = if restore {
            ("/run/etc-copy/.", "/etc")
        } else {
            ("/etc/.", "/run/etc-copy")
        };
        let status = if copy_dir_contents(source, target).is_ok() {
            0
        } else {
            -1
        };
        if restore {
            dmesg!("[c2a-overlay-init] c2a_no_ovl: /etc restore status={status}");
        } else {
            dmesg!("[c2a-overlay-init] c2a_no_ovl: pre-pivot /etc copy status={status}");
        }
    }
}

fn errno() -> libc::c_int {
    unsafe { *libc::__errno_location() }
}
fn report(operation: &str, result: Result) {
    if let Err(error) = result {
        dmesg!(
            "[c2a-overlay-init] {operation}: {error} (errno={})",
            errno()
        );
    }
}

fn mkdir_p(path: &CStr, mode: libc::mode_t) -> Result {
    let bytes = path.to_bytes();
    let mut name = [0u8; 4096];
    if bytes.is_empty() || bytes.len() >= name.len() {
        return Err("invalid directory path");
    }
    name[..bytes.len()].copy_from_slice(bytes);
    let length = if bytes.last() == Some(&b'/') {
        bytes.len() - 1
    } else {
        bytes.len()
    };
    name[length] = 0;
    for i in 1..=length {
        if i == length || name[i] == b'/' {
            let saved = name[i];
            name[i] = 0;
            let ret = unsafe { libc::mkdir(name.as_ptr().cast(), mode) };
            name[i] = saved;
            if ret != 0 && errno() != libc::EEXIST {
                return Err("mkdir failed");
            }
        }
    }
    Ok(())
}

pub(super) fn init() {
    dmesg!("[c2a-overlay-init] Starting (fast)!");
    if let Ok(fd) = SmallFd::open_readonly("/etc/hostname") {
        let mut buf = [0u8; 255];
        if let Ok(n) = fd.read(&mut buf) {
            if n > 0 {
                let len = buf[..n]
                    .iter()
                    .position(|b| *b == b'\n' || *b == 0)
                    .unwrap_or(n);
                if unsafe { libc::sethostname(buf.as_ptr().cast(), len) } != 0 {
                    dmesg!("[c2a-overlay-init] sethostname failed: errno={}", errno());
                }
            }
        }
    }
    let mut ops = LinuxRoot;
    ops.mount(Mount::special(None, c"/", libc::MS_REMOUNT, Some(c"rw")));
    ops.mount(Mount::new(c"proc", c"/proc", c"proc", 0, None));
    ops.mount(Mount::new(c"sysfs", c"/sys", c"sysfs", 0, None));
    ops.mount(Mount::new(
        c"configfs",
        c"/sys/kernel/config",
        c"configfs",
        0,
        None,
    ));
    report(
        "alignment",
        SmallFd::open_writeonly("/proc/cpu/alignment").and_then(|fd| fd.write_all(b"3\n")),
    );
    let mut cmdline = [0u8; 4095];
    let no_overlay = SmallFd::open_readonly("/proc/cmdline")
        .and_then(|fd| fd.read(&mut cmdline))
        .map(|n| has_no_overlay(&cmdline[..n]))
        .unwrap_or(false);
    setup_root(&mut ops, no_overlay);
    dump_dmesg();
    for _ in 0..200 {
        if ["/dev/ptmx", "/dev/null", "/dev/tty"]
            .iter()
            .all(|path| SystemUtil::path_exists(path).unwrap_or(false))
        {
            break;
        }
        SystemUtil::sleep(Duration::from_millis(10));
    }
    dmesg!("[c2a-overlay-init] Finished mounting C2A overlays (fast)!");
}

fn dump_dmesg() {
    // Keep the 128 KiB buffer off PID1's stack.
    let mut buf = alloc::vec::Vec::new();
    if buf.try_reserve_exact(131072).is_err() {
        report("reading kernel log", Err("cannot allocate log buffer"));
        return;
    }
    buf.resize(131072, 0u8);
    let n = unsafe { libc::syscall(libc::SYS_syslog, 3, buf.as_mut_ptr(), buf.len()) };
    if n < 0 {
        report("reading kernel log", Err("syslog failed"));
        return;
    }
    // Preserve open(0644) / umask semantics rather than SmallFd's generic 0700.
    let fd = unsafe {
        SmallFd::from_raw_fd(libc::open(
            c"/var/log/dmesg".as_ptr(),
            libc::O_WRONLY | libc::O_CREAT | libc::O_TRUNC | libc::O_CLOEXEC,
            0o644,
        ))
    };
    report(
        "saving kernel log",
        fd.and_then(|fd| fd.write_all(&buf[..n as usize])),
    );
}

extern crate alloc;

fn copy_dir_contents(source: &str, target: &str) -> Result {
    let src =
        SmallFd::open_with_flags(source, libc::O_RDONLY | libc::O_DIRECTORY | libc::O_CLOEXEC)?;
    let dst =
        SmallFd::open_with_flags(target, libc::O_RDONLY | libc::O_DIRECTORY | libc::O_CLOEXEC)?;
    copy_directory(src, &dst)
}

struct Dir(*mut libc::DIR);
impl Drop for Dir {
    fn drop(&mut self) {
        unsafe {
            libc::closedir(self.0);
        }
    }
}

fn copy_directory(src: SmallFd, dst: &SmallFd) -> Result {
    // fdopendir owns its descriptor. Duplicate it so SmallFd remains its sole owner.
    let fd = unsafe { libc::fcntl(src.raw_fd(), libc::F_DUPFD_CLOEXEC, 0) };
    if fd < 0 {
        return Err("dup directory failed");
    }
    let dir = unsafe { libc::fdopendir(fd) };
    if dir.is_null() {
        drop(FdGuard::new(fd));
        return Err("fdopendir failed");
    }
    let dir = Dir(dir);
    let mut result = Ok(());
    loop {
        unsafe {
            *libc::__errno_location() = 0;
        }
        let entry = unsafe { libc::readdir(dir.0) };
        if entry.is_null() {
            if errno() != 0 {
                result = Err("readdir failed");
            }
            break;
        }
        let name = unsafe { CStr::from_ptr((*entry).d_name.as_ptr()) };
        if name == c"." || name == c".." {
            continue;
        }
        let mut st: libc::stat = unsafe { core::mem::zeroed() };
        if unsafe {
            libc::fstatat(
                src.raw_fd(),
                name.as_ptr(),
                &mut st,
                libc::AT_SYMLINK_NOFOLLOW,
            )
        } != 0
        {
            result = Err("stat copy source failed");
            continue;
        }
        if let Err(err) = copy_node(&src, dst, name, &st) {
            result = Err(err);
        }
    }
    result
}

fn metadata(dst: &SmallFd, name: &CStr, st: &libc::stat, symlink: bool) -> Result {
    if !symlink
        && unsafe { libc::fchmodat(dst.raw_fd(), name.as_ptr(), st.st_mode & 0o7777, 0) } != 0
        && errno() != libc::EOPNOTSUPP
    {
        return Err("chmod copy failed");
    }
    if unsafe {
        libc::fchownat(
            dst.raw_fd(),
            name.as_ptr(),
            st.st_uid,
            st.st_gid,
            if symlink {
                libc::AT_SYMLINK_NOFOLLOW
            } else {
                0
            },
        )
    } != 0
        && errno() != libc::EPERM
    {
        return Err("chown copy failed");
    }
    Ok(())
}

fn open_at(
    dir: &SmallFd,
    name: &CStr,
    flags: libc::c_int,
    mode: libc::mode_t,
) -> core::result::Result<SmallFd, &'static str> {
    unsafe {
        SmallFd::from_raw_fd(libc::openat(
            dir.raw_fd(),
            name.as_ptr(),
            flags | libc::O_CLOEXEC,
            mode,
        ))
    }
}

fn copy_node(src: &SmallFd, dst: &SmallFd, name: &CStr, st: &libc::stat) -> Result {
    match st.st_mode & libc::S_IFMT {
        libc::S_IFREG => {
            let input = open_at(src, name, libc::O_RDONLY | libc::O_NOFOLLOW, 0)?;
            let output = open_at(
                dst,
                name,
                libc::O_WRONLY | libc::O_CREAT | libc::O_TRUNC,
                st.st_mode & 0o7777,
            )?;
            let mut result = Ok(());
            let mut buf = [0u8; 16384];
            loop {
                let n = match input.read(&mut buf) {
                    Ok(0) => break,
                    Ok(n) => n,
                    Err(_) if errno() == libc::EINTR => continue,
                    Err(err) => {
                        result = Err(err);
                        break;
                    }
                };
                if let Err(err) = output.write_all(&buf[..n]) {
                    result = Err(err);
                    break;
                }
            }
            if unsafe { libc::fchmod(output.raw_fd(), st.st_mode & 0o7777) } != 0 {
                result = Err("chmod file failed");
            }
            if unsafe { libc::fchown(output.raw_fd(), st.st_uid, st.st_gid) } != 0
                && errno() != libc::EPERM
            {
                result = Err("chown file failed");
            }
            result
        }
        libc::S_IFDIR => {
            if unsafe { libc::mkdirat(dst.raw_fd(), name.as_ptr(), st.st_mode & 0o7777) } != 0
                && errno() != libc::EEXIST
            {
                return Err("mkdir copy failed");
            }
            let input = open_at(src, name, libc::O_RDONLY | libc::O_DIRECTORY, 0)?;
            let output = open_at(dst, name, libc::O_RDONLY | libc::O_DIRECTORY, 0)?;
            let result = copy_directory(input, &output);
            let meta = metadata(dst, name, st, false);
            result.and(meta)
        }
        libc::S_IFLNK => {
            let mut target = [0u8; 4096];
            let n = unsafe {
                libc::readlinkat(
                    src.raw_fd(),
                    name.as_ptr(),
                    target.as_mut_ptr().cast(),
                    target.len() - 1,
                )
            };
            if n < 0 {
                return Err("readlink copy failed");
            }
            if unsafe { libc::symlinkat(target.as_ptr().cast(), dst.raw_fd(), name.as_ptr()) } != 0
            {
                return Err("symlink copy failed");
            }
            metadata(dst, name, st, true)
        }
        libc::S_IFIFO => {
            if unsafe { libc::mkfifoat(dst.raw_fd(), name.as_ptr(), st.st_mode & 0o7777) } != 0 {
                return Err("fifo copy failed");
            }
            metadata(dst, name, st, false)
        }
        _ => Ok(()), // Device nodes and sockets were also skipped by the helper.
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::vec::Vec;

    #[derive(Debug, PartialEq)]
    enum Event {
        Mount(Mount),
        Pivot,
        Copy(bool),
    }
    struct RecordingRoot {
        events: Vec<Event>,
        pivot_ok: bool,
        fail_etc: bool,
        fail_all: bool,
    }
    impl RootSetup for RecordingRoot {
        fn mkdir(&mut self, _: &'static CStr, _: libc::mode_t) {}
        fn mount(&mut self, m: Mount) -> bool {
            self.events.push(Event::Mount(m));
            !self.fail_all && !(self.fail_etc && m.target == c"/etc")
        }
        fn pivot(&mut self) -> bool {
            self.events.push(Event::Pivot);
            self.pivot_ok
        }
        fn copy_etc(&mut self, restore: bool) {
            self.events.push(Event::Copy(restore));
        }
    }
    fn recording(pivot_ok: bool, fail_etc: bool) -> RecordingRoot {
        RecordingRoot {
            events: Vec::new(),
            pivot_ok,
            fail_etc,
            fail_all: false,
        }
    }
    #[test]
    fn no_overlay_requires_exact_kernel_flag() {
        for value in [b"c2a_no_ovl".as_slice(), b"rw\tc2a_no_ovl\nquiet"] {
            assert!(has_no_overlay(value));
        }
        for value in [
            b"".as_slice(),
            b"c2a_no_ovl=1",
            b"prefix_c2a_no_ovl",
            b"c2a_no_ovl_suffix",
        ] {
            assert!(!has_no_overlay(value));
        }
    }
    #[test]
    fn overlay_mount_and_pivot_preserve_mount_options_and_move_only_sys_proc() {
        let mut root = recording(true, false);
        setup_root(&mut root, false);
        let mounts: Vec<_> = root
            .events
            .iter()
            .filter_map(|e| {
                if let Event::Mount(m) = e {
                    Some(*m)
                } else {
                    None
                }
            })
            .collect();
        assert_eq!(
            mounts,
            [
                Mount::new(c"tmpfs", c"/run", c"tmpfs", 0, None),
                Mount::new(
                    c"overlay",
                    c"/run/newroot",
                    c"overlay",
                    0,
                    Some(c"lowerdir=/,upperdir=/run/upper,workdir=/run/work")
                ),
                Mount::special(Some(c"/old_root/sys"), c"/sys", libc::MS_MOVE, None),
                Mount::special(Some(c"/old_root/proc"), c"/proc", libc::MS_MOVE, None),
                Mount::new(
                    c"devtmpfs",
                    c"/dev",
                    c"devtmpfs",
                    libc::MS_NOSUID,
                    Some(c"mode=0755")
                ),
                Mount::new(
                    c"devpts",
                    c"/dev/pts",
                    c"devpts",
                    0,
                    Some(c"gid=5,mode=620")
                ),
                Mount::new(
                    c"tmpfs",
                    c"/var/volatile/lib",
                    c"tmpfs",
                    libc::MS_NOSUID | libc::MS_NODEV,
                    Some(c"mode=0755")
                ),
                Mount::new(
                    c"tmpfs",
                    c"/var/volatile/log",
                    c"tmpfs",
                    libc::MS_NOSUID | libc::MS_NODEV,
                    Some(c"mode=0755,size=4M")
                ),
                Mount::new(
                    c"tmpfs",
                    c"/var/volatile/tmp",
                    c"tmpfs",
                    libc::MS_NOSUID | libc::MS_NODEV,
                    Some(c"mode=1777")
                ),
            ]
        );
        assert_eq!(root.events[2], Event::Pivot);
    }
    #[test]
    fn recovery_pivot_failure_still_sets_up_devices_and_writable_state() {
        let mut root = recording(false, false);
        setup_root(&mut root, true);
        assert_eq!(root.events[1], Event::Copy(false));
        assert!(matches!(
            root.events[2],
            Event::Mount(Mount {
                flags: libc::MS_BIND,
                ..
            })
        ));
        assert_eq!(root.events[3], Event::Pivot);
        assert_eq!(root.events[5], Event::Copy(true));
        let mounts: Vec<_> = root
            .events
            .iter()
            .filter_map(|e| {
                if let Event::Mount(m) = e {
                    Some(*m)
                } else {
                    None
                }
            })
            .collect();
        assert!(!mounts.iter().any(|m| m.flags == libc::MS_MOVE));
        for (target, options) in [
            (c"/etc", c"mode=0755,size=2M"),
            (c"/var/lib", c"mode=0755,size=4M"),
            (c"/var/cache", c"mode=0755,size=2M"),
            (c"/var/volatile", c"mode=0755,size=8M"),
        ] {
            assert!(mounts.contains(&Mount::new(
                c"tmpfs",
                target,
                c"tmpfs",
                libc::MS_NOSUID | libc::MS_NODEV,
                Some(options)
            )));
        }
        assert!(mounts.iter().any(|m| m.target == c"/dev/pts"));
    }
    #[test]
    fn mount_failures_do_not_prevent_recovery_pivot_attempt_and_remaining_mounts() {
        let mut root = recording(false, false);
        root.fail_all = true;
        setup_root(&mut root, false);
        assert!(root.events.contains(&Event::Pivot));
        assert!(
            root.events
                .iter()
                .any(|e| matches!(e, Event::Mount(Mount {target, ..}) if *target == c"/dev/pts"))
        );
        assert!(
            matches!(root.events.last(), Some(Event::Mount(Mount {target, ..})) if *target == c"/var/volatile/tmp")
        );
    }

    #[test]
    fn failed_etc_tmpfs_does_not_restore_into_readonly_root() {
        let mut root = recording(false, true);
        setup_root(&mut root, true);
        assert!(!root.events.contains(&Event::Copy(true)));
        assert!(root.events.iter().any(
            |e| matches!(e, Event::Mount(Mount {target, ..}) if *target == c"/var/volatile/tmp")
        ));
    }
    #[test]
    fn copy_preserves_hidden_files_modes_symlinks_fifo_and_continues_after_error() {
        use std::os::unix::{
            ffi::OsStrExt,
            fs::{FileTypeExt, PermissionsExt, symlink},
        };
        let base =
            std::env::temp_dir().join(std::format!("otalib-overlay-copy-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let src = base.join("src");
        let dst = base.join("dst");
        std::fs::create_dir_all(src.join("nested")).unwrap();
        std::fs::create_dir_all(&dst).unwrap();
        std::fs::set_permissions(src.join("nested"), std::fs::Permissions::from_mode(0o705))
            .unwrap();
        std::fs::write(src.join("nested/.hidden"), b"configuration\n").unwrap();
        std::fs::set_permissions(
            src.join("nested/.hidden"),
            std::fs::Permissions::from_mode(0o640),
        )
        .unwrap();
        symlink("nested/.hidden", src.join("link")).unwrap();
        let fifo = std::ffi::CString::new(src.join("fifo").as_os_str().as_bytes()).unwrap();
        assert_eq!(unsafe { libc::mkfifo(fifo.as_ptr(), 0o600) }, 0);
        copy_dir_contents(src.to_str().unwrap(), dst.to_str().unwrap()).unwrap();
        assert_eq!(
            std::fs::read(dst.join("nested/.hidden")).unwrap(),
            b"configuration\n"
        );
        assert_eq!(
            std::fs::metadata(dst.join("nested/.hidden"))
                .unwrap()
                .permissions()
                .mode()
                & 0o7777,
            0o640
        );
        assert_eq!(
            std::fs::metadata(dst.join("nested"))
                .unwrap()
                .permissions()
                .mode()
                & 0o7777,
            0o705
        );
        assert_eq!(
            std::fs::read_link(dst.join("link")).unwrap(),
            std::path::Path::new("nested/.hidden")
        );
        assert!(
            std::fs::symlink_metadata(dst.join("fifo"))
                .unwrap()
                .file_type()
                .is_fifo()
        );
        std::fs::write(src.join("later"), b"still copied").unwrap();
        assert!(copy_dir_contents(src.to_str().unwrap(), dst.to_str().unwrap()).is_err()); // existing symlink/fifo
        assert_eq!(std::fs::read(dst.join("later")).unwrap(), b"still copied");
        std::fs::remove_dir_all(base).unwrap();
    }
}
