use crate::nostd::SmallFd;

#[derive(Default)]
pub struct BootParams {
    /// Additional g_iphone and CatPlay startup delay, in seconds.
    pub boot_delay: u32,
    /// Enter USB BootROM by softbricking boot0 before a normal reboot.
    pub fel_reboot_via_softbrick: bool,
    /// MMC host module to probe asynchronously on Anyka.
    pub mmc_async_probe: Option<heapless::String<128>>,
}

#[cfg(test)]
mod tests {
    use super::BootParams;

    #[test]
    fn reads_mmc_async_probe_module_name() {
        let root =
            std::env::temp_dir().join(std::format!("catplay-mmc-probe-{}", std::process::id()));
        let node = root.join("boot-params");
        std::fs::create_dir_all(&node).unwrap();
        std::fs::write(node.join("compatible"), b"catplay,boot-params\0").unwrap();
        let path = root.to_str().unwrap();
        assert!(
            BootParams::load_from_root(path)
                .unwrap()
                .mmc_async_probe
                .is_none()
        );
        std::fs::write(node.join("mmc-async-probe"), b" ak3918-mmc\0").unwrap();
        assert_eq!(
            BootParams::load_from_root(path)
                .unwrap()
                .mmc_async_probe
                .as_deref(),
            Some("ak3918-mmc")
        );
        for invalid in [
            std::vec![],
            b"\0".to_vec(),
            b"a\0b\0".to_vec(),
            std::vec![b'x'; 130],
            std::vec![255, 0],
        ] {
            std::fs::write(node.join("mmc-async-probe"), invalid).unwrap();
            assert!(
                BootParams::load_from_root(path)
                    .unwrap()
                    .mmc_async_probe
                    .is_none()
            );
        }
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn softbrick_reboot_tag_uses_property_presence() {
        let root = std::env::temp_dir().join(std::format!(
            "catplay-boot-softbrick-{}",
            std::process::id()
        ));
        let node = root.join("boot-params");
        std::fs::create_dir_all(&node).unwrap();
        std::fs::write(node.join("compatible"), b"catplay,boot-params\0").unwrap();
        let path = root.to_str().unwrap();
        assert!(
            !BootParams::load_from_root(path)
                .unwrap()
                .fel_reboot_via_softbrick
        );
        for value in [&b""[..], &b"\0"[..], &b"enabled"[..]] {
            std::fs::write(node.join("fel-reboot-via-softbrick"), value).unwrap();
            assert!(
                BootParams::load_from_root(path)
                    .unwrap()
                    .fel_reboot_via_softbrick
            );
        }
        std::fs::remove_file(node.join("fel-reboot-via-softbrick")).unwrap();
        assert!(
            !BootParams::load_from_root(path)
                .unwrap()
                .fel_reboot_via_softbrick
        );
        assert!(!BootParams::default().fel_reboot_via_softbrick);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn reads_dt_delay_and_defaults_missing_or_malformed_values() {
        let root =
            std::env::temp_dir().join(std::format!("catplay-boot-params-{}", std::process::id()));
        let node = root.join("boot-params");
        std::fs::create_dir_all(&node).unwrap();
        let root_path = root.to_str().unwrap();
        assert!(BootParams::load_from_root(root_path).is_none());

        std::fs::write(node.join("compatible"), b"catplay,boot-params\0").unwrap();
        assert_eq!(BootParams::load_from_root(root_path).unwrap().boot_delay, 0);
        for delay in [0u32, 4, 256, u32::MAX] {
            std::fs::write(node.join("boot-delay"), delay.to_be_bytes()).unwrap();
            assert_eq!(
                BootParams::load_from_root(root_path).unwrap().boot_delay,
                delay
            );
        }
        for invalid in [&[0u8, 0, 4][..], &[0, 0, 0, 4, 0][..]] {
            std::fs::write(node.join("boot-delay"), invalid).unwrap();
            assert_eq!(BootParams::load_from_root(root_path).unwrap().boot_delay, 0);
        }
        std::fs::write(node.join("compatible"), b"catplay,other\0").unwrap();
        assert!(BootParams::load_from_root(root_path).is_none());
        std::fs::remove_dir_all(root).unwrap();
    }
}

impl BootParams {
    // A DT string is at most N UTF-8 bytes, optionally followed by one NUL.
    // Read to EOF so embedded NULs, string lists and oversized properties fail.
    fn read_string<const N: usize>(root: &str, name: &str) -> Option<heapless::String<N>> {
        let path = heapless::format!(256; "{root}/boot-params/{name}").ok()?;
        let fd = SmallFd::open_readonly(&path).ok()?;
        let mut bytes = heapless::Vec::<u8, N>::new();
        let mut terminated = false;
        let mut chunk = [0; 64];
        loop {
            let len = fd.read(&mut chunk).ok()?;
            if len == 0 {
                break;
            }
            for &byte in &chunk[..len] {
                if terminated {
                    return None;
                }
                if byte == 0 {
                    terminated = true;
                } else {
                    bytes.push(byte).ok()?;
                }
            }
        }
        let value = core::str::from_utf8(&bytes).ok()?.trim();
        if value.is_empty() {
            return None;
        }
        heapless::String::try_from(value).ok()
    }

    fn read_int(root: &str, name: &str) -> Option<u32> {
        let path = heapless::format!(256; "{root}/boot-params/{name}").ok()?;
        let fd = SmallFd::open_readonly(&path).ok()?;
        // One extra byte rejects both truncated cells and extra data.
        let mut bytes = [0; 5];
        let mut len = 0;
        while len < bytes.len() {
            let n = fd.read(&mut bytes[len..]).ok()?;
            if n == 0 {
                break;
            }
            len += n;
        }
        Some(u32::from_be_bytes(bytes[..len].try_into().ok()?))
    }

    pub fn load() -> Self {
        for root in ["/proc/device-tree", "/sys/firmware/devicetree/base"] {
            if let Some(params) = Self::load_from_root(root) {
                return params;
            }
        }
        Self::default()
    }

    fn load_from_root(root: &str) -> Option<Self> {
        let path = heapless::format!(256; "{root}/boot-params/compatible").ok()?;
        let fd = SmallFd::open_readonly(&path).ok()?;
        let mut compatible = [0; 512];
        let len = fd.read(&mut compatible).ok()?;
        if !compatible[..len]
            .split(|byte| *byte == 0)
            .any(|value| value == b"catplay,boot-params")
        {
            return None;
        }

        let boot_delay = Self::read_int(root, "boot-delay").unwrap_or(0);
        let path = heapless::format!(256; "{root}/boot-params/fel-reboot-via-softbrick").ok()?;
        let fel_reboot_via_softbrick = SmallFd::open_readonly(&path).is_ok();
        let mmc_async_probe = Self::read_string::<128>(root, "mmc-async-probe").filter(|value| {
            value
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
        });

        Some(Self {
            boot_delay,
            fel_reboot_via_softbrick,
            mmc_async_probe,
        })
    }
}

#[cfg(test)]
mod reader_tests {
    use super::BootParams;
    #[test]
    fn bounded_strings_and_dt_cells() {
        let root =
            std::env::temp_dir().join(std::format!("catplay-dt-readers-{}", std::process::id()));
        let node = root.join("boot-params");
        std::fs::create_dir_all(&node).unwrap();
        let path = root.to_str().unwrap();
        assert!(BootParams::read_string::<4>(path, "value").is_none());
        for valid in [&b"abcd\0"[..], b"abcd", b" ab\0"] {
            std::fs::write(node.join("value"), valid).unwrap();
            assert_eq!(
                BootParams::read_string::<4>(path, "value").as_deref(),
                Some(
                    core::str::from_utf8(valid.strip_suffix(&[0]).unwrap_or(valid))
                        .unwrap()
                        .trim()
                )
            );
        }
        for invalid in [&b"abcde\0"[..], b"a\0b\0", b"a\0\0", b"\xff\0", b"", b"\0"] {
            std::fs::write(node.join("value"), invalid).unwrap();
            assert!(
                BootParams::read_string::<4>(path, "value").is_none(),
                "{invalid:?}"
            );
        }
        for valid in [0u32, 0x01020304, u32::MAX] {
            std::fs::write(node.join("value"), valid.to_be_bytes()).unwrap();
            assert_eq!(BootParams::read_int(path, "value"), Some(valid));
        }
        for invalid in [&b""[..], &[0, 0, 1], &[0, 0, 0, 1, 0], &[0; 8]] {
            std::fs::write(node.join("value"), invalid).unwrap();
            assert!(BootParams::read_int(path, "value").is_none());
        }
        std::fs::remove_dir_all(root).unwrap();
    }
}
