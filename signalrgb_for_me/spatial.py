"""Physical 3D LED coordinates matching the TL-M10 VISION WebGL model."""

from __future__ import annotations

import math

from .layout_math import led_world_positions
from .model import LedComponent


Vec3 = tuple[float, float, float]


def _rotate_x(point: Vec3, angle: float) -> Vec3:
    x, y, z = point
    cosine, sine = math.cos(angle), math.sin(angle)
    return x, y * cosine - z * sine, y * sine + z * cosine


def _rotate_y(point: Vec3, angle: float) -> Vec3:
    x, y, z = point
    cosine, sine = math.cos(angle), math.sin(angle)
    return x * cosine + z * sine, y, -x * sine + z * cosine


def _rotate_z(point: Vec3, angle: float) -> Vec3:
    x, y, z = point
    cosine, sine = math.cos(angle), math.sin(angle)
    return x * cosine - y * sine, x * sine + y * cosine, z


def _translate(point: Vec3, offset: Vec3) -> Vec3:
    return tuple(point[index] + offset[index] for index in range(3))  # type: ignore[return-value]


def _fan_points(component: LedComponent) -> list[Vec3]:
    label = component.label.casefold()
    if label == "zb-360" and component.transform.y < 100:
        width, height = 3.62, 1.23
        position = (0.0, 1.69, 0.08)
        face_rotation, face_flip_y = math.pi, False
        mount_x, mount_y = math.pi / 2, 0.0
    elif label == "zb-360":
        width, height = 3.62, 1.23
        position = (0.0, -1.03, 0.2)
        face_rotation, face_flip_y = math.pi, True
        mount_x, mount_y = -math.pi / 2, 0.0
    elif label == "zb-240":
        width, height = 1.23, 2.42
        position = (1.67, 0.35, -0.32)
        face_rotation, face_flip_y = 0.0, True
        mount_x, mount_y = 0.0, 0.0
    else:
        width, height = 1.2, 1.2
        position = (-1.98, 0.52, -0.36)
        face_rotation, face_flip_y = math.pi * 1.5, True
        mount_x, mount_y = 0.0, math.pi / 2

    center_x = (component.width - 1) / 2
    center_y = (component.height - 1) / 2
    layout_angle = math.radians(component.transform.rotation)
    normalized: list[tuple[float, float]] = []
    for raw_x, raw_y in component.led_coordinates:
        local_x = component.width - 1 - raw_x if component.transform.flipped else raw_x
        local_y = component.height - 1 - raw_y if component.transform.flipped_v else raw_y
        local_x -= center_x
        local_y -= center_y
        cosine, sine = math.cos(layout_angle), math.sin(layout_angle)
        normalized.append(
            (
                local_x * cosine - local_y * sine,
                local_x * sine + local_y * cosine,
            )
        )
    min_x = min((item[0] for item in normalized), default=0.0)
    max_x = max((item[0] for item in normalized), default=1.0)
    min_y = min((item[1] for item in normalized), default=0.0)
    max_y = max((item[1] for item in normalized), default=1.0)

    result: list[Vec3] = []
    for raw_x, raw_y in normalized:
        x = ((raw_x - min_x) / max(0.001, max_x - min_x) - 0.5) * (width - 0.13)
        y = (0.5 - (raw_y - min_y) / max(0.001, max_y - min_y)) * (height - 0.13)
        point: Vec3 = (x, -y if face_flip_y else y, 0.232)
        point = _rotate_z(point, face_rotation)
        point = _rotate_x(point, mount_x)
        point = _rotate_y(point, mount_y)
        result.append(_translate(point, position))
    return result


def _nf2_points(component: LedComponent) -> list[Vec3]:
    """Map each shared address to the midpoint of its mirrored fan emitters."""

    result: list[Vec3] = []
    for logical_index in range(component.led_count):
        slot = (logical_index - 1) % component.led_count
        top_angle = -math.pi / 2 + slot / component.led_count * math.tau
        bottom_angle = math.pi / 2 - slot / component.led_count * math.tau
        top = (math.cos(top_angle) * 0.245, 0.36 + math.sin(top_angle) * 0.245)
        bottom = (math.cos(bottom_angle) * 0.245, -0.36 + math.sin(bottom_angle) * 0.245)
        result.append((0.57 + (top[0] + bottom[0]) / 2, 0.44 + (top[1] + bottom[1]) / 2, -0.125))
    return result


def _strip_slot(component: LedComponent) -> tuple[Vec3, Vec3, int, bool]:
    x, y = component.transform.x, component.transform.y
    if y < 30 and x < 100:
        return (0.0, 2.105, 1.19), (4.16, 0.035, 0.035), 2, True
    if y < 30:
        return (2.395, 2.105, 0.0), (0.035, 0.035, 1.88), 0, False
    if y < 80 and x < 42:
        return (-0.95, 1.08, -0.43), (0.17, 0.06, 0.035), 2, True
    if y < 80:
        return (-0.68, 1.08, -0.43), (0.17, 0.06, 0.035), 2, True
    if y < 130:
        return (0.92, 0.25, -0.43), (0.055, 0.62, 0.035), 2, False
    if x < 100:
        return (-0.72, -1.235, 1.19), (2.75, 0.035, 0.035), 2, False
    return (2.395, -1.235, 0.0), (0.035, 0.035, 1.84), 0, False


def _strip_points(component: LedComponent) -> list[Vec3]:
    position, size, normal_axis, physical_reverse = _strip_slot(component)
    axis = max(range(3), key=lambda index: size[index])
    layout_reverse = (
        component.transform.flipped_v if axis == 1 else component.transform.flipped
    )
    reverse = layout_reverse != physical_reverse
    result: list[Vec3] = []
    for logical_index in range(component.led_count):
        raw = (logical_index + 0.5) / component.led_count
        progress = 1 - raw if reverse else raw
        point = list(position)
        point[axis] += (progress - 0.5) * size[axis]
        point[normal_axis] += 0.018
        result.append(tuple(point))  # type: ignore[arg-type]
    return result


def _pump_points(component: LedComponent) -> list[Vec3]:
    center = (-0.42, 0.34, 0.63)
    return [
        (
            center[0] + math.cos(index / component.led_count * math.tau) * 0.39,
            center[1] + math.sin(index / component.led_count * math.tau) * 0.39,
            center[2],
        )
        for index in range(component.led_count)
    ]


def led_model_positions(component: LedComponent) -> list[Vec3]:
    """Return one physical model-space point for every logical LED address."""

    if component.id == "hydroshift-ii-led-ring":
        return _pump_points(component)
    if component.kind.casefold() == "fan":
        return _fan_points(component)
    if component.kind.casefold() == "strip" and component.channel == 5:
        return _nf2_points(component)
    if component.kind.casefold() == "strip":
        return _strip_points(component)

    # Safe model-space fallback for any newly added case component.
    return [
        ((x / 320 - 0.5) * 4.76, (0.5 - y / 200) * 3.55, 0.0)
        for x, y in led_world_positions(component)
    ]
