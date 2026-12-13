SUMMARY = "CatPlay board device trees"
LICENSE = "GPL-2.0-only"
LIC_FILES_CHKSUM = "file://${COMMON_LICENSE_DIR}/GPL-2.0-only;md5=801f80980d171dd6425610833a22dbe6"

FILESEXTRAPATHS:prepend := "${THISDIR}/files:"
DT_BOARD = "v851s3-aic8800d80"
DT_BOARD:v553 = "v553-aic8800d80"
DT_BOARD:woo = "${@d.getVar('MACHINE').removesuffix('-recov')}"
DT_BOARD:anyka = "ak3918av130-aic8800d80"
DT_BOARD:ingenic-x1600 = "x1600-aic8800d80"
DT_BOARD:imx6ul = "${MACHINE}"
SRC_URI = "file://${DT_BOARD}.dts"
SRC_URI:append:imx6ul = " file://imx6ul-c2a.dtsi file://imx6ul-c2a-flash.dtsi"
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

DT_INCLUDE:append:imx6ul = " ${STAGING_KERNEL_DIR}/arch/${ARCH}/boot/dts/nxp/imx"

C2A_DTC_INTS:append:woo = " CARLINKIT_UBOOT_OFFSET_HEX CARLINKIT_UBOOT_SIZE_HEX CARLINKIT_UBOOT_CSF_OFFSET_HEX CARLINKIT_UBOOT_CSF_SIZE_HEX CARLINKIT_UBOOT_ENV_OFFSET_HEX CARLINKIT_UBOOT_ENV_SIZE_HEX"
COMPATIBLE_MACHINE = "^imx6ul-(bcm4335|bcm4358|rtl8822cs)$|^(v851s3-aic8800d80|v553-aic8800d80|v821b-(rtl8733bs|aic8800d80)|ak3918av130-aic8800d80|x1600-aic8800d80(-nand)?)(-recov)?$"

do_configure() {
    if [ "${MACHINE}" != "${DT_BOARD}" ]; then
        printf '#include "%s.dts"\n' "${DT_BOARD}" > "${S}/${MACHINE}.dts"
    fi
}
