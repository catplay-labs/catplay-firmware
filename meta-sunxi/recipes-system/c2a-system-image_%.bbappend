inherit_defer ${@'c2a-offset-helper' if 'imx6ul' in (d.getVar('MACHINEOVERRIDES') or '').split(':') else ''}

DEPENDS:append:imx6ul = " carlinkit-uboot-native parted-native"

C2A_IMX6UL_SIGNED_SPL = "${RECIPE_SYSROOT_NATIVE}${libexecdir}/u-boot-carlinkit.imx.nohdr"
C2A_IMX6UL_CSF = "${RECIPE_SYSROOT_NATIVE}${libexecdir}/u-boot-carlinkit.csf"
C2A_IMX6UL_MBR = "${WORKDIR}/imx6ul-mbr.bin"

do_image_c2aflash[prefuncs] =+ "${@'imx6ul_prepare_c2aflash_mbr' if 'imx6ul' in (d.getVar('MACHINEOVERRIDES') or '').split(':') else ''}"

python imx6ul_prepare_c2aflash_mbr() {
    import os
    from pathlib import Path
    import random
    import subprocess
    from tempfile import TemporaryDirectory

    # WIC initialized an empty MSDOS partition table even with --no-table.
    # Keep its MBR and reproducible disk identifier in the raw SPI image.
    workdir = d.getVar("WORKDIR")
    with TemporaryDirectory(dir=workdir) as tmp:
        disk = Path(tmp) / "disk.img"
        with disk.open("wb") as out:
            out.truncate(int(d.getVar("C2A_FLASH_SIZE_BYTES"), 0))

        env = dict(os.environ, PARTED_SECTOR_SIZE="512")
        subprocess.run(["parted", "-s", str(disk), "mklabel", "msdos"], env=env, check=True)
        with disk.open("rb") as image:
            mbr = bytearray(image.read(512))

    seed = int(d.getVar("SOURCE_DATE_EPOCH"))
    mbr[0x1b8:0x1bc] = random.Random(seed).randint(1, 0xffffffff).to_bytes(4, "little")
    Path(d.getVar("C2A_IMX6UL_MBR")).write_bytes(mbr)
}
