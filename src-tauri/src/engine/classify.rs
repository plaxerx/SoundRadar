//! Turns a detected sound's features into a profile category (and so a colour).
//!
//! Two stages, both driven entirely by the game profile:
//!
//! 1. **Signatures.** Spectral fingerprints captured from the game itself with
//!    the in-app Learn tool (for example: fire the M416 in PUBG's Training
//!    Mode). The nearest signature above the profile's match threshold wins.
//! 2. **Rules.** Ordered feature ranges (`attackDb >= 14 and flatness >= 0.35`
//!    → gunfire). The first matching rule wins; otherwise the fallback
//!    category is used.
//!
//! No machine learning and no game files: everything is measured from the
//! audio the player hears.

use serde::{Deserialize, Serialize};

use super::NUM_BANDS;
use crate::profile::Profile;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Features {
    /// Peak short-time level of the sound, dB relative to full scale.
    pub level_dbfs: f32,
    /// Mean rise over the recent level across the sound's bands, dB.
    pub attack_db: f32,
    /// Share of energy below 250 Hz.
    pub lf_ratio: f32,
    /// Share of energy above 4 kHz.
    pub hf_ratio: f32,
    pub centroid_hz: f32,
    /// 0 = tonal / narrow, 1 = evenly spread across the log bands.
    pub flatness: f32,
    /// Drop from the peak to the end of the analysis window, dB.
    pub decay_db: f32,
    /// 0 = cleanly panned, 1 = spread over every speaker.
    pub diffuse: f32,
    /// Number of bands that took part in the onset.
    pub bands: f32,
    /// Mean-removed log spectrum over the analysis window.
    pub shape: Vec<f32>,
    /// Measured from the first hop only (provisional category). Envelope
    /// conditions cannot be judged yet and pass.
    #[serde(skip)]
    pub partial: bool,
}

impl Features {
    pub fn get(&self, name: &str) -> Option<f32> {
        Some(match name {
            "levelDbfs" => self.level_dbfs,
            "attackDb" => self.attack_db,
            "lfRatio" => self.lf_ratio,
            "hfRatio" => self.hf_ratio,
            "centroidHz" => self.centroid_hz,
            "flatness" => self.flatness,
            "decayDb" => self.decay_db,
            "diffuse" => self.diffuse,
            "bands" => self.bands,
            _ => return None,
        })
    }
}

pub const FEATURE_NAMES: [&str; 9] = [
    "levelDbfs",
    "attackDb",
    "lfRatio",
    "hfRatio",
    "centroidHz",
    "flatness",
    "decayDb",
    "diffuse",
    "bands",
];

#[derive(Clone, Debug)]
pub struct Classification {
    pub category: usize,
    /// Name of the signature that matched, if any.
    pub signature: Option<String>,
    pub score: f32,
}

#[derive(Clone, Debug)]
struct CompiledRule {
    category: usize,
    conds: Vec<(String, Option<f32>, Option<f32>)>,
}

#[derive(Clone, Debug)]
struct CompiledSignature {
    category: usize,
    name: String,
    shape: Vec<f32>,
    decay_db: f32,
    attack_db: f32,
}

/// A profile compiled for the audio thread: category ids resolved to indices.
#[derive(Clone, Debug)]
pub struct Classifier {
    pub category_ids: Vec<String>,
    pub enabled: Vec<bool>,
    pub hold_scale: Vec<f32>,
    pub priority: Vec<i32>,
    pub fallback: usize,
    pub sustained: Option<usize>,
    match_threshold: f32,
    rules: Vec<CompiledRule>,
    signatures: Vec<CompiledSignature>,
}

impl Classifier {
    pub fn from_profile(p: &Profile) -> Classifier {
        let ids: Vec<String> = p.categories.iter().map(|c| c.id.clone()).collect();
        let index = |id: &str| ids.iter().position(|c| c == id);
        let fallback = index(&p.fallback_category).unwrap_or(0);
        let rules = p
            .rules
            .iter()
            .filter_map(|r| {
                Some(CompiledRule {
                    category: index(&r.category)?,
                    conds: r
                        .when
                        .iter()
                        .map(|(k, v)| (k.clone(), v[0], v[1]))
                        .collect(),
                })
            })
            .collect();
        let signatures = p
            .signatures
            .iter()
            .filter(|s| s.shape.len() == NUM_BANDS)
            .filter_map(|s| {
                Some(CompiledSignature {
                    category: index(&s.category)?,
                    name: s.name.clone(),
                    shape: s.shape.clone(),
                    decay_db: s.decay_db,
                    attack_db: s.attack_db,
                })
            })
            .collect();
        Classifier {
            enabled: p.categories.iter().map(|c| c.enabled).collect(),
            hold_scale: p.categories.iter().map(|c| c.hold_scale.max(0.1)).collect(),
            priority: p.categories.iter().map(|c| c.priority).collect(),
            sustained: index(&p.sustained_category),
            category_ids: ids,
            fallback,
            match_threshold: p.match_threshold,
            rules,
            signatures,
        }
    }

    /// A classifier with a single catch-all category, for tools and tests.
    pub fn empty() -> Classifier {
        Classifier {
            category_ids: vec!["sound".into()],
            enabled: vec![true],
            hold_scale: vec![1.0],
            priority: vec![0],
            fallback: 0,
            sustained: None,
            match_threshold: 0.9,
            rules: vec![],
            signatures: vec![],
        }
    }

    pub fn classify(&self, f: &Features) -> Classification {
        // 1. Signatures: nearest fingerprint above the threshold. Provisional
        //    (first-hop) features are too short to fingerprint.
        let mut best: Option<(usize, f32)> = None;
        for (i, s) in self.signatures.iter().enumerate() {
            if f.partial {
                break;
            }
            let score = signature_score(s, f);
            if score >= self.match_threshold && best.map_or(true, |(_, b)| score > b) {
                best = Some((i, score));
            }
        }
        if let Some((i, score)) = best {
            let s = &self.signatures[i];
            return Classification {
                category: s.category,
                signature: Some(s.name.clone()),
                score,
            };
        }
        // 2. Ordered rules.
        for r in &self.rules {
            let ok = r.conds.iter().all(|(k, lo, hi)| match f.get(k) {
                Some(_) if f.partial && k == "decayDb" => true,
                Some(v) => lo.map_or(true, |lo| v >= lo) && hi.map_or(true, |hi| v <= hi),
                None => false,
            });
            if ok {
                return Classification {
                    category: r.category,
                    signature: None,
                    score: 0.0,
                };
            }
        }
        Classification {
            category: self.fallback,
            signature: None,
            score: 0.0,
        }
    }
}

/// Cosine similarity of the spectral shapes, docked for a different envelope.
/// Shapes are mean-removed, so overall loudness (and so distance, to a first
/// approximation) does not matter; high-frequency roll-off with distance does,
/// which is why several signatures per weapon (near / far) help.
fn signature_score(s: &CompiledSignature, f: &Features) -> f32 {
    if f.shape.len() != s.shape.len() {
        return 0.0;
    }
    let (mut dot, mut na, mut nb) = (0.0f32, 0.0f32, 0.0f32);
    for (a, b) in s.shape.iter().zip(f.shape.iter()) {
        dot += a * b;
        na += a * a;
        nb += b * b;
    }
    if na <= 1e-6 || nb <= 1e-6 {
        return 0.0;
    }
    let cos = dot / (na.sqrt() * nb.sqrt());
    let env_penalty =
        0.012 * (s.decay_db - f.decay_db).abs() + 0.006 * (s.attack_db - f.attack_db).abs();
    cos - env_penalty
}

/// Build a signature from the features of several captured examples:
/// per-band median shape, median envelope. Quiet examples (more than 12 dB
/// under the loudest) are dropped; they are usually echoes or other sounds.
pub fn summarize(examples: &[Features]) -> Option<(Vec<f32>, f32, f32, f32)> {
    let loudest = examples
        .iter()
        .map(|f| f.level_dbfs)
        .fold(f32::NEG_INFINITY, f32::max);
    let kept: Vec<&Features> = examples
        .iter()
        .filter(|f| f.level_dbfs >= loudest - 12.0 && f.shape.len() == NUM_BANDS)
        .collect();
    if kept.is_empty() {
        return None;
    }
    let median = |mut v: Vec<f32>| {
        v.sort_by(|a, b| a.total_cmp(b));
        v[v.len() / 2]
    };
    let shape = (0..NUM_BANDS)
        .map(|b| median(kept.iter().map(|f| f.shape[b]).collect()))
        .collect();
    Some((
        shape,
        median(kept.iter().map(|f| f.decay_db).collect()),
        median(kept.iter().map(|f| f.attack_db).collect()),
        median(kept.iter().map(|f| f.centroid_hz).collect()),
    ))
}
