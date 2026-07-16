import hashlib

from signalrgb_for_me.tinyuz import decompress
from signalrgb_for_me.tinyuz_native import (
    TINYUZ_WINDOWS_X64_SHA256,
    compress,
    executable_path,
)


def test_bundled_tinyuz_is_checksum_verified() -> None:
    executable = executable_path()

    assert executable.name == "tinyuz.exe"
    assert hashlib.sha256(executable.read_bytes()).hexdigest() == TINYUZ_WINDOWS_X64_SHA256


def test_official_compressor_round_trip() -> None:
    sample = bytes(range(72)) * 24
    encoded = compress(sample)

    assert decompress(encoded) == sample
