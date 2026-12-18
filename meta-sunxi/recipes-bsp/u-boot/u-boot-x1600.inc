# Native USB recovery plus separate NOR loader artifacts for staging tests.
SRC_URI:remove:ingenic-x1600 = "${C2A_UBOOT_REPLACED_URI}"
SRC_URI:prepend:ingenic-x1600 = "${C2A_UBOOT_GIT_URI} "
SRCREV:ingenic-x1600 = "${C2A_UBOOT_SRCREV}"
PV:ingenic-x1600 = "${C2A_UBOOT_VERSION}"
SRC_URI:append:ingenic-x1600 = "${C2A_UBOOT_COMMON_FILES} file://x1600/spl/0076-mips-x1600-tpl-uimage-loader.patch file://x1600/spl/0080-mips-x1600-tpl-nand-boot.patch file://x1600/cpu/0059-mips-x1600-platform-and-ROM-entry.patch file://x1600/dram/0060-mips-x1600-InnoPHY-DDR-init.patch file://x1600/spi/0061-spi-ingenic-shared-PIO-DMA-SFC.patch file://x1600/spl/0062-mips-x1600-NOR-TPL-and-SPL-Linux-boot.patch file://x1600/board/0063-mips-x1600-AX1800-board.patch file://x1600/watchdog/0064-watchdog-ingenic-early-and-DM-driver.patch file://x1600/timer/0065-timer-ingenic-X1600-OST.patch file://x1600/clk/0066-clk-ingenic-X1600-SFC.patch file://x1600/pinctrl/0067-pinctrl-ingenic-X1600-SFC.patch file://x1600/spl/0068-mips-x1600-nand-spl-and-spinand-backend.patch file://x1600/x1600_ax1800_defconfig file://x1600/x1600_ax1800_defconfig_fel file://x1600/x1600_ax1800_defconfig_staging file://x1600/x1600_ax1800_defconfig_staging_proper file://x1600/x1600_ax1800_defconfig_nand_spl file://x1600/x1600_ax1800_defconfig_nand_tpl_boot file://x1600/mk-nor-image.py file://x1600/mk-nand-image.py"
COMPATIBLE_MACHINE:append:ingenic-x1600 = "|x1600"
DEPENDS:append:ingenic-x1600 = " openssl-native"
UBOOT_BINARY:ingenic-x1600 = "u-boot.bin"

python do_patch:append:ingenic-x1600() {
    import pathlib
    import shutil
    unpack = pathlib.Path(d.getVar("UNPACKDIR")) / "x1600"
    source = pathlib.Path(d.getVar("S")) / "configs"
    for name in ("x1600_ax1800_defconfig",):
        shutil.copyfile(unpack / name, source / name)
}

do_configure:ingenic-x1600() {
    for variant in main fel staging staging-proper nand-spl nand-tpl-boot; do
        case "$variant" in
            main) output="${B}/flash"; overlay="" ;;
            fel) output="${B}"; overlay=x1600_ax1800_defconfig_fel ;;
            staging) output="${B}/staging"; overlay=x1600_ax1800_defconfig_staging ;;
            staging-proper) output="${B}/staging-proper"; overlay=x1600_ax1800_defconfig_staging_proper ;;
            nand-spl) output="${B}/nand-spl"; overlay=x1600_ax1800_defconfig_nand_spl ;;
            nand-tpl-boot) output="${B}/nand-tpl-boot"; overlay=x1600_ax1800_defconfig_nand_tpl_boot ;;
        esac
        install -Dm0644 "${S}/configs/x1600_ax1800_defconfig" "$output/.config"
        if [ -n "$overlay" ]; then
            "${S}/scripts/kconfig/merge_config.sh" -m -O "$output" \
                "$output/.config" "${UNPACKDIR}/x1600/$overlay"
        fi
        printf '%s\n' \
            'CONFIG_SYS_SPI_KERNEL_OFFS=${@hex(int(d.getVar("C2A_MTD_KERNEL_OFFSET")))}' \
            'CONFIG_SYS_SPI_U_BOOT_OFFS=${@hex(int(d.getVar("C2A_MTD_KERNEL_OFFSET")))}' \
            'CONFIG_X1600_NAND_KERNEL_OFFSET=${@hex(int(d.getVar("C2A_MTD_KERNEL_OFFSET")))}' \
            'CONFIG_X1600_NAND_KERNEL_SIZE=${@hex(int(d.getVar("C2A_MTD_KERNEL_SIZE_BYTES")))}' \
            > "${B}/x1600-layout.config"
        if [ "$variant" = staging-proper ]; then
            printf '%s\n' \
                'CONFIG_BOOTCOMMAND="sf probe; sf read 0x80800000 ${@hex(int(d.getVar("C2A_MTD_KERNEL_OFFSET")))} 0x380000; bootm 0x80800000"' \
                >> "${B}/x1600-layout.config"
        fi
        "${S}/scripts/kconfig/merge_config.sh" -m -O "$output" \
            "$output/.config" "${B}/x1600-layout.config"
        oe_runmake -C "${S}" O="$output" olddefconfig
    done
}

do_compile:ingenic-x1600() {
    unset LDFLAGS CFLAGS CPPFLAGS
    oe_runmake -C "${S}" O="${B}" tpl/u-boot-tpl.bin u-boot.bin
    test $(stat -c %s "${B}/tpl/u-boot-tpl.bin") -le 20480
    oe_runmake -C "${S}" O="${B}/staging-proper" u-boot.bin
    oe_runmake -C "${S}" O="${B}/staging" tpl/u-boot-tpl.bin
    test $(stat -c %s "${B}/staging/tpl/u-boot-tpl.bin") -le 20480
    cd "${B}"

    # Keep the USB recovery build separate from the DRAM-linked NOR SPL.
    oe_runmake -C "${S}" O="${B}/flash" tpl/u-boot-tpl.bin spl/u-boot-spl.bin
    test $(stat -c %s "${B}/flash/tpl/u-boot-tpl.bin") -le 20480
    ./tools/mkimage -A mips -O u-boot -T firmware -C none \
        -a 0x81800000 -e 0x81800000 -n "X1600 flash SPL" \
        -d "${B}/flash/spl/u-boot-spl.bin" "${B}/flash/spl.uImage"
    test $(stat -c %s "${B}/flash/spl.uImage") -le 110592
    ${PYTHON} "${UNPACKDIR}/x1600/mk-nor-image.py" \
        --tpl "${B}/flash/tpl/u-boot-tpl.bin" \
        --spl "${B}/flash/spl.uImage" \
        --output "${B}/flash/u-boot-flash.bin"
    test $(stat -c %s "${B}/flash/u-boot-flash.bin") -le ${C2A_MTD_BOOT0_SIZE_BYTES}



    # F2.1 production NAND-aware SPL (ChatGPT Review #23): loads the Linux FIT
    # from the SPI-NAND kernel partition. Separate variant, raw SPL only (no TPL,
    # no NOR packaging, excluded from OTA/boot0). Read-only validation.
    oe_runmake -C "${S}" O="${B}/nand-spl" spl/u-boot-spl.bin
    test $(stat -c %s "${B}/nand-spl/spl/u-boot-spl.bin") -le 110528











    # F2.4 PRODUCTION autonomous NAND-resident SPL boot TPL (ChatGPT Review
    # #35/#36): the autonomous first stage the X1600 BootROM loads from SFC
    # NAND. After DDR init it inits the SFC + NAND geometry and enters
    # board_init_r(); the framework dispatches the registered physical-NAND
    # loader, which reads + verifies the SPL uImage from boot0@0x5000 and
    # returns 0 so the framework jumps to the SPL (which boots Linux). NO
    # clean-ROM return, NO host dependency. Read-only with respect to storage.
    oe_runmake -C "${S}" O="${B}/nand-tpl-boot" tpl/u-boot-tpl.bin
    test $(stat -c %s "${B}/nand-tpl-boot/tpl/u-boot-tpl.bin") -le 18432

    # NAND-framed boot0 for the OTA bundle (mk-nand-image.py). The X1600 BootROM
    # loads SFC *NAND* boot0 with NAND framing (media byte 0x00 + NAND geometry,
    # SPL uImage appended at 0x5000). u-boot-flash.bin is NOR-framed (media byte
    # 0xaa, NOR TPL/SPL): writing it to NAND makes the BootROM hang before USB
    # gadget and WiFi AP ever come up — do NOT use it as this machine's boot0.
    ./tools/mkimage -A mips -O u-boot -T firmware -C none \
        -a 0x81800000 -e 0x81800000 -n "X1600 NAND SPL" \
        -d "${B}/nand-spl/spl/u-boot-spl.bin" "${B}/nand-spl/spl.uImage"
    test $(stat -c %s "${B}/nand-spl/spl.uImage") -le 110592
    mkdir -p "${B}/nand-boot0"
    ${PYTHON} "${UNPACKDIR}/x1600/mk-nand-image.py" \
        --tpl "${B}/nand-tpl-boot/tpl/u-boot-tpl.bin" \
        --spl "${B}/nand-spl/spl.uImage" \
        --output "${B}/nand-boot0/u-boot-nand-boot0.bin"
    test $(stat -c %s "${B}/nand-boot0/u-boot-nand-boot0.bin") -le ${C2A_MTD_BOOT0_SIZE_BYTES}
}

do_install:ingenic-x1600() {
    install -d "${D}${datadir}/u-boot-x1600"
    install -m0644 "${B}/tpl/u-boot-tpl.bin" "${D}${datadir}/u-boot-x1600/"
    install -m0644 "${B}/u-boot.bin" "${D}${datadir}/u-boot-x1600/u-boot-proper.bin"
    install -m0644 "${B}/staging-proper/u-boot.bin" "${D}${datadir}/u-boot-x1600/u-boot-staging-proper.bin"
    install -d "${D}${datadir}/u-boot-x1600/flash"
    install -m0644 "${B}/flash/spl.uImage" "${B}/flash/u-boot-flash.bin" "${D}${datadir}/u-boot-x1600/flash/"
    install -d "${D}${datadir}/u-boot-x1600/nand-spl"
    install -m0644 "${B}/nand-spl/spl/u-boot-spl.bin" "${D}${datadir}/u-boot-x1600/nand-spl/"
    install -d "${D}${datadir}/u-boot-x1600/nand-tpl-boot"
    install -m0644 "${B}/nand-tpl-boot/tpl/u-boot-tpl.bin" "${D}${datadir}/u-boot-x1600/nand-tpl-boot/"
    install -d "${D}${datadir}/u-boot-x1600/nand-boot0"
    install -m0644 "${B}/nand-spl/spl.uImage" "${B}/nand-boot0/u-boot-nand-boot0.bin" "${D}${datadir}/u-boot-x1600/nand-boot0/"
}

do_deploy:ingenic-x1600() {
    install -Dm0644 "${B}/tpl/u-boot-tpl.bin" "${DEPLOYDIR}/${MACHINE}-u-boot-tpl.bin"
    install -Dm0644 "${B}/u-boot.bin" "${DEPLOYDIR}/${MACHINE}-u-boot-proper.bin"
    install -Dm0644 "${B}/staging-proper/u-boot.bin" "${DEPLOYDIR}/${MACHINE}-u-boot-staging-proper.bin"
    install -m0644 "${B}/tpl/u-boot-tpl.map" "${DEPLOYDIR}/${MACHINE}-u-boot-tpl.map"
    install -m0644 "${B}/staging-proper/u-boot.map" "${DEPLOYDIR}/${MACHINE}-u-boot-staging-proper.map"
    install -m0644 "${B}/staging-proper/.config" "${DEPLOYDIR}/${MACHINE}-u-boot-staging-proper.config"
    install -m0644 "${B}/u-boot.map" "${DEPLOYDIR}/${MACHINE}-u-boot-proper.map"
    install -m0644 "${B}/.config" "${DEPLOYDIR}/${MACHINE}-u-boot-recovery.config"
    install -m0644 "${B}/staging/tpl/u-boot-tpl.bin" "${DEPLOYDIR}/${MACHINE}-u-boot-flash-tpl.bin"
    install -m0644 "${B}/flash/spl.uImage" "${DEPLOYDIR}/${MACHINE}-u-boot-flash-spl.uImage"
    install -m0644 "${B}/flash/u-boot-flash.bin" "${DEPLOYDIR}/${MACHINE}-u-boot-flash.bin"
    install -m0644 "${B}/flash/.config" "${DEPLOYDIR}/${MACHINE}-u-boot-flash.config"
    install -m0644 "${B}/staging/tpl/u-boot-tpl.map" "${DEPLOYDIR}/${MACHINE}-u-boot-flash-tpl.map"
    install -m0644 "${B}/flash/spl/u-boot-spl.map" "${DEPLOYDIR}/${MACHINE}-u-boot-flash-spl.map"
    install -m0644 "${B}/nand-spl/spl/u-boot-spl.bin" "${DEPLOYDIR}/${MACHINE}-u-boot-nand-spl-spl.bin"
    install -m0644 "${B}/nand-spl/spl/u-boot-spl.map" "${DEPLOYDIR}/${MACHINE}-u-boot-nand-spl-spl.map"
    install -m0644 "${B}/nand-spl/.config" "${DEPLOYDIR}/${MACHINE}-u-boot-nand-spl.config"
    install -Dm0644 "${B}/nand-tpl-boot/tpl/u-boot-tpl.bin" "${DEPLOYDIR}/${MACHINE}-u-boot-nand-tpl-boot.bin"
    install -Dm0644 "${B}/nand-tpl-boot/tpl/u-boot-tpl.map" "${DEPLOYDIR}/${MACHINE}-u-boot-nand-tpl-boot.map"
    install -Dm0644 "${B}/nand-tpl-boot/.config" "${DEPLOYDIR}/${MACHINE}-u-boot-nand-tpl-boot.config"
    install -m0644 "${B}/nand-spl/spl.uImage" "${DEPLOYDIR}/${MACHINE}-u-boot-nand-spl.uImage"
    install -m0644 "${B}/nand-boot0/u-boot-nand-boot0.bin" "${DEPLOYDIR}/${MACHINE}-u-boot-nand-boot0.bin"
}
FILES:${PN}:append:ingenic-x1600 = " ${datadir}/u-boot-x1600"
