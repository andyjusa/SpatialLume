from __future__ import annotations

import json
import subprocess
import time
from copy import deepcopy
from dataclasses import asdict, dataclass, fields
from pathlib import Path
from threading import RLock
from typing import Any, Protocol
from uuid import uuid4

from PIL import Image

from .model import LayoutSnapshot, Transform


class LayoutImporter(Protocol):
    def import_current(self) -> LayoutSnapshot: ...


@dataclass(slots=True)
class EffectSettings:
    name: str = "neon-storm"
    color1: str = "#F000FF"
    color2: str = "#00FFFF"
    background: str = "#001723"
    speed: float = 6.0
    brightness: int = 100


@dataclass(slots=True)
class ControlSettings:
    """Persistent settings for the devices owned by the Python runtime."""

    pump_rpm: int = 2025
    hydro_lcd_brightness: int = 255
    hydro_rotation: int = 0
    hydro_ring_mode: str = "rainbow"
    thermalright_rotation: int = 180


LCD_STYLES = {
    "telemetry",
    "minimal",
    "orbit",
    "ambient",
    "gauge",
    "terminal",
    "split",
    "waveform",
}
LCD_INFO_FIELDS = {
    "clock",
    "date",
    "pump_rpm",
    "effect",
    "cpu_load",
    "memory",
    "gpu_temp",
    "gpu_load",
    "gpu_vram",
    "controller_fps",
}


@dataclass(slots=True)
class LcdProfileSettings:
    """One generated LCD dashboard profile, persisted per physical screen."""

    style: str = "telemetry"
    primary_info: str = "cpu_load"
    secondary_info: str = "gpu_temp"
    tertiary_info: str = "pump_rpm"
    accent: str = "#00E8FF"
    follow_effect: bool = True


def default_lcd_profiles() -> dict[str, LcdProfileSettings]:
    return {
        "thermalright": LcdProfileSettings(),
        "hydroshift": LcdProfileSettings(
            style="orbit",
            primary_info="pump_rpm",
            secondary_info="gpu_temp",
            tertiary_info="clock",
            accent="#FF36D1",
        ),
    }


class RuntimeState:
    """Thread-safe standalone state loaded only from this project's data files."""

    def __init__(
        self,
        importer: LayoutImporter | None = None,
        data_dir: Path | None = None,
    ) -> None:
        self._lock = RLock()
        self.importer = importer
        self.data_dir = data_dir or Path.cwd() / "data"
        self.layout_path = self.data_dir / "layout.json"
        self.effect_path = self.data_dir / "effect.json"
        self.control_path = self.data_dir / "hardware.json"
        self.lcd_profile_path = self.data_dir / "lcd-profiles.json"
        self.lcd_dir = self.data_dir / "lcd"
        if self.layout_path.exists():
            self.layout = LayoutSnapshot.from_dict(
                json.loads(self.layout_path.read_text(encoding="utf-8"))
            )
        elif self.importer is not None:
            self.layout = self.importer.import_current()
            self.save_layout()
        else:
            raise RuntimeError(
                "data/layout.json is missing; run the one-time SignalRGB migration first"
            )
        self.effect = self._load_effect()
        self.controls = self._load_controls()
        self.lcd_profiles = self._load_lcd_profiles()
        self.live = False

    def _load_effect(self) -> EffectSettings:
        if not self.effect_path.exists():
            return EffectSettings()
        try:
            raw = json.loads(self.effect_path.read_text(encoding="utf-8"))
            allowed = {field.name for field in fields(EffectSettings)}
            return EffectSettings(
                **{key: value for key, value in raw.items() if key in allowed}
            )
        except (OSError, TypeError, ValueError, json.JSONDecodeError):
            return EffectSettings()

    def _load_controls(self) -> ControlSettings:
        if not self.control_path.exists():
            return ControlSettings()
        try:
            raw = json.loads(self.control_path.read_text(encoding="utf-8"))
            allowed = {field.name for field in fields(ControlSettings)}
            settings = ControlSettings(
                **{key: value for key, value in raw.items() if key in allowed}
            )
            return self._normalize_controls(settings)
        except (OSError, TypeError, ValueError, json.JSONDecodeError):
            return ControlSettings()

    def _load_lcd_profiles(self) -> dict[str, LcdProfileSettings]:
        defaults = default_lcd_profiles()
        if not self.lcd_profile_path.exists():
            return defaults
        try:
            raw = json.loads(self.lcd_profile_path.read_text(encoding="utf-8"))
            allowed = {field.name for field in fields(LcdProfileSettings)}
            for target in defaults:
                payload = raw.get(target, {})
                if isinstance(payload, dict):
                    defaults[target] = self._normalize_lcd_profile(
                        LcdProfileSettings(
                            **{
                                key: value
                                for key, value in payload.items()
                                if key in allowed
                            }
                        )
                    )
            return defaults
        except (OSError, TypeError, ValueError, json.JSONDecodeError):
            return defaults

    @staticmethod
    def _normalize_lcd_profile(settings: LcdProfileSettings) -> LcdProfileSettings:
        if settings.style not in LCD_STYLES:
            settings.style = "telemetry"
        for key in ("primary_info", "secondary_info", "tertiary_info"):
            if getattr(settings, key) not in LCD_INFO_FIELDS:
                setattr(settings, key, "clock")
        accent = str(settings.accent).upper()
        if len(accent) != 7 or not accent.startswith("#"):
            accent = "#00E8FF"
        else:
            try:
                int(accent[1:], 16)
            except ValueError:
                accent = "#00E8FF"
        settings.accent = accent
        settings.follow_effect = bool(settings.follow_effect)
        return settings

    @staticmethod
    def _normalize_controls(settings: ControlSettings) -> ControlSettings:
        settings.pump_rpm = max(1600, min(2450, int(settings.pump_rpm)))
        settings.hydro_lcd_brightness = max(
            0, min(255, int(settings.hydro_lcd_brightness))
        )
        settings.hydro_rotation = int(settings.hydro_rotation) % 4
        if settings.hydro_ring_mode not in {"layout", "rainbow"}:
            settings.hydro_ring_mode = "rainbow"
        rotation = int(settings.thermalright_rotation) % 360
        settings.thermalright_rotation = min(
            (0, 90, 180, 270), key=lambda item: abs(item - rotation)
        )
        return settings

    def _save_json(self, path: Path, payload: dict[str, Any]) -> None:
        path.parent.mkdir(parents=True, exist_ok=True)
        temporary = path.with_name(f".{path.name}.{uuid4().hex}.tmp")
        try:
            temporary.write_text(
                json.dumps(payload, ensure_ascii=False, indent=2) + "\n",
                encoding="utf-8",
            )
            self._replace_with_retry(temporary, path)
        finally:
            temporary.unlink(missing_ok=True)

    @staticmethod
    def _replace_with_retry(temporary: Path, target: Path) -> None:
        """Tolerate short-lived OneDrive locks while keeping atomic saves."""

        for attempt in range(6):
            try:
                temporary.replace(target)
                return
            except PermissionError:
                if attempt == 5:
                    raise
                time.sleep(0.05 * (attempt + 1))

    def save_layout(self) -> None:
        with self._lock:
            self._save_json(self.layout_path, self.layout.to_dict())

    def update_transform(self, item_id: str, changes: dict[str, Any]) -> Transform:
        with self._lock:
            items = [*self.layout.devices, *self.layout.components]
            target = next((item for item in items if item.id == item_id), None)
            if target is None:
                raise KeyError(item_id)
            transform = target.transform
            for key in ("x", "y", "rotation", "brightness", "hidden", "flipped", "flipped_v"):
                if key in changes and changes[key] is not None:
                    setattr(transform, key, changes[key])
            if "scale_x" in changes and changes["scale_x"] is not None:
                transform.scale.x = float(changes["scale_x"])
            if "scale_y" in changes and changes["scale_y"] is not None:
                transform.scale.y = float(changes["scale_y"])
            transform.rotation = int(transform.rotation) % 360
            transform.brightness = max(0, min(100, int(transform.brightness)))
            self.save_layout()
            return transform

    def update_effect(self, changes: dict[str, Any]) -> EffectSettings:
        with self._lock:
            allowed = {field.name for field in fields(EffectSettings)}
            for key, value in changes.items():
                if key in allowed and value is not None:
                    setattr(self.effect, key, value)
            self.effect.speed = max(0.0, min(20.0, float(self.effect.speed)))
            self.effect.brightness = max(0, min(100, int(self.effect.brightness)))
            self._save_json(self.effect_path, asdict(self.effect))
            return self.effect

    def update_controls(self, changes: dict[str, Any]) -> ControlSettings:
        with self._lock:
            allowed = {field.name for field in fields(ControlSettings)}
            for key, value in changes.items():
                if key in allowed and value is not None:
                    setattr(self.controls, key, value)
            self.controls = self._normalize_controls(self.controls)
            self._save_json(self.control_path, asdict(self.controls))
            return deepcopy(self.controls)

    def controls_snapshot(self) -> ControlSettings:
        with self._lock:
            return deepcopy(self.controls)

    def lcd_profiles_snapshot(self) -> dict[str, LcdProfileSettings]:
        with self._lock:
            return deepcopy(self.lcd_profiles)

    def update_lcd_profile(
        self,
        target: str,
        changes: dict[str, Any],
    ) -> LcdProfileSettings:
        if target not in {"thermalright", "hydroshift"}:
            raise ValueError(f"unknown LCD target: {target}")
        with self._lock:
            profile = self.lcd_profiles[target]
            allowed = {field.name for field in fields(LcdProfileSettings)}
            for key, value in changes.items():
                if key in allowed and value is not None:
                    setattr(profile, key, value)
            self.lcd_profiles[target] = self._normalize_lcd_profile(profile)
            self._save_json(
                self.lcd_profile_path,
                {
                    name: asdict(settings)
                    for name, settings in self.lcd_profiles.items()
                },
            )
            self.clear_lcd_image(target)
            return deepcopy(self.lcd_profiles[target])

    def lcd_image_path(self, target: str) -> Path:
        if target not in {"thermalright", "hydroshift"}:
            raise ValueError(f"unknown LCD target: {target}")
        return self.lcd_dir / f"{target}.png"

    def save_lcd_image(self, target: str, image: Image.Image) -> Path:
        with self._lock:
            path = self.lcd_image_path(target)
            path.parent.mkdir(parents=True, exist_ok=True)
            temporary = path.with_name(f".{path.name}.{uuid4().hex}.tmp")
            try:
                image.convert("RGB").save(temporary, format="PNG", optimize=True)
                self._replace_with_retry(temporary, path)
            finally:
                temporary.unlink(missing_ok=True)
            return path

    def clear_lcd_image(self, target: str) -> bool:
        with self._lock:
            path = self.lcd_image_path(target)
            if not path.exists():
                return False
            path.unlink()
            return True

    def load_lcd_image(self, target: str) -> Image.Image | None:
        path = self.lcd_image_path(target)
        if not path.exists():
            return None
        try:
            with Image.open(path) as image:
                return image.convert("RGB")
        except (OSError, ValueError):
            return None

    def snapshot(self) -> tuple[LayoutSnapshot, EffectSettings]:
        with self._lock:
            return deepcopy(self.layout), deepcopy(self.effect)

    def reimport(self) -> LayoutSnapshot:
        with self._lock:
            if self.importer is None:
                raise RuntimeError("SignalRGB migration is disabled in standalone mode")
            self.layout = self.importer.import_current()
            self.save_layout()
            return self.layout

    @staticmethod
    def controller_processes() -> list[str]:
        try:
            result = subprocess.run(
                ["tasklist.exe", "/fo", "csv", "/nh"],
                check=False,
                capture_output=True,
                text=True,
                encoding="utf-8",
                errors="replace",
                timeout=3,
                creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0),
            )
        except (OSError, subprocess.TimeoutExpired):
            return []
        names = {line.split('","', 1)[0].strip('"').lower() for line in result.stdout.splitlines()}
        known = {
            "signalrgb.exe": "SignalRGB",
            "signalrgblauncher.exe": "SignalRGB Launcher",
            "signalrgbservice.exe": "SignalRGB Service",
            "l-connect 3.exe": "L-Connect 3",
            "l-connect.exe": "L-Connect 3",
            "trcc.exe": "Thermalright LCD",
        }
        return [label for process, label in known.items() if process in names]
