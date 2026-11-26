"""Allwinner FEL USB transport shared by recovery loaders."""
from __future__ import annotations

import struct
from typing import Optional

import usb.core
import usb.util

AW_USB_VID = 0x1F3A
AW_USB_PID = 0xEFE8
AW_USB_READ = 0x11
AW_USB_WRITE = 0x12
AW_FEL_VERSION = 0x001
AW_FEL_1_WRITE = 0x101
AW_FEL_1_EXEC = 0x102
AW_FEL_1_READ = 0x103
USB_TIMEOUT_MS = 10000
AW_USB_MAX_BULK_SEND = 512 * 1024
AW_USB_MAX_BULK_RECV = 512 * 1024

class FelBootError(RuntimeError):
    pass


class SunxiFel:
    def __init__(
        self,
        vid: int = AW_USB_VID,
        pid: int = AW_USB_PID,
        timeout_ms: int = USB_TIMEOUT_MS,
    ) -> None:
        self.vid = vid
        self.pid = pid
        self.timeout_ms = timeout_ms
        self.dev: Optional[usb.core.Device] = None
        self.ep_in = None
        self.ep_out = None
        self.interface = 0
        self.scratchpad: Optional[int] = None

    def open(self) -> None:
        dev = usb.core.find(idVendor=self.vid, idProduct=self.pid)
        if dev is None:
            raise FelBootError(f"Allwinner FEL device {self.vid:04x}:{self.pid:04x} not found")

        self.dev = dev
        try:
            cfg = dev.get_active_configuration()
        except usb.core.USBError:
            dev.set_configuration()
            cfg = dev.get_active_configuration()

        intf = cfg[(0, 0)]
        self.interface = intf.bInterfaceNumber

        try:
            if dev.is_kernel_driver_active(self.interface):
                dev.detach_kernel_driver(self.interface)
        except (NotImplementedError, usb.core.USBError):
            pass

        usb.util.claim_interface(dev, self.interface)

        self.ep_out = usb.util.find_descriptor(
            intf,
            custom_match=lambda e: (
                usb.util.endpoint_direction(e.bEndpointAddress) == usb.util.ENDPOINT_OUT
                and usb.util.endpoint_type(e.bmAttributes) == usb.util.ENDPOINT_TYPE_BULK
            ),
        )
        self.ep_in = usb.util.find_descriptor(
            intf,
            custom_match=lambda e: (
                usb.util.endpoint_direction(e.bEndpointAddress) == usb.util.ENDPOINT_IN
                and usb.util.endpoint_type(e.bmAttributes) == usb.util.ENDPOINT_TYPE_BULK
            ),
        )
        if self.ep_out is None or self.ep_in is None:
            self.close()
            raise FelBootError("Failed to find FEL bulk IN/OUT endpoints")

    def close(self) -> None:
        if self.dev is None:
            return
        try:
            usb.util.release_interface(self.dev, self.interface)
        except Exception:
            pass
        try:
            usb.util.dispose_resources(self.dev)
        except Exception:
            pass
        self.dev = None
        self.ep_in = None
        self.ep_out = None

    def __enter__(self) -> "SunxiFel":
        self.open()
        return self

    def __exit__(self, exc_type, exc, tb) -> None:
        self.close()

    def bulk_send(self, data: bytes, max_chunk: int = AW_USB_MAX_BULK_SEND) -> None:
        assert self.ep_out is not None
        view = memoryview(data)
        offset = 0
        while offset < len(data):
            chunk = view[offset:offset + max_chunk]
            written = self.ep_out.write(chunk, timeout=self.timeout_ms)
            if written <= 0:
                raise FelBootError(f"USB bulk write failed at offset 0x{offset:x}")
            offset += written

    def bulk_recv(self, length: int) -> bytes:
        assert self.ep_in is not None
        chunks: list[bytes] = []
        remaining = length
        while remaining > 0:
            data = bytes(self.ep_in.read(min(remaining, AW_USB_MAX_BULK_RECV), timeout=self.timeout_ms))
            if not data:
                raise FelBootError("USB bulk read returned no data")
            chunks.append(data)
            remaining -= len(data)
        return b"".join(chunks)

    def send_usb_request(self, request: int, length: int) -> None:
        packet = struct.pack(
            "<8sIIHI10s",
            b"AWUC\0\0\0\0",
            length,
            0x0C000000,
            request,
            length,
            b"\0" * 10,
        )
        self.bulk_send(packet)

    def read_usb_response(self) -> None:
        response = self.bulk_recv(13)
        if response[:4] != b"AWUS":
            raise FelBootError(f"Unexpected FEL USB response: {response!r}")

    def usb_write(self, data: bytes) -> None:
        self.send_usb_request(AW_USB_WRITE, len(data))
        self.bulk_send(data)
        self.read_usb_response()

    def usb_read(self, length: int) -> bytes:
        self.send_usb_request(AW_USB_READ, length)
        data = self.bulk_recv(length)
        self.read_usb_response()
        return data

    def send_fel_request(self, request: int, addr: int, length: int) -> None:
        self.usb_write(struct.pack("<IIII", request, addr, length, 0))

    def read_fel_status(self) -> None:
        self.usb_read(8)

    def version(self) -> str:
        self.send_fel_request(AW_FEL_VERSION, 0, 0)
        raw = self.usb_read(32)
        self.read_fel_status()
        sig, soc_raw, unknown_0a, protocol, unknown_12, unknown_13, scratchpad, pad0, pad1 = struct.unpack(
            "<8sIIHBBIII", raw
        )
        soc_id = (soc_raw >> 8) & 0xFFFF
        self.scratchpad = scratchpad
        signature = sig.rstrip(b"\0").decode("ascii", errors="replace")
        return (
            f"AWUSBFEX soc={soc_id:08x}({soc_id:04X}) "
            f"{signature} ver={unknown_0a} protocol={protocol} "
            f"scratchpad=0x{scratchpad:08x} pad=0x{pad0:08x},0x{pad1:08x}"
        )

    def write(self, addr: int, data: bytes) -> None:
        if not data:
            return
        self.send_fel_request(AW_FEL_1_WRITE, addr, len(data))
        self.usb_write(data)
        self.read_fel_status()

    def read(self, addr: int, length: int) -> bytes:
        if length == 0:
            return b""
        self.send_fel_request(AW_FEL_1_READ, addr, length)
        data = self.usb_read(length)
        self.read_fel_status()
        return data

    def execute(self, addr: int) -> None:
        self.send_fel_request(AW_FEL_1_EXEC, addr, 0)
        self.read_fel_status()
