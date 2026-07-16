from __future__ import annotations

import colorsys
import math
from dataclasses import dataclass

from .devices.base import Rgb


def clamp8(value: float) -> int:
    return max(0, min(255, round(value)))


@dataclass(frozen=True, slots=True)
class EffectContext:
    width: float = 320
    height: float = 200
    time: float = 0


class Effect:
    name = "effect"
    spatial_3d = False

    def color_at(self, x: float, y: float, context: EffectContext) -> Rgb:
        raise NotImplementedError

    def color_at_3d(
        self,
        x: float,
        y: float,
        z: float,
        context: EffectContext,
    ) -> Rgb:
        del z
        return self.color_at(x, y, context)

    def colors_for_component(
        self,
        component_index: int,
        led_count: int,
    ) -> list[Rgb] | None:
        return None

    def colors_for_device(
        self,
        device_index: int,
        led_count: int,
    ) -> list[Rgb] | None:
        return None


@dataclass(slots=True)
class Solid(Effect):
    color: Rgb
    name = "solid"

    def color_at(self, x: float, y: float, context: EffectContext) -> Rgb:
        return self.color


@dataclass(slots=True)
class Rainbow(Effect):
    speed: float = 0.08
    scale: float = 0.55
    name = "rainbow"

    def color_at(self, x: float, y: float, context: EffectContext) -> Rgb:
        hue = ((x / context.width) * self.scale + context.time * self.speed) % 1
        red, green, blue = colorsys.hsv_to_rgb(hue, 1, 1)
        return clamp8(red * 255), clamp8(green * 255), clamp8(blue * 255)


@dataclass(slots=True)
class NeonStorm(Effect):
    color1: Rgb = (240, 0, 255)
    color2: Rgb = (0, 255, 255)
    background: Rgb = (0, 23, 35)
    speed: float = 0.12
    name = "neon-storm"

    def color_at(self, x: float, y: float, context: EffectContext) -> Rgb:
        phase = x * 0.055 + y * 0.018 - context.time * self.speed * 12
        rain = max(0.0, math.sin(phase)) ** 9
        cloud = (math.sin(x * 0.025 + context.time * 0.7) + 1) * 0.08
        blend = (math.sin(x * 0.018 + y * 0.012) + 1) / 2
        neon = tuple(
            self.color1[index] * (1 - blend) + self.color2[index] * blend
            for index in range(3)
        )
        strength = min(1.0, rain * 0.9 + cloud)
        return tuple(
            clamp8(self.background[index] * (1 - strength) + neon[index] * strength)
            for index in range(3)
        )  # type: ignore[return-value]


@dataclass(slots=True)
class Diagnostic(Effect):
    speed: float = 0.2
    name = "diagnostic"

    def color_at(self, x: float, y: float, context: EffectContext) -> Rgb:
        section = int((x + context.time * self.speed * 40) / max(1, context.width / 3)) % 3
        return ((255, 0, 0), (0, 255, 0), (0, 0, 255))[section]


_PERMUTATION = (
    151, 160, 137, 91, 90, 15, 131, 13, 201, 95, 96, 53, 194, 233, 7, 225,
    140, 36, 103, 30, 69, 142, 8, 99, 37, 240, 21, 10, 23, 190, 6, 148,
    247, 120, 234, 75, 0, 26, 197, 62, 94, 252, 219, 203, 117, 35, 11, 32,
    57, 177, 33, 88, 237, 149, 56, 87, 174, 20, 125, 136, 171, 168, 68, 175,
    74, 165, 71, 134, 139, 48, 27, 166, 77, 146, 158, 231, 83, 111, 229, 122,
    60, 211, 133, 230, 220, 105, 92, 41, 55, 46, 245, 40, 244, 102, 143, 54,
    65, 25, 63, 161, 1, 216, 80, 73, 209, 76, 132, 187, 208, 89, 18, 169,
    200, 196, 135, 130, 116, 188, 159, 86, 164, 100, 109, 198, 173, 186, 3, 64,
    52, 217, 226, 250, 124, 123, 5, 202, 38, 147, 118, 126, 255, 82, 85, 212,
    207, 206, 59, 227, 47, 16, 58, 17, 182, 189, 28, 42, 223, 183, 170, 213,
    119, 248, 152, 2, 44, 154, 163, 70, 221, 153, 101, 155, 167, 43, 172, 9,
    129, 22, 39, 253, 19, 98, 108, 110, 79, 113, 224, 232, 178, 185, 112, 104,
    218, 246, 97, 228, 251, 34, 242, 193, 238, 210, 144, 12, 191, 179, 162, 241,
    81, 51, 145, 235, 249, 14, 239, 107, 49, 192, 214, 31, 181, 199, 106, 157,
    184, 84, 204, 176, 115, 121, 50, 45, 127, 4, 150, 254, 138, 236, 205, 93,
    222, 114, 67, 29, 24, 72, 243, 141, 128, 195, 78, 66, 215, 61, 156, 180,
)
_PERM = _PERMUTATION * 2


def _fade(value: float) -> float:
    return value * value * value * (value * (value * 6 - 15) + 10)


def _lerp(start: float, end: float, amount: float) -> float:
    return start + (end - start) * amount


def _gradient(hash_value: int, x: float, y: float, z: float) -> float:
    value = hash_value & 15
    first = x if value < 8 else y
    second = y if value < 4 else (x if value in (12, 14) else z)
    return (-first if value & 1 else first) + (-second if value & 2 else second)


def perlin3(x: float, y: float, z: float) -> float:
    """Ken Perlin's improved deterministic 3D gradient noise."""

    floor_x, floor_y, floor_z = math.floor(x), math.floor(y), math.floor(z)
    unit_x, unit_y, unit_z = floor_x & 255, floor_y & 255, floor_z & 255
    x -= floor_x
    y -= floor_y
    z -= floor_z
    u, v, w = _fade(x), _fade(y), _fade(z)
    a = _PERM[unit_x] + unit_y
    aa, ab = _PERM[a] + unit_z, _PERM[a + 1] + unit_z
    b = _PERM[unit_x + 1] + unit_y
    ba, bb = _PERM[b] + unit_z, _PERM[b + 1] + unit_z
    return _lerp(
        _lerp(
            _lerp(_gradient(_PERM[aa], x, y, z), _gradient(_PERM[ba], x - 1, y, z), u),
            _lerp(_gradient(_PERM[ab], x, y - 1, z), _gradient(_PERM[bb], x - 1, y - 1, z), u),
            v,
        ),
        _lerp(
            _lerp(_gradient(_PERM[aa + 1], x, y, z - 1), _gradient(_PERM[ba + 1], x - 1, y, z - 1), u),
            _lerp(_gradient(_PERM[ab + 1], x, y - 1, z - 1), _gradient(_PERM[bb + 1], x - 1, y - 1, z - 1), u),
            v,
        ),
        w,
    )


def _fractal_perlin3(x: float, y: float, z: float) -> float:
    total = 0.0
    amplitude = 0.58
    normalizer = 0.0
    frequency = 1.0
    for _ in range(3):
        total += perlin3(x * frequency, y * frequency, z * frequency) * amplitude
        normalizer += amplitude
        amplitude *= 0.5
        frequency *= 2.03
    return total / normalizer


@dataclass(slots=True)
class Perlin3D(Effect):
    primary: Rgb = (132, 72, 255)
    secondary: Rgb = (0, 232, 255)
    speed: float = 0.28
    scale: float = 0.72
    name = "perlin-3d"
    spatial_3d = True

    def _mix(self, x: float, y: float, z: float, context: EffectContext) -> Rgb:
        drift = context.time * self.speed
        noise = _fractal_perlin3(
            x * self.scale + drift * 0.31,
            y * self.scale - drift * 0.19,
            z * self.scale + drift * 0.23,
        )
        amount = max(0.0, min(1.0, noise * 0.72 + 0.5))
        amount = amount * amount * (3 - 2 * amount)
        return tuple(
            clamp8(self.primary[index] * (1 - amount) + self.secondary[index] * amount)
            for index in range(3)
        )  # type: ignore[return-value]

    def color_at(self, x: float, y: float, context: EffectContext) -> Rgb:
        model_x = (x / max(1, context.width) - 0.5) * 4.76
        model_y = (0.5 - y / max(1, context.height)) * 3.55
        return self._mix(model_x, model_y, 0.0, context)

    def color_at_3d(
        self,
        x: float,
        y: float,
        z: float,
        context: EffectContext,
    ) -> Rgb:
        return self._mix(x, y, z, context)


def _spatial_canvas_position(
    x: float,
    y: float,
    context: EffectContext,
) -> tuple[float, float, float]:
    """Map the legacy 320x200 layout canvas into the TL-M10 model volume."""

    return (
        (x / max(1, context.width) - 0.5) * 4.76,
        (0.5 - y / max(1, context.height)) * 3.55,
        0.0,
    )


def _smooth_spatial_amount(value: float) -> float:
    amount = max(0.0, min(1.0, value))
    return amount * amount * (3 - 2 * amount)


def _spatial_mix(primary: Rgb, secondary: Rgb, amount: float) -> Rgb:
    blend = _smooth_spatial_amount(amount)
    return tuple(
        clamp8(primary[index] * (1 - blend) + secondary[index] * blend)
        for index in range(3)
    )  # type: ignore[return-value]


@dataclass(slots=True)
class Wave3D(Effect):
    """A diagonal plane wave that travels through all three model axes."""

    primary: Rgb = (255, 23, 79)
    secondary: Rgb = (0, 232, 255)
    speed: float = 0.34
    name = "wave-3d"
    spatial_3d = True

    def _mix(self, x: float, y: float, z: float, context: EffectContext) -> Rgb:
        phase = x * 1.65 + y * 0.78 + z * 1.18 - context.time * self.speed * 6
        return _spatial_mix(self.primary, self.secondary, (math.sin(phase) + 1) / 2)

    def color_at(self, x: float, y: float, context: EffectContext) -> Rgb:
        return self._mix(*_spatial_canvas_position(x, y, context), context)

    def color_at_3d(self, x: float, y: float, z: float, context: EffectContext) -> Rgb:
        return self._mix(x, y, z, context)


@dataclass(slots=True)
class RadialPulse3D(Effect):
    """Concentric shells radiating from a gently moving point inside the case."""

    primary: Rgb = (255, 176, 0)
    secondary: Rgb = (70, 91, 255)
    speed: float = 0.30
    name = "radial-3d"
    spatial_3d = True

    def _mix(self, x: float, y: float, z: float, context: EffectContext) -> Rgb:
        drift = context.time * self.speed
        center_x = math.sin(drift * 1.4) * 0.38
        center_y = math.cos(drift * 1.1) * 0.24
        center_z = math.sin(drift * 0.9) * 0.32
        radius = math.sqrt(
            (x - center_x) ** 2
            + ((y - center_y) * 1.05) ** 2
            + ((z - center_z) * 0.82) ** 2
        )
        phase = radius * 3.55 - context.time * self.speed * 7
        return _spatial_mix(self.primary, self.secondary, (math.sin(phase) + 1) / 2)

    def color_at(self, x: float, y: float, context: EffectContext) -> Rgb:
        return self._mix(*_spatial_canvas_position(x, y, context), context)

    def color_at_3d(self, x: float, y: float, z: float, context: EffectContext) -> Rgb:
        return self._mix(x, y, z, context)


@dataclass(slots=True)
class Helix3D(Effect):
    """A double helix rotating around the case's vertical axis."""

    primary: Rgb = (255, 54, 209)
    secondary: Rgb = (80, 255, 138)
    speed: float = 0.32
    name = "helix-3d"
    spatial_3d = True

    def _mix(self, x: float, y: float, z: float, context: EffectContext) -> Rgb:
        angle = math.atan2(z, x)
        radius = math.sqrt(x * x + z * z)
        phase = angle * 2 + y * 2.35 + radius * 0.45 - context.time * self.speed * 7
        return _spatial_mix(self.primary, self.secondary, (math.sin(phase) + 1) / 2)

    def color_at(self, x: float, y: float, context: EffectContext) -> Rgb:
        return self._mix(*_spatial_canvas_position(x, y, context), context)

    def color_at_3d(self, x: float, y: float, z: float, context: EffectContext) -> Rgb:
        return self._mix(x, y, z, context)


@dataclass(slots=True)
class Vortex3D(Effect):
    """A fast corkscrew with an expanding shock wave through the whole case."""

    primary: Rgb = (255, 42, 109)
    secondary: Rgb = (5, 217, 232)
    speed: float = 0.75
    name = "vortex-3d"
    spatial_3d = True

    def _mix(self, x: float, y: float, z: float, context: EffectContext) -> Rgb:
        angle = math.atan2(z, x)
        radius = math.sqrt(x * x + z * z)
        time_phase = context.time * self.speed
        corkscrew = math.sin(
            angle * 3.0 + radius * 2.15 + y * 1.45 - time_phase * 8
        )
        shockwave = math.sin(radius * 4.2 - y * 0.72 + time_phase * 4)
        amount = (corkscrew + 1) * 0.36 + (shockwave + 1) * 0.14
        return _spatial_mix(self.primary, self.secondary, amount)

    def color_at(self, x: float, y: float, context: EffectContext) -> Rgb:
        return self._mix(*_spatial_canvas_position(x, y, context), context)

    def color_at_3d(
        self,
        x: float,
        y: float,
        z: float,
        context: EffectContext,
    ) -> Rgb:
        return self._mix(x, y, z, context)


PHOTO_MAP_START: Rgb = (255, 32, 72)
PHOTO_MAP_END: Rgb = (0, 232, 255)


def photo_map_pair(component_index: int) -> tuple[Rgb, Rgb]:
    """Use one camera-safe pair everywhere: pink starts, cyan ends."""

    del component_index
    return PHOTO_MAP_START, PHOTO_MAP_END


@dataclass(slots=True)
class PhotoMap(Effect):
    """Static per-component two-color beacons for identifying wiring from a photo."""

    name = "photo-map"

    def color_at(self, x: float, y: float, context: EffectContext) -> Rgb:
        start, end = photo_map_pair(int(max(0, x) // 24))
        return start if x % 24 < 12 else end

    def colors_for_component(
        self,
        component_index: int,
        led_count: int,
    ) -> list[Rgb] | None:
        if led_count <= 0:
            return []
        start, end = photo_map_pair(component_index)
        marker_count = max(1, min(3, led_count // 4))
        split = max(1, led_count // 2)
        colors: list[Rgb] = []
        for led_index in range(led_count):
            base = start if led_index < split else end
            is_endpoint = (
                led_index < marker_count
                or led_index >= led_count - marker_count
            )
            level = 1.0 if is_endpoint else 0.32
            colors.append(tuple(round(channel * level) for channel in base))  # type: ignore[arg-type]
        return colors

    def colors_for_device(
        self,
        device_index: int,
        led_count: int,
    ) -> list[Rgb] | None:
        return self.colors_for_component(device_index, led_count)
