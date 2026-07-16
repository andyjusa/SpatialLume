from __future__ import annotations

import math
from collections.abc import Sequence

from .model import DevicePlacement, LedComponent, Transform


def transformed_points(
    points: Sequence[Sequence[float]],
    width: float,
    height: float,
    transform: Transform,
) -> list[tuple[float, float]]:
    center_x = (width - 1) / 2
    center_y = (height - 1) / 2
    angle = math.radians(transform.rotation)
    cosine = math.cos(angle)
    sine = math.sin(angle)
    result: list[tuple[float, float]] = []
    for raw_x, raw_y in points:
        local_x = width - 1 - raw_x if transform.flipped else raw_x
        local_y = height - 1 - raw_y if transform.flipped_v else raw_y
        local_x = (local_x - center_x) * transform.scale.x
        local_y = (local_y - center_y) * transform.scale.y
        rotated_x = local_x * cosine - local_y * sine
        rotated_y = local_x * sine + local_y * cosine
        result.append((transform.x + rotated_x, transform.y + rotated_y))
    return result


def led_world_positions(component: LedComponent) -> list[tuple[float, float]]:
    """Apply flip/scale/rotation/translation to component LED points."""

    return transformed_points(
        component.led_coordinates,
        component.width,
        component.height,
        component.transform,
    )


def device_world_positions(
    device: DevicePlacement,
    points: Sequence[Sequence[float]],
    width: float,
    height: float,
) -> list[tuple[float, float]]:
    return transformed_points(points, width, height, device.transform)
