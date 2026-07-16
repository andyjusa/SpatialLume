from __future__ import annotations

import re
import time
from collections.abc import Mapping, Sequence
from dataclasses import dataclass
from typing import Protocol

from .base import HardwareBusyError, HardwareUnavailableError, Rgb


class HidReaderWriter(Protocol):
    def write(self, data: bytes | bytearray | list[int]) -> int: ...
    def read(self, size: int, timeout_ms: int = 0) -> list[int]: ...
    def close(self) -> None: ...


@dataclass(frozen=True, slots=True)
class LogitechHidPair:
    product_id: int
    product: str
    serial: str
    group: str
    short_path: bytes | str
    long_path: bytes | str


@dataclass(frozen=True, slots=True)
class HidppResponse:
    report_id: int
    device_index: int
    feature_id: int
    function_id: int
    data: bytes

    @classmethod
    def parse(cls, packet: Sequence[int]) -> "HidppResponse":
        raw = bytes(packet)
        if len(raw) < 4 or raw[0] not in (0x10, 0x11, 0x12):
            raise ValueError("invalid Logitech HID++ response")
        return cls(raw[0], raw[1], raw[2], raw[3], raw[4:])


class LogitechHidpp:
    """Direct HID++ 2.0 RGB backend; Logitech G Hub is not required."""

    vendor_id = 0x046D
    g715_product_id = 0xC347
    receiver_product_id = 0xC547
    short_report = 0x10
    long_report = 0x11
    wired_index = 0xFF
    wireless_index = 0x01
    feature_pages = {
        "device_info": 0x0003,
        "per_key_v2": 0x8081,
        "rgb_8071": 0x8071,
        "rgb_8070": 0x8070,
    }
    g502_x_plus_zones = tuple(range(1, 9))
    g502_x_plus_positions = (
        (6, 2), (6, 0), (0, 1), (1, 1),
        (5, 1), (4, 1), (3, 1), (2, 1),
    )
    g715_zones = (
        150, 155, 152, 154, 153,
        38, 55, 56, 57, 58, 59, 60, 61, 62, 63, 64, 65, 66, 67, 68, 69,
        50, 27, 28, 29, 30, 31, 32, 33, 34, 35, 36, 42, 43, 39, 70, 71, 72,
        40, 17, 23, 5, 18, 20, 25, 21, 9, 15, 16, 44, 45, 46, 73, 74, 75,
        54, 1, 19, 4, 6, 7, 8, 10, 11, 12, 48, 49, 37,
        105, 26, 24, 3, 22, 2, 14, 13, 51, 52, 53, 109, 79,
        104, 107, 106, 41, 110, 111, 98, 108, 77, 78, 76,
        97, 47, 99,
        160, 161, 162, 163, 164, 165, 166, 167, 168,
        169, 170, 171, 172, 173, 174, 175, 176,
    )
    g715_positions = (
        (3, 0), (10, 0), (11, 0), (12, 0), (13, 0),
        (0, 1), (1, 1), (2, 1), (3, 1), (4, 1),
        (6, 1), (7, 1), (8, 1), (9, 1), (10, 1), (11, 1), (12, 1),
        (13, 1), (14, 1), (15, 1), (16, 1),
        (0, 2), (1, 2), (2, 2), (3, 2), (4, 2), (5, 2), (6, 2),
        (7, 2), (8, 2), (9, 2), (10, 2), (11, 2), (12, 2), (13, 2),
        (14, 2), (15, 2), (16, 2),
        (0, 3), (1, 3), (2, 3), (3, 3), (4, 3), (5, 3), (6, 3),
        (7, 3), (8, 3), (9, 3), (10, 3), (11, 3), (12, 3), (13, 3),
        (14, 3), (15, 3), (16, 3),
        (0, 4), (1, 4), (2, 4), (3, 4), (4, 4), (5, 4), (6, 4),
        (7, 4), (8, 4), (9, 4), (10, 4), (11, 4), (13, 4),
        (0, 5), (2, 5), (3, 5), (4, 5), (5, 5), (6, 5), (7, 5),
        (8, 5), (9, 5), (10, 5), (11, 5), (13, 5), (15, 5),
        (0, 6), (1, 6), (2, 6), (6, 6), (10, 6), (11, 6), (12, 6),
        (13, 6), (14, 6), (15, 6), (16, 6),
        (1, 5), (12, 4), (12, 5),
        (0, 7), (1, 7), (2, 7), (3, 7), (4, 7), (5, 7), (6, 7),
        (7, 7), (8, 7), (9, 7), (10, 7), (11, 7), (12, 7), (13, 7),
        (14, 7), (15, 7), (16, 7),
    )
    product_names = {
        0x4099: "Logitech G502 X PLUS",
        0x40A2: "Logitech G715",
        0xC095: "Logitech G502 X PLUS",
        0xC347: "Logitech G715",
    }

    def __init__(
        self,
        short_handle: HidReaderWriter | None = None,
        long_handle: HidReaderWriter | None = None,
        connection_index: int = wired_index,
    ) -> None:
        self._short = short_handle
        self._long = long_handle
        self.connection_index = connection_index
        self.features: dict[str, int] = {}

    @staticmethod
    def _path_group(path: bytes | str) -> str:
        text = path.decode(errors="replace") if isinstance(path, bytes) else path
        text = re.sub(r"&Col0[12](?=#)", "&Col0x", text, flags=re.IGNORECASE)
        return re.sub(r"&000[01](?=#)", "&000x", text, flags=re.IGNORECASE)

    @classmethod
    def enumerate_pairs(cls) -> list[LogitechHidPair]:
        try:
            import hid
        except ImportError as exc:
            raise HardwareUnavailableError(
                "hidapi is required for Logitech control; install the hardware extra"
            ) from exc
        grouped: dict[tuple[int, str], dict[int, dict[str, object]]] = {}
        for item in hid.enumerate(cls.vendor_id, 0):
            if item.get("product_id") not in (cls.g715_product_id, cls.receiver_product_id):
                continue
            if item.get("interface_number") != 2 or item.get("usage_page") != 0xFF00:
                continue
            usage = int(item.get("usage") or 0)
            if usage not in (1, 2):
                continue
            group = cls._path_group(item["path"])
            grouped.setdefault((int(item["product_id"]), group), {})[usage] = item
        pairs: list[LogitechHidPair] = []
        for (product_id, group), endpoints in grouped.items():
            if 1 not in endpoints or 2 not in endpoints:
                continue
            item = endpoints[1]
            pairs.append(
                LogitechHidPair(
                    product_id=product_id,
                    product=str(item.get("product_string") or "Logitech HID++ device"),
                    serial=str(item.get("serial_number") or ""),
                    group=group,
                    short_path=item["path"],
                    long_path=endpoints[2]["path"],
                )
            )
        return pairs

    def open(self, pair: LogitechHidPair) -> None:
        if self._short is not None or self._long is not None:
            return
        try:
            import hid
        except ImportError as exc:
            raise HardwareUnavailableError(
                "hidapi is required for Logitech control; install the hardware extra"
            ) from exc
        short_handle = hid.device()
        long_handle = hid.device()
        try:
            short_handle.open_path(pair.short_path)
            long_handle.open_path(pair.long_path)
        except OSError as exc:
            short_handle.close()
            long_handle.close()
            raise HardwareBusyError(
                "Logitech HID++ device is busy; stop SignalRGB before live takeover"
            ) from exc
        self._short = short_handle
        self._long = long_handle
        self.connection_index = (
            self.wired_index if pair.product_id == self.g715_product_id else self.wireless_index
        )

    def close(self) -> None:
        if self._short is not None:
            self._short.close()
        if self._long is not None:
            self._long.close()
        self._short = None
        self._long = None
        self.features.clear()

    @classmethod
    def build_short(cls, data: Sequence[int], connection_index: int) -> bytes:
        payload = bytes((cls.short_report, connection_index, *data))
        if len(payload) > 7:
            raise ValueError("Logitech short report exceeds 7 bytes")
        return payload.ljust(7, b"\x00")

    @classmethod
    def build_long(cls, data: Sequence[int], connection_index: int) -> bytes:
        payload = bytes((cls.long_report, connection_index, *data))
        if len(payload) > 20:
            raise ValueError("Logitech long report exceeds 20 bytes")
        return payload.ljust(20, b"\x00")

    @classmethod
    def build_per_key_packets(
        cls,
        feature_id: int,
        colors: Mapping[int, Rgb],
        connection_index: int,
    ) -> list[bytes]:
        entries: list[int] = []
        packets: list[bytes] = []
        for zone in sorted(colors):
            red, green, blue = colors[zone]
            entries.extend((zone & 0xFF, red & 0xFF, green & 0xFF, blue & 0xFF))
            if len(entries) == 16:
                packets.append(
                    cls.build_long((feature_id, 0x10, *entries), connection_index)
                )
                entries = []
        if entries:
            packets.append(cls.build_long((feature_id, 0x10, *entries), connection_index))
        if packets:
            packets.append(cls.build_long((feature_id, 0x70), connection_index))
        return packets

    @classmethod
    def build_single_zone_packets(
        cls,
        feature_id: int,
        colors: Mapping[int, Rgb],
        connection_index: int,
    ) -> list[bytes]:
        packets: list[bytes] = []
        for zone in sorted(colors):
            red, green, blue = colors[zone]
            packets.append(
                cls.build_long(
                    (feature_id, 0x10, zone, 0x01, red, green, blue, 0x00),
                    connection_index,
                )
            )
        return packets

    @staticmethod
    def _clear(handle: HidReaderWriter, limit: int = 32) -> None:
        # G Hub and the Windows HID stack may keep producing notifications.
        # A bounded drain prevents direct-control startup from waiting forever.
        for _ in range(limit):
            if not handle.read(20, 1):
                break

    def _write_short(self, data: Sequence[int]) -> None:
        if self._short is None:
            raise HardwareUnavailableError("Logitech short HID endpoint is not open")
        if self._short.write(self.build_short(data, self.connection_index)) <= 0:
            raise OSError("Logitech short HID write failed")

    def _write_long(self, data: Sequence[int]) -> None:
        if self._long is None:
            raise HardwareUnavailableError("Logitech long HID endpoint is not open")
        if self._long.write(self.build_long(data, self.connection_index)) <= 0:
            raise OSError("Logitech long HID write failed")

    def transact_long(self, data: Sequence[int], timeout_ms: int = 120) -> HidppResponse:
        if self._long is None:
            raise HardwareUnavailableError("Logitech long HID endpoint is not open")
        self._clear(self._long)
        self._write_long(data)
        packet = self._long.read(20, timeout_ms)
        if not packet:
            raise TimeoutError("Logitech HID++ response timed out")
        return HidppResponse.parse(packet)

    def transact_short_read_any(
        self, data: Sequence[int], timeout_ms: int = 250, attempts: int = 1
    ) -> HidppResponse:
        if self._short is None or self._long is None:
            raise HardwareUnavailableError("Logitech HID++ endpoints are not open")
        for attempt in range(max(1, attempts)):
            self._clear(self._short, limit=64)
            self._clear(self._long, limit=64)
            self._write_short(data)
            deadline = time.monotonic() + timeout_ms / 1000
            while time.monotonic() < deadline:
                remaining_ms = max(1, int((deadline - time.monotonic()) * 1000))
                packet = self._short.read(64, min(10, remaining_ms))
                if not packet:
                    packet = self._long.read(64, min(20, remaining_ms))
                if not packet:
                    continue
                try:
                    response = HidppResponse.parse(packet)
                except ValueError:
                    continue
                if response.device_index != self.connection_index:
                    continue
                return response
            if attempt + 1 < attempts:
                time.sleep(0.05 * (attempt + 1))
        raise TimeoutError("Logitech HID++ response timed out")

    def transact_short_read_long(
        self, data: Sequence[int], timeout_ms: int = 120
    ) -> HidppResponse:
        """Compatibility alias for callers written before receiver responses
        were found to arrive on the short collection on Windows.
        """
        return self.transact_short_read_any(data, timeout_ms)

    def feature_index(self, page: int, attempts: int = 1) -> int:
        response = self.transact_short_read_any(
            (0x00, 0x00, page >> 8, page & 0xFF), attempts=attempts
        )
        if response.feature_id != 0x00 or not response.data:
            return 0
        return response.data[0] if response.data[0] <= 64 else 0

    def discover_rgb_features(self) -> dict[str, int]:
        self.features = {
            name: self.feature_index(page)
            for name, page in self.feature_pages.items()
        }
        return dict(self.features)

    def transport_product_id(self) -> int:
        if not self.features:
            self.discover_rgb_features()
        feature_id = self.features.get("device_info", 0)
        if not feature_id:
            return 0
        response = self.transact_short_read_any((feature_id, 0x00), timeout_ms=250)
        data = response.data
        if len(data) < 2:
            return 0
        for entity in range(max(3, data[1])):
            entity_response = self.transact_short_read_any(
                (feature_id, 0x10, entity), timeout_ms=250
            )
            entity_data = entity_response.data
            if len(entity_data) >= 12 and entity_data[1] == 0:
                return int.from_bytes(entity_data[10:12], "big")
        return 0

    def initialize_direct_mode(self) -> None:
        if not self.features:
            self.discover_rgb_features()
        rgb_8071 = self.features.get("rgb_8071", 0)
        if rgb_8071:
            self._write_short((rgb_8071, 0x50, 0x01, 0x03, 0x05))
            return
        rgb_8070 = self.features.get("rgb_8070", 0)
        if rgb_8070:
            self._write_short((rgb_8070, 0x80, 0x01, 0x01))

    def set_frame(self, colors: Mapping[int, Rgb]) -> None:
        if not self.features:
            self.discover_rgb_features()
        per_key = self.features.get("per_key_v2", 0)
        if per_key:
            packets = self.build_per_key_packets(per_key, colors, self.connection_index)
        else:
            rgb = self.features.get("rgb_8071") or self.features.get("rgb_8070")
            if not rgb:
                raise HardwareUnavailableError("Logitech device exposes no supported RGB feature")
            packets = self.build_single_zone_packets(rgb, colors, self.connection_index)
        if self._long is None:
            raise HardwareUnavailableError("Logitech long HID endpoint is not open")
        for packet in packets:
            if self._long.write(packet) <= 0:
                raise OSError("Logitech RGB HID write failed")
