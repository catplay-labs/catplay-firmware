SRC_URI:remove:imx6ul = "${C2A_UBOOT_REPLACED_URI}"
SRC_URI:prepend:imx6ul = "${C2A_UBOOT_GIT_URI} "
SRCREV:imx6ul = "${C2A_UBOOT_SRCREV}"
PV:imx6ul = "${C2A_UBOOT_VERSION}"

SRC_URI:append:imx6ul = " \
    file://imx6ul/0001-register-c2a-board.patch \
    file://imx6ul/0002-macronix-qspi-read.patch \
    file://imx6ul/0003-select-usbotg2-udc.patch \
    file://imx6ul/arch/arm/dts/imx6ul-c2a.dts \
    file://imx6ul/board/freescale/mx6ul_c2a \
    file://imx6ul/configs/imx6ul-c2a_defconfig \
    file://imx6ul/configs/imx6ul-c2a_defconfig_staging_proper \
    file://imx6ul/include/configs/mx6ul_c2a.h \
    file://imx6ul/staging.its.in \
"

inherit_defer ${@'c2a-offset-helper' if 'imx6ul' in (d.getVar('MACHINEOVERRIDES') or '').split(':') else ''}

python do_patch:append:imx6ul() {
    from pathlib import Path
    import shutil

    source = Path(d.getVar("S"))
    board = Path(d.getVar("UNPACKDIR")) / "imx6ul"
    for name in (
        "arch/arm/dts/imx6ul-c2a.dts",
        "configs/imx6ul-c2a_defconfig",
        "include/configs/mx6ul_c2a.h",
    ):
        shutil.copyfile(board / name, source / name)
    name = "board/freescale/mx6ul_c2a"
    shutil.copytree(board / name, source / name, dirs_exist_ok=True)
}

do_configure:append:imx6ul() {
    stage="${B}/staging-proper"
    install -Dm0644 "${KCONFIG_CONFIG_ROOTDIR}/.config" "$stage/.config"
    "${S}/scripts/kconfig/merge_config.sh" -m -O "$stage" "$stage/.config" \
        "${UNPACKDIR}/imx6ul/configs/imx6ul-c2a_defconfig_staging_proper"
    oe_runmake -C "${S}" O="$stage" olddefconfig
    grep -qx 'CONFIG_C2A_IMX6UL_UBOOT_STAGING=y' "$stage/.config"
    if grep -qx 'CONFIG_C2A_IMX6UL_UBOOT_STAGING=y' "${KCONFIG_CONFIG_ROOTDIR}/.config"; then
        bbfatal "Production U-Boot has staging enabled"
    fi
}

do_compile:append:imx6ul() {
    size=$(stat -c%s "${KCONFIG_CONFIG_ROOTDIR}/u-boot.bin")
    if [ "$size" -gt "${C2A_UBOOT_SIZE_BYTES}" ]; then
        bbfatal "U-Boot exceeds the SPI-NOR slot: $size > ${C2A_UBOOT_SIZE_BYTES}"
    fi

    stage="${B}/staging-proper"
    oe_runmake -C "${S}" O="$stage" ${UBOOT_MAKE_OPTS} u-boot.bin u-boot-initial-env
    grep -qx 'c2a_fit_file=fitImage.stage.c2a' "$stage/u-boot-initial-env"
    grep -qx 'bootcmd=run usb_boot' "$stage/u-boot-initial-env"
    stage_address=$(sed -n 's/^CONFIG_TEXT_BASE=//p' "$stage/.config")
    stage_entry=$(${NM} -n "$stage/u-boot" | awk '$3 == "_start" { print tolower($1) }')
    test "0x$stage_entry" = "$stage_address"
    sed "s|@ADDRESS@|$stage_address|g" \
        "${UNPACKDIR}/imx6ul/staging.its.in" > "$stage/staging.its"
    "$stage/tools/mkimage" -f "$stage/staging.its" "$stage/fitImage.c2a"
}

do_deploy:append:imx6ul() {
    build="${KCONFIG_CONFIG_ROOTDIR}"
    install -m0644 "$build/u-boot" "${DEPLOYDIR}/uboot-${MACHINE}-${PV}-${PR}.elf"
    install -m0644 "$build/u-boot.bin" "${DEPLOYDIR}/uboot-${MACHINE}-${PV}-${PR}.bin"
    install -m0644 "$build/dts/dt.dtb" "${DEPLOYDIR}/uboot-${MACHINE}-${PV}-${PR}.dtb"
    install -m0644 "$build/.config" "${DEPLOYDIR}/uboot-defconfig-${MACHINE}-${PV}-${PR}.txt"

    stage="${B}/staging-proper"
    install -m0644 "$build/u-boot.bin" "${DEPLOYDIR}/${MACHINE}-u-boot-proper.bin"
    install -m0644 "$stage/u-boot.bin" "${DEPLOYDIR}/${MACHINE}-u-boot-staging-proper.bin"
    install -m0644 "$stage/u-boot-initial-env" "${DEPLOYDIR}/${MACHINE}-u-boot-staging-proper.env"
    install -m0644 "$stage/fitImage.c2a" "${DEPLOYDIR}/${MACHINE}-u-boot-staging-proper.fit"
}
