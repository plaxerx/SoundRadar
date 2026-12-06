//! Persistent settings (`config.json`), settings-window placement
//! (`settings-window.json`) and start-with-Windows.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use tauri::{AppHandle, Manager};

use crate::audio::AudioConfig;
use crate::engine::EngineParams;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    // --- audio routing ---
    /// Device to analyse. `None` follows Windows' default output.
    pub capture_device: Option<String>,
    pub passthrough_enabled: bool,
    pub passthrough_device: Option<String>,
    /// 0–2.
    pub passthrough_volume: f32,
    pub passthrough_buffer_ms: u32,

    // --- border overlay ---
    pub overlay_enabled: bool,
    /// Monitor id from `list_monitors`; `None` = primary.
    pub monitor: Option<String>,
    /// Thickness of the lit bar, physical pixels.
    pub depth_px: u32,
    /// 0–1 opacity of a fully lit bar.
    pub intensity: f32,
    /// Length of one sound's solid bar along the edge, physical pixels.
    pub bar_length_px: u32,
    /// Length of the quick fade at each end of a bar, physical pixels.
    pub bar_fade_px: u32,
    /// Faint always-on outline so the border position is visible (0–0.3).
    pub idle_glow: f32,
    pub edge_top: bool,
    pub edge_bottom: bool,
    pub edge_left: bool,
    pub edge_right: bool,
    pub hold_ms: u32,
    pub fade_ms: u32,
    /// Show only the N highest-priority sounds; 0 = all.
    pub max_sources: u32,
    pub sustained_layer: bool,
    /// 0–1.5.
    pub sustained_gain: f32,

    // --- detection ---
    pub sensitivity: f32,
    pub hide_own: f32,
    pub classify_ms: u32,
    pub profile: String,

    // --- app ---
    pub start_with_windows: bool,
    pub start_minimized: bool,

    /// Bumped when defaults change in a way old configs should pick up.
    /// Missing in configs written before 0.3.1, so it reads as 0 there.
    #[serde(default)]
    pub config_version: u32,
}

/// 1: hard-bar border (0.3.1). Older configs had a 48 px soft glow at 85%.
/// 2: thicker, shorter, more opaque bars (owner request after the first rig
///    test: 32 px deep, 75 px long, 90%).
pub const CONFIG_VERSION: u32 = 2;

impl Default for Settings {
    fn default() -> Self {
        Settings {
            capture_device: None,
            passthrough_enabled: false,
            passthrough_device: None,
            passthrough_volume: 1.0,
            passthrough_buffer_ms: 25,
            overlay_enabled: true,
            monitor: None,
            depth_px: 32,
            intensity: 0.9,
            bar_length_px: 75,
            bar_fade_px: 12,
            idle_glow: 0.0,
            edge_top: true,
            edge_bottom: true,
            edge_left: true,
            edge_right: true,
            hold_ms: 450,
            fade_ms: 900,
            max_sources: 0,
            sustained_layer: true,
            sustained_gain: 0.8,
            sensitivity: 0.5,
            hide_own: 0.5,
            classify_ms: 60,
            profile: "pubg".into(),
            start_with_windows: false,
            start_minimized: false,
            config_version: CONFIG_VERSION,
        }
    }
}

impl Settings {
    pub fn audio_config(&self) -> AudioConfig {
        AudioConfig {
            capture_device: self.capture_device.clone(),
            passthrough_device: if self.passthrough_enabled {
                self.passthrough_device.clone()
            } else {
                None
            },
            passthrough_buffer_ms: self.passthrough_buffer_ms,
        }
    }

    pub fn engine_params(&self) -> EngineParams {
        EngineParams {
            sensitivity: self.sensitivity.clamp(0.0, 1.0),
            hide_own: self.hide_own.clamp(0.0, 1.0),
            hold_ms: self.hold_ms as f32,
            fade_ms: self.fade_ms as f32,
            max_sources: self.max_sources as usize,
            sustained: self.sustained_layer,
            classify_ms: self.classify_ms as f32,
        }
    }

    /// Settings that change where/how big the overlay windows are.
    pub fn overlay_geometry_eq(&self, o: &Settings) -> bool {
        self.overlay_enabled == o.overlay_enabled
            && self.monitor == o.monitor
            && self.depth_px == o.depth_px
            && self.edge_top == o.edge_top
            && self.edge_bottom == o.edge_bottom
            && self.edge_left == o.edge_left
            && self.edge_right == o.edge_right
    }
}

pub fn config_dir(app: &AppHandle) -> Option<PathBuf> {
    app.path().app_config_dir().ok()
}

fn config_path(app: &AppHandle, file: &str) -> Option<PathBuf> {
    config_dir(app).map(|d| d.join(file))
}

fn write_json<T: Serialize>(path: &PathBuf, value: &T) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let json = serde_json::to_string_pretty(value).map_err(|e| e.to_string())?;
    std::fs::write(path, json).map_err(|e| e.to_string())
}

/// Read and parse a config file, tolerating a UTF-8 BOM (Notepad and
/// PowerShell's `Set-Content -Encoding utf8` both add one).
fn read_json<T: for<'de> Deserialize<'de>>(path: PathBuf) -> Option<T> {
    let text = std::fs::read_to_string(path).ok()?;
    serde_json::from_str(text.trim_start_matches('\u{feff}')).ok()
}

pub fn load(app: &AppHandle) -> Settings {
    let mut s: Settings = config_path(app, "config.json")
        .and_then(read_json)
        .unwrap_or_default();
    if s.config_version < 2 {
        // The border look changed (soft glow → hard bar → bolder bar): carry
        // old configs over to the current look.
        let d = Settings::default();
        s.depth_px = d.depth_px;
        s.intensity = d.intensity;
        s.bar_length_px = d.bar_length_px;
        s.bar_fade_px = d.bar_fade_px;
    }
    if s.config_version < CONFIG_VERSION {
        s.config_version = CONFIG_VERSION;
        let _ = save(app, &s);
    }
    s
}

pub fn save(app: &AppHandle, settings: &Settings) -> Result<(), String> {
    let path = config_path(app, "config.json").ok_or("no config dir")?;
    write_json(&path, settings)
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct WindowState {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    #[serde(default)]
    pub maximized: bool,
}

pub fn load_window(app: &AppHandle) -> Option<WindowState> {
    read_json(config_path(app, "settings-window.json")?)
}

pub fn save_window(app: &AppHandle, w: &WindowState) {
    if let Some(path) = config_path(app, "settings-window.json") {
        let _ = write_json(&path, w);
    }
}

// --- "Start with Windows" via the per-user Run key (reg.exe, no extra crate) ---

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
        let quoted = format!("\"{}\" --minimized", exe.display());
        reg(&["add", RUN_KEY, "/v", RUN_VALUE, "/t", "REG_SZ", "/d", &quoted, "/f"])
            .filter(|o| o.status.success())
            .map(|_| ())
            .ok_or_else(|| "failed to write autostart entry".to_string())
    } else {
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
