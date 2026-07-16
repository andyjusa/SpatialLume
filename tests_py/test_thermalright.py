from __future__ import annotations

from signalrgb_for_me.devices.thermalright import ThermalrightLcd


class FakeUsbDevice:
    def __init__(self) -> None:
        self.writes: list[bytes] = []

    def write(self, endpoint: int, payload: bytes, timeout: int) -> int:
        assert endpoint == ThermalrightLcd.out_endpoint
        assert timeout == 5000
        self.writes.append(bytes(payload))
        return len(payload)


def test_tl_m10_probe_response() -> None:
    response = bytearray(64)
    response[:4] = ThermalrightLcd.magic
    response[24] = 0x41
    model = ThermalrightLcd.parse_probe_response(response)
    assert model.name == "TL-M10 VISION"
    assert (model.width, model.height) == (1920, 462)


def test_tl_m10_frame_header() -> None:
    model = ThermalrightLcd.models[0x41]
    packet = ThermalrightLcd.build_frame_packet(b"jpeg", model)
    assert packet[:5] == ThermalrightLcd.magic + b"\x02"
    assert packet[8:10] == (1920).to_bytes(2, "little")
    assert packet[12:14] == (462).to_bytes(2, "little")
    assert packet[60:64] == (4).to_bytes(4, "little")
    assert packet[64:] == b"jpeg"


def test_tl_m10_frame_is_chunked_for_raw_bulk_transport() -> None:
    usb = FakeUsbDevice()
    lcd = ThermalrightLcd(usb)
    packet = b"x" * (ThermalrightLcd.write_chunk_size * 2 + 37)

    lcd._send_packet(packet)

    assert [len(chunk) for chunk in usb.writes] == [16_384, 16_384, 37]
    assert b"".join(usb.writes) == packet


def test_tl_m10_aligned_frame_ends_with_zero_length_packet() -> None:
    usb = FakeUsbDevice()
    lcd = ThermalrightLcd(usb)

    lcd._send_packet(b"x" * 512)

    assert usb.writes == [b"x" * 512, b""]


def test_tl_m10_resends_cached_frame_for_volatile_display() -> None:
    usb = FakeUsbDevice()
    lcd = ThermalrightLcd(usb)
    lcd._last_packet = b"latest-frame"

    lcd.resend_last()
    lcd.resend_last()

    assert usb.writes == [b"latest-frame", b"latest-frame"]
    assert lcd.frames_sent == 2
