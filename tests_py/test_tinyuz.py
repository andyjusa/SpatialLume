import random

from signalrgb_for_me.tinyuz import compress, decompress


def test_vendor_compatible_repeated_samples() -> None:
    assert compress(bytes(72)).hex() == "01000000a9005f0600"
    assert compress(bytes((1, 2, 3)) * 24).hex() == "03000000a70102036e180300"


def test_round_trip_literal_and_mixed_data() -> None:
    samples = [
        bytes(range(72)),
        bytes((255, 0, 1)) * 24,
        b"tinyuz" * 19 + bytes(range(31)),
        random.Random(20260716).randbytes(512),
    ]
    for sample in samples:
        assert decompress(compress(sample)) == sample


def test_empty_round_trip() -> None:
    assert decompress(compress(b"")) == b""


def test_compressor_stays_inside_hydroshift_mcu_dictionary() -> None:
    sample = bytes(range(72)) * 24
    encoded = compress(sample)

    assert int.from_bytes(encoded[:4], "little") <= 127
    assert decompress(encoded) == sample
