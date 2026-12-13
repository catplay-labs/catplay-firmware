// SPDX-License-Identifier: GPL-2.0+
/*
 * X1600 production NAND-aware SPL: load the Linux FIT from SPI-NAND.
 *
 * ChatGPT Review #23. Reuses the shared X1600_SPINAND_BACKEND (the same SFC
 * transport + GigaDevice GD5F1GM7 geometry the F1 diagnostic validated) and the
 * generic non-DM SPI-NAND reader (SPL_MTD_SPI_NAND, patch 0038), with
 * PARTITION-RELATIVE addressing derived from the CatPlay partition layout
 * (CONFIG_X1600_NAND_KERNEL_OFFSET / SIZE, injected by u-boot-x1600.inc from
 * C2A_MTD_KERNEL_OFFSET / C2A_MTD_KERNEL_SIZE_BYTES).
 *
 * Read-only: never writes or erases NAND. FIT-only (rejects legacy images);
 * legacy support stays available in the overall config for the future TPL-to-SPL
 * stage but is not used here. The existing X1600 Linux handoff (patch 0062
 * flash-linux.c: spl_start_uboot / spl_get_load_buffer / spl_board_prepare_for_linux
 * / board_fit_config_name_match) is UNCHANGED.
 */
#include <config.h>
#include <image.h>
#include <spl.h>
#include <spl_load.h>
#include <errno.h>
#include <linux/types.h>
#include <linux/mtd/spinand_spl.h>
#include <x1600-spinand.h>

#if defined(CONFIG_X1600_SPL_NAND) && defined(CONFIG_SPL_MTD_SPI_NAND) && \
    defined(CONFIG_SPL_SPI_INGENIC_SFC)

/* NAND eraseblock size (GD5F1GM7: 2048-byte page x 64 pages = 128 KiB). */
#define X1600_NAND_ERASE_SIZE 0x20000u

/* Derive the partition-relative geometry from the BitBake-injected kernel
 * partition offset/size (ChatGPT Review #23: do NOT hardcode 16/192). The reader
 * applies the partition offset ONCE via first_block, so the FIT is read at
 * logical offset 0 within the kernel partition. */
#define X1600_NAND_FIRST_BLOCK \
	((CONFIG_X1600_NAND_KERNEL_OFFSET) / X1600_NAND_ERASE_SIZE)
#define X1600_NAND_BLOCK_COUNT \
	((CONFIG_X1600_NAND_KERNEL_SIZE) / X1600_NAND_ERASE_SIZE)

/* Build-time alignment + capacity assertions (Review #23): the kernel partition
 * must be eraseblock-aligned and fit within the device. */
_Static_assert((CONFIG_X1600_NAND_KERNEL_OFFSET) % X1600_NAND_ERASE_SIZE == 0,
	       "X1600 NAND kernel offset not eraseblock-aligned");
_Static_assert((CONFIG_X1600_NAND_KERNEL_SIZE) % X1600_NAND_ERASE_SIZE == 0,
	       "X1600 NAND kernel size not eraseblock-aligned");
_Static_assert(X1600_NAND_FIRST_BLOCK + X1600_NAND_BLOCK_COUNT <= 1024,
	       "X1600 NAND kernel partition exceeds device block count");

/* SPL read callback backed by the generic reader. Block length is 1, so offsets
 * and lengths are expressed in BYTES (no sector conversions). The reader already
 * handles unaligned + cross-page reads. */
static ulong x1600_spinand_load_read(struct spl_load_info *load, ulong offset,
				     ulong size, void *buf)
{
	struct spinand_spl *nand = load->priv;

	return spinand_spl_read(nand, offset, size, buf) ? 0 : size;
}

static int spl_x1600_spinand_load_image(struct spl_image_info *spl_image,
					struct spl_boot_device *bootdev)
{
	struct legacy_img_hdr *header =
		spl_get_load_buffer(-sizeof(*header), sizeof(*header));
	u8 id[2];
	int ret;

	/* 1. SFC init + chip identification (expect GigaDevice 0xd8:0x91). */
	ret = x1600_spinand_sfc_init();
	if (ret)
		return ret;

	ret = x1600_spinand_read_id(id);
	if (ret)
		return ret;
	if (id[0] != 0xd8 || id[1] != 0x91)
		return -ENODEV;

	/* 2. Partition-relative geometry (offset applied ONCE via first_block;
	 *    the FIT is read at logical offset 0 within the kernel partition). */
	struct spinand_spl nand =
		x1600_spinand_nand_config(X1600_NAND_FIRST_BLOCK,
					  X1600_NAND_BLOCK_COUNT);
	struct spl_load_info load;

	spl_load_init(&load, x1600_spinand_load_read, &nand, 1);

	/* 3. Read the image header at partition-relative offset 0. */
	ret = spinand_spl_read(&nand, 0, sizeof(*header), header);
	if (ret)
		return ret;

	/* 4. FIT-only: require the FDT/FIT magic; reject legacy images. */
	if (image_get_magic(header) != FDT_MAGIC)
		return -ENODEV;

	/* 5. Load the FIT (kernel + DTB + integrity verification). The existing
	 *    X1600 Linux handoff (flash-linux.c) is unchanged. */
	return spl_load_simple_fit(spl_image, &load, 0, header);
}

SPL_LOAD_IMAGE_METHOD("X1600 SPI NAND", 0, BOOT_DEVICE_NAND,
		      spl_x1600_spinand_load_image);

#endif /* CONFIG_X1600_SPL_NAND && CONFIG_SPL_MTD_SPI_NAND && CONFIG_SPL_SPI_INGENIC_SFC */
