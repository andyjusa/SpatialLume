from __future__ import annotations

from pathlib import Path

from fastapi.testclient import TestClient

from signalrgb_for_me.model import LayoutSnapshot
from signalrgb_for_me.server import create_app
from signalrgb_for_me.state import RuntimeState


class FakeImporter:
    def import_current(self) -> LayoutSnapshot:
        return LayoutSnapshot(name="Test", brightness=100)


class FakeLiveHardware:
    running = True

    def __init__(self) -> None:
        self.targets: list[str] = []

    def refresh_lcd_samples(self, target: str = "all") -> dict[str, object]:
        self.targets.append(target)
        return self.lcd_status()

    @staticmethod
    def set_hydroshift_ring_effect(mode: str) -> dict[str, object]:
        return {
            "mode": mode,
            "connected": True,
            "playback": "device",
            "persisted": True,
        }

    @staticmethod
    def lcd_status() -> dict[str, object]:
        return {
            "thermalright": {"connected": True, "resolution": [1920, 462]},
            "hydroshift": {"connected": True, "resolution": [480, 480]},
        }


def test_api_exposes_layout_and_keeps_takeover_locked(tmp_path: Path) -> None:
    state = RuntimeState(importer=FakeImporter(), data_dir=tmp_path)  # type: ignore[arg-type]
    client = TestClient(create_app(state))
    assert client.get("/api/layout").json()["name"] == "Test"
    status = client.get("/api/status").json()
    assert status["mode"] == "preview"
    assert status["takeover_ready"] is False
    assert client.post("/api/takeover").status_code == 409


def test_api_allows_private_lan_console_origin(tmp_path: Path) -> None:
    state = RuntimeState(importer=FakeImporter(), data_dir=tmp_path)  # type: ignore[arg-type]
    client = TestClient(create_app(state))

    response = client.options(
        "/api/status",
        headers={
            "Origin": "http://192.168.219.115:3000",
            "Access-Control-Request-Method": "GET",
        },
    )

    assert response.status_code == 200
    assert response.headers["access-control-allow-origin"] == "http://192.168.219.115:3000"


def test_effect_update_is_persisted(tmp_path: Path) -> None:
    state = RuntimeState(importer=FakeImporter(), data_dir=tmp_path)  # type: ignore[arg-type]
    client = TestClient(create_app(state))
    response = client.put(
        "/api/effect",
        json={"name": "solid", "color1": "#123456", "brightness": 55},
    )
    assert response.status_code == 200
    assert response.json()["color1"] == "#123456"
    assert (tmp_path / "effect.json").exists()


def test_runtime_loads_snapshot_without_signalrgb_importer(tmp_path: Path) -> None:
    state = RuntimeState(importer=FakeImporter(), data_dir=tmp_path)  # type: ignore[arg-type]
    state.save_layout()
    standalone = RuntimeState(data_dir=tmp_path)
    assert standalone.layout.name == "Test"
    client = TestClient(create_app(standalone))
    response = client.post("/api/patterns/diagnostic")
    assert response.status_code == 200
    assert response.json()["name"] == "diagnostic"

    photo_map = client.post("/api/patterns/photo-map")
    assert photo_map.status_code == 200
    assert photo_map.json()["name"] == "photo-map"

    perlin = client.post("/api/patterns/perlin-3d")
    assert perlin.status_code == 200
    assert perlin.json()["name"] == "perlin-3d"

    vortex = client.post("/api/patterns/vortex-3d")
    assert vortex.status_code == 200
    assert vortex.json()["name"] == "vortex-3d"


def test_live_effect_syncs_both_lcds_and_each_lcd_has_own_endpoint(
    tmp_path: Path,
) -> None:
    state = RuntimeState(importer=FakeImporter(), data_dir=tmp_path)  # type: ignore[arg-type]
    hardware = FakeLiveHardware()
    client = TestClient(create_app(state, hardware))  # type: ignore[arg-type]

    effect = client.put("/api/effect", json={"brightness": 42})
    thermal = client.post("/api/lcd/thermalright/refresh")
    hydro = client.post("/api/lcd/hydroshift/refresh")

    assert effect.status_code == 200
    assert thermal.json()["target"] == "thermalright"
    assert hydro.json()["target"] == "hydroshift"
    assert hardware.targets == ["all", "thermalright", "hydroshift"]


def test_hydroshift_ring_can_use_device_side_rainbow(tmp_path: Path) -> None:
    state = RuntimeState(importer=FakeImporter(), data_dir=tmp_path)  # type: ignore[arg-type]
    hardware = FakeLiveHardware()
    client = TestClient(create_app(state, hardware))  # type: ignore[arg-type]

    response = client.put("/api/hydroshift/ring", json={"mode": "rainbow"})

    assert response.status_code == 200
    assert response.json() == {
        "mode": "rainbow",
        "connected": True,
        "playback": "device",
        "persisted": True,
    }


def test_lcd_profile_is_persisted_and_refreshed_live(tmp_path: Path) -> None:
    state = RuntimeState(importer=FakeImporter(), data_dir=tmp_path)  # type: ignore[arg-type]
    hardware = FakeLiveHardware()
    client = TestClient(create_app(state, hardware))  # type: ignore[arg-type]

    response = client.put(
        "/api/lcd/hydroshift/profile",
        json={
            "style": "minimal",
            "primary_info": "gpu_temp",
            "secondary_info": "clock",
            "tertiary_info": "pump_rpm",
            "accent": "#123456",
            "follow_effect": False,
        },
    )

    assert response.status_code == 200
    assert response.json()["profile"]["style"] == "minimal"
    assert response.json()["profile"]["primary_info"] == "gpu_temp"
    assert hardware.targets == ["hydroshift"]
    assert (tmp_path / "lcd-profiles.json").exists()
