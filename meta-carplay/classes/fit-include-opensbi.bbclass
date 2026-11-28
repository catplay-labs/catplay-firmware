# Select OpenSBI in the ITS before assembling inline or external FIT payloads.
do_compile[depends] += "virtual/opensbi:do_deploy"

python do_compile:append() {
    from pathlib import Path
    import re
    import shlex
    import subprocess

    its = Path('fit-image.its')
    source = its.read_text()
    # The upstream generator supports one kernel, shared by its DT configs.
    # Replace the firmware loadables with that kernel in every configuration.
    source = re.sub(r'^[ \t]*loadables = [^\n]+;\n', '', source, flags=re.M)
    source, configs = re.subn(
        r'^([ \t]*)kernel = "([^"]+)";',
        lambda m: m[0] + '\n' + m[1] + 'firmware = "opensbi";\n' +
                  m[1] + 'loadables = "' + m[2] + '";',
        source, flags=re.M)
    if not configs:
        bb.fatal('fit-include-opensbi requires a kernel configuration')

    # Keep boot firmware before the flash-only rootfs so staging proper can
    # read the boot payload prefix without copying the whole filesystem.
    rootfs = re.search(r'^[ \t]*rootfs \{', source, flags=re.M)
    opensbi = re.search(r'^([ \t]*)opensbi \{.*?^\1\};\n', source, flags=re.M | re.S)
    if rootfs and opensbi and opensbi.start() > rootfs.start():
        source = (source[:rootfs.start()] + opensbi[0] +
                  source[rootfs.start():opensbi.start()] + source[opensbi.end():])

    its.write_text(source)
    command = [d.getVar('UBOOT_MKIMAGE')]
    if d.getVar('UBOOT_MKIMAGE_DTCOPTS'):
        command += ['-D', d.getVar('UBOOT_MKIMAGE_DTCOPTS')]
    command += shlex.split(d.getVar('FIT_MKIMAGE_EXTRA_OPTS') or '')
    subprocess.run(command + ['-f', str(its), 'fitImage'], check=True)
}
