# Convert the standard initramfs image section before final FIT assembly.
# Retain the upstream image dependency and format selection machinery.
python do_compile:append() {
    from pathlib import Path
    import re
    import shlex
    import subprocess

    if d.getVar('FIT_KERNEL_SIGN_ENABLE') == '1':
        bb.fatal('fit-rootfs-mtd PoC does not support signed FIT images')
    its = Path('fit-image.its')
    source = its.read_text()
    if source.count('ramdisk-1 {') != 1:
        bb.fatal('fit-rootfs-mtd requires exactly one initramfs payload')
    source = source.replace('ramdisk-1 {', 'rootfs {')
    source = source.replace('type = "ramdisk";', 'type = "filesystem";')
    source = re.sub(r'^\s*ramdisk = "ramdisk-1";\n', '\n', source, flags=re.M)
    # Load/entry addresses of a flash-only filesystem have no meaning.
    start = source.index('rootfs {')
    end = source.index('hash', start)
    source = source[:start] + re.sub(r'^\s*(?:load|entry) = .*;\n', '\n', source[start:end], flags=re.M) + source[end:]
    its.write_text(source)
    command = [d.getVar('UBOOT_MKIMAGE')]
    if d.getVar('UBOOT_MKIMAGE_DTCOPTS'):
        command += ['-D', d.getVar('UBOOT_MKIMAGE_DTCOPTS')]
    command += shlex.split(d.getVar('FIT_MKIMAGE_EXTRA_OPTS') or '')
    subprocess.run(command + ['-f', str(its), 'fitImage'], check=True)
}
