use std::{
    collections::{BTreeMap, HashMap, VecDeque},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc,
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use anyhow::{Context, Result, anyhow, bail};
use hidapi::HidApi;
use image::DynamicImage;
use parking_lot::{Mutex, RwLock};
use rayon::prelude::*;
use serde::Serialize;
use serde_json::{Value, json};
use spin_sleep::SpinSleeper;
use tokio::sync::oneshot;

use crate::{
    devices::{AsusAura, Hydroshift, Nollie16, ThermalrightLcd, usb_count},
    effects::{EffectContext, EffectEngine, animation_timing},
    lcd::{apply_led_border, load_custom, render_dashboard},
    logitech::{
        G502_POSITIONS, G502_ZONES, G715_POSITIONS, G715_ZONES, LogitechDevice, enumerate_pairs,
        open_devices,
    },
    model::{EffectSettings, LayoutSnapshot, LcdProfile, PersistentState},
    scene::{find_device, render_component, render_device_zones, render_nollie_channels},
    telemetry::{TelemetryDatum, TelemetrySampler, collect},
};

pub type SharedState = Arc<RwLock<PersistentState>>;

#[derive(Debug, Clone, Serialize)]
pub struct ProbeResult {
    pub backend: String,
    pub connected: bool,
    pub count: usize,
    pub detail: String,
}

impl ProbeResult {
    fn new(backend: &str, count: usize) -> Self {
        Self {
            backend: backend.into(),
            connected: count > 0,
            count,
            detail: if count > 0 { "detected" } else { "not found" }.into(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct HardwareRuntimeStatus {
    pub running: bool,
    pub last_error: Option<String>,
    pub hydro_rgb_error: Option<String>,
    pub logitech_probe_error: Option<String>,
    pub logitech_rgb_error: Option<String>,
    pub logitech_mapped: Vec<String>,
    pub frames_rendered: u64,
    pub target_fps: f64,
    pub measured_fps: f64,
    pub probe: BTreeMap<String, ProbeResult>,
    pub thermal_last_refresh: Option<f64>,
    pub hydro_last_refresh: Option<f64>,
    pub thermal_lcd_error: Option<String>,
    pub hydro_lcd_error: Option<String>,
    pub hydro_target_fps: f64,
    pub hydro_measured_fps: f64,
    pub hydro_cached_frames: usize,
    pub hydro_frames_sent: u64,
    pub thermal_last_frame_bytes: usize,
    pub thermal_frames_sent: u64,
    pub thermal_target_fps: f64,
    pub thermal_measured_fps: f64,
    pub thermal_cached_frames: usize,
    pub hydro_ring_frames: usize,
    pub hydro_ring_interval_ms: u8,
}

impl Default for HardwareRuntimeStatus {
    fn default() -> Self {
        Self {
            running: false,
            last_error: None,
            hydro_rgb_error: None,
            logitech_probe_error: None,
            logitech_rgb_error: None,
            logitech_mapped: Vec::new(),
            frames_rendered: 0,
            target_fps: 20.0,
            measured_fps: 0.0,
            probe: BTreeMap::new(),
            thermal_last_refresh: None,
            hydro_last_refresh: None,
            thermal_lcd_error: None,
            hydro_lcd_error: None,
            hydro_target_fps: 20.0,
            hydro_measured_fps: 0.0,
            hydro_cached_frames: 0,
            hydro_frames_sent: 0,
            thermal_last_frame_bytes: 0,
            thermal_frames_sent: 0,
            thermal_target_fps: 20.0,
            thermal_measured_fps: 0.0,
            thermal_cached_frames: 0,
            hydro_ring_frames: 0,
            hydro_ring_interval_ms: 0,
        }
    }
}

enum HardwareCommand {
    Takeover(oneshot::Sender<std::result::Result<Value, String>>),
    Release(oneshot::Sender<std::result::Result<Value, String>>),
    RefreshLcd(String, oneshot::Sender<std::result::Result<Value, String>>),
    ApplyControls(oneshot::Sender<std::result::Result<Value, String>>),
    RingChanged(oneshot::Sender<std::result::Result<Value, String>>),
    Probe(oneshot::Sender<std::result::Result<Value, String>>),
}

#[derive(Clone)]
pub struct HardwareController {
    tx: mpsc::Sender<HardwareCommand>,
    status: Arc<RwLock<HardwareRuntimeStatus>>,
}

impl HardwareController {
    pub fn new(state: SharedState, project_root: PathBuf, fps: f64) -> Self {
        let (tx, rx) = mpsc::channel();
        let status = Arc::new(RwLock::new(HardwareRuntimeStatus {
            target_fps: fps,
            ..Default::default()
        }));
        let worker_status = status.clone();
        thread::Builder::new()
            .name("signalrgb-for-me-rust-hardware".into())
            .spawn(move || HardwareWorker::new(state, project_root, fps, worker_status).run(rx))
            .expect("hardware worker starts");
        Self { tx, status }
    }

    pub fn snapshot(&self) -> HardwareRuntimeStatus {
        self.status.read().clone()
    }

    async fn request(
        &self,
        command: impl FnOnce(oneshot::Sender<std::result::Result<Value, String>>) -> HardwareCommand,
    ) -> std::result::Result<Value, String> {
        let (tx, rx) = oneshot::channel();
        self.tx
            .send(command(tx))
            .map_err(|_| "hardware worker stopped".to_string())?;
        rx.await
            .map_err(|_| "hardware worker dropped response".to_string())?
    }

    pub async fn takeover(&self) -> std::result::Result<Value, String> {
        self.request(HardwareCommand::Takeover).await
    }
    pub async fn release(&self) -> std::result::Result<Value, String> {
        self.request(HardwareCommand::Release).await
    }
    pub async fn refresh_lcd(&self, target: String) -> std::result::Result<Value, String> {
        self.request(|tx| HardwareCommand::RefreshLcd(target, tx))
            .await
    }
    pub async fn apply_controls(&self) -> std::result::Result<Value, String> {
        self.request(HardwareCommand::ApplyControls).await
    }
    pub async fn ring_changed(&self) -> std::result::Result<Value, String> {
        self.request(HardwareCommand::RingChanged).await
    }
    pub async fn probe(&self) -> std::result::Result<Value, String> {
        self.request(HardwareCommand::Probe).await
    }
}

struct DeviceBundle {
    _case: CaseController,
    thermal: ThermalrightOutput,
    hydro: HydroshiftOutput,
    logitech: HashMap<String, LogitechDevice>,
}

const THERMAL_FPS: f64 = 20.0;
const THERMAL_BATCH_FRAMES: usize = 20;
const THERMAL_QUEUE_TARGET: usize = 40;
const HYDRO_FPS: f64 = 20.0;
const HYDRO_BATCH_FRAMES: usize = 20;
const HYDRO_QUEUE_TARGET: usize = 40;

struct ThermalFrameScene {
    layout: LayoutSnapshot,
    settings: EffectSettings,
    profile: LcdProfile,
    telemetry: BTreeMap<String, TelemetryDatum>,
    custom: Option<DynamicImage>,
    rotation: i32,
}

impl ThermalFrameScene {
    fn encode(&self, time: f64) -> Result<Vec<u8>> {
        let effect = EffectEngine::new(&self.settings, self.layout.brightness);
        let context = EffectContext {
            width: self.layout.canvas_width as f64,
            height: self.layout.canvas_height as f64,
            time,
        };
        let border = render_component(&self.layout, "tl-m10-lcd-border", &effect, context)?;
        let image = if let Some(custom) = &self.custom {
            apply_led_border(custom.clone(), &border, false)
        } else {
            render_dashboard(
                ThermalrightLcd::WIDTH,
                ThermalrightLcd::HEIGHT,
                &effect,
                context,
                &self.profile,
                &self.telemetry,
                false,
                Some(&border),
            )?
        };
        ThermalrightLcd::encode_jpeg(&image, self.rotation, 88)
    }
}

fn thermal_signature(state: &SharedState) -> Result<String> {
    let state = state.read();
    let profile = state
        .lcd_profiles
        .get("thermalright")
        .context("TL-M10 LCD profile missing")?;
    let path = state.lcd_image_path("thermalright");
    let modified = path
        .metadata()
        .and_then(|value| value.modified())
        .ok()
        .and_then(|value| value.duration_since(UNIX_EPOCH).ok())
        .map(|value| value.as_millis());
    serde_json::to_string(&(
        &state.effect,
        profile,
        state.controls.thermalright_rotation,
        state.layout.brightness,
        state.layout.canvas_width,
        state.layout.canvas_height,
        state
            .layout
            .components
            .iter()
            .find(|item| item.id == "tl-m10-lcd-border")
            .map(|item| (&item.transform, &item.led_mapping)),
        modified,
    ))
    .map_err(Into::into)
}

fn thermal_scene(
    state: &SharedState,
    telemetry: &Arc<RwLock<BTreeMap<String, TelemetryDatum>>>,
) -> Result<ThermalFrameScene> {
    let state = state.read();
    let layout = state.layout.clone();
    let settings = state.effect.clone();
    let profile = state
        .lcd_profiles
        .get("thermalright")
        .context("TL-M10 LCD profile missing")?
        .clone();
    let rotation = state.controls.thermalright_rotation;
    let path = state.lcd_image_path("thermalright");
    drop(state);
    Ok(ThermalFrameScene {
        layout,
        settings,
        profile,
        telemetry: telemetry.read().clone(),
        custom: load_custom(
            &path,
            false,
            ThermalrightLcd::WIDTH,
            ThermalrightLcd::HEIGHT,
        ),
        rotation,
    })
}

fn spawn_thermal_renderer(
    state: SharedState,
    telemetry: Arc<RwLock<BTreeMap<String, TelemetryDatum>>>,
    frames: Arc<Mutex<VecDeque<Vec<u8>>>>,
    live: Arc<AtomicBool>,
    effect_started: Arc<RwLock<Instant>>,
    error: Arc<RwLock<Option<String>>>,
) {
    thread::Builder::new()
        .name("signalrgb-for-me-rust-tl-render".into())
        .spawn(move || {
            let mut signature = String::new();
            let mut next_time = 0.0;
            loop {
                if !live.load(Ordering::Relaxed) {
                    frames.lock().clear();
                    signature.clear();
                    thread::sleep(Duration::from_millis(100));
                    continue;
                }
                let current_signature = match thermal_signature(&state) {
                    Ok(value) => value,
                    Err(reason) => {
                        *error.write() = Some(reason.to_string());
                        thread::sleep(Duration::from_millis(100));
                        continue;
                    }
                };
                if signature != current_signature {
                    frames.lock().clear();
                    signature = current_signature;
                    next_time = effect_started.read().elapsed().as_secs_f64();
                }
                if frames.lock().len() >= THERMAL_QUEUE_TARGET {
                    thread::sleep(Duration::from_millis(20));
                    continue;
                }
                let scene = match thermal_scene(&state, &telemetry) {
                    Ok(value) => value,
                    Err(reason) => {
                        *error.write() = Some(reason.to_string());
                        thread::sleep(Duration::from_millis(100));
                        continue;
                    }
                };
                if frames.lock().is_empty() {
                    next_time = next_time.max(effect_started.read().elapsed().as_secs_f64());
                }
                let batch_start = next_time;
                let rendered: Result<Vec<Vec<u8>>> = (0..THERMAL_BATCH_FRAMES)
                    .into_par_iter()
                    .map(|index| scene.encode(batch_start + index as f64 / THERMAL_FPS))
                    .collect();
                match rendered {
                    Ok(rendered) => {
                        if thermal_signature(&state).is_ok_and(|value| value == signature) {
                            frames.lock().extend(rendered);
                            next_time += THERMAL_BATCH_FRAMES as f64 / THERMAL_FPS;
                            *error.write() = None;
                        }
                    }
                    Err(reason) => {
                        *error.write() = Some(reason.to_string());
                        thread::sleep(Duration::from_millis(100));
                    }
                }
            }
        })
        .expect("TL-M10 frame renderer starts");
}

struct HydroFrameScene {
    layout: LayoutSnapshot,
    settings: EffectSettings,
    profile: LcdProfile,
    telemetry: BTreeMap<String, TelemetryDatum>,
    custom: Option<DynamicImage>,
}

impl HydroFrameScene {
    fn encode(&self, time: f64) -> Result<Vec<u8>> {
        let effect = EffectEngine::new(&self.settings, self.layout.brightness);
        let context = EffectContext {
            width: self.layout.canvas_width as f64,
            height: self.layout.canvas_height as f64,
            time,
        };
        let border = render_component(&self.layout, "hydroshift-ii-led-ring", &effect, context)?;
        let image = if let Some(custom) = &self.custom {
            apply_led_border(custom.clone(), &border, true)
        } else {
            render_dashboard(
                480,
                480,
                &effect,
                context,
                &self.profile,
                &self.telemetry,
                true,
                Some(&border),
            )?
        };
        Hydroshift::encode_jpeg(&image)
    }
}

fn hydro_signature(state: &SharedState) -> Result<String> {
    let state = state.read();
    let profile = state
        .lcd_profiles
        .get("hydroshift")
        .context("HydroShift LCD profile missing")?;
    let path = state.lcd_image_path("hydroshift");
    let modified = path
        .metadata()
        .and_then(|value| value.modified())
        .ok()
        .and_then(|value| value.duration_since(UNIX_EPOCH).ok())
        .map(|value| value.as_millis());
    serde_json::to_string(&(
        &state.effect,
        profile,
        state.layout.brightness,
        state.layout.canvas_width,
        state.layout.canvas_height,
        state
            .layout
            .components
            .iter()
            .find(|item| item.id == "hydroshift-ii-led-ring")
            .map(|item| (&item.transform, &item.led_mapping)),
        modified,
    ))
    .map_err(Into::into)
}

fn hydro_scene(
    state: &SharedState,
    telemetry: &Arc<RwLock<BTreeMap<String, TelemetryDatum>>>,
) -> Result<HydroFrameScene> {
    let state = state.read();
    let layout = state.layout.clone();
    let settings = state.effect.clone();
    let profile = state
        .lcd_profiles
        .get("hydroshift")
        .context("HydroShift LCD profile missing")?
        .clone();
    let path = state.lcd_image_path("hydroshift");
    drop(state);
    Ok(HydroFrameScene {
        layout,
        settings,
        profile,
        telemetry: telemetry.read().clone(),
        custom: load_custom(&path, true, 480, 480),
    })
}

fn spawn_hydro_renderer(
    state: SharedState,
    telemetry: Arc<RwLock<BTreeMap<String, TelemetryDatum>>>,
    frames: Arc<Mutex<VecDeque<Vec<u8>>>>,
    live: Arc<AtomicBool>,
    effect_started: Arc<RwLock<Instant>>,
    error: Arc<RwLock<Option<String>>>,
) {
    thread::Builder::new()
        .name("signalrgb-for-me-rust-hydro-render".into())
        .spawn(move || {
            let mut signature = String::new();
            let mut next_time = 0.0;
            loop {
                if !live.load(Ordering::Relaxed) {
                    frames.lock().clear();
                    signature.clear();
                    thread::sleep(Duration::from_millis(100));
                    continue;
                }
                let current_signature = match hydro_signature(&state) {
                    Ok(value) => value,
                    Err(reason) => {
                        *error.write() = Some(reason.to_string());
                        thread::sleep(Duration::from_millis(100));
                        continue;
                    }
                };
                if signature != current_signature {
                    frames.lock().clear();
                    signature = current_signature;
                    next_time = effect_started.read().elapsed().as_secs_f64();
                }
                if frames.lock().len() >= HYDRO_QUEUE_TARGET {
                    thread::sleep(Duration::from_millis(20));
                    continue;
                }
                let scene = match hydro_scene(&state, &telemetry) {
                    Ok(value) => value,
                    Err(reason) => {
                        *error.write() = Some(reason.to_string());
                        thread::sleep(Duration::from_millis(100));
                        continue;
                    }
                };
                if frames.lock().is_empty() {
                    next_time = next_time.max(effect_started.read().elapsed().as_secs_f64());
                }
                let batch_start = next_time;
                let rendered: Result<Vec<Vec<u8>>> = (0..HYDRO_BATCH_FRAMES)
                    .into_par_iter()
                    .map(|index| scene.encode(batch_start + index as f64 / HYDRO_FPS))
                    .collect();
                match rendered {
                    Ok(rendered) => {
                        if hydro_signature(&state).is_ok_and(|value| value == signature) {
                            frames.lock().extend(rendered);
                            next_time += HYDRO_BATCH_FRAMES as f64 / HYDRO_FPS;
                            *error.write() = None;
                        }
                    }
                    Err(reason) => {
                        *error.write() = Some(reason.to_string());
                        thread::sleep(Duration::from_millis(100));
                    }
                }
            }
        })
        .expect("HydroShift frame renderer starts");
}

enum ThermalOutputCommand {
    Send(Vec<u8>, mpsc::Sender<std::result::Result<(), String>>),
    Stop,
}

struct ThermalrightOutput {
    tx: mpsc::Sender<ThermalOutputCommand>,
    thread: Option<JoinHandle<()>>,
}

impl ThermalrightOutput {
    fn new(
        mut device: ThermalrightLcd,
        frames: Arc<Mutex<VecDeque<Vec<u8>>>>,
        status: Arc<RwLock<HardwareRuntimeStatus>>,
        render_error: Arc<RwLock<Option<String>>>,
    ) -> Self {
        let (tx, rx) = mpsc::channel();
        let thread = thread::Builder::new()
            .name("signalrgb-for-me-rust-tl-output".into())
            .spawn(move || {
                let interval = Duration::from_millis(50);
                let sleeper = SpinSleeper::new(1_000_000);
                let mut deadline = Instant::now();
                let mut ready = false;
                let mut frame_times = VecDeque::new();
                loop {
                    while let Ok(command) = rx.try_recv() {
                        match command {
                            ThermalOutputCommand::Send(jpeg, response) => {
                                let result = device.send_jpeg(&jpeg).map_err(|e| e.to_string());
                                if result.is_ok() {
                                    ready = true;
                                    deadline = Instant::now() + interval;
                                    record_thermal_status(
                                        &status,
                                        &mut frame_times,
                                        &device,
                                        frames.lock().len(),
                                    );
                                }
                                let _ = response.send(result);
                            }
                            ThermalOutputCommand::Stop => return,
                        }
                    }
                    if !ready {
                        match rx.recv_timeout(Duration::from_millis(100)) {
                            Ok(ThermalOutputCommand::Send(jpeg, response)) => {
                                let result = device.send_jpeg(&jpeg).map_err(|e| e.to_string());
                                if result.is_ok() {
                                    ready = true;
                                    deadline = Instant::now() + interval;
                                    record_thermal_status(
                                        &status,
                                        &mut frame_times,
                                        &device,
                                        frames.lock().len(),
                                    );
                                }
                                let _ = response.send(result);
                            }
                            Ok(ThermalOutputCommand::Stop)
                            | Err(mpsc::RecvTimeoutError::Disconnected) => return,
                            Err(mpsc::RecvTimeoutError::Timeout) => continue,
                        }
                    }
                    let now = Instant::now();
                    if now >= deadline {
                        let (frame, cached) = {
                            let mut frames = frames.lock();
                            let frame = frames.pop_front();
                            (frame, frames.len())
                        };
                        let result = if let Some(frame) = frame {
                            device.send_jpeg(&frame)
                        } else {
                            device.resend_last()
                        };
                        match result {
                            Ok(()) => {
                                record_thermal_status(&status, &mut frame_times, &device, cached);
                                if cached == 0
                                    && let Some(reason) = render_error.read().clone()
                                {
                                    status.write().thermal_lcd_error = Some(reason);
                                }
                            }
                            Err(reason) => {
                                status.write().thermal_lcd_error = Some(reason.to_string());
                            }
                        }
                        deadline += interval;
                        while deadline <= Instant::now() {
                            deadline += interval;
                        }
                    }
                    sleeper.sleep(deadline.saturating_duration_since(Instant::now()));
                }
            })
            .expect("TL-M10 output worker starts");
        Self {
            tx,
            thread: Some(thread),
        }
    }

    fn send_image(&self, image: &DynamicImage, rotation: i32) -> Result<()> {
        let jpeg = ThermalrightLcd::encode_jpeg(image, rotation, 88)?;
        let (tx, rx) = mpsc::channel();
        self.tx
            .send(ThermalOutputCommand::Send(jpeg, tx))
            .map_err(|_| anyhow!("TL-M10 output worker stopped"))?;
        rx.recv_timeout(Duration::from_secs(5))
            .map_err(|_| anyhow!("TL-M10 output worker timed out"))?
            .map_err(|reason| anyhow!(reason))
    }
}

impl Drop for ThermalrightOutput {
    fn drop(&mut self) {
        let _ = self.tx.send(ThermalOutputCommand::Stop);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn record_thermal_status(
    status: &Arc<RwLock<HardwareRuntimeStatus>>,
    frame_times: &mut VecDeque<Instant>,
    device: &ThermalrightLcd,
    cached: usize,
) {
    let now = Instant::now();
    frame_times.push_back(now);
    while frame_times
        .front()
        .is_some_and(|value| now.duration_since(*value) > Duration::from_secs(2))
    {
        frame_times.pop_front();
    }
    let measured = if frame_times.len() > 1 {
        (frame_times.len() - 1) as f64
            / now
                .duration_since(*frame_times.front().unwrap())
                .as_secs_f64()
    } else {
        0.0
    };
    let mut status = status.write();
    status.thermal_last_refresh = Some(unix_time());
    status.thermal_lcd_error = None;
    status.thermal_last_frame_bytes = device.last_frame_bytes;
    status.thermal_frames_sent = device.frames_sent;
    status.thermal_measured_fps = measured;
    status.thermal_cached_frames = cached;
}

struct HydroshiftOutput {
    device: Arc<Mutex<Hydroshift>>,
    ready: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
    last_frame: Arc<RwLock<Vec<u8>>>,
    frames_sent: Arc<AtomicU64>,
    status: Arc<RwLock<HardwareRuntimeStatus>>,
    thread: Option<JoinHandle<()>>,
}

impl HydroshiftOutput {
    fn new(
        device: Hydroshift,
        frames: Arc<Mutex<VecDeque<Vec<u8>>>>,
        status: Arc<RwLock<HardwareRuntimeStatus>>,
        render_error: Arc<RwLock<Option<String>>>,
    ) -> Self {
        let device = Arc::new(Mutex::new(device));
        let ready = Arc::new(AtomicBool::new(false));
        let stop = Arc::new(AtomicBool::new(false));
        let last_frame = Arc::new(RwLock::new(Vec::new()));
        let frames_sent = Arc::new(AtomicU64::new(0));
        let output_device = device.clone();
        let output_ready = ready.clone();
        let output_stop = stop.clone();
        let output_last = last_frame.clone();
        let output_count = frames_sent.clone();
        let output_status = status.clone();
        let thread = thread::Builder::new()
            .name("signalrgb-for-me-rust-hydro-output".into())
            .spawn(move || {
                let interval = Duration::from_millis(50);
                let sleeper = SpinSleeper::new(1_000_000);
                let mut deadline = Instant::now();
                let mut frame_times = VecDeque::new();
                while !output_stop.load(Ordering::Relaxed) {
                    if !output_ready.load(Ordering::Relaxed) {
                        thread::sleep(Duration::from_millis(10));
                        deadline = Instant::now() + interval;
                        continue;
                    }
                    let now = Instant::now();
                    if now >= deadline {
                        let (frame, cached) = {
                            let mut frames = frames.lock();
                            let frame = frames.pop_front();
                            (frame, frames.len())
                        };
                        let frame = if let Some(frame) = frame {
                            *output_last.write() = frame.clone();
                            frame
                        } else {
                            output_last.read().clone()
                        };
                        if !frame.is_empty() {
                            match output_device.lock().send_jpeg(&frame) {
                                Ok(_) => {
                                    let sent = output_count.fetch_add(1, Ordering::Relaxed) + 1;
                                    record_hydro_status(
                                        &output_status,
                                        &mut frame_times,
                                        sent,
                                        cached,
                                    );
                                    if cached == 0
                                        && let Some(reason) = render_error.read().clone()
                                    {
                                        output_status.write().hydro_lcd_error = Some(reason);
                                    }
                                }
                                Err(reason) => {
                                    output_status.write().hydro_lcd_error =
                                        Some(reason.to_string());
                                }
                            }
                        }
                        deadline += interval;
                        while deadline <= Instant::now() {
                            deadline += interval;
                        }
                    }
                    sleeper.sleep(deadline.saturating_duration_since(Instant::now()));
                }
            })
            .expect("HydroShift output worker starts");
        Self {
            device,
            ready,
            stop,
            last_frame,
            frames_sent,
            status,
            thread: Some(thread),
        }
    }

    fn send_image(&self, image: &DynamicImage) -> Result<Vec<u8>> {
        let jpeg = Hydroshift::encode_jpeg(image)?;
        let response = self.device.lock().send_jpeg(&jpeg)?;
        *self.last_frame.write() = jpeg;
        self.ready.store(true, Ordering::Relaxed);
        let sent = self.frames_sent.fetch_add(1, Ordering::Relaxed) + 1;
        let mut status = self.status.write();
        status.hydro_last_refresh = Some(unix_time());
        status.hydro_lcd_error = None;
        status.hydro_frames_sent = sent;
        Ok(response)
    }

    fn send_rgb_frames(&self, frames: &[Vec<crate::effects::Rgb>], interval: u8) -> Result<()> {
        self.device.lock().send_rgb_frames(frames, interval)
    }

    fn set_rainbow(&self) -> Result<()> {
        self.device.lock().set_rainbow()
    }

    fn set_brightness(&self, value: i32) -> Result<()> {
        self.device.lock().set_brightness(value)
    }

    fn set_rotation(&self, value: i32) -> Result<()> {
        self.device.lock().set_rotation(value)
    }

    fn set_pump(&self, rpm: i32) -> Result<()> {
        self.device.lock().set_pump(rpm)
    }
}

impl Drop for HydroshiftOutput {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn record_hydro_status(
    status: &Arc<RwLock<HardwareRuntimeStatus>>,
    frame_times: &mut VecDeque<Instant>,
    sent: u64,
    cached: usize,
) {
    let now = Instant::now();
    frame_times.push_back(now);
    while frame_times
        .front()
        .is_some_and(|value| now.duration_since(*value) > Duration::from_secs(2))
    {
        frame_times.pop_front();
    }
    let measured = if frame_times.len() > 1 {
        (frame_times.len() - 1) as f64
            / now
                .duration_since(*frame_times.front().unwrap())
                .as_secs_f64()
    } else {
        0.0
    };
    let mut status = status.write();
    status.hydro_last_refresh = Some(unix_time());
    status.hydro_lcd_error = None;
    status.hydro_frames_sent = sent;
    status.hydro_measured_fps = measured;
    status.hydro_cached_frames = cached;
}

struct CaseController {
    stops: Vec<mpsc::Sender<()>>,
    threads: Vec<JoinHandle<()>>,
}

impl CaseController {
    fn new(
        mut nollie: Nollie16,
        mut asus: AsusAura,
        state: SharedState,
        status: Arc<RwLock<HardwareRuntimeStatus>>,
        fps: f64,
    ) -> Self {
        let interval = Duration::from_secs_f64(1.0 / fps.max(1.0));
        let (nollie_stop, nollie_receiver) = mpsc::channel();
        let nollie_state = state.clone();
        let nollie_status = status.clone();
        let nollie_thread = thread::Builder::new()
            .name("signalrgb-for-me-rust-nollie-rgb".into())
            .spawn(move || {
                let started = Instant::now();
                let mut deadline = Instant::now();
                let mut frame_times = VecDeque::new();
                loop {
                    if nollie_receiver.try_recv().is_ok() {
                        break;
                    }
                    let now = Instant::now();
                    if now < deadline {
                        match nollie_receiver.recv_timeout(deadline - now) {
                            Ok(()) | Err(mpsc::RecvTimeoutError::Disconnected) => break,
                            Err(mpsc::RecvTimeoutError::Timeout) => {}
                        }
                    }
                    let result = render_nollie_frame(&nollie_state, &mut nollie, &started);
                    let now = Instant::now();
                    match result {
                        Ok(()) => {
                            frame_times.push_back(now);
                            while frame_times.front().is_some_and(|value| {
                                now.duration_since(*value) > Duration::from_secs(2)
                            }) {
                                frame_times.pop_front();
                            }
                            let measured = if frame_times.len() > 1 {
                                (frame_times.len() - 1) as f64
                                    / now
                                        .duration_since(*frame_times.front().unwrap())
                                        .as_secs_f64()
                            } else {
                                0.0
                            };
                            let mut current = nollie_status.write();
                            current.frames_rendered += 1;
                            current.measured_fps = measured;
                            current.last_error = None;
                        }
                        Err(error) => nollie_status.write().last_error = Some(error.to_string()),
                    }
                    deadline += interval;
                    if deadline < now {
                        deadline = now;
                    }
                }
            })
            .expect("Nollie RGB worker starts");

        let (asus_stop, asus_receiver) = mpsc::channel();
        let asus_thread = thread::Builder::new()
            .name("signalrgb-for-me-rust-asus-rgb".into())
            .spawn(move || {
                let started = Instant::now();
                let mut deadline = Instant::now();
                loop {
                    if asus_receiver.try_recv().is_ok() {
                        break;
                    }
                    let now = Instant::now();
                    if now < deadline {
                        match asus_receiver.recv_timeout(deadline - now) {
                            Ok(()) | Err(mpsc::RecvTimeoutError::Disconnected) => break,
                            Err(mpsc::RecvTimeoutError::Timeout) => {}
                        }
                    }
                    if let Err(error) = render_asus_frame(&state, &mut asus, &started) {
                        status.write().last_error = Some(error.to_string());
                    }
                    let now = Instant::now();
                    deadline += interval;
                    if deadline < now {
                        deadline = now;
                    }
                }
            })
            .expect("ASUS RGB worker starts");
        Self {
            stops: vec![nollie_stop, asus_stop],
            threads: vec![nollie_thread, asus_thread],
        }
    }
}

impl Drop for CaseController {
    fn drop(&mut self) {
        for stop in self.stops.drain(..) {
            let _ = stop.send(());
        }
        for thread in self.threads.drain(..) {
            let _ = thread.join();
        }
    }
}

fn render_nollie_frame(
    state: &SharedState,
    nollie: &mut Nollie16,
    started: &Instant,
) -> Result<()> {
    let state = state.read();
    let effect = EffectEngine::new(&state.effect, state.layout.brightness);
    let context = EffectContext {
        width: state.layout.canvas_width as f64,
        height: state.layout.canvas_height as f64,
        time: started.elapsed().as_secs_f64(),
    };
    nollie.set_frame(&render_nollie_channels(&state.layout, &effect, context))?;
    Ok(())
}

fn render_asus_frame(state: &SharedState, asus: &mut AsusAura, started: &Instant) -> Result<()> {
    let state = state.read();
    let effect = EffectEngine::new(&state.effect, state.layout.brightness);
    let context = EffectContext {
        width: state.layout.canvas_width as f64,
        height: state.layout.canvas_height as f64,
        time: started.elapsed().as_secs_f64(),
    };
    let (_, motherboard) = find_device(&state.layout, "TUF GAMING")?;
    let (_, header) = find_device(&state.layout, "12V Header")?;
    let mut colors = vec![
        effect.color_at(motherboard.transform.x, motherboard.transform.y, context),
        effect.color_at(header.transform.x, header.transform.y, context),
    ];
    colors.resize(asus.mainboard_leds.max(2), colors[0]);
    asus.set_frame(&colors)?;
    Ok(())
}

struct HardwareWorker {
    state: SharedState,
    project_root: PathBuf,
    fps: f64,
    status: Arc<RwLock<HardwareRuntimeStatus>>,
    devices: Option<DeviceBundle>,
    started: Instant,
    hydro_signature: Option<String>,
    failures: usize,
    telemetry: Arc<RwLock<BTreeMap<String, TelemetryDatum>>>,
    thermal_frames: Arc<Mutex<VecDeque<Vec<u8>>>>,
    thermal_render_live: Arc<AtomicBool>,
    thermal_effect_started: Arc<RwLock<Instant>>,
    thermal_render_error: Arc<RwLock<Option<String>>>,
    hydro_frames: Arc<Mutex<VecDeque<Vec<u8>>>>,
    hydro_render_live: Arc<AtomicBool>,
    hydro_effect_started: Arc<RwLock<Instant>>,
    hydro_render_error: Arc<RwLock<Option<String>>>,
}

impl HardwareWorker {
    fn new(
        state: SharedState,
        project_root: PathBuf,
        fps: f64,
        status: Arc<RwLock<HardwareRuntimeStatus>>,
    ) -> Self {
        let (pump_rpm, effect_name) = {
            let state = state.read();
            (state.controls.pump_rpm, state.effect.name.clone())
        };
        let mut telemetry_sampler = TelemetrySampler::new();
        let telemetry = Arc::new(RwLock::new(telemetry_sampler.sample(
            pump_rpm,
            &effect_name,
            fps,
        )));
        let telemetry_state = state.clone();
        let telemetry_cache = telemetry.clone();
        thread::Builder::new()
            .name("signalrgb-for-me-rust-telemetry".into())
            .spawn(move || {
                loop {
                    thread::sleep(Duration::from_secs(1));
                    let (pump_rpm, effect_name) = {
                        let state = telemetry_state.read();
                        (state.controls.pump_rpm, state.effect.name.clone())
                    };
                    *telemetry_cache.write() =
                        telemetry_sampler.sample(pump_rpm, &effect_name, fps);
                }
            })
            .expect("telemetry worker starts");
        let thermal_frames = Arc::new(Mutex::new(VecDeque::new()));
        let thermal_render_live = Arc::new(AtomicBool::new(false));
        let thermal_effect_started = Arc::new(RwLock::new(Instant::now()));
        let thermal_render_error = Arc::new(RwLock::new(None));
        spawn_thermal_renderer(
            state.clone(),
            telemetry.clone(),
            thermal_frames.clone(),
            thermal_render_live.clone(),
            thermal_effect_started.clone(),
            thermal_render_error.clone(),
        );
        let hydro_frames = Arc::new(Mutex::new(VecDeque::new()));
        let hydro_render_live = Arc::new(AtomicBool::new(false));
        let hydro_effect_started = Arc::new(RwLock::new(Instant::now()));
        let hydro_render_error = Arc::new(RwLock::new(None));
        spawn_hydro_renderer(
            state.clone(),
            telemetry.clone(),
            hydro_frames.clone(),
            hydro_render_live.clone(),
            hydro_effect_started.clone(),
            hydro_render_error.clone(),
        );
        let worker = Self {
            state,
            project_root,
            fps,
            status,
            devices: None,
            started: Instant::now(),
            hydro_signature: None,
            failures: 0,
            telemetry,
            thermal_frames,
            thermal_render_live,
            thermal_effect_started,
            thermal_render_error,
            hydro_frames,
            hydro_render_live,
            hydro_effect_started,
            hydro_render_error,
        };
        worker.update_probe();
        worker
    }

    fn update_probe(&self) {
        let probe = match HidApi::new() {
            Ok(api) => BTreeMap::from([
                (
                    "nollie".into(),
                    ProbeResult::new("Nollie16v3", Nollie16::count(&api)),
                ),
                (
                    "asus".into(),
                    ProbeResult::new("ASUS Aura", AsusAura::count(&api)),
                ),
                (
                    "logitech".into(),
                    ProbeResult::new("Logitech HID++", enumerate_pairs(&api).len()),
                ),
                (
                    "thermalright".into(),
                    ProbeResult::new(
                        "TL-M10 VISION",
                        usb_count(ThermalrightLcd::VID, ThermalrightLcd::PID),
                    ),
                ),
                (
                    "hydroshift".into(),
                    ProbeResult::new("HydroShift II", usb_count(Hydroshift::VID, Hydroshift::PID)),
                ),
            ]),
            Err(error) => BTreeMap::from([
                (
                    "nollie".into(),
                    ProbeResult {
                        backend: "Nollie16v3".into(),
                        connected: false,
                        count: 0,
                        detail: error.to_string(),
                    },
                ),
                (
                    "asus".into(),
                    ProbeResult {
                        backend: "ASUS Aura".into(),
                        connected: false,
                        count: 0,
                        detail: error.to_string(),
                    },
                ),
                (
                    "logitech".into(),
                    ProbeResult {
                        backend: "Logitech HID++".into(),
                        connected: false,
                        count: 0,
                        detail: error.to_string(),
                    },
                ),
                (
                    "thermalright".into(),
                    ProbeResult::new(
                        "TL-M10 VISION",
                        usb_count(ThermalrightLcd::VID, ThermalrightLcd::PID),
                    ),
                ),
                (
                    "hydroshift".into(),
                    ProbeResult::new("HydroShift II", usb_count(Hydroshift::VID, Hydroshift::PID)),
                ),
            ]),
        };
        self.status.write().probe = probe;
    }

    fn open_devices(&mut self) -> Result<()> {
        let api = HidApi::new()?;
        let nollie = Nollie16::open(&api)?;
        let asus = AsusAura::open(&api)?;
        let thermal = ThermalrightLcd::open()?;
        let hydro = Hydroshift::open(&self.project_root)?;
        let logitech = open_devices(&api)?;
        let case = CaseController::new(
            nollie,
            asus,
            self.state.clone(),
            self.status.clone(),
            self.fps,
        );
        let thermal = ThermalrightOutput::new(
            thermal,
            self.thermal_frames.clone(),
            self.status.clone(),
            self.thermal_render_error.clone(),
        );
        let hydro = HydroshiftOutput::new(
            hydro,
            self.hydro_frames.clone(),
            self.status.clone(),
            self.hydro_render_error.clone(),
        );
        self.devices = Some(DeviceBundle {
            _case: case,
            thermal,
            hydro,
            logitech,
        });
        Ok(())
    }

    fn takeover(&mut self) -> Result<Value> {
        if self.devices.is_some() {
            return Ok(json!({"mode":"live","running":true}));
        }
        self.open_devices()?;
        self.apply_controls()?;
        let started = Instant::now();
        self.started = started;
        *self.thermal_effect_started.write() = started;
        *self.hydro_effect_started.write() = started;
        self.thermal_frames.lock().clear();
        self.hydro_frames.lock().clear();
        self.thermal_render_live.store(true, Ordering::Relaxed);
        self.hydro_render_live.store(true, Ordering::Relaxed);
        if let Err(reason) = self.refresh_lcd("all") {
            self.thermal_render_live.store(false, Ordering::Relaxed);
            self.hydro_render_live.store(false, Ordering::Relaxed);
            return Err(reason);
        }
        self.hydro_signature = None;
        self.failures = 0;
        let mapped = self
            .devices
            .as_ref()
            .unwrap()
            .logitech
            .keys()
            .cloned()
            .collect::<Vec<_>>();
        let mut status = self.status.write();
        status.running = true;
        status.last_error = None;
        status.frames_rendered = 0;
        status.measured_fps = 0.0;
        status.thermal_measured_fps = 0.0;
        status.hydro_measured_fps = 0.0;
        status.hydro_cached_frames = 0;
        status.hydro_frames_sent = 0;
        status.logitech_mapped = mapped;
        Ok(json!({"mode":"live","running":true}))
    }

    fn release(&mut self) -> Value {
        self.devices = None;
        self.thermal_render_live.store(false, Ordering::Relaxed);
        self.hydro_render_live.store(false, Ordering::Relaxed);
        self.thermal_frames.lock().clear();
        self.hydro_frames.lock().clear();
        self.hydro_signature = None;
        let mut status = self.status.write();
        status.running = false;
        status.logitech_mapped.clear();
        status.hydro_ring_frames = 0;
        status.hydro_ring_interval_ms = 0;
        status.thermal_measured_fps = 0.0;
        status.thermal_cached_frames = 0;
        status.hydro_measured_fps = 0.0;
        status.hydro_cached_frames = 0;
        json!({"mode":"preview","running":false})
    }

    fn apply_controls(&mut self) -> Result<Value> {
        let controls = self.state.read().controls.clone();
        let devices = self
            .devices
            .as_mut()
            .ok_or_else(|| anyhow!("Direct control is not live"))?;
        devices.hydro.set_pump(controls.pump_rpm)?;
        devices
            .hydro
            .set_brightness(controls.hydro_lcd_brightness)?;
        devices.hydro.set_rotation(controls.hydro_rotation)?;
        self.hydro_signature = None;
        Ok(json!({"applied":true}))
    }

    fn ring_changed(&mut self) -> Result<Value> {
        if self.devices.is_none() {
            bail!("HydroShift direct control is not live")
        }
        self.hydro_signature = None;
        let mode = self.state.read().controls.hydro_ring_mode.clone();
        Ok(json!({"mode":mode,"connected":true,"playback":"device-preloaded","persisted":true}))
    }

    fn scene(
        &self,
    ) -> (
        crate::model::LayoutSnapshot,
        crate::model::EffectSettings,
        EffectEngine,
        EffectContext,
    ) {
        let state = self.state.read();
        let layout = state.layout.clone();
        let settings = state.effect.clone();
        let effect = EffectEngine::new(&settings, layout.brightness);
        let context = EffectContext {
            width: layout.canvas_width as f64,
            height: layout.canvas_height as f64,
            time: self.started.elapsed().as_secs_f64(),
        };
        (layout, settings, effect, context)
    }

    fn render_case(&mut self) -> Result<()> {
        let (layout, settings, effect, context) = self.scene();
        let controls = self.state.read().controls.clone();
        let signature = serde_json::to_string(&(
            settings.clone(),
            &controls.hydro_ring_mode,
            layout
                .components
                .iter()
                .find(|item| item.id == "hydroshift-ii-led-ring")
                .map(|item| (&item.transform, &item.led_mapping)),
        ))?;
        let devices = self
            .devices
            .as_mut()
            .ok_or_else(|| anyhow!("devices are closed"))?;
        if self.hydro_signature.as_deref() != Some(&signature) {
            let upload = if controls.hydro_ring_mode == "rainbow" {
                devices.hydro.set_rainbow().map(|_| (64, 50))
            } else {
                let (count, interval) = animation_timing(&settings);
                let mut frames = Vec::with_capacity(count);
                for index in 0..count {
                    frames.push(render_component(
                        &layout,
                        "hydroshift-ii-led-ring",
                        &effect,
                        EffectContext {
                            time: context.time + index as f64 * interval as f64 / 1000.0,
                            ..context
                        },
                    )?);
                }
                devices
                    .hydro
                    .send_rgb_frames(&frames, interval)
                    .map(|_| (count, interval))
            };
            match upload {
                Ok((count, interval)) => {
                    self.hydro_signature = Some(signature);
                    let mut status = self.status.write();
                    status.hydro_rgb_error = None;
                    status.hydro_ring_frames = count;
                    status.hydro_ring_interval_ms = interval;
                }
                Err(error) => {
                    self.status.write().hydro_rgb_error = Some(error.to_string());
                    return Err(error);
                }
            }
        }
        Ok(())
    }

    fn render_logitech(&mut self) -> Result<()> {
        let (layout, _, effect, context) = self.scene();
        let devices = self
            .devices
            .as_mut()
            .ok_or_else(|| anyhow!("devices are closed"))?;
        if let Some(g715) = devices.logitech.get("g715") {
            let (index, placement) = find_device(&layout, "G715")?;
            let colors = render_device_zones(
                placement,
                &G715_POSITIONS,
                17.0,
                8.0,
                &effect,
                context,
                layout.components.len() + index,
            );
            let zones = G715_ZONES
                .into_iter()
                .zip(colors)
                .collect::<BTreeMap<_, _>>();
            g715.set_frame(&zones)?;
        }
        if let Some(g502) = devices.logitech.get("g502") {
            let (index, placement) = find_device(&layout, "G502")?;
            let colors = render_device_zones(
                placement,
                &G502_POSITIONS,
                7.0,
                3.0,
                &effect,
                context,
                layout.components.len() + index,
            );
            let zones = G502_ZONES
                .into_iter()
                .zip(colors)
                .collect::<BTreeMap<_, _>>();
            g502.set_frame(&zones)?;
        }
        Ok(())
    }

    fn lcd_image(&self, target: &str) -> Result<DynamicImage> {
        let (layout, _settings, effect, context) = self.scene();
        let state = self.state.read();
        let profile = state
            .lcd_profiles
            .get(target)
            .context("LCD profile missing")?
            .clone();
        let path = state.lcd_image_path(target);
        drop(state);
        let (width, height, circular) = if target == "hydroshift" {
            (480, 480, true)
        } else {
            (1920, 462, false)
        };
        let border_id = if target == "hydroshift" {
            "hydroshift-ii-led-ring"
        } else {
            "tl-m10-lcd-border"
        };
        let border_colors = render_component(&layout, border_id, &effect, context)?;
        if let Some(image) = load_custom(&path, circular, width, height) {
            return Ok(apply_led_border(image, &border_colors, circular));
        }
        let telemetry = self.telemetry.read().clone();
        render_dashboard(
            width,
            height,
            &effect,
            context,
            &profile,
            &telemetry,
            circular,
            Some(&border_colors),
        )
    }

    fn refresh_lcd(&mut self, target: &str) -> Result<Value> {
        if !matches!(target, "all" | "hydroshift" | "thermalright") {
            bail!("unknown LCD target: {target}")
        }
        let controls = self.state.read().controls.clone();
        let hydro_image = if matches!(target, "all" | "hydroshift") {
            Some(self.lcd_image("hydroshift")?)
        } else {
            None
        };
        let thermal_image = if matches!(target, "all" | "thermalright") {
            Some(self.lcd_image("thermalright")?)
        } else {
            None
        };
        let devices = self
            .devices
            .as_mut()
            .ok_or_else(|| anyhow!("Direct control is not live"))?;
        if let Some(image) = hydro_image {
            match devices.hydro.send_image(&image) {
                Ok(_) => {
                    let mut status = self.status.write();
                    status.hydro_last_refresh = Some(unix_time());
                    status.hydro_lcd_error = None;
                }
                Err(error) => {
                    self.status.write().hydro_lcd_error = Some(error.to_string());
                    return Err(error);
                }
            }
        }
        if let Some(image) = thermal_image {
            match devices
                .thermal
                .send_image(&image, controls.thermalright_rotation)
            {
                Ok(_) => {}
                Err(error) => {
                    self.status.write().thermal_lcd_error = Some(error.to_string());
                    return Err(error);
                }
            }
        }
        Ok(json!({"updated":true,"target":target}))
    }

    fn handle_command(&mut self, command: HardwareCommand) -> bool {
        match command {
            HardwareCommand::Takeover(tx) => {
                let result = self.takeover().map_err(|e| e.to_string());
                if let Err(error) = &result {
                    self.devices = None;
                    let mut status = self.status.write();
                    status.running = false;
                    status.last_error = Some(error.clone());
                }
                let _ = tx.send(result);
            }
            HardwareCommand::Release(tx) => {
                let value = self.release();
                let _ = tx.send(Ok(value));
            }
            HardwareCommand::RefreshLcd(target, tx) => {
                let result = self.refresh_lcd(&target).map_err(|e| e.to_string());
                let _ = tx.send(result);
            }
            HardwareCommand::ApplyControls(tx) => {
                let result = self.apply_controls().map_err(|e| e.to_string());
                let _ = tx.send(result);
            }
            HardwareCommand::RingChanged(tx) => {
                let result = self.ring_changed().map_err(|e| e.to_string());
                let _ = tx.send(result);
            }
            HardwareCommand::Probe(tx) => {
                if self.devices.is_none() {
                    self.update_probe();
                }
                let value =
                    serde_json::to_value(&self.status.read().probe).map_err(|e| e.to_string());
                let _ = tx.send(value);
            }
        }
        true
    }

    fn run(mut self, rx: mpsc::Receiver<HardwareCommand>) {
        let sleeper = SpinSleeper::new(1_000_000);
        let rgb_interval = Duration::from_secs_f64(1.0 / self.fps.max(1.0));
        let logitech_interval = Duration::from_millis(125);
        let mut next_rgb = Instant::now();
        let mut next_logitech = Instant::now();
        loop {
            while let Ok(command) = rx.try_recv() {
                if !self.handle_command(command) {
                    return;
                }
            }
            if self.devices.is_some() {
                let now = Instant::now();
                if now >= next_rgb {
                    match self.render_case() {
                        Ok(()) => {
                            self.failures = 0;
                        }
                        Err(error) => {
                            self.failures += 1;
                            self.status.write().last_error = Some(error.to_string());
                            if self.failures >= 3 {
                                self.release();
                            }
                        }
                    }
                    next_rgb += rgb_interval;
                    if next_rgb < Instant::now() {
                        next_rgb = Instant::now();
                    }
                }
                if self.devices.is_some() && now >= next_logitech {
                    match self.render_logitech() {
                        Ok(()) => self.status.write().logitech_rgb_error = None,
                        Err(error) => {
                            self.status.write().logitech_rgb_error = Some(error.to_string())
                        }
                    }
                    next_logitech += logitech_interval;
                    if next_logitech < Instant::now() {
                        next_logitech = Instant::now();
                    }
                }
            }
            let timeout = if self.devices.is_some() {
                let next = [next_rgb, next_logitech].into_iter().min().unwrap();
                next.saturating_duration_since(Instant::now())
                    .min(Duration::from_millis(50))
            } else {
                Duration::from_secs(1)
            };
            if self.devices.is_some() {
                sleeper.sleep(timeout);
            } else {
                match rx.recv_timeout(timeout) {
                    Ok(command) => {
                        if !self.handle_command(command) {
                            return;
                        }
                    }
                    Err(mpsc::RecvTimeoutError::Disconnected) => return,
                    Err(mpsc::RecvTimeoutError::Timeout) => {}
                }
            }
        }
    }
}

fn unix_time() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs_f64()
}

pub fn controller_processes() -> Vec<String> {
    let mut command = std::process::Command::new("tasklist.exe");
    command.args(["/fo", "csv", "/nh"]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000);
    }
    let Ok(output) = command.output() else {
        return Vec::new();
    };
    let text = String::from_utf8_lossy(&output.stdout).to_ascii_lowercase();
    [
        ("signalrgb.exe", "SignalRGB"),
        ("signalrgblauncher.exe", "SignalRGB Launcher"),
        ("signalrgbservice.exe", "SignalRGB Service"),
        ("l-connect 3.exe", "L-Connect 3"),
        ("l-connect.exe", "L-Connect 3"),
        ("trcc.exe", "Thermalright LCD"),
    ]
    .into_iter()
    .filter(|(process, _)| text.contains(process))
    .map(|(_, label)| label.into())
    .collect()
}

pub fn has_complete_layout(state: &PersistentState) -> bool {
    state.layout.led_count() == 369
        && state
            .layout
            .components
            .iter()
            .any(|item| item.id == "hydroshift-ii-led-ring")
        && state
            .layout
            .components
            .iter()
            .any(|item| item.id == "tl-m10-lcd-border" && item.led_count == 44)
        && state
            .layout
            .devices
            .iter()
            .any(|item| item.name.contains("G715"))
        && state
            .layout
            .devices
            .iter()
            .any(|item| item.name.contains("G502"))
        && state
            .layout
            .devices
            .iter()
            .any(|item| item.name.contains("TUF GAMING"))
}

pub fn status_value(state: &PersistentState, status: &HardwareRuntimeStatus) -> Value {
    let other = controller_processes();
    let mut blockers = status
        .probe
        .values()
        .filter(|item| !item.connected)
        .map(|item| item.backend.clone())
        .collect::<Vec<_>>();
    if !has_complete_layout(state) {
        blockers.push("standalone 369-LED layout".into())
    }
    if !status.running
        && status
            .probe
            .get("logitech")
            .is_some_and(|item| item.count < 2)
    {
        blockers.push("Logitech G502/G715 pair mapping".into())
    }
    let controls = &state.controls;
    let profiles = &state.lcd_profiles;
    json!({
        "service": "online",
        "runtime": "rust-native",
        "mode": if status.running { "live" } else { "preview" },
        "takeover_ready": blockers.is_empty() && other.is_empty(),
        "takeover_blockers": blockers,
        "other_controllers": other,
        "hardware": status.probe,
        "direct_control": {
            "running": status.running,
            "last_error": status.last_error,
            "hydro_rgb_error": status.hydro_rgb_error,
            "logitech_probe_error": status.logitech_probe_error,
            "logitech_rgb_error": status.logitech_rgb_error,
            "logitech_mapped": status.logitech_mapped,
            "frames_rendered": status.frames_rendered,
            "target_fps": status.target_fps,
            "measured_fps": (status.measured_fps * 10.0).round() / 10.0,
            "logitech_target_fps": 8.0
        },
        "lcd": {
            "thermalright": {
                "connected": status.running,
                "model": "TL-M10 VISION",
                "resolution": [1920, 462],
                "last_refresh": status.thermal_last_refresh,
                "last_error": status.thermal_lcd_error,
                "last_frame_bytes": status.thermal_last_frame_bytes,
                "frames_sent": status.thermal_frames_sent,
                "target_fps": status.thermal_target_fps,
                "measured_fps": (status.thermal_measured_fps * 10.0).round() / 10.0,
                "cached_frames": status.thermal_cached_frames,
                "playback": "parallel-preencoded",
                "frame_interval_ms": 50,
                "rotation": controls.thermalright_rotation,
                "source": if state.lcd_image_path("thermalright").exists() { "custom" } else { "generated" },
                "profile": profiles.get("thermalright")
            },
            "hydroshift": {
                "connected": status.running,
                "model": "HydroShift II LCD-C 360N",
                "resolution": [480, 480],
                "last_refresh": status.hydro_last_refresh,
                "last_error": status.hydro_lcd_error,
                "frames_sent": status.hydro_frames_sent,
                "target_fps": status.hydro_target_fps,
                "measured_fps": (status.hydro_measured_fps * 10.0).round() / 10.0,
                "cached_frames": status.hydro_cached_frames,
                "playback": "parallel-preencoded",
                "frame_interval_ms": 50,
                "brightness": controls.hydro_lcd_brightness,
                "rotation": controls.hydro_rotation,
                "source": if state.lcd_image_path("hydroshift").exists() { "custom" } else { "generated" },
                "profile": profiles.get("hydroshift")
            }
        },
        "controls": {
            "pump_rpm": controls.pump_rpm,
            "hydro_lcd_brightness": controls.hydro_lcd_brightness,
            "hydro_rotation": controls.hydro_rotation,
            "hydro_ring_mode": controls.hydro_ring_mode,
            "thermalright_rotation": controls.thermalright_rotation,
            "hydroshift_connected": status.running,
            "applied": status.running,
            "hydro_ring_playback": "device-preloaded",
            "hydro_ring_frames": status.hydro_ring_frames,
            "hydro_ring_interval_ms": status.hydro_ring_interval_ms
        },
        "layout": state.layout.name,
        "led_count": state.layout.led_count(),
        "devices": state.layout.devices.len(),
        "components": state.layout.components.len()
    })
}

pub fn preview_value(state: &PersistentState, fps: f64, root: &Path) -> Result<Value> {
    let layout = &state.layout;
    let effect = EffectEngine::new(&state.effect, layout.brightness);
    let context = EffectContext {
        width: layout.canvas_width as f64,
        height: layout.canvas_height as f64,
        time: 0.0,
    };
    let channels = render_nollie_channels(layout, &effect, context);
    let hydro = render_component(layout, "hydroshift-ii-led-ring", &effect, context)?;
    let hydro_packet = crate::devices::HydroshiftProtocol::rgb_frames(&[hydro.clone()], 20, root)?;
    let (_, keyboard) = find_device(layout, "G715")?;
    let keyboard_colors = render_device_zones(
        keyboard,
        &G715_POSITIONS,
        17.0,
        8.0,
        &effect,
        context,
        layout.components.len(),
    );
    let (_, mouse) = find_device(layout, "G502")?;
    let mouse_colors = render_device_zones(
        mouse,
        &G502_POSITIONS,
        7.0,
        3.0,
        &effect,
        context,
        layout.components.len() + 1,
    );
    let telemetry = collect(state.controls.pump_rpm, &state.effect.name, fps);
    let hydro_border = render_component(layout, "hydroshift-ii-led-ring", &effect, context)?;
    let thermal_border = render_component(layout, "tl-m10-lcd-border", &effect, context)?;
    let hydro_image = render_dashboard(
        480,
        480,
        &effect,
        context,
        state.lcd_profiles.get("hydroshift").unwrap(),
        &telemetry,
        true,
        Some(&hydro_border),
    )?;
    let tl_image = render_dashboard(
        1920,
        462,
        &effect,
        context,
        state.lcd_profiles.get("thermalright").unwrap(),
        &telemetry,
        false,
        Some(&thermal_border),
    )?;
    Ok(
        json!({"nollie":{"channels":channels.iter().map(|(k,v)|(k.to_string(),v.len())).collect::<BTreeMap<_,_>>(),"packets":Nollie16::build_frame_packets(&channels)?.len()},"logitech":{"g715_leds":keyboard_colors.len(),"g502_leds":mouse_colors.len()},"asus":{"channel":AsusAura::MAINBOARD_CHANNEL,"leds":2},"hydroshift":{"leds":hydro.len(),"packet_bytes":hydro_packet.len(),"lcd_border_samples":hydro_border.len(),"lcd_bytes":Hydroshift::encode_jpeg(&hydro_image)?.len()},"thermalright":{"lcd_border_samples":thermal_border.len(),"lcd_bytes":ThermalrightLcd::encode_jpeg(&tl_image,180,88)?.len()}}),
    )
}
