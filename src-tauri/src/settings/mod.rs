use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;
use tauri::{AppHandle, Manager};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub device: Option<String>,
    pub sensitivity: f32,
    pub rear_bias: f32,
    pub comms_filter: bool,
    pub low_gain: f32,
    pub mid_gain: f32,
    pub high_gain: f32,
    pub faint_boost: f32,
    pub arc_width: f32,
    pub ambient_filter: f32,
    pub self_filter: f32,
    pub rear_alert: bool,
    pub display_mode: String,
    pub session_log: bool,
    pub low_muted: bool,
    pub mid_muted: bool,
    pub high_muted: bool,
    pub radar_size: u32,
    pub opacity: f32,
    pub always_on_top: bool,
    pub click_through: bool,
    pub theme: String,
    pub high_contrast: bool,
    pub palette: String,
    pub ui_scale: f32,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            device: None,
            sensitivity: 0.25,
            rear_bias: 0.5,
            comms_filter: true,
            low_gain: 1.0,
            mid_gain: 1.0,
            high_gain: 1.0,
            faint_boost: 0.7,
            arc_width: 0.7,
            ambient_filter: 0.6,
            self_filter: 0.5,
            rear_alert: true,
            display_mode: "wedges".into(),
            session_log: false,
            low_muted: false,
            mid_muted: false,
            high_muted: false,
            radar_size: 350,
            opacity: 1.0,
            always_on_top: true,
            click_through: false,
            theme: "dark".into(),
            high_contrast: false,
            palette: "default".into(),
            ui_scale: 1.0,
        }
    }
}

fn settings_path(app: &AppHandle) -> Option<PathBuf> {
    let dir = app.path().app_config_dir().ok()?;
    Some(dir.join("settings.json"))
}

pub fn load(app: &AppHandle) -> Settings {
    settings_path(app)
        .and_then(|p| fs::read_to_string(p).ok())
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub fn save(app: &AppHandle, settings: &Settings) -> Result<(), String> {
    let path = settings_path(app).ok_or("no config dir")?;
    write_json(&path, settings)
}

fn write_json<T: Serialize>(path: &PathBuf, value: &T) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let json = serde_json::to_string_pretty(value).map_err(|e| e.to_string())?;
    fs::write(path, json).map_err(|e| e.to_string())
}

// --- window position persistence (separate file so the frontend's settings
// round-trip can never clobber it) ---

#[derive(Serialize, Deserialize)]
struct WindowPos {
    x: i32,
    y: i32,
}

fn window_path(app: &AppHandle) -> Option<PathBuf> {
    Some(app.path().app_config_dir().ok()?.join("window.json"))
}

pub fn load_window(app: &AppHandle) -> Option<(i32, i32)> {
    let p: WindowPos = serde_json::from_str(&fs::read_to_string(window_path(app)?).ok()?).ok()?;
    Some((p.x, p.y))
}

pub fn save_window(app: &AppHandle, x: i32, y: i32) {
    if let Some(path) = window_path(app) {
        let _ = write_json(&path, &WindowPos { x, y });
    }
}

// --- preset slots (3), loadable via Ctrl+Alt+1/2/3 ---

fn presets_path(app: &AppHandle) -> Option<PathBuf> {
    Some(app.path().app_config_dir().ok()?.join("presets.json"))
}

fn read_presets(app: &AppHandle) -> Vec<Option<Settings>> {
    let loaded: Option<Vec<Option<Settings>>> = presets_path(app)
        .and_then(|p| fs::read_to_string(p).ok())
        .and_then(|s| serde_json::from_str(&s).ok());
    let mut v = loaded.unwrap_or_default();
    v.resize_with(3, || None);
    v
}

pub fn load_preset(app: &AppHandle, slot: usize) -> Option<Settings> {
    read_presets(app).into_iter().nth(slot).flatten()
}

pub fn save_preset(app: &AppHandle, slot: usize, settings: &Settings) -> Result<(), String> {
    let mut presets = read_presets(app);
    if slot >= presets.len() {
        return Err("invalid preset slot".into());
    }
    presets[slot] = Some(settings.clone());
    let path = presets_path(app).ok_or("no config dir")?;
    write_json(&path, &presets)
}
