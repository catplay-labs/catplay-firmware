// SPDX-License-Identifier: GPL-2.0+
/*
 * Shared self-contained SPL-uImage loader for the X1600 thin NAND TPL.
 *
 * This is the image-verification layer only (ChatGPT Review #27). It validates
 * the exact mk-nor-image.py contract, reads exactly the declared bytes through
 * a caller-supplied storage callback, copies them to the SPL destination, and
 * verifies the payload CRC over those destination bytes. It never executes the
 * image and never performs storage I/O itself.
 */
#include <config.h>
#include <errno.h>
#include <image.h>
#include <linux/string.h>
#include <u-boot/crc.h>
#include <x1600-tpl-uimage.h>

static uint32_t uimage_header_crc(const struct legacy_img_hdr *hdr)
{
	struct legacy_img_hdr check;

	memcpy(&check, hdr, sizeof(check));
	check.ih_hcrc = 0;
	return crc32(0, (const unsigned char *)&check, sizeof(check));
}

int x1600_tpl_uimage_load(x1600_uimage_read_t read, void *ctx, ulong dest,
			  ulong payload_max,
			  struct x1600_uimage_load_result *result)
{
	struct legacy_img_hdr header __aligned(8);
	struct legacy_img_hdr *hdr = (struct legacy_img_hdr *)&header;
	ulong payload_size;
	int got;

	if (!read || !result)
		return -EINVAL;
	if (dest != X1600_UIMAGE_SPL_LOAD)
		return -EINVAL;

	memset(result, 0, sizeof(*result));
	got = read(ctx, 0, sizeof(header), &header);
	if (got != (int)sizeof(header)) {
		result->rc = got < 0 ? got : -EIO;
		result->failure_stage = X1600_UIMG_STAGE_SHORT_HDR;
		return result->rc;
	}

	if (image_get_magic(hdr) != IH_MAGIC) {
		/* No stored CRC fields are meaningful after a magic mismatch. */
		result->rc = -ENODEV;
		result->failure_stage = X1600_UIMG_STAGE_MAGIC;
		return result->rc;
	}
	result->header_crc_expected = image_get_hcrc(hdr);
	result->header_crc_actual = uimage_header_crc(hdr);
	if (result->header_crc_actual != result->header_crc_expected) {
		result->rc = -EINVAL;
		result->failure_stage = X1600_UIMG_STAGE_HDR_CRC;
		return result->rc;
	}

	if (image_get_os(hdr) != IH_OS_U_BOOT) {
		result->rc = -ENODEV;
		result->failure_stage = X1600_UIMG_STAGE_OS;
		return result->rc;
	}
	if (image_get_arch(hdr) != IH_ARCH_MIPS) {
		result->rc = -ENODEV;
		result->failure_stage = X1600_UIMG_STAGE_ARCH;
		return result->rc;
	}
	if (image_get_type(hdr) != IH_TYPE_FIRMWARE) {
		result->rc = -ENODEV;
		result->failure_stage = X1600_UIMG_STAGE_TYPE;
		return result->rc;
	}
	if (image_get_comp(hdr) != IH_COMP_NONE) {
		result->rc = -ENODEV;
		result->failure_stage = X1600_UIMG_STAGE_COMP;
		return result->rc;
	}
	if (image_get_load(hdr) != X1600_UIMAGE_SPL_LOAD) {
		result->rc = -EINVAL;
		result->failure_stage = X1600_UIMG_STAGE_LOAD_ADDR;
		return result->rc;
	}
	if (image_get_ep(hdr) != X1600_UIMAGE_SPL_ENTRY) {
		result->rc = -EINVAL;
		result->failure_stage = X1600_UIMG_STAGE_ENTRY;
		return result->rc;
	}

	payload_size = image_get_size(hdr);
	result->payload_size = payload_size;
	result->load_addr = image_get_load(hdr);
	result->entry_point = image_get_ep(hdr);
	result->payload_crc_expected = image_get_dcrc(hdr);
	if (payload_size == 0) {
		result->rc = -EINVAL;
		result->failure_stage = X1600_UIMG_STAGE_SIZE_ZERO;
		return result->rc;
	}
	/* Subtraction-only bounds avoid wrapping a corrupt 32-bit size. */
	if (payload_size > payload_max) {
		result->rc = -EOPNOTSUPP;
		result->failure_stage = X1600_UIMG_STAGE_SIZE_BOUNDS;
		return result->rc;
	}

	got = read(ctx, sizeof(header), payload_size, (void *)dest);
	if (got != (int)payload_size) {
		result->rc = got < 0 ? got : -EIO;
		result->failure_stage = X1600_UIMG_STAGE_SHORT_PAYLOAD;
		return result->rc;
	}

	result->payload_crc_actual = crc32(0, (const unsigned char *)dest,
					   payload_size);
	if (result->payload_crc_actual != result->payload_crc_expected) {
		result->rc = -EPERM;
		result->failure_stage = X1600_UIMG_STAGE_PAYLOAD_CRC;
		return result->rc;
	}

	result->rc = 0;
	result->failure_stage = X1600_UIMG_STAGE_NONE;
	return 0;
}