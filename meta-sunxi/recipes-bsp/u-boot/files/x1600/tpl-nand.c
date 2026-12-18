// SPDX-License-Identifier: GPL-2.0+
/*
 * X1600 thin NAND-aware TPL — F2.2.0 (ChatGPT Review #26).
 *
 * The TPL stage's job (per the X1600 BootROM SFC/NAND boot model) is:
 * initialize DDR, retrieve the SPL uImage from NAND, validate it, and transfer
 * control to the NAND-aware SPL at 0x81800000. The BootROM loads this framed TPL
 * into cache and jumps to it; it does NOT load the appended SPL uImage.
 *
 * F2.2.0 is BUILD-ONLY: this file establishes the NAND TPL variant's boot-device
 * selection so the variant builds and its executable + BSS can be measured
 * against the ~18 KiB TPL budget (Review #26 §Q4). The FULL "load + CRC-verify
 * the SPL uImage from NAND" logic lands in F2.2a (TPL reads physical NAND) and
 * F2.2b (RAM-backed SPL uImage load + integrity tests).
 *
 * Mirrors tpl-flash.c (the NOR TPL hooks) but selects BOOT_DEVICE_NAND so the
 * TPL framework's board_boot_order()/boot_from_devices() path targets NAND.
 * Does NOT select the NOR-specific SPI-flash loading dependencies (those are
 * X1600_TPL_FLASH's). Read-only: never writes or erases NAND.
 */
#include <spl.h>
#include <x1600_boot.h>

u32 spl_boot_device(void)
{
	return BOOT_DEVICE_NAND;
}
