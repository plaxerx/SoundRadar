//! WASAPI loopback capture via cpal.
//!
//! On Windows, building an *input* stream on an *output* (render) device makes
//! cpal open the device in WASAPI loopback mode: we receive a copy of whatever
//! the system is playing. We never touch any other process — this is the same
//! official API used by screen recorders such as OBS.

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;
use tauri::AppHandle;

use crate::analyzer::{self, AnalyzerParams};

/// Interleaved capture ring buffer shared between the cpal callback and the
/// analysis thread.
pub struct CaptureBuffer {
    pub samples: VecDeque<f32>,
    pub channels: usize,
    pub sample_rate: u32,
}

impl CaptureBuffer {
    fn new() -> Self {
        CaptureBuffer {
            samples: VecDeque::new(),
            channels: 0,
            sample_rate: 0,
        }
    }
}

pub struct Engine {
    stop: Arc<AtomicBool>,
    threads: Vec<JoinHandle<()>>,
}

impl Engine {
    pub fn start(
        app: AppHandle,
        device_name: Option<String>,
        params: Arc<Mutex<AnalyzerParams>>,
    ) -> Engine {
        let stop = Arc::new(AtomicBool::new(false));
        let buffer = Arc::new(Mutex::new(CaptureBuffer::new()));

        // Capture thread: owns the cpal stream (cpal streams are not Send).
        let capture_stop = stop.clone();
        let capture_buffer = buffer.clone();
        let capture = std::thread::spawn(move || {
            capture_loop(device_name, capture_buffer, capture_stop);
        });

        // Analysis thread: ~60 Hz FFT + direction estimation, emits events.
        let analyze_stop = stop.clone();
        let analyze_buffer = buffer.clone();
        let analyze = std::thread::spawn(move || {
            analyzer::run(app, analyze_buffer, params, analyze_stop);
        });

        Engine {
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

pub fn list_output_devices() -> Vec<String> {
    let host = cpal::default_host();
    match host.output_devices() {
        Ok(devices) => devices.filter_map(|d| d.name().ok()).collect(),
        Err(_) => Vec::new(),
    }
}

fn find_device(name: &Option<String>) -> Option<cpal::Device> {
    let host = cpal::default_host();
    if let Some(wanted) = name {
        if let Ok(mut devices) = host.output_devices() {
            if let Some(d) = devices.find(|d| d.name().map(|n| &n == wanted).unwrap_or(false)) {
                return Some(d);
            }
        }
    }
    host.default_output_device()
}

fn capture_loop(
    device_name: Option<String>,
    buffer: Arc<Mutex<CaptureBuffer>>,
    stop: Arc<AtomicBool>,
) {
    // Retry loop so device changes / temporary failures self-heal.
    while !stop.load(Ordering::Relaxed) {
        let Some(device) = find_device(&device_name) else {
            std::thread::sleep(Duration::from_secs(1));
            continue;
        };
        let Ok(config) = device.default_output_config() else {
            std::thread::sleep(Duration::from_secs(1));
            continue;
        };

        let channels = config.channels() as usize;
        let sample_rate = config.sample_rate().0;
        // Keep ~170 ms of audio; the analyzer only reads the newest 2048 frames.
        let max_len = channels * (sample_rate as usize / 6);

        {
            let mut b = buffer.lock().unwrap();
            b.channels = channels;
            b.sample_rate = sample_rate;
            b.samples.clear();
        }

        let cb_buffer = buffer.clone();
        let stream = device.build_input_stream(
            &config.config(),
            move |data: &[f32], _| {
                let mut b = cb_buffer.lock().unwrap();
                b.samples.extend(data.iter().copied());
                let len = b.samples.len();
                if len > max_len {
                    b.samples.drain(..len - max_len);
                }
            },
            |err| eprintln!("audio stream error: {err}"),
            None,
        );

        let stream = match stream {
            Ok(s) => s,
            Err(e) => {
                eprintln!("failed to open loopback stream: {e}");
                std::thread::sleep(Duration::from_secs(2));
                continue;
            }
        };
        if let Err(e) = stream.play() {
            eprintln!("failed to start loopback stream: {e}");
            std::thread::sleep(Duration::from_secs(2));
            continue;
        }

        // Hold the stream alive until asked to stop.
        while !stop.load(Ordering::Relaxed) {
            std::thread::sleep(Duration::from_millis(100));
        }
        drop(stream);
    }
}
