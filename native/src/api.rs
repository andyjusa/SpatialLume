use std::{collections::BTreeMap, io::Cursor, path::PathBuf};

use axum::{
    Json, Router,
    body::Bytes,
    extract::{Path, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, patch, post, put},
};
use image::{DynamicImage, ImageFormat};
use serde::Deserialize;
use serde_json::{Value, json};
use tower_http::cors::{Any, CorsLayer};

use crate::{
    effects::{EffectContext, EffectEngine},
    hardware::{
        HardwareController, SharedState, controller_processes, has_complete_layout, preview_value,
        status_value,
    },
    lcd::{apply_led_border, load_custom, render_dashboard},
    model::{EffectSettings, LcdProfile, is_spatial_effect},
    scene::render_component,
    telemetry::collect,
};

#[derive(Clone)]
pub struct AppContext {
    pub state: SharedState,
    pub hardware: HardwareController,
    pub project_root: PathBuf,
    pub fps: f64,
}

pub fn router(context: AppContext) -> Router {
    Router::new()
        .route("/api/status", get(get_status))
        .route("/api/hardware/probe", get(probe))
        .route("/api/hardware/preview", get(preview))
        .route("/api/layout", get(layout))
        .route("/api/layout/items/{item_id}", patch(patch_item))
        .route("/api/effect", get(effect).put(put_effect))
        .route("/api/patterns", get(patterns))
        .route("/api/patterns/{pattern_id}", post(apply_pattern))
        .route("/api/takeover", post(takeover))
        .route("/api/release", post(release))
        .route("/api/controls", get(controls).put(put_controls))
        .route("/api/hydroshift/ring", put(put_ring))
        .route("/api/lcd/refresh", post(refresh_all_lcd))
        .route("/api/lcd/status", get(lcd_status))
        .route("/api/lcd/options", get(lcd_options))
        .route("/api/lcd/{target}/preview", get(lcd_preview))
        .route("/api/lcd/{target}/profile", put(put_lcd_profile))
        .route("/api/lcd/{target}/image", post(upload_lcd_image))
        .route("/api/lcd/{target}/sample", post(use_lcd_sample))
        .route("/api/lcd/{target}/refresh", post(refresh_lcd))
        .layer(
            CorsLayer::new()
                .allow_origin(Any)
                .allow_methods(Any)
                .allow_headers(Any),
        )
        .with_state(context)
}

#[derive(Debug)]
struct ApiError {
    status: StatusCode,
    detail: String,
}

impl ApiError {
    fn new(status: StatusCode, detail: impl Into<String>) -> Self {
        Self {
            status,
            detail: detail.into(),
        }
    }

    fn internal(error: impl std::fmt::Display) -> Self {
        Self::new(StatusCode::INTERNAL_SERVER_ERROR, error.to_string())
    }

    fn hardware(error: String) -> Self {
        Self::new(StatusCode::SERVICE_UNAVAILABLE, error)
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.status, Json(json!({"detail": self.detail}))).into_response()
    }
}

type ApiResult<T> = Result<T, ApiError>;

fn snapshot(context: &AppContext) -> Value {
    status_value(&context.state.read(), &context.hardware.snapshot())
}

fn selected(value: &Value, key: &str) -> Value {
    value.get(key).cloned().unwrap_or(Value::Null)
}

async fn get_status(State(context): State<AppContext>) -> Json<Value> {
    Json(snapshot(&context))
}

async fn probe(State(context): State<AppContext>) -> ApiResult<Json<Value>> {
    context
        .hardware
        .probe()
        .await
        .map(Json)
        .map_err(ApiError::hardware)
}

async fn preview(State(context): State<AppContext>) -> ApiResult<Json<Value>> {
    let value = preview_value(&context.state.read(), context.fps, &context.project_root)
        .map_err(|error| ApiError::new(StatusCode::UNPROCESSABLE_ENTITY, error.to_string()))?;
    Ok(Json(value))
}

async fn layout(State(context): State<AppContext>) -> Json<Value> {
    Json(context.state.read().layout.as_api_value())
}

#[derive(Debug, Deserialize)]
struct TransformPatch {
    x: Option<f64>,
    y: Option<f64>,
    scale_x: Option<f64>,
    scale_y: Option<f64>,
    rotation: Option<i32>,
    brightness: Option<i32>,
    hidden: Option<bool>,
    flipped: Option<bool>,
    flipped_v: Option<bool>,
}

async fn patch_item(
    State(context): State<AppContext>,
    Path(item_id): Path<String>,
    Json(patch): Json<TransformPatch>,
) -> ApiResult<Json<Value>> {
    let transform = {
        let mut state = context.state.write();
        let device_index = state
            .layout
            .devices
            .iter()
            .position(|item| item.id == item_id);
        let component_index = state
            .layout
            .components
            .iter()
            .position(|item| item.id == item_id);
        let transform = if let Some(index) = device_index {
            &mut state.layout.devices[index].transform
        } else if let Some(index) = component_index {
            &mut state.layout.components[index].transform
        } else {
            return Err(ApiError::new(
                StatusCode::NOT_FOUND,
                "layout item not found",
            ));
        };
        if let Some(value) = patch.x {
            transform.x = value;
        }
        if let Some(value) = patch.y {
            transform.y = value;
        }
        if let Some(value) = patch.scale_x {
            if !(0.0..=20.0).contains(&value) || value == 0.0 {
                return Err(ApiError::new(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "scale_x must be between 0 and 20",
                ));
            }
            transform.scale.x = value;
        }
        if let Some(value) = patch.scale_y {
            if !(0.0..=20.0).contains(&value) || value == 0.0 {
                return Err(ApiError::new(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "scale_y must be between 0 and 20",
                ));
            }
            transform.scale.y = value;
        }
        if let Some(value) = patch.rotation {
            transform.rotation = value.rem_euclid(360);
        }
        if let Some(value) = patch.brightness {
            transform.brightness = value.clamp(0, 100);
        }
        if let Some(value) = patch.hidden {
            transform.hidden = value;
        }
        if let Some(value) = patch.flipped {
            transform.flipped = value;
        }
        if let Some(value) = patch.flipped_v {
            transform.flipped_v = value;
        }
        let result = transform.clone();
        state.save_layout().map_err(ApiError::internal)?;
        result
    };
    Ok(Json(json!({"id": item_id, "transform": transform})))
}

async fn effect(State(context): State<AppContext>) -> Json<EffectSettings> {
    Json(context.state.read().effect.clone())
}

#[derive(Debug, Deserialize)]
struct EffectPatch {
    name: Option<String>,
    color1: Option<String>,
    color2: Option<String>,
    background: Option<String>,
    speed: Option<f64>,
    lightning_rate: Option<i32>,
    cube_rate: Option<i32>,
    brightness: Option<i32>,
}

fn valid_effect(name: &str) -> bool {
    is_spatial_effect(name)
}

fn valid_color(value: &str) -> bool {
    value.len() == 7
        && value.starts_with('#')
        && value[1..].chars().all(|item| item.is_ascii_hexdigit())
}

fn update_effect(
    state: &mut crate::model::PersistentState,
    patch: EffectPatch,
) -> ApiResult<EffectSettings> {
    if let Some(value) = patch.name {
        if !valid_effect(&value) {
            return Err(ApiError::new(
                StatusCode::UNPROCESSABLE_ENTITY,
                "unknown effect",
            ));
        }
        state.effect.name = value;
    }
    for (target, value) in [
        (&mut state.effect.color1, patch.color1),
        (&mut state.effect.color2, patch.color2),
        (&mut state.effect.background, patch.background),
    ] {
        if let Some(value) = value {
            if !valid_color(&value) {
                return Err(ApiError::new(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "color must use #RRGGBB",
                ));
            }
            *target = value.to_uppercase();
        }
    }
    if let Some(value) = patch.speed {
        state.effect.speed = value.clamp(0.0, 20.0);
    }
    if let Some(value) = patch.lightning_rate {
        state.effect.lightning_rate = value.clamp(6, 120);
    }
    if let Some(value) = patch.cube_rate {
        state.effect.cube_rate = value.clamp(10, 200);
    }
    if let Some(value) = patch.brightness {
        state.effect.brightness = value.clamp(0, 100);
    }
    state.save_effect().map_err(ApiError::internal)?;
    Ok(state.effect.clone())
}

async fn put_effect(
    State(context): State<AppContext>,
    Json(patch): Json<EffectPatch>,
) -> ApiResult<Json<EffectSettings>> {
    let result = update_effect(&mut context.state.write(), patch)?;
    if context.hardware.snapshot().running {
        context
            .hardware
            .refresh_lcd("all".into())
            .await
            .map_err(ApiError::hardware)?;
    }
    Ok(Json(result))
}

fn sample_patterns() -> BTreeMap<&'static str, Value> {
    BTreeMap::from([
        (
            "rainbow-3d",
            json!({"label":"Prism Rainbow","name":"rainbow-3d","color1":"#FF3355","color2":"#35E9FF","background":"#05030C","speed":6.0,"brightness":100}),
        ),
        (
            "vortex-3d",
            json!({"label":"Nova Vortex","name":"vortex-3d","color1":"#FF2A6D","color2":"#05D9E8","background":"#02020A","speed":9.0,"brightness":100}),
        ),
        (
            "plasma-orbs-3d",
            json!({"label":"Plasma Orbs","name":"plasma-orbs-3d","color1":"#7C4DFF","color2":"#35E9FF","background":"#02030B","speed":7.0,"brightness":100}),
        ),
        (
            "meteor-shower-3d",
            json!({"label":"Meteor Shower","name":"meteor-shower-3d","color1":"#FFF1C7","color2":"#FF3D81","background":"#020207","speed":9.0,"brightness":100}),
        ),
        (
            "voxel-wave-3d",
            json!({"label":"Voxel Wave","name":"voxel-wave-3d","color1":"#00F5A0","color2":"#00D9F5","background":"#03080A","speed":6.0,"brightness":100}),
        ),
        (
            "aurora-curtain-3d",
            json!({"label":"Aurora Curtain","name":"aurora-curtain-3d","color1":"#5DFFB0","color2":"#8B5CFF","background":"#010611","speed":4.5,"brightness":100}),
        ),
        (
            "black-hole-3d",
            json!({"label":"Black Hole","name":"black-hole-3d","color1":"#FFB000","color2":"#8A2EFF","background":"#000104","speed":6.5,"brightness":100}),
        ),
        (
            "lightning-3d",
            json!({"label":"Local Storm Flash","name":"lightning-3d","color1":"#FFFFFF","color2":"#C8D8F0","background":"#000104","speed":10.0,"lightning_rate":48,"brightness":100}),
        ),
        (
            "cube-rain-3d",
            json!({"label":"Translucent Cube Rain","name":"cube-rain-3d","color1":"#39E7FF","color2":"#FF42D0","background":"#01030A","speed":8.0,"cube_rate":100,"brightness":100}),
        ),
        (
            "perlin-3d",
            json!({"label":"Perlin Blend","name":"perlin-3d","color1":"#FF174F","color2":"#00E8FF","background":"#07040A","speed":4.0,"brightness":100}),
        ),
        (
            "wave-3d",
            json!({"label":"Plane Wave","name":"wave-3d","color1":"#FF174F","color2":"#00E8FF","background":"#07040A","speed":5.0,"brightness":100}),
        ),
        (
            "radial-3d",
            json!({"label":"Radial Pulse","name":"radial-3d","color1":"#FFB000","color2":"#465BFF","background":"#07040A","speed":4.0,"brightness":100}),
        ),
        (
            "helix-3d",
            json!({"label":"Double Helix","name":"helix-3d","color1":"#FF36D1","color2":"#50FF8A","background":"#07040A","speed":4.5,"brightness":100}),
        ),
    ])
}

async fn patterns() -> Json<Value> {
    Json(serde_json::to_value(sample_patterns()).expect("patterns serialize"))
}

async fn apply_pattern(
    State(context): State<AppContext>,
    Path(pattern_id): Path<String>,
) -> ApiResult<Json<EffectSettings>> {
    let value = sample_patterns()
        .remove(pattern_id.as_str())
        .ok_or_else(|| ApiError::new(StatusCode::NOT_FOUND, "sample pattern not found"))?;
    let patch = serde_json::from_value::<EffectPatch>(value).map_err(ApiError::internal)?;
    let result = update_effect(&mut context.state.write(), patch)?;
    if context.hardware.snapshot().running {
        context
            .hardware
            .refresh_lcd("all".into())
            .await
            .map_err(ApiError::hardware)?;
    }
    Ok(Json(result))
}

async fn takeover(State(context): State<AppContext>) -> ApiResult<Json<Value>> {
    {
        let state = context.state.read();
        if !has_complete_layout(&state) {
            return Err(ApiError::new(
                StatusCode::CONFLICT,
                "Standalone 369-LED layout is incomplete",
            ));
        }
    }
    let active = controller_processes();
    if !active.is_empty() {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            format!("Stop other controllers first: {}", active.join(", ")),
        ));
    }
    context
        .hardware
        .takeover()
        .await
        .map(Json)
        .map_err(ApiError::hardware)
}

async fn release(State(context): State<AppContext>) -> ApiResult<Json<Value>> {
    context
        .hardware
        .release()
        .await
        .map(Json)
        .map_err(ApiError::hardware)
}

async fn controls(State(context): State<AppContext>) -> Json<Value> {
    Json(selected(&snapshot(&context), "controls"))
}

#[derive(Debug, Deserialize)]
struct ControlPatch {
    pump_rpm: Option<i32>,
    hydro_lcd_brightness: Option<i32>,
    hydro_rotation: Option<i32>,
    hydro_ring_mode: Option<String>,
    thermalright_rotation: Option<i32>,
}

async fn put_controls(
    State(context): State<AppContext>,
    Json(patch): Json<ControlPatch>,
) -> ApiResult<Json<Value>> {
    let ring_changed = patch.hydro_ring_mode.is_some();
    {
        let mut state = context.state.write();
        if let Some(value) = patch.pump_rpm {
            state.controls.pump_rpm = value;
        }
        if let Some(value) = patch.hydro_lcd_brightness {
            state.controls.hydro_lcd_brightness = value;
        }
        if let Some(value) = patch.hydro_rotation {
            state.controls.hydro_rotation = value;
        }
        if let Some(value) = patch.hydro_ring_mode {
            if !matches!(value.as_str(), "layout" | "rainbow") {
                return Err(ApiError::new(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "ring mode must be layout or rainbow",
                ));
            }
            state.controls.hydro_ring_mode = value;
        }
        if let Some(value) = patch.thermalright_rotation {
            if !matches!(value, 0 | 90 | 180 | 270) {
                return Err(ApiError::new(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "TL-M10 rotation must be 0, 90, 180, or 270 degrees",
                ));
            }
            state.controls.thermalright_rotation = value;
        }
        state.controls.normalize();
        state.save_controls().map_err(ApiError::internal)?;
    }
    if context.hardware.snapshot().running {
        context
            .hardware
            .apply_controls()
            .await
            .map_err(ApiError::hardware)?;
        if ring_changed {
            context
                .hardware
                .ring_changed()
                .await
                .map_err(ApiError::hardware)?;
        }
    }
    Ok(Json(selected(&snapshot(&context), "controls")))
}

#[derive(Debug, Deserialize)]
struct RingPatch {
    mode: String,
}

async fn put_ring(
    State(context): State<AppContext>,
    Json(patch): Json<RingPatch>,
) -> ApiResult<Json<Value>> {
    if !matches!(patch.mode.as_str(), "layout" | "rainbow") {
        return Err(ApiError::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "ring mode must be layout or rainbow",
        ));
    }
    {
        let mut state = context.state.write();
        state.controls.hydro_ring_mode = patch.mode;
        state.save_controls().map_err(ApiError::internal)?;
    }
    context
        .hardware
        .ring_changed()
        .await
        .map(Json)
        .map_err(|error| ApiError::new(StatusCode::CONFLICT, error))
}

async fn refresh_all_lcd(State(context): State<AppContext>) -> ApiResult<Json<Value>> {
    refresh_lcd_inner(&context, "all").await
}

async fn lcd_status(State(context): State<AppContext>) -> Json<Value> {
    Json(selected(&snapshot(&context), "lcd"))
}

async fn lcd_options() -> Json<Value> {
    Json(json!({
        "styles": ["aida-core", "ambient", "blueprint", "cyberpunk", "gauge", "hex-monitor", "industrial", "minimal", "neon-grid", "orbit", "race-dash", "spectrum", "split", "stealth", "telemetry", "terminal", "thermal-rings", "waveform"],
        "info_fields": ["clock", "controller_fps", "cpu_load", "date", "effect", "gpu_load", "gpu_temp", "gpu_vram", "memory", "pump_rpm"]
    }))
}

fn check_target(target: &str, allow_all: bool) -> ApiResult<()> {
    if matches!(target, "thermalright" | "hydroshift") || (allow_all && target == "all") {
        Ok(())
    } else {
        Err(ApiError::new(StatusCode::NOT_FOUND, "Unknown LCD target"))
    }
}

fn build_lcd_image(context: &AppContext, target: &str) -> ApiResult<DynamicImage> {
    check_target(target, false)?;
    let state = context.state.read();
    let (width, height, circular) = if target == "hydroshift" {
        (480, 480, true)
    } else {
        (1920, 462, false)
    };
    let custom = load_custom(&state.lcd_image_path(target), circular, width, height);
    let engine = EffectEngine::new(&state.effect, state.layout.brightness);
    let layout = state.layout.clone();
    let effect_name = state.effect.name.clone();
    let profile = state
        .lcd_profiles
        .get(target)
        .cloned()
        .ok_or_else(|| ApiError::internal("LCD profile missing"))?;
    let pump_rpm = state.controls.pump_rpm;
    let context_3d = EffectContext {
        width: state.layout.canvas_width as f64,
        height: state.layout.canvas_height as f64,
        time: 0.0,
    };
    drop(state);
    let border_id = if target == "hydroshift" {
        "hydroshift-ii-led-ring"
    } else {
        "tl-m10-lcd-border"
    };
    let border_colors =
        render_component(&layout, border_id, &engine, context_3d).map_err(ApiError::internal)?;
    if let Some(image) = custom {
        return Ok(apply_led_border(image, &border_colors, circular));
    }
    let telemetry = collect(pump_rpm, &effect_name, context.fps);
    render_dashboard(
        width,
        height,
        &engine,
        context_3d,
        &profile,
        &telemetry,
        circular,
        Some(&border_colors),
    )
    .map_err(ApiError::internal)
}

async fn lcd_preview(
    State(context): State<AppContext>,
    Path(target): Path<String>,
) -> ApiResult<Response> {
    let image = build_lcd_image(&context, &target)?;
    let mut output = Cursor::new(Vec::new());
    image
        .write_to(&mut output, ImageFormat::Png)
        .map_err(ApiError::internal)?;
    let mut headers = HeaderMap::new();
    headers.insert(header::CONTENT_TYPE, HeaderValue::from_static("image/png"));
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    Ok((headers, output.into_inner()).into_response())
}

#[derive(Debug, Deserialize)]
struct LcdProfilePatch {
    style: Option<String>,
    primary_info: Option<String>,
    secondary_info: Option<String>,
    tertiary_info: Option<String>,
    accent: Option<String>,
    follow_effect: Option<bool>,
}

const LCD_STYLES: &[&str] = &[
    "telemetry",
    "minimal",
    "orbit",
    "ambient",
    "gauge",
    "terminal",
    "split",
    "waveform",
    "aida-core",
    "race-dash",
    "neon-grid",
    "industrial",
    "cyberpunk",
    "thermal-rings",
    "spectrum",
    "blueprint",
    "stealth",
    "hex-monitor",
];
const LCD_INFO: &[&str] = &[
    "clock",
    "date",
    "pump_rpm",
    "effect",
    "cpu_load",
    "memory",
    "gpu_temp",
    "gpu_load",
    "gpu_vram",
    "controller_fps",
];

fn patch_profile(profile: &mut LcdProfile, patch: LcdProfilePatch) -> ApiResult<()> {
    if let Some(value) = patch.style {
        if !LCD_STYLES.contains(&value.as_str()) {
            return Err(ApiError::new(
                StatusCode::UNPROCESSABLE_ENTITY,
                "unknown LCD style",
            ));
        }
        profile.style = value;
    }
    for (target, value) in [
        (&mut profile.primary_info, patch.primary_info),
        (&mut profile.secondary_info, patch.secondary_info),
        (&mut profile.tertiary_info, patch.tertiary_info),
    ] {
        if let Some(value) = value {
            if !LCD_INFO.contains(&value.as_str()) {
                return Err(ApiError::new(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "unknown LCD information field",
                ));
            }
            *target = value;
        }
    }
    if let Some(value) = patch.accent {
        if !valid_color(&value) {
            return Err(ApiError::new(
                StatusCode::UNPROCESSABLE_ENTITY,
                "accent must use #RRGGBB",
            ));
        }
        profile.accent = value.to_uppercase();
    }
    if let Some(value) = patch.follow_effect {
        profile.follow_effect = value;
    }
    Ok(())
}

async fn put_lcd_profile(
    State(context): State<AppContext>,
    Path(target): Path<String>,
    Json(patch): Json<LcdProfilePatch>,
) -> ApiResult<Json<Value>> {
    check_target(&target, false)?;
    let profile = {
        let mut state = context.state.write();
        let profile = state
            .lcd_profiles
            .get_mut(&target)
            .ok_or_else(|| ApiError::new(StatusCode::NOT_FOUND, "Unknown LCD target"))?;
        patch_profile(profile, patch)?;
        let result = profile.clone();
        state.save_lcd_profiles().map_err(ApiError::internal)?;
        result
    };
    if context.hardware.snapshot().running {
        context
            .hardware
            .refresh_lcd(target.clone())
            .await
            .map_err(ApiError::hardware)?;
    }
    Ok(Json(
        json!({"saved": true, "target": target, "profile": profile, "outputs": selected(&snapshot(&context), "lcd")}),
    ))
}

async fn upload_lcd_image(
    State(context): State<AppContext>,
    Path(target): Path<String>,
    body: Bytes,
) -> ApiResult<Json<Value>> {
    check_target(&target, false)?;
    if body.is_empty() || body.len() > 20 * 1024 * 1024 {
        return Err(ApiError::new(
            StatusCode::PAYLOAD_TOO_LARGE,
            "LCD image must be between 1 byte and 20 MiB",
        ));
    }
    let image = image::load_from_memory(&body).map_err(|error| {
        ApiError::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            format!("Invalid image: {error}"),
        )
    })?;
    if u64::from(image.width()) * u64::from(image.height()) > 50_000_000 {
        return Err(ApiError::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invalid image: image dimensions are too large",
        ));
    }
    let path = context.state.read().lcd_image_path(&target);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(ApiError::internal)?;
    }
    image
        .to_rgb8()
        .save_with_format(&path, ImageFormat::Png)
        .map_err(ApiError::internal)?;
    if context.hardware.snapshot().running {
        context
            .hardware
            .refresh_lcd(target.clone())
            .await
            .map_err(ApiError::hardware)?;
    }
    Ok(Json(
        json!({"saved": true, "target": target, "outputs": selected(&snapshot(&context), "lcd")}),
    ))
}

async fn use_lcd_sample(
    State(context): State<AppContext>,
    Path(target): Path<String>,
) -> ApiResult<Json<Value>> {
    check_target(&target, false)?;
    let path = context.state.read().lcd_image_path(&target);
    if path.exists() {
        std::fs::remove_file(path).map_err(ApiError::internal)?;
    }
    if context.hardware.snapshot().running {
        context
            .hardware
            .refresh_lcd(target.clone())
            .await
            .map_err(ApiError::hardware)?;
    }
    Ok(Json(
        json!({"generated": true, "target": target, "outputs": selected(&snapshot(&context), "lcd")}),
    ))
}

async fn refresh_lcd(
    State(context): State<AppContext>,
    Path(target): Path<String>,
) -> ApiResult<Json<Value>> {
    refresh_lcd_inner(&context, &target).await
}

async fn refresh_lcd_inner(context: &AppContext, target: &str) -> ApiResult<Json<Value>> {
    check_target(target, true)?;
    if !context.hardware.snapshot().running {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            "Direct control is not live",
        ));
    }
    context
        .hardware
        .refresh_lcd(target.to_string())
        .await
        .map_err(ApiError::hardware)?;
    Ok(Json(
        json!({"updated": true, "target": target, "outputs": selected(&snapshot(context), "lcd")}),
    ))
}
