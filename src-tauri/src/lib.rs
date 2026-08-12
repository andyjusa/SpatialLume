use std::{
    fs,
    path::{Path, PathBuf},
    sync::Arc,
    thread,
    time::Duration,
};

use axum::{
    Router,
    body::{Body, to_bytes},
    http::{Method, Request, header},
};
use base64::{Engine, engine::general_purpose::STANDARD};
use parking_lot::RwLock;
use serde::{Deserialize, Serialize};
use signalrgb_for_me_native::{
    api::{AppContext, router},
    hardware::{HardwareController, controller_processes, has_complete_layout},
    model::PersistentState,
};
use tauri::{
    AppHandle, Manager, State, WindowEvent,
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
};
use tauri_plugin_autostart::MacosLauncher;
#[cfg(not(debug_assertions))]
use tauri_plugin_autostart::ManagerExt;
use tower::ServiceExt;

const FPS: f64 = 20.0;
const CONFIG_FILES: &[&str] = &[
    "layout.json",
    "effect.json",
    "hardware.json",
    "lcd-profiles.json",
];

struct DesktopState {
    router: Router,
    hardware: HardwareController,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ApiRequest {
    method: String,
    path: String,
    content_type: Option<String>,
    body_text: Option<String>,
    body_base64: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct ApiResponse {
    status: u16,
    content_type: String,
    body: String,
    base64: bool,
}

#[derive(Debug, Deserialize)]
struct StreamDockCommand {
    version: u8,
    source: String,
    command: String,
}

#[tauri::command]
async fn api_request(
    state: State<'_, DesktopState>,
    request: ApiRequest,
) -> Result<ApiResponse, String> {
    dispatch(&state.router, request).await
}

async fn dispatch(router: &Router, request: ApiRequest) -> Result<ApiResponse, String> {
    if !request.path.starts_with("/api/") || request.path.contains("://") {
        return Err("Only local SpatialLume API paths are allowed".into());
    }
    let method = Method::from_bytes(request.method.as_bytes())
        .map_err(|error| format!("Invalid request method: {error}"))?;
    if !matches!(
        method,
        Method::GET | Method::POST | Method::PUT | Method::PATCH
    ) {
        return Err("Unsupported request method".into());
    }

    let bytes = if let Some(encoded) = request.body_base64 {
        STANDARD
            .decode(encoded)
            .map_err(|error| format!("Invalid request body: {error}"))?
    } else {
        request.body_text.unwrap_or_default().into_bytes()
    };
    let mut builder = Request::builder().method(method).uri(&request.path);
    if let Some(content_type) = request.content_type {
        builder = builder.header(header::CONTENT_TYPE, content_type);
    }
    let request = builder
        .body(Body::from(bytes))
        .map_err(|error| format!("Cannot build local request: {error}"))?;
    let response = router
        .clone()
        .oneshot(request)
        .await
        .map_err(|error| format!("Rust core request failed: {error}"))?;
    let status = response.status().as_u16();
    let content_type = response
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .unwrap_or("application/octet-stream")
        .to_string();
    let bytes = to_bytes(response.into_body(), 32 * 1024 * 1024)
        .await
        .map_err(|error| format!("Cannot read Rust core response: {error}"))?;
    let textual = content_type.starts_with("text/")
        || content_type.starts_with("application/json")
        || content_type.ends_with("+json");
    let (body, base64) = if textual {
        match String::from_utf8(bytes.to_vec()) {
            Ok(value) => (value, false),
            Err(_) => (STANDARD.encode(&bytes), true),
        }
    } else {
        (STANDARD.encode(&bytes), true)
    };

    Ok(ApiResponse {
        status,
        content_type,
        body,
        base64,
    })
}

fn streamdock_request(command: &str) -> Result<ApiRequest, String> {
    let (method, path, body_text) = if let Some(pattern) = command.strip_prefix("pattern:") {
        if pattern.is_empty()
            || !pattern
                .chars()
                .all(|character| character.is_ascii_alphanumeric() || character == '-')
        {
            return Err("invalid pattern id".into());
        }
        ("POST", format!("/api/patterns/{pattern}"), None)
    } else if let Some(value) = command.strip_prefix("brightness:") {
        let brightness = value
            .parse::<u8>()
            .map_err(|_| "brightness must be an integer")?;
        if brightness > 100 {
            return Err("brightness must be between 0 and 100".into());
        }
        (
            "PUT",
            "/api/effect".into(),
            Some(serde_json::json!({"brightness": brightness}).to_string()),
        )
    } else if let Some(value) = command.strip_prefix("pump:") {
        let pump_rpm = value
            .parse::<u16>()
            .map_err(|_| "pump RPM must be an integer")?;
        if !(1600..=2450).contains(&pump_rpm) {
            return Err("pump RPM must be between 1600 and 2450".into());
        }
        (
            "PUT",
            "/api/controls".into(),
            Some(serde_json::json!({"pump_rpm": pump_rpm}).to_string()),
        )
    } else {
        match command {
            "takeover" => ("POST", "/api/takeover".into(), None),
            "release" => ("POST", "/api/release".into(), None),
            _ => return Err("unsupported Stream Dock command".into()),
        }
    };
    Ok(ApiRequest {
        method: method.into(),
        path,
        content_type: body_text.as_ref().map(|_| "application/json".to_string()),
        body_text,
        body_base64: None,
    })
}

fn process_streamdock_file(router: &Router, command_path: &Path) -> Result<(), String> {
    let metadata = fs::metadata(command_path).map_err(|error| error.to_string())?;
    if metadata.len() > 4096 {
        return Err("Stream Dock command file is too large".into());
    }
    let bytes = fs::read(command_path).map_err(|error| error.to_string())?;
    let envelope: StreamDockCommand =
        serde_json::from_slice(&bytes).map_err(|error| error.to_string())?;
    if envelope.version != 1 || envelope.source != "mira-studio" {
        return Err("unsupported Stream Dock command envelope".into());
    }
    let request = streamdock_request(&envelope.command)?;
    let response = tauri::async_runtime::block_on(dispatch(router, request))?;
    if !(200..300).contains(&response.status) {
        return Err(format!(
            "SpatialLume API returned {}: {}",
            response.status, response.body
        ));
    }
    Ok(())
}

fn start_streamdock_bridge(router: Router, data_dir: PathBuf) {
    thread::spawn(move || {
        let command_path = data_dir.join("streamdock-command.json");
        let processing_path = data_dir.join("streamdock-command.processing.json");
        let result_path = data_dir.join("streamdock-result.json");
        loop {
            let has_command =
                processing_path.is_file() || fs::rename(&command_path, &processing_path).is_ok();
            if has_command {
                let result = process_streamdock_file(&router, &processing_path);
                let payload = match &result {
                    Ok(()) => serde_json::json!({"ok": true}),
                    Err(error) => serde_json::json!({"ok": false, "error": error}),
                };
                if let Ok(bytes) = serde_json::to_vec_pretty(&payload)
                    && let Err(error) = fs::write(&result_path, bytes)
                {
                    eprintln!("cannot write Stream Dock result: {error}");
                }
                // Malformed and unsupported commands are consumed too, preventing a busy loop.
                let _ = fs::remove_file(&processing_path);
            }
            thread::sleep(Duration::from_millis(200));
        }
    });
}

fn show_main_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
}

fn workspace_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("src-tauri is inside the project")
        .to_path_buf()
}

fn seed_data(app: &AppHandle) -> Result<(PathBuf, PathBuf), Box<dyn std::error::Error>> {
    let workspace = workspace_root();
    let resource = app
        .path()
        .resource_dir()
        .unwrap_or_else(|_| workspace.clone());
    let source_root = if resource.join("data/layout.json").is_file() {
        resource.clone()
    } else {
        workspace.clone()
    };
    let data_dir = app.path().app_data_dir()?.join("data");
    fs::create_dir_all(&data_dir)?;
    for name in CONFIG_FILES {
        let destination = data_dir.join(name);
        if !destination.exists() {
            fs::copy(source_root.join("data").join(name), &destination)?;
        }
    }
    let tinyuz = PathBuf::from("signalrgb_for_me/vendor/tinyuz/windows-x64/tinyuz.exe");
    let project_root = if resource.join(&tinyuz).is_file() {
        resource
    } else {
        workspace
    };
    Ok((data_dir, project_root))
}

fn build_tray(app: &tauri::App) -> tauri::Result<()> {
    let show = MenuItem::with_id(app, "show", "Open SpatialLume", true, None::<&str>)?;
    let resume = MenuItem::with_id(app, "resume", "Resume hardware control", true, None::<&str>)?;
    let pause = MenuItem::with_id(app, "pause", "Pause hardware control", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quit SpatialLume", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&show, &resume, &pause, &quit])?;
    let mut tray = TrayIconBuilder::with_id("spatiallume")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .tooltip("SpatialLume · 20 FPS RGB/LCD control")
        .on_menu_event(|app, event| match event.id.as_ref() {
            "show" => show_main_window(app),
            "resume" => {
                let hardware = app.state::<DesktopState>().hardware.clone();
                tauri::async_runtime::spawn(async move {
                    let _ = hardware.takeover().await;
                });
            }
            "pause" => {
                let hardware = app.state::<DesktopState>().hardware.clone();
                tauri::async_runtime::spawn(async move {
                    let _ = hardware.release().await;
                });
            }
            "quit" => {
                let app = app.clone();
                let hardware = app.state::<DesktopState>().hardware.clone();
                tauri::async_runtime::spawn(async move {
                    let _ = hardware.release().await;
                    app.exit(0);
                });
            }
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                show_main_window(tray.app_handle());
            }
        });
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    tray.build(app)?;
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            show_main_window(app);
        }))
        .plugin(tauri_plugin_autostart::init(
            MacosLauncher::LaunchAgent,
            Some(vec!["--autostart"]),
        ))
        .invoke_handler(tauri::generate_handler![api_request])
        .setup(|app| {
            let (data_dir, project_root) = seed_data(app.handle())?;
            let persistent = PersistentState::load(&data_dir)?;
            let state = Arc::new(RwLock::new(persistent));
            let hardware = HardwareController::new(state.clone(), project_root.clone(), FPS);
            let context = AppContext {
                state: state.clone(),
                hardware: hardware.clone(),
                project_root,
                fps: FPS,
            };
            app.manage(DesktopState {
                router: router(context),
                hardware: hardware.clone(),
            });
            start_streamdock_bridge(app.state::<DesktopState>().router.clone(), data_dir);
            build_tray(app)?;

            #[cfg(not(debug_assertions))]
            if let Err(error) = app.autolaunch().enable() {
                eprintln!("cannot enable SpatialLume autostart: {error}");
            }
            if std::env::args().any(|argument| argument == "--autostart")
                && let Some(window) = app.get_webview_window("main")
            {
                let _ = window.hide();
            }
            if has_complete_layout(&state.read()) && controller_processes().is_empty() {
                tauri::async_runtime::spawn(async move {
                    if let Err(error) = hardware.takeover().await {
                        eprintln!("automatic hardware takeover failed: {error}");
                    }
                });
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                let _ = window.hide();
            }
        })
        .run(tauri::generate_context!())
        .expect("error while running SpatialLume");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn in_process_api_serves_the_saved_layout_without_a_socket() {
        let root = workspace_root();
        let persistent = PersistentState::load(root.join("data")).expect("test data loads");
        let state = Arc::new(RwLock::new(persistent));
        let hardware = HardwareController::new(state.clone(), root.clone(), FPS);
        let service = router(AppContext {
            state,
            hardware,
            project_root: root,
            fps: FPS,
        });
        let response = tauri::async_runtime::block_on(dispatch(
            &service,
            ApiRequest {
                method: "GET".into(),
                path: "/api/layout".into(),
                content_type: None,
                body_text: None,
                body_base64: None,
            },
        ))
        .expect("in-process request succeeds");
        assert_eq!(response.status, 200);
        assert!(!response.base64);
        let value: serde_json::Value = serde_json::from_str(&response.body).expect("layout json");
        assert_eq!(value["led_count"], 369);
    }

    #[test]
    fn streamdock_commands_map_to_existing_internal_api_routes() {
        let pattern = streamdock_request("pattern:aurora-curtain-3d").expect("pattern command");
        assert_eq!(pattern.method, "POST");
        assert_eq!(pattern.path, "/api/patterns/aurora-curtain-3d");

        let brightness = streamdock_request("brightness:40").expect("brightness command");
        assert_eq!(brightness.method, "PUT");
        assert_eq!(brightness.path, "/api/effect");
        assert_eq!(brightness.body_text.as_deref(), Some("{\"brightness\":40}"));

        let pump = streamdock_request("pump:2450").expect("pump command");
        assert_eq!(pump.path, "/api/controls");
        assert_eq!(pump.body_text.as_deref(), Some("{\"pump_rpm\":2450}"));
    }

    #[test]
    fn streamdock_bridge_rejects_unbounded_or_unknown_commands() {
        assert!(streamdock_request("brightness:101").is_err());
        assert!(streamdock_request("pump:1599").is_err());
        assert!(streamdock_request("pump:2451").is_err());
        assert!(streamdock_request("shell:calc.exe").is_err());
        assert!(streamdock_request("pattern:").is_err());
        assert!(streamdock_request("pattern:../../escape").is_err());
    }
}
