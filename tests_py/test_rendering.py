from __future__ import annotations

from types import SimpleNamespace

from PIL import Image

from signalrgb_for_me.effects import EffectContext, PhotoMap, Solid, photo_map_pair
from signalrgb_for_me.rendering import (
    prepare_round_lcd_image,
    render_lcd_dashboard,
    render_lcd_sample,
)
from signalrgb_for_me.telemetry import TelemetryDatum


def test_hydroshift_custom_image_is_cropped_to_round_panel() -> None:
    result = prepare_round_lcd_image(Image.new("RGB", (800, 300), "red"), 480)

    assert result.size == (480, 480)
    assert result.getpixel((0, 0)) == (0, 0, 0)
    assert result.getpixel((479, 0)) == (0, 0, 0)
    assert result.getpixel((240, 240)) == (255, 0, 0)


def test_hydroshift_sample_uses_round_safe_area() -> None:
    result = render_lcd_sample(
        480,
        480,
        Solid((0, 180, 255)),
        EffectContext(width=320, height=200, time=0),
        title="HYDROSHIFT II",
        subtitle="PYTHON",
        circular=True,
    )

    assert result.getpixel((0, 0)) == (0, 0, 0)
    assert result.getpixel((240, 240)) != (0, 0, 0)


def test_photo_map_assigns_camera_safe_pair_and_bright_endpoints() -> None:
    pairs = [photo_map_pair(index) for index in range(13)]
    assert len(set(pairs)) == 1

    colors = PhotoMap().colors_for_component(4, 24)
    assert colors is not None
    start, end = pairs[4]
    assert colors[0] == start
    assert colors[-1] == end
    assert colors[5] != start
    assert colors[5] == tuple(round(channel * 0.32) for channel in start)


def test_lcd_dashboard_styles_are_distinct_and_round_safe() -> None:
    telemetry = {
        "cpu_load": TelemetryDatum("CPU LOAD", "42", "%"),
        "gpu_temp": TelemetryDatum("GPU TEMP", "36", "°C"),
        "pump_rpm": TelemetryDatum("PUMP", "2025", "RPM"),
    }
    images = []
    styles = (
        "telemetry",
        "minimal",
        "orbit",
        "ambient",
        "gauge",
        "terminal",
        "split",
        "waveform",
    )
    for style in styles:
        profile = SimpleNamespace(
            style=style,
            primary_info="cpu_load",
            secondary_info="gpu_temp",
            tertiary_info="pump_rpm",
            accent="#00E8FF",
            follow_effect=False,
        )
        images.append(
            render_lcd_dashboard(
                480,
                480,
                Solid((255, 20, 120)),
                EffectContext(time=0),
                profile=profile,
                telemetry=telemetry,
                circular=True,
            )
        )

    assert len({image.tobytes() for image in images}) == len(styles)
    assert all(image.getpixel((0, 0)) == (0, 0, 0) for image in images)
