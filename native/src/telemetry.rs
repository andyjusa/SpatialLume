use std::{collections::BTreeMap, thread};

use chrono::Local;
use nvml_wrapper::{Nvml, enum_wrappers::device::TemperatureSensor};
use serde::Serialize;
use sysinfo::{
    CpuRefreshKind, MINIMUM_CPU_UPDATE_INTERVAL, MemoryRefreshKind, RefreshKind, System,
};

#[derive(Debug, Clone, Serialize)]
pub struct TelemetryDatum {
    pub label: String,
    pub value: String,
    pub unit: String,
}
impl TelemetryDatum {
    fn new(label: &str, value: impl ToString, unit: &str) -> Self {
        Self {
            label: label.into(),
            value: value.to_string(),
            unit: unit.into(),
        }
    }
    pub fn text(&self) -> String {
        if self.unit == "%" || self.unit == "°C" {
            format!("{}{}", self.value, self.unit)
        } else {
            self.value.clone()
        }
    }
}

fn effect_label(name: &str) -> String {
    match name {
        "rainbow-3d" => "PRISM RAINBOW",
        "perlin-3d" => "PERLIN",
        "wave-3d" => "WAVE",
        "radial-3d" => "PULSE",
        "helix-3d" => "HELIX",
        "vortex-3d" => "NOVA VORTEX",
        "plasma-orbs-3d" => "PLASMA ORBS",
        "meteor-shower-3d" => "METEOR SHOWER",
        "voxel-wave-3d" => "VOXEL WAVE",
        "aurora-curtain-3d" => "AURORA CURTAIN",
        "black-hole-3d" => "BLACK HOLE",
        "lightning-3d" => "STORM FLASH",
        "cube-rain-3d" => "CUBE RAIN",
        other => other,
    }
    .to_ascii_uppercase()
}
fn nvidia(nvml: &Option<Nvml>) -> (Option<i32>, Option<i32>, Option<i32>) {
    let Some(nvml) = nvml else {
        return (None, None, None);
    };
    let Ok(device) = nvml.device_by_index(0) else {
        return (None, None, None);
    };
    (
        device
            .temperature(TemperatureSensor::Gpu)
            .ok()
            .map(|value| value as i32),
        device
            .utilization_rates()
            .ok()
            .map(|value| value.gpu as i32),
        device
            .memory_info()
            .ok()
            .map(|value| (value.used / 1024 / 1024) as i32),
    )
}

pub struct TelemetrySampler {
    system: System,
    nvml: Option<Nvml>,
}

impl TelemetrySampler {
    pub fn new() -> Self {
        let mut system = System::new_with_specifics(
            RefreshKind::nothing()
                .with_memory(MemoryRefreshKind::everything())
                .with_cpu(CpuRefreshKind::nothing().with_cpu_usage()),
        );
        system.refresh_cpu_usage();
        thread::sleep(MINIMUM_CPU_UPDATE_INTERVAL);
        system.refresh_cpu_usage();
        system.refresh_memory_specifics(MemoryRefreshKind::everything());
        Self {
            system,
            nvml: Nvml::init().ok(),
        }
    }

    pub fn sample(
        &mut self,
        pump_rpm: i32,
        effect: &str,
        fps: f64,
    ) -> BTreeMap<String, TelemetryDatum> {
        self.system.refresh_cpu_usage();
        self.system
            .refresh_memory_specifics(MemoryRefreshKind::everything());
        let cpu = self.system.global_cpu_usage().round() as i32;
        let memory = if self.system.total_memory() > 0 {
            ((self.system.used_memory() as f64 / self.system.total_memory() as f64) * 100.0).round()
                as i32
        } else {
            0
        };
        let (gpu_temp, gpu_load, gpu_vram) = nvidia(&self.nvml);
        snapshot(
            pump_rpm, effect, fps, cpu, memory, gpu_temp, gpu_load, gpu_vram,
        )
    }
}

impl Default for TelemetrySampler {
    fn default() -> Self {
        Self::new()
    }
}

#[allow(clippy::too_many_arguments)]
fn snapshot(
    pump_rpm: i32,
    effect: &str,
    fps: f64,
    cpu: i32,
    memory: i32,
    gpu_temp: Option<i32>,
    gpu_load: Option<i32>,
    gpu_vram: Option<i32>,
) -> BTreeMap<String, TelemetryDatum> {
    let now = Local::now();
    BTreeMap::from([
        (
            "clock".into(),
            TelemetryDatum::new("TIME", now.format("%H:%M"), ""),
        ),
        (
            "date".into(),
            TelemetryDatum::new("DATE", now.format("%Y.%m.%d"), ""),
        ),
        (
            "pump_rpm".into(),
            TelemetryDatum::new("PUMP", pump_rpm, "RPM"),
        ),
        (
            "effect".into(),
            TelemetryDatum::new("RGB EFFECT", effect_label(effect), ""),
        ),
        ("cpu_load".into(), TelemetryDatum::new("CPU LOAD", cpu, "%")),
        ("memory".into(), TelemetryDatum::new("MEMORY", memory, "%")),
        (
            "gpu_temp".into(),
            TelemetryDatum::new(
                "GPU TEMP",
                gpu_temp.map_or("--".into(), |v| v.to_string()),
                "°C",
            ),
        ),
        (
            "gpu_load".into(),
            TelemetryDatum::new(
                "GPU LOAD",
                gpu_load.map_or("--".into(), |v| v.to_string()),
                "%",
            ),
        ),
        (
            "gpu_vram".into(),
            TelemetryDatum::new(
                "GPU VRAM",
                gpu_vram.map_or("--".into(), |v| v.to_string()),
                "MB",
            ),
        ),
        (
            "controller_fps".into(),
            TelemetryDatum::new("RGB ENGINE", fps.round() as i32, "FPS"),
        ),
    ])
}

pub fn collect(pump_rpm: i32, effect: &str, fps: f64) -> BTreeMap<String, TelemetryDatum> {
    TelemetrySampler::new().sample(pump_rpm, effect, fps)
}
