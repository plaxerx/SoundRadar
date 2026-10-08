pub mod analyzer;
mod audio;
mod settings;

use std::io::Write;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Emitter, LogicalSize, Manager, PhysicalPosition, State, WindowEvent};
use tauri_plugin_global_shortcut::{Code, ShortcutState};

use analyzer::AnalyzerParams;
use audio::Engine;
use settings::{Settings, TuningPreset};

struct AppState {
    settings: Mutex<Settings>,
    /// Shared with the analyzer thread so slider changes apply instantly.
    params: Arc<Mutex<AnalyzerParams>>,
    engine: Mutex<Option<Engine>>,
    /// Last observed window position, persisted on move (throttled) and close.
    window_pos: Mutex<Option<(i32, i32)>>,
    last_pos_save: Mutex<Instant>,
}

fn restart_engine(app: &AppHandle, state: &AppState) {
    let device = state.settings.lock().unwrap().device.clone();
    let mut engine = state.engine.lock().unwrap();
    if let Some(e) = engine.take() {
        e.stop();
    }
    *engine = Some(Engine::start(app.clone(), device, state.params.clone()));
}

fn apply_window_settings(app: &AppHandle, s: &Settings, resize: bool) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.set_always_on_top(s.always_on_top);
        let _ = window.set_ignore_cursor_events(s.click_through);
        if resize {
            let _ = window.set_size(LogicalSize::new(s.radar_size, s.radar_size));
        }
    }
}

fn push_params(state: &AppState, s: &Settings) {
    let mut p = state.params.lock().unwrap();
    p.sensitivity = s.sensitivity;
    p.rear_bias = s.rear_bias;
    p.comms_filter = s.comms_filter;
    p.band_gains = [s.low_gain, s.mid_gain, s.high_gain];
    p.band_muted = [s.low_muted, s.mid_muted, s.high_muted];
    p.faint_boost = s.faint_boost;
    p.ambient_filter = s.ambient_filter;
    p.self_filter = s.self_filter;
    p.session_log = s.session_log;
}

/// Store, apply, and persist a full settings object. `notify` broadcasts the
/// change to the frontend (used when the change originated backend-side, e.g.
/// a preset hotkey).
fn apply_and_save(
    app: &AppHandle,
    state: &AppState,
    new: Settings,
    notify: bool,
) -> Result<(), String> {
    let (device_changed, size_changed, autostart_changed) = {
        let mut current = state.settings.lock().unwrap();
        let device_changed = current.device != new.device;
        let size_changed = current.radar_size != new.radar_size;
        let autostart_changed = current.start_with_windows != new.start_with_windows;
        *current = new.clone();
        (device_changed, size_changed, autostart_changed)
    };

    push_params(state, &new);
    apply_window_settings(app, &new, size_changed);
    if device_changed {
        restart_engine(app, state);
    }
    if autostart_changed {
        let _ = settings::set_autostart(new.start_with_windows);
    }
    if notify {
        let _ = app.emit("settings-changed", new.clone());
    }
    settings::save(app, &new)
}

#[tauri::command]
fn list_audio_devices() -> Vec<String> {
    audio::list_output_devices()
}

#[tauri::command]
fn get_settings(state: State<AppState>) -> Settings {
    state.settings.lock().unwrap().clone()
}

#[tauri::command]
fn set_settings(app: AppHandle, state: State<AppState>, settings: Settings) -> Result<(), String> {
    apply_and_save(&app, &state, settings, false)
}

#[tauri::command]
fn reset_settings(app: AppHandle, state: State<AppState>) -> Result<Settings, String> {
    // Keep the things that are about *this machine*, reset the tuning.
    let keep = state.settings.lock().unwrap().clone();
    let fresh = Settings {
        device: keep.device.clone(),
        radar_size: keep.radar_size,
        start_with_windows: keep.start_with_windows,
        ..Settings::default()
    };
    apply_and_save(&app, &state, fresh.clone(), true)?;
    Ok(fresh)
}

#[tauri::command]
fn list_presets(app: AppHandle) -> Vec<Option<String>> {
    settings::preset_names(&app)
}

#[tauri::command]
fn save_preset(
    app: AppHandle,
    state: State<AppState>,
    slot: usize,
    name: String,
) -> Result<(), String> {
    let snapshot = state.settings.lock().unwrap().clone();
    let label = if name.trim().is_empty() {
        format!("Preset {}", slot + 1)
    } else {
        name.trim().to_string()
    };
    settings::save_preset(&app, slot, TuningPreset::capture(label, &snapshot))
}

#[tauri::command]
fn load_preset(app: AppHandle, state: State<AppState>, slot: usize) -> Result<Settings, String> {
    let preset =
        settings::load_preset(&app, slot).ok_or_else(|| format!("Preset {} is empty", slot + 1))?;
    let mut next = state.settings.lock().unwrap().clone();
    preset.apply_to(&mut next);
    apply_and_save(&app, &state, next.clone(), true)?;
    Ok(next)
}

#[tauri::command]
fn open_config_dir(app: AppHandle) -> Result<(), String> {
    let dir = settings::config_dir(&app).ok_or("no config dir")?;
    let _ = std::fs::create_dir_all(&dir);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        std::process::Command::new("explorer")
            .arg(dir)
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

fn load_preset_slot(app: &AppHandle, slot: usize) {
    let state = app.state::<AppState>();
    let _ = load_preset(app.clone(), state, slot);
}

fn toggle_click_through(app: &AppHandle) {
    let state = app.state::<AppState>();
    let snapshot = {
        let mut s = state.settings.lock().unwrap();
        s.click_through = !s.click_through;
        s.clone()
    };
    apply_window_settings(app, &snapshot, false);
    let _ = settings::save(app, &snapshot);
    let _ = app.emit("click-through-changed", snapshot.click_through);
}

/// True when the saved point lands on a monitor that still exists. Guards
/// against restoring the window off-screen after a display is unplugged or the
/// layout changes.
fn position_is_visible(window: &tauri::WebviewWindow, x: i32, y: i32) -> bool {
    let Ok(monitors) = window.available_monitors() else {
        return false;
    };
    monitors.iter().any(|m| {
        let p = m.position();
        let s = m.size();
        // Require a reasonable chunk of the title area to be on-screen.
        x >= p.x - 40
            && y >= p.y - 10
            && x < p.x + s.width as i32 - 80
            && y < p.y + s.height as i32 - 60
    })
}

/// Append every panic to `crash.log` in the config folder. Release builds have
/// no console, so a panic otherwise leaves no trace for a tester to send.
fn install_crash_log(dir: PathBuf) {
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let unix = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let thread = std::thread::current().name().unwrap_or("unnamed").to_string();
        let line = format!(
            "unix={unix} v{} thread '{thread}': {info}
",
            env!("CARGO_PKG_VERSION")
        );
        let _ = std::fs::create_dir_all(&dir);
        if let Ok(mut f) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(dir.join("crash.log"))
        {
            let _ = f.write_all(line.as_bytes());
        }
        default_hook(info);
    }));
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_shortcuts(["ctrl+alt+s", "ctrl+alt+1", "ctrl+alt+2", "ctrl+alt+3"])
                .expect("valid shortcuts")
                .with_handler(|app, shortcut, event| {
                    if event.state == ShortcutState::Pressed {
                        match shortcut.key {
                            Code::KeyS => toggle_click_through(app),
                            Code::Digit1 => load_preset_slot(app, 0),
                            Code::Digit2 => load_preset_slot(app, 1),
                            Code::Digit3 => load_preset_slot(app, 2),
                            _ => {}
                        }
                    }
                })
                .build(),
        )
        .on_window_event(|window, event| {
            let app = window.app_handle().clone();
            match event {
                WindowEvent::Moved(pos) => {
                    let state = app.state::<AppState>();
                    *state.window_pos.lock().unwrap() = Some((pos.x, pos.y));
                    // Throttled persist so the position survives a hard kill
                    // (previously it was only written on a clean close).
                    let mut last = state.last_pos_save.lock().unwrap();
                    if last.elapsed() > Duration::from_secs(1) {
                        *last = Instant::now();
                        settings::save_window(&app, pos.x, pos.y);
                    }
                }
                WindowEvent::CloseRequested { .. } | WindowEvent::Destroyed => {
                    let pos = *app.state::<AppState>().window_pos.lock().unwrap();
                    if let Some((x, y)) = pos {
                        settings::save_window(&app, x, y);
                    }
                }
                _ => {}
            }
        })
        .setup(|app| {
            if let Some(dir) = settings::config_dir(app.handle()) {
                install_crash_log(dir);
            }
            let mut loaded = settings::load(app.handle());
            // Reconcile the stored flag with the actual registry state.
            loaded.start_with_windows = settings::autostart_enabled();

            let state = AppState {
                params: Arc::new(Mutex::new(AnalyzerParams {
                    sensitivity: loaded.sensitivity,
                    rear_bias: loaded.rear_bias,
                    comms_filter: loaded.comms_filter,
                    band_gains: [loaded.low_gain, loaded.mid_gain, loaded.high_gain],
                    band_muted: [loaded.low_muted, loaded.mid_muted, loaded.high_muted],
                    faint_boost: loaded.faint_boost,
                    ambient_filter: loaded.ambient_filter,
                    self_filter: loaded.self_filter,
                    session_log: loaded.session_log,
                })),
                settings: Mutex::new(loaded.clone()),
                engine: Mutex::new(None),
                window_pos: Mutex::new(None),
                last_pos_save: Mutex::new(Instant::now()),
            };
            app.manage(state);
            apply_window_settings(app.handle(), &loaded, true);
            if let Some(w) = app.get_webview_window("main") {
                if let Some((x, y)) = settings::load_window(app.handle()) {
                    if position_is_visible(&w, x, y) {
                        let _ = w.set_position(PhysicalPosition::new(x, y));
                    } else {
                        let _ = w.center();
                    }
                }
            }
            restart_engine(app.handle(), &app.state::<AppState>());
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            list_audio_devices,
            get_settings,
            set_settings,
            reset_settings,
            list_presets,
            save_preset,
            load_preset,
            open_config_dir
        ])
        .run(tauri::generate_context!())
        .expect("error while running SoundScout");
}
