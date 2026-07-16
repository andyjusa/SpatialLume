from __future__ import annotations

from collections.abc import Callable

from signalrgb_for_me.devices.logitech import HidppResponse, LogitechHidpp


class BusyReader:
    def __init__(self) -> None:
        self.reads = 0

    def read(self, size: int, timeout_ms: int = 0) -> list[int]:
        self.reads += 1
        return [0x11]


class ScriptedReader:
    def __init__(
        self,
        packets: list[list[int]],
        gate: Callable[[], bool] | None = None,
    ) -> None:
        self.packets = packets
        self.writes: list[bytes] = []
        self.gate = gate

    def read(self, size: int, timeout_ms: int = 0) -> list[int]:
        if self.gate is not None and not self.gate():
            return []
        if self.packets:
            return self.packets.pop(0)
        return []

    def write(self, data: bytes | bytearray | list[int]) -> int:
        packet = bytes(data)
        self.writes.append(packet)
        return len(packet)

    def close(self) -> None:
        pass


def test_logitech_short_and_long_reports_include_connection_index() -> None:
    short = LogitechHidpp.build_short((1, 2, 3), 0xFF)
    long = LogitechHidpp.build_long((4, 5, 6), 0x01)
    assert short[:5] == bytes((0x10, 0xFF, 1, 2, 3))
    assert long[:5] == bytes((0x11, 0x01, 4, 5, 6))
    assert len(short) == 7
    assert len(long) == 20


def test_logitech_per_key_packets_pack_four_zones_and_apply() -> None:
    colors = {zone: (zone, zone + 1, zone + 2) for zone in range(1, 6)}
    packets = LogitechHidpp.build_per_key_packets(0x12, colors, 0xFF)
    assert len(packets) == 3
    assert packets[0][:6] == bytes((0x11, 0xFF, 0x12, 0x10, 1, 1))
    assert packets[1][4:8] == bytes((5, 5, 6, 7))
    assert packets[2][:4] == bytes((0x11, 0xFF, 0x12, 0x70))


def test_logitech_response_parser_exposes_feature_payload() -> None:
    response = HidppResponse.parse((0x11, 0xFF, 0x00, 0x00, 0x17, 0, 0))
    assert response.feature_id == 0
    assert response.data[0] == 0x17


def test_g715_zone_map_contains_underglow() -> None:
    assert len(LogitechHidpp.g715_zones) == 112
    assert LogitechHidpp.g715_zones[-17:] == tuple(range(160, 177))


def test_logitech_report_collections_share_one_device_group() -> None:
    short = r"\\?\HID#VID_046D&PID_C547&MI_02&Col01#8&abc&0&0000#{guid}"
    long = r"\\?\HID#VID_046D&PID_C547&MI_02&Col02#8&abc&0&0001#{guid}"

    assert LogitechHidpp._path_group(short) == LogitechHidpp._path_group(long)


def test_logitech_input_drain_is_bounded() -> None:
    reader = BusyReader()
    LogitechHidpp._clear(reader, limit=5)  # type: ignore[arg-type]
    assert reader.reads == 5


def test_logitech_wireless_root_probe_retries_after_timeout() -> None:
    short = ScriptedReader([])
    long = ScriptedReader(
        [[0x11, 0x01, 0x00, 0x00, 0x01, 0x00, 0x02]],
        gate=lambda: len(short.writes) >= 2,
    )
    device = LogitechHidpp(short, long, connection_index=0x01)

    response = device.transact_short_read_any(
        (0x00, 0x00, 0x00, 0x01), timeout_ms=1, attempts=2
    )

    assert response.data[0] == 0x01
    assert len(short.writes) == 2
