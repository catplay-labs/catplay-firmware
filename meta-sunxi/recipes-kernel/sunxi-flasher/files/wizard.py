#!/usr/bin/env -S pipx run
# /// script
# requires-python = ">=3.12"
# dependencies = [
#     "pyusb>=1.2",
#     "pylibfdt",
#     "paramiko>=3.0",
#     "cryptography>=41",
# ]
# ///
# The steps run as subprocesses of this interpreter, so the dependencies of all
# of them are listed here.
"""Enter FEL, boot recovery, and flash firmware."""

from __future__ import annotations

import argparse
import os
import shlex
import subprocess
import sys
from pathlib import Path

PRESETS = {
    "wooboobox": "192.168.1.101",
    "carlinkit": "192.168.50.100",
    "carlinkit6238": "192.168.50.100",
}

def parse_args(argv: list[str] | None = None) -> argparse.Namespace:
    bundle_dir = Path(__file__).resolve().parent.parent
    default_machine = next(
        (machine for machine in ("v821b-rtl8733bs", "v821b-aic8800d80", "v553-aic8800d80", "v851s3-aic8800d80", "ak3918av130-aic8800d80")
         if any((bundle_dir / (machine + suffix)).is_file()
                for suffix in ("-recov.fitImage", "-u-boot-fel.egon.bin", "-u-boot-proper.bin"))),
        "v851s3-aic8800d80",
    )
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--preset", choices=PRESETS, default="carlinkit",
                   help="Stock device preset (default: carlinkit). Used only to find IP address for first flash")
    p.add_argument("--machine", help=f"Machine used for default artifact paths (bundle: {default_machine})")
    p.add_argument("--platform", choices=("v821", "v851", "anyka"), help="Boot platform inferred from the machine by default")
    p.add_argument("--usb-bus", type=int, help="USB bus of the Anyka BootROM and recovery gadget")
    firmware = p.add_mutually_exclusive_group()
    firmware.add_argument("--fw", help="Local c2aflash firmware (default: <machine>.c2aflash in bundle, if present)")
    firmware.add_argument("--ota", nargs="?", const="", metavar="FILE",
                   help="Flash OTA instead of --fw (default: <machine>.c2aota in bundle, if present)")
    p.add_argument("--keep-persist", action="store_true", help="Preserve persist when flashing OTA")
    p.add_argument("--already-fel", action="store_true", help="Skip entering FEL")
    p.add_argument("--already-recov", action="store_true", help="Skip entering FEL and booting recovery")
    p.add_argument("--refresh", action="store_true", help="Enter FEL via USB vendor request")
    p.add_argument("--no-flash", action="store_true", help="Only boot recovery")
    stage = p.add_mutually_exclusive_group()
    stage.add_argument("--staging", action="store_true", help="Boot the staged SPL that reads the kernel FIT from flash")
    stage.add_argument("--staging-proper", action="store_true", help="Boot the FEL SPL, then U-Boot proper reading the kernel FIT from flash")
    p.add_argument("--spl", help="FEL SPL (default: <machine>-u-boot-fel.egon.bin in bundle)")
    p.add_argument("--kernel", help="Recovery FIT (default: <machine>-recov.fitImage in bundle)")
    p.add_argument("--uboot", help="U-Boot proper (default: <machine>-u-boot-proper.bin in bundle)")
    p.add_argument("--staging-egon", help="Staging SPL (default: <machine>-u-boot-staging.egon.bin in bundle)")
    p.add_argument("--staging-uboot", help="Staging U-Boot (default: <machine>-u-boot-staging-proper.bin in bundle)")
    p.add_argument("--staging-spl", help="Anyka staging SPL (default: <machine>-u-boot-staging-spl.bin)")
    p.add_argument("--extra-bootargs", default="", help="Append kernel arguments to the recovery FIT")
    p.add_argument("--confirm", action="store_true", help="Wait for confirmation before every step")
    args = p.parse_args(argv)
    if args.already_recov and (args.staging or args.staging_proper):
        p.error("--already-recov cannot be combined with --staging or --staging-proper")
    if args.machine is None:
        args.machine = "ak3918av130-aic8800d80" if args.platform == "anyka" else default_machine
    if args.platform is None:
        if args.machine.startswith("ak3918"):
            args.platform = "anyka"
        else:
            args.platform = "v821" if args.machine.startswith("v821") else "v851"
    if args.staging_spl and args.platform != "anyka":
        p.error("--staging-spl is only supported on Anyka")
    if args.staging_spl and not args.staging:
        p.error("--staging-spl requires --staging")
    if args.platform == "anyka":
        if args.staging_proper:
            p.error("Anyka NOR staging uses --staging with SPL; proper is for RAM recovery")
        if args.staging or args.staging_proper:
            args.no_flash = True
    elif args.usb_bus is not None:
        p.error("--usb-bus is only supported on Anyka")
    if args.usb_bus is not None and args.usb_bus < 1:
        p.error("--usb-bus must be positive")
    machine = args.machine.removesuffix("-recov") if args.platform == "anyka" else args.machine
    requested_format = "fw" if args.fw is not None else "ota" if args.ota is not None else None
    for field, suffix in (
        ("spl", "-u-boot-fel.egon.bin"),
        ("kernel", "-recov.fitImage"),
        ("uboot", "-u-boot-proper.bin"),
        ("staging_egon", "-u-boot-staging.egon.bin"),
        ("staging_uboot", "-u-boot-staging-proper.bin"),
        ("staging_spl", "-u-boot-staging-spl.bin"),
        ("fw", ".c2aflash"),
        ("ota", ".c2aota"),
    ):
        if getattr(args, field) is None or (field == "ota" and args.ota == ""):
            path = bundle_dir / (machine + suffix)
            if field in ("fw", "ota") and not path.is_file():
                setattr(args, field, None)
            else:
                setattr(args, field, str(path))
    args.flash_format = requested_format or ("ota" if args.ota else "fw" if args.fw else None)
    if requested_format and not getattr(args, requested_format) and not args.no_flash:
        p.error(f"No default {requested_format} image found; supply --{requested_format} FILE")
    if args.platform == "anyka" and not args.no_flash and args.flash_format is None:
        p.error("No Anyka firmware image found; supply --fw FILE, --ota FILE or use --no-flash")
    if args.keep_persist and not args.no_flash and args.flash_format != "ota":
        p.error("--keep-persist requires OTA firmware")
    return args


def run_step(script: str, argv: list[str], confirm: bool) -> int:
    path_options = {
        "recov.py": {"--fel-spl", "--u-boot", "--kernel", "--staging-egon", "--staging-spl"},
        "flash.py": {"--fw", "--ota"},
    }.get(script, set())
    argv = [os.path.relpath(value) if index > 0 and argv[index - 1] in path_options else value
            for index, value in enumerate(argv)]
    command = [sys.executable, str(Path(__file__).resolve().parent / script), *argv]
    display_command = [Path(sys.executable).name, os.path.relpath(command[1]), *argv]
    print(f"[*] {shlex.join(display_command)}", flush=True)

    # Loop to retry on invalid input
    while confirm:
        confirm_res = input("[*] Execute step? [Yes/no/skip] ")[:1].lower()
        if confirm_res == "y" or confirm_res == "":
            break
        elif confirm_res == "n":
            print("[!] Cancelled", file=sys.stderr)
            return 130
        elif confirm_res == "s":
            print("[!] Skipped", file=sys.stderr)
            return 0

    rc = subprocess.run(command).returncode
    if rc != 0:
        print(f"[!] Step failed with exit code {rc}", file=sys.stderr)
    return rc if rc >= 0 else 128 - rc


def main(argv: list[str] | None = None) -> int:
    args = parse_args(argv)
    print(r"""
               /\
              /  \
             /____\
            /(o_o )\
           /  /|\   \
          /  / | \   \
             / |\
            /  | \__
           /   |    \__
          /    |       /\_/\
               |      ( o.o )
               |       > ^ <
              / \     /   \
             /   \   /_____\

    THE WIZARD WILL NOW INSTALL YOUR SOFTWARE
    """)
    try:
        if not args.already_recov and not args.already_fel:
            if args.refresh:
                reboot_args = ["--mode", "vendor_request", "--platform", args.platform]
                rc = run_step("reboot2recovery.py", reboot_args, args.confirm)
            elif args.platform == "anyka":
                rc = run_step(
                    "reboot2recovery.py",
                    [
                        "--mode", "ultra_exploit", "--platform", "anyka",
                        "--early-host", PRESETS[args.preset],
                    ],
                    args.confirm
                )
            elif args.platform == "v821":
                rc = run_step("cpbox2fel.py", [args.preset], args.confirm)
            else:
                rc = 0
            if rc != 0:
                return rc

        if not args.already_recov:
            argv = ["--platform", args.platform]
            if args.extra_bootargs:
                argv.append(f"--extra-bootargs={args.extra_bootargs}")
            if args.platform == "anyka":
                if args.usb_bus is not None:
                    argv.extend(["--usb-bus", str(args.usb_bus)])
                if args.staging:
                    argv.extend(["--staging", "--staging-spl", args.staging_spl])
                else:
                    argv.extend(["--u-boot", args.uboot, "--kernel", args.kernel])
            elif args.staging:
                argv.extend(["--staging", "--staging-egon", args.staging_egon])
            elif args.staging_proper:
                argv.extend([
                    "--staging-proper",
                    "--fel-spl", args.spl,
                    "--u-boot", args.staging_uboot,
                ])
            else:
                argv.extend(["--fel-spl", args.spl, "--u-boot", args.uboot, "--kernel", args.kernel])
            rc = run_step("recov.py", argv, args.confirm)
            if rc != 0:
                return rc
        if not args.no_flash and args.flash_format:
            firmware = ["--" + args.flash_format, getattr(args, args.flash_format)]
            if args.keep_persist:
                firmware.append("--keep-persist")
            rc = run_step("flash.py", ["--host", "192.168.51.2", *firmware], args.confirm)
            return rc
        return 0
    except KeyboardInterrupt:
        print("cancelled", file=sys.stderr)
        return 130
    except OSError as error:
        print(f"error: {error}", file=sys.stderr)
        return 1
    except ValueError as error:
        print(f"error: {error}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
