from __future__ import annotations

import json
import re
import sys
from typing import Any, Iterable

from .model import DevicePlacement, LayoutSnapshot, LedComponent, Transform

try:
    import winreg
except ImportError:  # pragma: no cover - Windows-only import
    winreg = None  # type: ignore[assignment]


SIGNALRGB_KEY = r"Software\WhirlwindFX\SignalRgb"
GUID_RE = re.compile(
    r"^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$",
    re.IGNORECASE,
)


def decode_qvariant_json(raw: bytes | bytearray) -> dict[str, Any]:
    """Extract SignalRGB's UTF-16LE JSON payload from a Qt @Variant value."""

    data = bytes(raw)
    start = data.find(b"{\x00")
    end = data.rfind(b"}\x00")
    if start < 0 or end < start:
        raise ValueError("Qt variant does not contain a JSON object")
    return json.loads(data[start : end + 2].decode("utf-16-le"))


def _enum_values(key: Any) -> Iterable[tuple[str, Any, int]]:
    index = 0
    while True:
        try:
            yield winreg.EnumValue(key, index)
        except OSError:
            return
        index += 1


def _enum_subkeys(key: Any) -> Iterable[str]:
    index = 0
    while True:
        try:
            yield winreg.EnumKey(key, index)
        except OSError:
            return
        index += 1


def _friendly_device_name(device_id: str) -> tuple[str, str]:
    lowered = device_id.lower()
    if lowered.startswith("3061:4716:"):
        return "Nollie16v3", "rgb-controller"
    if lowered.startswith("87ad:70db:"):
        return "TL-M10 VISION LCD", "lcd"
    if ":12v header" in lowered:
        return "ASUS 12V Header 1", "rgb-header"
    if lowered.startswith("0b05:19af:"):
        return "ASUS TUF GAMING B850M-PLUS WIFI", "motherboard-rgb"
    if lowered.startswith("046d:c347:") or ":8-2d69411b-" in lowered:
        return "Logitech G715", "keyboard"
    if lowered.startswith("046d:c547:6-"):
        return "Logitech G502 X PLUS", "mouse"
    if lowered.startswith("046d:c547:"):
        return "Logitech receiver endpoint", "receiver"
    return device_id, "unknown"


class SignalRgbLayoutImporter:
    """Read a SignalRGB layout and Nollie component map without changing it."""

    def __init__(self, root: str = SIGNALRGB_KEY) -> None:
        if sys.platform != "win32" or winreg is None:
            raise RuntimeError("SignalRGB registry import is only available on Windows")
        self.root = root

    def _open(self, relative: str = "") -> Any:
        path = self.root if not relative else f"{self.root}\\{relative}"
        return winreg.OpenKey(winreg.HKEY_CURRENT_USER, path, 0, winreg.KEY_READ)

    def _current_layout_name(self) -> str:
        with self._open("layouts") as key:
            return str(winreg.QueryValueEx(key, "currentLayout")[0])

    def _layout_values(self, name: str) -> tuple[dict[str, Transform], int]:
        transforms: dict[str, Transform] = {}
        brightness = 100
        with self._open(f"layouts\\{name}") as key:
            for value_name, value, value_type in _enum_values(key):
                if value_name == "LayoutBrightness":
                    brightness = int(value)
                    continue
                if value_type != winreg.REG_BINARY:
                    continue
                try:
                    transforms[value_name] = Transform.from_signalrgb(
                        decode_qvariant_json(value)
                    )
                except (ValueError, UnicodeDecodeError, json.JSONDecodeError):
                    continue
        return transforms, brightness

    def _find_nollie_controller(self) -> str | None:
        with self._open("devices") as key:
            for name in _enum_subkeys(key):
                if name.lower().startswith("3061:4716:"):
                    return name
        return None

    def _nollie_components(
        self,
        controller_id: str,
        transforms: dict[str, Transform],
    ) -> list[LedComponent]:
        components: list[LedComponent] = []
        with self._open(f"devices\\{controller_id}") as key:
            for value_name, value, value_type in _enum_values(key):
                match = re.fullmatch(r"Channel (\d{2})", value_name)
                if not match or value_type not in (winreg.REG_SZ, winreg.REG_EXPAND_SZ):
                    continue
                try:
                    items = json.loads(value)
                except (TypeError, json.JSONDecodeError):
                    continue
                for item in items:
                    component_id = str(item.get("ComponentId", ""))
                    if not component_id:
                        continue
                    led_count = int(item.get("LedCount", 0))
                    coordinates = item.get("LedCoordinates") or [
                        [index, 0] for index in range(led_count)
                    ]
                    mapping = item.get("LedMapping") or list(range(led_count))
                    components.append(
                        LedComponent(
                            id=component_id,
                            controller_id=controller_id,
                            channel=int(match.group(1)),
                            label=str(item.get("DisplayName") or item.get("ProductName") or component_id),
                            product_name=str(item.get("ProductName") or "Unknown"),
                            brand=str(item.get("Brand") or "Unknown"),
                            kind=str(item.get("Type") or "Unknown"),
                            width=int(item.get("Width") or 1),
                            height=int(item.get("Height") or 1),
                            led_count=led_count,
                            led_coordinates=[[float(x), float(y)] for x, y in coordinates],
                            led_mapping=[int(index) for index in mapping],
                            transform=transforms.get(component_id, Transform()),
                        )
                    )
        return components

    def import_current(self) -> LayoutSnapshot:
        name = self._current_layout_name()
        transforms, brightness = self._layout_values(name)
        controller_id = self._find_nollie_controller()
        components = (
            self._nollie_components(controller_id, transforms)
            if controller_id
            else []
        )
        active_component_ids = {component.id for component in components}

        devices: list[DevicePlacement] = []
        stale_ids: list[str] = []
        for item_id, transform in transforms.items():
            if item_id in active_component_ids:
                continue
            if GUID_RE.fullmatch(item_id):
                stale_ids.append(item_id)
                continue
            friendly_name, kind = _friendly_device_name(item_id)
            devices.append(
                DevicePlacement(
                    id=item_id,
                    name=friendly_name,
                    kind=kind,
                    transform=transform,
                    active=not (kind == "receiver" and "c547" in item_id.lower()),
                )
            )

        return LayoutSnapshot(
            name=name,
            brightness=brightness,
            devices=devices,
            # Component order inside each channel is the physical wire order.
            # Python's sort is stable, so sorting by channel preserves the JSON array order.
            components=sorted(components, key=lambda item: item.channel),
            stale_ids=sorted(stale_ids),
        )
