SUMMARY = "Stable Linux kernel for sunxi platforms"
DESCRIPTION = "Linux stable kernel for sunxi platforms"

inherit kernel-c2a-base

FILESEXTRAPATHS:prepend := "${THISDIR}/files:"

PR = "r7"

SRC_URI:append = " file://drivers/leds/0001-leds-add-SPI-driven-WS2812B-RGB-driver.patch"

SRC_URI = "git://git.kernel.org/pub/scm/linux/kernel/git/stable/linux.git;branch=${KBRANCH};protocol=https"
SRC_URI:append = " file://drivers/mmc/core/0001-mmc-core-allow-skipping-initial-SDIO-reset.patch"
SRC_URI:append = " file://crypto/0001-crypto-remove-forced-entropy-collection-that-adds-0.5s-lag-to-system-boot.patch"
SRC_URI:append = " file://carplay/0001-cdc-ncm-fix-linking-with-generic-CarPlay-Headunits.patch"
SRC_URI:append = " file://drivers/phy/allwinner/0001-phy-sun4i-usb-add-new-PHY-register-map.patch"
SRC_URI:append = " file://drivers/phy/allwinner/0002-phy-sun4i-usb-guard-PHY_CTL_VBUSVLDEXT.patch"
SRC_URI:append = " file://drivers/phy/allwinner/0003-phy-sun4i-usb-skip-squelch-detection-for-VCBUS.patch"
SRC_URI:append = " file://drivers/phy/allwinner/0004-phy-sun4i-usb-support-sun300i-V821.patch"
SRC_URI:append = " file://drivers/phy/allwinner/0005-phy-sun4i-usb-apply-explicit-VCBUS-roles-synchronously.patch"
SRC_URI:append = " file://drivers/phy/allwinner/0006-phy-sun4i-usb-program-the-V821-PHY-PLL-and-tuning.patch"
SRC_URI:append = " file://init/0001-initrd-support-directly-mounted-EROFS-images.patch"
SRC_URI:append = " file://drivers/spi/0001-spi-add-sunxi-SPIF-controller-support.patch"
SRC_URI:append = " file://drivers/mtd/spi-nor/0001-mtd-spi-nor-add-XTX-flash-support.patch"
SRC_URI:append = " file://drivers/pinctrl/sunxi/0001-pinctrl-sunxi-add-V821-pin-controllers.patch"
SRC_URI:append = " file://drivers/clocksource/0001-clocksource-add-V821-high-speed-timer-support.patch"
SRC_URI:append = " file://drivers/irqchip/0001-irqchip-sifive-plic-add-V821-non-B-completion-remedy.patch"
SRC_URI:append = " file://drivers/reset/0001-dt-bindings-reset-add-V821-PRCM.patch"
SRC_URI:append = " file://drivers/reset/0002-reset-add-V821-PRCM-watchdog-reset.patch"
SRC_URI:append = " file://drivers/watchdog/0001-dt-bindings-watchdog-add-V821-RTC-WDT.patch"
SRC_URI:append = " file://drivers/watchdog/0002-watchdog-sunxi-add-V821-RTC-watchdog.patch"
SRC_URI:append = " file://drivers/cache/0001-cache-backport-generic-Andes-LLC-refactor.patch"
SRC_URI:append = " file://arch/riscv/errata/0001-riscv-andes-add-legacy-MMU-erratum.patch"
SRC_URI:append = " file://drivers/clk/sunxi-ng/0001-clk-sunxi-ng-ccu_mp-stop-divider-search-after-overfl.patch"
SRC_URI:append = " file://drivers/clk/sunxi-ng/0002-clk-sunxi-ng-add-linear-P-divider-mode-to-ccu_mp.patch"
SRC_URI:append = " file://drivers/clk/sunxi-ng/0003-clk-sunxi-ng-backport-vendor-ccu_nm-PLL-extensions.patch"
SRC_URI:append = " file://drivers/clk/sunxi-ng/0004-clk-sunxi-ng-support-opt-in-cpu-pll-stabilization.patch"
SRC_URI:append = " file://drivers/clk/sunxi-ng/0005-clk-sunxi-ng-add-complete-V821-CCU-support.patch"
SRC_URI:append = " file://drivers/clk/sunxi-ng/0006-clk-sunxi-ng-add-V853-V851S-CCU-support.patch"
SRC_URI:append = " file://drivers/usb/musb/0001-usb-musb-sunxi-support-optional-clocks-and-resets.patch"
SRC_URI:append = " file://drivers/usb/musb/0002-usb-musb-sunxi-add-V821-platform-support.patch"
SRC_URI:append = " file://drivers/usb/musb/0003-usb-musb-sunxi-expose-userspace-role-switch.patch"
SRC_URI:append = " file://drivers/usb/musb/0004-usb-musb-sunxi-hand-off-V821-PHY-to-linked-host-HCDs.patch"
# CarPlay USB role switching and enumeration (USB core and DWC2).
SRC_URI:append = " \
    file://carplay/dwc2/0021-dwc2-actually-communicate-requested-usb-role-switch-to-the-PHY.patch \
    file://carplay/dwc2/0022-dwc2-remove-3x100ms-overhead-when-booting-with-USB_DR_MODE_OTG-and-Ingenic-X1600.patch \
    file://carplay/dwc2/0023-dwc2-log-failed-dwc2_hsotg_core_connect-when-binding-gadget.patch \
    file://carplay/dwc2/0030-dwc2-drop-dwc2_hcd_start-50ms-delay.patch \
    file://carplay/usb/0031-usb-core-set-USB_PORT_QUIRK_OLD_SCHEME-and-USB_PORT_QUIRK_FAST_ENUM-quirks-on-dwc2-root-hub.patch \
    file://carplay/dwc2/0038-dwc2-log-port-connect-enable-overcurrent-interrupts.patch \
    file://carplay/usb/0003-usb-log-host-enumeration-failures-to-dmesg.patch \
    file://carplay/dwc2/0040-dwc2-kick-the-root-hub-status-poll-on-port-interrupts.patch \
    file://carplay/usb/0041-usb-core-use-1ms-reset-waits-for-fast-enum-ports.patch \
    file://carplay/usb/0042-usb-hub-run-the-hub-workqueue-at-high-priority.patch \
"
SRC_URI:append = " file://drivers/usb/host/0003-usb-host-quiesce-platform-HCDs-before-remove.patch"
SRC_URI:append = " file://drivers/nvmem/0001-nvmem-sunxi-sid-add-V821-USB-PHY-calibration.patch"
SRC_URI:append = " file://arch/riscv/boot/dts/allwinner/sun300i-v821b.dtsi;subdir=."
SRC_URI:append = " file://drivers/soc/sunxi/0001-soc-allwinner-finish-V821-platform-integration.patch"
SRC_URI:append = " file://drivers/mtd/0001-mtd-add-read-only-bad-block-aware-mtdblock-device.patch"
SRC_URI:append = " file://drivers/mtd/0003-mtd-add-FIT-rootfs-read-only-block-device.patch"
SRC_URI:append = " file://drivers/mtd/spi-nand/0001-mtd-spi-nand-add-GigaDevice-clone-VID-D8.patch"
SRC_URI:append = " file://drivers/mtd/spi-nand/0002-mtd-spi-nand-enable-DTR-read-for-GD5F1GM7RE.patch"
SRC_URI:append = " file://drivers/mtd/spi-nand/0003-mtd-spinand-add-Foresee-FS35ND01G-S1F1.patch"
SRC_URI:append = " file://drivers/mtd/0002-mtd-log-SPI-NOR-and-SPI-NAND-chip-IDs.patch"
SRC_URI:append = " file://drivers/spi/0002-spi-sun6i-add-V851-half-cycle-sample-mode.patch"
SRC_URI:append = " file://drivers/spi/0003-spi-sun6i-add-V851-sample-delay.patch"
SRC_URI:append = " file://drivers/crypto/allwinner/sun8i-ce/0001-crypto-sun8i-ce-add-native-AES-CTR.patch"
SRC_URI:append = " file://drivers/crypto/allwinner/sun8i-ce/0002-crypto-sun8i-ce-add-CE23-descriptor-support.patch"
SRC_URI:append = " file://drivers/crypto/allwinner/sun8i-ce/0003-crypto-sun8i-ce-use-CE23-cipher-descriptors.patch"
SRC_URI:append = " file://drivers/crypto/allwinner/sun8i-ce/0004-crypto-sun8i-ce-use-hardware-next-IV-for-CTR.patch"
SRC_URI:append = " file://drivers/crypto/allwinner/sun8i-ce/0005-crypto-sun8i-ce-add-V851S-CE23-TRNG.patch"
SRC_URI:append = " file://drivers/crypto/allwinner/sun8i-ce/0006-crypto-sun8i-ce-decode-CE23-flow-interrupt-status.patch"
SRC_URI:append = " file://drivers/crypto/allwinner/sun8i-ce/0007-crypto-sun8i-ce-clear-CE23-pending-status-before-launch.patch"
SRC_URI:append = " file://drivers/crypto/allwinner/sun8i-ce/0008-crypto-sun8i-ce-define-v851-variant-and-read-version.patch"
SRC_URI:append = " file://drivers/crypto/allwinner/sun8i-ce/0009-crypto-sun8i-ce-log-CE-timeout-state.patch"
SRC_URI:append = " file://drivers/crypto/allwinner/sun8i-ce/0010-crypto-sun8i-ce-split-large-ECB-CTR-requests.patch"
SRC_URI:append = " file://crypto/0002-crypto-af_alg-allow-async-AES-CTR-provider.patch"
SRC_URI:append = " file://crypto/0003-crypto-af_alg-restore-skcipher-splice-zero-copy.patch"
SRC_URI:append = " file://drivers/pinctrl/sunxi/0002-pinctrl-add-V853-support.patch"
SRC_URI:append = " file://drivers/phy/allwinner/0007-phy-sun4i-usb-add-V853-support.patch"
SRC_URI:append = " file://drivers/bluetooth/0002-bluetooth-add-basic-HCI-driver-for-AIC8800.patch"
SRC_URI:append = " file://arch/arm/mach-sunxi/0001-arm-sunxi-add-V851S-V853-mach-support.patch"
SRC_URI:append = " file://drivers/tty/serial/8250/0001-serial-8250-allow-expert-to-disable-fsl.patch"
SRC_URI:append = " file://arch/arm/boot/dts/allwinner/0001-dt-bindings-add-V853-support.patch"
SRC_URI:append = " file://arch/arm/boot/dts/allwinner/sun8i-v853.dtsi;subdir=."
SRC_URI:append = " file://drivers/iommu/0001-iommu-sun50i-support-v853-ve.patch"
SRC_URI:append = " file://drivers/staging/media/sunxi/0001-media-cedrus-add-V853-support.patch"
SRC_URI:append = " file://drivers/staging/media/sunxi/0002-media-cedrus-port-Bootlin-H264-encoder-to-V853.patch"
SRC_URI:append = " file://drivers/staging/media/sunxi/0003-media-cedrus-add-v2-h264-encoder.patch"
SRC_URI:append = " file://drivers/staging/media/sunxi/0004-media-cedrus-allow-userptr-with-dma-iommu.patch"
SRC_URI:append = " file://drivers/crypto/allwinner/sun4i-ss/0112-crypto-sun4i-ss-add-v821-ctr-support.patch"
SRC_URI:append = " file://drivers/crypto/allwinner/sun4i-ss/0113-crypto-sun4i-ss-expose-algorithms-to-userspace.patch"
SRC_URI:append = " file://drivers/crypto/allwinner/sun4i-ss/0114-crypto-sun4i-ss-queue-skciphers-through-crypto-engine.patch"
SRC_URI:append = " file://drivers/crypto/allwinner/sun4i-ss/0115-crypto-sun4i-ss-add-dmaengine-aes-path.patch"
SRC_URI:append = " file://drivers/crypto/allwinner/sun4i-ss/0116-crypto-sun4i-ss-register-sun300i-v821-variant.patch"
SRC_URI:append = " file://drivers/char/hw_random/0102-hw-random-add-v821-sunxi-trng.patch"
SRC_URI:append = " file://drivers/dma/sun6i/0001-dma-sun6i-add-V821-dma-v108-variant.patch"
SRC_URI:append = " file://drivers/dma/sun6i/0002-dma-sun6i-add-v108-mbus-enable-clock.patch"
SRC_URI:append = " file://drivers/dma/sun6i/0003-dma-sun6i-enable-v108-io-speedup.patch"
SRC_URI:append = " file://drivers/dma/sun6i/0004-dma-sun6i-route-v108-shared-irqs-to-cpu.patch"
SRC_URI:append = " file://drivers/dma/sun6i/0005-dma-sun6i-use-v108-sdram-drq-zero.patch"
SRC_URI:append = " file://drivers/dma/sun6i/0006-dma-sun6i-log-v108-timeout-state.patch"
SRC_URI:append = " file://drivers/dma/sun6i/0007-dma-sun6i-handle-partial-v108-irq-bank.patch"
SRC_URI:append = " file://drivers/mmc/host/0001-mmc-sunxi-support-optional-MBUS-clock.patch"
SRC_URI:append = " file://drivers/mmc/host/0002-mmc-sunxi-add-explicit-maximum-descriptor-length-quirk.patch"
SRC_URI:append = " file://drivers/mmc/host/0004-mmc-sunxi-allow-controller-specific-DMA-trigger-levels.patch"
SRC_URI:append = " file://drivers/mmc/host/0005-mmc-sunxi-add-V821-SMHC-v5p3x-support.patch"
SRC_URI:append = " file://drivers/bluetooth/0001-rtl.patch"
DEPENDS += " \
    coreutils-native \
"

do_install_v821_dtsi() {
    install -Dm0644 "${UNPACKDIR}/arch/riscv/boot/dts/allwinner/sun300i-v821b.dtsi" "${S}/arch/riscv/boot/dts/allwinner/sun300i-v821b.dtsi"
}
addtask install_v821_dtsi after do_kernel_checkout before do_patch

do_install_v853_dtsi() {
    install -Dm0644 "${UNPACKDIR}/arch/arm/boot/dts/allwinner/sun8i-v853.dtsi" "${S}/arch/arm/boot/dts/allwinner/sun8i-v853.dtsi"
}
addtask install_v853_dtsi after do_kernel_checkout before do_patch

# PV is defined in kernel-c2a-base and uses LINUX_VERSION.
LINUX_VERSION = "7.3.6"

KBRANCH = "linux-7.3.y"
SRCREV = "1a0388846138eda9f6eb4258ff227a223afc2f52"

# The Yocto kconfiglib shipped with this layer stack may not understand newer
# Kconfig syntax used by current mainline kernels.
do_kernel_configcheck[noexec] = "1"

LOCALVERSION = "-sunxi"

inherit kernel-clang-c2a
inherit kernel-deploy-extras-c2a
inherit kernel-deploy-modules-to-sysroot-c2a
inherit kernel-firmware-stage-c2a
inherit kernel-firmware-conflicts-c2a
inherit kernel-extra-config-c2a
inherit kernel-broken-version-c2a

DEPENDS:append = " u-boot-tools-native"

# Letux X1600 support follows the sunxi series; local fixes follow Letux.
require linux-sunxi-letux.inc

# Mini Ultra machine selection for the x1600 twins.
SRC_URI:append = " \
    file://x1600/0001-mips-ingenic-use-external-AX1800M-DTB.patch \
"

SRC_URI:append:x1600-aic8800d80 = " file://x1600-aic8800d80_defconfig"
SRC_URI:append:x1600-aic8800d80-nand = " file://x1600-aic8800d80-nand_defconfig"

# Enable ARM32 LTO before the final Anyka patch group.
SRC_URI:append = " file://arch/arm/0002-arm-enable-catplay-clang-lto.patch"

SRC_URI:append = " file://drivers/bluetooth/0009-btbcm-recognize-BCM4358A3.patch"
SRC_URI:append = " \
    file://carplay/chipidea/0004-Ignore-VBUS-detection-requirement-in-gadget-mode-on-.patch \
    file://carplay/chipidea/0007-phy-mxs-usb-disable-charger-detection.patch \
    file://carplay/chipidea/0010-chipidea-fix-role-switch-delay.patch \
    file://imx/0003-Fix-early-UART-for-IMX6.patch \
"

# Keep Anyka patches last for every machine.
require linux-sunxi-anyka.inc

# scc stages copies in the kernel patch queue. Give git am a mail author for
# plain patches so that kern-tools can apply them directly.
python sunxi_add_patch_mail_headers() {
    import re
    from pathlib import Path

    meta_dir = Path(d.getVar("S")) / ".kernel-meta"
    queue = meta_dir / "patch.queue"
    if not queue.is_file():
        return

    count = 0
    for entry in queue.read_text().splitlines():
        if not entry.startswith("patches/"):
            continue
        patch = meta_dir / entry
        body = patch.read_bytes()
        if re.search(br"(?m)^From: .+<[^>]+>", body):
            continue

        envelope = b"From " + b"0" * 40 + b" Mon Sep 17 00:00:00 2001\n"
        if body.startswith(b"From "):
            first_line, body = body.split(b"\n", 1)
            envelope = first_line + b"\n"

        header = b"From: example <example@example.com>\n"
        has_headers = re.match(br"(?i)(Date|Subject|MIME-Version|Content-Type): ", body)
        # git am derives the commit date from the author date in reproducible builds.
        if not has_headers or not re.search(br"(?im)^Date: ", body.split(b"\n\n", 1)[0]):
            header += b"Date: Mon, 17 Sep 2001 00:00:00 +0000\n"
        if not has_headers:
            header += b"\n"

        patch.write_bytes(envelope + header + body)
        count += 1

    bb.note("Added git mail headers to %d queued patches" % count)
}
do_patch[prefuncs] += "sunxi_add_patch_mail_headers"
