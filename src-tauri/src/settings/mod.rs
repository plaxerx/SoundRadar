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
    pub ambient_filter: f32,
    pub self_filter: f32,
    pub arc_width: f32,
    pub rear_alert: bool,
    pub display_mode: String,
    pub contact_hold_ms: u32,
    pub bearing_readout: bool,
    pub transient_focus: f32,
    pub proximity_rings: bool,
    pub session_log: bool,
    pub low_muted: bool,
    pub mid_muted: bool,
    pub high_muted: bool,
    pub radar_size: u32,
    pub opacity: f32,
    pub always_on_top: bool,
    pub click_through: bool,
    pub start_with_windows: bool,
    pub theme: String,
    pub high_contrast: bool,
    pub palette: String,
    /// Used when `palette == "custom"`.
    pub color_low: String,
    pub color_mid: String,
    pub color_high: String,
    pub color_smart: String,
    pub ui_scale: f32,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            device: None,
            sensitivity: 0.5,
            rear_bias: 0.5,
            comms_filter: true,
            low_gain: 1.0,
            mid_gain: 1.0,
            high_gain: 1.0,
            faint_boost: 0.35,
            ambient_filter: 0.6,
            self_filter: 0.4,
            arc_width: 0.28,
            rear_alert: true,
            display_mode: "wedges".into(),
            contact_hold_ms: 4000,
            bearing_readout: true,
            transient_focus: 0.75,
            proximity_rings: true,
            session_log: false,
            low_muted: false,
            mid_muted: false,
            high_muted: false,
            radar_size: 350,
            opacity: 1.0,
            always_on_top: true,
            click_through: false,
            start_with_windows: false,
            theme: "dark".into(),
            high_contrast: false,
            palette: "default".into(),
            color_low: "#ff8c42".into(),
            color_mid: "#ffd166".into(),
            color_high: "#4cc9f0".into(),
            color_smart: "#3dd68c".into(),
            ui_scale: 1.0,
        }
    }
}

/// The subset of settings a preset captures.
///
/// Presets used to snapshot the *whole* settings object, so loading one would
/// resize your window, change your theme, and could even flip click-through on
/// mid-game. A preset is a tuning profile ("Sneak", "Vehicle") — window and
/// appearance preferences are personal and stay put.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TuningPreset {
    pub name: String,
    pub sensitivity: f32,
    pub rear_bias: f32,
    pub comms_filter: bool,
    pub low_gain: f32,
    pub mid_gain: f32,
    pub high_gain: f32,
    pub faint_boost: f32,
    pub ambient_filter: f32,
    pub self_filter: f32,
    pub arc_width: f32,
    pub rear_alert: bool,
    pub display_mode: String,
    pub contact_hold_ms: u32,
    pub transient_focus: f32,
    pub low_muted: bool,
    pub mid_muted: bool,
    pub high_muted: bool,
}

impl Default for TuningPreset {
    fn default() -> Self {
        let s = Settings::default();
        TuningPreset {
            name: String::new(),
            sensitivity: s.sensitivity,
            rear_bias: s.rear_bias,
            comms_filter: s.comms_filter,
            low_gain: s.low_gain,
            mid_gain: s.mid_gain,
            high_gain: s.high_gain,
            faint_boost: s.faint_boost,
            ambient_filter: s.ambient_filter,
            self_filter: s.self_filter,
            arc_width: s.arc_width,
            rear_alert: s.rear_alert,
            display_mode: s.display_mode,
            contact_hold_ms: s.contact_hold_ms,
            transient_focus: s.transient_focus,
            low_muted: s.low_muted,
            mid_muted: s.mid_muted,
            high_muted: s.high_muted,
        }
    }
}

impl TuningPreset {
    pub fn capture(name: String, s: &Settings) -> Self {
        TuningPreset {
            name,
            sensitivity: s.sensitivity,
            rear_bias: s.rear_bias,
            comms_filter: s.comms_filter,
            low_gain: s.low_gain,
            mid_gain: s.mid_gain,
            high_gain: s.high_gain,
            faint_boost: s.faint_boost,
            ambient_filter: s.ambient_filter,
            self_filter: s.self_filter,
            arc_width: s.arc_width,
            rear_alert: s.rear_alert,
            display_mode: s.display_mode.clone(),
            contact_hold_ms: s.contact_hold_ms,
            transient_focus: s.transient_focus,
            low_muted: s.low_muted,
            mid_muted: s.mid_muted,
            high_muted: s.high_muted,
        }
    }

    pub fn apply_to(&self, s: &mut Settings) {
        s.sensitivity = self.sensitivity;
        s.rear_bias = self.rear_bias;
        s.comms_filter = self.comms_filter;
        s.low_gain = self.low_gain;
        s.mid_gain = self.mid_gain;
        s.high_gain = self.high_gain;
        s.faint_boost = self.faint_boost;
        s.ambient_filter = self.ambient_filter;
        s.self_filter = self.self_filter;
        s.arc_width = self.arc_width;
        s.rear_alert = self.rear_alert;
        s.display_mode = self.display_mode.clone();
        s.contact_hold_ms = self.contact_hold_ms;
        s.transient_focus = self.transient_focus;
        s.low_muted = self.low_muted;
        s.mid_muted = self.mid_muted;
        s.high_muted = self.high_muted;
    }
}

fn config_path(app: &AppHandle, file: &str) -> Option<PathBuf> {
    Some(app.path().app_config_dir().ok()?.join(file))
}

fn write_json<T: Serialize>(path: &PathBuf, value: &T) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let json = serde_json::to_string_pretty(value).map_err(|e| e.to_string())?;
    fs::write(path, json).map_err(|e| e.to_string())
}

/// Read and parse a config file, tolerating a UTF-8 BOM.
///
/// Notepad and PowerShell's `Set-Content -Encoding utf8` both prepend a BOM,
/// which `serde_json` rejects — so hand-editing a config file used to silently
/// reset every setting to its default with no error anywhere.
fn read_json<T: for<'de> Deserialize<'de>>(path: PathBuf) -> Option<T> {
    let text = fs::read_to_string(path).ok()?;
    serde_json::from_str(text.trim_start_matches('\u{feff}')).ok()
}

pub fn load(app: &AppHandle) -> Settings {
    config_path(app, "settings.json")
        .and_then(read_json)
        .unwrap_or_default()
}

pub fn save(app: &AppHandle, settings: &Settings) -> Result<(), String> {
    let path = config_path(app, "settings.json").ok_or("no config dir")?;
    write_json(&path, settings)
}

pub fn config_dir(app: &AppHandle) -> Option<PathBuf> {
    app.path().app_config_dir().ok()
}

// --- window position persistence (separate file so the frontend's settings
// round-trip can never clobber it) ---

#[derive(Serialize, Deserialize)]
struct WindowPos {
    x: i32,
    y: i32,
}

pub fn load_window(app: &AppHandle) -> Option<(i32, i32)> {
    let p: WindowPos = read_json(config_path(app, "window.json")?)?;
    Some((p.x, p.y))
}

pub fn save_window(app: &AppHandle, x: i32, y: i32) {
    if let Some(path) = config_path(app, "window.json") {
        let _ = write_json(&path, &WindowPos { x, y });
    }
}

// --- preset slots (3), loadable via Ctrl+Alt+1/2/3 ---

fn read_presets(app: &AppHandle) -> Vec<Option<TuningPreset>> {
    let loaded: Option<Vec<Option<TuningPreset>>> = config_path(app, "presets.json").and_then(read_json);
    let mut v = loaded.unwrap_or_default();
    v.resize_with(3, || None);
    v
}

/// Slot names/emptiness for the settings UI.
pub fn preset_names(app: &AppHandle) -> Vec<Option<String>> {
    read_presets(app)
        .into_iter()
        .map(|p| p.map(|p| p.name))
        .collect()
}

pub fn load_preset(app: &AppHandle, slot: usize) -> Option<TuningPreset> {
    read_presets(app).into_iter().nth(slot).flatten()
}

pub fn save_preset(app: &AppHandle, slot: usize, preset: TuningPreset) -> Result<(), String> {
    let mut presets = read_presets(app);
    if slot >= presets.len() {
        return Err("invalid preset slot".into());
    }
    presets[slot] = Some(preset);
    let path = config_path(app, "presets.json").ok_or("no config dir")?;
    write_json(&path, &presets)
}

// --- "Start with Windows" via the per-user Run key ---
//
// Uses reg.exe rather than pulling in a registry crate; this is a Windows-only
// application and the call is a single shell-less invocation.

#[cfg(windows)]
const RUN_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
#[cfg(windows)]
const RUN_VALUE: &str = "SoundScout";

#[cfg(windows)]
fn reg(args: &[&str]) -> Option<std::process::Output> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    std::process::Command::new("reg")
        .args(args)
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .ok()
}

#[cfg(windows)]
pub fn set_autostart(enabled: bool) -> Result<(), String> {
    if enabled {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let quoted = format!("\"{}\"", exe.display());
        reg(&["add", RUN_KEY, "/v", RUN_VALUE, "/t", "REG_SZ", "/d", &quoted, "/f"])
            .filter(|o| o.status.success())
            .map(|_| ())
            .ok_or_else(|| "failed to write autostart entry".to_string())
    } else {
        // Deleting a missing value returns a non-zero status; that is fine.
        reg(&["delete", RUN_KEY, "/v", RUN_VALUE, "/f"]);
        Ok(())
    }
}

#[cfg(windows)]
pub fn autostart_enabled() -> bool {
    reg(&["query", RUN_KEY, "/v", RUN_VALUE])
        .map(|o| o.status.success())
        .unwrap_or(false)
}

#[cfg(not(windows))]
pub fn set_autostart(_enabled: bool) -> Result<(), String> {
    Err("autostart is only implemented on Windows".into())
}

#[cfg(not(windows))]
pub fn autostart_enabled() -> bool {
    false
}
