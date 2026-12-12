SUMMARY = "CatPlay - implementation of CarPlay protocol"
LICENSE = "GPL-2.0-only"
LIC_FILES_CHKSUM = "file://${COMMON_LICENSE_DIR}/GPL-2.0-only;md5=801f80980d171dd6425610833a22dbe6"

inherit catplay-src-bundle-local

RDEPENDS:${PN} += "catplay-g-iphone"

FILESEXTRAPATHS:prepend := "${THISDIR}/files:"

S = "${UNPACKDIR}"

CARGO_SRC_DIR = "c2a/catplay_c2a"
#EXCLUDE_FROM_SHLIBS = "1"

# pixman
DEPENDS += "upx-native ffmpeg-mini libsdl2 alsa-lib libusb1 x264 libopus libopusenc libfdk-aac pixman libyuv dbus openssl-slim libjpeg-turbo"

PACKAGE_ARCH:ingenic-x1600 = "ingenic-x1600"

CATPLAY_DEBUG_BUILD ?= "1"
CATPLAY_DEBUG_SYMBOLS ?= "0"

DEBUG_BUILD = "${CATPLAY_DEBUG_BUILD}"

RUSTFLAGS = " -C link-arg=-Wl,--gc-sections "
RUSTFLAGS:append:armv7e = " -C relocation-model=static -C link-arg=-no-pie"
RUSTFLAGS:append:mipsel = " -C relocation-model=static -C link-arg=-no-pie"
RUSTFLAGS:append:riscv32 = " -C relocation-model=static -C link-arg=-no-pie"
# ARMv5 musl cannot directly apply unaligned R_ARM_RELATIVE relocations.
RUSTFLAGS:append:armv5 = " -C relocation-model=static -C link-arg=-no-pie"
#RUSTFLAGS:append:mipsarch = " -C target-feature=+strict-align"

# LLD leaves some MIPS non-PIE GOT call slots unresolved (for example the
# pixman getenv call), causing an immediate jump to address zero at startup.
# Use the GNU linker for this MIPS executable, as for other affected recipes.
LDFLAGS:append:mipsel = " -fuse-ld=bfd"
LDFLAGS:remove:mipsel = "-fuse-ld=lld"

# Link atomic helpers statically without making the whole binary static.
RUSTFLAGS:append:mipsel = " -C link-arg=-Wl,-Bstatic,-latomic,-Bdynamic"
RUSTFLAGS:append:riscv32 = " -C link-arg=-Wl,-Bstatic,-latomic,-Bdynamic"

INHIBIT_PACKAGE_STRIP = "${CATPLAY_DEBUG_SYMBOLS}"
inherit c2a-rust-app

# Stable rustc uses the OE ARM tune for codegen but hides v5te and neon
# from cfg(target_feature). Revisit once both ARM cfgs are stable.
export RUSTC_BOOTSTRAP = "1"

require catplay-svc.inc
require ffmpeg-hack.inc
