from __future__ import annotations

import pytest

from signalrgb_for_me.layout_math import transformed_points
from signalrgb_for_me.model import Scale, Transform


def test_signalrgb_horizontal_flip_is_applied_before_rotation() -> None:
    transform = Transform(
        x=10,
        y=20,
        scale=Scale(x=2, y=3),
        rotation=90,
        flipped=True,
    )

    points = transformed_points([(0, 0)], width=3, height=3, transform=transform)

    assert points[0] == pytest.approx((13, 22))


def test_signalrgb_vertical_flip_is_applied_before_rotation() -> None:
    transform = Transform(
        x=10,
        y=20,
        scale=Scale(x=2, y=3),
        rotation=90,
        flipped_v=True,
    )

    points = transformed_points([(0, 0)], width=3, height=3, transform=transform)

    assert points[0] == pytest.approx((7, 18))
