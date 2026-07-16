from __future__ import annotations

from dataclasses import asdict, dataclass, field
from datetime import datetime, timezone
from typing import Any


@dataclass(slots=True)
class Scale:
    x: float = 1.0
    y: float = 1.0

    @classmethod
    def from_dict(cls, value: dict[str, Any] | None) -> "Scale":
        value = value or {}
        return cls(x=float(value.get("x", 1)), y=float(value.get("y", 1)))


@dataclass(slots=True)
class Transform:
    x: float = 0.0
    y: float = 0.0
    scale: Scale = field(default_factory=Scale)
    rotation: int = 0
    flipped: bool = False
    flipped_v: bool = False
    brightness: int = 100
    hidden: bool = False

    @classmethod
    def from_signalrgb(cls, value: dict[str, Any] | None) -> "Transform":
        value = value or {}
        raw_scale = value.get("scale") or {}
        return cls(
            x=float(value.get("x", 0)),
            y=float(value.get("y", 0)),
            scale=Scale(
                x=float(raw_scale.get("x", 1)),
                y=float(raw_scale.get("y", 1)),
            ),
            rotation=int(value.get("rotation", 0)) % 360,
            flipped=bool(value.get("flipped", False)),
            flipped_v=bool(value.get("flippedV", False)),
            brightness=int(value.get("brightness", 100)),
            hidden=bool(value.get("hidden", False)),
        )

    @classmethod
    def from_dict(cls, value: dict[str, Any] | None) -> "Transform":
        value = value or {}
        return cls(
            x=float(value.get("x", 0)),
            y=float(value.get("y", 0)),
            scale=Scale.from_dict(value.get("scale")),
            rotation=int(value.get("rotation", 0)) % 360,
            flipped=bool(value.get("flipped", False)),
            flipped_v=bool(value.get("flipped_v", False)),
            brightness=int(value.get("brightness", 100)),
            hidden=bool(value.get("hidden", False)),
        )


@dataclass(slots=True)
class LedComponent:
    id: str
    controller_id: str
    channel: int
    label: str
    product_name: str
    brand: str
    kind: str
    width: int
    height: int
    led_count: int
    led_coordinates: list[list[float]]
    led_mapping: list[int]
    transform: Transform

    @classmethod
    def from_dict(cls, value: dict[str, Any]) -> "LedComponent":
        return cls(
            id=str(value["id"]),
            controller_id=str(value["controller_id"]),
            channel=int(value["channel"]),
            label=str(value["label"]),
            product_name=str(value["product_name"]),
            brand=str(value["brand"]),
            kind=str(value["kind"]),
            width=int(value["width"]),
            height=int(value["height"]),
            led_count=int(value["led_count"]),
            led_coordinates=[[float(x), float(y)] for x, y in value["led_coordinates"]],
            led_mapping=[int(index) for index in value["led_mapping"]],
            transform=Transform.from_dict(value.get("transform")),
        )


@dataclass(slots=True)
class DevicePlacement:
    id: str
    name: str
    kind: str
    transform: Transform
    active: bool = True

    @classmethod
    def from_dict(cls, value: dict[str, Any]) -> "DevicePlacement":
        return cls(
            id=str(value["id"]),
            name=str(value["name"]),
            kind=str(value["kind"]),
            transform=Transform.from_dict(value.get("transform")),
            active=bool(value.get("active", True)),
        )


@dataclass(slots=True)
class LayoutSnapshot:
    name: str
    brightness: int
    canvas_width: int = 320
    canvas_height: int = 200
    devices: list[DevicePlacement] = field(default_factory=list)
    components: list[LedComponent] = field(default_factory=list)
    stale_ids: list[str] = field(default_factory=list)
    imported_at: str = field(
        default_factory=lambda: datetime.now(timezone.utc).isoformat()
    )

    @property
    def led_count(self) -> int:
        return sum(component.led_count for component in self.components)

    def to_dict(self) -> dict[str, Any]:
        result = asdict(self)
        result["led_count"] = self.led_count
        return result

    @classmethod
    def from_dict(cls, value: dict[str, Any]) -> "LayoutSnapshot":
        return cls(
            name=str(value["name"]),
            brightness=int(value.get("brightness", 100)),
            canvas_width=int(value.get("canvas_width", 320)),
            canvas_height=int(value.get("canvas_height", 200)),
            devices=[DevicePlacement.from_dict(item) for item in value.get("devices", [])],
            components=[LedComponent.from_dict(item) for item in value.get("components", [])],
            stale_ids=[str(item) for item in value.get("stale_ids", [])],
            imported_at=str(value.get("imported_at", "")),
        )
