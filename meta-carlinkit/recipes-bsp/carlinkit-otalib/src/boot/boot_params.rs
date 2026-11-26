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

        let boot_delay = (|| {
            let path = heapless::format!(256; "{root}/boot-params/boot-delay").ok()?;
            let fd = SmallFd::open_readonly(&path).ok()?;
            // DT cells are big-endian u32 values. Reject truncated or extra cells.
            let mut bytes = [0; 5];
            let mut len = 0;
            while len < bytes.len() {
                let n = fd.read(&mut bytes[len..]).ok()?;
                if n == 0 {
                    break;
                }
                len += n;
            }
            let cell: [u8; 4] = bytes[..len].try_into().ok()?;
            Some(u32::from_be_bytes(cell))
        })()
        .unwrap_or(0);

        let path = heapless::format!(256; "{root}/boot-params/fel-reboot-via-softbrick").ok()?;
        let fel_reboot_via_softbrick = SmallFd::open_readonly(&path).is_ok();

        let mmc_async_probe = (|| {
            let path = heapless::format!(256; "{root}/boot-params/mmc-async-probe").ok()?;
            let fd = SmallFd::open_readonly(&path).ok()?;
            let mut bytes = [0; 130];
            let mut len = 0;
            while len < bytes.len() {
                let n = fd.read(&mut bytes[len..]).ok()?;
                if n == 0 {
                    break;
                }
                len += n;
            }
            let value = bytes[..len].strip_suffix(&[0]).unwrap_or(&bytes[..len]);
            let value = core::str::from_utf8(value).ok()?.trim();
            if value.is_empty()
                || !value
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
            {
                return None;
            }
            let mut module = heapless::String::new();
            module.push_str(value).ok()?;
            Some(module)
        })();

        Some(Self {
            boot_delay,
            fel_reboot_via_softbrick,
            mmc_async_probe,
        })
    }
}
