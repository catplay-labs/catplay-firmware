#!/usr/bin/env python3
"""Start AK3918AV130 mainline U-Boot through the Anyka BootROM USB protocol.

The 2c91:0a00 recovery device presents two SCSI LUNs.  It is not a usable
disk: vendor command 0xf1 is transported with Linux SG_IO.  This program
starts a TPL with its built-in 64 MiB DDR2 profile, then mainline U-Boot from RAM.
Use boot-mainline with a recovery fitImage or with read-only NOR staging.

Nothing is written to SPI flash.  A reset/power cycle discards all changes.
"""

from __future__ import annotations

import argparse
import ctypes
import errno
import os
from pathlib import Path
import struct
import sys
import time


VID = 0x2C91
PID = 0x0A00
MAINLINE_FIT_ADDR = 0x81800000
MAINLINE_STACK_BOTTOM = 0x82fe0000
MAINLINE_UBOOT_ADDR = 0x83000000
MAINLINE_UBOOT_LIMIT = 0x83200000
TPL_ADDR = 0x48000400
TPL_UBOOT_ENTRY = TPL_ADDR + 4
TPL_PARAMS_ADDR = 0x48000800
TPL_MAGIC = b"AKTPL002"
TPL_RETURN_DELAY = 0.25
TIMER_TICKS_PER_US = 12
DEFAULT_TPL = Path(__file__).with_name("anyka-recovery-tpl.bin")

SG_IO = 0x2285
SG_DXFER_NONE = -1
SG_DXFER_TO_DEV = -2
SG_DXFER_FROM_DEV = -3
SG_INFO_OK_MASK = 0x1

FDT_MAGIC = 0xD00DFEED


class UnbrickError(RuntimeError):
    pass


class ScsiError(UnbrickError):
    def __init__(self, message: str, transport_lost: bool = False):
        super().__init__(message)
        self.transport_lost = transport_lost


class SgIoHdr(ctypes.Structure):
    _fields_ = [
        ("interface_id", ctypes.c_int),
        ("dxfer_direction", ctypes.c_int),
        ("cmd_len", ctypes.c_ubyte),
        ("mx_sb_len", ctypes.c_ubyte),
        ("iovec_count", ctypes.c_ushort),
        ("dxfer_len", ctypes.c_uint),
        ("dxferp", ctypes.c_void_p),
        ("cmdp", ctypes.c_void_p),
        ("sbp", ctypes.c_void_p),
        ("timeout", ctypes.c_uint),
        ("flags", ctypes.c_uint),
        ("pack_id", ctypes.c_int),
        ("usr_ptr", ctypes.c_void_p),
        ("status", ctypes.c_ubyte),
        ("masked_status", ctypes.c_ubyte),
        ("msg_status", ctypes.c_ubyte),
        ("sb_len_wr", ctypes.c_ubyte),
        ("host_status", ctypes.c_ushort),
        ("driver_status", ctypes.c_ushort),
        ("resid", ctypes.c_int),
        ("duration", ctypes.c_uint),
        ("info", ctypes.c_uint),
    ]


LIBC = ctypes.CDLL(None, use_errno=True)
LIBC.ioctl.argtypes = [ctypes.c_int, ctypes.c_ulong, ctypes.c_void_p]
LIBC.ioctl.restype = ctypes.c_int


def number(value: str) -> int:
    try:
        return int(value, 0)
    except ValueError as exc:
        raise argparse.ArgumentTypeError(f"invalid number: {value}") from exc


def align_up(value: int, alignment: int) -> int:
    return (value + alignment - 1) & -alignment


SCSI_GENERIC_CLASS = Path("/sys/class/scsi_generic")


def scsi_usb_device(entry: Path) -> Path | None:
    device = (entry / "device").resolve()
    return next(
        (
            parent for parent in (device, *device.parents)
            if (parent / "idVendor").is_file() and (parent / "idProduct").is_file()
        ),
        None,
    )


def find_sg_devices(
    vid: int = VID,
    pid: int = PID,
    *,
    usb_bus: int | None = None,
    scsi_class: Path = SCSI_GENERIC_CLASS,
) -> list[Path]:
    found: list[Path] = []
    for entry in sorted(scsi_class.glob("sg*")):
        try:
            device = scsi_usb_device(entry)
            if device is None:
                continue
            identity = (
                int((device / "idVendor").read_text(), 16),
                int((device / "idProduct").read_text(), 16),
            )
            if identity == (vid, pid) and (
                usb_bus is None or int((device / "busnum").read_text()) == usb_bus
            ):
                found.append(Path("/dev") / entry.name)
        except (OSError, ValueError):
            continue
    return found


class AnykaSg:
    IDENTIFY_CDB = bytes.fromhex("f1 01 41 4e 59 4b 41 20 49 6e 63 2e 00 00 00 00")
    SIGNATURES = (b"ANYKA DESIGNE", b"ANYKA SECURE ")

    def __init__(self, path: Path):
        self.path = path
        try:
            self.fd = os.open(path, os.O_RDWR | os.O_CLOEXEC)
        except OSError as exc:
            if exc.errno in (errno.EACCES, errno.EPERM):
                raise UnbrickError(
                    f"no permission to open {path}; run as root or grant access with udev"
                ) from exc
            raise UnbrickError(f"cannot open {path}: {exc}") from exc

    def close(self) -> None:
        if self.fd >= 0:
            os.close(self.fd)
            self.fd = -1

    def __enter__(self) -> "AnykaSg":
        return self

    def __exit__(self, *_args: object) -> None:
        self.close()

    def command(self, cdb: bytes, *, data_out: bytes | None = None,
                data_in: int = 0, timeout_ms: int = 60_000) -> bytes:
        if len(cdb) != 16:
            raise ValueError("Anyka CDB must be exactly 16 bytes")
        if data_out is not None and data_in:
            raise ValueError("SCSI transfer cannot be input and output simultaneously")

        cdb_buffer = ctypes.create_string_buffer(cdb, len(cdb))
        sense = ctypes.create_string_buffer(64)
        data_buffer: ctypes.Array[ctypes.c_char] | None = None
        direction = SG_DXFER_NONE
        transfer_length = 0
        if data_out is not None:
            data_buffer = ctypes.create_string_buffer(data_out, len(data_out))
            direction = SG_DXFER_TO_DEV
            transfer_length = len(data_out)
        elif data_in:
            data_buffer = ctypes.create_string_buffer(data_in)
            direction = SG_DXFER_FROM_DEV
            transfer_length = data_in

        header = SgIoHdr()
        header.interface_id = ord("S")
        header.dxfer_direction = direction
        header.cmd_len = len(cdb)
        header.mx_sb_len = len(sense)
        header.dxfer_len = transfer_length
        header.dxferp = ctypes.addressof(data_buffer) if data_buffer is not None else 0
        header.cmdp = ctypes.addressof(cdb_buffer)
        header.sbp = ctypes.addressof(sense)
        header.timeout = timeout_ms
        result = LIBC.ioctl(self.fd, SG_IO, ctypes.byref(header))
        if result < 0:
            error = ctypes.get_errno()
            raise ScsiError(
                f"SG_IO on {self.path} failed: {os.strerror(error)}",
                transport_lost=error in (errno.EIO, errno.ENODEV, errno.ETIMEDOUT),
            )
        if (header.info & SG_INFO_OK_MASK) or header.status or header.host_status or header.driver_status:
            sense_data = bytes(sense.raw[:header.sb_len_wr]).hex(" ")
            raise ScsiError(
                f"SG_IO status={header.status:#x}, host={header.host_status:#x}, "
                f"driver={header.driver_status:#x}, sense={sense_data or '-'}",
                transport_lost=not header.status and bool(header.host_status or header.driver_status),
            )
        if data_buffer is None:
            return b""
        received = transfer_length - max(header.resid, 0)
        return bytes(data_buffer.raw[:received])

    def identify(self) -> bytes:
        # The ROM identify handler sends exactly 13 bytes; do not over-read.
        response = self.command(self.IDENTIFY_CDB, data_in=13)
        if not any(response.startswith(signature) for signature in self.SIGNATURES):
            raise ScsiError(f"unexpected Anyka identify response: {response[:32]!r}")
        return response

    @staticmethod
    def memory_cdb(address: int, length: int, first: bool) -> bytes:
        cdb = bytearray(16)
        # H322LS_Massboot from bootrom-32k.bin implements 0x3f as the RAM
        # download command. USBTransc.dll also contains a newer/secure 0x4f
        # path, but that command is not present in this AV130 BootROM.
        cdb[0:2] = b"\xf1\x3f"
        struct.pack_into("<I", cdb, 5, address)
        struct.pack_into("<I", cdb, 9, length)
        cdb[13] = 0x68 if first else 0
        return bytes(cdb)

    @staticmethod
    def execute_cdb(address: int) -> bytes:
        cdb = bytearray(16)
        cdb[0:2] = b"\xf1\x9f"
        struct.pack_into("<I", cdb, 5, address)
        return bytes(cdb)

    def read_memory(self, address: int, length: int) -> bytes:
        cdb = bytearray(self.memory_cdb(address, length, False))
        cdb[1] = 0x7F
        return self.command(bytes(cdb), data_in=length, timeout_ms=2_000)

    def write_memory(self, address: int, data: bytes) -> None:
        for offset in range(0, len(data), 0x1000):
            chunk = data[offset:offset + 0x1000]
            transfer = chunk + b"\xff" * (align_up(len(chunk), 64) - len(chunk))
            cdb = self.memory_cdb(address + offset, len(transfer), offset == 0)
            self.command(cdb, data_out=transfer)

    def execute(self, address: int) -> None:
        self.command(self.execute_cdb(address), timeout_ms=5_000)


def select_device(
    explicit: Path | None, vid: int, pid: int, usb_bus: int | None,
) -> tuple[AnykaSg, bytes]:
    # USB enumeration can complete before usb-storage publishes the SCSI LUNs.
    deadline = time.monotonic() + 10
    while True:
        candidates = [explicit] if explicit else find_sg_devices(vid, pid, usb_bus=usb_bus)
        if candidates:
            break
        if time.monotonic() >= deadline:
            raise UnbrickError(f"no /dev/sg* device found for USB {vid:04x}:{pid:04x} (bus {usb_bus})")
        time.sleep(0.1)
    errors: list[str] = []
    for candidate in candidates:
        assert candidate is not None
        transport: AnykaSg | None = None
        try:
            transport = AnykaSg(candidate)
            identity = transport.identify()
            return transport, identity
        except UnbrickError as exc:
            errors.append(f"{candidate}: {exc}")
            if transport is not None:
                transport.close()
    raise UnbrickError("no responding Anyka recovery LUN:\n  " + "\n  ".join(errors))


def build_tpl_upload(tpl: bytes) -> tuple[bytes, int]:
    if len(tpl) != TPL_PARAMS_ADDR - TPL_ADDR or tpl[8:16] != TPL_MAGIC:
        raise UnbrickError("Invalid Anyka recovery TPL (requires built-in DDR profile ABI v2)")
    delay_us, = struct.unpack_from("<I", tpl, 16)
    if not delay_us or delay_us * TIMER_TICKS_PER_US > 0xFFFFFFFF:
        raise UnbrickError("Invalid Anyka TPL built-in DDR delay")
    # SRAM after the binary holds only status and elapsed ticks, never a table.
    return tpl + bytes(8), delay_us


def train_ddr(device: AnykaSg, upload: bytes, delay_us: int) -> None:
    device.write_memory(TPL_ADDR, upload)
    device.execute(TPL_ADDR)
    # The ROM sends SCSI status before invoking TPL. A premature CBW can
    # arrive before its bulk OUT handler finishes acknowledging EXEC.
    time.sleep(TPL_RETURN_DELAY + delay_us / 1_000_000)
    result = device.read_memory(TPL_PARAMS_ADDR, 8)
    if len(result) != 8:
        raise UnbrickError("Incomplete Anyka TPL training status")
    status, ticks = struct.unpack("<II", result)
    if status != 1 or ticks < delay_us * TIMER_TICKS_PER_US:
        raise UnbrickError(f"Anyka TPL DDR training failed (status={status}, ticks={ticks})")
    print(f"[*] Anyka TPL returned to BootROM after DDR training ({ticks} delay ticks)", flush=True)


def add_device_options(parser: argparse.ArgumentParser) -> None:
    device = parser.add_mutually_exclusive_group()
    device.add_argument("--device", type=Path, help="explicit /dev/sgN (otherwise auto-detect)")
    device.add_argument("--usb-bus", type=int, help="limit auto-detection to this USB bus")
    parser.add_argument("--vid", type=number, default=VID)
    parser.add_argument("--pid", type=number, default=PID)


def make_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    probe = commands.add_parser("probe", help="identify a recovery LUN without writing target state")
    add_device_options(probe)

    mainline = commands.add_parser("boot-mainline", help="start mainline U-Boot from DDR")
    loader = mainline.add_mutually_exclusive_group(required=True)
    loader.add_argument("--u-boot", type=Path, help="Anyka U-Boot proper for RAM recovery")
    loader.add_argument("--spl", type=Path, help="Anyka raw SPL for NOR staging")
    image = mainline.add_mutually_exclusive_group(required=True)
    image.add_argument("--kernel", type=Path, help="recovery fitImage to upload to DDR")
    image.add_argument("--staging", action="store_true", help="boot the existing image from NOR")
    add_device_options(mainline)
    mainline.add_argument("--tpl", type=Path, default=DEFAULT_TPL)

    return parser


def run(args: argparse.Namespace) -> None:
    if args.command == "probe":
        device, identity = select_device(args.device, args.vid, args.pid, args.usb_bus)
        with device:
            printable = identity.split(b"\0", 1)[0].decode("ascii", "replace")
            print(f"{device.path}: {printable!r}")
        return

    if args.staging != (args.spl is not None):
        raise UnbrickError("Use --spl with --staging, or --u-boot with --kernel")
    boot_mainline(
        args.spl if args.staging else args.u_boot, args.kernel, args.usb_bus, device_path=args.device,
        vid=args.vid, pid=args.pid, tpl=args.tpl,
    )


def boot_mainline(
    uboot: Path, fit: Path | None, usb_bus: int | None, *,
    device_path: Path | None = None, vid: int = VID, pid: int = PID,
    tpl: Path = DEFAULT_TPL,
) -> tuple[int, tuple[int, ...]]:
    """Upload proper with a RAM FIT, or production SPL for NOR staging."""
    bootloader = uboot.read_bytes()
    if not 4 <= len(bootloader) <= MAINLINE_UBOOT_LIMIT - MAINLINE_UBOOT_ADDR:
        raise UnbrickError("Invalid mainline U-Boot size")
    if fit is not None:
        fit_data = fit.read_bytes()
        if not 40 <= len(fit_data) <= MAINLINE_STACK_BOTTOM - MAINLINE_FIT_ADDR:
            raise UnbrickError("FIT exceeds the available DDR window")
        if struct.unpack_from(">I", fit_data)[0] != FDT_MAGIC:
            raise UnbrickError("Recovery image has no FIT header")

    upload, delay_us = build_tpl_upload(tpl.read_bytes())
    device, _identity = select_device(device_path, vid, pid, usb_bus)
    with device:
        usb = scsi_usb_device(SCSI_GENERIC_CLASS / device.path.name)
        if usb is None:
            raise UnbrickError(f"USB port for {device.path} could not be identified")
        bus = int((usb / "busnum").read_text())
        ports = tuple(int(port) for port in (usb / "devpath").read_text().split("."))
        train_ddr(device, upload, delay_us)
        if fit is not None:
            device.write_memory(MAINLINE_FIT_ADDR, fit_data)
        device.write_memory(MAINLINE_UBOOT_ADDR, bootloader)
        stage = "SPL (NOR FIT)" if fit is None else "U-Boot proper (RAM FIT)"
        print(f"[*] BootROM exec Anyka {stage} @ 0x{MAINLINE_UBOOT_ADDR:08x}", flush=True)
        try:
            device.execute(TPL_UBOOT_ENTRY)
        except ScsiError as exc:
            if not exc.transport_lost:
                raise
    return bus, ports


def main() -> int:
    try:
        run(make_parser().parse_args())
        return 0
    except (UnbrickError, OSError) as exc:
        print(f"error: {exc}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
