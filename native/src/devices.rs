use std::{
    collections::BTreeMap,
    ffi::CString,
    fs,
    path::{Path, PathBuf},
    process::Command,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use anyhow::{Context, Result, anyhow, bail};
use cbc::cipher::{BlockEncryptMut, KeyIvInit, block_padding::Pkcs7};
use chrono::{Datelike, Local, Timelike, Utc};
use des::Des;
use hidapi::{HidApi, HidDevice};
use image::{
    DynamicImage, ImageBuffer, ImageEncoder, RgbImage, Rgba,
    codecs::{jpeg::JpegEncoder, png::PngEncoder},
    imageops::FilterType,
};
use rusb::{DeviceHandle, GlobalContext};

use crate::effects::{Rgb, led_pwm_color};

pub struct Nollie16 {
    device: HidDevice,
    last_counts: Option<[usize; 16]>,
}
impl Nollie16 {
    pub const VID: u16 = 0x3061;
    pub const PID: u16 = 0x4716;
    const CHANNEL_INDEX: [u8; 16] = [
        19, 18, 17, 16, 24, 25, 26, 27, 20, 21, 22, 23, 31, 30, 29, 28,
    ];
    pub fn count(api: &HidApi) -> usize {
        api.device_list()
            .filter(|item| {
                item.vendor_id() == Self::VID
                    && item.product_id() == Self::PID
                    && (item.interface_number() == 0 || item.interface_number() == -1)
            })
            .count()
    }
    pub fn open(api: &HidApi) -> Result<Self> {
        let info = api
            .device_list()
            .find(|item| {
                item.vendor_id() == Self::VID
                    && item.product_id() == Self::PID
                    && (item.interface_number() == 0 || item.interface_number() == -1)
            })
            .ok_or_else(|| anyhow!("Nollie16v3 was not found"))?;
        let device = api.open_path(info.path()).context("Nollie16v3 is busy")?;
        Ok(Self {
            device,
            last_counts: None,
        })
    }
    fn write(&self, packet: &[u8]) -> Result<()> {
        if self.device.write(packet)? == 0 {
            bail!("Nollie HID write failed")
        }
        Ok(())
    }
    pub fn build_count_packet(counts: &[usize; 16]) -> Result<Vec<u8>> {
        let mut physical = [0usize; 32];
        for (logical, count) in counts.iter().enumerate() {
            if *count > 256 {
                bail!("Nollie channel count exceeds 256")
            }
            physical[Self::CHANNEL_INDEX[logical] as usize] = *count
        }
        let mut packet = vec![0, 0x88];
        for count in physical {
            packet.extend_from_slice(&[(count >> 8) as u8, count as u8])
        }
        packet.resize(1024, 0);
        Ok(packet)
    }
    pub fn build_frame_packets(channels: &BTreeMap<u8, Vec<Rgb>>) -> Result<Vec<Vec<u8>>> {
        let mut active: Vec<(u8, Vec<u8>, usize)> = Vec::new();
        for (channel, colors) in channels {
            if !(1..=16).contains(channel) {
                bail!("invalid Nollie channel {channel}")
            }
            if colors.len() > 256 {
                bail!("Nollie channel exceeds 256")
            }
            if !colors.is_empty() {
                let mut grb = Vec::with_capacity(colors.len() * 3);
                for color in colors {
                    let [r, g, b] = led_pwm_color(*color);
                    grb.extend_from_slice(&[g, r, b])
                }
                active.push((
                    Self::CHANNEL_INDEX[*channel as usize - 1],
                    grb,
                    colors.len(),
                ))
            }
        }
        active.sort_by_key(|item| item.0);
        let mut groups: Vec<Vec<(u8, Vec<u8>, usize)>> = Vec::new();
        let mut current = Vec::new();
        let mut leds = 0;
        for item in active {
            if !current.is_empty() && leds + item.2 > 340 {
                groups.push(std::mem::take(&mut current));
                leds = 0
            }
            leds += item.2;
            current.push(item)
        }
        if !current.is_empty() {
            groups.push(current)
        }
        let total = groups.len();
        groups
            .into_iter()
            .enumerate()
            .map(|(index, group)| {
                let mut packet = vec![
                    0,
                    0x40,
                    group.first().unwrap().0,
                    group.last().unwrap().0,
                    if index + 1 == total { 2 } else { 0 },
                ];
                for (_, payload, _) in group {
                    packet.extend(payload)
                }
                if packet.len() > 1024 {
                    bail!("Nollie frame packet too large")
                }
                packet.resize(1024, 0);
                Ok(packet)
            })
            .collect()
    }
    pub fn set_frame(&mut self, channels: &BTreeMap<u8, Vec<Rgb>>) -> Result<()> {
        let mut counts = [0usize; 16];
        for channel in 1..=16 {
            counts[channel - 1] = channels.get(&(channel as u8)).map_or(0, Vec::len)
        }
        if self.last_counts != Some(counts) {
            self.write(&Self::build_count_packet(&counts)?)?;
            self.last_counts = Some(counts)
        }
        for packet in Self::build_frame_packets(channels)? {
            self.write(&packet)?
        }
        Ok(())
    }
}

pub struct AsusAura {
    device: HidDevice,
    pub mainboard_leds: usize,
}
impl AsusAura {
    pub const VID: u16 = 0x0B05;
    pub const PID: u16 = 0x19AF;
    pub const MAINBOARD_CHANNEL: u8 = 4;
    pub fn count(api: &HidApi) -> usize {
        api.device_list()
            .filter(|item| {
                item.vendor_id() == Self::VID
                    && item.product_id() == Self::PID
                    && item.interface_number() == 2
                    && (item.usage_page() == 0xFF72 || item.usage_page() == 0)
            })
            .count()
    }
    pub fn open(api: &HidApi) -> Result<Self> {
        let info = api
            .device_list()
            .find(|item| {
                item.vendor_id() == Self::VID
                    && item.product_id() == Self::PID
                    && item.interface_number() == 2
                    && (item.usage_page() == 0xFF72 || item.usage_page() == 0)
            })
            .ok_or_else(|| anyhow!("ASUS Aura controller was not found"))?;
        let device = api
            .open_path(info.path())
            .context("ASUS Aura controller is busy")?;
        let mut result = Self {
            device,
            mainboard_leds: 2,
        };
        result.initialize()?;
        Ok(result)
    }
    fn pad(payload: &[u8]) -> Result<Vec<u8>> {
        if payload.len() > 65 {
            bail!("ASUS report too large")
        }
        let mut packet = payload.to_vec();
        packet.resize(65, 0);
        Ok(packet)
    }
    fn write(&self, packet: &[u8]) -> Result<()> {
        if self.device.write(packet)? == 0 {
            bail!("ASUS HID write failed")
        }
        Ok(())
    }
    fn clear(&self) {
        let mut buf = [0u8; 65];
        for _ in 0..32 {
            if self.device.read_timeout(&mut buf, 1).unwrap_or(0) == 0 {
                break;
            }
        }
    }
    fn query(&self, command: u8) -> Result<Vec<u8>> {
        self.clear();
        self.write(&Self::pad(&[0xEC, command])?)?;
        let mut response = [0u8; 65];
        let read = self.device.read_timeout(&mut response, 250)?;
        if read == 0 {
            bail!("ASUS query timed out")
        }
        Ok(response[..read].to_vec())
    }
    fn initialize(&mut self) -> Result<()> {
        let _firmware = self.query(0x82)?;
        let config = self.query(0xB0)?;
        if config.len() < 34 || config[1] != 0x30 {
            bail!("invalid ASUS config response")
        }
        let raw = config[6];
        let polymo = raw == 4;
        let channels = raw.min(3) as usize + if polymo { 2 } else { 1 };
        self.mainboard_leds = (config[31] as usize).max(1);
        self.write(&Self::pad(&[0xEC, 0x52, 0x53, 0, 1])?)?;
        for channel in 0..channels {
            self.write(&Self::pad(&[0xEC, 0x35, channel as u8, 0, 0, 0xFF])?)?
        }
        Ok(())
    }
    pub fn build_direct_packets(channel: u8, colors: &[Rgb]) -> Result<Vec<Vec<u8>>> {
        if channel > 4 || colors.len() > 120 {
            bail!("invalid ASUS direct channel")
        }
        let mut packets = Vec::new();
        for (start, chunk) in colors.chunks(20).enumerate() {
            let offset = start * 20;
            let mut payload = vec![
                0xEC,
                0x40,
                channel
                    | if offset + chunk.len() == colors.len() {
                        0x80
                    } else {
                        0
                    },
                offset as u8,
                chunk.len() as u8,
            ];
            for color in chunk {
                payload.extend_from_slice(&led_pwm_color(*color))
            }
            packets.push(Self::pad(&payload)?)
        }
        Ok(packets)
    }
    pub fn set_frame(&self, colors: &[Rgb]) -> Result<()> {
        for packet in Self::build_direct_packets(Self::MAINBOARD_CHANNEL, colors)? {
            self.write(&packet)?
        }
        Ok(())
    }
}

fn open_usb(vid: u16, pid: u16) -> Result<DeviceHandle<GlobalContext>> {
    let handle = rusb::open_device_with_vid_pid(vid, pid)
        .ok_or_else(|| anyhow!("USB device {vid:04X}:{pid:04X} not found"))?;
    let _ = handle.set_auto_detach_kernel_driver(true);
    if handle.active_configuration().unwrap_or(0) != 1 {
        let _ = handle.set_active_configuration(1);
    }
    handle.claim_interface(0).context("USB interface is busy")?;
    Ok(handle)
}
pub fn usb_count(vid: u16, pid: u16) -> usize {
    rusb::devices()
        .map(|devices| {
            devices
                .iter()
                .filter(|device| {
                    device
                        .device_descriptor()
                        .map(|d| d.vendor_id() == vid && d.product_id() == pid)
                        .unwrap_or(false)
                })
                .count()
        })
        .unwrap_or(0)
}

pub struct ThermalrightLcd {
    handle: DeviceHandle<GlobalContext>,
    pub last_packet: Vec<u8>,
    pub last_frame_bytes: usize,
    pub frames_sent: u64,
}
impl ThermalrightLcd {
    pub const VID: u16 = 0x87AD;
    pub const PID: u16 = 0x70DB;
    pub const WIDTH: u32 = 1920;
    pub const HEIGHT: u32 = 462;
    pub fn open() -> Result<Self> {
        let handle = open_usb(Self::VID, Self::PID)?;
        let mut result = Self {
            handle,
            last_packet: Vec::new(),
            last_frame_bytes: 0,
            frames_sent: 0,
        };
        result.probe()?;
        Ok(result)
    }
    fn init_packet() -> [u8; 64] {
        let mut p = [0u8; 64];
        p[..4].copy_from_slice(&[0x12, 0x34, 0x56, 0x78]);
        p[56] = 1;
        p
    }
    fn probe(&mut self) -> Result<()> {
        for _ in 0..10 {
            self.write_exact(&Self::init_packet(), Duration::from_secs(1))?;
            let mut response = [0u8; 1024];
            if let Ok(read) = self
                .handle
                .read_bulk(0x81, &mut response, Duration::from_secs(1))
            {
                if read >= 8 && response[4..8] == [0xA1, 0xA2, 0xA3, 0xA4] {
                    continue;
                }
                if read >= 41
                    && response[..4] == [0x12, 0x34, 0x56, 0x78]
                    && (response[24] == 0x41 || response[24] == 0x42)
                {
                    return Ok(());
                }
            }
        }
        bail!("TL-M10 did not answer the probe")
    }
    fn write_exact(&self, data: &[u8], timeout: Duration) -> Result<()> {
        let written = self.handle.write_bulk(0x01, data, timeout)?;
        if written != data.len() {
            bail!("TL-M10 short USB write {written}/{}", data.len())
        }
        Ok(())
    }
    fn send_packet(&self, packet: &[u8]) -> Result<()> {
        for chunk in packet.chunks(16 * 1024) {
            self.write_exact(chunk, Duration::from_secs(5))?
        }
        if packet.len() % 512 == 0 {
            self.write_exact(&[], Duration::from_secs(5))?
        }
        Ok(())
    }
    pub fn encode_jpeg(image: &DynamicImage, rotation: i32, quality: u8) -> Result<Vec<u8>> {
        let rotated = match rotation.rem_euclid(360) {
            90 => DynamicImage::ImageRgba8(image::imageops::rotate90(&image.to_rgba8())),
            180 => DynamicImage::ImageRgba8(image::imageops::rotate180(&image.to_rgba8())),
            270 => DynamicImage::ImageRgba8(image::imageops::rotate270(&image.to_rgba8())),
            _ => image.clone(),
        };
        let frame = rotated
            .resize_exact(Self::WIDTH, Self::HEIGHT, FilterType::Lanczos3)
            .to_rgb8();
        let mut output = Vec::new();
        JpegEncoder::new_with_quality(&mut output, quality).encode_image(&frame)?;
        Ok(output)
    }
    pub fn send_image(&mut self, image: &DynamicImage, rotation: i32) -> Result<()> {
        let jpeg = Self::encode_jpeg(image, rotation, 88)?;
        self.send_jpeg(&jpeg)
    }
    pub fn send_jpeg(&mut self, jpeg: &[u8]) -> Result<()> {
        let mut header = [0u8; 64];
        header[..4].copy_from_slice(&[0x12, 0x34, 0x56, 0x78]);
        header[4..8].copy_from_slice(&2u32.to_le_bytes());
        header[8..12].copy_from_slice(&Self::WIDTH.to_le_bytes());
        header[12..16].copy_from_slice(&Self::HEIGHT.to_le_bytes());
        header[56..60].copy_from_slice(&2u32.to_le_bytes());
        header[60..64].copy_from_slice(&(jpeg.len() as u32).to_le_bytes());
        let mut packet = header.to_vec();
        packet.extend_from_slice(jpeg);
        self.send_packet(&packet)?;
        self.last_frame_bytes = packet.len();
        self.frames_sent += 1;
        self.last_packet = packet;
        Ok(())
    }
    pub fn resend_last(&mut self) -> Result<()> {
        if self.last_packet.is_empty() {
            bail!("TL-M10 has no LCD frame")
        }
        self.send_packet(&self.last_packet)?;
        self.frames_sent += 1;
        Ok(())
    }
}

type DesCbcEnc = cbc::Encryptor<Des>;
pub struct HydroshiftProtocol;
impl HydroshiftProtocol {
    const KEY: [u8; 8] = *b"slv3tuzx";
    fn timestamp_ms() -> u32 {
        let local = Local::now().naive_local();
        let utc = Utc::now().naive_utc();
        let yesterday = local
            .date()
            .pred_opt()
            .unwrap()
            .and_hms_opt(0, 0, 0)
            .unwrap();
        (utc - yesterday).num_milliseconds() as u32
    }
    fn base(command: u8) -> [u8; 500] {
        let mut plain = [0u8; 500];
        plain[0] = command;
        plain[2..4].copy_from_slice(&[0x1A, 0x6D]);
        plain[4..8].copy_from_slice(&Self::timestamp_ms().to_le_bytes());
        plain
    }
    fn encrypt(plain: &[u8; 500]) -> Result<Vec<u8>> {
        let mut buffer = vec![0u8; 508];
        buffer[..500].copy_from_slice(plain);
        let encrypted = DesCbcEnc::new(&Self::KEY.into(), &Self::KEY.into())
            .encrypt_padded_mut::<Pkcs7>(&mut buffer, 500)
            .map_err(|_| anyhow!("DES padding failed"))?;
        if encrypted.len() != 504 {
            bail!("unexpected HydroShift header length")
        }
        let mut packet = vec![0u8; 512];
        packet[..504].copy_from_slice(encrypted);
        packet[510..].copy_from_slice(&[0xA1, 0x1A]);
        Ok(packet)
    }
    pub fn command(command: u8, data: &[u8]) -> Result<Vec<u8>> {
        if data.len() > 492 {
            bail!("HydroShift command payload too large")
        }
        let mut plain = Self::base(command);
        plain[8..8 + data.len()].copy_from_slice(data);
        Self::encrypt(&plain)
    }
    pub fn image(data: &[u8], png: bool) -> Result<Vec<u8>> {
        let mut plain = Self::base(if png { 0x66 } else { 0x65 });
        plain[8..12].copy_from_slice(&(data.len() as u32).to_be_bytes());
        let mut packet = Self::encrypt(&plain)?;
        packet.extend_from_slice(data);
        Ok(packet)
    }
    pub fn clock() -> Result<Vec<u8>> {
        let now = Utc::now();
        let payload = [
            (now.year() >> 8) as u8,
            now.year() as u8,
            now.month() as u8,
            now.day() as u8,
            now.hour() as u8,
            now.minute() as u8,
            now.second() as u8,
            2,
        ];
        Self::command(0x33, &payload)
    }
    fn crc16(data: &[u8]) -> u16 {
        let mut crc = 0u16;
        for value in data {
            crc ^= (*value as u16) << 8;
            for _ in 0..8 {
                crc = if crc & 0x8000 != 0 {
                    (crc << 1) ^ 0x1021
                } else {
                    crc << 1
                }
            }
        }
        crc
    }
    fn pump_value(rpm: i32) -> i32 {
        let v = rpm.clamp(1600, 2500);
        if v <= 1720 {
            1500 - ((v - 1600) as f64 * 1.625) as i32
        } else if v <= 1870 {
            1300 - (v - 1720) * 2
        } else if v <= 2000 {
            1000 - ((v - 1870) as f64 * 1.23) as i32
        } else if v <= 2300 {
            840 - (v - 2000) * 2
        } else if v <= 2400 {
            240 - ((v - 2300) as f64 * 1.8) as i32
        } else {
            60 - ((v - 2400) as f64 * 0.5) as i32
        }
    }
    pub fn pump(rpm: i32) -> Result<Vec<u8>> {
        let mut control = [0u8; 16];
        control[..3].copy_from_slice(&[0xFF, 0x0F, 0xA2]);
        control[4..6].copy_from_slice(&(Self::pump_value(rpm) as u16).to_be_bytes());
        let crc = Self::crc16(&control[..12]);
        control[12..14].copy_from_slice(&crc.to_be_bytes());
        Self::command(0xFB, &control)
    }
    pub fn rgb_frames(frames: &[Vec<Rgb>], interval: u8, root: &Path) -> Result<Vec<u8>> {
        if frames.is_empty() {
            bail!("HydroShift RGB requires frames")
        }
        let mut raw = Vec::with_capacity(frames.len() * 72);
        for frame in frames {
            if frame.len() != 24 {
                bail!("HydroShift frame must contain 24 LEDs")
            }
            for color in frame {
                raw.extend_from_slice(&led_pwm_color(*color))
            }
        }
        let compressed = if frames.len() > 1 {
            tinyuz_external(&raw, root)?
        } else {
            tinyuz_compress(&raw)
        };
        let mut payload = compressed;
        payload.extend_from_slice(&(frames.len() as u16).to_be_bytes());
        payload.extend_from_slice(&[interval, 24]);
        let mut plain = Self::base(0xFC);
        plain[12..16].copy_from_slice(&(payload.len() as u32).to_be_bytes());
        let mut packet = Self::encrypt(&plain)?;
        packet.extend(payload);
        Ok(packet)
    }
    pub fn rainbow(root: &Path) -> Result<Vec<u8>> {
        let frames: Vec<Vec<Rgb>> = (0..64)
            .map(|frame| {
                (0..24)
                    .map(|led| {
                        crate::effects::hsv_to_rgb(
                            (led as f64 / 24.0 - frame as f64 / 64.0).rem_euclid(1.0),
                            1.0,
                            1.0,
                        )
                    })
                    .collect()
            })
            .collect();
        Self::rgb_frames(&frames, 50, root)
    }
}

pub struct Hydroshift {
    handle: DeviceHandle<GlobalContext>,
    project_root: PathBuf,
}
impl Hydroshift {
    pub const VID: u16 = 0x1CBE;
    pub const PID: u16 = 0xA021;
    pub fn open(project_root: &Path) -> Result<Self> {
        let handle = open_usb(Self::VID, Self::PID)?;
        let mut result = Self {
            handle,
            project_root: project_root.to_path_buf(),
        };
        result.initialize_lcd()?;
        Ok(result)
    }
    fn drain(&self) {
        let mut buf = [0u8; 512];
        for _ in 0..16 {
            if self
                .handle
                .read_bulk(0x81, &mut buf, Duration::from_millis(1))
                .is_err()
            {
                break;
            }
        }
    }
    pub fn exchange(&mut self, packet: &[u8], timeout: Duration) -> Result<Vec<u8>> {
        self.drain();
        let written = self.handle.write_bulk(0x01, packet, timeout)?;
        if written != packet.len() {
            bail!("HydroShift short USB write")
        };
        let mut response = [0u8; 512];
        match self
            .handle
            .read_bulk(0x81, &mut response, Duration::from_secs(1))
        {
            Ok(read) => Ok(response[..read].to_vec()),
            Err(rusb::Error::Timeout) => Ok(Vec::new()),
            Err(error) => Err(error.into()),
        }
    }
    fn initialize_lcd(&mut self) -> Result<()> {
        for packet in [
            HydroshiftProtocol::command(0x0A, &[])?,
            HydroshiftProtocol::command(0x7B, &[])?,
            HydroshiftProtocol::clock()?,
            HydroshiftProtocol::command(0x34, &[0])?,
        ] {
            let _ = self.exchange(&packet, Duration::from_secs(5))?;
        }
        let overlay = ImageBuffer::<Rgba<u8>, Vec<u8>>::from_pixel(480, 480, Rgba([0, 0, 0, 0]));
        let mut png = Vec::new();
        PngEncoder::new(&mut png).write_image(
            overlay.as_raw(),
            480,
            480,
            image::ExtendedColorType::Rgba8,
        )?;
        let packet = HydroshiftProtocol::image(&png, true)?;
        let _ = self.exchange(&packet, Duration::from_secs(5))?;
        let black = DynamicImage::ImageRgb8(RgbImage::new(480, 480));
        let _ = self.send_image(&black)?;
        let packet = HydroshiftProtocol::command(0x0F, &[0x1E])?;
        let _ = self.exchange(&packet, Duration::from_secs(5))?;
        Ok(())
    }
    pub fn encode_jpeg(image: &DynamicImage) -> Result<Vec<u8>> {
        let frame = image.resize_exact(480, 480, FilterType::Lanczos3).to_rgb8();
        let mut output = Vec::new();
        JpegEncoder::new_with_quality(&mut output, 90).encode_image(&frame)?;
        Ok(output)
    }
    pub fn send_image(&mut self, image: &DynamicImage) -> Result<Vec<u8>> {
        let jpeg = Self::encode_jpeg(image)?;
        self.send_jpeg(&jpeg)
    }
    pub fn send_jpeg(&mut self, jpeg: &[u8]) -> Result<Vec<u8>> {
        let packet = HydroshiftProtocol::image(jpeg, false)?;
        self.exchange(&packet, Duration::from_secs(5))
    }
    pub fn send_rgb_frames(&mut self, frames: &[Vec<Rgb>], interval: u8) -> Result<()> {
        let packet = HydroshiftProtocol::rgb_frames(frames, interval, &self.project_root)?;
        let response = self.exchange(&packet, Duration::from_secs(5))?;
        if response.first() != Some(&0xFC) {
            bail!(
                "HydroShift rejected RGB packet ({})",
                if response.is_empty() {
                    "timeout".into()
                } else {
                    format!("0x{:02X}", response[0])
                }
            )
        }
        Ok(())
    }
    pub fn set_rainbow(&mut self) -> Result<()> {
        let packet = HydroshiftProtocol::rainbow(&self.project_root)?;
        let response = self.exchange(&packet, Duration::from_secs(5))?;
        if response.first() != Some(&0xFC) {
            bail!("HydroShift rejected rainbow packet")
        }
        Ok(())
    }
    pub fn set_brightness(&mut self, value: i32) -> Result<()> {
        let packet = HydroshiftProtocol::command(0x0E, &[value.clamp(0, 255) as u8])?;
        let _ = self.exchange(&packet, Duration::from_secs(5))?;
        Ok(())
    }
    pub fn set_rotation(&mut self, value: i32) -> Result<()> {
        let packet = HydroshiftProtocol::command(0x0D, &[value.rem_euclid(4) as u8])?;
        let _ = self.exchange(&packet, Duration::from_secs(5))?;
        Ok(())
    }
    pub fn set_pump(&mut self, rpm: i32) -> Result<()> {
        let packet = HydroshiftProtocol::pump(rpm)?;
        let _ = self.exchange(&packet, Duration::from_secs(5))?;
        Ok(())
    }
}

fn tinyuz_external(data: &[u8], root: &Path) -> Result<Vec<u8>> {
    let executable = std::env::var_os("SIGNALRGB_FOR_ME_TINYUZ")
        .map(PathBuf::from)
        .unwrap_or_else(|| root.join("signalrgb_for_me/vendor/tinyuz/windows-x64/tinyuz.exe"));
    if !executable.is_file() {
        bail!("TinyUZ is missing: {}", executable.display())
    }
    let nonce = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
    let working = std::env::temp_dir().join(format!("signalrgb-for-me-rust-{nonce}"));
    fs::create_dir_all(&working)?;
    let input = working.join("input.rgb");
    let output = working.join("output.tuz");
    fs::write(&input, data)?;
    let mut command = Command::new(&executable);
    command.arg("-c-4k").arg(&input).arg(&output);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000);
    }
    let result = command.output()?;
    let compressed = if result.status.success() && output.is_file() {
        fs::read(&output)?
    } else {
        bail!(
            "TinyUZ compression failed: {}",
            String::from_utf8_lossy(&result.stderr)
        )
    };
    let _ = fs::remove_dir_all(&working);
    Ok(compressed)
}

struct TinyWriter {
    code: Vec<u8>,
    type_count: u8,
    types_index: usize,
    have_data_back: bool,
    dict_pos_back: usize,
    max_dict_size: usize,
}
impl TinyWriter {
    fn new() -> Self {
        Self {
            code: Vec::new(),
            type_count: 0,
            types_index: 0,
            have_data_back: false,
            dict_pos_back: 1,
            max_dict_size: 1,
        }
    }
    fn out_type(&mut self, bit: u8) {
        if self.type_count == 0 {
            self.types_index = self.code.len();
            self.code.push(0)
        }
        self.code[self.types_index] |= (bit & 1) << self.type_count;
        self.type_count = (self.type_count + 1) % 8
    }
    fn out_len(&mut self, value: usize, pack_bits: usize) {
        let mut count = 1;
        let mut reduced = value;
        while reduced >= 1usize << (count * pack_bits) {
            reduced -= 1usize << (count * pack_bits);
            count += 1
        }
        while count > 0 {
            count -= 1;
            for bit in 0..pack_bits {
                self.out_type(((reduced >> (count * pack_bits + bit)) & 1) as u8)
            }
            self.out_type((count > 0) as u8)
        }
    }
    fn out_dict_pos(&mut self, mut pos: usize) {
        let ext = pos >= 128;
        if ext {
            pos -= 128
        }
        self.code
            .push((pos & 0x7F) as u8 | if ext { 0x80 } else { 0 });
        if ext {
            self.out_len(pos >> 7, 2)
        }
    }
    fn out_control(&mut self, control: usize) {
        self.out_type(0);
        self.out_len(control, 1);
        if self.have_data_back {
            self.out_type(0)
        }
        self.out_dict_pos(0)
    }
    fn out_data(&mut self, data: &[u8]) {
        if data.len() >= 15 {
            self.out_control(1);
            self.out_len(data.len() - 15, 2);
            self.code.extend_from_slice(data)
        } else {
            for value in data {
                self.out_type(1);
                self.code.push(*value)
            }
        }
        self.have_data_back = true
    }
    fn out_match(&mut self, length: usize, distance: usize) {
        self.out_type(0);
        self.max_dict_size = self.max_dict_size.max(distance);
        let saved = self.dict_pos_back == distance && self.have_data_back;
        let mut len = length - 2;
        if !saved && distance > 2687 {
            len -= 1
        }
        self.out_len(len, 1);
        if self.have_data_back {
            self.out_type(saved as u8)
        }
        if !saved {
            self.out_dict_pos(distance)
        }
        self.have_data_back = false;
        self.dict_pos_back = distance
    }
    fn finish(mut self) -> Vec<u8> {
        self.out_control(3);
        let mut result = (self.max_dict_size as u32).to_le_bytes().to_vec();
        result.extend(self.code);
        result
    }
}
fn longest(data: &[u8], position: usize) -> (usize, usize) {
    let mut best = (0, 0);
    for distance in 1..=position.min(127) {
        let mut length = 0;
        while position + length < data.len()
            && data[position + length] == data[position + length - distance]
        {
            length += 1
        }
        if length > best.0 {
            best = (length, distance)
        }
    }
    best
}
fn tinyuz_compress(data: &[u8]) -> Vec<u8> {
    let mut writer = TinyWriter::new();
    let mut position = 0;
    while position < data.len() {
        let (length, distance) = longest(data, position);
        if length >= 3 {
            writer.out_match(length, distance);
            position += length;
            continue;
        }
        let start = position;
        position += 1;
        while position < data.len() {
            if longest(data, position).0 >= 3 {
                break;
            }
            position += 1
        }
        writer.out_data(&data[start..position])
    }
    writer.finish()
}

pub fn hid_path_string(path: &std::ffi::CStr) -> String {
    path.to_string_lossy().into_owned()
}
pub fn cstring_path(text: &str) -> Result<CString> {
    Ok(CString::new(text.as_bytes())?)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn nollie_count_packet_matches_protocol() {
        let packet =
            Nollie16::build_count_packet(&[1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16])
                .unwrap();
        assert_eq!(packet.len(), 1024);
        assert_eq!(&packet[..2], &[0, 0x88]);
    }
    #[test]
    fn tinyuz_has_dictionary_header() {
        let data = b"abcabcabcabcabc";
        let compressed = tinyuz_compress(data);
        assert!(compressed.len() < data.len() + 8);
        assert_ne!(&compressed[..4], &[0, 0, 0, 0]);
    }
}
