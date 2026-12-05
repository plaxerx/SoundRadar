//! The border overlay: one thin, transparent, click-through, always-on-top
//! window per enabled screen edge of the chosen monitor.
//!
//! Four strips instead of one full-screen window keep the composited area
//! (and so GPU cost) small and leave the middle of the screen untouched. The
//! strips never take focus, never appear in Alt-Tab or the taskbar, and pass
//! every click through to the game.
//!
//! Games must run in borderless windowed mode; nothing can draw over
//! exclusive fullscreen without hooking the game, which SoundScout never does.

use serde::Serialize;
use tauri::{AppHandle, Manager, PhysicalPosition, PhysicalSize, WebviewUrl, WebviewWindowBuilder};

use crate::settings::Settings;

pub const EDGES: [&str; 4] = ["top", "bottom", "left", "right"];

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MonitorInfo {
    pub id: String,
    pub label: String,
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub scale: f64,
    pub primary: bool,
}

#[derive(Clone, Copy, Debug, Serialize)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
}

/// Geometry an edge window needs to draw its part of the border seamlessly.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OverlayGeometry {
    pub monitor_width: u32,
    pub monitor_height: u32,
    pub depth: u32,
    pub edges: [bool; 4],
    /// Strip rectangles relative to the monitor, by edge name.
    pub rects: std::collections::BTreeMap<String, Rect>,
}

pub fn list_monitors(app: &AppHandle) -> Vec<MonitorInfo> {
    let primary = app.primary_monitor().ok().flatten();
    let primary_name = primary.as_ref().and_then(|m| m.name().cloned());
    let Ok(monitors) = app.available_monitors() else {
        return Vec::new();
    };
    monitors
        .iter()
        .enumerate()
        .map(|(i, m)| {
            let name = m.name().cloned().unwrap_or_else(|| format!("monitor-{i}"));
            let size = m.size();
            let is_primary = primary_name.as_deref() == Some(name.as_str());
            MonitorInfo {
                label: format!(
                    "Display {} — {}×{}{}",
                    i + 1,
                    size.width,
                    size.height,
                    if is_primary { " (primary)" } else { "" }
                ),
                id: name,
                x: m.position().x,
                y: m.position().y,
                width: size.width,
                height: size.height,
                scale: m.scale_factor(),
                primary: is_primary,
            }
        })
        .collect()
}

fn chosen_monitor(app: &AppHandle, s: &Settings) -> Option<MonitorInfo> {
    let all = list_monitors(app);
    s.monitor
        .as_ref()
        .and_then(|id| all.iter().find(|m| &m.id == id).cloned())
        .or_else(|| all.iter().find(|m| m.primary).cloned())
        .or_else(|| all.first().cloned())
}

pub fn geometry(app: &AppHandle, s: &Settings) -> Option<(MonitorInfo, OverlayGeometry)> {
    let m = chosen_monitor(app, s)?;
    let edges = [s.edge_top, s.edge_bottom, s.edge_left, s.edge_right];
    let d = s.depth_px.clamp(2, (m.width.min(m.height) / 3).max(2));
    let (w, h) = (m.width, m.height);
    let top = if edges[0] { d } else { 0 };
    let bottom = if edges[1] { d } else { 0 };
    let side_h = h.saturating_sub(top + bottom).max(1);
    let mut rects = std::collections::BTreeMap::new();
    if edges[0] {
        rects.insert("top".into(), Rect { x: 0, y: 0, w, h: d });
    }
    if edges[1] {
        rects.insert("bottom".into(), Rect { x: 0, y: (h - d) as i32, w, h: d });
    }
    if edges[2] {
        rects.insert("left".into(), Rect { x: 0, y: top as i32, w: d, h: side_h });
    }
    if edges[3] {
        rects.insert("right".into(), Rect { x: (w - d) as i32, y: top as i32, w: d, h: side_h });
    }
    Some((
        m.clone(),
        OverlayGeometry {
            monitor_width: w,
            monitor_height: h,
            depth: d,
            edges,
            rects,
        },
    ))
}

fn label(edge: &str) -> String {
    format!("edge-{edge}")
}

/// Create, move or close the edge windows to match the settings. Must run on
/// the main thread (window creation from a command thread can deadlock on
/// Windows), so callers go through `run_on_main_thread`.
pub fn sync(app: &AppHandle, s: &Settings) {
    let geo = if s.overlay_enabled { geometry(app, s) } else { None };
    for edge in EDGES {
        let lbl = label(edge);
        let rect = geo.as_ref().and_then(|(m, g)| g.rects.get(edge).map(|r| (m, *r)));
        let Some((m, r)) = rect else {
            if let Some(w) = app.get_webview_window(&lbl) {
                let _ = w.destroy();
            }
            continue;
        };
        let window = match app.get_webview_window(&lbl) {
            Some(w) => w,
            None => match WebviewWindowBuilder::new(app, &lbl, WebviewUrl::App("index.html".into()))
                .title("SoundScout border")
                .decorations(false)
                .transparent(true)
                .shadow(false)
                .resizable(false)
                .always_on_top(true)
                .skip_taskbar(true)
                .focused(false)
                .focusable(false)
                .visible(false)
                .build()
            {
                Ok(w) => w,
                Err(e) => {
                    eprintln!("overlay window {edge}: {e}");
                    continue;
                }
            },
        };
        let _ = window.set_position(PhysicalPosition::new(m.x + r.x, m.y + r.y));
        let _ = window.set_size(PhysicalSize::new(r.w, r.h));
        let _ = window.set_ignore_cursor_events(true);
        let _ = window.set_always_on_top(true);
        #[cfg(windows)]
        if let Ok(hwnd) = window.hwnd() {
            win32::make_passive(hwnd.0 as isize);
        }
        let _ = window.show();
    }
}

/// Re-assert topmost; a borderless game that grabs topmost would otherwise
/// cover the border until the next settings change.
pub fn raise(app: &AppHandle) {
    for edge in EDGES {
        if let Some(w) = app.get_webview_window(&label(edge)) {
            #[cfg(windows)]
            if let Ok(hwnd) = w.hwnd() {
                win32::raise(hwnd.0 as isize);
            }
            #[cfg(not(windows))]
            let _ = w.set_always_on_top(true);
        }
    }
}

#[cfg(windows)]
mod win32 {
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetWindowLongPtrW, SetWindowLongPtrW, SetWindowPos, GWL_EXSTYLE, HWND_TOPMOST,
        SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    };

    /// Tool window (no Alt-Tab / taskbar) that is never activated. Mouse
    /// transparency (WS_EX_TRANSPARENT | WS_EX_LAYERED) is left to
    /// `set_ignore_cursor_events`; setting LAYERED here without layered
    /// attributes can stop WebView2 from drawing the window.
    pub fn make_passive(hwnd: isize) {
        let hwnd = hwnd as HWND;
        unsafe {
            let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            let want = ex | (WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE) as isize;
            if want != ex {
                SetWindowLongPtrW(hwnd, GWL_EXSTYLE, want);
            }
        }
        raise(hwnd as isize);
    }

    pub fn raise(hwnd: isize) {
        unsafe {
            SetWindowPos(
                hwnd as HWND,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }
    }
}
