// SPDX-License-Identifier: GPL-2.0+
/*
 * X1600 SPI-NAND shared backend (production + diagnostic).
 *
 * Extracted from the F1 read-only NAND diagnostic (ChatGPT Review #22). The
 * production SPL NAND loader and the F1 diagnostic both use this backend, so
 * diagnostic validation validates the production read path.
 *
 * Read-only: never programs or erases NAND.
 *
 * The generic reader (patch 0038, spinand_spl_read) emits four transaction
 * shapes; cmd[0] is the opcode, cmd[1..] are big-endian address bytes, and the
 * data phase (if any) is a buffer transfer:
 *   page load      {0x13, p>>16, p>>8, p}          -> 3 addr bytes, no data
 *   get feature    {0x0f, reg}        + 1 byte in  -> 1 addr byte, data in
 *   set feature    {0x1f, reg, value}              -> 2 addr bytes, no data
 *   cache read     {0x03, c>>8, c}    + data out   -> 2 addr bytes, data in
 *
 * GD5F1GM7 (0xd8:0x91) cache-read (0x03/0x0B) requires ONE dummy byte (8 dummy
 * clock cycles) after the column address (GigaDevice datasheet Rev 1.5 p13/p18;
 * Linux gigadevice.c read-cache variants use dummy-byte count 1). The dummy
 * phase is detected from the OPCODE + presence of a data phase — NOT from the
 * value of a trailing command byte — so a legitimate address byte that happens
 * to be 0xff (e.g. page 0x00ff) is never mistaken for a dummy placeholder
 * (ChatGPT Review #22 hardening).
 */
#include <config.h>
#include <asm/io.h>
#include <linux/errno.h>
#include <linux/types.h>
#include <x1600-spinand.h>
#include <mach/x1600.h>
#include <ingenic_sfc.h>
#include <linux/mtd/spinand_spl.h>

/* The shared SFC device. X1600_SFC_BASE is the uncached KSEG1 alias. */
struct ingenic_sfc x1600_spinand_sfc = {
	.base = X1600_SFC_BASE,
};

/* Mirror of x1600_sfc_setup() (TPL-only in patch 0061) using the shared
 * primitives available in SPL: clock gate -> set rate -> pinmux -> reset. */
int x1600_spinand_sfc_init(void)
{
	long rate;

	if (!X1600_SPINAND_HZ || X1600_SPINAND_HZ > X1600_SFC_MAX_HZ)
		return -EINVAL;
	x1600_sfc_clk_gate(X1600_CPM_BASE, true);
	rate = x1600_sfc_clk_set_rate(X1600_CPM_BASE, X1600_MPLL_RATE,
				      X1600_SPINAND_HZ * X1600_SFC_CLOCK_DIV);
	if (rate < 0)
		return (int)rate;
	x1600_sfc_pinmux(X1600_GPIO_BASE);
	ingenic_sfc_reset(&x1600_spinand_sfc, rate);
	return 0;
}

int x1600_spinand_transfer(void *priv, const u8 *cmd, unsigned int cmd_len,
			   void *data, unsigned int data_len)
{
	struct ingenic_sfc *sfc = priv;
	struct ingenic_sfc_op op = { 0 };
	unsigned int i;

	if (!cmd || !cmd_len || cmd_len > 5)
		return -EINVAL;

	op.opcode = cmd[0];
	op.addr_nbytes = cmd_len - 1;

	/* Hardened dummy-phase detection (Review #22): the GD5F1GM7 cache-read
	 * (0x03 standard / 0x0B fast) requires one dummy byte (8 clocks) after the
	 * column address. Detect it from the OPCODE + a data phase — never from a
	 * trailing 0xff command byte — so a legitimate address byte equal to 0xff
	 * (e.g. page 0x00ff, column 0x00ff) is never consumed as a dummy. */
	if (data_len && (cmd[0] == 0x03 || cmd[0] == 0x0B)) {
		op.addr_nbytes = cmd_len - 2; /* drop the reader's dummy placeholder */
		op.dummy_bits = 8;            /* one dummy byte = 8 clock cycles */
	}

	for (i = 1; i < 1 + op.addr_nbytes; i++)
		op.addr = (op.addr << 8) | cmd[i];
	op.buf = data;
	op.len = data_len;
	op.mode = 0; /* 1-1-1 single line */

	return ingenic_sfc_exec(sfc, &op);
}

struct spinand_spl x1600_spinand_nand_config(u32 first_block, u32 block_count)
{
	struct spinand_spl nand = {
		.transfer = x1600_spinand_transfer,
		.priv = &x1600_spinand_sfc,
		/* F1-validated GigaDevice GD5F1GM7 (0xd8:0x91) geometry:
		 * 2048 data + 128 OOB, 64 pages/block, on-die ECC 8bit/512B. */
		.page_size = 2048,
		.page_count = 65536,
		.pages_per_block = 64,
		.first_block = first_block,
		.block_count = block_count,
		.oob_size = 128,
		.io_chunk = 2048,
		.cache_read_opcode = 0x03,
		.column_addr_bytes = 2,
		.dummy_bytes = 1,
		/* GD5F1GM7 ECC status: C0 bits 4-5 (0x30); bit5 (0x20) =
		 * uncorrectable. (Was 0x70/0x70 — wrong mask.) */
		.ecc_mask = 0x30,
		.ecc_uncorrectable = 0x20,
	};

	return nand;
}

int x1600_spinand_read_id(u8 id[2])
{
	struct ingenic_sfc_op op = {
		.opcode = 0x9f,
		.dummy_bits = 8, /* OPCODE_DUMMY method: ID follows 1 dummy byte */
		.buf = id,
		.len = 2,
	};

	return ingenic_sfc_exec(&x1600_spinand_sfc, &op);
}

int x1600_spinand_get_feature(u8 reg, u8 *value)
{
	struct ingenic_sfc_op op = {
		.opcode = 0x0f,
		.addr_nbytes = 1,
		.addr = reg,
		.buf = value,
		.len = 1,
	};

	return ingenic_sfc_exec(&x1600_spinand_sfc, &op);
}

int x1600_spinand_set_feature(u8 reg, u8 value)
{
	u8 cmd[] = { 0x1f, reg, value };

	return x1600_spinand_transfer(&x1600_spinand_sfc, cmd, sizeof(cmd),
				      NULL, 0);
}
