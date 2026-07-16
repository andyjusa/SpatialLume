use std::{
    collections::{BTreeMap, HashMap},
    ffi::CString,
    thread,
    time::{Duration, Instant},
};

use anyhow::{Result, anyhow, bail};
use hidapi::{HidApi, HidDevice};
use regex::Regex;

use crate::effects::{Rgb, led_pwm_color};

pub const VID: u16 = 0x046D;
pub const G715_PID: u16 = 0xC347;
pub const RECEIVER_PID: u16 = 0xC547;
pub const WIRED_INDEX: u8 = 0xFF;
pub const WIRELESS_INDEX: u8 = 0x01;
pub const G502_ZONES: [u16; 8] = [1, 2, 3, 4, 5, 6, 7, 8];
pub const G502_POSITIONS: [[i32; 2]; 8] = [
    [6, 2],
    [6, 0],
    [0, 1],
    [1, 1],
    [5, 1],
    [4, 1],
    [3, 1],
    [2, 1],
];
pub const G715_ZONES: [u16; 112] = [
    150, 155, 152, 154, 153, 38, 55, 56, 57, 58, 59, 60, 61, 62, 63, 64, 65, 66, 67, 68, 69, 50,
    27, 28, 29, 30, 31, 32, 33, 34, 35, 36, 42, 43, 39, 70, 71, 72, 40, 17, 23, 5, 18, 20, 25, 21,
    9, 15, 16, 44, 45, 46, 73, 74, 75, 54, 1, 19, 4, 6, 7, 8, 10, 11, 12, 48, 49, 37, 105, 26, 24,
    3, 22, 2, 14, 13, 51, 52, 53, 109, 79, 104, 107, 106, 41, 110, 111, 98, 108, 77, 78, 76, 97,
    47, 99, 160, 161, 162, 163, 164, 165, 166, 167, 168, 169, 170, 171, 172, 173, 174, 175, 176,
];
pub const G715_POSITIONS: [[i32; 2]; 112] = [
    [3, 0],
    [10, 0],
    [11, 0],
    [12, 0],
    [13, 0],
    [0, 1],
    [1, 1],
    [2, 1],
    [3, 1],
    [4, 1],
    [6, 1],
    [7, 1],
    [8, 1],
    [9, 1],
    [10, 1],
    [11, 1],
    [12, 1],
    [13, 1],
    [14, 1],
    [15, 1],
    [16, 1],
    [0, 2],
    [1, 2],
    [2, 2],
    [3, 2],
    [4, 2],
    [5, 2],
    [6, 2],
    [7, 2],
    [8, 2],
    [9, 2],
    [10, 2],
    [11, 2],
    [12, 2],
    [13, 2],
    [14, 2],
    [15, 2],
    [16, 2],
    [0, 3],
    [1, 3],
    [2, 3],
    [3, 3],
    [4, 3],
    [5, 3],
    [6, 3],
    [7, 3],
    [8, 3],
    [9, 3],
    [10, 3],
    [11, 3],
    [12, 3],
    [13, 3],
    [14, 3],
    [15, 3],
    [16, 3],
    [0, 4],
    [1, 4],
    [2, 4],
    [3, 4],
    [4, 4],
    [5, 4],
    [6, 4],
    [7, 4],
    [8, 4],
    [9, 4],
    [10, 4],
    [11, 4],
    [13, 4],
    [0, 5],
    [2, 5],
    [3, 5],
    [4, 5],
    [5, 5],
    [6, 5],
    [7, 5],
    [8, 5],
    [9, 5],
    [10, 5],
    [11, 5],
    [13, 5],
    [15, 5],
    [0, 6],
    [1, 6],
    [2, 6],
    [6, 6],
    [10, 6],
    [11, 6],
    [12, 6],
    [13, 6],
    [14, 6],
    [15, 6],
    [16, 6],
    [1, 5],
    [12, 4],
    [12, 5],
    [0, 7],
    [1, 7],
    [2, 7],
    [3, 7],
    [4, 7],
    [5, 7],
    [6, 7],
    [7, 7],
    [8, 7],
    [9, 7],
    [10, 7],
    [11, 7],
    [12, 7],
    [13, 7],
    [14, 7],
    [15, 7],
    [16, 7],
];

#[derive(Debug, Clone)]
pub struct Pair {
    pub product_id: u16,
    pub group: String,
    pub short_path: CString,
    pub long_path: CString,
}
fn path_group(path: &str) -> String {
    let collection = Regex::new(r"(?i)&Col0[12]")
        .unwrap()
        .replace_all(path, "&Col0x");
    Regex::new(r"(?i)&000[01]")
        .unwrap()
        .replace_all(&collection, "&000x")
        .into_owned()
}
pub fn enumerate_pairs(api: &HidApi) -> Vec<Pair> {
    let mut grouped: HashMap<(u16, String), HashMap<u16, CString>> = HashMap::new();
    for item in api.device_list() {
        if item.vendor_id() != VID
            || ![G715_PID, RECEIVER_PID].contains(&item.product_id())
            || item.interface_number() != 2
            || item.usage_page() != 0xFF00
            || ![1, 2].contains(&item.usage())
        {
            continue;
        }
        let path = item.path().to_owned();
        let group = path_group(&item.path().to_string_lossy());
        grouped
            .entry((item.product_id(), group))
            .or_default()
            .insert(item.usage(), path);
    }
    grouped
        .into_iter()
        .filter_map(|((product_id, group), mut endpoints)| {
            Some(Pair {
                product_id,
                group,
                short_path: endpoints.remove(&1)?,
                long_path: endpoints.remove(&2)?,
            })
        })
        .collect()
}

#[derive(Debug, Clone)]
pub struct Features {
    pub device_info: u8,
    pub per_key_v2: u8,
    pub rgb_8071: u8,
    pub rgb_8070: u8,
}
impl Features {
    fn any(&self) -> bool {
        self.device_info != 0 || self.per_key_v2 != 0 || self.rgb_8071 != 0 || self.rgb_8070 != 0
    }
}
#[derive(Debug)]
struct Response {
    device_index: u8,
    feature_id: u8,
    data: Vec<u8>,
}

pub struct LogitechDevice {
    short: HidDevice,
    long: HidDevice,
    pub connection_index: u8,
    pub features: Option<Features>,
}
impl LogitechDevice {
    pub fn open(api: &HidApi, pair: &Pair) -> Result<Self> {
        Ok(Self {
            short: api.open_path(&pair.short_path)?,
            long: api.open_path(&pair.long_path)?,
            connection_index: if pair.product_id == G715_PID {
                WIRED_INDEX
            } else {
                WIRELESS_INDEX
            },
            features: None,
        })
    }
    fn short_packet(&self, data: &[u8]) -> Result<Vec<u8>> {
        let mut packet = vec![0x10, self.connection_index];
        packet.extend_from_slice(data);
        if packet.len() > 7 {
            bail!("Logitech short report too large")
        }
        packet.resize(7, 0);
        Ok(packet)
    }
    fn long_packet(&self, data: &[u8]) -> Result<Vec<u8>> {
        let mut packet = vec![0x11, self.connection_index];
        packet.extend_from_slice(data);
        if packet.len() > 20 {
            bail!("Logitech long report too large")
        }
        packet.resize(20, 0);
        Ok(packet)
    }
    fn clear(handle: &HidDevice, limit: usize) {
        let mut buffer = [0u8; 64];
        for _ in 0..limit {
            if handle.read_timeout(&mut buffer, 1).unwrap_or(0) == 0 {
                break;
            }
        }
    }
    fn parse(packet: &[u8]) -> Result<Response> {
        if packet.len() < 4 || ![0x10, 0x11, 0x12].contains(&packet[0]) {
            bail!("invalid Logitech HID++ response")
        }
        Ok(Response {
            device_index: packet[1],
            feature_id: packet[2],
            data: packet[4..].to_vec(),
        })
    }
    fn write_short(&self, data: &[u8]) -> Result<()> {
        if self.short.write(&self.short_packet(data)?)? == 0 {
            bail!("Logitech short HID write failed")
        }
        Ok(())
    }
    fn transact_short(&self, data: &[u8], timeout_ms: u64, attempts: usize) -> Result<Response> {
        for attempt in 0..attempts.max(1) {
            Self::clear(&self.short, 64);
            Self::clear(&self.long, 64);
            self.write_short(data)?;
            let deadline = Instant::now() + Duration::from_millis(timeout_ms);
            let mut buffer = [0u8; 64];
            while Instant::now() < deadline {
                let left = (deadline - Instant::now()).as_millis().clamp(1, 20) as i32;
                let mut read = self.short.read_timeout(&mut buffer, left.min(10))?;
                if read == 0 {
                    read = self.long.read_timeout(&mut buffer, left)?
                }
                if read == 0 {
                    continue;
                }
                if let Ok(response) = Self::parse(&buffer[..read]) {
                    if response.device_index == self.connection_index {
                        return Ok(response);
                    }
                }
            }
            if attempt + 1 < attempts {
                thread::sleep(Duration::from_millis(50 * (attempt as u64 + 1)))
            }
        }
        bail!("Logitech HID++ response timed out")
    }
    pub fn feature_index(&self, page: u16, attempts: usize) -> u8 {
        self.transact_short(&[0, 0, (page >> 8) as u8, page as u8], 250, attempts)
            .ok()
            .filter(|r| r.feature_id == 0)
            .and_then(|r| r.data.first().copied())
            .filter(|v| *v <= 64)
            .unwrap_or(0)
    }
    pub fn discover_features(&mut self) -> Features {
        let result = Features {
            device_info: self.feature_index(0x0003, 1),
            per_key_v2: self.feature_index(0x8081, 1),
            rgb_8071: self.feature_index(0x8071, 1),
            rgb_8070: self.feature_index(0x8070, 1),
        };
        self.features = Some(result.clone());
        result
    }
    pub fn transport_product_id(&self) -> u16 {
        let Some(features) = &self.features else {
            return 0;
        };
        if features.device_info == 0 {
            return 0;
        }
        let Ok(root) = self.transact_short(&[features.device_info, 0], 250, 1) else {
            return 0;
        };
        let count = root.data.get(1).copied().unwrap_or(3).max(3);
        for entity in 0..count {
            if let Ok(response) = self.transact_short(&[features.device_info, 0x10, entity], 250, 1)
            {
                if response.data.len() >= 12 && response.data[1] == 0 {
                    return u16::from_be_bytes([response.data[10], response.data[11]]);
                }
            }
        }
        0
    }
    pub fn initialize_direct(&self) -> Result<()> {
        let features = self
            .features
            .as_ref()
            .ok_or_else(|| anyhow!("Logitech features not discovered"))?;
        if features.rgb_8071 != 0 {
            self.write_short(&[features.rgb_8071, 0x50, 1, 3, 5])?
        } else if features.rgb_8070 != 0 {
            self.write_short(&[features.rgb_8070, 0x80, 1, 1])?
        }
        Ok(())
    }
    fn per_key_packets(&self, feature: u8, colors: &BTreeMap<u16, Rgb>) -> Result<Vec<Vec<u8>>> {
        let mut entries = Vec::new();
        let mut packets = Vec::new();
        for (zone, color) in colors {
            let color = led_pwm_color(*color);
            entries.extend_from_slice(&[*zone as u8, color[0], color[1], color[2]]);
            if entries.len() == 16 {
                let mut data = vec![feature, 0x10];
                data.append(&mut entries);
                packets.push(self.long_packet(&data)?);
            }
        }
        if !entries.is_empty() {
            let mut data = vec![feature, 0x10];
            data.extend(entries);
            packets.push(self.long_packet(&data)?)
        }
        if !packets.is_empty() {
            packets.push(self.long_packet(&[feature, 0x70])?)
        }
        Ok(packets)
    }
    fn single_packets(&self, feature: u8, colors: &BTreeMap<u16, Rgb>) -> Result<Vec<Vec<u8>>> {
        colors
            .iter()
            .map(|(zone, color)| {
                let color = led_pwm_color(*color);
                self.long_packet(&[
                    feature,
                    0x10,
                    *zone as u8,
                    1,
                    color[0],
                    color[1],
                    color[2],
                    0,
                ])
            })
            .collect()
    }
    pub fn set_frame(&self, colors: &BTreeMap<u16, Rgb>) -> Result<()> {
        let features = self
            .features
            .as_ref()
            .ok_or_else(|| anyhow!("Logitech features not discovered"))?;
        let packets = if features.per_key_v2 != 0 {
            self.per_key_packets(features.per_key_v2, colors)?
        } else {
            let feature = if features.rgb_8071 != 0 {
                features.rgb_8071
            } else {
                features.rgb_8070
            };
            if feature == 0 {
                bail!("Logitech device has no RGB feature")
            }
            self.single_packets(feature, colors)?
        };
        for packet in packets {
            if self.long.write(&packet)? == 0 {
                bail!("Logitech RGB write failed")
            }
        }
        Ok(())
    }
}

pub enum LogitechKind {
    G715,
    G502,
}
pub fn open_devices(api: &HidApi) -> Result<HashMap<String, LogitechDevice>> {
    let mut devices = HashMap::new();
    for pair in enumerate_pairs(api) {
        let mut device = match LogitechDevice::open(api, &pair) {
            Ok(value) => value,
            Err(_) => continue,
        };
        let indices: Vec<u8> = if pair.product_id == G715_PID {
            vec![WIRED_INDEX]
        } else {
            (1..=6).collect()
        };
        let mut claimed = false;
        for index in indices {
            device.connection_index = index;
            device.features = None;
            if device.feature_index(0x0001, 7) == 0 {
                continue;
            }
            let features = device.discover_features();
            if !features.any() {
                continue;
            }
            let product = if pair.product_id == G715_PID {
                G715_PID
            } else {
                device.transport_product_id()
            };
            let key = if product == 0x40A2 || product == G715_PID {
                "g715"
            } else if product == 0x4099 || product == 0xC095 || pair.product_id == RECEIVER_PID {
                "g502"
            } else {
                continue;
            };
            if devices.contains_key(key) {
                continue;
            }
            device.initialize_direct()?;
            devices.insert(key.into(), device);
            claimed = true;
            break;
        }
        if claimed {
            continue;
        }
    }
    if !devices.contains_key("g715") {
        bail!("Logitech G715 mapping failed")
    }
    Ok(devices)
}
