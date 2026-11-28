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
    """Return (offset, size) for the three contiguous modern NOR regions."""
    master, separator, entries = parts.partition(":")
    if not separator or not re.fullmatch(r"[A-Za-z0-9_.-]+", master):
        raise ValueError("Invalid MTD master")
    flash_size = int(flash_size)
    result = {}
    offset = 0
    tokens = entries.split(",")
    if len(tokens) != 3:
        raise ValueError("Modern NOR requires boot0, kernel and persist")
    for expected, token in zip(("boot0", "kernel", "persist"), tokens):
        match = re.fullmatch(r"([^()]+)\((boot0|kernel|persist)\)", token)
        if not match or match[2] != expected:
            raise ValueError("MTD partitions must be ordered boot0, kernel, persist")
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
