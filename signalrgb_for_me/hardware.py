from __future__ import annotations

import math
import threading
import time
from collections import deque
from dataclasses import asdict, dataclass
from typing import Any

from PIL import ImageOps

from .devices import (
    AsusAuraMotherboard,
    HydroshiftII,
    HydroshiftProtocol,
    LogitechHidpp,
    Nollie16,
    ThermalrightLcd,
)
from .effects import EffectContext
from .rendering import (
    effect_from_settings,
    find_device,
    prepare_round_lcd_image,
    render_device_zones,
    render_lcd_dashboard,
)
from .scene import render_component, render_nollie_channels
from .state import RuntimeState
from .telemetry import collect_lcd_telemetry


@dataclass(slots=True)
class ProbeResult:
    backend: str
    connected: bool
    count: int
    detail: str

    def to_dict(self) -> dict[str, Any]:
        return asdict(self)


class HardwareController:
    """Owns the direct-device backends and the live spatial render loop."""

    def __init__(self, state: RuntimeState, fps: float = 45.0) -> None:
        self.state = state
        self.fps = fps
        self.logitech_fps = 8.0
        self.nollie: Nollie16 | None = None
        self.asus: AsusAuraMotherboard | None = None
        self.asus_led_count = 2
        self.thermalright: ThermalrightLcd | None = None
        self.hydroshift: HydroshiftII | None = None
        self.logitech: dict[str, LogitechHidpp] = {}
        self.logitech_probe_error: str | None = None
        self.last_error: str | None = None
        self.logitech_rgb_last_error: str | None = None
        self.frames_rendered = 0
        self.measured_fps = 0.0
        self.last_frame_at: float | None = None
        self._frame_timestamps: deque[float] = deque()
        self.tl_keepalive_interval = 0.150
        self.lcd_refresh_interval = 30.0
        # The H2 firmware accepts a complete animation and plays it locally.
        # Build the ring loop up front instead of streaming USB frames continuously.
        self.hydro_animation_interval_ms = 22
        self.hydro_rgb_last_error: str | None = None
        self._hydro_rgb_override = "layout"
        self._hydro_rgb_applied_override: str | None = None
        self._hydro_rgb_layout_signature: tuple[Any, ...] | None = None
        self._hydro_rgb_frame_count = 0
        self._hydro_rgb_frame_interval_ms = 0
        self.lcd_last_refresh: dict[str, float | None] = {
            "thermalright": None,
            "hydroshift": None,
        }
        self.lcd_last_error: dict[str, str | None] = {
            "thermalright": None,
            "hydroshift": None,
        }
        self._thread: threading.Thread | None = None
        self._tl_thread: threading.Thread | None = None
        self._lcd_thread: threading.Thread | None = None
        self._logitech_thread: threading.Thread | None = None
        self._logitech_rgb_thread: threading.Thread | None = None
        self._stop_event = threading.Event()
        self._lock = threading.RLock()

    @property
    def running(self) -> bool:
        return bool(self._thread and self._thread.is_alive())

    @staticmethod
    def _probe_one(name: str, callback: Any) -> ProbeResult:
        try:
            items = callback()
            count = len(items)
            return ProbeResult(name, count > 0, count, "detected" if count else "not found")
        except Exception as exc:
            return ProbeResult(name, False, 0, f"{type(exc).__name__}: {exc}")

    def probe(self) -> dict[str, ProbeResult]:
        results = {
            "nollie": self._probe_one("Nollie16v3", Nollie16.enumerate),
            "asus": self._probe_one("ASUS Aura", AsusAuraMotherboard.enumerate),
            "logitech": self._probe_one("Logitech HID++", LogitechHidpp.enumerate_pairs),
            "thermalright": self._probe_one("TL-M10 VISION", ThermalrightLcd.discover),
            "hydroshift": self._probe_one("HydroShift II", HydroshiftII.discover),
        }
        return results

    def blockers(self) -> list[str]:
        results = self.probe()
        blockers = [result.backend for result in results.values() if not result.connected]
        if results["logitech"].count < 2:
            blockers.append("Logitech G502/G715 pair mapping")
        return blockers

    def _scene(self, at: float | None = None) -> tuple[Any, Any, Any, EffectContext]:
        layout, settings = self.state.snapshot()
        context = EffectContext(
            width=layout.canvas_width,
            height=layout.canvas_height,
            time=time.monotonic() if at is None else at,
        )
        effect = effect_from_settings(settings, layout_brightness=layout.brightness)
        return layout, settings, effect, context

    def render_packets_preview(self, at: float = 0.0) -> dict[str, Any]:
        layout, settings, effect, context = self._scene(at)
        profiles = self.state.lcd_profiles_snapshot()
        controls = self.state.controls_snapshot()
        telemetry = collect_lcd_telemetry(
            pump_rpm=controls.pump_rpm,
            effect_name=settings.name,
            controller_fps=self.fps,
        )
        nollie_channels = render_nollie_channels(layout, effect, context)
        hydro_colors = render_component(
            layout, "hydroshift-ii-led-ring", effect, context
        )
        keyboard = find_device(layout, "G715")
        keyboard_colors = render_device_zones(
            keyboard,
            LogitechHidpp.g715_positions,
            17,
            8,
            effect,
            context,
            device_index=len(layout.components) + layout.devices.index(keyboard),
        )
        mouse = find_device(layout, "G502")
        mouse_colors = render_device_zones(
            mouse,
            LogitechHidpp.g502_x_plus_positions,
            7,
            3,
            effect,
            context,
            device_index=len(layout.components) + layout.devices.index(mouse),
        )
        motherboard = find_device(layout, "TUF GAMING")
        header = find_device(layout, "12V Header")
        asus_colors = [
            effect.color_at(motherboard.transform.x, motherboard.transform.y, context),
            effect.color_at(header.transform.x, header.transform.y, context),
        ]
        hydro_packet = HydroshiftProtocol.rgb_frames([hydro_colors], timestamp_ms=0)
        hydro_image = render_lcd_dashboard(
            480,
            480,
            effect,
            context,
            profile=profiles["hydroshift"],
            telemetry=telemetry,
            circular=True,
        )
        tl_image = render_lcd_dashboard(
            1920,
            462,
            effect,
            context,
            profile=profiles["thermalright"],
            telemetry=telemetry,
        )
        return {
            "nollie": {
                "channels": {str(key): len(value) for key, value in nollie_channels.items()},
                "packets": len(Nollie16.build_frame_packets(nollie_channels)),
            },
            "logitech": {
                "g715_leds": len(keyboard_colors),
                "g715_packets": len(
                    LogitechHidpp.build_per_key_packets(
                        1,
                        dict(zip(LogitechHidpp.g715_zones, keyboard_colors, strict=True)),
                        LogitechHidpp.wired_index,
                    )
                ),
                "g502_leds": len(mouse_colors),
                "g502_packets": len(
                    LogitechHidpp.build_single_zone_packets(
                        1,
                        dict(zip(LogitechHidpp.g502_x_plus_zones, mouse_colors, strict=True)),
                        LogitechHidpp.wireless_index,
                    )
                ),
            },
            "asus": {
                "channel": AsusAuraMotherboard.mainboard_channel,
                "leds": len(asus_colors),
                "packets": len(
                    AsusAuraMotherboard.build_direct_packets(
                        AsusAuraMotherboard.mainboard_channel, asus_colors
                    )
                ),
            },
            "hydroshift": {
                "leds": len(hydro_colors),
                "packet_bytes": len(hydro_packet),
                "lcd_bytes": len(HydroshiftII.encode_image(hydro_image)),
            },
            "thermalright": {
                "lcd_bytes": len(
                    ThermalrightLcd.encode_jpeg(
                        tl_image,
                        ThermalrightLcd.models[0x41],
                        rotation=180,
                    )
                )
            },
        }

    def _open_logitech(self, require_g715: bool = True) -> None:
        pairs = LogitechHidpp.enumerate_pairs()
        for pair in pairs:
            device = LogitechHidpp()
            claimed = False
            try:
                device.open(pair)
                indexes = (
                    (LogitechHidpp.wired_index,)
                    if pair.product_id == LogitechHidpp.g715_product_id
                    else tuple(range(1, 7))
                )
                for index in indexes:
                    device.connection_index = index
                    device.features.clear()
                    # G502 X PLUS receivers commonly drop their first IRoot
                    # probe while waking. Probe FeatureSet with a bounded
                    # flush/retry before deciding that the pairing slot is empty.
                    if not device.feature_index(0x0001, attempts=7):
                        continue
                    features = device.discover_rgb_features()
                    if not any(features.values()):
                        continue
                    product_id = device.transport_product_id()
                    if (
                        not product_id
                        and pair.product_id == LogitechHidpp.g715_product_id
                    ):
                        product_id = pair.product_id
                    name = LogitechHidpp.product_names.get(product_id, "")
                    key = (
                        "g715"
                        if "G715" in name
                        else "g502"
                        if "G502" in name
                        else ""
                    )
                    if (
                        not key
                        and pair.product_id == LogitechHidpp.receiver_product_id
                        and (
                            features.get("per_key_v2")
                            or features.get("rgb_8071")
                            or features.get("rgb_8070")
                        )
                        and "g502" not in self.logitech
                    ):
                        # G502 X PLUS wireless firmware may expose every RGB
                        # feature while its transport-product query returns 0.
                        # The paired C547 slot is still uniquely identifiable
                        # by that RGB-capable HID++ feature set on this machine.
                        key = "g502"
                    if not key or key in self.logitech:
                        continue
                    device.initialize_direct_mode()
                    self.logitech[key] = device
                    claimed = True
                    break
            except Exception as exc:
                self.logitech_probe_error = f"{type(exc).__name__}: {exc}"
            if not claimed:
                device.close()
        if "g715" not in self.logitech and require_g715:
            raise RuntimeError("Logitech G715 mapping failed")
        if "g502" in self.logitech:
            self.logitech_probe_error = None

    def open_all(self) -> None:
        with self._lock:
            if self.running:
                return
            try:
                self.nollie = Nollie16()
                self.nollie.open()
                self.asus = AsusAuraMotherboard()
                self.asus.open()
                _, config = self.asus.initialize_from_device()
                self.asus_led_count = max(1, config.mainboard_leds)
                self.thermalright = ThermalrightLcd()
                self.thermalright.open()
                self.hydroshift = HydroshiftII()
                self.hydroshift.open()
                self._open_logitech()
                self.apply_control_settings()
            except Exception:
                self.close_all()
                raise

    @staticmethod
    def _hydroshift_layout_signature(layout: Any, settings: Any) -> tuple[Any, ...]:
        ring = next(
            item for item in layout.components if item.id == "hydroshift-ii-led-ring"
        )
        transform = ring.transform
        return (
            settings.name,
            settings.color1,
            settings.color2,
            settings.background,
            settings.speed,
            settings.brightness,
            layout.brightness,
            transform.x,
            transform.y,
            transform.scale.x,
            transform.scale.y,
            transform.rotation,
            transform.brightness,
            transform.hidden,
            transform.flipped,
            transform.flipped_v,
            tuple(ring.led_mapping),
        )

    def _hydroshift_animation_timing(self, settings: Any) -> tuple[int, int]:
        if settings.name in {"solid", "photo-map"}:
            return 1, 20

        interval_ms = self.hydro_animation_interval_ms
        period: float | None = None
        spatial_speed = max(0.01, settings.speed / 12)
        if settings.name == "helix-3d":
            period = math.tau / (spatial_speed * 7)
        elif settings.name == "vortex-3d":
            period = math.tau / (spatial_speed * 4)
        elif settings.name == "wave-3d":
            period = math.tau / (spatial_speed * 6)
        elif settings.name == "radial-3d":
            period = math.tau / (spatial_speed * 7)
        elif settings.name == "rainbow":
            period = 1 / max(0.01, settings.speed / 50)

        if period is None:
            return 60, interval_ms
        frame_count = max(24, min(120, round(period * 1000 / interval_ms)))
        interval_ms = max(20, min(255, round(period * 1000 / frame_count)))
        return frame_count, interval_ms

    def _hydroshift_layout_frames(
        self,
        layout: Any,
        settings: Any,
        effect: Any,
        *,
        start_time: float,
    ) -> tuple[list[list[tuple[int, int, int]]], int]:
        frame_count, interval_ms = self._hydroshift_animation_timing(settings)
        frames = [
            render_component(
                layout,
                "hydroshift-ii-led-ring",
                effect,
                EffectContext(
                    width=layout.canvas_width,
                    height=layout.canvas_height,
                    time=start_time + frame_index * interval_ms / 1000,
                ),
            )
            for frame_index in range(frame_count)
        ]
        return frames, interval_ms

    def set_hydroshift_ring_effect(self, mode: str) -> dict[str, Any]:
        if mode not in {"layout", "rainbow"}:
            raise ValueError("HydroShift ring effect must be layout or rainbow")
        if not self.running or self.hydroshift is None:
            raise RuntimeError("HydroShift direct control is not live")
        self.state.update_controls({"hydro_ring_mode": mode})
        with self._lock:
            self._hydro_rgb_override = mode
            self._hydro_rgb_applied_override = None
            self._hydro_rgb_layout_signature = None
        return {
            "mode": mode,
            "connected": True,
            "playback": "device-preloaded",
            "persisted": True,
        }

    def _render_live_once(self, *, include_logitech: bool = True) -> None:
        layout, settings, effect, context = self._scene()
        if self.nollie:
            self.nollie.set_frame(render_nollie_channels(layout, effect, context))
        if self.hydroshift:
            if self._hydro_rgb_override == "rainbow":
                if self._hydro_rgb_applied_override != "rainbow-device":
                    try:
                        self.hydroshift.set_rainbow()
                        self._hydro_rgb_applied_override = "rainbow-device"
                        self._hydro_rgb_frame_count = 64
                        self._hydro_rgb_frame_interval_ms = 22
                        self.hydro_rgb_last_error = None
                    except Exception as exc:
                        self.hydro_rgb_last_error = f"{type(exc).__name__}: {exc}"
                        raise
            else:
                signature = self._hydroshift_layout_signature(layout, settings)
                if signature != self._hydro_rgb_layout_signature:
                    frames, interval_ms = self._hydroshift_layout_frames(
                        layout,
                        settings,
                        effect,
                        start_time=context.time,
                    )
                    self.hydroshift.send_rgb_frames(
                        frames,
                        interval_ms=interval_ms,
                    )
                    self._hydro_rgb_layout_signature = signature
                    self._hydro_rgb_applied_override = "layout-device"
                    self._hydro_rgb_frame_count = len(frames)
                    self._hydro_rgb_frame_interval_ms = interval_ms
                    self.hydro_rgb_last_error = None
        if self.asus:
            motherboard = find_device(layout, "TUF GAMING")
            header = find_device(layout, "12V Header")
            colors = [
                effect.color_at(motherboard.transform.x, motherboard.transform.y, context),
                effect.color_at(header.transform.x, header.transform.y, context),
            ]
            colors.extend([colors[0]] * max(0, self.asus_led_count - len(colors)))
            self.asus.set_frame({AsusAuraMotherboard.mainboard_channel: colors})
        if include_logitech:
            self._render_logitech_once()

    def _render_logitech_once(self) -> None:
        layout, _, effect, context = self._scene()
        if "g715" in self.logitech:
            device = find_device(layout, "G715")
            colors = render_device_zones(
                device,
                LogitechHidpp.g715_positions,
                17,
                8,
                effect,
                context,
                device_index=len(layout.components) + layout.devices.index(device),
            )
            self.logitech["g715"].set_frame(
                dict(zip(LogitechHidpp.g715_zones, colors, strict=True))
            )
        if "g502" in self.logitech:
            device = find_device(layout, "G502")
            colors = render_device_zones(
                device,
                LogitechHidpp.g502_x_plus_positions,
                7,
                3,
                effect,
                context,
                device_index=len(layout.components) + layout.devices.index(device),
            )
            self.logitech["g502"].set_frame(
                dict(zip(LogitechHidpp.g502_x_plus_zones, colors, strict=True))
            )
    def lcd_status(self) -> dict[str, dict[str, Any]]:
        thermal_model = self.thermalright.model if self.thermalright else None
        controls = self.state.controls_snapshot()
        profiles = self.state.lcd_profiles_snapshot()
        return {
            "thermalright": {
                "connected": self.thermalright is not None,
                "model": thermal_model.name if thermal_model else "TL-M10 VISION",
                "resolution": (
                    [thermal_model.width, thermal_model.height]
                    if thermal_model
                    else [1920, 462]
                ),
                "last_refresh": self.lcd_last_refresh["thermalright"],
                "last_error": self.lcd_last_error["thermalright"],
                "last_frame_bytes": (
                    self.thermalright.last_frame_bytes if self.thermalright else 0
                ),
                "frames_sent": (
                    self.thermalright.frames_sent if self.thermalright else 0
                ),
                "keepalive_interval_ms": int(self.tl_keepalive_interval * 1000),
                "rotation": controls.thermalright_rotation,
                "source": (
                    "custom"
                    if self.state.lcd_image_path("thermalright").exists()
                    else "generated"
                ),
                "profile": asdict(profiles["thermalright"]),
                "auto_refresh_seconds": int(self.lcd_refresh_interval),
            },
            "hydroshift": {
                "connected": self.hydroshift is not None,
                "model": "HydroShift II LCD-C 360N",
                "resolution": [480, 480],
                "last_refresh": self.lcd_last_refresh["hydroshift"],
                "last_error": self.lcd_last_error["hydroshift"],
                "brightness": controls.hydro_lcd_brightness,
                "rotation": controls.hydro_rotation,
                "source": (
                    "custom"
                    if self.state.lcd_image_path("hydroshift").exists()
                    else "generated"
                ),
                "profile": asdict(profiles["hydroshift"]),
                "auto_refresh_seconds": int(self.lcd_refresh_interval),
            },
        }

    def control_status(self) -> dict[str, Any]:
        settings = self.state.controls_snapshot()
        return {
            **asdict(settings),
            "hydroshift_connected": self.hydroshift is not None,
            "applied": self.running and self.hydroshift is not None,
            "hydro_ring_playback": "device-preloaded",
            "hydro_ring_frames": self._hydro_rgb_frame_count,
            "hydro_ring_interval_ms": self._hydro_rgb_frame_interval_ms,
        }

    def apply_control_settings(self, changes: dict[str, Any] | None = None) -> dict[str, Any]:
        settings = (
            self.state.update_controls(changes)
            if changes is not None
            else self.state.controls_snapshot()
        )
        with self._lock:
            if self.hydroshift:
                keys = set(changes or {
                    "pump_rpm": settings.pump_rpm,
                    "hydro_lcd_brightness": settings.hydro_lcd_brightness,
                    "hydro_rotation": settings.hydro_rotation,
                    "hydro_ring_mode": settings.hydro_ring_mode,
                })
                if "pump_rpm" in keys:
                    self.hydroshift.set_pump_speed(settings.pump_rpm)
                if "hydro_lcd_brightness" in keys:
                    self.hydroshift.set_lcd_brightness(
                        settings.hydro_lcd_brightness
                    )
                if "hydro_rotation" in keys:
                    self.hydroshift.set_rotation(settings.hydro_rotation)
                if "hydro_ring_mode" in keys:
                    self._hydro_rgb_override = settings.hydro_ring_mode
                    self._hydro_rgb_applied_override = None
                    self._hydro_rgb_layout_signature = None
                if "thermalright_rotation" in keys:
                    self.refresh_lcd_samples("thermalright")
        return self.control_status()

    def refresh_lcd_samples(self, target: str = "all") -> dict[str, dict[str, Any]]:
        if target not in {"all", "thermalright", "hydroshift"}:
            raise ValueError(f"unknown LCD target: {target}")
        _, settings, effect, context = self._scene()
        controls = self.state.controls_snapshot()
        profiles = self.state.lcd_profiles_snapshot()
        telemetry = collect_lcd_telemetry(
            pump_rpm=controls.pump_rpm,
            effect_name=settings.name,
            controller_fps=self.fps,
        )
        with self._lock:
            if target in {"all", "hydroshift"}:
                if not self.hydroshift:
                    raise RuntimeError("HydroShift II LCD is not connected")
                try:
                    hydro_image = self.state.load_lcd_image("hydroshift")
                    if hydro_image is None:
                        hydro_image = render_lcd_dashboard(
                            480,
                            480,
                            effect,
                            context,
                            profile=profiles["hydroshift"],
                            telemetry=telemetry,
                            circular=True,
                        )
                    else:
                        hydro_image = prepare_round_lcd_image(hydro_image, 480)
                    self.hydroshift.send_image(
                        hydro_image
                    )
                except Exception as exc:
                    self.lcd_last_error["hydroshift"] = (
                        f"{type(exc).__name__}: {exc}"
                    )
                    raise
                self.lcd_last_refresh["hydroshift"] = time.time()
                self.lcd_last_error["hydroshift"] = None
            if target in {"all", "thermalright"}:
                if not self.thermalright or not self.thermalright.model:
                    raise RuntimeError("TL-M10 VISION LCD is not connected")
                model = self.thermalright.model
                try:
                    thermal_image = self.state.load_lcd_image("thermalright")
                    if thermal_image is None:
                        thermal_image = render_lcd_dashboard(
                            model.width,
                            model.height,
                            effect,
                            context,
                            profile=profiles["thermalright"],
                            telemetry=telemetry,
                        )
                    self.thermalright.send_image(
                        thermal_image,
                        rotation=controls.thermalright_rotation,
                    )
                except Exception as exc:
                    self.lcd_last_error["thermalright"] = (
                        f"{type(exc).__name__}: {exc}"
                    )
                    raise
                self.lcd_last_refresh["thermalright"] = time.time()
                self.lcd_last_error["thermalright"] = None
        return self.lcd_status()

    def lcd_preview_image(self, target: str):
        if target not in {"thermalright", "hydroshift"}:
            raise ValueError(f"unknown LCD target: {target}")
        _, settings, effect, context = self._scene()
        controls = self.state.controls_snapshot()
        profiles = self.state.lcd_profiles_snapshot()
        telemetry = collect_lcd_telemetry(
            pump_rpm=controls.pump_rpm,
            effect_name=settings.name,
            controller_fps=self.fps,
        )
        if target == "hydroshift":
            custom = self.state.load_lcd_image(target)
            if custom is not None:
                return prepare_round_lcd_image(custom, 480)
            return render_lcd_dashboard(
                480,
                480,
                effect,
                context,
                profile=profiles[target],
                telemetry=telemetry,
                circular=True,
            )
        model = self.thermalright.model if self.thermalright else None
        width = model.width if model else 1920
        height = model.height if model else 462
        custom = self.state.load_lcd_image(target)
        if custom is not None:
            return ImageOps.fit(custom, (width, height))
        return render_lcd_dashboard(
            width,
            height,
            effect,
            context,
            profile=profiles[target],
            telemetry=telemetry,
        )

    def _run_tl_keepalive(self) -> None:
        """Keep the volatile TL-M10 frame alive without slowing RGB output."""
        deadline = time.monotonic()
        failures = 0
        while not self._stop_event.is_set():
            deadline += self.tl_keepalive_interval
            try:
                if self.thermalright:
                    self.thermalright.resend_last()
                failures = 0
                self.lcd_last_error["thermalright"] = None
            except Exception as exc:
                failures += 1
                error = f"{type(exc).__name__}: {exc}"
                self.lcd_last_error["thermalright"] = error
                self.last_error = f"TL-M10 keepalive failed: {error}"
                if failures >= 3:
                    self._stop_event.set()
                    break
            self._stop_event.wait(max(0.0, deadline - time.monotonic()))

    def _run_lcd_refresh(self) -> None:
        """Refresh generated telemetry dashboards without touching custom images."""

        while not self._stop_event.wait(self.lcd_refresh_interval):
            targets = [
                target
                for target in ("thermalright", "hydroshift")
                if not self.state.lcd_image_path(target).exists()
            ]
            try:
                if len(targets) == 2:
                    self.refresh_lcd_samples()
                elif targets:
                    self.refresh_lcd_samples(targets[0])
            except Exception:
                # refresh_lcd_samples already records a per-display error.
                continue

    def _run_logitech_probe(self) -> None:
        """Attach a sleeping G502 as soon as its receiver starts responding."""

        while not self._stop_event.is_set() and "g502" not in self.logitech:
            try:
                with self._lock:
                    self._open_logitech(require_g715=False)
            except Exception as exc:
                self.logitech_probe_error = f"{type(exc).__name__}: {exc}"
            if "g502" in self.logitech:
                break
            self._stop_event.wait(5.0)

    def _run_logitech_rgb(self) -> None:
        """Update Logitech LEDs without letting their HID writes stall the case."""

        delay = 1 / max(1.0, self.logitech_fps)
        while not self._stop_event.is_set():
            started = time.monotonic()
            try:
                if self.logitech:
                    self._render_logitech_once()
                self.logitech_rgb_last_error = None
            except Exception as exc:
                self.logitech_rgb_last_error = f"{type(exc).__name__}: {exc}"
            self._stop_event.wait(
                max(0.0, delay - (time.monotonic() - started))
            )

    def _run(self) -> None:
        delay = 1 / max(1.0, self.fps)
        failures = 0
        try:
            while not self._stop_event.is_set():
                started = time.monotonic()
                try:
                    self._render_live_once(include_logitech=False)
                    failures = 0
                    self.last_error = None
                    self.frames_rendered += 1
                    self.last_frame_at = time.monotonic()
                    self._frame_timestamps.append(self.last_frame_at)
                    cutoff = self.last_frame_at - 2.0
                    while (
                        self._frame_timestamps
                        and self._frame_timestamps[0] < cutoff
                    ):
                        self._frame_timestamps.popleft()
                    if len(self._frame_timestamps) > 1:
                        elapsed = (
                            self._frame_timestamps[-1] - self._frame_timestamps[0]
                        )
                        self.measured_fps = (
                            (len(self._frame_timestamps) - 1) / elapsed
                            if elapsed > 0
                            else 0.0
                        )
                except Exception as exc:
                    failures += 1
                    self.last_error = f"{type(exc).__name__}: {exc}"
                    if failures >= 3:
                        break
                self._stop_event.wait(
                    max(0.0, delay - (time.monotonic() - started))
                )
        finally:
            self.state.live = False
            self._stop_event.set()
            if self._tl_thread and self._tl_thread is not threading.current_thread():
                self._tl_thread.join(timeout=3)
            if self._lcd_thread and self._lcd_thread is not threading.current_thread():
                self._lcd_thread.join(timeout=3)
            if (
                self._logitech_thread
                and self._logitech_thread is not threading.current_thread()
            ):
                self._logitech_thread.join(timeout=10)
            if (
                self._logitech_rgb_thread
                and self._logitech_rgb_thread is not threading.current_thread()
            ):
                self._logitech_rgb_thread.join(timeout=3)
            self.close_all()

    def start(self) -> None:
        with self._lock:
            self.open_all()
            self.last_error = None
            self.frames_rendered = 0
            self.measured_fps = 0.0
            self.last_frame_at = None
            self._frame_timestamps.clear()
            self.logitech_rgb_last_error = None
            self._stop_event.clear()
            self.refresh_lcd_samples()
            self.state.live = True
            self._tl_thread = threading.Thread(
                target=self._run_tl_keepalive,
                name="signalrgb-for-me-tl-m10-keepalive",
                daemon=True,
            )
            self._tl_thread.start()
            self._lcd_thread = threading.Thread(
                target=self._run_lcd_refresh,
                name="signalrgb-for-me-lcd-refresh",
                daemon=True,
            )
            self._lcd_thread.start()
            if "g502" not in self.logitech:
                self._logitech_thread = threading.Thread(
                    target=self._run_logitech_probe,
                    name="signalrgb-for-me-logitech-probe",
                    daemon=True,
                )
                self._logitech_thread.start()
            self._logitech_rgb_thread = threading.Thread(
                target=self._run_logitech_rgb,
                name="signalrgb-for-me-logitech-rgb",
                daemon=True,
            )
            self._logitech_rgb_thread.start()
            self._thread = threading.Thread(
                target=self._run,
                name="signalrgb-for-me-render",
                daemon=True,
            )
            self._thread.start()

    def stop(self) -> None:
        self._stop_event.set()
        if self._tl_thread and self._tl_thread is not threading.current_thread():
            self._tl_thread.join(timeout=3)
        if self._lcd_thread and self._lcd_thread is not threading.current_thread():
            self._lcd_thread.join(timeout=3)
        if (
            self._logitech_thread
            and self._logitech_thread is not threading.current_thread()
        ):
            self._logitech_thread.join(timeout=10)
        if (
            self._logitech_rgb_thread
            and self._logitech_rgb_thread is not threading.current_thread()
        ):
            self._logitech_rgb_thread.join(timeout=3)
        if self._thread and self._thread is not threading.current_thread():
            self._thread.join(timeout=3)
        self.close_all()
        self.state.live = False

    def close_all(self) -> None:
        with self._lock:
            for device in self.logitech.values():
                device.close()
            self.logitech.clear()
            self._logitech_thread = None
            self._logitech_rgb_thread = None
            self._lcd_thread = None
            for device in (self.hydroshift, self.thermalright, self.asus, self.nollie):
                if device is not None:
                    try:
                        device.close()
                    except Exception:
                        pass
            self.hydroshift = None
            self._hydro_rgb_applied_override = None
            self._hydro_rgb_layout_signature = None
            self._hydro_rgb_frame_count = 0
            self._hydro_rgb_frame_interval_ms = 0
            self.thermalright = None
            self.asus = None
            self.nollie = None
