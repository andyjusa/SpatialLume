from __future__ import annotations

from collections.abc import Mapping, Sequence
from dataclasses import dataclass

from .base import HardwareBusyError, HardwareUnavailableError, HidWriter, Rgb


@dataclass(slots=True)
class NolliePacket:
    kind: str
    payload: bytes


class Nollie16:
    """Nollie16v3 HID backend derived from its installed SignalRGB protocol."""

    vendor_id = 0x3061
    product_id = 0x4716
    channel_index = (19, 18, 17, 16, 24, 25, 26, 27, 20, 21, 22, 23, 31, 30, 29, 28)
    max_leds_per_channel = 256
    max_leds_per_frame_packet = 340
    report_size = 1024

    def __init__(self, writer: HidWriter | None = None) -> None:
        self._writer = writer
        self._last_counts: tuple[int, ...] | None = None

    @classmethod
    def enumerate(cls) -> list[dict[str, object]]:
        try:
            import hid
        except ImportError as exc:
            raise HardwareUnavailableError(
                "hidapi is required for Nollie control; install the hardware extra"
            ) from exc
        return [
            item
            for item in hid.enumerate(cls.vendor_id, cls.product_id)
            if item.get("interface_number", 0) in (0, None)
        ]

    def open(self, path: bytes | str | None = None) -> None:
        if self._writer is not None:
            return
        try:
            import hid
        except ImportError as exc:
            raise HardwareUnavailableError(
                "hidapi is required for Nollie control; install the hardware extra"
            ) from exc
        candidates = self.enumerate()
        if not candidates:
            raise HardwareUnavailableError("Nollie16v3 was not found")
        selected = path or candidates[0]["path"]
        handle = hid.device()
        try:
            handle.open_path(selected)
        except OSError as exc:
            raise HardwareBusyError(
                "Nollie16v3 is busy; stop SignalRGB before live takeover"
            ) from exc
        self._writer = handle

    def close(self) -> None:
        if self._writer is not None:
            self._writer.close()
        self._writer = None
        self._last_counts = None

    @staticmethod
    def _grb(colors: Sequence[Rgb]) -> bytes:
        payload = bytearray()
        for red, green, blue in colors:
            payload.extend((green & 0xFF, red & 0xFF, blue & 0xFF))
        return bytes(payload)

    @classmethod
    def build_count_packet(cls, counts: Sequence[int]) -> bytes:
        if len(counts) != 16:
            raise ValueError("Nollie16 requires exactly 16 channel counts")
        physical_counts = [0] * 32
        for logical, count in enumerate(counts):
            if not 0 <= count <= cls.max_leds_per_channel:
                raise ValueError(f"channel {logical + 1} LED count is out of range")
            physical_counts[cls.channel_index[logical]] = count
        packet = bytearray((0x00, 0x88))
        for count in physical_counts:
            packet.extend(((count >> 8) & 0xFF, count & 0xFF))
        return bytes(packet).ljust(cls.report_size, b"\x00")

    @classmethod
    def build_frame_packets(
        cls, channels: Mapping[int, Sequence[Rgb]]
    ) -> list[bytes]:
        active: list[tuple[int, bytes, int]] = []
        for channel, colors in channels.items():
            if not 1 <= channel <= 16:
                raise ValueError(f"invalid Nollie channel: {channel}")
            if len(colors) > cls.max_leds_per_channel:
                raise ValueError(f"channel {channel} exceeds 256 LEDs")
            if colors:
                active.append(
                    (cls.channel_index[channel - 1], cls._grb(colors), len(colors))
                )
        active.sort(key=lambda item: item[0])
        if not active:
            return []

        groups: list[list[tuple[int, bytes, int]]] = []
        current: list[tuple[int, bytes, int]] = []
        current_leds = 0
        for item in active:
            if current and current_leds + item[2] > cls.max_leds_per_frame_packet:
                groups.append(current)
                current = []
                current_leds = 0
            current.append(item)
            current_leds += item[2]
        if current:
            groups.append(current)

        packets: list[bytes] = []
        for index, group in enumerate(groups):
            marker = 0x02 if index == len(groups) - 1 else 0x00
            packet = bytearray((0x00, 0x40, group[0][0], group[-1][0], marker))
            for _, payload, _ in group:
                packet.extend(payload)
            if len(packet) > cls.report_size:
                raise ValueError("Nollie frame packet exceeds HID report size")
            packets.append(bytes(packet).ljust(cls.report_size, b"\x00"))
        return packets

    @classmethod
    def build_shutdown_mode_packet(cls, color: Rgb = (0, 0, 0)) -> bytes:
        red, green, blue = color
        return bytes((0x00, 0x80, 0x00, 0x03, red, green, blue)).ljust(
            513, b"\x00"
        )

    def _write(self, packet: bytes) -> None:
        if self._writer is None:
            raise HardwareUnavailableError("Nollie16v3 is not open")
        written = self._writer.write(packet)
        if written <= 0:
            raise OSError("Nollie16v3 HID write failed")

    def configure_shutdown(self, color: Rgb = (0, 0, 0)) -> None:
        self._write(self.build_shutdown_mode_packet(color))

    def set_frame(self, channels: Mapping[int, Sequence[Rgb]]) -> None:
        counts = tuple(len(channels.get(channel, ())) for channel in range(1, 17))
        if counts != self._last_counts:
            self._write(self.build_count_packet(counts))
            self._last_counts = counts
        for packet in self.build_frame_packets(channels):
            self._write(packet)

