"""Small, dependency-free TinyUZ codec used by the HydroShift II controller.

The wire format is compatible with HouSisong's TinyUZ project.  This is an
independent Python implementation of the documented MIT-licensed format; it
does not load L-Connect or a vendor DLL at runtime.
"""

from __future__ import annotations


_MIN_MATCH = 2
_MIN_LITERAL_LINE = 15
_BIG_POS_FOR_LEN = (1 << 11) + (1 << 9) + (1 << 7) - 1
_CTRL_LITERAL_LINE = 1
_CTRL_CLIP_END = 2
_CTRL_STREAM_END = 3
# HydroShift's embedded decoder has a deliberately small working dictionary.
# Keeping matches inside TinyUZ's recommended 127-byte MCU window avoids streams
# that desktop decoders accept but the pump silently ignores.
_MAX_DICT_DISTANCE = 127


class _Writer:
    def __init__(self) -> None:
        self.code = bytearray()
        self.type_count = 0
        self.types_index = 0
        self.have_data_back = False
        self.dict_pos_back = 1
        self.max_dict_size = 1

    def out_type(self, bit: int) -> None:
        if self.type_count == 0:
            self.types_index = len(self.code)
            self.code.append(0)
        self.code[self.types_index] |= (bit & 1) << self.type_count
        self.type_count = (self.type_count + 1) % 8

    def out_len(self, value: int, pack_bits: int) -> None:
        if value < 0:
            raise ValueError("TinyUZ length cannot be negative")
        count = 1
        reduced = value
        while reduced >= 1 << (count * pack_bits):
            reduced -= 1 << (count * pack_bits)
            count += 1
        while count:
            count -= 1
            for bit_index in range(pack_bits):
                self.out_type((reduced >> (count * pack_bits + bit_index)) & 1)
            self.out_type(1 if count else 0)

    def out_dict_pos(self, position: int) -> None:
        has_extended_length = position >= 1 << 7
        if has_extended_length:
            position -= 1 << 7
        self.code.append((position & 0x7F) | (0x80 if has_extended_length else 0))
        if has_extended_length:
            self.out_len(position >> 7, 2)

    def out_control(self, control: int) -> None:
        self.out_type(0)
        self.out_len(control, 1)
        if self.have_data_back:
            self.out_type(0)
        self.out_dict_pos(0)

    def out_data(self, data: bytes) -> None:
        if len(data) >= _MIN_LITERAL_LINE:
            self.out_control(_CTRL_LITERAL_LINE)
            self.out_len(len(data) - _MIN_LITERAL_LINE, 2)
            self.code.extend(data)
        else:
            for value in data:
                self.out_type(1)
                self.code.append(value)
        self.have_data_back = True

    def out_match(self, length: int, distance: int) -> None:
        if length < _MIN_MATCH or distance < 1:
            raise ValueError("invalid TinyUZ dictionary match")
        self.out_type(0)
        self.max_dict_size = max(self.max_dict_size, distance)
        same_position = self.dict_pos_back == distance
        saved_same_position = same_position and self.have_data_back
        saved_length = length - _MIN_MATCH
        if not saved_same_position and distance > _BIG_POS_FOR_LEN:
            if saved_length == 0:
                raise ValueError("large TinyUZ dictionary matches must exceed 2 bytes")
            saved_length -= 1
        self.out_len(saved_length, 1)
        if self.have_data_back:
            self.out_type(1 if saved_same_position else 0)
        if not saved_same_position:
            self.out_dict_pos(distance)
        self.have_data_back = False
        self.dict_pos_back = distance

    def finish(self) -> bytes:
        self.out_control(_CTRL_STREAM_END)
        self.type_count = 0
        return self.max_dict_size.to_bytes(4, "little") + self.code


def _longest_match(data: bytes, position: int) -> tuple[int, int]:
    """Return (length, backward distance), allowing normal LZ overlap."""

    best_length = 0
    best_distance = 0
    for distance in range(1, min(position, _MAX_DICT_DISTANCE) + 1):
        length = 0
        while (
            position + length < len(data)
            and data[position + length] == data[position + length - distance]
        ):
            length += 1
        if length > best_length:
            best_length = length
            best_distance = distance
    return best_length, best_distance


def compress(data: bytes | bytearray) -> bytes:
    """Compress bytes into the TinyUZ stream consumed by HydroShift II."""

    source = bytes(data)
    writer = _Writer()
    position = 0
    while position < len(source):
        match_length, match_distance = _longest_match(source, position)
        if match_length >= 3:
            writer.out_match(match_length, match_distance)
            position += match_length
            continue

        literal_start = position
        position += 1
        while position < len(source):
            next_length, _ = _longest_match(source, position)
            if next_length >= 3:
                break
            position += 1
        writer.out_data(source[literal_start:position])
    return writer.finish()


class _Reader:
    def __init__(self, code: bytes) -> None:
        self.code = code
        self.position = 4
        self.types = 0
        self.type_count = 0

    def read_byte(self) -> int:
        if self.position >= len(self.code):
            raise ValueError("truncated TinyUZ stream")
        value = self.code[self.position]
        self.position += 1
        return value

    def read_bit(self) -> int:
        if self.type_count == 0:
            self.types = self.read_byte()
            self.type_count = 8
        value = self.types & 1
        self.types >>= 1
        self.type_count -= 1
        return value

    def unpack_len(self, pack_bits: int) -> int:
        value = 0
        while True:
            low_bits = 0
            for index in range(pack_bits):
                low_bits |= self.read_bit() << index
            continuation = self.read_bit()
            value = (value << pack_bits) + low_bits
            if not continuation:
                return value
            value += 1

    def unpack_dict_pos(self) -> int:
        value = self.read_byte()
        if value >= 1 << 7:
            value = ((value & 0x7F) | (self.unpack_len(2) << 7)) + (1 << 7)
        return value


def decompress(code: bytes | bytearray, *, max_output_size: int = 64 * 1024 * 1024) -> bytes:
    """Decode TinyUZ data.  Primarily used to validate generated packets."""

    source = bytes(code)
    if len(source) < 5:
        raise ValueError("TinyUZ stream is too short")
    dict_size = int.from_bytes(source[:4], "little")
    if dict_size < 1:
        raise ValueError("invalid TinyUZ dictionary size")

    reader = _Reader(source)
    output = bytearray()
    dict_pos_back = 1
    have_data_back = False
    while True:
        if reader.read_bit() == 1:
            output.append(reader.read_byte())
            have_data_back = True
        else:
            saved_length = reader.unpack_len(1)
            if have_data_back and reader.read_bit() == 1:
                saved_dict_pos = dict_pos_back
            else:
                saved_dict_pos = reader.unpack_dict_pos()
                if saved_dict_pos > _BIG_POS_FOR_LEN:
                    saved_length += 1
            have_data_back = False
            if saved_dict_pos:
                length = saved_length + _MIN_MATCH
                if saved_dict_pos > len(output) or saved_dict_pos > dict_size:
                    raise ValueError("invalid TinyUZ dictionary position")
                if len(output) + length > max_output_size:
                    raise ValueError("TinyUZ output exceeds safety limit")
                dict_pos_back = saved_dict_pos
                for _ in range(length):
                    output.append(output[-saved_dict_pos])
            elif saved_length == _CTRL_LITERAL_LINE:
                length = reader.unpack_len(2) + _MIN_LITERAL_LINE
                if len(output) + length > max_output_size:
                    raise ValueError("TinyUZ output exceeds safety limit")
                end = reader.position + length
                if end > len(source):
                    raise ValueError("truncated TinyUZ literal line")
                output.extend(source[reader.position:end])
                reader.position = end
                have_data_back = True
            else:
                dict_pos_back = 1
                reader.type_count = 0
                if saved_length == _CTRL_CLIP_END:
                    continue
                if saved_length == _CTRL_STREAM_END:
                    return bytes(output)
                raise ValueError("unknown TinyUZ control code")

        if len(output) > max_output_size:
            raise ValueError("TinyUZ output exceeds safety limit")
