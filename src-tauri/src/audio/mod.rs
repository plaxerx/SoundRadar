//! Audio I/O: loopback capture of the monitored device, optional passthrough
//! to the real headset, the channel test, and the live analysis loop.
//!
//! ## Routing
//!
//! The recommended setup mirrors a dedicated 7.1 audio device without writing
//! a driver: the game outputs to a virtual 7.1 endpoint (for example VB-Audio
//! Virtual Cable configured as 7.1 in the Sound control panel). SoundScout
//! captures that endpoint with WASAPI loopback, so it sees the game's discrete
//! surround channels whatever headset is plugged in, and passes the audio on
//! to the headset, downmixed to its channel count. Other apps (voice chat,
//! music) stay on the headset and never reach the analysis at all.
//!
//! A device that is already 5.1/7.1 can be monitored directly with no
//! passthrough.
//!
//! Loopback is the official WASAPI mechanism OBS uses; nothing here touches
//! another process.

pub mod passthrough;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use serde::Serialize;
use std::collections::VecDeque;
use std::panic::AssertUnwindSafe;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, RwLock};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};

use crate::engine::classify::{Classifier, Features};

static LOG_DIR: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

/// Where `audio.log` goes (the config folder). Set once at start-up.
pub fn set_log_dir(dir: PathBuf) {
    let _ = LOG_DIR.set(dir);
}

/// Append a line to `audio.log`: stream opens, reopens and their reasons.
/// Release builds have no console, and these events explain gaps and
/// restarts that the Sound log alone cannot. Rotated at 1 MB.
pub fn diag(msg: &str) {
    use std::io::Write;
    let Some(dir) = LOG_DIR.get() else { return };
    let path = dir.join("audio.log");
    if std::fs::metadata(&path).map_or(false, |m| m.len() > 1_000_000) {
        let _ = std::fs::rename(&path, dir.join("audio.log.old"));
    }
    let unix = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0);
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(f, "{unix:.3} {msg}");
    }
}
use crate::engine::layout::Layout;
use crate::engine::{Engine, EngineParams, SourceView};
use crate::wav::WavWriter;
use passthrough::{PassRing, Passthrough};

/// Lock that survives a panic on another thread.
pub fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceInfo {
    pub name: String,
    pub channels: u16,
    pub sample_rate: u32,
    pub is_default: bool,
    /// Name suggests a virtual cable (VB-Audio, Virtual Audio Cable, ...).
    pub is_virtual: bool,
}

/// Friendly endpoint name, e.g. "Speakers (Realtek(R) Audio)".
pub fn device_name(d: &cpal::Device) -> Option<String> {
    d.description().ok().map(|desc| desc.name().to_string())
}

pub fn list_output_devices() -> Vec<DeviceInfo> {
    let host = cpal::default_host();
    let default = host.default_output_device().and_then(|d| device_name(&d));
    let Ok(devices) = host.output_devices() else {
        return Vec::new();
    };
    devices
        .filter_map(|d| {
            let name = device_name(&d)?;
            let cfg = d.default_output_config().ok();
            let lower = name.to_lowercase();
            Some(DeviceInfo {
                is_default: default.as_deref() == Some(name.as_str()),
                is_virtual: lower.contains("cable")
                    || lower.contains("vb-audio")
                    || lower.contains("virtual")
                    || lower.contains("voicemeeter"),
                channels: cfg.as_ref().map(|c| c.channels()).unwrap_or(0),
                sample_rate: cfg.as_ref().map(|c| c.sample_rate()).unwrap_or(0),
                name,
            })
        })
        .collect()
}

pub fn find_output_device(name: Option<&str>) -> Option<cpal::Device> {
    let host = cpal::default_host();
    if let Some(wanted) = name {
        if let Ok(mut devices) = host.output_devices() {
            if let Some(d) = devices.find(|d| device_name(d).as_deref() == Some(wanted)) {
                return Some(d);
            }
        }
        return None;
    }
    host.default_output_device()
}

fn default_output_name() -> Option<String> {
    cpal::default_host()
        .default_output_device()
        .and_then(|d| device_name(&d))
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct AudioConfig {
    /// `None` follows Windows' default output device.
    pub capture_device: Option<String>,
    /// `Some` enables passthrough to that device.
    pub passthrough_device: Option<String>,
    pub passthrough_buffer_ms: u32,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PassStatus {
    pub device: String,
    pub ok: bool,
    pub channels: u16,
    pub sample_rate: u32,
    pub error: Option<String>,
    pub underruns: u64,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub capture_device: Option<String>,
    pub capture_ok: bool,
    pub channels: usize,
    pub sample_rate: u32,
    pub layout: String,
    pub channel_names: Vec<String>,
    pub error: Option<String>,
    pub passthrough: Option<PassStatus>,
    pub recording: Option<String>,
}

pub struct Learn {
    pub category: String,
    pub name: String,
    pub examples: Vec<Features>,
}

#[derive(Default)]
pub struct Control {
    pub test_pattern_until: Option<Instant>,
    pub learn: Option<Learn>,
    /// Folder to start a recording in; cleared once the recorder opens.
    pub record_to: Option<PathBuf>,
    pub stop_recording: bool,
}

/// State shared between commands and the audio threads.
pub struct Shared {
    pub params: Mutex<EngineParams>,
    pub classifier: RwLock<Arc<Classifier>>,
    pub control: Mutex<Control>,
    pub status: Mutex<Status>,
    /// Passthrough gain as f32 bits, read by the output callback.
    pub passthrough_gain: AtomicU32,
}

impl Shared {
    pub fn new(params: EngineParams, classifier: Classifier, gain: f32) -> Shared {
        Shared {
            params: Mutex::new(params),
            classifier: RwLock::new(Arc::new(classifier)),
            control: Mutex::new(Control::default()),
            status: Mutex::new(Status::default()),
            passthrough_gain: AtomicU32::new(gain.to_bits()),
        }
    }
}

/// Captured audio waiting for the analysis thread.
struct CaptureQueue {
    samples: VecDeque<f32>,
    channels: usize,
    sample_rate: u32,
    /// Bumped when the stream's format changes so the analyzer rebuilds.
    /// A reopen with the same format keeps the analyzer and its learned
    /// background, so a stream hiccup does not cause a burst of false sounds.
    generation: u64,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LearnView {
    pub category: String,
    pub name: String,
    pub count: usize,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Scene {
    pub t: f64,
    pub sources: Vec<SourceView>,
    pub sustained: Vec<f32>,
    pub sustained_category: Option<usize>,
    pub channel_db: Vec<f32>,
    /// Audio packets arrived in the last ~250 ms.
    pub live: bool,
    pub test: bool,
    pub learning: Option<LearnView>,
}

pub struct AudioSystem {
    stop: Arc<AtomicBool>,
    threads: Vec<JoinHandle<()>>,
}

impl AudioSystem {
    pub fn start(app: AppHandle, config: AudioConfig, shared: Arc<Shared>) -> AudioSystem {
        let stop = Arc::new(AtomicBool::new(false));
        let queue = Arc::new(Mutex::new(CaptureQueue {
            samples: VecDeque::new(),
            channels: 0,
            sample_rate: 0,
            generation: 0,
        }));

        let capture = {
            let stop = stop.clone();
            let queue = queue.clone();
            let shared = shared.clone();
            std::thread::Builder::new()
                .name("capture".into())
                .spawn(move || capture_loop(config, queue, shared, stop))
                .expect("spawn capture thread")
        };

        // A panic restarts the analyzer with fresh state after a second; the
        // panic hook in lib.rs records it in crash.log.
        let analyze = {
            let stop = stop.clone();
            std::thread::Builder::new()
                .name("analyze".into())
                .spawn(move || {
                    while !stop.load(Ordering::Relaxed) {
                        let run = std::panic::catch_unwind(AssertUnwindSafe(|| {
                            analysis_loop(&app, &queue, &shared, &stop)
                        }));
                        if run.is_ok() {
                            break;
                        }
                        std::thread::sleep(Duration::from_secs(1));
                    }
                })
                .expect("spawn analyze thread")
        };

        AudioSystem {
            stop,
            threads: vec![capture, analyze],
        }
    }

    pub fn stop(mut self) {
        self.stop.store(true, Ordering::Relaxed);
        for t in self.threads.drain(..) {
            let _ = t.join();
        }
    }
}

fn set_error(shared: &Shared, err: Option<String>) {
    let mut s = lock(&shared.status);
    s.capture_ok = err.is_none();
    s.error = err;
}

fn capture_loop(
    config: AudioConfig,
    queue: Arc<Mutex<CaptureQueue>>,
    shared: Arc<Shared>,
    stop: Arc<AtomicBool>,
) {
    while !stop.load(Ordering::Relaxed) {
        let Some(device) = find_output_device(config.capture_device.as_deref()) else {
            set_error(
                &shared,
                Some(match &config.capture_device {
                    Some(n) => format!("Device not found: {n}"),
                    None => "No default output device".into(),
                }),
            );
            std::thread::sleep(Duration::from_secs(1));
            continue;
        };
        let opened_name = device_name(&device);
        let supported = match device.default_output_config() {
            Ok(c) => c,
            Err(e) => {
                set_error(&shared, Some(format!("Cannot read device format: {e}")));
                std::thread::sleep(Duration::from_secs(1));
                continue;
            }
        };
        if supported.sample_format() != cpal::SampleFormat::F32 {
            set_error(
                &shared,
                Some(format!("Unsupported sample format {:?}", supported.sample_format())),
            );
            std::thread::sleep(Duration::from_secs(2));
            continue;
        }
        let channels = supported.channels() as usize;
        let sample_rate = supported.sample_rate();
        let max_queue = channels * sample_rate as usize; // 1 s

        {
            let mut q = lock(&queue);
            q.samples.clear();
            if q.channels != channels || q.sample_rate != sample_rate {
                q.channels = channels;
                q.sample_rate = sample_rate;
                q.generation += 1;
            }
        }
        diag(&format!(
            "capture open: {} · {channels} ch · {sample_rate} Hz",
            opened_name.as_deref().unwrap_or("?")
        ));
        {
            let layout = Layout::for_channels(channels);
            let mut s = lock(&shared.status);
            s.capture_device = opened_name.clone();
            s.channels = channels;
            s.sample_rate = sample_rate;
            s.layout = format!("{:?}", layout.kind);
            s.channel_names = layout.names();
        }

        // Passthrough ring, filled by the capture callback.
        let ring: Option<Arc<Mutex<PassRing>>> = config.passthrough_device.as_ref().map(|_| {
            Arc::new(Mutex::new(PassRing::new(channels, sample_rate)))
        });

        let failed = Arc::new(AtomicBool::new(false));
        let cb_failed = failed.clone();
        let cb_queue = queue.clone();
        let cb_ring = ring.clone();
        let stream = device.build_input_stream(
            supported.config(),
            move |data: &[f32], _| {
                {
                    let mut q = lock(&cb_queue);
                    q.samples.extend(data.iter().copied());
                    let len = q.samples.len();
                    if len > max_queue {
                        q.samples.drain(..len - max_queue);
                    }
                }
                if let Some(r) = &cb_ring {
                    lock(r).push(data);
                }
            },
            move |err| {
                diag(&format!("capture stream error: {err}"));
                cb_failed.store(true, Ordering::Relaxed);
            },
            None,
        );
        let stream = match stream.map_err(|e| e.to_string()).and_then(|s| {
            s.play().map_err(|e| e.to_string())?;
            Ok(s)
        }) {
            Ok(s) => s,
            Err(e) => {
                diag(&format!("capture open failed: {e}"));
                set_error(&shared, Some(format!("Cannot open loopback capture: {e}")));
                std::thread::sleep(Duration::from_secs(2));
                continue;
            }
        };
        set_error(&shared, None);

        // Passthrough output on the same thread (cpal streams are not Send).
        // A failed passthrough is retried on its own; it never tears down
        // the capture (and so never restarts the analyzer).
        let start_pass = |shared: &Arc<Shared>| -> Option<Passthrough> {
            let (Some(name), Some(ring)) = (&config.passthrough_device, &ring) else {
                lock(&shared.status).passthrough = None;
                return None;
            };
            let result = if Some(name) == opened_name.as_ref() {
                Err("Passthrough device is the monitored device: that would feed back.".to_string())
            } else {
                Passthrough::start(name, ring.clone(), shared, config.passthrough_buffer_ms)
            };
            let mut s = lock(&shared.status);
            match result {
                Ok(p) => {
                    diag(&format!("passthrough open: {name}"));
                    s.passthrough = Some(p.status());
                    Some(p)
                }
                Err(e) => {
                    diag(&format!("passthrough open failed: {name}: {e}"));
                    s.passthrough = Some(PassStatus {
                        device: name.clone(),
                        ok: false,
                        error: Some(e),
                        ..Default::default()
                    });
                    None
                }
            }
        };
        let mut pass = start_pass(&shared);
        let mut pass_retry_at: Option<Instant> = None;
        if pass.is_none() && config.passthrough_device.is_some() {
            pass_retry_at = Some(Instant::now() + Duration::from_secs(3));
        }

        let mut ticks = 0u32;
        while !stop.load(Ordering::Relaxed) {
            std::thread::sleep(Duration::from_millis(100));
            if failed.load(Ordering::Relaxed) {
                diag("capture reopen: stream reported an error");
                break;
            }
            if pass.as_ref().map_or(false, |p| p.failed()) {
                diag("passthrough failed; retrying in 2 s (capture keeps running)");
                pass = None;
                if let Some(ps) = lock(&shared.status).passthrough.as_mut() {
                    ps.ok = false;
                    ps.error = Some("Output stream failed; retrying".into());
                }
                pass_retry_at = Some(Instant::now() + Duration::from_secs(2));
            }
            if pass_retry_at.map_or(false, |t| Instant::now() >= t) {
                pass_retry_at = None;
                pass = start_pass(&shared);
                if pass.is_none() {
                    pass_retry_at = Some(Instant::now() + Duration::from_secs(5));
                }
            }
            ticks += 1;
            if let (Some(p), Some(ring)) = (&pass, &ring) {
                let mut s = lock(&shared.status);
                if let Some(ps) = s.passthrough.as_mut() {
                    ps.underruns = lock(ring).underruns;
                    ps.ok = !p.failed();
                }
            }
            // "Default device" follows Windows when the default changes.
            if config.capture_device.is_none() && ticks % 20 == 0 {
                let current = default_output_name();
                if current.is_some() && current != opened_name {
                    diag("capture reopen: Windows default output changed");
                    break;
                }
            }
        }
        drop(pass);
        drop(stream);
    }
    let mut s = lock(&shared.status);
    s.capture_ok = false;
    s.passthrough = None;
}

fn analysis_loop(
    app: &AppHandle,
    queue: &Arc<Mutex<CaptureQueue>>,
    shared: &Arc<Shared>,
    stop: &Arc<AtomicBool>,
) {
    let mut engine: Option<Engine> = None;
    let mut generation = 0u64;
    let mut local: Vec<f32> = Vec::new();
    let mut last_emit = Instant::now();
    let mut last_packet = Instant::now() - Duration::from_secs(10);
    let mut last_feed = Instant::now();
    let mut recorder: Option<(WavWriter, PathBuf)> = None;

    while !stop.load(Ordering::Relaxed) {
        std::thread::sleep(Duration::from_millis(4));
        local.clear();
        {
            let mut q = lock(queue);
            if q.generation != generation && q.channels > 0 {
                generation = q.generation;
                engine = Some(Engine::new(q.sample_rate, q.channels));
                q.samples.clear();
                last_feed = Instant::now();
            }
            local.extend(q.samples.drain(..));
        }
        let now = Instant::now();
        let Some(eng) = engine.as_mut() else {
            if now.duration_since(last_emit) > Duration::from_millis(100) {
                last_emit = now;
                let _ = app.emit("scene", idle_scene(shared));
            }
            continue;
        };

        if !local.is_empty() {
            last_packet = now;
            last_feed = now;
        } else if now.duration_since(last_feed) > Duration::from_millis(40) {
            // WASAPI loopback delivers nothing while nothing plays. Feed
            // silence in real time so lights fade and DSP state stays honest.
            // Capped: after a stall (sleep, debugger, a hung device) only the
            // last quarter second is filled, never minutes of zeros at once.
            let gap = now.duration_since(last_feed).as_secs_f64().min(0.25);
            let frames = (gap * eng.sample_rate() as f64) as usize;
            local.resize(frames * eng.channels(), 0.0);
            last_feed = now;
        }

        let params = lock(&shared.params).clone();
        let classifier = shared
            .classifier
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        let events = if local.is_empty() {
            Vec::new()
        } else {
            eng.process(&local, &params, &classifier)
        };

        // --- control: recording and learning ---
        let (test, learning) = {
            let mut c = lock(&shared.control);
            if let Some(dir) = c.record_to.take() {
                if recorder.is_none() {
                    let _ = std::fs::create_dir_all(&dir);
                    let stamp = std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .map(|d| d.as_millis())
                        .unwrap_or(0);
                    let path = dir.join(format!("capture-{stamp}-{}ch.wav", eng.channels()));
                    match WavWriter::create(&path, eng.channels() as u16, eng.sample_rate()) {
                        Ok(w) => {
                            lock(&shared.status).recording = Some(path.display().to_string());
                            recorder = Some((w, path));
                        }
                        Err(e) => lock(&shared.status).error = Some(format!("Recording failed: {e}")),
                    }
                }
            }
            let too_long = recorder
                .as_ref()
                .map_or(false, |(w, _)| w.seconds(eng.sample_rate()) > 600.0);
            if c.stop_recording || too_long {
                c.stop_recording = false;
                if let Some((w, _)) = recorder.take() {
                    let _ = w.finish();
                }
                lock(&shared.status).recording = None;
            }
            if let Some(l) = c.learn.as_mut() {
                for e in &events {
                    if !e.own && e.intensity > 0.12 {
                        l.examples.push(e.features.clone());
                    }
                }
            }
            let test = c.test_pattern_until.map_or(false, |t| t > now);
            if !test {
                c.test_pattern_until = None;
            }
            let learning = c.learn.as_ref().map(|l| LearnView {
                category: l.category.clone(),
                name: l.name.clone(),
                count: l.examples.len(),
            });
            (test, learning)
        };
        if let Some((w, _)) = recorder.as_mut() {
            if !local.is_empty() {
                let _ = w.write(&local);
            }
        }

        if !events.is_empty() {
            let _ = app.emit_to("settings", "sound-events", &events);
        }

        if now.duration_since(last_emit) >= Duration::from_millis(16) {
            last_emit = now;
            let sources = if test {
                test_pattern(eng.time(), &classifier)
            } else {
                eng.sources(&params, &classifier)
            };
            let scene = Scene {
                t: eng.time(),
                sources,
                sustained: if test { Vec::new() } else { eng.sustained() },
                sustained_category: classifier.sustained,
                channel_db: eng.channel_db().iter().map(|v| v.round()).collect(),
                live: now.duration_since(last_packet) < Duration::from_millis(250),
                test,
                learning,
            };
            let _ = app.emit("scene", scene);
        }
    }
    if let Some((w, _)) = recorder.take() {
        let _ = w.finish();
        lock(&shared.status).recording = None;
    }
}

fn idle_scene(shared: &Shared) -> Scene {
    let ch = lock(&shared.status).channels;
    Scene {
        t: 0.0,
        sources: Vec::new(),
        sustained: Vec::new(),
        sustained_category: None,
        channel_db: vec![-120.0; ch],
        live: false,
        test: false,
        learning: None,
    }
}

/// One light per category, evenly spaced and slowly rotating, so every colour
/// and the whole border can be checked at a glance.
fn test_pattern(t: f64, classifier: &Classifier) -> Vec<SourceView> {
    let n = classifier.category_ids.len().max(1);
    let base = (t * 45.0) % 360.0;
    (0..n)
        .map(|k| SourceView {
            id: 1_000_000 + k as u64,
            angle: crate::engine::layout::wrap_angle((base + k as f64 * 360.0 / n as f64) as f32),
            strength: 0.75 + 0.25 * ((t * 3.0 + k as f64).sin() as f32),
            category: k,
            spread: 0.0,
            hits: 1,
        })
        .collect()
}

// --- channel test -----------------------------------------------------------

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChannelTestStep {
    pub index: usize,
    pub name: String,
    pub angle: Option<f32>,
    pub done: bool,
    pub error: Option<String>,
}

/// Play a noise burst on each directional channel of the monitored device, in
/// clockwise order from straight ahead. The burst loops back into capture, so
/// it lights the border where that speaker sits and proves the whole chain:
/// device format, capture, direction, overlay, and passthrough.
pub fn channel_test(app: AppHandle, device_name: Option<String>, busy: Arc<AtomicBool>) {
    if busy.swap(true, Ordering::SeqCst) {
        return;
    }
    std::thread::spawn(move || {
        let emit = |step: ChannelTestStep| {
            let _ = app.emit("channel-test", step);
        };
        let fail = |msg: String| {
            emit(ChannelTestStep {
                index: 0,
                name: String::new(),
                angle: None,
                done: true,
                error: Some(msg),
            })
        };
        let result = (|| -> Result<(), String> {
            let device = find_output_device(device_name.as_deref()).ok_or("Device not found")?;
            let cfg = device.default_output_config().map_err(|e| e.to_string())?;
            if cfg.sample_format() != cpal::SampleFormat::F32 {
                return Err("Unsupported sample format".into());
            }
            let channels = cfg.channels() as usize;
            let sr = cfg.sample_rate() as usize;
            let layout = Layout::for_channels(channels);
            let mut order: Vec<usize> = layout.directional.clone();
            order.sort_by(|a, b| {
                let key = |c: &usize| (layout.speakers[*c].angle.unwrap() + 360.0) % 360.0;
                key(a).total_cmp(&key(b))
            });
            let burst = sr / 2;
            let gap = sr / 4;
            let total = order.len() * (burst + gap);
            let pos = Arc::new(AtomicU32::new(0));
            let cb_pos = pos.clone();
            let cb_order = order.clone();
            let mut seed = 0x1234_5678u32;
            let mut pink = [0.0f32; 3];
            let stream = device
                .build_output_stream(
                    cfg.config(),
                    move |data: &mut [f32], _| {
                        let mut p = cb_pos.load(Ordering::Relaxed) as usize;
                        for frame in data.chunks_mut(channels) {
                            frame.iter_mut().for_each(|s| *s = 0.0);
                            if p < total {
                                let step = p / (burst + gap);
                                let within = p % (burst + gap);
                                if within < burst {
                                    seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                                    let white = (seed >> 9) as f32 / (1u32 << 23) as f32 * 2.0 - 1.0;
                                    // Cheap pink-ish noise: three leaky integrators.
                                    pink[0] = 0.997 * pink[0] + 0.029 * white;
                                    pink[1] = 0.985 * pink[1] + 0.032 * white;
                                    pink[2] = 0.950 * pink[2] + 0.048 * white;
                                    let n = pink[0] + pink[1] + pink[2] + 0.18 * white;
                                    let fade = (within.min(burst - within) as f32 / (sr as f32 * 0.02)).min(1.0);
                                    frame[cb_order[step]] = n * 0.35 * fade;
                                }
                            }
                            p += 1;
                        }
                        cb_pos.store(p as u32, Ordering::Relaxed);
                    },
                    |err| eprintln!("channel test stream error: {err}"),
                    None,
                )
                .map_err(|e| e.to_string())?;
            stream.play().map_err(|e| e.to_string())?;
            let mut last_step = usize::MAX;
            let started = Instant::now();
            loop {
                let p = pos.load(Ordering::Relaxed) as usize;
                if p >= total || started.elapsed() > Duration::from_secs(30) {
                    break;
                }
                let step = p / (burst + gap);
                if step != last_step && step < order.len() {
                    last_step = step;
                    let c = order[step];
                    emit(ChannelTestStep {
                        index: c,
                        name: layout.speakers[c].name.to_string(),
                        angle: layout.speakers[c].angle,
                        done: false,
                        error: None,
                    });
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            std::thread::sleep(Duration::from_millis(100));
            drop(stream);
            emit(ChannelTestStep {
                index: 0,
                name: String::new(),
                angle: None,
                done: true,
                error: None,
            });
            Ok(())
        })();
        if let Err(e) = result {
            fail(e);
        }
        busy.store(false, Ordering::SeqCst);
    });
}
