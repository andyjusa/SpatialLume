"""Pinned official TinyUZ compressor used for HydroShift animations."""

from __future__ import annotations

import hashlib
import os
import subprocess
import tempfile
from functools import lru_cache
from pathlib import Path

from .tinyuz import decompress


TINYUZ_VERSION = "1.1.1"
TINYUZ_WINDOWS_X64_SHA256 = (
    "5aed1d6d3dc5f1d2ec836ec1879d92cfe5d209fd445068749e0e8469a0b446f4"
)


class TinyUzDependencyError(RuntimeError):
    """The pinned TinyUZ executable is unavailable or failed validation."""


def _bundled_executable() -> Path:
    return (
        Path(__file__).resolve().parent
        / "vendor"
        / "tinyuz"
        / "windows-x64"
        / "tinyuz.exe"
    )


@lru_cache(maxsize=1)
def executable_path() -> Path:
    """Return the checksum-verified official TinyUZ v1.1.1 executable."""

    override = os.environ.get("SIGNALRGB_FOR_ME_TINYUZ")
    path = Path(override).expanduser().resolve() if override else _bundled_executable()
    if not path.is_file():
        raise TinyUzDependencyError(f"TinyUZ {TINYUZ_VERSION} is missing: {path}")

    if not override:
        actual = hashlib.sha256(path.read_bytes()).hexdigest()
        if actual != TINYUZ_WINDOWS_X64_SHA256:
            raise TinyUzDependencyError(
                "bundled TinyUZ checksum mismatch; refusing to run an unverified binary"
            )
    return path


@lru_cache(maxsize=32)
def _compress_cached(source: bytes, dictionary: str) -> bytes:
    executable = executable_path()
    with tempfile.TemporaryDirectory(prefix="signalrgb-for-me-tinyuz-") as temporary:
        working = Path(temporary)
        input_path = working / "input.rgb"
        output_path = working / "output.tuz"
        input_path.write_bytes(source)

        creation_flags = getattr(subprocess, "CREATE_NO_WINDOW", 0)
        result = subprocess.run(
            [str(executable), f"-c-{dictionary}", str(input_path), str(output_path)],
            capture_output=True,
            check=False,
            creationflags=creation_flags,
            timeout=15,
        )
        if result.returncode != 0 or not output_path.is_file():
            detail = (result.stderr or result.stdout).decode(errors="replace").strip()
            raise TinyUzDependencyError(
                f"TinyUZ compression failed with exit code {result.returncode}"
                + (f": {detail}" if detail else "")
            )

        compressed = output_path.read_bytes()

    try:
        decoded = decompress(compressed, max_output_size=max(len(source), 1))
    except ValueError as exc:
        raise TinyUzDependencyError("TinyUZ produced an invalid stream") from exc
    if decoded != source:
        raise TinyUzDependencyError("TinyUZ round-trip verification failed")
    return compressed


def compress(data: bytes | bytearray, *, dictionary: str = "4k") -> bytes:
    """Compress with the bundled official CLI and verify the result."""

    if not dictionary or any(character.isspace() for character in dictionary):
        raise ValueError("invalid TinyUZ dictionary size")
    return _compress_cached(bytes(data), dictionary.lower())
