from datetime import datetime

import pytest

from signalrgb_for_me.devices.hydroshift import HydroshiftII, HydroshiftProtocol
from signalrgb_for_me.tinyuz import decompress


class AckUsb:
    def __init__(self) -> None:
        self.writes: list[bytes] = []
        self.reads = 0

    def write(self, endpoint: int, packet: bytes, timeout: int) -> int:
        self.writes.append(packet)
        return len(packet)

    def read(self, endpoint: int, size: int, timeout: int) -> bytes:
        self.reads += 1
        return b"\xFC" + bytes(511)


def test_timestamp_matches_h2_epoch() -> None:
    now = datetime(2026, 7, 15, 1, 2, 3, 4000)
    utc_now = datetime(2026, 7, 14, 16, 2, 3, 4000)
    assert HydroshiftProtocol.timestamp_ms(now, utc_now) == (16 * 60 * 60 + 2 * 60 + 3) * 1000 + 4


def test_encrypted_command_header_shape() -> None:
    packet = HydroshiftProtocol.command_packet(0x0E, b"\x64", timestamp_ms=0)
    assert len(packet) == 512
    assert packet[-8:-2] == bytes(6)
    assert packet[-2:] == b"\xA1\x1A"
    assert packet[:16].hex() == "3a34676346998624d5440ebf1f380a9d"


def test_rgb_packet_contains_compressed_h2_payload() -> None:
    colors = [(255, 0, 1)] * 24
    packet = HydroshiftProtocol.rgb_frames([colors], interval_ms=20, timestamp_ms=0)
    assert len(packet) == 512 + 12 + 4
    assert decompress(packet[512:-4]) == bytes((255, 0, 1)) * 24
    assert packet[-4:] == b"\x00\x01\x14\x18"


def test_preloaded_rainbow_packet_contains_64_device_frames_at_45_fps() -> None:
    packet = HydroshiftProtocol.rainbow_packet(timestamp_ms=0)
    compressed = packet[512:-4]

    assert int.from_bytes(compressed[:4], "little") > 0
    assert len(decompress(compressed)) == 64 * 24 * 3
    assert packet[-4:] == b"\x00\x40\x16\x18"


def test_rgb_frame_size_is_validated() -> None:
    with pytest.raises(ValueError, match="24 LEDs"):
        HydroshiftProtocol.rgb_frames([[(1, 2, 3)] * 23])


def test_h2_pump_conversion_and_crc() -> None:
    assert HydroshiftProtocol.pump_device_value(1600) == 1500
    assert HydroshiftProtocol.pump_device_value(2500) == 10
    assert HydroshiftProtocol.crc16_ccitt(b"123456789") == 0x31C3
    packet = HydroshiftProtocol.pump_packet(
        2080, (80, 80, 80), timestamp_ms=0
    )
    assert len(packet) == 512
    assert packet[-2:] == b"\xA1\x1A"


def test_h2_image_encoder_uses_480_square() -> None:
    from PIL import Image

    encoded = HydroshiftII.encode_image(Image.new("RGB", (40, 20), "red"), is_png=True)
    with Image.open(__import__("io").BytesIO(encoded)) as result:
        assert result.size == (480, 480)


def test_h2_rgb_stream_waits_for_device_ack() -> None:
    usb = AckUsb()
    device = HydroshiftII(usb)
    response = device.send_rgb_frames([[(1, 2, 3)] * 24])

    assert len(response) == 512
    assert len(usb.writes) == 1
    assert usb.reads == 1


def test_h2_lcd_transfer_waits_for_device_ack() -> None:
    from PIL import Image

    usb = AckUsb()
    device = HydroshiftII(usb)
    response = device.send_image(Image.new("RGB", (32, 32), "cyan"))

    assert len(response) == 512
    assert len(usb.writes[0]) > 512
    assert usb.reads == 1


def test_h2_lcd_initialization_clears_firmware_overlay_and_background() -> None:
    usb = AckUsb()
    device = HydroshiftII(usb)

    device.initialize_lcd()

    assert len(usb.writes) == 7
    assert usb.writes[4][512:520] == b"\x89PNG\r\n\x1a\n"
    assert usb.writes[5][512:514] == b"\xff\xd8"
    assert usb.reads == 7
