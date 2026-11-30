use crate::{Hwid, boot::BootParams, nostd::SmallFd, sign_wic};

#[derive(Debug, PartialEq, Eq)]
pub enum FlashLayout {
    /// Up to four physical partitions totaling 16 MiB.
    Legacy,
    // Carlinkit Mini Ultra NAND = 128MB SPI NAND - /dev/mtdblock_bbt_ro0 .. ro6 = 128MB sum
    LegacyUltraNand,
    /// Unknown flash layout detected
    Unknown,
}

const FLASH_SIZE: usize = 16 * 1024 * 1024;
const FLASH_BLOCK_SIZE: usize = 64 * 1024;
const FLASH_PARTITIONS: [&str; 4] = [
    "/dev/mtdblock0\0",
    "/dev/mtdblock1\0",
    "/dev/mtdblock2\0",
    "/dev/mtdblock3\0",
];
const FLASH_PARTITION_STATS: [&str; 4] = [
    "/sys/class/block/mtdblock0/size\0",
    "/sys/class/block/mtdblock1/size\0",
    "/sys/class/block/mtdblock2/size\0",
    "/sys/class/block/mtdblock3/size\0",
];

const ULTRA_TEST_PARTITION: &str = "/dev/mtdblock_bbt_ro0";
const ULTRA_NAND_FLASH_SIZE: usize = 128 * 1024 * 1024;

pub struct Flash {
    pub layout: FlashLayout,
}

impl Default for Flash {
    fn default() -> Self {
        Self::new()
    }
}

impl Flash {
    pub fn new() -> Self {
        let layout = Self::layout();
        Self { layout }
    }

    pub fn valid(&self) -> bool {
        self.layout != FlashLayout::Unknown
    }

    pub fn size(&self) -> usize {
        if Self::is_ultra() && Self::layout() == FlashLayout::LegacyUltraNand {
            return ULTRA_NAND_FLASH_SIZE;
        }

        FLASH_SIZE
    }

    pub fn stat_partition(i: usize) -> Result<usize, &'static str> {
        let fd = SmallFd::open_readonly(FLASH_PARTITION_STATS[i]);
        let Ok(fd) = fd else {
            return Err("partition is offline");
        };

        // /sys/class/block/mtdblockX/size * 512
        let mut size_str = [0u8; 64];
        let n = fd.read(&mut size_str)?;
        let size = unsafe { str::from_utf8_unchecked(&size_str[..n]) };
        Ok(size.trim().parse::<usize>().unwrap() * 512)
    }

    pub fn is_ultra() -> bool {
        !crate::boot::boot_platform::BootPlatform::is_v851()
            && SmallFd::open_readonly(ULTRA_TEST_PARTITION).is_ok()
    }

    fn partition_sizes() -> [usize; 4] {
        core::array::from_fn(|i| Self::stat_partition(i).unwrap_or(0))
    }

    pub fn layout() -> FlashLayout {
        Self::layout_from_sizes(Self::partition_sizes(), Self::is_ultra())
    }

    fn layout_from_sizes(sizes: [usize; 4], is_ultra: bool) -> FlashLayout {
        let sum: usize = sizes.iter().sum();
        if is_ultra && sum == ULTRA_NAND_FLASH_SIZE {
            return FlashLayout::LegacyUltraNand;
        }

        if sum == FLASH_SIZE {
            return FlashLayout::Legacy;
        }

        FlashLayout::Unknown
    }

    pub fn write(&self, offset: usize, data: &[u8]) -> Result<(), &'static str> {
        if offset + data.len() > FLASH_SIZE {
            return Err("write exceeds flash size");
        }

        match Self::layout() {
            FlashLayout::Legacy => {
                let sizes = Self::partition_sizes();

                let mut written = 0;
                let mut off = offset;

                let total: usize = sizes.iter().sum();
                if offset + data.len() > total {
                    return Err("write exceeds flash size #2");
                }

                for i in 0..sizes.len() {
                    if off >= sizes[i] {
                        off -= sizes[i];
                        continue;
                    }

                    let avail = sizes[i] - off;
                    let to_write = core::cmp::min(avail, data.len() - written);

                    let fd = SmallFd::open(FLASH_PARTITIONS[i])?;
                    let mut mmap = fd.mmap(0, sizes[i])?;
                    mmap.write_if_different(
                        off,
                        &data[written..written + to_write],
                        FLASH_BLOCK_SIZE,
                    )?;
                    mmap.msync()?;

                    written += to_write;
                    off = 0;

                    if written >= data.len() {
                        break;
                    }
                }

                Self::sync_flash();
                Ok(())
            }

            // TODO NAND: write using nandwrite and /dev/mtdX
            FlashLayout::LegacyUltraNand => Err("flashing ultra NAND not supported yet"),
            FlashLayout::Unknown => Err("unknown flash layout"),
        }
    }

    pub fn read(&self, offset: usize, data: &mut [u8]) -> Result<(), &'static str> {
        if offset + data.len() > FLASH_SIZE {
            return Err("read exceeds flash size");
        }

        match Self::layout() {
            FlashLayout::Legacy => {
                let sizes = Self::partition_sizes();

                let mut read_total = 0;
                let mut off = offset;

                let total: usize = sizes.iter().sum();
                if offset + data.len() > total {
                    return Err("read exceeds flash size #2");
                }

                for i in 0..sizes.len() {
                    if off >= sizes[i] {
                        off -= sizes[i];
                        continue;
                    }

                    let avail = sizes[i] - off;
                    let to_read = core::cmp::min(avail, data.len() - read_total);

                    let fd = SmallFd::open(FLASH_PARTITIONS[i])?;
                    let mut mmap = fd.mmap(0, sizes[i])?;
                    mmap.read(off, &mut data[read_total..read_total + to_read])?;

                    read_total += to_read;
                    off = 0;

                    if read_total >= data.len() {
                        break;
                    }
                }

                Ok(())
            }
            // TODO NAND: read using mtdblock_bbt_roX ?
            FlashLayout::LegacyUltraNand => Err("flashing ultra NAND not supported yet"),
            FlashLayout::Unknown => Err("unknown flash layout"),
        }
    }
}

impl Flash {
    fn sync_flash() {
        unsafe {
            libc::syscall(libc::SYS_sync);
        }
    }

    pub fn backup(&self, buf: &mut [u8]) -> Result<(), &'static str> {
        if buf.len() != FLASH_SIZE {
            return Err("invalid buffer size for backup");
        }

        self.read(0, buf)
    }

    pub fn flash_nosign(&self, buf: &[u8]) -> Result<(), &'static str> {
        if buf.len() != FLASH_SIZE {
            return Err("invalid file size for flashing");
        }

        self.write(0, buf)
    }

    pub fn flash_sign(&self, buf: &mut [u8], hwid: Hwid) -> Result<(), &'static str> {
        if buf.len() != FLASH_SIZE {
            return Err("invalid file size for flashing");
        }

        sign_wic(buf, hwid)?;
        self.write(0, buf)
    }

    pub fn flash_autosign(&self, buf: &mut [u8]) -> Result<(), &'static str> {
        if Self::is_ultra() {
            return self.flash_nosign(buf);
        }

        let hwid = Hwid::detect()?;
        self.flash_sign(buf, hwid)
    }

    /// Wipe 128KB at offset 0 to softbrick the device (forced USB boot for easier development)
    pub fn softbrick(&self) -> Result<(), &'static str> {
        if !BootParams::load().fel_reboot_via_softbrick && !Self::is_ultra() {
            return Err("softbrick is not enabled for this device");
        }

        let buf = [0u8; 131072];
        self.write(0, &buf)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nor_layout_accepts_any_partition_split_totaling_16mib() {
        for sizes in [
            [0x20000, 0x380000, 0xb80000, 0xe0000], // X1600
            [0x40000, 0xec0000, 0, 0x100000],       // Anyka FIT rootfs
            [0x40000, 0x80000, 0xf00000, 0x40000],  // migrated i.MX6UL
            [0x40000, 0x400000, 0xbc0000, 0],       // three partitions
            [FLASH_SIZE, 0, 0, 0],                  // single physical partition
        ] {
            for ultra in [false, true] {
                assert_eq!(
                    Flash::layout_from_sizes(sizes, ultra),
                    FlashLayout::Legacy,
                    "{sizes:x?}, ultra={ultra}"
                );
            }
        }
    }

    #[test]
    fn incomplete_and_oversized_nor_layouts_are_unknown() {
        for sizes in [
            [0; 4],
            [0x40000, 0x400000, 0, 0],
            [FLASH_SIZE, 0x10000, 0, 0],
        ] {
            assert_eq!(Flash::layout_from_sizes(sizes, false), FlashLayout::Unknown);
        }
    }

    #[test]
    fn ultra_nand_remains_separate() {
        let sizes = [0x100000, 0x400000, 0x1000000, 0x6b00000];
        assert_eq!(
            Flash::layout_from_sizes(sizes, true),
            FlashLayout::LegacyUltraNand
        );
        assert_eq!(Flash::layout_from_sizes(sizes, false), FlashLayout::Unknown);
    }
}
