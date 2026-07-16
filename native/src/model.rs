use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    thread,
    time::Duration,
};

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Scale {
    #[serde(default = "one")]
    pub x: f64,
    #[serde(default = "one")]
    pub y: f64,
}

impl Default for Scale {
    fn default() -> Self {
        Self { x: 1.0, y: 1.0 }
    }
}

fn one() -> f64 {
    1.0
}
fn hundred() -> i32 {
    100
}
fn true_value() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Transform {
    #[serde(default)]
    pub x: f64,
    #[serde(default)]
    pub y: f64,
    #[serde(default)]
    pub scale: Scale,
    #[serde(default)]
    pub rotation: i32,
    #[serde(default)]
    pub flipped: bool,
    #[serde(default)]
    pub flipped_v: bool,
    #[serde(default = "hundred")]
    pub brightness: i32,
    #[serde(default)]
    pub hidden: bool,
}

impl Default for Transform {
    fn default() -> Self {
        Self {
            x: 0.0,
            y: 0.0,
            scale: Scale::default(),
            rotation: 0,
            flipped: false,
            flipped_v: false,
            brightness: 100,
            hidden: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LedComponent {
    pub id: String,
    pub controller_id: String,
    pub channel: u8,
    pub label: String,
    pub product_name: String,
    pub brand: String,
    pub kind: String,
    pub width: usize,
    pub height: usize,
    pub led_count: usize,
    pub led_coordinates: Vec<[f64; 2]>,
    pub led_mapping: Vec<usize>,
    #[serde(default)]
    pub transform: Transform,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DevicePlacement {
    pub id: String,
    pub name: String,
    pub kind: String,
    #[serde(default)]
    pub transform: Transform,
    #[serde(default = "true_value")]
    pub active: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LayoutSnapshot {
    pub name: String,
    #[serde(default = "hundred")]
    pub brightness: i32,
    #[serde(default = "canvas_width")]
    pub canvas_width: usize,
    #[serde(default = "canvas_height")]
    pub canvas_height: usize,
    #[serde(default)]
    pub devices: Vec<DevicePlacement>,
    #[serde(default)]
    pub components: Vec<LedComponent>,
    #[serde(default)]
    pub stale_ids: Vec<String>,
    #[serde(default)]
    pub imported_at: String,
}

fn canvas_width() -> usize {
    320
}
fn canvas_height() -> usize {
    200
}

impl LayoutSnapshot {
    pub fn led_count(&self) -> usize {
        self.components.iter().map(|item| item.led_count).sum()
    }

    pub fn as_api_value(&self) -> Value {
        let mut value = serde_json::to_value(self).expect("layout serializes");
        value
            .as_object_mut()
            .expect("layout object")
            .insert("led_count".into(), json!(self.led_count()));
        value
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EffectSettings {
    #[serde(default = "default_effect_name")]
    pub name: String,
    #[serde(default = "default_color1")]
    pub color1: String,
    #[serde(default = "default_color2")]
    pub color2: String,
    #[serde(default = "default_background")]
    pub background: String,
    #[serde(default = "default_speed")]
    pub speed: f64,
    #[serde(default = "default_lightning_rate")]
    pub lightning_rate: i32,
    #[serde(default = "hundred")]
    pub cube_rate: i32,
    #[serde(default = "hundred")]
    pub brightness: i32,
}

fn default_effect_name() -> String {
    "rainbow-3d".into()
}
fn default_color1() -> String {
    "#F000FF".into()
}
fn default_color2() -> String {
    "#00FFFF".into()
}
fn default_background() -> String {
    "#001723".into()
}
fn default_speed() -> f64 {
    6.0
}
fn default_lightning_rate() -> i32 {
    48
}

impl Default for EffectSettings {
    fn default() -> Self {
        Self {
            name: default_effect_name(),
            color1: default_color1(),
            color2: default_color2(),
            background: default_background(),
            speed: default_speed(),
            lightning_rate: default_lightning_rate(),
            cube_rate: 100,
            brightness: 100,
        }
    }
}

pub fn is_spatial_effect(name: &str) -> bool {
    matches!(
        name,
        "rainbow-3d"
            | "perlin-3d"
            | "wave-3d"
            | "radial-3d"
            | "helix-3d"
            | "vortex-3d"
            | "plasma-orbs-3d"
            | "meteor-shower-3d"
            | "voxel-wave-3d"
            | "aurora-curtain-3d"
            | "black-hole-3d"
            | "lightning-3d"
            | "cube-rain-3d"
    )
}

impl EffectSettings {
    fn normalize(&mut self) {
        if !is_spatial_effect(&self.name) {
            self.name = default_effect_name();
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ControlSettings {
    #[serde(default = "default_pump")]
    pub pump_rpm: i32,
    #[serde(default = "default_lcd_brightness")]
    pub hydro_lcd_brightness: i32,
    #[serde(default)]
    pub hydro_rotation: i32,
    #[serde(default = "default_ring_mode")]
    pub hydro_ring_mode: String,
    #[serde(default = "default_tl_rotation")]
    pub thermalright_rotation: i32,
}

fn default_pump() -> i32 {
    2025
}
fn default_lcd_brightness() -> i32 {
    255
}
fn default_ring_mode() -> String {
    "rainbow".into()
}
fn default_tl_rotation() -> i32 {
    180
}

impl Default for ControlSettings {
    fn default() -> Self {
        Self {
            pump_rpm: 2025,
            hydro_lcd_brightness: 255,
            hydro_rotation: 0,
            hydro_ring_mode: default_ring_mode(),
            thermalright_rotation: 180,
        }
    }
}

impl ControlSettings {
    pub fn normalize(&mut self) {
        self.pump_rpm = self.pump_rpm.clamp(1600, 2450);
        self.hydro_lcd_brightness = self.hydro_lcd_brightness.clamp(0, 255);
        self.hydro_rotation = self.hydro_rotation.rem_euclid(4);
        if self.hydro_ring_mode != "layout" && self.hydro_ring_mode != "rainbow" {
            self.hydro_ring_mode = "rainbow".into();
        }
        self.thermalright_rotation = match self.thermalright_rotation.rem_euclid(360) {
            0..=44 => 0,
            45..=134 => 90,
            135..=224 => 180,
            225..=314 => 270,
            _ => 0,
        };
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LcdProfile {
    #[serde(default = "default_style")]
    pub style: String,
    #[serde(default = "default_primary")]
    pub primary_info: String,
    #[serde(default = "default_secondary")]
    pub secondary_info: String,
    #[serde(default = "default_tertiary")]
    pub tertiary_info: String,
    #[serde(default = "default_accent")]
    pub accent: String,
    #[serde(default = "true_value")]
    pub follow_effect: bool,
}

fn default_style() -> String {
    "telemetry".into()
}
fn default_primary() -> String {
    "cpu_load".into()
}
fn default_secondary() -> String {
    "gpu_temp".into()
}
fn default_tertiary() -> String {
    "pump_rpm".into()
}
fn default_accent() -> String {
    "#00E8FF".into()
}

impl Default for LcdProfile {
    fn default() -> Self {
        Self {
            style: default_style(),
            primary_info: default_primary(),
            secondary_info: default_secondary(),
            tertiary_info: default_tertiary(),
            accent: default_accent(),
            follow_effect: true,
        }
    }
}

pub fn default_lcd_profiles() -> BTreeMap<String, LcdProfile> {
    BTreeMap::from([
        ("thermalright".into(), LcdProfile::default()),
        (
            "hydroshift".into(),
            LcdProfile {
                style: "orbit".into(),
                primary_info: "pump_rpm".into(),
                secondary_info: "gpu_temp".into(),
                tertiary_info: "clock".into(),
                accent: "#FF36D1".into(),
                follow_effect: true,
            },
        ),
    ])
}

#[derive(Debug, Clone)]
pub struct PersistentState {
    pub data_dir: PathBuf,
    pub layout: LayoutSnapshot,
    pub effect: EffectSettings,
    pub controls: ControlSettings,
    pub lcd_profiles: BTreeMap<String, LcdProfile>,
}

impl PersistentState {
    pub fn load(data_dir: impl Into<PathBuf>) -> Result<Self> {
        let data_dir = data_dir.into();
        let layout: LayoutSnapshot = read_required_json(&data_dir.join("layout.json"))?;
        let mut effect: EffectSettings =
            read_json(&data_dir.join("effect.json")).unwrap_or_default();
        effect.normalize();
        let mut controls: ControlSettings =
            read_json(&data_dir.join("hardware.json")).unwrap_or_default();
        controls.normalize();
        let mut lcd_profiles = default_lcd_profiles();
        if let Some(saved) =
            read_json::<BTreeMap<String, LcdProfile>>(&data_dir.join("lcd-profiles.json"))
        {
            for (name, profile) in saved {
                if lcd_profiles.contains_key(&name) {
                    lcd_profiles.insert(name, profile);
                }
            }
        }
        Ok(Self {
            data_dir,
            layout,
            effect,
            controls,
            lcd_profiles,
        })
    }

    pub fn save_layout(&self) -> Result<()> {
        atomic_json(
            &self.data_dir.join("layout.json"),
            &self.layout.as_api_value(),
        )
    }
    pub fn save_effect(&self) -> Result<()> {
        atomic_json(&self.data_dir.join("effect.json"), &self.effect)
    }
    pub fn save_controls(&self) -> Result<()> {
        atomic_json(&self.data_dir.join("hardware.json"), &self.controls)
    }
    pub fn save_lcd_profiles(&self) -> Result<()> {
        atomic_json(&self.data_dir.join("lcd-profiles.json"), &self.lcd_profiles)
    }
    pub fn lcd_image_path(&self, target: &str) -> PathBuf {
        self.data_dir.join("lcd").join(format!("{target}.png"))
    }
}

fn read_required_json<T: for<'de> Deserialize<'de>>(path: &Path) -> Result<T> {
    let bytes = fs::read(path)
        .with_context(|| format!("missing required data file: {}", path.display()))?;
    serde_json::from_slice(&bytes).with_context(|| format!("invalid JSON: {}", path.display()))
}

fn read_json<T: for<'de> Deserialize<'de>>(path: &Path) -> Option<T> {
    fs::read(path)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
}

pub fn atomic_json(path: &Path, value: &impl Serialize) -> Result<()> {
    let parent = path.parent().context("data path has no parent")?;
    fs::create_dir_all(parent)?;
    let temporary = parent.join(format!(
        ".{}.rust.tmp",
        path.file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("state")
    ));
    let mut bytes = serde_json::to_vec_pretty(value)?;
    bytes.push(b'\n');
    fs::write(&temporary, bytes)?;
    for attempt in 0..6 {
        match fs::rename(&temporary, path) {
            Ok(()) => return Ok(()),
            Err(error) if attempt < 5 => {
                thread::sleep(Duration::from_millis(50 * (attempt + 1)));
                let _ = fs::remove_file(path);
                if fs::rename(&temporary, path).is_ok() {
                    return Ok(());
                }
                if attempt == 4 {
                    return Err(error.into());
                }
            }
            Err(error) => return Err(error.into()),
        }
    }
    bail!("could not save {}", path.display())
}
