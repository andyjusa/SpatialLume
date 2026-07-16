use std::f64::consts::TAU;

use crate::model::{EffectSettings, is_spatial_effect};

pub type Rgb = [u8; 3];

#[derive(Debug, Clone, Copy)]
pub struct EffectContext {
    pub width: f64,
    pub height: f64,
    pub time: f64,
}

#[derive(Debug, Clone)]
pub struct EffectEngine {
    pub settings: EffectSettings,
    level: f64,
    primary: Rgb,
    secondary: Rgb,
    background: Rgb,
}

impl EffectEngine {
    pub fn new(settings: &EffectSettings, layout_brightness: i32) -> Self {
        Self {
            settings: settings.clone(),
            level: settings.brightness.clamp(0, 100) as f64
                * layout_brightness.clamp(0, 100) as f64
                / 10_000.0,
            primary: parse_hex(&settings.color1).unwrap_or([240, 0, 255]),
            secondary: parse_hex(&settings.color2).unwrap_or([0, 255, 255]),
            background: parse_hex(&settings.background).unwrap_or([0, 23, 35]),
        }
    }

    pub fn spatial_3d(&self) -> bool {
        is_spatial_effect(&self.settings.name)
    }

    pub fn color_at(&self, x: f64, y: f64, context: EffectContext) -> Rgb {
        let model_x = (x / context.width.max(1.0) - 0.5) * 4.76;
        let model_y = (0.5 - y / context.height.max(1.0)) * 3.55;
        self.color_at_3d(model_x, model_y, 0.0, context)
    }

    pub fn color_at_3d(&self, x: f64, y: f64, z: f64, context: EffectContext) -> Rgb {
        let speed = (self.settings.speed / 12.0).max(0.01);
        let color = match self.settings.name.as_str() {
            "rainbow-3d" => {
                let phase = context.time * speed * TAU;
                let mut axis = [phase.cos(), 0.62 + (phase * 2.0).sin() * 0.28, phase.sin()];
                let length = (axis[0] * axis[0] + axis[1] * axis[1] + axis[2] * axis[2]).sqrt();
                axis.iter_mut().for_each(|value| *value /= length);
                let projection = x * axis[0] + y * axis[1] + z * axis[2];
                let spiral = z.atan2(x) / TAU;
                let hue = projection * 0.16 + spiral * 0.28 - phase / TAU;
                let shimmer = 0.92 + (projection * 3.1 - phase * 2.0).sin() * 0.08;
                hsv_to_rgb(hue.rem_euclid(1.0), 1.0, shimmer)
            }
            "perlin-3d" => {
                let drift = context.time * speed;
                let noise = fractal_noise(
                    x * 0.72 + drift * 0.31,
                    y * 0.72 - drift * 0.19,
                    z * 0.72 + drift * 0.23,
                );
                spatial_mix(self.primary, self.secondary, noise * 0.72 + 0.5)
            }
            "wave-3d" => spatial_mix(
                self.primary,
                self.secondary,
                ((x * 1.65 + y * 0.78 + z * 1.18 - context.time * speed * 6.0).sin() + 1.0) / 2.0,
            ),
            "radial-3d" => {
                let drift = context.time * speed;
                let center = [
                    (drift * 1.4).sin() * 0.38,
                    (drift * 1.1).cos() * 0.24,
                    (drift * 0.9).sin() * 0.32,
                ];
                let radius = ((x - center[0]).powi(2)
                    + ((y - center[1]) * 1.05).powi(2)
                    + ((z - center[2]) * 0.82).powi(2))
                .sqrt();
                spatial_mix(
                    self.primary,
                    self.secondary,
                    ((radius * 3.55 - context.time * speed * 7.0).sin() + 1.0) / 2.0,
                )
            }
            "helix-3d" => {
                let angle = z.atan2(x);
                let radius = (x * x + z * z).sqrt();
                spatial_mix(
                    self.primary,
                    self.secondary,
                    ((angle * 2.0 + y * 2.35 + radius * 0.45 - context.time * speed * 7.0).sin()
                        + 1.0)
                        / 2.0,
                )
            }
            "vortex-3d" => {
                let angle = z.atan2(x);
                let radius = (x * x + z * z).sqrt();
                let phase = context.time * speed;
                let corkscrew = (angle * 3.0 + radius * 2.15 + y * 1.45 - phase * 8.0).sin();
                let shockwave = (radius * 4.2 - y * 0.72 + phase * 4.0).sin();
                spatial_mix(
                    self.primary,
                    self.secondary,
                    (corkscrew + 1.0) * 0.36 + (shockwave + 1.0) * 0.14,
                )
            }
            "plasma-orbs-3d" => {
                let (energy, tone) = plasma_orbs_field(x, y, z, context.time, self.settings.speed);
                mix(
                    self.background,
                    mix(self.primary, self.secondary, tone),
                    energy,
                )
            }
            "meteor-shower-3d" => {
                let (energy, tone) =
                    meteor_shower_field(x, y, z, context.time, self.settings.speed);
                mix(
                    self.background,
                    mix(self.primary, self.secondary, tone),
                    energy,
                )
            }
            "voxel-wave-3d" => {
                let (energy, tone) = voxel_wave_field(x, y, z, context.time, self.settings.speed);
                mix(
                    self.background,
                    mix(self.primary, self.secondary, tone),
                    energy,
                )
            }
            "aurora-curtain-3d" => {
                let (energy, tone) =
                    aurora_curtain_field(x, y, z, context.time, self.settings.speed);
                mix(
                    self.background,
                    mix(self.primary, self.secondary, tone),
                    energy,
                )
            }
            "black-hole-3d" => {
                let (energy, tone) = black_hole_field(x, y, z, context.time, self.settings.speed);
                mix(
                    self.background,
                    mix(self.primary, self.secondary, tone),
                    energy,
                )
            }
            "lightning-3d" => {
                let (core, glow, flash) = lightning_field(
                    x,
                    y,
                    z,
                    context.time,
                    self.settings.speed,
                    self.settings.lightning_rate,
                );
                let bolt = mix(self.secondary, self.primary, core);
                mix(
                    self.background,
                    bolt,
                    (core * 0.94 + glow * 0.42 + flash * 0.006).clamp(0.0, 1.0),
                )
            }
            "cube-rain-3d" => {
                let (energy, tone) = cube_rain_field(
                    x,
                    y,
                    z,
                    context.time,
                    self.settings.speed,
                    self.settings.cube_rate,
                );
                let cube = mix(self.primary, self.secondary, tone);
                mix(self.background, cube, energy)
            }
            _ => self.primary,
        };
        self.scale(color)
    }
    fn scale(&self, color: Rgb) -> Rgb {
        self.scale_level(color, self.level)
    }
    fn scale_level(&self, color: Rgb, extra: f64) -> Rgb {
        color.map(|value| clamp8(value as f64 * extra * self.level))
    }
}

pub fn parse_hex(value: &str) -> anyhow::Result<Rgb> {
    let text = value.strip_prefix('#').unwrap_or(value);
    if text.len() != 6 {
        anyhow::bail!("invalid RGB color: {value}");
    }
    Ok([
        u8::from_str_radix(&text[0..2], 16)?,
        u8::from_str_radix(&text[2..4], 16)?,
        u8::from_str_radix(&text[4..6], 16)?,
    ])
}

pub fn hsv_to_rgb(h: f64, s: f64, v: f64) -> Rgb {
    let h = h.rem_euclid(1.0) * 6.0;
    let i = h.floor() as i32;
    let f = h - i as f64;
    let p = v * (1.0 - s);
    let q = v * (1.0 - s * f);
    let t = v * (1.0 - s * (1.0 - f));
    let (r, g, b) = match i.rem_euclid(6) {
        0 => (v, t, p),
        1 => (q, v, p),
        2 => (p, v, t),
        3 => (p, q, v),
        4 => (t, p, v),
        _ => (v, p, q),
    };
    [clamp8(r * 255.0), clamp8(g * 255.0), clamp8(b * 255.0)]
}

pub fn led_pwm_color(color: Rgb) -> Rgb {
    color.map(|value| {
        let srgb = value as f64 / 255.0;
        let linear = if srgb <= 0.04045 {
            srgb / 12.92
        } else {
            ((srgb + 0.055) / 1.055).powf(2.4)
        };
        clamp8(linear * 255.0)
    })
}

fn clamp8(value: f64) -> u8 {
    value.round().clamp(0.0, 255.0) as u8
}
pub fn mix(a: Rgb, b: Rgb, amount: f64) -> Rgb {
    let t = amount.clamp(0.0, 1.0);
    [
        clamp8(a[0] as f64 * (1.0 - t) + b[0] as f64 * t),
        clamp8(a[1] as f64 * (1.0 - t) + b[1] as f64 * t),
        clamp8(a[2] as f64 * (1.0 - t) + b[2] as f64 * t),
    ]
}
fn spatial_mix(a: Rgb, b: Rgb, value: f64) -> Rgb {
    let t = value.clamp(0.0, 1.0);
    mix(a, b, t * t * (3.0 - 2.0 * t))
}

fn hash_noise(x: i64, y: i64, z: i64) -> f64 {
    let mut n = x.wrapping_mul(0x5205_4075_7f7a_9f31u64 as i64)
        ^ y.wrapping_mul(0x6c8e_9cf5_7093_2bd5u64 as i64)
        ^ z.wrapping_mul(0x1b03_7387_12fa_d5c9u64 as i64);
    n ^= n >> 27;
    n = n.wrapping_mul(0x3C79_AC49_2BA7_B653u64 as i64);
    n ^= n >> 33;
    ((n as u64 & 0xffff_ffff) as f64 / u32::MAX as f64) * 2.0 - 1.0
}

fn fade(t: f64) -> f64 {
    t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
}
fn value_noise(x: f64, y: f64, z: f64) -> f64 {
    let xi = x.floor() as i64;
    let yi = y.floor() as i64;
    let zi = z.floor() as i64;
    let tx = fade(x - xi as f64);
    let ty = fade(y - yi as f64);
    let tz = fade(z - zi as f64);
    let sample = |dx, dy, dz| hash_noise(xi + dx, yi + dy, zi + dz);
    let x00 = sample(0, 0, 0) + (sample(1, 0, 0) - sample(0, 0, 0)) * tx;
    let x10 = sample(0, 1, 0) + (sample(1, 1, 0) - sample(0, 1, 0)) * tx;
    let x01 = sample(0, 0, 1) + (sample(1, 0, 1) - sample(0, 0, 1)) * tx;
    let x11 = sample(0, 1, 1) + (sample(1, 1, 1) - sample(0, 1, 1)) * tx;
    let y0 = x00 + (x10 - x00) * ty;
    let y1 = x01 + (x11 - x01) * ty;
    y0 + (y1 - y0) * tz
}

fn fractal_noise(x: f64, y: f64, z: f64) -> f64 {
    let mut total = 0.0;
    let mut amplitude = 0.58;
    let mut norm = 0.0;
    let mut frequency = 1.0;
    for _ in 0..3 {
        total += value_noise(x * frequency, y * frequency, z * frequency) * amplitude;
        norm += amplitude;
        amplitude *= 0.5;
        frequency *= 2.03;
    }
    total / norm
}

fn plasma_orbs_field(x: f64, y: f64, z: f64, time: f64, speed: f64) -> (f64, f64) {
    let rate = (speed / 12.0).max(0.01);
    let phase = time * rate;
    let mut energy = 0.0;
    let mut tone = 0.5;
    for index in 0..5 {
        let i = index as f64;
        let angle = phase * (0.72 + i * 0.11) + i * 1.256_637;
        let center = [
            (angle * 1.13).sin() * (1.50 + i * 0.08),
            (angle * 0.83 + i * 0.71).cos() * 1.34,
            (angle * 1.37 + i * 0.43).sin() * 0.84,
        ];
        let distance_squared =
            (x - center[0]).powi(2) + (y - center[1]).powi(2) + ((z - center[2]) * 1.15).powi(2);
        let weight = (-distance_squared * 1.72).exp();
        if weight > energy {
            energy = weight;
            let base = if index % 2 == 0 { 0.0 } else { 1.0 };
            tone =
                (base + (distance_squared.sqrt() * 8.0 - phase * 3.0).sin() * 0.12).clamp(0.0, 1.0);
        }
    }
    (energy.clamp(0.0, 1.0), tone)
}

fn meteor_shower_field(x: f64, y: f64, z: f64, time: f64, speed: f64) -> (f64, f64) {
    let travel_rate = 0.22 + speed.clamp(0.0, 20.0) * 0.055;
    let tail = [0.779, 0.608, 0.158];
    let mut energy = 0.0;
    let mut tone = 0.5;
    for index in 0..18_u32 {
        let progress =
            (time * travel_rate + index as f64 / 18.0 + random01(index, 0xC2B2_AE35) * 0.18)
                .fract();
        let head = [
            2.90 - progress * 6.15 + (random01(index, 0x27D4_EB2F) - 0.5) * 0.70,
            2.45 - progress * 4.95 + (random01(index, 0x1656_67B1) - 0.5) * 0.52,
            -1.18 + random01(index, 0x85EB_CA6B) * 2.36 + progress * 0.42,
        ];
        let delta = [x - head[0], y - head[1], z - head[2]];
        let along = delta[0] * tail[0] + delta[1] * tail[1] + delta[2] * tail[2];
        if !(-0.10..=1.65).contains(&along) {
            continue;
        }
        let distance_squared = delta[0] * delta[0] + delta[1] * delta[1] + delta[2] * delta[2];
        let perpendicular_squared = (distance_squared - along * along).max(0.0);
        let weight = (-perpendicular_squared * 38.0).exp() * (-along.max(0.0) * 1.85).exp();
        if weight > energy {
            energy = weight;
            tone = if random01(index, 0x9E37_79B9) < 0.52 {
                0.0
            } else {
                1.0
            };
        }
    }
    (energy.clamp(0.0, 1.0), tone)
}

fn voxel_wave_field(x: f64, y: f64, z: f64, time: f64, speed: f64) -> (f64, f64) {
    let rate = (speed / 12.0).max(0.01);
    let cell_x = ((x + 2.8) / 0.46).floor();
    let cell_y = ((y + 2.2) / 0.46).floor();
    let cell_z = ((z + 1.4) / 0.46).floor();
    let phase = cell_x * 0.67 + cell_y * 0.91 + cell_z * 1.13 - time * rate * 5.0;
    let wave = (phase.sin() + 1.0) * 0.5;
    let tone = if wave > 0.52 { 1.0 } else { 0.0 };
    let energy = 0.32 + 0.68 * (1.0 - (wave - 0.5).abs() * 2.0).clamp(0.0, 1.0);
    (energy, tone)
}

fn aurora_curtain_field(x: f64, y: f64, z: f64, time: f64, speed: f64) -> (f64, f64) {
    let rate = (speed / 12.0).max(0.01);
    let drift = time * rate;
    let noise = (((x * 0.77 + drift * 0.17).sin() * (z * 1.13 - drift * 0.13).cos())
        + (y * 0.61 + x * 0.33 + drift * 0.29).sin() * 0.5)
        / 1.5;
    let ribbon = (x * 1.35 + z * 2.10 + noise * 2.20 - drift * 2.50)
        .sin()
        .max(0.0);
    let vertical = (0.62 + (y * 0.65 + noise).cos() * 0.38).clamp(0.0, 1.0);
    let energy = (0.06 + ribbon.powi(3) * 0.94 * vertical).clamp(0.0, 1.0);
    let tone = ((z * 2.40 + y * 0.45 + drift * 1.70 + noise).sin() * 0.5 + 0.5).clamp(0.0, 1.0);
    (energy, tone)
}

fn black_hole_field(x: f64, y: f64, z: f64, time: f64, speed: f64) -> (f64, f64) {
    let rate = (speed / 12.0).max(0.01);
    let phase = time * rate;
    let center = [
        (phase * 0.47).sin() * 0.28,
        (phase * 0.31).cos() * 0.14,
        (phase * 0.39).sin() * 0.18,
    ];
    let dx = x - center[0];
    let dy = y - center[1];
    let dz = z - center[2];
    let radius = (dx * dx + dz * dz).sqrt();
    let angle = dz.atan2(dx);
    let spiral = (angle * 4.0 - radius * 5.2 - phase * 6.0).sin() * 0.5 + 0.5;
    let disk = (-dy.abs() * 3.4).exp() * (-(radius - 1.02).abs() * 1.65).exp();
    let horizon = ((radius - 0.28) / 0.34).clamp(0.0, 1.0);
    let outer_glow = (-((radius - 1.72) / 0.46).powi(2)).exp() * 0.13;
    let energy = (disk * (0.20 + spiral * 0.80) * horizon + outer_glow).clamp(0.0, 1.0);
    let tone = (spiral * 0.84 + (radius * 0.10).min(0.16)).clamp(0.0, 1.0);
    (energy, tone)
}

fn lightning_center(strike_id: u32) -> [f64; 3] {
    [
        -2.45 + random01(strike_id, 0xB529_7A4D) * 4.90,
        -1.70 + random01(strike_id, 0x68E3_1DA4) * 3.40,
        -1.10 + random01(strike_id, 0x1B56_C4E9) * 2.20,
    ]
}

fn lightning_field(
    x: f64,
    y: f64,
    z: f64,
    time: f64,
    speed: f64,
    lightning_rate: i32,
) -> (f64, f64, f64) {
    let interval = 60.0 / lightning_rate.clamp(6, 120) as f64;
    let clock = time / interval;
    let local_time = clock.fract() * interval;
    let pulse_time = local_time * (0.65 + speed.clamp(0.0, 20.0) * 0.035);
    let strike_id = clock.floor().max(0.0) as u32;
    let center = lightning_center(strike_id);
    let azimuth = random01(strike_id, 0x9E37_79B9) * TAU;
    let elevation = (random01(strike_id, 0x243F_6A88) * 2.0 - 1.0) * 0.90;
    let direction = [
        azimuth.cos() * elevation.cos(),
        elevation.sin(),
        azimuth.sin() * elevation.cos(),
    ];
    let delta = [x - center[0], y - center[1], z - center[2]];
    let along = delta[0] * direction[0] + delta[1] * direction[1] + delta[2] * direction[2];
    let distance_squared = delta[0] * delta[0] + delta[1] * delta[1] + delta[2] * delta[2];
    let perpendicular_squared = (distance_squared - along * along).max(0.0);
    let length = 1.05 + random01(strike_id, 0xB7E1_5163) * 0.55;
    let radius = 0.50 + random01(strike_id, 0xA409_3822) * 0.30;
    let distance = ((along / length).powi(2) + perpendicular_squared / (radius * radius)).sqrt();
    let cloud = (-distance.powi(2) * 1.25).exp();
    let seed = random01(strike_id, 0xDEAD_BEEF);
    let texture = (((delta[0] * 5.7 + delta[1] * 3.1 + seed * 9.0).sin()
        * (delta[2] * 6.3 - delta[1] * 4.4 + seed * 5.0).cos())
        + 1.0)
        * 0.5;
    let patch = cloud * (0.48 + texture * 0.52);
    let flash = (-((pulse_time - 0.045) / 0.026).powi(2)).exp()
        + (-((pulse_time - 0.145) / 0.040).powi(2)).exp() * 0.78
        + (-((pulse_time - 0.285) / 0.055).powi(2)).exp() * 0.30;
    let flash = flash.clamp(0.0, 1.0);
    let core = ((patch * 1.55 - 0.16).max(0.0) * flash).clamp(0.0, 1.0);
    let glow = (cloud * (0.35 + texture * 0.25) * flash).clamp(0.0, 1.0);
    (core, glow, flash)
}

fn random01(index: u32, salt: u32) -> f64 {
    let mut value = index ^ salt;
    value ^= value >> 16;
    value = value.wrapping_mul(0x7FEB_352D);
    value ^= value >> 15;
    value = value.wrapping_mul(0x846C_A68B);
    value ^= value >> 16;
    value as f64 / u32::MAX as f64
}

fn cube_rain_tone(index: u32) -> f64 {
    if random01(index, 0xDEAD_BEEF) < 0.5 {
        0.0
    } else {
        1.0
    }
}

fn cube_rain_fall_scale(speed: f64) -> f64 {
    0.70 + speed.clamp(0.0, 20.0) * 0.09
}

fn cube_rain_field(x: f64, y: f64, z: f64, time: f64, speed: f64, cube_rate: i32) -> (f64, f64) {
    const LOOP_SECONDS: f64 = 4.0;
    let spawn_rate = cube_rate.clamp(10, 200) as f64;
    let cubes_per_loop = (spawn_rate * LOOP_SECONDS) as u32;
    let local_time = time.rem_euclid(LOOP_SECONDS);
    let fall_scale = cube_rain_fall_scale(speed);
    let mut energy = 0.0;
    let mut dominant_tone = 0.5;
    for index in 0..cubes_per_loop {
        let spawn_time = index as f64 / spawn_rate;
        let age = (local_time - spawn_time).rem_euclid(LOOP_SECONDS);
        if age > 3.15 {
            continue;
        }
        let cube_x = -2.60 + random01(index, 0xA341_316C) * 5.20;
        let cube_z = -1.20 + random01(index, 0xC801_3EA4) * 2.40;
        let start_y = 2.55 + random01(index, 0xAD90_777D) * 0.42;
        let fall_speed = (1.30 + random01(index, 0x7E95_761E) * 0.60) * fall_scale;
        let cube_y = start_y - age * fall_speed - age * age * 0.16;
        if cube_y < -2.48 {
            continue;
        }
        let size_x = 0.055 + random01(index, 0x9E37_79B9) * 0.15;
        let size_y = 0.055 + random01(index, 0x243F_6A88) * 0.20;
        let size_z = 0.055 + random01(index, 0xB7E1_5163) * 0.15;
        let dx = ((x - cube_x).abs() - size_x * 1.7).max(0.0);
        let dy = ((y - cube_y).abs() - size_y * 1.7).max(0.0);
        let dz = ((z - cube_z).abs() - size_z * 1.7).max(0.0);
        let distance = (dx * dx + dy * dy + dz * dz).sqrt();
        let fade_in = (age / 0.10).clamp(0.0, 1.0);
        let fade_out = ((3.15 - age) / 0.35).clamp(0.0, 1.0);
        let weight =
            ((-distance * 11.0).exp() * 0.95 + (-distance * 3.5).exp() * 0.05) * fade_in * fade_out;
        if weight > energy {
            energy = weight;
            dominant_tone = cube_rain_tone(index);
        }
    }
    (energy.clamp(0.0, 1.0), dominant_tone)
}

pub fn animation_timing(settings: &EffectSettings) -> (usize, u8) {
    if settings.name == "lightning-3d" {
        let interval = 60.0 / settings.lightning_rate.clamp(6, 120) as f64;
        let frames = (interval * 20.0).round().clamp(10.0, 200.0) as usize;
        return (frames, 50);
    }
    let speed = (settings.speed / 12.0).max(0.01);
    let period = match settings.name.as_str() {
        "rainbow-3d" => Some(1.0 / speed),
        "helix-3d" => Some(TAU / (speed * 7.0)),
        "vortex-3d" => Some(TAU / (speed * 4.0)),
        "plasma-orbs-3d" => Some(TAU / (speed * 4.0)),
        "meteor-shower-3d" => Some(1.0 / (0.22 + settings.speed.clamp(0.0, 20.0) * 0.055)),
        "voxel-wave-3d" => Some(TAU / (speed * 5.0)),
        "aurora-curtain-3d" => Some(TAU / (speed * 2.5)),
        "black-hole-3d" => Some(TAU / (speed * 6.0)),
        "wave-3d" => Some(TAU / (speed * 6.0)),
        "radial-3d" => Some(TAU / (speed * 7.0)),
        "cube-rain-3d" => Some(4.0),
        _ => None,
    };
    let Some(period) = period else {
        return (60, 50);
    };
    let frames = (period * 1000.0 / 50.0).round().clamp(16.0, 120.0) as usize;
    let interval = (period * 1000.0 / frames as f64).round().clamp(50.0, 255.0) as u8;
    (frames, interval)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn vortex_varies_in_3d_and_time() {
        let effect = EffectEngine::new(
            &EffectSettings {
                name: "vortex-3d".into(),
                ..Default::default()
            },
            100,
        );
        let c = EffectContext {
            width: 320.0,
            height: 200.0,
            time: 1.0,
        };
        assert_ne!(
            effect.color_at_3d(0.0, 0.0, 0.0, c),
            effect.color_at_3d(1.0, 0.5, 0.8, c)
        );
    }
    #[test]
    fn preloaded_vortex_is_20fps() {
        let (frames, interval) = animation_timing(&EffectSettings {
            name: "vortex-3d".into(),
            speed: 9.0,
            ..Default::default()
        });
        assert_eq!((frames, interval), (42, 50));
    }

    #[test]
    fn prism_rainbow_varies_across_xyz_and_loops_at_20fps() {
        let settings = EffectSettings {
            name: "rainbow-3d".into(),
            speed: 6.0,
            ..Default::default()
        };
        let effect = EffectEngine::new(&settings, 100);
        let context = EffectContext {
            width: 320.0,
            height: 200.0,
            time: 0.35,
        };
        assert_ne!(
            effect.color_at_3d(-1.8, 1.2, -0.7, context),
            effect.color_at_3d(1.6, -1.0, 0.9, context)
        );
        assert_ne!(
            effect.color_at_3d(0.4, 0.2, 0.7, context),
            effect.color_at_3d(
                0.4,
                0.2,
                0.7,
                EffectContext {
                    time: 0.7,
                    ..context
                }
            )
        );
        assert_eq!(animation_timing(&settings), (40, 50));
    }

    #[test]
    fn led_pwm_curve_preserves_endpoints_and_restores_shadow_range() {
        assert_eq!(led_pwm_color([0, 0, 0]), [0, 0, 0]);
        assert_eq!(led_pwm_color([255, 255, 255]), [255, 255, 255]);
        assert_eq!(led_pwm_color([128, 64, 255]), [55, 13, 255]);
    }

    #[test]
    fn lightning_strikes_and_fades() {
        let effect = EffectEngine::new(
            &EffectSettings {
                name: "lightning-3d".into(),
                color1: "#FFFFFF".into(),
                color2: "#C8D8F0".into(),
                background: "#000104".into(),
                speed: 10.0,
                brightness: 100,
                ..Default::default()
            },
            100,
        );
        let center = lightning_center(0);
        let bright = effect.color_at_3d(
            center[0],
            center[1],
            center[2],
            EffectContext {
                width: 320.0,
                height: 200.0,
                time: 0.05,
            },
        );
        let dark = effect.color_at_3d(
            center[0],
            center[1],
            center[2],
            EffectContext {
                width: 320.0,
                height: 200.0,
                time: 0.75,
            },
        );
        assert!(
            bright.iter().map(|value| *value as u32).sum::<u32>()
                > dark.iter().map(|value| *value as u32).sum::<u32>()
        );
        assert_ne!(lightning_center(0), lightning_center(1));
        let (normal_frames, interval) = animation_timing(&EffectSettings {
            name: "lightning-3d".into(),
            lightning_rate: 60,
            ..Default::default()
        });
        assert_eq!((normal_frames, interval), (20, 50));
        assert_eq!(
            animation_timing(&EffectSettings {
                name: "lightning-3d".into(),
                lightning_rate: 6,
                ..Default::default()
            }),
            (200, 50)
        );
    }

    #[test]
    fn cube_rain_spawns_one_hundred_per_second_loop() {
        let (frames, interval) = animation_timing(&EffectSettings {
            name: "cube-rain-3d".into(),
            speed: 8.0,
            ..Default::default()
        });
        assert_eq!((frames, interval), (80, 50));
        let near = cube_rain_field(
            -2.60 + random01(0, 0xA341_316C) * 5.20,
            2.60,
            -1.20 + random01(0, 0xC801_3EA4) * 2.40,
            0.05,
            8.0,
            100,
        )
        .0;
        let far = cube_rain_field(8.0, 8.0, 8.0, 0.05, 8.0, 100).0;
        assert!(near > far);
        assert!((0..400).any(|index| cube_rain_tone(index) == 0.0));
        assert!((0..400).any(|index| cube_rain_tone(index) == 1.0));
        assert!(cube_rain_fall_scale(20.0) / cube_rain_fall_scale(0.0) > 3.5);
    }
}
