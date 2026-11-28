#!/usr/bin/env -S pipx run
# /// script
# requires-python = ">=3.12"
# dependencies = [
#     "paramiko>=3.0",
#     "cryptography>=41",
# ]
# ///
from __future__ import annotations

import argparse
import socket
import time
from pathlib import Path

import uploader

def _positive_int(value: str) -> int:
    result = int(value)
    if result <= 0:
        raise argparse.ArgumentTypeError("must be positive")
    return result


def parse_args(argv: list[str] | None = None) -> argparse.Namespace:
    p = argparse.ArgumentParser(description="Upload and flash c2aflash or OTA firmware via SSH")
    p.add_argument("--host", required=True, help="Target device IP/hostname")
    firmware = p.add_mutually_exclusive_group()
    firmware.add_argument("--fw", default="fw.bin", help="Local legacy c2aflash firmware")
    firmware.add_argument("--ota", nargs="?", metavar="FILE",
                          const=str(Path(__file__).resolve().parent.parent / "x1600-aic8800d80.c2aota"),
                          help="Local OTA image (default: x1600-aic8800d80.c2aota in bundle)")
    p.add_argument("--keep-persist", action="store_true", help="Preserve persist when flashing OTA")
    p.add_argument("--staging", action="store_true", help="OTA: preserve the first-stage bootloader")
    p.add_argument("--online-timeout", type=_positive_int, default=60,
                   help="Seconds to wait for recovery SSH (default: 60)")
    p.add_argument(
        "--backup-dir",
        type=Path,
        default=Path("."),
        help="Directory where backup_<timestamp>.bin will be saved",
    )
    args = p.parse_args(argv)
    if args.ota is None and (args.keep_persist or args.staging):
        p.error("--keep-persist and --staging require --ota")
    return args


def wait_for_online(host: str, timeout: int) -> int:
    print(f"[*] Waiting for SSH at {host}:22 ({timeout}s timeout)")
    deadline = time.monotonic() + timeout
    while True:
        remaining = deadline - time.monotonic()
        if remaining <= 0:
            print(f"[!] Timeout waiting for SSH at {host}:22")
            return 1
        try:
            with socket.create_connection((host, 22), timeout=min(3, remaining)):
                return 0
        except OSError:
            time.sleep(max(0, min(1, deadline - time.monotonic())))


def run_step(argv: list[str]) -> int:
    print(f"[*] uploader {' '.join(argv)}")
    rc = uploader.main(argv)
    if rc != 0:
        print(f"[!] Step failed with exit code {rc}")
    return rc


def main(argv: list[str] | None = None) -> int:
    args = parse_args(argv)
    firmware_path = args.ota if args.ota is not None else args.fw
    if not Path(firmware_path).is_file():
        print(f"[!] Firmware image not found: {firmware_path}")
        return 1
    rc = wait_for_online(args.host, args.online_timeout)
    if rc != 0:
        return rc
    pre_steps: list[list[str]] = []
    if args.ota is None:
        timestamp = int(time.time())
        args.backup_dir.mkdir(parents=True, exist_ok=True)
        backup_path = args.backup_dir / f"backup_{timestamp}.bin"
        pre_steps = [
            ["--host", args.host, "--exec-cmd", "rm -rf /tmp/backup.bin"],
            ["--host", args.host, "--exec-cmd", "carlinkit_otalib backup /tmp/backup.bin"],
            ["--host", args.host, "--download", str(backup_path), "/tmp/backup.bin"],
            ["--host", args.host, "--exec-cmd", "rm -rf /tmp/backup.bin"],
        ]
    command = "carlinkit_otalib " + ("ota" if args.ota is not None else "flash") + " /tmp/fw.bin"
    if args.keep_persist:
        command += " --keep-persist"
    if args.staging:
        command += " --staging"
    # Best-effort legacy cleanup before writing persist.
    # --keep-persist does not write persist, so its live mount can remain.
    if not args.keep_persist:
        command = "umount /persist 2>/dev/null || true; " + command
    post_steps = [
        ["--host", args.host, "/tmp/fw.bin", firmware_path],
        ["--host", args.host, "--exec-cmd", command + " && (sleep 2 && reboot &)"],
    ]
    for step in pre_steps + post_steps:
        rc = run_step(step)
        if rc != 0:
            return rc
    print("[+] Flash sequence finished successfully")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
