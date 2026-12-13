/* SPDX-License-Identifier: GPL-2.0+ */
/*
 * X1600 thin NAND-aware TPL — shared self-contained SPL-uImage loader.
 *
 * ChatGPT Review #27 (F2.2b): the image VERIFICATION layer is a self-contained
 * production function, INDEPENDENT of both the storage backend (NAND in
 * production, a bounded RAM fixture in the F2.2b test) and the execution
 * handoff (the production TPL returns to the boot framework; the F2.2b test
 * records + clean-returns). It enforces the SAME strict contract as CatPlay's
 * mk-nor-image.py packager — the TPL has exactly one purpose: loading the
 * expected uncompressed X1600 SPL uImage at 0x81800000.
 *
 * It does NOT transfer control to the loaded image, and it does NOT rely on the
 * generic SPL framework's deferred payload-CRC check (which runs AFTER a
 * registered loader returns and would be bypassed by a direct ROM return). All
 * header + payload CRC verification happens HERE, over the actual loaded
 * destination bytes.
 *
 * Reuses the static-inline image_get_*() accessors + image_get_header_size()
 * (always available, no link dependency). The header CRC is computed INLINE
 * (copy the header, zero bytes 4-7, crc32, compare) and the payload CRC is
 * computed directly over the destination buffer — image_check_hcrc()/
 * image_check_dcrc() are extern (TPL-link risk) and image_check_dcrc() also
 * assumes a contiguous header+payload, which does not hold here.
 *
 * Read-only with respect to storage: never writes or erases NAND.
 */
#ifndef __X1600_TPL_UIMAGE_H
#define __X1600_TPL_UIMAGE_H

#include <linux/types.h>

/* Failure-stage identifiers (distinct from errno; Review #27 §10). */
#define X1600_UIMG_STAGE_NONE        0  /* success */
#define X1600_UIMG_STAGE_SHORT_HDR   1  /* could not read 64-byte header */
#define X1600_UIMG_STAGE_MAGIC       2  /* bad image magic */
#define X1600_UIMG_STAGE_HDR_CRC     3  /* header CRC32 mismatch */
#define X1600_UIMG_STAGE_OS          4  /* os != IH_OS_U_BOOT */
#define X1600_UIMG_STAGE_ARCH        5  /* arch != IH_ARCH_MIPS */
#define X1600_UIMG_STAGE_TYPE        6  /* type != IH_TYPE_FIRMWARE */
#define X1600_UIMG_STAGE_COMP        7  /* compression != IH_COMP_NONE */
#define X1600_UIMG_STAGE_LOAD_ADDR   8  /* load != expected */
#define X1600_UIMG_STAGE_ENTRY       9  /* entry != expected */
#define X1600_UIMG_STAGE_SIZE_ZERO   10 /* ih_size == 0 */
#define X1600_UIMG_STAGE_SIZE_BOUNDS 11 /* ih_size exceeds storage/DDR bounds */
#define X1600_UIMG_STAGE_SHORT_PAYLOAD 12 /* could not read ih_size bytes */
#define X1600_UIMG_STAGE_PAYLOAD_CRC 13 /* destination CRC32 mismatch */

/* Storage read callback: read `len` bytes at `offset` into `buf`. Returns the
 * number of bytes read, or a negative errno. Production maps this to
 * spinand_spl_read(); the F2.2b test maps it to a bounded RAM-fixture copy. */
typedef int (*x1600_uimage_read_t)(void *ctx, ulong offset, ulong len,
				   void *buf);

/* Result of a load attempt (Review #27 §10 mailbox fields). */
struct x1600_uimage_load_result {
	int rc;                 /* 0 = success; negative = errno */
	int failure_stage;      /* X1600_UIMG_STAGE_* — exact rejection reason */
	ulong load_addr;        /* validated load address (ih_load) */
	ulong entry_point;      /* validated entry point (ih_ep) */
	uint32_t payload_size;  /* ih_size (payload bytes, excl. 64-byte header) */
	uint32_t payload_crc_expected; /* image_get_dcrc() reference */
	uint32_t payload_crc_actual;   /* CRC32 over the loaded destination */
	uint32_t header_crc_expected;  /* image_get_hcrc() reference */
	uint32_t header_crc_actual;    /* computed header CRC32 */
};

/*
 * Load + verify an X1600 SPL uImage via the storage callback.
 *
 *   read      storage read callback (NAND or RAM fixture)
 *   ctx       callback context
 *   dest      destination address for the payload (must equal ih_load; the
 *             contract requires ih_load == X1600_UIMAGE_SPL_LOAD)
 *   payload_max  smaller of the storage and DDR destination capacity bounds
 *   result    filled with the rc + failure stage + CRCs + metadata
 *
 * Returns 0 on success (header CRC valid, payload CRC valid, load/entry ==
 * X1600_UIMAGE_SPL_LOAD, size within bounds); a negative errno otherwise. The
 * failure_stage pinpoints the exact rejection. NEVER transfers control.
 */
int x1600_tpl_uimage_load(x1600_uimage_read_t read, void *ctx, ulong dest,
			  ulong payload_max,
			  struct x1600_uimage_load_result *result);

/* The strict contract constants (mk-nor-image.py parity). */
#define X1600_UIMAGE_SPL_LOAD   0x81800000UL
#define X1600_UIMAGE_SPL_ENTRY  0x81800000UL
/* Storage upper bound: boot0 eraseblock end 0x20000 - SPL offset 0x5000 - 64B
 * header. The DDR destination has the same 1 MiB gap below its 0x81900000 BSS
 * boundary, so production may use this bound directly. */
#define X1600_UIMAGE_PAYLOAD_MAX  (0x20000 - 0x5000 - 0x40)

#endif /* __X1600_TPL_UIMAGE_H */