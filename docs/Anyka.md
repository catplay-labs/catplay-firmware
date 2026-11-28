# Anyka AK3918AV130

This port targets dongles based on the Anyka AK3918AV130 with 64 MiB RAM,
SPI-NOR flash and an AIC8800D80 radio. The firmware machine is
`ak3918av130-aic8800d80`. Use a bundle built for this hardware; a product name
alone is not enough to identify the PCB inside a dongle.

## Known limitations

- **Firmware backup and restore are not currently supported.** Do not expect
  the wizard to save the vendor firmware or provide a way back to it.
- **The MFi chip does not currently respond.** Its presence on the PCB and its
  `3959` marking have been confirmed, but there are currently no signs of life
  or successful communication with it. Before the first use in a car, manually
  provision the certificate in `/persist` using the
  [manual certificate provisioning procedure](Certificate.md). Flashing CatPlay alone does not
  complete this step.
- **Recovery from a bad flash is more limited than on the other platforms.**
  The Anyka BootROM cannot be armed for USB recovery (called FEL by the wizard)
  through an RTC flag. It can be entered through a boot GPIO or by wiping the
  first SPI-NOR sector. No known variant of this PCB exposes the GPIO as an
  external FEL button like the one on some V821 dongles. A misflash that leaves
  the device unable to boot or enter USB recovery therefore carries a higher
  risk of a permanent brick; do not assume that reconnecting USB will recover it.
- **The first installation of CatPlay is strictly Linux-native.** The BootROM
  loader uses Linux SCSI generic devices (`/dev/sg*`) and `SG_IO`. The supplied
  process does not support Windows or macOS hosts.

## Flashing wizard

Keep the dongle connected directly to the Linux PC over USB throughout the
process. The initial vendor-firmware step also requires a Wi-Fi connection to
the dongle; the later recovery and flashing steps use USB.

### Prepare the host and bundle

Use Python 3.12 or newer. On Debian or Ubuntu, install the host dependencies:

```console
$ sudo apt install pipx libusb-1.0-0 usbutils
$ sudo modprobe sg
```

The scripts declare their Python dependencies and `pipx run` installs them on
first use. While the PC still has Internet access, unpack the Anyka firmware
bundle, enter its `tools/` directory and prepare the environment:

```console
$ cd tools/
$ pipx run wizard.py --help
```

USB access and read/write access to the dongle's `/dev/sg*` nodes are required.
Configure suitable udev permissions, or run the wizard as root. If using root,
prepare that environment while Internet access is still available too:

```console
$ sudo "$(command -v pipx)" run wizard.py --help
```

The examples below assume that device permissions are already configured. If
needed, replace `pipx run` with `sudo "$(command -v pipx)" run`.

Use a complete bundle containing the recovery FIT, U-Boot proper,
`tools/anyka-recovery-tpl.bin` and the `.c2aota` image. Keep the bundle directory
layout intact. The wizard normally detects Anyka from these files; the examples
select `--platform anyka` explicitly.

### First installation over vendor firmware

> [!WARNING]
> Entering BootROM from vendor firmware is destructive: the current helper
> zeroes the vendor bootloader partition (`/dev/mtdblock0`) and reboots.
> This is not a temporary RTC recovery flag. Once this step succeeds, the
> original firmware will no longer boot; complete the CatPlay installation.

1. Connect the dongle to the PC's USB port and let the vendor firmware boot.
2. Connect the PC's Wi-Fi to the dongle's hotspot. Confirm that its web interface
   is reachable at the address selected by the preset below **before** starting
   the wizard. The current helper checks HTTP immediately; it does not wait for
   you to switch Wi-Fi networks.
3. Run the command matching the vendor web interface address:

| Preset | Vendor address | Command |
| --- | --- | --- |
| `carlinkit` (default) | `192.168.50.100` | `pipx run wizard.py --platform anyka --preset carlinkit` |
| `wooboobox` | `192.168.1.101` | `pipx run wizard.py --platform anyka --preset wooboobox` |

These presets only select the vendor IP address; they do not select different
Anyka hardware or use the V821 CPBox OTA procedure.

The wizard then performs this sequence:

```text
Vendor firmware reachable over Wi-Fi
  -> HTTP request: zero vendor bootloader partition and reboot
  -> Anyka BootROM USB device (2c91:0a00)
  -> load DDR setup, U-Boot and recovery FIT into RAM over USB
  -> recovery USB network gadget (0525:a4a1)
  -> wait for SSH at 192.168.51.2
  -> upload the bundled .c2aota and run carlinkit_otalib ota
  -> reboot into CatPlay
```

The recovery USB network must be configured on the PC so that `192.168.51.2` is
reachable. Use DHCP on the new USB network interface. If it is not configured
automatically, configure it in the host network manager; the wizard does not
configure the host interface. An SSH timeout at this stage is a reason to check
the USB network before retrying with `--already-recov`.

The wizard automatically prefers the bundled `.c2aota` when both firmware
formats are present. The examples use this default. Do not use `--fw` as a
backup workaround; it selects the legacy whole-flash backup path.

### Refresh a device already running CatPlay

Connect it over USB and run:

```console
$ pipx run wizard.py --platform anyka --refresh --keep-persist
```

This uses the CatPlay USB vendor request to enter BootROM, then boots recovery
and flashes the OTA. `--keep-persist` preserves `/persist`, including the
manually provisioned certificate. Omitting it allows the OTA to replace
`/persist`, so provision the certificate again before using the dongle in a car.

### Continue when already in BootROM or recovery

If `lsusb` shows the Anyka BootROM device `2c91:0a00`, skip the vendor-firmware
step and load recovery before flashing:

```console
$ pipx run wizard.py --platform anyka --already-fel
```

Here `--already-fel` means **already in Anyka BootROM USB recovery**, not
Allwinner FEL. It does not put the dongle into that mode.

If recovery is already running and reachable at `192.168.51.2`, skip loading it:

```console
$ pipx run wizard.py --platform anyka --already-recov
```

Add `--keep-persist` when continuing an update that should preserve an existing
CatPlay `/persist`.

### Boot recovery without installing an image

From BootROM:

```console
$ pipx run wizard.py --platform anyka --already-fel --no-flash
```

From a running CatPlay installation:

```console
$ pipx run wizard.py --platform anyka --refresh --no-flash
```

> [!WARNING]
> `--no-flash` skips only the final firmware installation. On vendor firmware,
> running it without `--already-fel` still triggers the destructive bootloader
> wipe described above. It is not a safe trial run of the first installation.

## After flashing

The device reboots into CatPlay. Its Wi-Fi networks are `C2A_AP` and `C2A_P2P`;
the password is `lovec@ts`. SSH is available at `root@192.168.50.2` over the
device Wi-Fi. You will need to pair your phone again.

Complete the [manual certificate provisioning procedure](Certificate.md) in
`/persist` before the first connection to a car.

## Capturing logs

If CatPlay does not work with your car, reproduce the issue and collect
`/var/log/catplay.log` and `dmesg` from the device. Save the latter with:

```console
$ dmesg > /var/log/kernel.log
```

Include both logs, the dongle hardware identification and the car model when
reporting the problem.
