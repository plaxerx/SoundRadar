//! Offline replay: run the live engine over a WAV file and print every sound
//! it detects, with direction, category and the features rules are written
//! against.
//!
//! Record a clip with **Record audio** in Settings (it writes the monitored
//! device's channels exactly as captured), then:
//!
//! ```text
//! cargo run --release --example replay -- capture.wav [profile.json] [key=value ...]
//! ```
//!
//! Keys: sensitivity, hide_own, hold_ms, fade_ms, classify_ms.
//! Output is tab-separated, one sound per line, then a per-category summary.

use soundscout_lib::engine::classify::Classifier;
use soundscout_lib::engine::{Engine, EngineParams};
use soundscout_lib::profile::Profile;
use std::collections::BTreeMap;
use std::path::Path;
use std::process::exit;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(wav_path) = args.first() else {
        eprintln!("usage: replay <capture.wav> [profile.json] [key=value ...]");
        exit(2);
    };
    let mut params = EngineParams::default();
    let mut profile: Option<Profile> = None;
    for a in &args[1..] {
        if let Some((k, v)) = a.split_once('=') {
            let v: f32 = v.parse().unwrap_or_else(|e| {
                eprintln!("{k}: {e}");
                exit(2)
            });
            match k {
                "sensitivity" => params.sensitivity = v,
                "hide_own" => params.hide_own = v,
                "hold_ms" => params.hold_ms = v,
                "fade_ms" => params.fade_ms = v,
                "classify_ms" => params.classify_ms = v,
                _ => {
                    eprintln!("unknown key {k}");
                    exit(2)
                }
            }
        } else {
            let text = std::fs::read_to_string(a).unwrap_or_else(|e| {
                eprintln!("{a}: {e}");
                exit(1)
            });
            profile = Some(
                serde_json::from_str(text.trim_start_matches('\u{feff}')).unwrap_or_else(|e| {
                    eprintln!("{a}: {e}");
                    exit(1)
                }),
            );
        }
    }
    let classifier = profile
        .as_ref()
        .map(Classifier::from_profile)
        .unwrap_or_else(Classifier::empty);

    let wav = soundscout_lib::wav::read(Path::new(wav_path)).unwrap_or_else(|e| {
        eprintln!("{wav_path}: {e}");
        exit(1)
    });
    let mut engine = Engine::new(wav.sample_rate, wav.channels);
    eprintln!(
        "{} ch ({:?}), {} Hz, {:.1} s",
        wav.channels,
        engine.layout().kind,
        wav.sample_rate,
        wav.samples.len() as f64 / wav.channels as f64 / wav.sample_rate as f64
    );

    println!("t\tangle\tintensity\tcategory\tsignature\town\tlevelDbfs\tattackDb\tlfRatio\thfRatio\tcentroidHz\tflatness\tdecayDb\tdiffuse\tbands");
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    // Feed in 10 ms blocks like the live loop.
    let block = (wav.sample_rate as usize / 100) * wav.channels;
    let mut total = 0;
    for chunk in wav.samples.chunks(block) {
        for e in engine.process(chunk, &params, &classifier) {
            let cat = classifier
                .category_ids
                .get(e.category)
                .cloned()
                .unwrap_or_default();
            *counts.entry(if e.own { format!("{cat} (own)") } else { cat.clone() }).or_default() += 1;
            total += 1;
            let f = &e.features;
            println!(
                "{:.3}\t{:.0}\t{:.2}\t{}\t{}\t{}\t{:.1}\t{:.1}\t{:.2}\t{:.2}\t{:.0}\t{:.2}\t{:.1}\t{:.2}\t{}",
                e.t,
                e.angle,
                e.intensity,
                cat,
                e.signature.as_deref().unwrap_or("-"),
                e.own,
                f.level_dbfs,
                f.attack_db,
                f.lf_ratio,
                f.hf_ratio,
                f.centroid_hz,
                f.flatness,
                f.decay_db,
                f.diffuse,
                f.bands
            );
        }
    }
    let minutes = wav.samples.len() as f64 / wav.channels as f64 / wav.sample_rate as f64 / 60.0;
    eprintln!("\n{total} sounds, {:.0}/min", total as f64 / minutes.max(1e-9));
    for (k, v) in counts {
        eprintln!("  {k:<20} {v}");
    }
}
