from __future__ import annotations

from unittest.mock import patch

from signalrgb_for_me.hardware import HardwareController
from signalrgb_for_me.state import RuntimeState


def test_standalone_layout_contains_all_direct_devices() -> None:
    state = RuntimeState()
    controller = HardwareController(state)

    assert controller.fps == 45.0
    assert controller.logitech_fps == 8.0
    assert state.layout.led_count == 325
    assert len(state.layout.devices) == 7
    assert len(state.layout.components) == 13
    assert any(
        component.id == "hydroshift-ii-led-ring"
        and component.led_count == 24
        for component in state.layout.components
    )


def test_sample_effect_renders_complete_direct_packets() -> None:
    preview = HardwareController(RuntimeState()).render_packets_preview(at=0.0)

    assert preview["nollie"]["channels"]
    assert preview["nollie"]["packets"] > 0
    assert preview["logitech"]["g715_leds"] == 112
    assert preview["logitech"]["g715_packets"] > 0
    assert preview["logitech"]["g502_leds"] == 8
    assert preview["logitech"]["g502_packets"] > 0
    assert preview["asus"] == {"channel": 4, "leds": 2, "packets": 1}
    assert preview["hydroshift"]["leds"] == 24
    assert preview["hydroshift"]["packet_bytes"] > 0
    assert preview["hydroshift"]["lcd_bytes"] > 512
    assert preview["thermalright"]["lcd_bytes"] > 0


def test_lcd_profile_previews_match_each_physical_screen() -> None:
    controller = HardwareController(RuntimeState())

    thermal = controller.lcd_preview_image("thermalright")
    hydro = controller.lcd_preview_image("hydroshift")

    assert thermal.size == (1920, 462)
    assert hydro.size == (480, 480)
    assert hydro.getpixel((0, 0)) == (0, 0, 0)


class _HydroshiftRecorder:
    def __init__(self) -> None:
        self.frames: list[list[tuple[int, int, int]]] = []
        self.calls = 0
        self.rainbow_calls = 0
        self.interval_ms: int | None = None

    def send_rgb_frames(
        self,
        frames: list[list[tuple[int, int, int]]],
        *,
        interval_ms: int = 20,
    ) -> bytes:
        self.calls += 1
        self.interval_ms = interval_ms
        self.frames.extend(frames)
        return bytes(512)

    def set_rainbow(self) -> bytes:
        self.rainbow_calls += 1
        return b"\xFC" + bytes(511)


def test_hydroshift_layout_animation_is_preloaded_once_instead_of_streamed() -> None:
    controller = HardwareController(RuntimeState())
    hydroshift = _HydroshiftRecorder()
    controller.hydroshift = hydroshift  # type: ignore[assignment]

    with patch("signalrgb_for_me.hardware.time.monotonic", return_value=10.0):
        controller._render_live_once()
        controller._render_live_once()

    assert hydroshift.calls == 1
    assert len(hydroshift.frames) > 1
    assert all(len(frame) == 24 for frame in hydroshift.frames)
    assert hydroshift.interval_ms == 22


def test_hydroshift_rainbow_uploads_canonical_animation_once() -> None:
    controller = HardwareController(RuntimeState())
    hydroshift = _HydroshiftRecorder()
    controller.hydroshift = hydroshift  # type: ignore[assignment]
    controller._hydro_rgb_override = "rainbow"

    controller._render_live_once()
    controller._render_live_once()

    assert hydroshift.rainbow_calls == 1
    assert hydroshift.calls == 0
