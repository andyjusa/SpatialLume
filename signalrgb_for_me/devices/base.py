from __future__ import annotations

from dataclasses import asdict, dataclass
from typing import Any, Protocol


Rgb = tuple[int, int, int]


class HardwareError(RuntimeError):
    """Base class for hardware transport failures."""


class HardwareUnavailableError(HardwareError):
    """The device or its optional Python transport is not available."""


class HardwareBusyError(HardwareError):
    """Another RGB application currently owns the device."""


@dataclass(slots=True)
class DeviceInfo:
    key: str
    name: str
    backend: str
    connected: bool
    controllable: bool
    details: dict[str, Any]

    def to_dict(self) -> dict[str, Any]:
        return asdict(self)


class HidWriter(Protocol):
    def write(self, data: bytes | bytearray | list[int]) -> int: ...

    def close(self) -> None: ...

