from __future__ import annotations

import io
from dataclasses import asdict
from typing import Any

from fastapi import FastAPI, HTTPException, Request, Response
from fastapi.middleware.cors import CORSMiddleware
from pydantic import BaseModel, Field
from PIL import Image, UnidentifiedImageError

from .hardware import HardwareController
from .state import LCD_INFO_FIELDS, LCD_STYLES, RuntimeState
from .patterns import SAMPLE_PATTERNS


class TransformPatch(BaseModel):
    x: float | None = None
    y: float | None = None
    scale_x: float | None = Field(default=None, gt=0, le=20)
    scale_y: float | None = Field(default=None, gt=0, le=20)
    rotation: int | None = None
    brightness: int | None = Field(default=None, ge=0, le=100)
    hidden: bool | None = None
    flipped: bool | None = None
    flipped_v: bool | None = None


class EffectPatch(BaseModel):
    name: str | None = Field(default=None, pattern="^(neon-storm|rainbow|solid|diagnostic|photo-map|perlin-3d|wave-3d|radial-3d|helix-3d|vortex-3d)$")
    color1: str | None = Field(default=None, pattern="^#[0-9A-Fa-f]{6}$")
    color2: str | None = Field(default=None, pattern="^#[0-9A-Fa-f]{6}$")
    background: str | None = Field(default=None, pattern="^#[0-9A-Fa-f]{6}$")
    speed: float | None = Field(default=None, ge=0, le=20)
    brightness: int | None = Field(default=None, ge=0, le=100)


class ControlPatch(BaseModel):
    pump_rpm: int | None = Field(default=None, ge=1600, le=2450)
    hydro_lcd_brightness: int | None = Field(default=None, ge=0, le=255)
    hydro_rotation: int | None = Field(default=None, ge=0, le=3)
    hydro_ring_mode: str | None = Field(default=None, pattern="^(layout|rainbow)$")
    thermalright_rotation: int | None = Field(default=None, ge=0, le=270)


class HydroshiftRingPatch(BaseModel):
    mode: str = Field(pattern="^(layout|rainbow)$")


class LcdProfilePatch(BaseModel):
    style: str | None = Field(
        default=None,
        pattern="^(telemetry|minimal|orbit|ambient|gauge|terminal|split|waveform)$",
    )
    primary_info: str | None = Field(
        default=None,
        pattern="^(clock|date|pump_rpm|effect|cpu_load|memory|gpu_temp|gpu_load|gpu_vram|controller_fps)$",
    )
    secondary_info: str | None = Field(
        default=None,
        pattern="^(clock|date|pump_rpm|effect|cpu_load|memory|gpu_temp|gpu_load|gpu_vram|controller_fps)$",
    )
    tertiary_info: str | None = Field(
        default=None,
        pattern="^(clock|date|pump_rpm|effect|cpu_load|memory|gpu_temp|gpu_load|gpu_vram|controller_fps)$",
    )
    accent: str | None = Field(default=None, pattern="^#[0-9A-Fa-f]{6}$")
    follow_effect: bool | None = None


def create_app(
    state: RuntimeState | None = None,
    hardware: HardwareController | None = None,
) -> FastAPI:
    runtime: RuntimeState | None = state
    controller: HardwareController | None = hardware
    app = FastAPI(title="SpatialLume", version="0.1.0")
    app.add_middleware(
        CORSMiddleware,
        allow_origins=[
            "http://localhost:3000",
            "http://127.0.0.1:3000",
        ],
        allow_origin_regex=(
            r"^http://(?:"
            r"10(?:\.\d{1,3}){3}|"
            r"192\.168(?:\.\d{1,3}){2}|"
            r"172\.(?:1[6-9]|2\d|3[01])(?:\.\d{1,3}){2}"
            r"):3000$"
        ),
        allow_credentials=False,
        allow_methods=["GET", "POST", "PATCH", "PUT"],
        allow_headers=["*"],
    )

    def get_state() -> RuntimeState:
        nonlocal runtime
        if runtime is None:
            runtime = RuntimeState()
        return runtime

    def get_hardware() -> HardwareController:
        nonlocal controller
        if controller is None:
            controller = HardwareController(get_state())
        return controller

    def refresh_lcd_if_live() -> None:
        direct = get_hardware()
        if direct.running:
            direct.refresh_lcd_samples()

    def has_complete_layout(current: RuntimeState) -> bool:
        device_names = {item.name for item in current.layout.devices}
        component_ids = {item.id for item in current.layout.components}
        return (
            current.layout.led_count == 325
            and "hydroshift-ii-led-ring" in component_ids
            and any("G715" in name for name in device_names)
            and any("G502" in name for name in device_names)
            and any("TUF GAMING" in name for name in device_names)
        )

    @app.get("/api/status")
    def status() -> dict[str, Any]:
        current = get_state()
        direct = get_hardware()
        probe = direct.probe()
        is_live = direct.running
        blockers = [item.backend for item in probe.values() if not item.connected]
        if not has_complete_layout(current):
            blockers.append("standalone 325-LED layout")
        mapped = set(direct.logitech)
        if is_live and "g502" not in mapped:
            blockers.append("Logitech G502 direct mapping")
        elif not is_live and probe["logitech"].count < 2:
            blockers.append("Logitech G502/G715 pair mapping")
        other_controllers = current.controller_processes()
        active_controllers = other_controllers
        return {
            "service": "online",
            "mode": "live" if is_live else "preview",
            "takeover_ready": not blockers and not active_controllers,
            "takeover_blockers": blockers,
            "other_controllers": other_controllers,
            "hardware": {key: item.to_dict() for key, item in probe.items()},
            "direct_control": {
                "running": direct.running,
                "last_error": direct.last_error,
                "hydro_rgb_error": direct.hydro_rgb_last_error,
                "logitech_probe_error": direct.logitech_probe_error,
                "logitech_rgb_error": direct.logitech_rgb_last_error,
                "logitech_mapped": sorted(direct.logitech),
                "frames_rendered": direct.frames_rendered,
                "target_fps": direct.fps,
                "measured_fps": round(direct.measured_fps, 1),
                "logitech_target_fps": direct.logitech_fps,
            },
            "lcd": direct.lcd_status(),
            "controls": direct.control_status(),
            "layout": current.layout.name,
            "led_count": current.layout.led_count,
            "devices": len(current.layout.devices),
            "components": len(current.layout.components),
        }

    @app.get("/api/hardware/probe")
    def hardware_probe() -> dict[str, dict[str, Any]]:
        return {
            key: result.to_dict()
            for key, result in get_hardware().probe().items()
        }

    @app.get("/api/hardware/preview")
    def hardware_preview() -> dict[str, Any]:
        try:
            return get_hardware().render_packets_preview()
        except (KeyError, RuntimeError, ValueError) as exc:
            raise HTTPException(status_code=422, detail=str(exc)) from exc

    @app.get("/api/layout")
    def layout() -> dict[str, Any]:
        return get_state().layout.to_dict()

    @app.patch("/api/layout/items/{item_id}")
    def patch_item(item_id: str, patch: TransformPatch) -> dict[str, Any]:
        try:
            transform = get_state().update_transform(
                item_id, patch.model_dump(exclude_none=True)
            )
        except KeyError as exc:
            raise HTTPException(status_code=404, detail="layout item not found") from exc
        return {"id": item_id, "transform": asdict(transform)}

    @app.get("/api/effect")
    def effect() -> dict[str, Any]:
        return asdict(get_state().effect)

    @app.put("/api/effect")
    def put_effect(patch: EffectPatch) -> dict[str, Any]:
        updated = get_state().update_effect(patch.model_dump(exclude_none=True))
        try:
            refresh_lcd_if_live()
        except Exception as exc:
            raise HTTPException(
                status_code=503,
                detail=f"RGB changed but LCD sync failed: {type(exc).__name__}: {exc}",
            ) from exc
        return asdict(updated)

    @app.get("/api/patterns")
    def patterns() -> dict[str, dict[str, object]]:
        return SAMPLE_PATTERNS

    @app.post("/api/patterns/{pattern_id}")
    def apply_pattern(pattern_id: str) -> dict[str, Any]:
        pattern = SAMPLE_PATTERNS.get(pattern_id)
        if pattern is None:
            raise HTTPException(status_code=404, detail="sample pattern not found")
        updated = get_state().update_effect(
            {key: value for key, value in pattern.items() if key != "label"}
        )
        try:
            refresh_lcd_if_live()
        except Exception as exc:
            raise HTTPException(
                status_code=503,
                detail=f"Pattern changed but LCD sync failed: {type(exc).__name__}: {exc}",
            ) from exc
        return asdict(updated)

    @app.post("/api/takeover")
    def takeover() -> dict[str, Any]:
        current = get_state()
        if not has_complete_layout(current):
            raise HTTPException(
                status_code=409,
                detail="Standalone 325-LED layout is incomplete",
            )
        active = current.controller_processes()
        if active:
            raise HTTPException(
                status_code=409,
                detail=f"Stop other controllers first: {', '.join(active)}",
            )
        direct = get_hardware()
        blockers = direct.blockers()
        if blockers:
            raise HTTPException(
                status_code=409,
                detail=f"Hardware is not ready: {', '.join(blockers)}",
            )
        try:
            direct.start()
        except Exception as exc:
            direct.stop()
            raise HTTPException(
                status_code=503,
                detail=f"Direct takeover failed: {type(exc).__name__}: {exc}",
            ) from exc
        return {
            "mode": "live",
            "running": direct.running,
            "effect": asdict(current.effect),
        }

    @app.post("/api/release")
    def release() -> dict[str, Any]:
        direct = get_hardware()
        direct.stop()
        return {"mode": "preview", "running": False}

    @app.get("/api/controls")
    def controls() -> dict[str, Any]:
        return get_hardware().control_status()

    @app.put("/api/hydroshift/ring")
    def put_hydroshift_ring(patch: HydroshiftRingPatch) -> dict[str, Any]:
        try:
            return get_hardware().set_hydroshift_ring_effect(patch.mode)
        except (RuntimeError, ValueError) as exc:
            raise HTTPException(status_code=409, detail=str(exc)) from exc

    @app.put("/api/controls")
    def put_controls(patch: ControlPatch) -> dict[str, Any]:
        changes = patch.model_dump(exclude_none=True)
        if (
            "thermalright_rotation" in changes
            and changes["thermalright_rotation"] not in {0, 90, 180, 270}
        ):
            raise HTTPException(
                status_code=422,
                detail="TL-M10 rotation must be 0, 90, 180, or 270 degrees",
            )
        try:
            return get_hardware().apply_control_settings(changes)
        except Exception as exc:
            raise HTTPException(
                status_code=503,
                detail=f"Hardware control failed: {type(exc).__name__}: {exc}",
            ) from exc

    @app.post("/api/lcd/refresh")
    def refresh_lcd() -> dict[str, Any]:
        return refresh_lcd_target("all")

    @app.get("/api/lcd/status")
    def lcd_status() -> dict[str, dict[str, Any]]:
        return get_hardware().lcd_status()

    @app.get("/api/lcd/options")
    def lcd_options() -> dict[str, list[str]]:
        return {
            "styles": sorted(LCD_STYLES),
            "info_fields": sorted(LCD_INFO_FIELDS),
        }

    @app.get("/api/lcd/{target}/preview")
    def lcd_preview(target: str) -> Response:
        if target not in {"thermalright", "hydroshift"}:
            raise HTTPException(status_code=404, detail="Unknown LCD target")
        try:
            image = get_hardware().lcd_preview_image(target)
            output = io.BytesIO()
            image.save(output, format="PNG", optimize=True)
        except Exception as exc:
            raise HTTPException(
                status_code=500,
                detail=f"LCD preview failed: {type(exc).__name__}: {exc}",
            ) from exc
        return Response(
            output.getvalue(),
            media_type="image/png",
            headers={"Cache-Control": "no-store"},
        )

    @app.put("/api/lcd/{target}/profile")
    def put_lcd_profile(target: str, patch: LcdProfilePatch) -> dict[str, Any]:
        if target not in {"thermalright", "hydroshift"}:
            raise HTTPException(status_code=404, detail="Unknown LCD target")
        profile = get_state().update_lcd_profile(
            target,
            patch.model_dump(exclude_none=True),
        )
        direct = get_hardware()
        if direct.running:
            try:
                direct.refresh_lcd_samples(target)
            except Exception as exc:
                raise HTTPException(
                    status_code=503,
                    detail=f"Profile saved but LCD transfer failed: {type(exc).__name__}: {exc}",
                ) from exc
        return {
            "saved": True,
            "target": target,
            "profile": asdict(profile),
            "outputs": direct.lcd_status(),
        }

    @app.post("/api/lcd/{target}/image")
    async def upload_lcd_image(target: str, request: Request) -> dict[str, Any]:
        if target not in {"thermalright", "hydroshift"}:
            raise HTTPException(status_code=404, detail="Unknown LCD target")
        body = await request.body()
        if not body or len(body) > 20 * 1024 * 1024:
            raise HTTPException(
                status_code=413,
                detail="LCD image must be between 1 byte and 20 MiB",
            )
        try:
            with Image.open(io.BytesIO(body)) as uploaded:
                if uploaded.width * uploaded.height > 50_000_000:
                    raise ValueError("image dimensions are too large")
                image = uploaded.convert("RGB")
        except (UnidentifiedImageError, OSError, ValueError) as exc:
            raise HTTPException(status_code=422, detail=f"Invalid image: {exc}") from exc
        get_state().save_lcd_image(target, image)
        direct = get_hardware()
        if direct.running:
            try:
                direct.refresh_lcd_samples(target)
            except Exception as exc:
                raise HTTPException(
                    status_code=503,
                    detail=f"Image saved but LCD transfer failed: {type(exc).__name__}: {exc}",
                ) from exc
        return {"saved": True, "target": target, "outputs": direct.lcd_status()}

    @app.post("/api/lcd/{target}/sample")
    def use_lcd_sample(target: str) -> dict[str, Any]:
        if target not in {"thermalright", "hydroshift"}:
            raise HTTPException(status_code=404, detail="Unknown LCD target")
        get_state().clear_lcd_image(target)
        direct = get_hardware()
        if direct.running:
            try:
                direct.refresh_lcd_samples(target)
            except Exception as exc:
                raise HTTPException(
                    status_code=503,
                    detail=f"LCD sample transfer failed: {type(exc).__name__}: {exc}",
                ) from exc
        return {"generated": True, "target": target, "outputs": direct.lcd_status()}

    @app.post("/api/lcd/{target}/refresh")
    def refresh_lcd_target(target: str) -> dict[str, Any]:
        if target not in {"all", "thermalright", "hydroshift"}:
            raise HTTPException(status_code=404, detail="Unknown LCD target")
        direct = get_hardware()
        if not direct.running:
            raise HTTPException(status_code=409, detail="Direct control is not live")
        try:
            outputs = direct.refresh_lcd_samples(target)
        except Exception as exc:
            raise HTTPException(
                status_code=503,
                detail=f"LCD refresh failed: {type(exc).__name__}: {exc}",
            ) from exc
        return {"updated": True, "target": target, "outputs": outputs}

    return app


app = create_app()
