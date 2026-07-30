mod analyzer;
mod audio;
mod settings;

use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Emitter, LogicalSize, Manager, State, WindowEvent};
use tauri_plugin_global_shortcut::{Code, ShortcutState};

use analyzer::AnalyzerParams;
use audio::Engine;
use settings::Settings;

struct AppState {
    settings: Mutex<Settings>,
    /// Shared with the analyzer thread so slider changes apply instantly.
    params: Arc<Mutex<AnalyzerParams>>,
    engine: Mutex<Option<Engine>>,
    /// Last observed window position, persisted on close.
    window_pos: Mutex<Option<(i32, i32)>>,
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

/// Store, apply, and persist a full settings object. `notify` broadcasts the
/// change to the frontend (used when the change originated backend-side, e.g.
/// a preset hotkey).
fn apply_and_save(app: &AppHandle, state: &AppState, new: Settings, notify: bool) -> Result<(), String> {
    let (device_changed, size_changed) = {
        let mut current = state.settings.lock().unwrap();
        let device_changed = current.device != new.device;
        let size_changed = current.radar_size != new.radar_size;
        *current = new.clone();
        (device_changed, size_changed)
    };

    {
        let mut p = state.params.lock().unwrap();
        p.sensitivity = new.sensitivity;
        p.rear_bias = new.rear_bias;
        p.comms_filter = new.comms_filter;
        p.band_gains = [new.low_gain, new.mid_gain, new.high_gain];
        p.faint_boost = new.faint_boost;
        p.ambient_filter = new.ambient_filter;
        p.self_filter = new.self_filter;
        p.session_log = new.session_log;
    }
    apply_window_settings(app, &new, size_changed);
    if device_changed {
        restart_engine(app, state);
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
fn save_preset(app: AppHandle, state: State<AppState>, slot: usize) -> Result<(), String> {
    let snapshot = state.settings.lock().unwrap().clone();
    settings::save_preset(&app, slot, &snapshot)
}

#[tauri::command]
fn load_preset(app: AppHandle, state: State<AppState>, slot: usize) -> Result<(), String> {
    match settings::load_preset(&app, slot) {
        Some(s) => apply_and_save(&app, &state, s, true),
        None => Err(format!("preset {} is empty", slot + 1)),
    }
}

fn load_preset_slot(app: &AppHandle, slot: usize) {
    if let Some(s) = settings::load_preset(app, slot) {
        let state = app.state::<AppState>();
        let _ = apply_and_save(app, &state, s, true);
    }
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
            let loaded = settings::load(app.handle());
            let state = AppState {
                params: Arc::new(Mutex::new(AnalyzerParams {
                    sensitivity: loaded.sensitivity,
                    rear_bias: loaded.rear_bias,
                    comms_filter: loaded.comms_filter,
                    band_gains: [loaded.low_gain, loaded.mid_gain, loaded.high_gain],
                    faint_boost: loaded.faint_boost,
                    ambient_filter: loaded.ambient_filter,
                    self_filter: loaded.self_filter,
                    session_log: loaded.session_log,
                })),
                settings: Mutex::new(loaded.clone()),
                engine: Mutex::new(None),
                window_pos: Mutex::new(None),
            };
            app.manage(state);
            apply_window_settings(app.handle(), &loaded, true);
            if let Some((x, y)) = settings::load_window(app.handle()) {
                if let Some(w) = app.get_webview_window("main") {
                    let _ = w.set_position(tauri::PhysicalPosition::new(x, y));
                }
            }
            restart_engine(app.handle(), &app.state::<AppState>());
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            list_audio_devices,
            get_settings,
            set_settings,
            save_preset,
            load_preset
        ])
        .run(tauri::generate_context!())
        .expect("error while running SoundScout");
}
