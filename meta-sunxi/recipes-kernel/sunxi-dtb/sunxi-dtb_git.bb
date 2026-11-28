SUMMARY = "CatPlay board device trees"
LICENSE = "GPL-2.0-only"
LIC_FILES_CHKSUM = "file://${COMMON_LICENSE_DIR}/GPL-2.0-only;md5=801f80980d171dd6425610833a22dbe6"

FILESEXTRAPATHS:prepend := "${THISDIR}/files:"
DT_BOARD = "v851s3-aic8800d80"
DT_BOARD:v553 = "v553-aic8800d80"
DT_BOARD:woo = "${@d.getVar('MACHINE').removesuffix('-recov')}"
DT_BOARD:anyka = "ak3918av130-aic8800d80"
DT_BOARD:ingenic-x1600 = "x1600-aic8800d80"
SRC_URI = "file://${DT_BOARD}.dts"
SRC_URI:append:v821b-aic8800d80 = " file://v821b-rtl8733bs.dts"

DT_FILES = "${DT_BOARD}.dts"
DT_FILES:woo = "${MACHINE}.dts"
DT_FILES:ingenic-x1600 = "${MACHINE}.dts"
DT_FILES:anyka = "${MACHINE}.dts"

inherit devicetree_c2a

DT_INCLUDE:append = " \
 ${STAGING_KERNEL_DIR}/arch/${ARCH}/boot/dts \
 ${STAGING_KERNEL_DIR}/arch/${ARCH}/boot/dts/allwinner \
"

C2A_DTC_INTS:append:woo = " CARLINKIT_UBOOT_OFFSET_HEX CARLINKIT_UBOOT_SIZE_HEX CARLINKIT_UBOOT_CSF_OFFSET_HEX CARLINKIT_UBOOT_CSF_SIZE_HEX CARLINKIT_UBOOT_ENV_OFFSET_HEX CARLINKIT_UBOOT_ENV_SIZE_HEX"
COMPATIBLE_MACHINE = "^(v851s3-aic8800d80|v553-aic8800d80|v821b-(rtl8733bs|aic8800d80)|ak3918av130-aic8800d80|x1600-aic8800d80)(-recov)?$"

do_configure() {
    if [ "${MACHINE}" != "${DT_BOARD}" ]; then
        printf '#include "%s.dts"\n' "${DT_BOARD}" > "${S}/${MACHINE}.dts"
    fi
}
