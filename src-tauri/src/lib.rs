pub mod engine;
pub mod profile;
pub mod wav;

mod audio;
mod overlay;
mod settings;

use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, State, WindowEvent, Wry};
use tauri_plugin_global_shortcut::{Code, ShortcutState};

use audio::{lock, AudioConfig, AudioSystem, Shared};
use engine::classify::{summarize, Classifier};
use profile::{Profile, Signature};
use settings::{Settings, WindowState};

const SETTINGS_LABEL: &str = "settings";

struct AppState {
    settings: Mutex<Settings>,
    profile: Mutex<Profile>,
    shared: Arc<Shared>,
    audio: Mutex<Option<AudioSystem>>,
    audio_config: Mutex<AudioConfig>,
    channel_test_busy: Arc<AtomicBool>,
    config_dir: PathBuf,
    last_window_save: Mutex<Instant>,
    overlay_item: Mutex<Option<CheckMenuItem<Wry>>>,
}

fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn restart_audio(app: &AppHandle, state: &AppState, config: AudioConfig) {
    let mut audio = lock(&state.audio);
    if let Some(a) = audio.take() {
        a.stop();
    }
    *lock(&state.audio_config) = config.clone();
    audio::diag(&format!(
        "audio start: capture={:?} passthrough={:?} buffer={} ms",
        config.capture_device, config.passthrough_device, config.passthrough_buffer_ms
    ));
    *audio = Some(AudioSystem::start(app.clone(), config, state.shared.clone()));
}

fn set_profile(app: &AppHandle, state: &AppState, p: Profile) {
    *state
        .shared
        .classifier
        .write()
        .unwrap_or_else(|e| e.into_inner()) = Arc::new(Classifier::from_profile(&p));
    *lock(&state.profile) = p.clone();
    let _ = app.emit("profile-changed", p);
}

fn sync_overlay(app: &AppHandle) {
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        let state = handle.state::<AppState>();
        let s = lock(&state.settings).clone();
        overlay::sync(&handle, &s);
        if let Some((_, g)) = overlay::geometry(&handle, &s) {
            let _ = handle.emit("overlay-geometry", g);
        }
        let item = lock(&state.overlay_item).clone();
        if let Some(item) = item {
            let _ = item.set_checked(s.overlay_enabled);
        }
    });
}

/// Store, apply and persist a full settings object.
fn apply_settings(app: &AppHandle, state: &AppState, new: Settings) -> Result<(), String> {
    let old = {
        let mut current = lock(&state.settings);
        std::mem::replace(&mut *current, new.clone())
    };
    *lock(&state.shared.params) = new.engine_params();
    state.shared.passthrough_gain.store(
        new.passthrough_volume.clamp(0.0, 2.0).to_bits(),
        std::sync::atomic::Ordering::Relaxed,
    );
    let audio = new.audio_config();
    if audio != *lock(&state.audio_config) {
        restart_audio(app, state, audio);
    }
    if old.profile != new.profile {
        let p = profile::load(&state.config_dir, &new.profile);
        set_profile(app, state, p);
    }
    if !old.overlay_geometry_eq(&new) {
        sync_overlay(app);
    }
    if old.start_with_windows != new.start_with_windows {
        let _ = settings::set_autostart(new.start_with_windows);
    }
    let _ = app.emit("settings-changed", new.clone());
    settings::save(app, &new)
}

// --- commands ----------------------------------------------------------------

#[tauri::command]
fn get_settings(state: State<AppState>) -> Settings {
    lock(&state.settings).clone()
}

#[tauri::command]
fn set_settings(app: AppHandle, state: State<AppState>, mut settings: Settings) -> Result<(), String> {
    settings.config_version = settings::CONFIG_VERSION;
    apply_settings(&app, &state, settings)
}

#[tauri::command]
fn reset_settings(app: AppHandle, state: State<AppState>) -> Result<Settings, String> {
    // Keep what is about this machine; reset the look and the tuning.
    let keep = lock(&state.settings).clone();
    let fresh = Settings {
        capture_device: keep.capture_device,
        passthrough_enabled: keep.passthrough_enabled,
        passthrough_device: keep.passthrough_device,
        monitor: keep.monitor,
        profile: keep.profile,
        start_with_windows: keep.start_with_windows,
        start_minimized: keep.start_minimized,
        ..Settings::default()
    };
    apply_settings(&app, &state, fresh.clone())?;
    Ok(fresh)
}

#[tauri::command]
fn list_audio_devices() -> Vec<audio::DeviceInfo> {
    audio::list_output_devices()
}

#[tauri::command]
fn list_monitors(app: AppHandle) -> Vec<overlay::MonitorInfo> {
    overlay::list_monitors(&app)
}

#[tauri::command]
fn get_status(state: State<AppState>) -> audio::Status {
    lock(&state.shared.status).clone()
}

#[tauri::command]
fn overlay_geometry(app: AppHandle, state: State<AppState>) -> Option<overlay::OverlayGeometry> {
    let s = lock(&state.settings).clone();
    overlay::geometry(&app, &s).map(|(_, g)| g)
}

#[tauri::command]
fn list_profiles(state: State<AppState>) -> Vec<profile::ProfileInfo> {
    profile::list(&state.config_dir)
}

#[tauri::command]
fn get_profile(state: State<AppState>) -> Profile {
    lock(&state.profile).clone()
}

#[tauri::command]
fn save_profile(app: AppHandle, state: State<AppState>, profile: Profile) -> Result<(), String> {
    profile::save(&state.config_dir, &profile)?;
    set_profile(&app, &state, profile);
    Ok(())
}

#[tauri::command]
fn reset_profile(app: AppHandle, state: State<AppState>) -> Result<Profile, String> {
    let id = lock(&state.profile).id.clone();
    let p = profile::reset(&state.config_dir, &id)?;
    set_profile(&app, &state, p.clone());
    Ok(p)
}

#[tauri::command]
fn learn_start(state: State<AppState>, category: String, name: String) {
    lock(&state.shared.control).learn = Some(audio::Learn {
        category,
        name,
        examples: Vec::new(),
    });
}

#[tauri::command]
fn learn_cancel(state: State<AppState>) {
    lock(&state.shared.control).learn = None;
}

/// Turn the sounds captured since `learn_start` into a signature and save it
/// in the active profile.
#[tauri::command]
fn learn_finish(app: AppHandle, state: State<AppState>) -> Result<Signature, String> {
    let learn = lock(&state.shared.control)
        .learn
        .take()
        .ok_or("Not learning")?;
    if learn.examples.len() < 3 {
        return Err(format!(
            "Only {} sound(s) captured; need at least 3. Fire the weapon several times while learning.",
            learn.examples.len()
        ));
    }
    let (shape, decay_db, attack_db, centroid_hz) =
        summarize(&learn.examples).ok_or("No usable sounds captured")?;
    let mut p = lock(&state.profile).clone();
    let sig = Signature {
        id: format!("sig-{}-{}", now_unix(), p.signatures.len()),
        category: learn.category,
        name: if learn.name.trim().is_empty() {
            "Signature".into()
        } else {
            learn.name.trim().to_string()
        },
        shape,
        decay_db,
        attack_db,
        centroid_hz,
        examples: learn.examples.len() as u32,
        created_unix: now_unix(),
    };
    p.signatures.push(sig.clone());
    profile::save(&state.config_dir, &p)?;
    set_profile(&app, &state, p);
    Ok(sig)
}

#[tauri::command]
fn delete_signature(app: AppHandle, state: State<AppState>, id: String) -> Result<(), String> {
    let mut p = lock(&state.profile).clone();
    p.signatures.retain(|s| s.id != id);
    profile::save(&state.config_dir, &p)?;
    set_profile(&app, &state, p);
    Ok(())
}

#[tauri::command]
fn test_pattern(state: State<AppState>, seconds: f32) {
    lock(&state.shared.control).test_pattern_until = if seconds > 0.0 {
        Some(Instant::now() + Duration::from_secs_f32(seconds.min(60.0)))
    } else {
        None
    };
}

#[tauri::command]
fn channel_test(app: AppHandle, state: State<AppState>) {
    let device = lock(&state.settings).capture_device.clone();
    audio::channel_test(app, device, state.channel_test_busy.clone());
}

#[tauri::command]
fn record_start(state: State<AppState>) {
    lock(&state.shared.control).record_to = Some(state.config_dir.join("recordings"));
}

#[tauri::command]
fn record_stop(state: State<AppState>) {
    lock(&state.shared.control).stop_recording = true;
}

#[tauri::command]
fn open_config_dir(state: State<AppState>) -> Result<(), String> {
    let dir = state.config_dir.clone();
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

#[tauri::command]
fn quit_app(app: AppHandle) {
    shutdown(&app);
    app.exit(0);
}

// --- window, tray, hotkeys ---------------------------------------------------

fn show_settings(app: &AppHandle) {
    if let Some(w) = app.get_webview_window(SETTINGS_LABEL) {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
}

fn toggle_settings(app: &AppHandle) {
    if let Some(w) = app.get_webview_window(SETTINGS_LABEL) {
        if w.is_visible().unwrap_or(false) && !w.is_minimized().unwrap_or(false) {
            let _ = w.hide();
        } else {
            show_settings(app);
        }
    }
}

fn toggle_overlay(app: &AppHandle) {
    let state = app.state::<AppState>();
    let mut next = lock(&state.settings).clone();
    next.overlay_enabled = !next.overlay_enabled;
    let _ = apply_settings(app, &state, next);
}

fn start_test_pattern(app: &AppHandle) {
    let state = app.state::<AppState>();
    lock(&state.shared.control).test_pattern_until = Some(Instant::now() + Duration::from_secs(6));
}

fn save_settings_window(app: &AppHandle) {
    let Some(w) = app.get_webview_window(SETTINGS_LABEL) else {
        return;
    };
    let maximized = w.is_maximized().unwrap_or(false);
    if w.is_minimized().unwrap_or(false) {
        return;
    }
    let (Ok(pos), Ok(size)) = (w.outer_position(), w.inner_size()) else {
        return;
    };
    let mut ws = WindowState {
        x: pos.x,
        y: pos.y,
        width: size.width,
        height: size.height,
        maximized,
    };
    if maximized {
        // Keep the restored geometry from before.
        if let Some(prev) = settings::load_window(app) {
            ws = WindowState {
                maximized: true,
                ..prev
            };
        }
    }
    settings::save_window(app, &ws);
}

/// True when a decent part of the saved window lands on a current monitor.
fn window_is_visible(app: &AppHandle, ws: &WindowState) -> bool {
    let Ok(monitors) = app.available_monitors() else {
        return false;
    };
    monitors.iter().any(|m| {
        let p = m.position();
        let s = m.size();
        ws.x + 120 > p.x
            && ws.y + 20 > p.y
            && ws.x < p.x + s.width as i32 - 120
            && ws.y < p.y + s.height as i32 - 60
    })
}

fn restore_settings_window(app: &AppHandle, show: bool) {
    let Some(w) = app.get_webview_window(SETTINGS_LABEL) else {
        return;
    };
    match settings::load_window(app) {
        Some(ws) if window_is_visible(app, &ws) => {
            let _ = w.set_size(PhysicalSize::new(ws.width.max(640), ws.height.max(480)));
            let _ = w.set_position(PhysicalPosition::new(ws.x, ws.y));
            if ws.maximized {
                let _ = w.maximize();
            }
        }
        _ => {
            let _ = w.center();
        }
    }
    if show {
        let _ = w.show();
        let _ = w.set_focus();
    }
}

fn build_tray(app: &AppHandle, overlay_on: bool) -> tauri::Result<()> {
    let show = MenuItem::with_id(app, "show", "Settings", true, None::<&str>)?;
    let overlay = CheckMenuItem::with_id(app, "overlay", "Border overlay", true, overlay_on, None::<&str>)?;
    let test = MenuItem::with_id(app, "test", "Test pattern", true, None::<&str>)?;
    let sep = PredefinedMenuItem::separator(app)?;
    let quit = MenuItem::with_id(app, "quit", "Quit SoundScout", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&show, &overlay, &test, &sep, &quit])?;
    {
        let state = app.state::<AppState>();
        *lock(&state.overlay_item) = Some(overlay);
    }
    let mut builder = TrayIconBuilder::with_id("main")
        .tooltip("SoundScout")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id.as_ref() {
            "show" => show_settings(app),
            "overlay" => toggle_overlay(app),
            "test" => start_test_pattern(app),
            "quit" => {
                shutdown(app);
                app.exit(0);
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
                show_settings(tray.app_handle());
            }
        });
    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }
    builder.build(app)?;
    Ok(())
}

fn shutdown(app: &AppHandle) {
    save_settings_window(app);
    let state = app.state::<AppState>();
    let audio = lock(&state.audio).take();
    if let Some(a) = audio {
        a.stop();
    }
}

/// Append every panic to `crash.log` in the config folder; release builds have
/// no console.
fn install_crash_log(dir: PathBuf) {
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let thread = std::thread::current().name().unwrap_or("unnamed").to_string();
        let line = format!(
            "unix={} v{} thread '{thread}': {info}\n",
            now_unix(),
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
    let start_hidden = std::env::args().any(|a| a == "--minimized");
    tauri::Builder::default()
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_shortcuts(["ctrl+alt+o", "ctrl+alt+s", "ctrl+alt+t"])
                .expect("valid shortcuts")
                .with_handler(|app, shortcut, event| {
                    if event.state == ShortcutState::Pressed {
                        match shortcut.key {
                            Code::KeyO => toggle_overlay(app),
                            Code::KeyS => toggle_settings(app),
                            Code::KeyT => start_test_pattern(app),
                            _ => {}
                        }
                    }
                })
                .build(),
        )
        .on_window_event(|window, event| {
            if window.label() != SETTINGS_LABEL {
                return;
            }
            let app = window.app_handle().clone();
            match event {
                WindowEvent::Moved(_) | WindowEvent::Resized(_) => {
                    let state = app.state::<AppState>();
                    let mut last = lock(&state.last_window_save);
                    if last.elapsed() > Duration::from_millis(700) {
                        *last = Instant::now();
                        drop(last);
                        save_settings_window(&app);
                    }
                }
                WindowEvent::CloseRequested { api, .. } => {
                    // Closing the settings window keeps the border running;
                    // the tray icon brings it back or quits.
                    save_settings_window(&app);
                    api.prevent_close();
                    let _ = window.hide();
                }
                _ => {}
            }
        })
        .setup(move |app| {
            let config_dir = settings::config_dir(app.handle()).ok_or("no config dir")?;
            install_crash_log(config_dir.clone());
            audio::set_log_dir(config_dir.clone());
            let mut loaded = settings::load(app.handle());
            loaded.start_with_windows = settings::autostart_enabled();
            let prof = profile::load(&config_dir, &loaded.profile);
            let shared = Arc::new(Shared::new(
                loaded.engine_params(),
                Classifier::from_profile(&prof),
                loaded.passthrough_volume,
            ));
            app.manage(AppState {
                settings: Mutex::new(loaded.clone()),
                profile: Mutex::new(prof),
                shared,
                audio: Mutex::new(None),
                audio_config: Mutex::new(AudioConfig::default()),
                channel_test_busy: Arc::new(AtomicBool::new(false)),
                config_dir,
                last_window_save: Mutex::new(Instant::now()),
                overlay_item: Mutex::new(None),
            });
            let handle = app.handle().clone();
            let state = app.state::<AppState>();
            restart_audio(&handle, &state, loaded.audio_config());
            build_tray(&handle, loaded.overlay_enabled)?;
            overlay::sync(&handle, &loaded);
            restore_settings_window(&handle, !(start_hidden || loaded.start_minimized));

            // Keep the border above borderless games that claim topmost.
            let raiser = handle.clone();
            std::thread::spawn(move || loop {
                std::thread::sleep(Duration::from_secs(3));
                let h = raiser.clone();
                let _ = raiser.run_on_main_thread(move || overlay::raise(&h));
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_settings,
            set_settings,
            reset_settings,
            list_audio_devices,
            list_monitors,
            get_status,
            overlay_geometry,
            list_profiles,
            get_profile,
            save_profile,
            reset_profile,
            learn_start,
            learn_cancel,
            learn_finish,
            delete_signature,
            test_pattern,
            channel_test,
            record_start,
            record_stop,
            open_config_dir,
            quit_app
        ])
        .run(tauri::generate_context!())
        .expect("error while running SoundScout");
}
