# AK3918AV130 platform and board support.
FILESEXTRAPATHS:prepend:ak3918av130-aic8800d80 := "${THISDIR}/files/anyka:"
SRC_URI:append = " \
    file://anyka/arch/arm/mach-anyka/0001-arm-anyka-add-AK3918AV130-platform-support.patch \
    file://anyka/drivers/irqchip/0001-irqchip-add-Anyka-AK3918-interrupt-controller.patch \
    file://anyka/drivers/clk/anyka/0001-clk-anyka-add-AK3918AV130-clock-controller.patch \
    file://anyka/drivers/reset/0001-reset-add-Anyka-AK3918-reset-controller.patch \
    file://anyka/drivers/watchdog/0001-watchdog-add-AK3918AV130-support.patch \
    file://anyka/drivers/clocksource/0001-clocksource-add-Anyka-AK3918-timer-support.patch \
    file://anyka/drivers/pinctrl/anyka/0001-pinctrl-anyka-add-AK3918-controller.patch \
    file://anyka/drivers/i2c/busses/0001-i2c-add-Anyka-AK3918-controller.patch \
    file://anyka/drivers/crypto/0001-crypto-anyka-add-AK3918AV130-AES.patch \
    file://anyka/drivers/dma/0001-dmaengine-add-AV130-L2-MMC2-provider.patch \
    file://anyka/drivers/mmc/host/0001-mmc-add-Anyka-AK3918-PIO-host-controller.patch \
    file://anyka/drivers/spi/0001-spi-add-Anyka-SFC-controller.patch \
    file://drivers/mtd/spi-nor/0001-mtd-spi-nor-add-ZB25VQ128.patch \
    file://anyka/drivers/tty/serial/0001-serial-add-Anyka-AK3918-UART-support.patch \
    file://anyka/drivers/phy/anyka/0001-phy-anyka-add-AK3918AV130-USB-PHY.patch \
    file://anyka/drivers/usb/musb/0002-usb-musb-add-synchronous-platform-pull-up-callback.patch \
    file://anyka/drivers/usb/musb/0003-usb-musb-add-Anyka-AK3918AV130-platform-support.patch \
    file://anyka/drivers/usb/musb/0004-usb-musb-complete-host-RX-after-DMA-rejection.patch \
    file://anyka/drivers/usb/gadget/function/0001-usb-gadget-u_serial-enable-late-console-output.patch \
    file://anyka/drivers/usb/gadget/function/0002-usb-gadget-align-NCM-RX-after-headroom.patch \
    file://anyka/arch/arm/boot/dts/anyka/ak3918av130.dtsi;subdir=. \
"

do_install_anyka_dtsi() {
    install -Dm0644 "${UNPACKDIR}/anyka/arch/arm/boot/dts/anyka/ak3918av130.dtsi" "${S}/arch/arm/boot/dts/anyka/ak3918av130.dtsi"
}
addtask install_anyka_dtsi after do_kernel_checkout before do_patch

# kernel-yocto consumes the machine defconfig from the unpack directory.
SRC_URI:append:ak3918av130-aic8800d80 = " file://defconfig"
