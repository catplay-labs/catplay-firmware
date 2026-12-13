// SPDX-License-Identifier: GPL-2.0+
/*
 * X1600 NAND TPL — F2.4 PRODUCTION autonomous NAND-resident SPL boot.
 *
 * PURPOSE: the autonomous first stage the X1600 BootROM loads from SFC NAND.
 * Unlike the F2.2d/F2.3a diagnostic variants (which clean-return to the host),
 * this TPL runs start-to-finish in ONE pass with NO host dependency: the
 * BootROM loads it into the 36 KiB boot-cache, it initializes DDR, enters
 * board_init_r(), the framework dispatches the registered physical-NAND loader,
 * which reads + verifies the SPL uImage from PHYSICAL NAND, and on success the
 * framework performs the MIPS jump_to_image() handoff to the SPL at
 * 0x81800000. The SPL (x1600-spl-nand.c) then loads the Linux FIT from NAND and
 * boots Linux. NO clean-return, NO diagnostic mailbox, NO host trigger.
 *
 * ASSEMBLY FROM PROVEN PIECES (do NOT reinvent — ChatGPT Review #35):
 *   - F2.2d (tpl-nand-framework-test.c): board_init_r + framework dispatch +
 *     registered BOOT_DEVICE_NAND loader + the F2.2c destination-visibility
 *     sequence (range D-cache flush + bridge drain + uncached CRC). The handoff
 *     mechanism: the loader returns 0 with populated spl_image so the framework
 *     jump_to_image()s to the SPL.
 *   - F2.3a (tpl-nand-physical-test.c): the physical-NAND read callback
 *     (pt_nand_read -> spinand_spl_read) + SFC init + NAND geometry config. The
 *     NAND read path (partition-relative, first_block applied once).
 *   - x1600-tpl-uimage.h: the shared strict SPL-uImage loader + validator.
 *
 * THE ONE DIFFERENCE from the diagnostic variants: on loader SUCCESS this TPL
 * POPULATES spl_image and RETURNS 0 (the framework jumps to the SPL). The
 * diagnostic variants clean-return instead. The production handoff is the
 * SAME framework jump_to_image() F2.2d proved against a RAM fixture; here the
 * source is physical NAND (F2.3a's proven read path).
 *
 * SOURCE REGION + ADDRESSING (F2.3a Q6.1, hardware-validated): the SPL uImage
 * lives in the uboot partition. The read callback supplies partition-relative
 * logical reads; spinand_spl_read() applies first_block ONCE via its
 * bad-block-aware mapping. The production SPL uImage is at the uboot partition
 * (the mk-nand-image.py bundle places it at boot0 offset 0x5000; but for a
 * NAND-resident SPL the SPL uImage is in the uboot partition at logical 0).
 *
 * Read-only with respect to storage: never writes or erases NAND. Isolated
 * variant (nand-tpl-boot); does NOT affect production nand-tpl, recovery, NOR,
 * or any baseline artifact (inert unless CONFIG_X1600_TPL_NAND_BOOT).
 */
#include <config.h>
#include <cpu_func.h>
#include <errno.h>
#include <hang.h>
#include <init.h>
#include <linux/string.h>
#include <linux/mtd/spinand_spl.h>
#include <asm/addrspace.h>
#include <asm/cache.h>
#include <asm/global_data.h>
#include <spl.h>
#include <spl_load.h>
#include <image.h>
#include <u-boot/crc.h>
#include <x1600_boot.h>
#include <x1600-spinand.h>
#include <x1600-tpl-uimage.h>

#if defined(CONFIG_X1600_TPL_NAND_BOOT)

/* Uncached KSEG1 view of the SPL execution destination (0x81800000), used by
 * the post-maintenance uncached CRC assertion (F2.2c/d-proven). */
#define X1600_NB_DEST_KSEG1     0xa1800000

/* ARCHITECTURE B (ChatGPT Review #36): the SPL uImage lives INSIDE boot0 at
 * file offset 0x5000 (the mk-nand-image.py bundle places TPL @0x800 then the
 * SPL uImage @0x5000). The BootROM does NOT own boot0 after handing off to the
 * TPL — it remains ordinary NAND storage the TPL reads via SFC (F2.2a proved a
 * cache-resident TPL reads physical NAND). So the SPL offset is the VERSIONED
 * contract shared with mk-nand-image.py (SPL_OFFSET). The read callback adds it
 * to the loader's storage-relative offset (x1600_tpl_uimage_load reads the
 * header at storage offset 0). */
#define X1600_NB_SPL_OFFSET     0x5000UL

/* boot0 geometry: the SPL uImage is inside boot0 (physical eraseblocks 0-7 =
 * the 1 MiB boot0 partition). The TPL reads its own boot0 region. NOT the uboot
 * partition (blocks 8-15). */
#define X1600_NB_NAND_FIRST_BLOCK   0u
#define X1600_NB_NAND_BLOCK_COUNT   8u

/* Physical-NAND source context: the spinand_spl geometry configured by the
 * boot runner and consumed by the loader's read callback. */
static struct spinand_spl g_nb_nand;

static void nb_bridge_drain(void)
{
	__asm__ __volatile__(
		".set push\n\t"
		".set noreorder\n\t"
		"lw $0, %0\n\t"
		"nop\n\t"
		".set pop\n\t"
		:
		: "m" (*(volatile u32 *)CKSEG1)
		: "memory");
}

static void nb_commit(void)
{
	__asm__ __volatile__("sync" ::: "memory");
	nb_bridge_drain();
}

/* Physical-NAND read callback for the shared x1600_tpl_uimage_load(). The
 * loader reads the SPL uImage header at STORAGE offset 0, but (architecture B)
 * the uImage actually lives at boot0 file offset 0x5000. So this callback adds
 * X1600_NB_SPL_OFFSET to the loader's storage-relative offset. spinand_spl_read()
 * applies first_block ONCE via its bad-block-aware mapping (F2.3a Q6.1,
 * hardware-validated), so the callback must NOT re-add the partition base — only
 * the SPL offset within boot0. Returns bytes-read (>=0) or a negative errno.
 * NO RAM fallback: a backend error propagates to the loader, which returns a
 * negative errno (the framework then hang()s — bounded by the armed watchdog). */
static int nb_nand_read(void *ctx, ulong offset, ulong len, void *buf)
{
	struct spinand_spl *nand = ctx;
	int ret;

	ret = spinand_spl_read(nand, X1600_NB_SPL_OFFSET + offset, len, buf);
	if (ret)
		return ret;
	return (int)len;
}

/* Registered framework loader: reads the SPL uImage from PHYSICAL NAND via the
 * shared production loader + strict validator. On success it performs the F2.2c
 * destination-visibility sequence, populates spl_image, and returns 0 so the
 * framework jump_to_image()s to the SPL (the production handoff). On failure it
 * returns a negative errno (the framework hang()s — bounded by the watchdog). */
static int x1600_tpl_nand_boot_load(struct spl_image_info *spl_image,
				    struct spl_boot_device *bootdev)
{
	struct x1600_uimage_load_result lr;
	ulong payload_max = X1600_UIMAGE_PAYLOAD_MAX;
	u32 uncached_crc;
	int ret;

	/* 1. Load + verify the SPL uImage from PHYSICAL NAND via the shared
	 *    production loader (header CRC, strict contract, destination CRC).
	 *    The read callback supplies partition-relative logical reads; the
	 *    first_block base was applied once by the runner's nand_config. */
	ret = x1600_tpl_uimage_load(nb_nand_read, &g_nb_nand,
				    X1600_UIMAGE_SPL_LOAD, payload_max, &lr);
	if (ret)
		return ret;

	/* 2. Preserve the ENTIRE proven F2.2c destination-visibility sequence
	 *    (Review #31 Q5): range D-cache writeback + X1600 bridge drain +
	 *    uncached CRC assertion. The framework's jump_to_image flush_cache
	 *    is ADDITIVE to this, not a replacement. */
	flush_dcache_range(X1600_UIMAGE_SPL_LOAD,
			   X1600_UIMAGE_SPL_LOAD + lr.payload_size);
	nb_bridge_drain();

	uncached_crc = crc32(0, (const unsigned char *)X1600_NB_DEST_KSEG1,
			     lr.payload_size);
	if (uncached_crc != lr.payload_crc_actual)
		return -EIO;

	/* 3. Populate the framework image metadata. size = PAYLOAD only (excl.
	 *    the 64-byte uImage header); BSS is SPL-initialized and excluded
	 *    (Review #31 Q4). The framework jump_to_image() then hands off. */
	spl_image->name = "X1600 production NAND SPL";
	spl_image->os = IH_OS_U_BOOT;
	spl_image->load_addr = X1600_UIMAGE_SPL_LOAD;
	spl_image->entry_point = X1600_UIMAGE_SPL_ENTRY;
	spl_image->size = lr.payload_size;
	spl_image->flags = 0;

	nb_commit();
	return 0;
}

SPL_LOAD_IMAGE_METHOD("X1600 NAND TPL production boot", 0, BOOT_DEVICE_NAND,
		      x1600_tpl_nand_boot_load);

/* Autonomous boot main: called by x1600_tpl_main AFTER DDR init (the shared TPL
 * entry has already memset BSS, set gd=&tpl_gdata, probed cache, armed the
 * guard + watchdog, and initialized DDR). ONE PASS, NO host dependency, NO
 * clean-return. Initialize the SFC + NAND geometry (F2.2a-proven cache-resident
 * pattern), then enter board_init_r() — which dispatches the registered
 * physical-NAND loader, which reads + verifies the SPL uImage from boot0@0x5000
 * and returns 0 so the framework jump_to_image()s to the SPL. The SPL then
 * loads the Linux FIT and boots Linux. Non-returning.
 *
 * gd ($k0) is &tpl_gdata (F2.2c/d-proven). We initialise the SFC + NAND geometry
 * + cache probe and then RETURN. The caller (_start, after x1600_tpl_main
 * returns) switches to the DRAM stack (li sp, CONFIG_CUSTOM_SYS_INIT_SP_ADDR -
 * 32) and calls board_init_r() — the framework dispatches the registered
 * physical-NAND loader on a properly-sized DRAM stack (ChatGPT Review #37
 * blocker #1: board_init_r MUST run on the DRAM stack, not the small ROM
 * stack). This mirrors the production NOR flow exactly (x1600_tpl_main returns
 * -> _start sets DRAM stack -> board_init_r). Unlike the diagnostic variants
 * (which publish READY and clean-return to the host), this never returns to the
 * host: board_init_r dispatches the loader, which jumps to the SPL. */
void x1600_tpl_nand_boot_main(void)
{
	u8 id[2];
	int ret;

	/* 1. SFC init for SPI-NAND (TPL clocks; shared backend mirrors
	 *    x1600_sfc_setup). On failure: hang (bounded by the armed watchdog
	 *    started by x1600_tpl_main). */
	ret = x1600_spinand_sfc_init();
	if (ret)
		hang();

	/* 2. Chip ID (expect GigaDevice clone 0xd8:0x91). The read may still be
	 *    valid geometry even on mismatch; proceed regardless. */
	(void)x1600_spinand_read_id(id);
	nb_commit();

	/* 3. NAND geometry: boot0 (physical eraseblocks 0-7). The SPL uImage
	 *    lives INSIDE boot0 at file offset 0x5000 (architecture B, Review
	 *    #36); the read callback adds X1600_NB_SPL_OFFSET. first_block=0 so
	 *    logical offset 0 == physical block 0 == the boot0 BootROM header. */
	g_nb_nand = x1600_spinand_nand_config(X1600_NB_NAND_FIRST_BLOCK,
					      X1600_NB_NAND_BLOCK_COUNT);

	/* 4. Re-probe cache geometry (idempotent, no flush — Review #31 Q2) on
	 *    the survived gd ($k0). Then RETURN so _start switches to the DRAM
	 *    stack and calls board_init_r() (which dispatches the loader on a
	 *    properly-sized stack). Do NOT call board_init_r here: that would run
	 *    on the small ROM stack (Review #37 blocker #1). */
	mips_cache_probe();
}

#endif /* CONFIG_X1600_TPL_NAND_BOOT */
