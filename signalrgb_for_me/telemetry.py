from __future__ import annotations

import ctypes
import shutil
import subprocess
import time
from dataclasses import dataclass
from datetime import datetime


@dataclass(frozen=True, slots=True)
class TelemetryDatum:
    label: str
    value: str
    unit: str = ""


class _FileTime(ctypes.Structure):
    _fields_ = [("low", ctypes.c_uint32), ("high", ctypes.c_uint32)]

    def integer(self) -> int:
        return (int(self.high) << 32) | int(self.low)


class _MemoryStatus(ctypes.Structure):
    _fields_ = [
        ("length", ctypes.c_ulong),
        ("memory_load", ctypes.c_ulong),
        ("total_physical", ctypes.c_ulonglong),
        ("available_physical", ctypes.c_ulonglong),
        ("total_page_file", ctypes.c_ulonglong),
        ("available_page_file", ctypes.c_ulonglong),
        ("total_virtual", ctypes.c_ulonglong),
        ("available_virtual", ctypes.c_ulonglong),
        ("available_extended_virtual", ctypes.c_ulonglong),
    ]


def _windows_cpu_load(sample_seconds: float = 0.06) -> int | None:
    try:
        kernel32 = ctypes.windll.kernel32  # type: ignore[attr-defined]

        def sample() -> tuple[int, int, int]:
            idle, kernel, user = _FileTime(), _FileTime(), _FileTime()
            if not kernel32.GetSystemTimes(
                ctypes.byref(idle), ctypes.byref(kernel), ctypes.byref(user)
            ):
                raise OSError("GetSystemTimes failed")
            return idle.integer(), kernel.integer(), user.integer()

        first = sample()
        time.sleep(sample_seconds)
        second = sample()
        idle_delta = second[0] - first[0]
        total_delta = (second[1] - first[1]) + (second[2] - first[2])
        if total_delta <= 0:
            return None
        return max(0, min(100, round((total_delta - idle_delta) / total_delta * 100)))
    except (AttributeError, OSError):
        return None


def _windows_memory_load() -> int | None:
    try:
        status = _MemoryStatus()
        status.length = ctypes.sizeof(_MemoryStatus)
        if not ctypes.windll.kernel32.GlobalMemoryStatusEx(  # type: ignore[attr-defined]
            ctypes.byref(status)
        ):
            return None
        return max(0, min(100, int(status.memory_load)))
    except AttributeError:
        return None


def _nvidia_metrics() -> tuple[int | None, int | None, int | None]:
    executable = shutil.which("nvidia-smi")
    if executable is None:
        return None, None, None
    try:
        result = subprocess.run(
            [
                executable,
                "--query-gpu=temperature.gpu,utilization.gpu,memory.used",
                "--format=csv,noheader,nounits",
            ],
            check=False,
            capture_output=True,
            text=True,
            timeout=1.5,
            creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0),
        )
        first_line = result.stdout.splitlines()[0]
        temperature, load, memory = (
            int(part.strip()) for part in first_line.split(",")[:3]
        )
        return temperature, load, memory
    except (OSError, ValueError, IndexError, subprocess.TimeoutExpired):
        return None, None, None


def _effect_label(name: str) -> str:
    labels = {
        "perlin-3d": "PERLIN 3D",
        "wave-3d": "WAVE 3D",
        "radial-3d": "PULSE 3D",
        "helix-3d": "HELIX 3D",
        "vortex-3d": "NOVA VORTEX",
        "neon-storm": "NEON",
        "rainbow": "RAINBOW",
        "solid": "SOLID",
        "diagnostic": "RGB TEST",
        "photo-map": "PHOTO MAP",
    }
    return labels.get(name, name.replace("-", " ").upper())


def collect_lcd_telemetry(
    *,
    pump_rpm: int,
    effect_name: str,
    controller_fps: float,
) -> dict[str, TelemetryDatum]:
    """Collect lightweight local telemetry without another controller runtime."""

    now = datetime.now().astimezone()
    cpu_load = _windows_cpu_load()
    memory_load = _windows_memory_load()
    gpu_temp, gpu_load, gpu_vram = _nvidia_metrics()
    return {
        "clock": TelemetryDatum("TIME", now.strftime("%H:%M")),
        "date": TelemetryDatum("DATE", now.strftime("%Y.%m.%d")),
        "pump_rpm": TelemetryDatum("PUMP", str(int(pump_rpm)), "RPM"),
        "effect": TelemetryDatum("RGB EFFECT", _effect_label(effect_name)),
        "cpu_load": TelemetryDatum(
            "CPU LOAD", "--" if cpu_load is None else str(cpu_load), "%"
        ),
        "memory": TelemetryDatum(
            "MEMORY", "--" if memory_load is None else str(memory_load), "%"
        ),
        "gpu_temp": TelemetryDatum(
            "GPU TEMP", "--" if gpu_temp is None else str(gpu_temp), "°C"
        ),
        "gpu_load": TelemetryDatum(
            "GPU LOAD", "--" if gpu_load is None else str(gpu_load), "%"
        ),
        "gpu_vram": TelemetryDatum(
            "GPU VRAM", "--" if gpu_vram is None else str(gpu_vram), "MB"
        ),
        "controller_fps": TelemetryDatum(
            "RGB ENGINE", str(round(controller_fps)), "FPS"
        ),
    }
