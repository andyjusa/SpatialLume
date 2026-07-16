from __future__ import annotations

from signalrgb_for_me.devices.nollie import Nollie16


def test_nollie_count_packet_uses_physical_channel_map() -> None:
    packet = Nollie16.build_count_packet([0, 0, 0, 0, 6] + [0] * 11)
    physical_index = Nollie16.channel_index[4]
    offset = 2 + physical_index * 2
    assert packet[offset : offset + 2] == b"\x00\x06"
    assert len(packet) == 1024


def test_nollie_frame_is_grb_and_marks_final_packet() -> None:
    [packet] = Nollie16.build_frame_packets({5: [(1, 2, 3), (4, 5, 6)]})
    assert packet[:5] == bytes((0, 0x40, 24, 24, 2))
    assert packet[5:11] == bytes((2, 1, 3, 5, 4, 6))
    assert len(packet) == 1024


def test_nollie_splits_more_than_340_leds() -> None:
    colors = [(1, 2, 3)] * 200
    packets = Nollie16.build_frame_packets({4: colors, 9: colors})
    assert len(packets) == 2
    assert packets[0][4] == 0
    assert packets[1][4] == 2

