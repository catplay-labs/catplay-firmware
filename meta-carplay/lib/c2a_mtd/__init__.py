"""Geometry shared by command-line MTD partitions and flash image assembly."""
import re


def _size(value):
    match = re.fullmatch(r"(0[xX][0-9a-fA-F]+|[0-9]+)([kKmMgG]?)", value)
    if not match:
        raise ValueError(f"Invalid MTD size: {value!r}")
    number, suffix = match.groups()
    return int(number, 16 if number.lower().startswith("0x") else 10) * {
        "": 1, "k": 1024, "m": 1024**2, "g": 1024**3,
    }[suffix.lower()]


def partition(parts, flash_size, name):
    """Return geometry for modern NOR or NAND with a reserved uboot region."""
    master, separator, entries = parts.partition(":")
    if not separator or not re.fullmatch(r"[A-Za-z0-9_.-]+", master):
        raise ValueError("Invalid MTD master")
    flash_size = int(flash_size)
    result = {}
    offset = 0
    tokens = entries.split(",")
    names = ("boot0", "kernel", "persist")
    if len(tokens) == 4:
        names = ("boot0", "uboot", "kernel", "persist")
    elif len(tokens) != 3:
        raise ValueError("Modern MTD requires boot0, optional uboot, kernel and persist")
    for expected, token in zip(names, tokens):
        match = re.fullmatch(r"([^()]+)\((boot0|uboot|kernel|persist)\)", token)
        if not match or match[2] != expected:
            raise ValueError(f"MTD partitions must be ordered {', '.join(names)}")
        raw = match[1]
        if raw == "-" and expected != "persist":
            raise ValueError("Only persist may consume the remaining flash")
        size = flash_size - offset if raw == "-" else _size(raw)
        if size <= 0 or size % 4096 or offset + size > flash_size:
            raise ValueError("MTD regions must be positive, 4 KiB aligned and fit flash")
        result[expected] = (offset, size)
        offset += size
    if offset != flash_size:
        raise ValueError("MTD regions must cover the entire flash")
    return result[name]
