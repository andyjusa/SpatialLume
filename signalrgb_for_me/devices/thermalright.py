from __future__ import annotations

import io
import struct
import threading
import time
from dataclasses import dataclass
from typing import Any

from PIL import Image

from .base import HardwareBusyError, HardwareUnavailableError


@dataclass(frozen=True, slots=True)
class ThermalrightModel:
    model_id: int
    name: str
    width: int
    height: int
    encoding: str = "JPEG"


class ThermalrightLcd:
    """Raw USB bulk LCD backend used by the Thermalright TL-M10 VISION."""

    vendor_id = 0x87AD
    product_id = 0x70DB
    out_endpoint = 0x01
    in_endpoint = 0x81
    magic = bytes((0x12, 0x34, 0x56, 0x78))
    read_size = 1024
    write_chunk_size = 16 * 1024
    models = {
        0x41: ThermalrightModel(0x41, "TL-M10 VISION", 1920, 462),
        0x42: ThermalrightModel(0x42, "TL-M10 VISION", 1920, 462),
    }

    def __init__(self, usb_device: Any | None = None) -> None:
        self._device = usb_device
        self.model: ThermalrightModel | None = None
        self.last_frame_bytes = 0
        self.last_frame_at: float | None = None
        self.frames_sent = 0
        self._last_packet: bytes | None = None
        self._write_lock = threading.RLock()

    @staticmethod
    def _usb_backend() -> Any:
        try:
            import libusb_package
        except ImportError:
            return None
        return libusb_package.get_libusb1_backend()

    @classmethod
    def discover(cls) -> list[Any]:
        try:
            import usb.core
        except ImportError as exc:
            raise HardwareUnavailableError(
                "pyusb and libusb-package are required for TL-M10 control"
            ) from exc
        return list(
            usb.core.find(
                find_all=True,
                idVendor=cls.vendor_id,
                idProduct=cls.product_id,
                backend=cls._usb_backend(),
            )
            or []
        )

    def open(self) -> None:
        if self._device is None:
            devices = self.discover()
            if not devices:
                raise HardwareUnavailableError("TL-M10 VISION LCD was not found")
            self._device = devices[0]
        try:
            self._device.set_configuration()
        except Exception as exc:
            message = str(exc).lower()
            if "access" in message or "busy" in message or "resource" in message:
                raise HardwareBusyError(
                    "TL-M10 VISION is busy; stop SignalRGB/TRCC before live takeover"
                ) from exc
            raise HardwareUnavailableError(
                f"TL-M10 VISION USB initialization failed: {exc}"
            ) from exc
        self.model = self.probe()

    def close(self) -> None:
        if self._device is not None:
            try:
                import usb.util

                usb.util.dispose_resources(self._device)
            except (ImportError, Exception):
                pass
        self._device = None
        self.model = None
        self._last_packet = None

    @classmethod
    def build_init_packet(cls) -> bytes:
        packet = bytearray(64)
        packet[:4] = cls.magic
        packet[56] = 0x01
        return bytes(packet)

    @classmethod
    def parse_probe_response(cls, response: bytes | bytearray) -> ThermalrightModel:
        data = bytes(response)
        if len(data) < 41 or data[:4] != cls.magic:
            raise ValueError("invalid Thermalright LCD probe response")
        model_id = data[24]
        try:
            return cls.models[model_id]
        except KeyError as exc:
            raise ValueError(f"unsupported Thermalright model 0x{model_id:02X}") from exc

    def probe(self) -> ThermalrightModel:
        if self._device is None:
            raise HardwareUnavailableError("TL-M10 VISION LCD is not open")
        for _ in range(10):
            self._write_exact(self.build_init_packet(), timeout=1000)
            try:
                response = bytes(
                    self._device.read(self.in_endpoint, self.read_size, timeout=1000)
                )
            except Exception:
                continue
            if len(response) >= 8 and response[4:8] == b"\xA1\xA2\xA3\xA4":
                continue
            return self.parse_probe_response(response)
        raise HardwareUnavailableError("TL-M10 VISION did not answer the probe")

    @classmethod
    def encode_jpeg(
        cls,
        image: Image.Image,
        model: ThermalrightModel,
        rotation: int = 0,
        quality: int = 88,
    ) -> bytes:
        frame = image.convert("RGB")
        if rotation % 360:
            frame = frame.rotate(rotation % 360, expand=True)
        frame = frame.resize((model.width, model.height), Image.Resampling.LANCZOS)
        output = io.BytesIO()
        frame.save(output, format="JPEG", quality=quality, optimize=False)
        return output.getvalue()

    @classmethod
    def build_frame_packet(cls, jpeg: bytes, model: ThermalrightModel) -> bytes:
        header = bytearray(64)
        header[:4] = cls.magic
        struct.pack_into("<I", header, 4, 2)
        struct.pack_into("<I", header, 8, model.width)
        struct.pack_into("<I", header, 12, model.height)
        struct.pack_into("<I", header, 56, 2)
        struct.pack_into("<I", header, 60, len(jpeg))
        return bytes(header) + jpeg

    def _write_exact(self, payload: bytes, *, timeout: int) -> None:
        if self._device is None:
            raise HardwareUnavailableError("TL-M10 VISION LCD is not open")
        written = self._device.write(self.out_endpoint, payload, timeout=timeout)
        if written is not None and int(written) != len(payload):
            raise HardwareUnavailableError(
                f"TL-M10 VISION short USB write: {written}/{len(payload)} bytes"
            )

    def _send_packet(self, packet: bytes) -> None:
        # USBLCDNew sends the header and image as one logical frame split into
        # 16 KiB bulk transfers. A zero-length transfer terminates frames that
        # land exactly on a 512-byte USB boundary.
        for offset in range(0, len(packet), self.write_chunk_size):
            self._write_exact(
                packet[offset : offset + self.write_chunk_size], timeout=5000
            )
        if len(packet) % 512 == 0:
            self._write_exact(b"", timeout=5000)

    def send_image(
        self,
        image: Image.Image,
        rotation: int = 180,
        quality: int = 88,
    ) -> None:
        if self._device is None or self.model is None:
            raise HardwareUnavailableError("TL-M10 VISION LCD is not open")
        jpeg = self.encode_jpeg(image, self.model, rotation=rotation, quality=quality)
        packet = self.build_frame_packet(jpeg, self.model)
        with self._write_lock:
            try:
                self._send_packet(packet)
            except HardwareUnavailableError:
                raise
            except Exception as exc:
                raise HardwareUnavailableError(
                    f"TL-M10 VISION frame transfer failed: {exc}"
                ) from exc
            self.last_frame_bytes = len(packet)
            self.last_frame_at = time.time()
            self.frames_sent += 1
            self._last_packet = packet

    def resend_last(self) -> None:
        """Keep volatile TL-M10 firmware displaying the latest frame."""
        with self._write_lock:
            if self._last_packet is None:
                raise HardwareUnavailableError(
                    "TL-M10 VISION has no LCD frame to keep alive"
                )
            self._send_packet(self._last_packet)
            self.last_frame_at = time.time()
            self.frames_sent += 1
