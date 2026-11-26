# AK3918AV130 platform and board support.
SRC_URI:append = " \
    file://anyka/arch/arm/mach-anyka/0001-arm-anyka-add-AK3918AV130-platform-support.patch \
    file://anyka/drivers/irqchip/0001-irqchip-add-Anyka-AK3918-interrupt-controller.patch \
    file://anyka/drivers/clk/anyka/0001-clk-anyka-add-AK3918AV130-clock-controller.patch \
    file://anyka/drivers/reset/0001-reset-add-Anyka-AK3918-reset-controller.patch \
    file://anyka/drivers/clocksource/0001-clocksource-add-Anyka-AK3918-timer-support.patch \
"
