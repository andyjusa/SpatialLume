from __future__ import annotations

import math
from dataclasses import dataclass
from typing import Mapping, Protocol

from PIL import Image, ImageDraw, ImageFont, ImageOps

from .devices.base import Rgb
from .effects import (
    Diagnostic,
    Effect,
    EffectContext,
    Helix3D,
    NeonStorm,
    Perlin3D,
    PhotoMap,
    RadialPulse3D,
    Rainbow,
    Solid,
    Vortex3D,
    Wave3D,
)
from .layout_math import device_world_positions
from .model import DevicePlacement, LayoutSnapshot
from .telemetry import TelemetryDatum


class EffectSettingsLike(Protocol):
    name: str
    color1: str
    color2: str
    background: str
    speed: float
    brightness: int


class LcdProfileLike(Protocol):
    style: str
    primary_info: str
    secondary_info: str
    tertiary_info: str
    accent: str
    follow_effect: bool


def parse_hex_color(value: str) -> Rgb:
    text = value.removeprefix("#")
    if len(text) != 6:
        raise ValueError(f"invalid RGB color: {value}")
    return int(text[0:2], 16), int(text[2:4], 16), int(text[4:6], 16)


@dataclass(slots=True)
class BrightnessEffect(Effect):
    source: Effect
    level: float

    @property
    def spatial_3d(self) -> bool:
        return self.source.spatial_3d

    def color_at(self, x: float, y: float, context: EffectContext) -> Rgb:
        return tuple(
            max(0, min(255, round(channel * self.level)))
            for channel in self.source.color_at(x, y, context)
        )  # type: ignore[return-value]

    def color_at_3d(
        self,
        x: float,
        y: float,
        z: float,
        context: EffectContext,
    ) -> Rgb:
        return tuple(
            max(0, min(255, round(channel * self.level)))
            for channel in self.source.color_at_3d(x, y, z, context)
        )  # type: ignore[return-value]

    def colors_for_component(
        self,
        component_index: int,
        led_count: int,
    ) -> list[Rgb] | None:
        colors = self.source.colors_for_component(component_index, led_count)
        if colors is None:
            return None
        return [
            tuple(max(0, min(255, round(channel * self.level))) for channel in color)
            for color in colors
        ]  # type: ignore[return-value]

    def colors_for_device(
        self,
        device_index: int,
        led_count: int,
    ) -> list[Rgb] | None:
        colors = self.source.colors_for_device(device_index, led_count)
        if colors is None:
            return None
        return [
            tuple(max(0, min(255, round(channel * self.level))) for channel in color)
            for color in colors
        ]  # type: ignore[return-value]


def effect_from_settings(
    settings: EffectSettingsLike,
    *,
    layout_brightness: int = 100,
) -> Effect:
    if settings.name == "photo-map":
        effect: Effect = PhotoMap()
    elif settings.name == "perlin-3d":
        effect = Perlin3D(
            primary=parse_hex_color(settings.color1),
            secondary=parse_hex_color(settings.color2),
            speed=max(0.01, settings.speed / 12),
        )
    elif settings.name == "wave-3d":
        effect = Wave3D(
            primary=parse_hex_color(settings.color1),
            secondary=parse_hex_color(settings.color2),
            speed=max(0.01, settings.speed / 12),
        )
    elif settings.name == "radial-3d":
        effect = RadialPulse3D(
            primary=parse_hex_color(settings.color1),
            secondary=parse_hex_color(settings.color2),
            speed=max(0.01, settings.speed / 12),
        )
    elif settings.name == "helix-3d":
        effect = Helix3D(
            primary=parse_hex_color(settings.color1),
            secondary=parse_hex_color(settings.color2),
            speed=max(0.01, settings.speed / 12),
        )
    elif settings.name == "vortex-3d":
        effect = Vortex3D(
            primary=parse_hex_color(settings.color1),
            secondary=parse_hex_color(settings.color2),
            speed=max(0.01, settings.speed / 12),
        )
    elif settings.name == "rainbow":
        effect = Rainbow(speed=max(0.01, settings.speed / 50))
    elif settings.name == "solid":
        effect = Solid(parse_hex_color(settings.color1))
    elif settings.name == "diagnostic":
        effect = Diagnostic(speed=max(0.01, settings.speed / 30))
    else:
        effect = NeonStorm(
            color1=parse_hex_color(settings.color1),
            color2=parse_hex_color(settings.color2),
            background=parse_hex_color(settings.background),
            speed=max(0.01, settings.speed / 50),
        )
    level = (
        max(0, min(100, settings.brightness))
        * max(0, min(100, layout_brightness))
        / 10_000
    )
    return BrightnessEffect(effect, level)


def find_device(layout: LayoutSnapshot, text: str) -> DevicePlacement:
    query = text.casefold()
    device = next(
        (item for item in layout.devices if query in item.name.casefold()),
        None,
    )
    if device is None:
        raise KeyError(text)
    return device


def render_device_zones(
    device: DevicePlacement,
    points: tuple[tuple[int, int], ...],
    width: int,
    height: int,
    effect: Effect,
    context: EffectContext,
    *,
    device_index: int = 0,
) -> list[Rgb]:
    level = max(0, min(100, device.transform.brightness)) / 100
    mapped = effect.colors_for_device(device_index, len(points))
    if mapped is not None:
        return [
            tuple(round(channel * level) for channel in color)
            for color in mapped
        ]  # type: ignore[return-value]
    return [
        tuple(round(channel * level) for channel in effect.color_at(x, y, context))
        for x, y in device_world_positions(device, points, width, height)
    ]  # type: ignore[return-value]


def _font(size: int, *, bold: bool = False) -> ImageFont.FreeTypeFont | ImageFont.ImageFont:
    names = ["segoeuib.ttf" if bold else "segoeui.ttf", "arial.ttf"]
    for name in names:
        try:
            return ImageFont.truetype(name, size=size)
        except OSError:
            continue
    return ImageFont.load_default()


def render_lcd_sample(
    width: int,
    height: int,
    effect: Effect,
    context: EffectContext,
    *,
    title: str,
    subtitle: str,
    circular: bool = False,
) -> Image.Image:
    image = Image.new("RGB", (width, height), "#05070B")
    draw = ImageDraw.Draw(image)
    strips = 64
    for index in range(strips):
        x0 = round(index * width / strips)
        x1 = round((index + 1) * width / strips)
        world_x = index * context.width / strips
        top = effect.color_at(world_x, context.height * 0.25, context)
        bottom = effect.color_at(world_x, context.height * 0.75, context)
        draw.rectangle((x0, 0, x1, height // 2), fill=top)
        draw.rectangle((x0, height // 2, x1, height), fill=bottom)

    margin = max(18, round(min(width, height) * (0.1 if circular else 0.06)))
    radius = max(18, round(min(width, height) * 0.05))
    if circular:
        draw.ellipse(
            (margin, margin, width - margin, height - margin),
            fill=(5, 7, 11),
            outline=(0, 255, 238),
            width=max(3, min(width, height) // 120),
        )
        title_font = _font(max(24, min(width // 10, height // 8)), bold=True)
        subtitle_font = _font(max(14, min(width // 24, height // 19)))
        status_font = _font(max(12, min(width // 31, height // 24)), bold=True)
        center_x = width / 2
        draw.text((center_x, height * 0.39), title, font=title_font, fill="white", anchor="mm")
        draw.text((center_x, height * 0.55), subtitle, font=subtitle_font, fill="#9DA8B8", anchor="mm")
        draw.text((center_x, height * 0.67), "PYTHON DIRECT", font=status_font, fill="#00FFEE", anchor="mm")
        return prepare_round_lcd_image(image, min(width, height))

    draw.rounded_rectangle(
        (margin, margin, width - margin, height - margin),
        radius=radius,
        fill=(5, 7, 11),
        outline=(0, 255, 238),
        width=max(2, min(width, height) // 180),
    )
    title_font = _font(max(22, min(width // 16, height // 5)), bold=True)
    subtitle_font = _font(max(14, min(width // 30, height // 11)))
    status_font = _font(max(12, min(width // 40, height // 14)), bold=True)
    draw.text((margin * 1.7, height * 0.28), title, font=title_font, fill="white")
    draw.text(
        (margin * 1.7, height * 0.53), subtitle, font=subtitle_font, fill="#9DA8B8"
    )
    draw.text(
        (margin * 1.7, height * 0.7),
        "PYTHON DIRECT  /  SAMPLE",
        font=status_font,
        fill="#00FFEE",
    )
    return image


def _scale_color(color: Rgb, amount: float) -> Rgb:
    return tuple(clamp for clamp in (max(0, min(255, round(value * amount))) for value in color))  # type: ignore[return-value]


def _lcd_palette(
    profile: LcdProfileLike,
    effect: Effect,
    context: EffectContext,
) -> tuple[Rgb, Rgb]:
    if profile.follow_effect:
        return (
            effect.color_at(context.width * 0.25, context.height * 0.35, context),
            effect.color_at(context.width * 0.76, context.height * 0.68, context),
        )
    accent = parse_hex_color(profile.accent)
    return accent, (accent[2], accent[0], accent[1])


def _lcd_background(
    width: int,
    height: int,
    effect: Effect,
    context: EffectContext,
    *,
    strength: float,
) -> Image.Image:
    image = Image.new("RGB", (width, height), "#04070A")
    draw = ImageDraw.Draw(image)
    strips = 72
    for index in range(strips):
        x0 = round(index * width / strips)
        x1 = round((index + 1) * width / strips)
        color = effect.color_at(
            index * context.width / strips,
            context.height * (0.3 + 0.28 * ((index % 5) / 4)),
            context,
        )
        draw.rectangle((x0, 0, x1, height), fill=_scale_color(color, strength))
    return image


def _fit_font(
    draw: ImageDraw.ImageDraw,
    text: str,
    max_width: int,
    preferred: int,
    *,
    bold: bool = False,
) -> ImageFont.FreeTypeFont | ImageFont.ImageFont:
    size = max(10, preferred)
    while size > 10:
        font = _font(size, bold=bold)
        if draw.textbbox((0, 0), text, font=font)[2] <= max_width:
            return font
        size -= max(1, preferred // 12)
    return _font(10, bold=bold)


def _metric_text(datum: TelemetryDatum) -> str:
    return f"{datum.value}{datum.unit}" if datum.unit in {"%", "°C"} else datum.value


def _datum_ratio(datum: TelemetryDatum) -> float:
    try:
        value = float(datum.value.replace(",", ""))
    except ValueError:
        return 0.68
    maximum = (
        100
        if datum.unit in {"%", "°C"}
        else 3000
        if datum.unit == "RPM"
        else 16000
        if datum.unit == "MB"
        else max(1, value * 1.25)
    )
    return max(0.04, min(1.0, value / maximum))


def _draw_waveform(
    draw: ImageDraw.ImageDraw,
    box: tuple[int, int, int, int],
    *,
    color_a: Rgb,
    color_b: Rgb,
    phase: float,
) -> None:
    left, top, right, bottom = box
    width, height = right - left, bottom - top
    grid = _scale_color(color_a, 0.18)
    for index in range(1, 6):
        x = left + round(width * index / 6)
        y = top + round(height * index / 6)
        draw.line((x, top, x, bottom), fill=grid, width=1)
        draw.line((left, y, right, y), fill=grid, width=1)
    points: list[tuple[float, float]] = []
    for index in range(81):
        progress = index / 80
        x = left + width * progress
        y = top + height * (
            0.5
            + math.sin(progress * math.tau * 2.2 + phase) * 0.22
            + math.sin(progress * math.tau * 5.3 - phase * 0.7) * 0.08
        )
        points.append((x, y))
    draw.line(points, fill=_scale_color(color_a, 0.3), width=8)
    draw.line(points, fill=color_b, width=3)


def _draw_terminal_row(
    draw: ImageDraw.ImageDraw,
    datum: TelemetryDatum,
    x: int,
    y: int,
    width: int,
    *,
    accent: Rgb,
    font_size: int,
) -> None:
    label_font = _font(font_size, bold=True)
    value_font = _fit_font(
        draw,
        _metric_text(datum),
        max(30, round(width * 0.42)),
        font_size + 4,
        bold=True,
    )
    draw.text((x, y), f"> {datum.label}", font=label_font, fill=accent, anchor="lm")
    draw.text((x + width, y), _metric_text(datum), font=value_font, fill="white", anchor="rm")


def _draw_metric(
    draw: ImageDraw.ImageDraw,
    datum: TelemetryDatum,
    box: tuple[int, int, int, int],
    *,
    accent: Rgb,
    align: str = "center",
    large: bool = False,
) -> None:
    left, top, right, bottom = box
    width, height = right - left, bottom - top
    label_font = _fit_font(
        draw,
        datum.label,
        max(20, width - 16),
        max(10, round(height * 0.12)),
        bold=True,
    )
    value_size = round(height * (0.48 if large else 0.34))
    value = _metric_text(datum)
    value_font = _fit_font(
        draw,
        value,
        max(20, width - 20),
        max(14, value_size),
        bold=True,
    )
    unit_font = _font(max(10, round(height * 0.12)), bold=True)
    if align == "left":
        x, anchor = left + max(8, round(width * 0.06)), "lm"
        draw.text((x, top + height * 0.24), datum.label, font=label_font, fill=accent, anchor="lm")
        draw.text((x, top + height * 0.61), value, font=value_font, fill="white", anchor=anchor)
        if datum.unit and datum.unit not in {"%", "°C"}:
            draw.text((x, top + height * 0.84), datum.unit, font=unit_font, fill="#778899", anchor="lm")
        return
    center_x = (left + right) / 2
    draw.text((center_x, top + height * 0.2), datum.label, font=label_font, fill=accent, anchor="mm")
    draw.text((center_x, top + height * 0.57), value, font=value_font, fill="white", anchor="mm")
    if datum.unit and datum.unit not in {"%", "°C"}:
        draw.text((center_x, top + height * 0.83), datum.unit, font=unit_font, fill="#778899", anchor="mm")


def render_lcd_dashboard(
    width: int,
    height: int,
    effect: Effect,
    context: EffectContext,
    *,
    profile: LcdProfileLike,
    telemetry: Mapping[str, TelemetryDatum],
    circular: bool = False,
) -> Image.Image:
    """Render selectable information using a display-specific dashboard style."""

    primary = telemetry[profile.primary_info]
    secondary = telemetry[profile.secondary_info]
    tertiary = telemetry[profile.tertiary_info]
    color_a, color_b = _lcd_palette(profile, effect, context)
    ambient = profile.style == "ambient"
    image = (
        Image.new("RGB", (width, height), "#04070A")
        if circular and not ambient
        else _lcd_background(
            width,
            height,
            effect,
            context,
            strength=0.58 if ambient else 0.13,
        )
    )
    draw = ImageDraw.Draw(image)
    stroke = max(2, round(min(width, height) * 0.008))

    if circular:
        inset = round(width * 0.055)
        draw.ellipse((inset, inset, width - inset, height - inset), outline=color_a, width=stroke)
        if profile.style == "orbit":
            # Keep the decorative orbit in its own outer annulus.  Text lives on
            # one flat inner surface so no card or glyph visually covers a ring.
            draw.ellipse((48, 48, width - 48, height - 48), fill="#04070A", outline=_scale_color(color_a, .38), width=2)
            draw.arc((48, 48, width - 48, height - 48), 205, 325, fill=color_b, width=stroke * 2)
            draw.arc((48, 48, width - 48, height - 48), 25, 145, fill=color_a, width=stroke)
            draw.line((128, 146, width - 128, 146), fill=_scale_color(color_b, .34), width=2)
            draw.line((128, height - 146, width - 128, height - 146), fill=_scale_color(color_a, .34), width=2)
            _draw_metric(draw, secondary, (120, 72, width - 120, 144), accent=color_b)
            _draw_metric(draw, primary, (96, 150, width - 96, height - 150), accent=color_a, large=True)
            _draw_metric(draw, tertiary, (120, height - 144, width - 120, height - 72), accent=color_a)
        elif profile.style == "minimal":
            _draw_metric(draw, primary, (72, 105, width - 72, height - 115), accent=color_a, large=True)
            _draw_metric(draw, secondary, (88, height - 142, width - 88, height - 58), accent=color_b)
        elif profile.style == "ambient":
            draw.ellipse((58, 58, width - 58, height - 58), fill="#05080C", outline=color_b, width=stroke)
            _draw_metric(draw, primary, (88, 88, width - 88, 282), accent=color_a, large=True)
            _draw_metric(draw, secondary, (76, 294, width // 2 - 6, 394), accent=color_b)
            _draw_metric(draw, tertiary, (width // 2 + 6, 294, width - 76, 394), accent=color_a)
        elif profile.style == "gauge":
            for index, (datum, color) in enumerate(((primary, color_a), (secondary, color_b), (tertiary, color_a))):
                ring_inset = 52 + index * 28
                bounds = (ring_inset, ring_inset, width - ring_inset, height - ring_inset)
                draw.arc(bounds, 135, 405, fill="#1B2730", width=11)
                draw.arc(bounds, 135, 135 + round(270 * _datum_ratio(datum)), fill=color, width=11)
            draw.ellipse((132, 132, width - 132, height - 132), fill="#04070A", outline=_scale_color(color_a, .32), width=2)
            draw.rounded_rectangle((152, 56, width - 152, 116), radius=17, fill="#071018", outline=_scale_color(color_b, .7), width=2)
            draw.rounded_rectangle((152, height - 116, width - 152, height - 56), radius=17, fill="#071018", outline=_scale_color(color_a, .7), width=2)
            _draw_metric(draw, primary, (145, 145, width - 145, height - 145), accent=color_a, large=True)
            _draw_metric(draw, secondary, (158, 59, width - 158, 113), accent=color_b)
            _draw_metric(draw, tertiary, (158, height - 113, width - 158, height - 59), accent=color_a)
        elif profile.style == "terminal":
            draw.ellipse((54, 54, width - 54, height - 54), fill="#020806", outline=_scale_color(color_a, .65), width=2)
            mono = _font(17, bold=True)
            draw.text((width / 2, 105), "SYSTEM // LOCAL", font=mono, fill=color_a, anchor="mm")
            for row, datum in enumerate((primary, secondary, tertiary)):
                _draw_terminal_row(draw, datum, 102, 184 + row * 62, width - 204, accent=color_b if row == 1 else color_a, font_size=14)
            draw.text((width / 2, 382), "● DIRECT CONTROL ONLINE", font=_font(11, bold=True), fill="#5EF2A5", anchor="mm")
        elif profile.style == "split":
            for index, (datum, color) in enumerate(((primary, color_a), (secondary, color_b), (tertiary, color_a))):
                top = 72 + index * 116
                draw.rounded_rectangle((82, top, width - 82, top + 96), radius=22, fill="#081018", outline=_scale_color(color, .65), width=2)
                _draw_metric(draw, datum, (86, top + 3, width - 86, top + 93), accent=color, align="left", large=index == 0)
        elif profile.style == "waveform":
            _draw_metric(draw, primary, (96, 54, width - 96, 155), accent=color_a, large=True)
            _draw_waveform(draw, (72, 158, width - 72, 330), color_a=color_a, color_b=color_b, phase=_datum_ratio(primary) * math.tau)
            _draw_metric(draw, secondary, (65, 340, width // 2, 420), accent=color_b)
            _draw_metric(draw, tertiary, (width // 2, 340, width - 65, 420), accent=color_a)
        else:
            _draw_metric(draw, primary, (96, 70, width - 96, 272), accent=color_a, large=True)
            draw.rounded_rectangle((72, 290, width // 2 - 8, 398), radius=20, fill="#081018", outline=_scale_color(color_b, 0.75), width=2)
            draw.rounded_rectangle((width // 2 + 8, 290, width - 72, 398), radius=20, fill="#081018", outline=_scale_color(color_a, 0.75), width=2)
            _draw_metric(draw, secondary, (76, 293, width // 2 - 12, 395), accent=color_b)
            _draw_metric(draw, tertiary, (width // 2 + 12, 293, width - 76, 395), accent=color_a)
        return prepare_round_lcd_image(image, min(width, height))

    margin_x = max(24, round(width * 0.025))
    margin_y = max(18, round(height * 0.09))
    draw.rounded_rectangle(
        (margin_x, margin_y, width - margin_x, height - margin_y),
        radius=max(14, round(height * 0.06)),
        fill="#05080C",
        outline=color_a,
        width=stroke,
    )
    if profile.style == "minimal":
        _draw_metric(draw, primary, (margin_x * 2, margin_y, round(width * 0.63), height - margin_y), accent=color_a, align="left", large=True)
        _draw_metric(draw, secondary, (round(width * 0.65), margin_y + 8, width - margin_x * 2, height // 2), accent=color_b, align="left")
        _draw_metric(draw, tertiary, (round(width * 0.65), height // 2, width - margin_x * 2, height - margin_y - 8), accent=color_a, align="left")
    elif profile.style == "orbit":
        diameter = round(height * 0.72)
        circle = (margin_x * 2, (height - diameter) // 2, margin_x * 2 + diameter, (height + diameter) // 2)
        draw.ellipse(circle, outline=color_b, width=stroke * 2)
        inner = round(diameter * 0.13)
        draw.arc((circle[0] + inner, circle[1] + inner, circle[2] - inner, circle[3] - inner), 205, 505, fill=color_a, width=stroke)
        _draw_metric(draw, primary, circle, accent=color_a, large=True)
        content_left = circle[2] + round(width * 0.035)
        _draw_metric(draw, secondary, (content_left, margin_y, width - margin_x * 2, height // 2), accent=color_b, align="left")
        _draw_metric(draw, tertiary, (content_left, height // 2, width - margin_x * 2, height - margin_y), accent=color_a, align="left")
    elif profile.style == "ambient":
        _draw_metric(draw, primary, (margin_x * 2, margin_y, round(width * 0.56), height - margin_y), accent=color_a, align="left", large=True)
        card_left = round(width * 0.59)
        draw.rounded_rectangle((card_left, margin_y * 2, width - margin_x * 2, height // 2 - 7), radius=14, fill="#071018")
        draw.rounded_rectangle((card_left, height // 2 + 7, width - margin_x * 2, height - margin_y * 2), radius=14, fill="#071018")
        _draw_metric(draw, secondary, (card_left, margin_y * 2, width - margin_x * 2, height // 2 - 7), accent=color_b, align="left")
        _draw_metric(draw, tertiary, (card_left, height // 2 + 7, width - margin_x * 2, height - margin_y * 2), accent=color_a, align="left")
    elif profile.style == "gauge":
        data = ((primary, color_a), (secondary, color_b), (tertiary, color_a))
        available = width - margin_x * 4
        cell_width = available // 3
        diameter = min(round(height * .7), round(cell_width * .72))
        for index, (datum, color) in enumerate(data):
            center_x = margin_x * 2 + cell_width * index + cell_width // 2
            top = (height - diameter) // 2
            bounds = (center_x - diameter // 2, top, center_x + diameter // 2, top + diameter)
            draw.arc(bounds, 135, 405, fill="#1A252E", width=stroke * 2)
            draw.arc(bounds, 135, 135 + round(270 * _datum_ratio(datum)), fill=color, width=stroke * 2)
            _draw_metric(draw, datum, bounds, accent=color, large=index == 0)
    elif profile.style == "terminal":
        draw.text((margin_x * 2, margin_y * 1.55), "SYSTEM TELEMETRY // LOCAL DIRECT", font=_font(round(height * .055), bold=True), fill=color_a, anchor="lm")
        row_y = [round(height * .37), round(height * .56), round(height * .75)]
        for index, (datum, color) in enumerate(((primary, color_a), (secondary, color_b), (tertiary, color_a))):
            _draw_terminal_row(draw, datum, margin_x * 2, row_y[index], width - margin_x * 4, accent=color, font_size=round(height * .052))
        draw.text((width - margin_x * 2, height - margin_y * 1.35), "● 30s AUTO REFRESH", font=_font(round(height * .035), bold=True), fill="#5EF2A5", anchor="rm")
    elif profile.style == "split":
        gap = round(width * .012)
        left = margin_x * 2
        right = width - margin_x * 2
        cell_width = (right - left - gap * 2) // 3
        for index, (datum, color) in enumerate(((primary, color_a), (secondary, color_b), (tertiary, color_a))):
            cell_left = left + index * (cell_width + gap)
            box = (cell_left, margin_y * 1.7, cell_left + cell_width, height - margin_y * 1.7)
            draw.rounded_rectangle(box, radius=round(height * .045), fill="#091119", outline=_scale_color(color, .58), width=2)
            _draw_metric(draw, datum, box, accent=color, large=index == 0)
    elif profile.style == "waveform":
        plot = (round(width * .31), round(height * .18), width - margin_x * 2, round(height * .79))
        _draw_waveform(draw, plot, color_a=color_a, color_b=color_b, phase=_datum_ratio(primary) * math.tau)
        _draw_metric(draw, primary, (margin_x * 2, margin_y, round(width * .3), height - margin_y), accent=color_a, align="left", large=True)
        _draw_metric(draw, secondary, (round(width * .66), round(height * .08), width - margin_x * 2, round(height * .35)), accent=color_b, align="left")
        _draw_metric(draw, tertiary, (round(width * .66), round(height * .7), width - margin_x * 2, round(height * .94)), accent=color_a, align="left")
    else:
        primary_right = round(width * 0.52)
        _draw_metric(draw, primary, (margin_x * 2, margin_y, primary_right, height - margin_y), accent=color_a, align="left", large=True)
        card_left = primary_right + round(width * 0.025)
        card_right = width - margin_x * 2
        card_gap = max(8, round(height * 0.025))
        draw.rounded_rectangle((card_left, margin_y * 2, card_right, height // 2 - card_gap), radius=14, fill="#091119", outline=_scale_color(color_b, .55), width=2)
        draw.rounded_rectangle((card_left, height // 2 + card_gap, card_right, height - margin_y * 2), radius=14, fill="#091119", outline=_scale_color(color_a, .55), width=2)
        _draw_metric(draw, secondary, (card_left, margin_y * 2, card_right, height // 2 - card_gap), accent=color_b, align="left")
        _draw_metric(draw, tertiary, (card_left, height // 2 + card_gap, card_right, height - margin_y * 2), accent=color_a, align="left")
    return image


def prepare_round_lcd_image(image: Image.Image, size: int = 480) -> Image.Image:
    """Center-crop content and black out pixels outside the round H2 panel."""
    fitted = ImageOps.fit(
        image.convert("RGB"),
        (size, size),
        method=Image.Resampling.LANCZOS,
        centering=(0.5, 0.5),
    )
    mask = Image.new("L", (size, size), 0)
    ImageDraw.Draw(mask).ellipse((0, 0, size - 1, size - 1), fill=255)
    output = Image.new("RGB", (size, size), "black")
    output.paste(fitted, (0, 0), mask)
    return output
