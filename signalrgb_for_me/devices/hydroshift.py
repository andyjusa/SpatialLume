from __future__ import annotations

import colorsys
import io
import queue
import threading
from dataclasses import dataclass
from datetime import datetime, timedelta, timezone
from typing import Any, Iterable, Sequence

from PIL import Image

from ..tinyuz import compress as tinyuz_compress
from ..tinyuz_native import compress as tinyuz_native_compress
from .base import HardwareBusyError, HardwareUnavailableError, Rgb


@dataclass(frozen=True, slots=True)
class HydroshiftModel:
    name: str = "Lian Li HydroShift II LCD-C 360N"
    width: int = 480
    height: int = 480
    led_count: int = 24


class HydroshiftProtocol:
    """Packet codec for the HydroShift II H2 USB controller.

    The packet format is implemented here and does not load L-Connect or any of
    its DLLs at runtime.
    """

    key = b"slv3tuzx"
    plain_size = 500
    header_size = 512
    trailer = b"\xA1\x1A"

    @staticmethod
    def timestamp_ms(
        now: datetime | None = None,
        utc_now: datetime | None = None,
    ) -> int:
        local_current = now or datetime.now()
        if local_current.tzinfo is not None:
            local_current = local_current.astimezone().replace(tzinfo=None)
        if utc_now is not None:
            utc_current = utc_now
        elif now is not None and now.tzinfo is not None:
            utc_current = now.astimezone(timezone.utc)
        else:
            utc_current = datetime.now(timezone.utc)
        if utc_current.tzinfo is not None:
            utc_current = utc_current.astimezone(timezone.utc).replace(tzinfo=None)
        yesterday_midnight = local_current.replace(
            hour=0, minute=0, second=0, microsecond=0
        ) - timedelta(days=1)
        return int(
            (utc_current - yesterday_midnight).total_seconds() * 1000
        ) & 0xFFFFFFFF

    @classmethod
    def base_plain(cls, command: int, timestamp_ms: int | None = None) -> bytearray:
        if not 0 <= command <= 0xFF:
            raise ValueError("command must fit in one byte")
        stamp = cls.timestamp_ms() if timestamp_ms is None else timestamp_ms & 0xFFFFFFFF
        plain = bytearray(cls.plain_size)
        plain[0] = command
        plain[2:4] = b"\x1A\x6D"
        plain[4:8] = stamp.to_bytes(4, "little")
        return plain

    @classmethod
    def encrypt_header(cls, plain: bytes | bytearray) -> bytes:
        if len(plain) != cls.plain_size:
            raise ValueError(f"HydroShift plaintext must be {cls.plain_size} bytes")
        try:
            from Crypto.Cipher import DES
            from Crypto.Util.Padding import pad
        except ImportError as exc:
            raise HardwareUnavailableError(
                "pycryptodome is required for HydroShift II control"
            ) from exc

        encrypted = DES.new(cls.key, DES.MODE_CBC, iv=cls.key).encrypt(
            pad(bytes(plain), DES.block_size)
        )
        if len(encrypted) != 504:
            raise ValueError("unexpected HydroShift encrypted header length")
        packet = bytearray(cls.header_size)
        packet[: len(encrypted)] = encrypted
        packet[-2:] = cls.trailer
        return bytes(packet)

    @classmethod
    def command_packet(
        cls,
        command: int,
        data: bytes | bytearray = b"",
        *,
        timestamp_ms: int | None = None,
    ) -> bytes:
        if len(data) > cls.plain_size - 8:
            raise ValueError("command payload is too large for an encrypted header")
        plain = cls.base_plain(command, timestamp_ms)
        plain[8 : 8 + len(data)] = data
        return cls.encrypt_header(plain)

    @classmethod
    def image_packet(
        cls,
        image_data: bytes,
        *,
        is_png: bool,
        timestamp_ms: int | None = None,
    ) -> bytes:
        plain = cls.base_plain(0x66 if is_png else 0x65, timestamp_ms)
        plain[8:12] = len(image_data).to_bytes(4, "big")
        return cls.encrypt_header(plain) + image_data

    @classmethod
    def rgb_packet(
        cls,
        rgb_data: bytes | bytearray,
        *,
        total_frames: int,
        interval_ms: int,
        led_count: int = 24,
        timestamp_ms: int | None = None,
    ) -> bytes:
        if not 1 <= total_frames <= 0xFFFF:
            raise ValueError("total_frames must be between 1 and 65535")
        if not 0 <= interval_ms <= 0xFF:
            raise ValueError("interval_ms must fit in one byte")
        if not 1 <= led_count <= 0xFF:
            raise ValueError("led_count must fit in one byte")
        expected = total_frames * led_count * 3
        if len(rgb_data) != expected:
            raise ValueError(
                f"expected {expected} RGB bytes for {total_frames} frame(s), "
                f"got {len(rgb_data)}"
            )

        # H2 accepts the official compressor's multi-frame representation.
        # Keep the pure-Python path for frequent one-frame layout updates.
        compressed = (
            tinyuz_native_compress(rgb_data, dictionary="4k")
            if total_frames > 1
            else tinyuz_compress(rgb_data)
        )
        return cls.compressed_rgb_packet(
            compressed,
            total_frames=total_frames,
            interval_ms=interval_ms,
            led_count=led_count,
            timestamp_ms=timestamp_ms,
        )

    @classmethod
    def compressed_rgb_packet(
        cls,
        compressed: bytes | bytearray,
        *,
        total_frames: int,
        interval_ms: int,
        led_count: int = 24,
        timestamp_ms: int | None = None,
    ) -> bytes:
        if not compressed:
            raise ValueError("compressed RGB data cannot be empty")
        if not 1 <= total_frames <= 0xFFFF:
            raise ValueError("total_frames must be between 1 and 65535")
        if not 0 <= interval_ms <= 0xFF:
            raise ValueError("interval_ms must fit in one byte")
        if not 1 <= led_count <= 0xFF:
            raise ValueError("led_count must fit in one byte")
        payload = (
            bytes(compressed)
            + total_frames.to_bytes(2, "big")
            + bytes((interval_ms, led_count))
        )
        plain = cls.base_plain(0xFC, timestamp_ms)
        plain[12:16] = len(payload).to_bytes(4, "big")
        return cls.encrypt_header(plain) + payload

    @classmethod
    def rainbow_packet(cls, *, timestamp_ms: int | None = None) -> bytes:
        return cls.rgb_frames(
            cls.rainbow_frames(),
            interval_ms=22,
            led_count=24,
            timestamp_ms=timestamp_ms,
        )

    @staticmethod
    def rainbow_frames(frame_count: int = 64) -> list[list[Rgb]]:
        """Build a smooth preloaded rainbow loop for H2 device playback."""

        if frame_count < 1:
            raise ValueError("rainbow frame count must be positive")
        frames: list[list[Rgb]] = []
        for frame_index in range(frame_count):
            frame: list[Rgb] = []
            for led_index in range(24):
                red, green, blue = colorsys.hsv_to_rgb(
                    (led_index / 24 - frame_index / frame_count) % 1,
                    1.0,
                    1.0,
                )
                frame.append(
                    (round(red * 255), round(green * 255), round(blue * 255))
                )
            frames.append(frame)
        return frames

    @classmethod
    def rgb_frames(
        cls,
        frames: Sequence[Sequence[Rgb]],
        *,
        interval_ms: int = 20,
        led_count: int = 24,
        timestamp_ms: int | None = None,
    ) -> bytes:
        if not frames:
            raise ValueError("at least one RGB frame is required")
        data = bytearray()
        for frame in frames:
            if len(frame) != led_count:
                raise ValueError(f"each HydroShift frame must contain {led_count} LEDs")
            for color in frame:
                if len(color) != 3 or any(not 0 <= channel <= 255 for channel in color):
                    raise ValueError("RGB channels must be integers between 0 and 255")
                data.extend(color)
        return cls.rgb_packet(
            data,
            total_frames=len(frames),
            interval_ms=interval_ms,
            led_count=led_count,
            timestamp_ms=timestamp_ms,
        )

    @classmethod
    def static_rgb_packet(
        cls,
        color: Rgb,
        *,
        brightness: float = 1.0,
        led_count: int = 24,
        timestamp_ms: int | None = None,
    ) -> bytes:
        level = max(0.0, min(1.0, brightness))
        scaled = tuple(round(channel * level) for channel in color)
        return cls.rgb_frames(
            [[scaled] * led_count],
            interval_ms=20,
            led_count=led_count,
            timestamp_ms=timestamp_ms,
        )

    @staticmethod
    def crc16_ccitt(data: Iterable[int], initial: int = 0) -> int:
        crc = initial & 0xFFFF
        for value in data:
            crc ^= (value & 0xFF) << 8
            for _ in range(8):
                crc = ((crc << 1) ^ 0x1021) & 0xFFFF if crc & 0x8000 else (crc << 1) & 0xFFFF
        return crc

    @staticmethod
    def pump_device_value(rpm: int) -> int:
        value = max(1600, min(2500, rpm))
        if value <= 1720:
            return 1500 - int((value - 1600) * 1.625)
        if value <= 1870:
            return 1300 - (value - 1720) * 2
        if value <= 2000:
            return 1000 - int((value - 1870) * 1.23)
        if value <= 2300:
            return 840 - (value - 2000) * 2
        if value <= 2400:
            return 240 - int((value - 2300) * 1.8)
        return 60 - int((value - 2400) * 0.5)

    @classmethod
    def pump_packet(
        cls,
        pump_rpm: int,
        fan_speeds: tuple[int, int, int] = (0, 0, 0),
        *,
        timestamp_ms: int | None = None,
    ) -> bytes:
        if any(not 0 <= speed <= 255 for speed in fan_speeds):
            raise ValueError("fan speed values must fit in one byte")
        control = bytearray(16)
        control[:3] = b"\xFF\x0F\xA2"
        control[4:6] = cls.pump_device_value(pump_rpm).to_bytes(2, "big")
        control[6:9] = bytes(fan_speeds)
        checksum = cls.crc16_ccitt(control[:12])
        control[12:14] = checksum.to_bytes(2, "big")
        return cls.command_packet(0xFB, control, timestamp_ms=timestamp_ms)

    @classmethod
    def clock_packet(
        cls,
        *,
        mode: int = 2,
        now: datetime | None = None,
        timestamp_ms: int | None = None,
    ) -> bytes:
        if not 0 <= mode <= 0xFF:
            raise ValueError("clock mode must fit in one byte")
        current = now or datetime.now(timezone.utc)
        if current.tzinfo is not None:
            current = current.astimezone(timezone.utc)
        payload = bytes(
            (
                (current.year >> 8) & 0xFF,
                current.year & 0xFF,
                current.month,
                current.day,
                current.hour,
                current.minute,
                current.second,
                mode,
            )
        )
        return cls.command_packet(0x33, payload, timestamp_ms=timestamp_ms)


class HydroshiftII:
    vendor_id = 0x1CBE
    product_id = 0xA021
    out_endpoint = 0x01
    in_endpoint = 0x81
    model = HydroshiftModel()

    def __init__(self, usb_device: Any | None = None) -> None:
        self._device = usb_device
        self._io_lock = threading.Lock()
        self._reader_stop = threading.Event()
        self._reader_thread: threading.Thread | None = None
        self._responses: queue.Queue[bytes] = queue.Queue(maxsize=16)

    @staticmethod
    def _usb_backend() -> Any:
        try:
            import libusb_package
        except ImportError:
            return None
        return libusb_package.get_libusb1_backend()

    @classmethod
    def discover(cls) -> list[Any]:
        try:
            import usb.core
        except ImportError as exc:
            raise HardwareUnavailableError(
                "pyusb and libusb-package are required for HydroShift II control"
            ) from exc
        return list(
            usb.core.find(
                find_all=True,
                idVendor=cls.vendor_id,
                idProduct=cls.product_id,
                backend=cls._usb_backend(),
            )
            or []
        )

    def open(self, *, initialize: bool = True) -> None:
        if self._device is None:
            devices = self.discover()
            if not devices:
                raise HardwareUnavailableError("HydroShift II LCD-C was not found")
            self._device = devices[0]
        try:
            self._device.set_configuration()
            self._start_reader()
            if initialize:
                self.initialize_lcd()
        except Exception as exc:
            message = str(exc).lower()
            if "access" in message or "busy" in message or "resource" in message:
                raise HardwareBusyError(
                    "HydroShift II is busy; stop L-Connect before live takeover"
                ) from exc
            raise

    def initialize_lcd(self) -> None:
        """Stop firmware widgets and clear both LCD composition layers."""

        self.exchange(HydroshiftProtocol.command_packet(0x0A))
        self.exchange(HydroshiftProtocol.command_packet(0x7B))
        self.exchange(HydroshiftProtocol.clock_packet(mode=2))
        self.exchange(HydroshiftProtocol.command_packet(0x34, b"\x00"))
        self.clear_lcd_layers()
        self.exchange(HydroshiftProtocol.command_packet(0x0F, b"\x1E"))

    def clear_lcd_layers(self) -> None:
        """Remove the retained PNG widget overlay and JPEG background."""

        overlay = Image.new(
            "RGBA",
            (self.model.width, self.model.height),
            (0, 0, 0, 0),
        )
        png_output = io.BytesIO()
        overlay.save(png_output, format="PNG", optimize=False)
        self.exchange(
            HydroshiftProtocol.image_packet(
                png_output.getvalue(),
                is_png=True,
            )
        )
        self.send_image(
            Image.new(
                "RGB",
                (self.model.width, self.model.height),
                "black",
            )
        )

    def close(self) -> None:
        self._reader_stop.set()
        if (
            self._reader_thread
            and self._reader_thread is not threading.current_thread()
        ):
            self._reader_thread.join(timeout=1)
        self._reader_thread = None
        if self._device is not None:
            try:
                import usb.util

                usb.util.dispose_resources(self._device)
            except (ImportError, Exception):
                pass
        self._device = None

    def _start_reader(self) -> None:
        if self._reader_thread and self._reader_thread.is_alive():
            return
        self._reader_stop.clear()

        def read_loop() -> None:
            while not self._reader_stop.is_set():
                try:
                    packet = bytes(
                        self._device.read(self.in_endpoint, 512, timeout=100)
                    )
                except Exception:
                    continue
                if not packet:
                    continue
                if self._responses.full():
                    try:
                        self._responses.get_nowait()
                    except queue.Empty:
                        pass
                try:
                    self._responses.put_nowait(packet)
                except queue.Full:
                    pass

        self._reader_thread = threading.Thread(
            target=read_loop,
            name="hydroshift-status-reader",
            daemon=True,
        )
        self._reader_thread.start()

    def exchange(self, packet: bytes, *, timeout: int = 5000) -> bytes:
        with self._io_lock:
            if self._device is None:
                raise HardwareUnavailableError("HydroShift II is not open")
            if self._reader_thread and self._reader_thread.is_alive():
                while True:
                    try:
                        self._responses.get_nowait()
                    except queue.Empty:
                        break
                self._device.write(self.out_endpoint, packet, timeout=timeout)
                try:
                    return self._responses.get(timeout=min(1.0, timeout / 1000))
                except queue.Empty:
                    return b""
            self._device.write(self.out_endpoint, packet, timeout=timeout)
            return bytes(self._device.read(self.in_endpoint, 512, timeout=timeout))

    def write_packet(self, packet: bytes, *, timeout: int = 1000) -> int:
        if self._device is None:
            raise HardwareUnavailableError("HydroShift II is not open")
        return int(self._device.write(self.out_endpoint, packet, timeout=timeout))

    @classmethod
    def encode_image(
        cls,
        image: Image.Image,
        *,
        is_png: bool = False,
        quality: int = 90,
    ) -> bytes:
        frame = image.convert("RGB").resize(
            (cls.model.width, cls.model.height), Image.Resampling.LANCZOS
        )
        output = io.BytesIO()
        if is_png:
            frame.save(output, format="PNG", optimize=False)
        else:
            frame.save(output, format="JPEG", quality=quality, optimize=False)
        return output.getvalue()

    def send_image(
        self,
        image: Image.Image,
        *,
        is_png: bool = False,
        quality: int = 90,
    ) -> bytes:
        encoded = self.encode_image(image, is_png=is_png, quality=quality)
        return self.exchange(
            HydroshiftProtocol.image_packet(encoded, is_png=is_png)
        )

    def send_rgb_frames(
        self,
        frames: Sequence[Sequence[Rgb]],
        *,
        interval_ms: int = 20,
    ) -> bytes:
        response = self.exchange(
            HydroshiftProtocol.rgb_frames(
                frames,
                interval_ms=interval_ms,
                led_count=self.model.led_count,
            )
        )
        if not response or response[0] != 0xFC:
            received = "timeout" if not response else f"0x{response[0]:02X}"
            raise OSError(f"HydroShift rejected RGB packet ({received})")
        return response

    def set_static_rgb(self, color: Rgb, *, brightness: float = 1.0) -> bytes:
        return self.exchange(
            HydroshiftProtocol.static_rgb_packet(
                color,
                brightness=brightness,
                led_count=self.model.led_count,
            )
        )

    def set_rainbow(self) -> bytes:
        response = self.exchange(HydroshiftProtocol.rainbow_packet())
        if not response or response[0] != 0xFC:
            received = "timeout" if not response else f"0x{response[0]:02X}"
            raise OSError(f"HydroShift rejected rainbow packet ({received})")
        return response

    def set_lcd_brightness(self, value: int) -> bytes:
        if not 0 <= value <= 255:
            raise ValueError("LCD brightness must be between 0 and 255")
        return self.exchange(HydroshiftProtocol.command_packet(0x0E, bytes((value,))))

    def set_rotation(self, value: int) -> bytes:
        if not 0 <= value <= 3:
            raise ValueError("rotation must be 0, 1, 2, or 3")
        return self.exchange(HydroshiftProtocol.command_packet(0x0D, bytes((value,))))

    def set_pump_speed(
        self,
        pump_rpm: int,
        fan_speeds: tuple[int, int, int] = (0, 0, 0),
    ) -> bytes:
        return self.exchange(HydroshiftProtocol.pump_packet(pump_rpm, fan_speeds))
