from __future__ import annotations

from signalrgb_for_me.devices.asus import AsusAuraMotherboard


def test_asus_config_parser_handles_polymo_fourth_channel() -> None:
    response = bytearray(65)
    response[1] = 0x30
    response[6] = 4
    response[31] = 9
    response[33] = 3
    config = AsusAuraMotherboard.parse_config(response)
    assert config.argb_channels == 3
    assert config.mainboard_leds == 9
    assert config.rgb12v_headers == 3
    assert config.polymo is True


def test_asus_direct_packets_split_at_twenty_and_apply_last() -> None:
    colors = [(1, 2, 3)] * 21
    packets = AsusAuraMotherboard.build_direct_packets(2, colors)
    assert len(packets) == 2
    assert packets[0][:5] == bytes((0xEC, 0x40, 2, 0, 20))
    assert packets[1][:5] == bytes((0xEC, 0x40, 0x82, 20, 1))
    assert packets[0][5:8] == bytes((1, 2, 3))
    assert len(packets[0]) == 65


def test_asus_direct_mode_packets_cover_each_argb_channel() -> None:
    packets = AsusAuraMotherboard.build_initialize_packets(3)
    assert packets[0][:5] == bytes((0xEC, 0x52, 0x53, 0, 1))
    assert [packet[2] for packet in packets[1:]] == [0, 1, 2]


def test_asus_tuf_controller_uses_vendor_usage_page() -> None:
    assert AsusAuraMotherboard.usage_page == 0xFF72
