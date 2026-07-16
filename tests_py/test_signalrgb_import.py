from __future__ import annotations

import json

from signalrgb_for_me.model import Transform
from signalrgb_for_me.signalrgb import decode_qvariant_json


def _variant(payload: dict[str, object]) -> bytes:
    text = json.dumps(payload, separators=(",", ":"))
    prefix = "@Variant(".encode("utf-16-le") + bytes.fromhex(
        "000000000000008f0000000000000067"
    )
    return prefix + text.encode("utf-16-le") + ")".encode("utf-16-le")


def test_decodes_signalrgb_qvariant_json() -> None:
    expected = {
        "brightness": 100,
        "flipped": False,
        "flippedV": True,
        "rotation": 270,
        "scale": {"x": 2.7, "y": 8.071428},
        "x": 110,
        "y": 50,
    }
    assert decode_qvariant_json(_variant(expected)) == expected


def test_transform_maps_signalrgb_names() -> None:
    transform = Transform.from_signalrgb(
        {
            "brightness": 75,
            "flipped": True,
            "flippedV": False,
            "rotation": 450,
            "scale": {"x": 3.5, "y": 8},
            "x": -3,
            "y": 78,
            "hidden": True,
        }
    )
    assert transform.rotation == 90
    assert transform.scale.x == 3.5
    assert transform.flipped is True
    assert transform.hidden is True

