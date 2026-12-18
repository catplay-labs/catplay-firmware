/* SPDX-License-Identifier: GPL-2.0+ */
/*
 * X1600 SPI-NAND shared backend (production + diagnostic).
 *
 * Extracted from the F1 read-only NAND diagnostic (ChatGPT Review #22) so the
 * production SPL NAND loader and the F1 diagnostic exercise the SAME validated
 * SFC transport + generic spinand_spl_read backend. If the diagnostic validates
 * the read path, it validates the production code too.
 *
 * Read-only: this module never programs or erases NAND.
 */
#ifndef __X1600_SPINAND_H
#define __X1600_SPINAND_H

#include <linux/types.h>
#include <linux/mtd/spinand_spl.h>
#include <ingenic_sfc.h>

/* SFC clock for the SPI-NAND path. 10 MHz single-bit matches the DTB setting
 * the NAND was validated with in Linux (Track B). */
#define X1600_SPINAND_HZ 10000000

/* The shared SFC device (uncached KSEG1 alias of the SFC registers). */
extern struct ingenic_sfc x1600_spinand_sfc;

/* Initialize the SFC for SPI-NAND (clock gate -> rate -> pinmux -> reset).
 * Returns 0 on success, negative errno otherwise. */
int x1600_spinand_sfc_init(void);

/* The spinand_spl transfer callback backed by the Ingenic SFC engine. This is
 * the .transfer function for struct spinand_spl. */
int x1600_spinand_transfer(void *priv, const u8 *cmd, unsigned int cmd_len,
			   void *data, unsigned int data_len);

/* Build a struct spinand_spl for the GigaDevice GD5F1GM7 (0xd8:0x91) clone with
 * the F1-validated chip geometry. @first_block / @block_count bound the logical
 * address space (partition-relative for production; whole-device for the F1
 * diagnostic). @out is filled in and returned. */
struct spinand_spl x1600_spinand_nand_config(u32 first_block, u32 block_count);

/* Read the SPI-NAND chip ID (opcode 0x9f + 1 dummy byte). Returns 0 on success
 * and stores the 2-byte ID in @id, negative errno otherwise. */
int x1600_spinand_read_id(u8 id[2]);

/* Raw feature-register read (0x0f) / write (0x1f) through the SFC engine. */
int x1600_spinand_get_feature(u8 reg, u8 *value);
int x1600_spinand_set_feature(u8 reg, u8 value);

#endif /* __X1600_SPINAND_H */
