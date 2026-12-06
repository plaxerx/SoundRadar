//! Corpus run: the live engine over every WAV in a folder, one JSON line per
//! detected sound, for measuring rules and building signatures against
//! labelled clips instead of guessing.
//!
//! ```text
//! cargo run --release --example corpus -- <folder> [profile.json] > sounds.jsonl
//! ```
//!
//! Each sound line: `{"file": ..., "event": SoundEvent}`; after each file a
//! summary line `{"file": ..., "sustainedVisibleFrac": ...}`. The event carries the
//! category the profile gave it and every feature, including the 24-band
//! spectral shape. Labels come from the file names; `tools/corpus_report.py`
//! maps names to categories and scores the rules.
//!
//! `hide_own` is 0: labelled clips are usually recorded at the gun, which the
//! live own-sound filter would otherwise flag.

use serde::Serialize;
use soundscout_lib::engine::classify::Classifier;
use soundscout_lib::engine::{Engine, EngineParams, SoundEvent};
use soundscout_lib::profile::Profile;
use std::path::Path;
use std::process::exit;

#[derive(Serialize)]
struct Line<'a> {
    file: &'a str,
    category: &'a str,
    event: &'a SoundEvent,
}

/// Per-file summary of the sustained (vehicle) layer: how much of the clip
/// it would light. On weapon clips this is echo bleed and should be ~0.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Summary<'a> {
    file: &'a str,
    sustained_visible_frac: f64,
    sustained_max: f32,
}

/// The border draws a sustained sector once it exceeds this (renderer:
/// v * gain 0.8 * 1.6 > 0.02).
const SUSTAINED_VISIBLE: f32 = 0.016;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(dir) = args.first() else {
        eprintln!("usage: corpus <folder of .wav> [profile.json]");
        exit(2);
    };
    let classifier = match args.get(1) {
        Some(p) => {
            let text = std::fs::read_to_string(p).unwrap_or_else(|e| {
                eprintln!("{p}: {e}");
                exit(1)
            });
            let profile: Profile = serde_json::from_str(text.trim_start_matches('\u{feff}'))
                .unwrap_or_else(|e| {
                    eprintln!("{p}: {e}");
                    exit(1)
                });
            Classifier::from_profile(&profile)
        }
        None => Classifier::empty(),
    };
    let params = EngineParams {
        hide_own: 0.0,
        ..EngineParams::default()
    };

    let mut files: Vec<_> = std::fs::read_dir(dir)
        .unwrap_or_else(|e| {
            eprintln!("{dir}: {e}");
            exit(1)
        })
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().map_or(false, |x| x.eq_ignore_ascii_case("wav")))
        .collect();
    files.sort();

    for path in &files {
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("?");
        let wav = match soundscout_lib::wav::read(Path::new(path)) {
            Ok(w) => w,
            Err(e) => {
                eprintln!("skip {name}: {e}");
                continue;
            }
        };
        let mut engine = Engine::new(wav.sample_rate, wav.channels);
        let block = (wav.sample_rate as usize / 100) * wav.channels;
        let mut count = 0;
        let (mut steps, mut lit, mut sus_max) = (0usize, 0usize, 0.0f32);
        // Trailing silence lets the last sound finish its analysis window.
        let tail = vec![0.0f32; wav.sample_rate as usize / 2 * wav.channels];
        for chunk in wav.samples.chunks(block).chain(tail.chunks(block)) {
            for e in engine.process(chunk, &params, &classifier) {
                let category = classifier
                    .category_ids
                    .get(e.category)
                    .map(String::as_str)
                    .unwrap_or("?");
                println!(
                    "{}",
                    serde_json::to_string(&Line { file: name, category, event: &e }).unwrap()
                );
                count += 1;
            }
            let m = engine.sustained().into_iter().fold(0.0f32, f32::max);
            steps += 1;
            if m >= SUSTAINED_VISIBLE {
                lit += 1;
            }
            sus_max = sus_max.max(m);
        }
        println!(
            "{}",
            serde_json::to_string(&Summary {
                file: name,
                sustained_visible_frac: lit as f64 / steps.max(1) as f64,
                sustained_max: sus_max,
            })
            .unwrap()
        );
        eprintln!(
            "{name}: {} ch, {} Hz, {:.1} s, {count} sounds",
            wav.channels,
            wav.sample_rate,
            wav.samples.len() as f64 / wav.channels as f64 / wav.sample_rate as f64
        );
    }
}
