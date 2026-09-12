//! Offline replay: run the real analyzer over recorded audio and write a
//! session log in exactly the format the live app records.
//!
//! This is how tuning is done against real gameplay instead of guesswork: the
//! same DSP, fed recorded game audio, measured with `tools/analyze-session.mjs`.
//!
//! ```text
//! ffmpeg -i clip.mp4 -map 0:a:1 -ac 2 -ar 48000 -f f32le clip.f32
//! cargo run --release --example replay -- clip.f32 48000 2 out.jsonl [key=value ...]
//! ```
//!
//! Overridable keys: sensitivity, ambient_filter, self_filter, faint_boost,
//! rear_bias, comms_filter, low_gain, mid_gain, high_gain.

use soundscout_lib::analyzer::{Analyzer, AnalyzerParams};
use std::fs::File;
use std::io::{BufWriter, Read, Write};
use std::process::exit;

/// The live loop analyses the newest window roughly every 16 ms; envelopes and
/// floor time constants are per-frame, so replay must hop at the same cadence.
const FRAMES_PER_SECOND: f32 = 60.0;

fn shipped_defaults() -> AnalyzerParams {
    AnalyzerParams {
        sensitivity: 0.5,
        rear_bias: 0.5,
        comms_filter: true,
        band_gains: [1.0, 1.0, 1.0],
        band_muted: [false, false, false],
        faint_boost: 0.35,
        ambient_filter: 0.6,
        self_filter: 0.4,
        session_log: false,
    }
}

fn apply_override(p: &mut AnalyzerParams, kv: &str) -> Result<(), String> {
    let (k, v) = kv.split_once('=').ok_or_else(|| format!("expected key=value, got {kv}"))?;
    let f = || v.parse::<f32>().map_err(|e| format!("{k}: {e}"));
    match k {
        "sensitivity" => p.sensitivity = f()?,
        "ambient_filter" => p.ambient_filter = f()?,
        "self_filter" => p.self_filter = f()?,
        "faint_boost" => p.faint_boost = f()?,
        "rear_bias" => p.rear_bias = f()?,
        "low_gain" => p.band_gains[0] = f()?,
        "mid_gain" => p.band_gains[1] = f()?,
        "high_gain" => p.band_gains[2] = f()?,
        "comms_filter" => p.comms_filter = matches!(v, "1" | "true" | "on"),
        _ => return Err(format!("unknown key {k}")),
    }
    Ok(())
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.len() < 4 {
        eprintln!("usage: replay <audio.f32> <sample_rate> <channels> <out.jsonl> [key=value ...]");
        exit(2);
    }
    let rate: u32 = args[1].parse().expect("sample_rate");
    let channels: usize = args[2].parse().expect("channels");
    let mut params = shipped_defaults();
    for kv in &args[4..] {
        if let Err(e) = apply_override(&mut params, kv) {
            eprintln!("{e}");
            exit(2);
        }
    }

    let mut raw = Vec::new();
    File::open(&args[0])
        .and_then(|mut f| f.read_to_end(&mut raw))
        .unwrap_or_else(|e| {
            eprintln!("read {}: {e}", args[0]);
            exit(1)
        });
    let samples: Vec<f32> = raw
        .chunks_exact(4)
        .map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]]))
        .collect();
    let frames_total = samples.len() / channels;

    let mut analyzer = Analyzer::new();
    let window = analyzer.window_len(rate);
    let hop = ((rate as f32) / FRAMES_PER_SECOND).round() as usize;
    let mut out = BufWriter::new(File::create(&args[3]).expect("create output"));
    let mut channel_data = vec![Vec::with_capacity(window); channels];
    let (mut analysed, mut written) = (0u64, 0u64);

    let mut end = window;
    while end <= frames_total {
        let start = end - window;
        for (ch, buf) in channel_data.iter_mut().enumerate() {
            buf.clear();
            buf.extend((start..end).map(|i| samples[i * channels + ch]));
        }
        if let Some(frame) = analyzer.process(&channel_data, rate, &params) {
            analysed += 1;
            let t_ms = (end as u64 * 1000) / rate as u64;
            if let Some(line) = frame.log_line(t_ms) {
                writeln!(out, "{line}").expect("write");
                written += 1;
            }
        }
        end += hop;
    }
    out.flush().expect("flush");
    eprintln!(
        "replayed {:.1}s: {analysed} frames analysed, {written} with detections",
        frames_total as f32 / rate as f32
    );
}
