from __future__ import annotations

from collections.abc import Mapping, Sequence
from dataclasses import dataclass

from .base import HardwareBusyError, HardwareUnavailableError, HidWriter, Rgb


@dataclass(frozen=True, slots=True)
class AsusAuraConfig:
    argb_channels: int
    mainboard_leds: int
    rgb12v_headers: int
    polymo: bool = False


class AsusAuraMotherboard:
    """ASUS Aura motherboard HID backend used by the installed SignalRGB plugin."""

    vendor_id = 0x0B05
    product_id = 0x19AF
    interface_number = 2
    usage_page = 0xFF72
    report_size = 65
    command = 0xEC
    mainboard_channel = 4
    max_leds_per_channel = 120
    leds_per_packet = 20

    def __init__(self, writer: HidWriter | None = None) -> None:
        self._writer = writer

    @classmethod
    def enumerate(cls) -> list[dict[str, object]]:
        try:
            import hid
        except ImportError as exc:
            raise HardwareUnavailableError(
                "hidapi is required for ASUS Aura control; install the hardware extra"
            ) from exc
        return [
            item
            for item in hid.enumerate(cls.vendor_id, cls.product_id)
            if item.get("interface_number") == cls.interface_number
            and item.get("usage_page") in (cls.usage_page, None)
        ]

    def open(self, path: bytes | str | None = None) -> None:
        if self._writer is not None:
            return
        try:
            import hid
        except ImportError as exc:
            raise HardwareUnavailableError(
                "hidapi is required for ASUS Aura control; install the hardware extra"
            ) from exc
        candidates = self.enumerate()
        if not candidates:
            raise HardwareUnavailableError("ASUS TUF B850M-PLUS Aura controller was not found")
        handle = hid.device()
        try:
            handle.open_path(path or candidates[0]["path"])
        except OSError as exc:
            raise HardwareBusyError(
                "ASUS Aura controller is busy; stop SignalRGB before live takeover"
            ) from exc
        self._writer = handle

    def close(self) -> None:
        if self._writer is not None:
            self._writer.close()
        self._writer = None

    @classmethod
    def pad(cls, payload: Sequence[int]) -> bytes:
        if len(payload) > cls.report_size:
            raise ValueError("ASUS Aura report exceeds 65 bytes")
        return bytes(payload).ljust(cls.report_size, b"\x00")

    @classmethod
    def build_firmware_query(cls) -> bytes:
        return cls.pad((cls.command, 0x82))

    @classmethod
    def build_config_query(cls) -> bytes:
        return cls.pad((cls.command, 0xB0))

    @classmethod
    def parse_firmware(cls, response: bytes | Sequence[int]) -> str:
        data = bytes(response)
        if len(data) < 18 or data[1] != 0x02:
            raise ValueError("invalid ASUS firmware response")
        return data[2:18].split(b"\x00", 1)[0].decode("ascii", errors="replace")

    @classmethod
    def parse_config(cls, response: bytes | Sequence[int]) -> AsusAuraConfig:
        data = bytes(response)
        if len(data) < 34 or data[1] != 0x30:
            raise ValueError("invalid ASUS config response")
        raw_argb = data[6]
        polymo = raw_argb == 4
        return AsusAuraConfig(
            argb_channels=3 if polymo else raw_argb,
            mainboard_leds=data[31],
            rgb12v_headers=data[33],
            polymo=polymo,
        )

    @classmethod
    def build_initialize_packets(cls, channels: int) -> list[bytes]:
        if not 0 <= channels <= 4:
            raise ValueError("ASUS Aura channel count is out of range")
        packets = [cls.pad((cls.command, 0x52, 0x53, 0x00, 0x01))]
        packets.extend(
            cls.pad((cls.command, 0x35, channel, 0x00, 0x00, 0xFF))
            for channel in range(channels)
        )
        return packets

    @classmethod
    def build_direct_packets(cls, channel: int, colors: Sequence[Rgb]) -> list[bytes]:
        if not 0 <= channel <= 4:
            raise ValueError("invalid ASUS Aura channel")
        if len(colors) > cls.max_leds_per_channel:
            raise ValueError("ASUS Aura channel exceeds 120 LEDs")
        if not colors:
            return []
        packets: list[bytes] = []
        for start in range(0, len(colors), cls.leds_per_packet):
            chunk = colors[start : start + cls.leds_per_packet]
            last = start + len(chunk) == len(colors)
            payload = bytearray(
                (cls.command, 0x40, channel | (0x80 if last else 0), start, len(chunk))
            )
            for red, green, blue in chunk:
                payload.extend((red & 0xFF, green & 0xFF, blue & 0xFF))
            packets.append(cls.pad(payload))
        return packets

    def _write(self, packet: bytes) -> None:
        if self._writer is None:
            raise HardwareUnavailableError("ASUS Aura controller is not open")
        if self._writer.write(packet) <= 0:
            raise OSError("ASUS Aura HID write failed")

    def _read(self, size: int = report_size, timeout_ms: int = 250) -> bytes:
        if self._writer is None or not hasattr(self._writer, "read"):
            raise HardwareUnavailableError("ASUS Aura HID input endpoint is not open")
        return bytes(self._writer.read(size, timeout_ms))  # type: ignore[attr-defined]

    def _clear_reads(self) -> None:
        for _ in range(32):
            if not self._read(timeout_ms=1):
                break

    def query_firmware(self) -> str:
        self._clear_reads()
        self._write(self.build_firmware_query())
        response = self._read()
        if not response:
            raise TimeoutError("ASUS Aura firmware query timed out")
        return self.parse_firmware(response)

    def query_config(self) -> AsusAuraConfig:
        self._clear_reads()
        self._write(self.build_config_query())
        response = self._read()
        if not response:
            raise TimeoutError("ASUS Aura config query timed out")
        return self.parse_config(response)

    @staticmethod
    def direct_channel_count(config: AsusAuraConfig) -> int:
        return config.argb_channels + (2 if config.polymo else 1)

    def initialize_from_device(self) -> tuple[str, AsusAuraConfig]:
        firmware = self.query_firmware()
        config = self.query_config()
        self.initialize_direct_mode(self.direct_channel_count(config))
        return firmware, config

    def initialize_direct_mode(self, channels: int) -> None:
        for packet in self.build_initialize_packets(channels):
            self._write(packet)

    def set_frame(self, channels: Mapping[int, Sequence[Rgb]]) -> None:
        for channel in sorted(channels):
            for packet in self.build_direct_packets(channel, channels[channel]):
                self._write(packet)
