//! NAND and SPI-NOR OTA flashing used by the `ota` CLI command.
//! The caller must be running from a recovery environment, not from a filesystem
//! on a partition it is about to erase.

extern crate alloc;

use alloc::{vec, vec::Vec};
use core::mem::size_of;

use crate::{
    mini::ota::{HEADER_SIZE, OtaExtractor, OtaImageSection, OtaParseOptions},
    nostd::SmallFd,
    println,
};

#[path = "ota_mtd_guard.rs"]
mod mtd_guard;

const MTD_NORFLASH: u8 = 3;
const MTD_NANDFLASH: u8 = 4;
const MTD_MLCNANDFLASH: u8 = 8;
const PROC_MTD_MAX: usize = 8192;

// Linux include/uapi/mtd/mtd-abi.h. libc supplies target-specific _IOC encoding.
const MEMGETINFO: libc::Ioctl = libc::_IOR::<MtdInfo>(b'M' as u32, 1);
const MEMERASE: libc::Ioctl = libc::_IOW::<EraseInfo>(b'M' as u32, 2);
const MEMGETBADBLOCK: libc::Ioctl = libc::_IOW::<i64>(b'M' as u32, 11);

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct MtdInfo {
    kind: u8,
    flags: u32,
    size: u32,
    erasesize: u32,
    writesize: u32,
    oobsize: u32,
    padding: u64,
}

#[repr(C)]
struct EraseInfo {
    start: u32,
    length: u32,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct FlashOptions {
    pub staging: bool,
    pub keep_persist: bool,
    /// Require all good blocks after linear images to contain only 0xff.
    /// Boot0 keeps its separate ROM-slot layout.
    pub erase_tail: bool,
    pub boot0: Option<Boot0Platform>,
}

#[derive(Clone, Copy, Debug)]
pub enum Boot0Platform {
    V851s,
    /// Carlinkit Mini Ultra (Ingenic X1600, SPI-NAND). Single ROM-loaded copy at
    /// physical page 0; no A/B bootloader redundancy (ChatGPT Review #34).
    X1600,
}

impl Boot0Platform {
    pub fn detect() -> Option<Self> {
        let fd = SmallFd::open_readonly("/proc/device-tree/compatible").ok()?;
        let mut compatible = [0u8; 512];
        let n = fd.read(&mut compatible).ok()?;
        let blob = &compatible[..n];
        if blob
            .windows(b"catplay,v851s3-aic8800d80".len())
            .any(|item| item == b"catplay,v851s3-aic8800d80")
        {
            return Some(Self::V851s);
        }
        // Carlinkit Mini Ultra reports "carlinkit,mini-ultra ingenic,x1600".
        // Match the X1600 SoC identity so the single-copy boot0 policy applies.
        if blob.windows(b"ingenic,x1600".len()).any(|item| item == b"ingenic,x1600") {
            return Some(Self::X1600);
        }
        None
    }
}

#[derive(Clone, Copy)]
struct Boot0Slot {
    start_page: u32,
    length_pages: u32,
}

impl Boot0Slot {
    const fn new(start_page: u32, length_pages: u32) -> Self {
        Self {
            start_page,
            length_pages,
        }
    }
}

// ROM probes these page numbers, even when physical eraseblocks are 128 pages.
const V851S_BOOT0: [Boot0Slot; 8] = [
    Boot0Slot::new(0, 64),
    Boot0Slot::new(64, 64),
    Boot0Slot::new(128, 64),
    Boot0Slot::new(192, 64),
    Boot0Slot::new(256, 64),
    Boot0Slot::new(320, 64),
    Boot0Slot::new(384, 64),
    Boot0Slot::new(448, 64),
];

// X1600 (Carlinkit Mini Ultra): the stock boot0 is a SINGLE copy at physical
// page 0 of eraseblock 0 (ChatGPT Review #34 / F1-offline-stock-boot0-decoded:
// the BootROM header signature appears exactly once in the 128 MiB dump). One
// slot, 64-page (131072 B = one eraseblock) capacity. The BootROM NAND
// boot-copy search algorithm is not fully documented; reproduce the known
// stock single-copy placement rather than invent a redundancy policy.
const X1600_BOOT0: [Boot0Slot; 1] = [
    Boot0Slot::new(0, 64),
];

// X1600 boot0 image size contract. The 36 KiB boot-cache region holds only the
// ROM-loaded initial stage (TPL); the bundle also carries an independently
// loaded SPL uImage, so the bundle may exceed 36 KiB. Cap the bundle at one
// eraseblock (131072 B) so it cannot overlap the next slot and stays within
// the single physical eraseblock the ROM loads from. This is an X1600-specific
// limit, NOT the V851S eGON 0x1e000 restriction.
//
// NOT TRANSACTIONAL (ChatGPT #45): writing boot0 last makes a failed kernel/
// persist write safe, but power loss between erasing and programming physical
// eraseblock 0 can still brick the device. The OTA path cannot make the
// single-copy ROM slot atomic; document it as a known limitation.
const X1600_BOOT0_MAX: usize = 131072;

// ---- X1600 NAND boot0 format validation (ChatGPT Review #45) ----------------
// Mirrors the mk-nand-image.py generator contract field-for-field so a
// NOR-framed or malformed bundle is REJECTED in preflight, before any erase.
// The bitbake defect that bricked a test unit shipped u-boot-flash.bin (NOR
// framing: media byte 0xaa, NOR TPL/SPL) as the NAND machine's boot0; the
// flasher wrote it verbatim and the BootROM hung with no USB fallback.
const X1600_BOOTROM_SIG: [u8; 8] = [0x06, 0x05, 0x04, 0x03, 0x02, 0x55, 0xaa, 0x55];
const X1600_NAND_MEDIA: u8 = 0x00; // byte 8: 0x00 = NAND (NOR generator uses 0xaa)
const X1600_NAND_GEOM: [u8; 2] = [0x02, 0x02]; // bytes 10-11: GD5F1GM7 geometry
const X1600_SPL_OFFSET: usize = 0x5000;
const X1600_SPL_ADDRESS: u32 = 0x81800000;
const X1600_HEADER_SIZE: usize = 0x800;
const X1600_PARAMS_OFFSET: usize = 0x100;

/// CRC-7/MMC as used by Ingenic's spi_checksum and the X1600 BootROM
/// (same algorithm as mk-nand-image.py's crc7).
fn crc7_bootrom(data: &[u8]) -> u8 {
    let mut crc = 0u8;
    for &value0 in data {
        let mut value = value0;
        for _ in 0..8 {
            crc = crc.wrapping_shl(1);
            if (value ^ crc) & 0x80 != 0 {
                crc ^= 0x09;
            }
            value = value.wrapping_shl(1);
        }
        crc &= 0x7f;
    }
    crc
}

/// Standard CRC-32 (zlib polynomial), as embedded in uImage headers.
fn crc32_uimage(data: &[u8]) -> u32 {
    let mut crc = 0xffff_ffffu32;
    for &byte in data {
        crc ^= byte as u32;
        for _ in 0..8 {
            crc = if crc & 1 != 0 {
                (crc >> 1) ^ 0xedb8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

fn be_u32(data: &[u8], offset: usize) -> u32 {
    u32::from_be_bytes([
        data[offset],
        data[offset + 1],
        data[offset + 2],
        data[offset + 3],
    ])
}

/// Validate a complete X1600 NAND-framed boot0 bundle (header + TPL + SPL
/// uImage) against the BootROM's expectations. Every check maps to a field
/// mk-nand-image.py writes; failure means the image must never reach NAND.
fn validate_x1600_nand_boot0(image: &[u8]) -> Result<(), FlashError> {
    let bad = || Err(FlashError::BadBoot0);
    // Size contract: one eraseblock, SPL uImage (header + payload) present.
    if image.len() > X1600_BOOT0_MAX || image.len() < X1600_SPL_OFFSET + 64 + 1 {
        return bad();
    }
    // BootROM signature, NAND media identification, GD5F1GM7 geometry.
    if !image.starts_with(&X1600_BOOTROM_SIG) {
        return bad();
    }
    if image[8] != X1600_NAND_MEDIA {
        return bad();
    }
    if image[10] != X1600_NAND_GEOM[0] || image[11] != X1600_NAND_GEOM[1] {
        return bad();
    }
    // Header CRCs: byte 15 covers the header body, byte 14 the INGE params.
    if image[15] != crc7_bootrom(&image[0..15]) {
        return bad();
    }
    if image[14] != crc7_bootrom(&image[X1600_PARAMS_OFFSET..X1600_PARAMS_OFFSET + 0x100]) {
        return bad();
    }
    if &image[X1600_PARAMS_OFFSET..X1600_PARAMS_OFFSET + 4] != &b"INGE"[..] {
        return bad();
    }
    // TPL: total length field (0x800 + 4-aligned payload), payload CRC7.
    let total = u16::from_le_bytes([image[12], image[13]]) as usize;
    if total <= X1600_HEADER_SIZE || total > X1600_SPL_OFFSET || (total - X1600_HEADER_SIZE) % 4 != 0
    {
        return bad();
    }
    if image[9] != crc7_bootrom(&image[X1600_HEADER_SIZE..total]) {
        return bad();
    }
    // SPL uImage at 0x5000: uncompressed MIPS U-Boot firmware at 0x81800000,
    // both CRC32s valid, payload exactly fills the image to its end.
    let spl = &image[X1600_SPL_OFFSET..];
    if be_u32(spl, 0) != 0x27051956 {
        return bad();
    }
    let size = be_u32(spl, 12) as usize;
    if be_u32(spl, 16) != X1600_SPL_ADDRESS || be_u32(spl, 20) != X1600_SPL_ADDRESS {
        return bad();
    }
    if spl[28] != 17 || spl[29] != 5 || spl[30] != 5 || spl[31] != 0 {
        return bad();
    }
    if size + 64 != spl.len() {
        return bad();
    }
    // uImage header CRC32 with the hcrc field itself zeroed.
    let mut header_no_hcrc = vec![0u8; 64];
    header_no_hcrc[..4].copy_from_slice(&spl[..4]);
    header_no_hcrc[8..].copy_from_slice(&spl[8..64]);
    if crc32_uimage(&header_no_hcrc) != be_u32(spl, 4) {
        return bad();
    }
    if crc32_uimage(&spl[64..]) != be_u32(spl, 24) {
        return bad();
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FlashError {
    InvalidOta,
    MissingPartition,
    AmbiguousPartition,
    BadMtdTable,
    Geometry,
    ImageTooLarge,
    NoBoot0Slot,
    /// X1600 boot0 is not NAND-framed (or structurally invalid). Rejected in
    /// preflight, before any erase: writing a NOR-framed (or otherwise wrong)
    /// boot0 to SPI-NAND hangs the BootROM with no USB fallback (ChatGPT #45).
    BadBoot0,
    Io,
    Verify,
    Busy,
}

struct MtdEntry<'a> {
    number: u32,
    name: &'a str,
    size: u32,
    erasesize: u32,
}

struct MtdDevice {
    fd: SmallFd,
    info: MtdInfo,
    flash_offset: u32,
    /// False ONLY for regular-file test fakes (no MTD ioctls available):
    /// is_bad() then reports "no bad-block table" instead of ENOTTY -> Io.
    /// Production devices always query the bad-block table.
    query_bad_blocks: bool,
}

struct Target<'a> {
    image: OtaImageSection<'a>,
    mtd: MtdDevice,
    // Ordinary images: physical eraseblock starts, ordered as the reader sees them.
    blocks: Vec<u32>,
    // Boot0: physical starts of valid ROM candidate slots.
    slots: Vec<u32>,
}

/// File boundary. The mmap guard remains alive for the entire flash operation.
pub fn flash_mapped_file(path: &str, options: FlashOptions) -> Result<(), FlashError> {
    println!("OTA: opening {path}");
    let file = SmallFd::open_readonly(path).map_err(|_| FlashError::Io)?;
    let size = file.stat().map_err(|_| FlashError::Io)?.st_size;
    if size < HEADER_SIZE as i64 || (size as u64) > usize::MAX as u64 {
        return Err(FlashError::InvalidOta);
    }
    // SmallFd only exposes `mem()` as &mut [u8]. A private writable mapping
    // matches that API while the opened file remains read-only; we never mutate it.
    let mut map = file
        .mmap_priv(0, size as usize)
        .map_err(|_| FlashError::Io)?;
    println!("OTA: mapped {size} bytes");
    flash_ota(map.mem(), options)
}

/// Lower layer. Preflights all images and MTD geometry before the first erase.
/// No external erase/write utilities are run.
pub fn flash_ota(package: &[u8], options: FlashOptions) -> Result<(), FlashError> {
    let mut ota = OtaExtractor::new(package);
    ota.parse_with_options(OtaParseOptions {
        reject_checksum_failures: true,
    })
    .map_err(|_| FlashError::InvalidOta)?;
    println!("OTA: package checksums passed");

    let mut mtd_text = [0u8; PROC_MTD_MAX];
    let entries = MtdDevice::partitions(&mut mtd_text)?;
    println!("OTA: found {} MTD partitions", entries.len());

    let mut targets = Vec::new();
    for image in ota.sections().iter().flatten().copied() {
        if (options.staging && image.ty == "boot0")
            || (options.keep_persist && image.ty == "persist")
        {
            continue;
        }
        let matches: Vec<_> = entries
            .iter()
            .filter(|entry| entry.name == image.ty)
            .collect();
        let entry = match matches.as_slice() {
            [] => return Err(FlashError::MissingPartition),
            [entry] => *entry,
            _ => return Err(FlashError::AmbiguousPartition),
        };
        let mut target = Target {
            image,
            mtd: MtdDevice::open(entry)?,
            blocks: Vec::new(),
            slots: Vec::new(),
        };
        println!("OTA: opened {} on mtd{}", image.ty, entry.number);
        prepare_target(&mut target, options)?;
        println!("OTA: preflight passed for {}", image.ty);
        targets.push(target);
    }

    // Activate the boot image LAST, after all other sections (kernel, persist)
    // are installed and verified. This applies to BOTH NOR and NAND boot0: the
    // bootloader is the final activation step, so a kernel/persist failure never
    // leaves a half-updated boot0 (ChatGPT Review #34 ordering requirement).
    // sort_by_key is stable: non-boot0 sections keep package order, boot0 moves
    // to the end.
    targets.sort_by_key(|target| target.image.ty == "boot0");
    for target in &targets {
        println!("OTA: writing {}", target.image.ty);
        if target.image.ty == "boot0" && target.mtd.is_nand() {
            write_boot0(target)?;
        } else {
            write_linear(target)?;
        }
        println!("OTA: verified {}", target.image.ty);
    }
    Ok(())
}

impl MtdDevice {
    fn partitions<'a>(buf: &'a mut [u8; PROC_MTD_MAX]) -> Result<Vec<MtdEntry<'a>>, FlashError> {
        let proc = SmallFd::open_readonly("/proc/mtd").map_err(|_| FlashError::Io)?;
        let n = proc.read(buf).map_err(|_| FlashError::Io)?;
        if n == PROC_MTD_MAX {
            return Err(FlashError::BadMtdTable);
        }
        parse_mtd(core::str::from_utf8(&buf[..n]).map_err(|_| FlashError::BadMtdTable)?)
    }

    fn open(entry: &MtdEntry<'_>) -> Result<Self, FlashError> {
        let path = Self::path(entry.number)?;
        println!("OTA: opening MTD {path}");
        let fd = SmallFd::open(&path).map_err(|_| FlashError::Io)?;
        let mut info = MtdInfo::default();
        println!("OTA: MEMGETINFO for mtd{}", entry.number);
        if unsafe { libc::ioctl(fd.raw_fd(), MEMGETINFO, &mut info) } < 0 {
            println!("OTA: MEMGETINFO errno {}", unsafe {
                *libc::__errno_location()
            });
            return Err(FlashError::Io);
        }
        if !matches!(info.kind, MTD_NORFLASH | MTD_NANDFLASH | MTD_MLCNANDFLASH)
            || info.size != entry.size
            || info.erasesize != entry.erasesize
            || info.erasesize == 0
            || info.writesize == 0
            || info.size % info.erasesize != 0
            || info.erasesize % info.writesize != 0
        {
            return Err(FlashError::Geometry);
        }
        mtd_guard::check(entry.number, entry.name).map_err(|error| match error {
            mtd_guard::GuardError::Busy => FlashError::Busy,
            mtd_guard::GuardError::Io => FlashError::Io,
        })?;
        // Only the NAND ROM-slot layout uses a physical flash offset. NOR uses
        // partition-relative linear writes, including mtdparts-created partitions.
        let flash_offset = if matches!(info.kind, MTD_NANDFLASH | MTD_MLCNANDFLASH) {
            Self::read_partition_offset(
                &alloc::format!("/sys/class/mtd/mtd{}", entry.number),
                entry.size,
            )?
        } else {
            0
        };
        Ok(Self {
            fd,
            info,
            flash_offset,
            query_bad_blocks: true,
        })
    }

    fn is_nand(&self) -> bool {
        matches!(self.info.kind, MTD_NANDFLASH | MTD_MLCNANDFLASH)
    }

    fn io_size(&self) -> usize {
        let page = self.info.writesize as usize;
        if self.info.kind == MTD_NORFLASH {
            let limit = core::cmp::min(self.info.erasesize as usize, 64 * 1024);
            (limit / page).max(1) * page
        } else {
            page
        }
    }

    fn is_bad(&self, offset: u32) -> Result<bool, FlashError> {
        if self.info.kind == MTD_NORFLASH {
            return Ok(false);
        }
        if !self.query_bad_blocks {
            // Regular-file test fake: no MTD ioctl interface, no bad-block
            // table. Production devices always query (query_bad_blocks=true).
            return Ok(false);
        }
        let mut off = i64::from(offset);
        let ret = unsafe { libc::ioctl(self.fd.raw_fd(), MEMGETBADBLOCK, &mut off) };
        if ret < 0 {
            println!("OTA: MEMGETBADBLOCK offset {offset:#x} errno {}", unsafe {
                *libc::__errno_location()
            });
            Err(FlashError::Io)
        } else {
            Ok(ret != 0)
        }
    }

    fn erase(&self, start: u32) -> Result<(), FlashError> {
        let mut request = EraseInfo {
            start,
            length: self.info.erasesize,
        };
        if unsafe { libc::ioctl(self.fd.raw_fd(), MEMERASE, &mut request) } < 0 {
            println!("OTA: MEMERASE offset {start:#x} errno {}", unsafe {
                *libc::__errno_location()
            });
            return Err(FlashError::Io); // A failed erase is always fatal.
        }
        Ok(())
    }

    fn block_matches(&self, start: u32, expected: &[u8]) -> bool {
        let mut actual = vec![0u8; expected.len()];
        self.fd.read_exact_at(u64::from(start), &mut actual).is_ok() && actual == expected
    }

    fn write_and_verify(&self, start: u32, data: &[u8]) -> Result<(), FlashError> {
        let io_size = self.io_size();
        let mut page = vec![0xffu8; io_size];
        let mut verify = vec![0u8; io_size];
        for (index, chunk) in data.chunks(io_size).enumerate() {
            page.fill(0xff);
            page[..chunk.len()].copy_from_slice(chunk);
            let offset = u64::from(start) + (index * io_size) as u64;
            self.fd
                .write_all_at(offset, &page)
                .map_err(|_| FlashError::Io)?;
            self.fd
                .read_exact_at(offset, &mut verify)
                .map_err(|_| FlashError::Verify)?;
            if verify != page {
                return Err(FlashError::Verify);
            }
        }
        Ok(())
    }
}

fn parse_mtd(text: &str) -> Result<Vec<MtdEntry<'_>>, FlashError> {
    let mut entries = Vec::new();
    for line in text.lines().skip(1) {
        let (dev, rest) = line.split_once(':').ok_or(FlashError::BadMtdTable)?;
        let number = dev
            .strip_prefix("mtd")
            .ok_or(FlashError::BadMtdTable)?
            .parse()
            .map_err(|_| FlashError::BadMtdTable)?;
        let mut fields = rest.split_whitespace();
        let size = u32::from_str_radix(fields.next().ok_or(FlashError::BadMtdTable)?, 16)
            .map_err(|_| FlashError::BadMtdTable)?;
        let erasesize = u32::from_str_radix(fields.next().ok_or(FlashError::BadMtdTable)?, 16)
            .map_err(|_| FlashError::BadMtdTable)?;
        let name = fields
            .next()
            .ok_or(FlashError::BadMtdTable)?
            .strip_prefix('"')
            .and_then(|s| s.strip_suffix('"'))
            .ok_or(FlashError::BadMtdTable)?;
        if fields.next().is_some() {
            return Err(FlashError::BadMtdTable);
        }
        entries.push(MtdEntry {
            number,
            name,
            size,
            erasesize,
        });
    }
    Ok(entries)
}

impl MtdDevice {
    fn path(number: u32) -> Result<alloc::string::String, FlashError> {
        use core::fmt::Write;
        let mut path = alloc::string::String::from("/dev/mtd");
        write!(&mut path, "{number}").map_err(|_| FlashError::Io)?;
        Ok(path)
    }

    // sysfs covers both mtdparts-created and DT partitions. Older kernels
    // without the offset attribute can still use fixed-partitions' reg.
    fn read_partition_offset(directory: &str, expected_size: u32) -> Result<u32, FlashError> {
        let path = alloc::format!("{directory}/offset");
        if let Ok(fd) = SmallFd::open_readonly(&path) {
            let mut offset = [0u8; 32];
            let n = fd.read(&mut offset).map_err(|_| FlashError::BadMtdTable)?;
            if n == offset.len() {
                return Err(FlashError::BadMtdTable);
            }
            return core::str::from_utf8(&offset[..n])
                .ok()
                .and_then(|text| text.trim().parse().ok())
                .ok_or(FlashError::BadMtdTable);
        }
        let path = alloc::format!("{directory}/of_node/reg");
        let fd = SmallFd::open_readonly(&path).map_err(|_| FlashError::BadMtdTable)?;
        let mut reg = [0u8; 16];
        let n = fd.read(&mut reg).map_err(|_| FlashError::BadMtdTable)?;
        if n != 8 || u32::from_be_bytes(reg[4..8].try_into().unwrap()) != expected_size {
            return Err(FlashError::BadMtdTable);
        }
        Ok(u32::from_be_bytes(reg[0..4].try_into().unwrap()))
    }
}

fn prepare_target(target: &mut Target<'_>, options: FlashOptions) -> Result<(), FlashError> {
    if target.image.ty == "boot0" && target.mtd.is_nand() {
        prepare_boot0(
            target,
            options
                .boot0
                .or_else(Boot0Platform::detect)
                .ok_or(FlashError::Geometry)?,
        )
    } else {
        // NOR boot0 is a complete physical image, with erased padding after it.
        prepare_linear(target, options.erase_tail || target.image.ty == "boot0")
    }
}

fn prepare_linear(target: &mut Target<'_>, erase_tail: bool) -> Result<(), FlashError> {
    let erasesize = target.mtd.info.erasesize;
    let needed = target.image.data.len().div_ceil(erasesize as usize);
    target.blocks = linear_blocks(
        target.mtd.info.size,
        erasesize,
        needed,
        erase_tail,
        |offset| target.mtd.is_bad(offset),
    )?;
    Ok(())
}

fn linear_blocks(
    size: u32,
    erasesize: u32,
    needed: usize,
    erase_tail: bool,
    mut is_bad: impl FnMut(u32) -> Result<bool, FlashError>,
) -> Result<Vec<u32>, FlashError> {
    let mut blocks = Vec::new();
    for block in 0..size / erasesize {
        let offset = block * erasesize;
        if !is_bad(offset)? && (erase_tail || blocks.len() < needed) {
            blocks.push(offset);
        }
    }
    if blocks.len() < needed {
        return Err(FlashError::ImageTooLarge);
    }
    Ok(blocks)
}

fn prepare_boot0(target: &mut Target<'_>, platform: Boot0Platform) -> Result<(), FlashError> {
    let slots = match platform {
        Boot0Platform::V851s => &V851S_BOOT0[..],
        Boot0Platform::X1600 => &X1600_BOOT0[..],
    };
    let page = target.mtd.info.writesize;
    let erase = target.mtd.info.erasesize;
    // ROM page numbers are absolute; this MTD partition must begin at flash 0.
    if target.mtd.flash_offset != 0 {
        return Err(FlashError::Geometry);
    }
    if (platform_is_v851s(platform) || platform_is_x1600(platform)) && page != 2048 {
        return Err(FlashError::Geometry);
    }
    // X1600: single-copy bundle must fit one eraseblock (X1600-specific contract,
    // not the V851S eGON limit). Protects against slot overlap and the ROM's
    // single-eraseblock load location.
    if platform_is_x1600(platform) && target.image.data.len() > X1600_BOOT0_MAX {
        return Err(FlashError::ImageTooLarge);
    }
    // X1600: enforce the supported NAND geometry and validate the boot0 FORMAT
    // before any erase (ChatGPT #45). A NOR-framed or malformed bundle must
    // fail the whole OTA operation here — preflight runs before the first
    // erase — because writing it would hang the BootROM with no USB fallback.
    if platform_is_x1600(platform) {
        if erase != 131072 {
            return Err(FlashError::Geometry);
        }
        validate_x1600_nand_boot0(target.image.data)?;
    }
    // eGON length limit from the V851S ROM; also protects against slot overlap.
    if platform_is_v851s(platform) && target.image.data.len() > 0x1e000 {
        return Err(FlashError::ImageTooLarge);
    }
    for slot in slots {
        let start = slot
            .start_page
            .checked_mul(page)
            .ok_or(FlashError::Geometry)?;
        let length = slot
            .length_pages
            .checked_mul(page)
            .ok_or(FlashError::Geometry)?;
        if start % page != 0
            || start + length > target.mtd.info.size
            || target.image.data.len() > length as usize
        {
            return Err(FlashError::Geometry);
        }
        // A copy cannot straddle an eraseblock: ROM locations stay physical.
        if start / erase != (start + length - 1) / erase {
            return Err(FlashError::Geometry);
        }
        if !target.mtd.is_bad(start / erase * erase)? {
            target.slots.push(start);
        }
    }
    if target.slots.is_empty() {
        return Err(FlashError::NoBoot0Slot);
    }
    Ok(())
}

fn platform_is_v851s(platform: Boot0Platform) -> bool {
    matches!(platform, Boot0Platform::V851s)
}

fn platform_is_x1600(platform: Boot0Platform) -> bool {
    matches!(platform, Boot0Platform::X1600)
}

fn write_linear(target: &Target<'_>) -> Result<(), FlashError> {
    let block_size = target.mtd.info.erasesize as usize;
    let mut skipped = 0;
    let mut programmed = 0;
    let mut expected = vec![0xffu8; block_size];
    for (index, &start) in target.blocks.iter().enumerate() {
        let source_start = core::cmp::min(index * block_size, target.image.data.len());
        let source_end = core::cmp::min(source_start + block_size, target.image.data.len());
        let source = &target.image.data[source_start..source_end];
        expected.fill(0xff);
        expected[..source.len()].copy_from_slice(source);
        if target.mtd.block_matches(start, &expected) {
            skipped += 1;
            continue;
        }
        target.mtd.erase(start)?;
        target.mtd.write_and_verify(start, source)?;
        // Empty tail blocks must be verified too; no pages are programmed there.
        // Also check the erased padding after a partial final image block.
        if source.len() < block_size && !target.mtd.block_matches(start, &expected) {
            return Err(FlashError::Verify);
        }
        programmed += 1;
    }
    println!(
        "OTA: {} blocks: skipped {skipped}, programmed {programmed}",
        target.image.ty
    );
    Ok(())
}

fn write_boot0(target: &Target<'_>) -> Result<(), FlashError> {
    let erase = target.mtd.info.erasesize;
    let mut expected = vec![0xffu8; erase as usize];
    let mut skipped = 0;
    let mut programmed = 0;
    let mut slot_index = 0;
    // Slots are in increasing physical order. Two slots may share an eraseblock.
    while slot_index < target.slots.len() {
        let block = target.slots[slot_index] / erase * erase;
        let first = slot_index;
        expected.fill(0xff);
        while slot_index < target.slots.len() && target.slots[slot_index] / erase * erase == block {
            let in_block = (target.slots[slot_index] - block) as usize;
            expected[in_block..in_block + target.image.data.len()]
                .copy_from_slice(target.image.data);
            slot_index += 1;
        }
        if target.mtd.block_matches(block, &expected) {
            skipped += 1;
            continue;
        }
        target.mtd.erase(block)?;
        for &start in &target.slots[first..slot_index] {
            target.mtd.write_and_verify(start, target.image.data)?;
        }
        // Full-eraseblock verification (ChatGPT Review #34): write_and_verify
        // checks each programmed page individually, but re-compare the ENTIRE
        // eraseblock here so the image, final-page padding, and erased data
        // pages are all confirmed against the expected layout before activation.
        if !target.mtd.block_matches(block, &expected) {
            return Err(FlashError::Verify);
        }
        programmed += 1;
    }
    println!("OTA: boot0 blocks: skipped {skipped}, programmed {programmed}");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cmdline_partition_offset_does_not_require_a_dt_node() {
        let directory =
            std::env::temp_dir().join(alloc::format!("c2a-mtd-offset-{}", std::process::id()));
        std::fs::create_dir_all(&directory).unwrap();
        for (text, expected) in [("0\n", 0), ("2097152\n", 2097152), ("27262976\n", 27262976)] {
            std::fs::write(directory.join("offset"), text).unwrap();
            assert_eq!(
                MtdDevice::read_partition_offset(directory.to_str().unwrap(), 1048576),
                Ok(expected)
            );
        }
        for text in ["", "garbage\n", "4294967296\n", "-1\n"] {
            std::fs::write(directory.join("offset"), text).unwrap();
            assert_eq!(
                MtdDevice::read_partition_offset(directory.to_str().unwrap(), 1048576),
                Err(FlashError::BadMtdTable)
            );
        }
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn legacy_flash_offset_is_used_only_when_sysfs_offset_is_missing() {
        let directory =
            std::env::temp_dir().join(alloc::format!("c2a-mtd-dt-offset-{}", std::process::id()));
        std::fs::create_dir_all(directory.join("of_node")).unwrap();
        let mut reg = 2097152u32.to_be_bytes().to_vec();
        reg.extend_from_slice(&1048576u32.to_be_bytes());
        std::fs::write(directory.join("of_node/reg"), &reg).unwrap();
        assert_eq!(
            MtdDevice::read_partition_offset(directory.to_str().unwrap(), 1048576),
            Ok(2097152)
        );
        assert_eq!(
            MtdDevice::read_partition_offset(directory.to_str().unwrap(), 2097152),
            Err(FlashError::BadMtdTable)
        );
        std::fs::write(directory.join("offset"), "0\n").unwrap();
        assert_eq!(
            MtdDevice::read_partition_offset(directory.to_str().unwrap(), 1048576),
            Ok(0)
        );
        std::fs::write(directory.join("offset"), "invalid").unwrap();
        assert_eq!(
            MtdDevice::read_partition_offset(directory.to_str().unwrap(), 1048576),
            Err(FlashError::BadMtdTable)
        );
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn linear_writer_skips_erased_tail_and_detects_dirty_tail() {
        let path = std::env::temp_dir().join(alloc::format!(
            "c2aota-linear-tail-{}.bin",
            std::process::id()
        ));
        let image = [1, 2, 3];
        let mut contents = vec![0xff; 256];
        contents[..image.len()].copy_from_slice(&image);
        std::fs::write(&path, &contents).unwrap();
        let target = Target {
            image: OtaImageSection {
                ty: "persist",
                name: "persist",
                size: image.len() as u32,
                md5: "",
                crc: 0,
                offset: 0,
                data: &image,
                crc_fail: false,
                md5_fail: false,
            },
            mtd: MtdDevice {
                fd: SmallFd::open_readonly(path.to_str().unwrap()).unwrap(),
                info: MtdInfo {
                    size: 256,
                    erasesize: 128,
                    writesize: 16,
                    ..Default::default()
                },
                flash_offset: 0,
                query_bad_blocks: false,
            },
            blocks: vec![0, 128],
            slots: Vec::new(),
        };
        let erased = write_linear(&target);
        contents[128] = 0x55; // Stale data beyond the blob must trigger an erase.
        std::fs::write(&path, &contents).unwrap();
        let dirty = write_linear(&target);
        std::fs::remove_file(path).unwrap();
        assert_eq!(erased, Ok(()));
        // A regular file rejects MEMERASE, proving the dirty tail was not skipped.
        assert_eq!(dirty, Err(FlashError::Io));
    }

    #[test]
    fn linear_tail_flag_extends_plan_past_image_skipping_bad_blocks() {
        let plan = |erase_tail| {
            linear_blocks(6 * 128, 128, 2, erase_tail, |offset| {
                Ok(offset == 128 || offset == 512)
            })
        };
        assert_eq!(plan(false).unwrap(), [0, 256]);
        assert_eq!(plan(true).unwrap(), [0, 256, 384, 640]);
    }

    #[test]
    fn linear_tail_still_requires_enough_good_blocks_for_image() {
        for erase_tail in [false, true] {
            assert_eq!(
                linear_blocks(3 * 128, 128, 3, erase_tail, |offset| Ok(offset == 128)),
                Err(FlashError::ImageTooLarge)
            );
        }
    }

    #[test]
    fn linear_tail_bad_block_query_failure_aborts_preflight() {
        assert_eq!(
            linear_blocks(3 * 128, 128, 1, true, |offset| {
                if offset == 256 {
                    Err(FlashError::Io)
                } else {
                    Ok(false)
                }
            }),
            Err(FlashError::Io)
        );
    }

    #[test]
    fn corrupt_package_bails_before_mtd_discovery() {
        let mut packer = crate::mini::ota_packer::OtaPacker::new();
        packer.add("kernel", "fitImage", b"image data");
        let mut package = vec![0u8; packer.output_size()];
        packer.pack(&mut package);
        *package.last_mut().unwrap() ^= 1;
        assert_eq!(
            flash_ota(&package, FlashOptions::default()),
            Err(FlashError::InvalidOta)
        );
    }

    #[test]
    fn v851s_rom_slots_are_fixed_even_for_larger_eraseblocks() {
        let offsets: Vec<_> = V851S_BOOT0.iter().map(|s| s.start_page * 2048).collect();
        assert_eq!(
            offsets,
            [
                0, 0x20000, 0x40000, 0x60000, 0x80000, 0xa0000, 0xc0000, 0xe0000
            ]
        );
        assert_eq!(offsets[0] / 0x40000, offsets[1] / 0x40000);
    }

    #[test]
    fn x1600_boot0_is_a_single_slot_at_page_zero() {
        // One slot, physical page 0, 64-page (one eraseblock) capacity.
        assert_eq!(X1600_BOOT0.len(), 1);
        assert_eq!(X1600_BOOT0[0].start_page, 0);
        assert_eq!(X1600_BOOT0[0].length_pages, 64);
        assert_eq!(X1600_BOOT0[0].start_page * 2048, 0);
        assert_eq!(X1600_BOOT0[0].length_pages * 2048, 131072);
        assert!(platform_is_x1600(Boot0Platform::X1600));
        assert!(!platform_is_v851s(Boot0Platform::X1600));
    }

    #[test]
    fn x1600_boot0_rejects_oversized_bundle_and_wrong_page() {
        let path = std::env::temp_dir().join(alloc::format!("c2a-x1600-{}", std::process::id()));
        std::fs::write(&path, [0xff; 262144]).unwrap();
        let image = valid_x1600_boot0();
        let mut target = Target {
            image: OtaImageSection {
                ty: "boot0",
                name: "boot0",
                size: image.len() as u32,
                md5: "",
                crc: 0,
                offset: 0,
                data: &image,
                crc_fail: false,
                md5_fail: false,
            },
            mtd: MtdDevice {
                fd: SmallFd::open(path.to_str().unwrap()).unwrap(),
                info: MtdInfo {
                    kind: MTD_NANDFLASH,
                    size: 131072,
                    erasesize: 131072,
                    writesize: 2048,
                    oobsize: 128,
                    ..Default::default()
                },
                flash_offset: 0,
                // Regular-file fake: no MEMGETBADBLOCK ioctl (ENOTTY); this
                // test exercises the X1600 plan logic, not the bad-block
                // query. (The test was latently broken before the validator
                // work: the zero-byte image reached is_bad() and failed Io;
                // CI never caught it because cargo build does not compile
                // #[cfg(test)] modules.)
                query_bad_blocks: false,
            },
            blocks: Vec::new(),
            slots: Vec::new(),
        };
        // Valid X1600 boot0: single good slot at page 0, image fits one eraseblock.
        prepare_target(
            &mut target,
            FlashOptions {
                boot0: Some(Boot0Platform::X1600),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(target.slots, [0]);
        // Bundle larger than one eraseblock is rejected (X1600-specific limit).
        let big = [0u8; X1600_BOOT0_MAX + 1];
        target.image.data = &big;
        assert_eq!(
            prepare_target(&mut target, FlashOptions { boot0: Some(Boot0Platform::X1600), ..Default::default() }),
            Err(FlashError::ImageTooLarge)
        );
        // Wrong page size (not 2048) is rejected for X1600.
        target.image.data = &image;
        target.mtd.info.writesize = 512;
        assert_eq!(
            prepare_target(&mut target, FlashOptions { boot0: Some(Boot0Platform::X1600), ..Default::default() }),
            Err(FlashError::Geometry)
        );
        // Unsupported eraseblock size (not 131072) is rejected for X1600
        // (ChatGPT #45: enforce the supported geometry, not merely large-enough).
        target.mtd.info.writesize = 2048;
        target.mtd.info.erasesize = 65536;
        assert_eq!(
            prepare_target(&mut target, FlashOptions { boot0: Some(Boot0Platform::X1600), ..Default::default() }),
            Err(FlashError::Geometry)
        );
        // A NOR-framed bundle (the real-world brick) is rejected in preflight,
        // before any erase — even with valid geometry.
        target.mtd.info.erasesize = 131072;
        let nor = bricked_nor_boot0();
        target.image.data = &nor;
        assert_eq!(
            prepare_target(&mut target, FlashOptions { boot0: Some(Boot0Platform::X1600), ..Default::default() }),
            Err(FlashError::BadBoot0)
        );
        std::fs::remove_file(path).unwrap();
    }

    /// Synthetic but structurally VALID NAND-framed boot0 (16-byte dummy TPL +
    /// 32-byte SPL uImage payload), mirroring mk-nand-image.py's make_image().
    fn valid_x1600_boot0() -> Vec<u8> {
        let tpl = [0xa5u8; 16];
        let mut header = vec![0u8; X1600_HEADER_SIZE];
        header[0..4].copy_from_slice(&0x03040506u32.to_le_bytes());
        header[4..8].copy_from_slice(&0x55aa5502u32.to_le_bytes());
        header[8..12].copy_from_slice(&0xffff00aau32.to_le_bytes());
        header[8] = X1600_NAND_MEDIA;
        header[9] = crc7_bootrom(&tpl);
        header[10] = X1600_NAND_GEOM[0];
        header[11] = X1600_NAND_GEOM[1];
        header[12..14].copy_from_slice(&((X1600_HEADER_SIZE + tpl.len()) as u16).to_le_bytes());
        header[X1600_PARAMS_OFFSET..X1600_PARAMS_OFFSET + 4].copy_from_slice(b"INGE");
        header[14] = crc7_bootrom(&header[X1600_PARAMS_OFFSET..X1600_PARAMS_OFFSET + 0x100]);
        header[15] = crc7_bootrom(&header[0..15]);

        let spl_payload = [0x5au8; 32];
        let mut spl = vec![0u8; 64 + spl_payload.len()];
        spl[0..4].copy_from_slice(&0x27051956u32.to_be_bytes());
        spl[12..16].copy_from_slice(&(spl_payload.len() as u32).to_be_bytes());
        spl[16..20].copy_from_slice(&X1600_SPL_ADDRESS.to_be_bytes());
        spl[20..24].copy_from_slice(&X1600_SPL_ADDRESS.to_be_bytes());
        spl[28] = 17;
        spl[29] = 5;
        spl[30] = 5;
        spl[31] = 0;
        spl[64..].copy_from_slice(&spl_payload);
        // dcrc FIRST: the uImage hcrc covers the whole header INCLUDING the
        // stored dcrc field (only hcrc itself is zeroed for its own CRC).
        spl[24..28].copy_from_slice(&crc32_uimage(&spl_payload).to_be_bytes());
        let mut header_no_hcrc = vec![0u8; 64];
        header_no_hcrc[..4].copy_from_slice(&spl[..4]);
        header_no_hcrc[8..].copy_from_slice(&spl[8..64]);
        spl[4..8].copy_from_slice(&crc32_uimage(&header_no_hcrc).to_be_bytes());

        let mut image = header;
        image.extend_from_slice(&tpl);
        image.resize(X1600_SPL_OFFSET, 0xff);
        image.extend_from_slice(&spl);
        image
    }

    /// The exact header of the NOR-framed u-boot-flash.bin that bricked a test
    /// unit (media byte 0xaa, geometry ff ff), embedded verbatim as a negative
    /// regression fixture (ChatGPT #45): a real-world failure artifact, not a
    /// hypothetical malformed image.
    fn bricked_nor_boot0() -> Vec<u8> {
        let bricked_header: [u8; 16] = [
            0x06, 0x05, 0x04, 0x03, 0x02, 0x55, 0xaa, 0x55, 0xaa, 0x74, 0xff, 0xff, 0x68, 0x4d,
            0x54, 0x25,
        ];
        let mut image = Vec::from(bricked_header);
        image.resize(X1600_SPL_OFFSET, 0xff);
        image.extend_from_slice(&[0u8; 128]);
        image
    }

    #[test]
    fn x1600_boot0_validator_accepts_nand_framed_bundle() {
        let image = valid_x1600_boot0();
        assert_eq!(validate_x1600_nand_boot0(&image), Ok(()));
    }

    #[test]
    fn x1600_boot0_validator_rejects_the_bricked_nor_bundle() {
        assert_eq!(
            validate_x1600_nand_boot0(&bricked_nor_boot0()),
            Err(FlashError::BadBoot0)
        );
    }

    #[test]
    fn x1600_boot0_validator_rejects_mutations() {
        let base = valid_x1600_boot0();
        // Media byte flipped to NOR framing.
        let mut nor = base.clone();
        nor[8] = 0xaa;
        assert_eq!(validate_x1600_nand_boot0(&nor), Err(FlashError::BadBoot0));
        // One TPL byte corrupted -> payload CRC7 fails.
        let mut tpl_bad = base.clone();
        tpl_bad[X1600_HEADER_SIZE] ^= 0x01;
        assert_eq!(validate_x1600_nand_boot0(&tpl_bad), Err(FlashError::BadBoot0));
        // SPL payload truncated -> size no longer fills the image.
        let short = Vec::from(&base[..base.len() - 4]);
        assert_eq!(validate_x1600_nand_boot0(&short), Err(FlashError::BadBoot0));
        // SPL load address wrong.
        let mut addr_bad = base.clone();
        addr_bad[X1600_SPL_OFFSET + 16] ^= 0x01;
        assert_eq!(validate_x1600_nand_boot0(&addr_bad), Err(FlashError::BadBoot0));
    }
    #[test]
    fn nor_boot0_is_linear_without_platform_slots_or_badblock_queries() {
        let path = std::env::temp_dir().join(alloc::format!("c2a-nor-plan-{}", std::process::id()));
        std::fs::write(&path, [0xff; 256]).unwrap();
        let image = [1, 2, 3];
        let mut target = Target {
            image: OtaImageSection {
                ty: "boot0",
                name: "boot0",
                size: 3,
                md5: "",
                crc: 0,
                offset: 0,
                data: &image,
                crc_fail: false,
                md5_fail: false,
            },
            mtd: MtdDevice {
                fd: SmallFd::open(path.to_str().unwrap()).unwrap(),
                info: MtdInfo {
                    kind: MTD_NORFLASH,
                    size: 256,
                    erasesize: 128,
                    writesize: 1,
                    ..Default::default()
                },
                flash_offset: 0,
                query_bad_blocks: false,
            },
            blocks: Vec::new(),
            slots: Vec::new(),
        };
        // Even a matching NAND platform cannot select ROM replicas on NOR.
        prepare_target(
            &mut target,
            FlashOptions {
                boot0: Some(Boot0Platform::V851s),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(target.blocks, [0, 128]);
        assert!(target.slots.is_empty());
        assert_eq!(target.mtd.io_size(), 128);
        target.mtd.write_and_verify(0, &image).unwrap();
        assert_eq!(&std::fs::read(&path).unwrap()[..3], &image);
        target.image.data = &[0; 257];
        assert_eq!(
            prepare_target(&mut target, FlashOptions::default()),
            Err(FlashError::ImageTooLarge)
        );
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn ioctl_abi_uses_typed_target_libc_definitions() {
        assert_eq!(size_of::<MtdInfo>(), 32);
        assert_eq!(size_of::<EraseInfo>(), 8);
        assert_eq!(MEMGETINFO, libc::_IOR::<MtdInfo>(b'M' as u32, 1));
        assert_eq!(MEMERASE, libc::_IOW::<EraseInfo>(b'M' as u32, 2));
        assert_eq!(MEMGETBADBLOCK, libc::_IOW::<i64>(b'M' as u32, 11));
    }
}
