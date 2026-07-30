//! 60 Hz analysis loop: FFT -> frequency bands -> angular energy histogram ->
//! multiple simultaneous direction estimates with honest confidence.
//!
//! Every FFT bin contributes energy to a 10-degree direction bucket, and each
//! bucket keeps its *own* adaptive noise floor. That way a loud sound on one
//! side only desensitizes its own direction — a faint sound elsewhere still
//! spikes above its local floor and gets its own wedge.

use rustfft::num_complex::Complex;
use rustfft::FftPlanner;
use serde::Serialize;
use std::fs::File;
use std::io::{BufWriter, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Emitter, Manager};

use crate::audio::CaptureBuffer;

/// Analyzer tuning shared with the UI thread; sliders apply instantly.
pub struct AnalyzerParams {
    pub sensitivity: f32,
    pub rear_bias: f32,
    /// Route mono, center-panned audio (voice chat) to a center glow.
    pub comms_filter: bool,
    /// Per-band gain multipliers: [low, mid, high].
    pub band_gains: [f32; 3],
    /// 0..1 — compress dynamics so faint sounds show up and sustained loud
    /// sounds get absorbed into the noise floor.
    pub faint_boost: f32,
    /// 0..1 — suppress diffuse ambient sound. A real source is localized in
    /// one direction; ambience spreads energy over many buckets at once, so
    /// subtracting the spatial average keeps only localized spikes.
    pub ambient_filter: f32,
    /// 0..1 — attenuate the listener's own sounds. Own gunshots/footsteps are
    /// rendered front-centered at near-max loudness; distant sources are
    /// quieter and directional.
    pub self_filter: f32,
    /// Append per-frame pulse data to a JSONL file for offline tuning.
    pub session_log: bool,
}

const FFT_SIZE: usize = 2048;
// Deliberately non-contiguous bands with guard gaps between them, so that a
// mid-range source's harmonic skirts don't automatically light up low and
// high. Low = drum/bass/vehicle fundamentals, mid = melodic body, voices,
// footstep body, high = cymbal/gunshot-crack sizzle well above melodic
// harmonics. Content in the gaps still exists — it just doesn't get to claim
// a band identity. "If everything is mid, nothing is mid."
const BANDS: [(&str, f32, f32); 3] = [
    ("low", 40.0, 160.0),
    ("mid", 250.0, 1400.0),
    ("high", 2800.0, 8000.0),
];
/// 10-degree angular buckets around the full circle.
const NUM_BUCKETS: usize = 36;
const BUCKET_DEG: f32 = 360.0 / NUM_BUCKETS as f32;
/// Max simultaneous directional sources shown per band.
const MAX_TRACKS: usize = 3;

#[derive(Serialize, Clone)]
struct Pulse {
    /// Stable id of the tracked source (for movement trails). 0 = untracked.
    id: u32,
    angle: Option<f32>,
    strength: f32,
    band: &'static str,
    confidence: f32,
    onset: bool,
    /// Subtle-but-distinct directional sound (quiet footsteps above ambience).
    subtle: bool,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct AudioFrame {
    pulses: Vec<Pulse>,
    overall: f32,
    /// Non-directional (voice/comms) energy, rendered as a center glow.
    center: f32,
    /// A confident new source just appeared in the rear 120-degree sector.
    rear_alert: bool,
    channels: u16,
    surround: bool,
}

/// A directional source followed across frames so wedges move smoothly
/// instead of flickering.
struct Track {
    id: u32,
    dir_x: f32,
    dir_y: f32,
    strength: f32,
    confidence: f32,
    fresh: bool,
    /// Frames this track has been alive; long-lived faint tracks are the
    /// "green channel" (sustained ambient-ish directional sound).
    age: u32,
}

impl Track {
    fn angle_deg(&self) -> f32 {
        self.dir_x.atan2(self.dir_y).to_degrees()
    }
}

struct BandState {
    /// Adaptive noise floor (dB) per angular bucket.
    bucket_floors: [f32; NUM_BUCKETS],
    /// Adaptive floor for the band's total energy (mono display + comms glow).
    total_floor_db: f32,
    total_smoothed: f32,
    tracks: Vec<Track>,
}

impl BandState {
    fn new() -> Self {
        BandState {
            bucket_floors: [-100.0; NUM_BUCKETS],
            total_floor_db: -90.0,
            total_smoothed: 0.0,
            tracks: Vec::new(),
        }
    }
}

/// Compass angles (degrees, 0 = front/N, clockwise) for standard WASAPI
/// channel orders. `None` = ignore the channel (LFE has no direction).
fn channel_angles(channels: usize) -> Option<Vec<Option<f32>>> {
    match channels {
        4 => Some(vec![Some(-45.0), Some(45.0), Some(-135.0), Some(135.0)]),
        6 => Some(vec![
            Some(-30.0),
            Some(30.0),
            Some(0.0),
            None, // LFE
            Some(-110.0),
            Some(110.0),
        ]),
        8 => Some(vec![
            Some(-30.0),
            Some(30.0),
            Some(0.0),
            None, // LFE
            Some(-150.0),
            Some(150.0),
            Some(-90.0),
            Some(90.0),
        ]),
        _ => None,
    }
}

/// Detect non-positional audio so it lights the center dot instead of
/// jamming the directional display. Two cases share one signature —
/// left/right channels that are highly correlated and evenly balanced:
/// voice chat (mono, identical L/R) and game music / symmetric ambience
/// (stereo but centered). Real 3D-positioned sounds always decorrelate the
/// channels (HRTF, pan, reverb), so the moment a positional sound plays on
/// top, correlation drops and the needles come back.
fn detect_comms(channel_data: &[Vec<f32>]) -> bool {
    if channel_data.len() < 2 {
        return false;
    }
    let l = &channel_data[0];
    let r = &channel_data[1];
    let mut dot = 0.0f64;
    let mut el = 0.0f64;
    let mut er = 0.0f64;
    for i in 0..l.len() {
        dot += (l[i] as f64) * (r[i] as f64);
        el += (l[i] as f64) * (l[i] as f64);
        er += (r[i] as f64) * (r[i] as f64);
    }
    let total = el + er;
    if total < 1e-10 {
        return false;
    }
    let corr = dot / (el.sqrt() * er.sqrt() + 1e-12);
    let pan = (er - el) / total;
    let rest: f64 = channel_data
        .iter()
        .skip(2)
        .map(|c| c.iter().map(|s| (*s as f64) * (*s as f64)).sum::<f64>())
        .sum();
    corr > 0.85 && pan.abs() < 0.06 && total > rest * 2.5
}

fn bucket_of(angle_deg: f32) -> usize {
    let a = angle_deg.rem_euclid(360.0);
    ((a / BUCKET_DEG) as usize).min(NUM_BUCKETS - 1)
}

fn angular_distance(a: f32, b: f32) -> f32 {
    let d = (a - b).rem_euclid(360.0);
    if d > 180.0 {
        360.0 - d
    } else {
        d
    }
}

pub fn run(
    app: AppHandle,
    buffer: Arc<Mutex<CaptureBuffer>>,
    params: Arc<Mutex<AnalyzerParams>>,
    stop: Arc<AtomicBool>,
) {
    let mut planner = FftPlanner::<f32>::new();
    let fft = planner.plan_fft_forward(FFT_SIZE);
    let hann: Vec<f32> = (0..FFT_SIZE)
        .map(|i| {
            let x = std::f32::consts::PI * i as f32 / (FFT_SIZE - 1) as f32;
            x.sin() * x.sin()
        })
        .collect();

    let mut band_states: Vec<BandState> = (0..BANDS.len()).map(|_| BandState::new()).collect();
    let mut next_track_id: u32 = 1;
    let mut log_writer: Option<BufWriter<File>> = None;
    let mut log_frames: u32 = 0;
    let log_epoch = Instant::now();
    let mut scratch = vec![Complex::new(0.0f32, 0.0); FFT_SIZE];
    let mut channel_data: Vec<Vec<f32>> = Vec::new();
    // Per-channel power spectra up to the highest analyzed bin.
    let mut spectra: Vec<Vec<f32>> = Vec::new();
    // Complex spectra of the front L/R pair, for coherence estimation.
    let mut spec_c0: Vec<Complex<f32>> = Vec::new();
    let mut spec_c1: Vec<Complex<f32>> = Vec::new();
    // Precedence-effect state: previous per-bin power (for onset flux) and
    // running cross-spectrum EMAs (for L/R coherence).
    let mut prev_power: Vec<f32> = Vec::new();
    let mut coh_re: Vec<f32> = Vec::new();
    let mut coh_im: Vec<f32> = Vec::new();
    let mut coh_ll: Vec<f32> = Vec::new();
    let mut coh_rr: Vec<f32> = Vec::new();

    while !stop.load(Ordering::Relaxed) {
        std::thread::sleep(Duration::from_millis(16));

        let (channels, sample_rate) = {
            let b = buffer.lock().unwrap();
            let channels = b.channels;
            let sample_rate = b.sample_rate;
            if channels == 0 || sample_rate == 0 || b.samples.len() < channels * FFT_SIZE {
                continue;
            }
            channel_data.resize_with(channels, Vec::new);
            let start = b.samples.len() - channels * FFT_SIZE;
            for (ch, out) in channel_data.iter_mut().enumerate() {
                out.clear();
                out.extend(
                    b.samples
                        .iter()
                        .skip(start + ch)
                        .step_by(channels)
                        .take(FFT_SIZE),
                );
            }
            (channels, sample_rate)
        };

        let (sens, rear_bias, comms_filter, band_gains, faint, ambient, self_filter, session_log) = {
            let p = params.lock().unwrap();
            (
                p.sensitivity,
                p.rear_bias,
                p.comms_filter,
                p.band_gains,
                p.faint_boost,
                p.ambient_filter,
                p.self_filter,
                p.session_log,
            )
        };
        let is_comms = comms_filter && detect_comms(&channel_data);
        // Sensitivity is a pure input-gain boost to offset a low Windows
        // volume slider: 0% = unity (normal volume), 100% = 10x amplitude.
        let energy_gain = {
            let g = 1.0 + 9.0 * sens;
            g * g
        };
        let gate_db = 9.0;
        let gamma = 0.7f32;
        let k_up = 0.015;

        let bin_hz = sample_rate as f32 / FFT_SIZE as f32;
        let max_bin = ((8000.0 / bin_hz).floor() as usize).min(FFT_SIZE / 2);

        // FFT per channel, keep power spectra for per-bin direction work.
        spectra.resize_with(channels, Vec::new);
        for (ch, samples) in channel_data.iter().enumerate() {
            for (i, s) in samples.iter().enumerate() {
                scratch[i] = Complex::new(s * hann[i], 0.0);
            }
            fft.process(&mut scratch);
            if ch == 0 {
                spec_c0.clear();
                spec_c0.extend_from_slice(&scratch[..=max_bin]);
            } else if ch == 1 {
                spec_c1.clear();
                spec_c1.extend_from_slice(&scratch[..=max_bin]);
            }
            let out = &mut spectra[ch];
            out.clear();
            out.extend(
                (0..=max_bin).map(|i| scratch[i].norm_sqr() / FFT_SIZE as f32 * energy_gain),
            );
        }

        // --- per-bin direction-vote weights (precedence effect) ---
        // Human hearing localizes on the first-arriving transient and ignores
        // the diffuse reverb tail; we do the same. A bin votes strongly when
        // (a) its energy just jumped (onset = direct sound) and, in stereo,
        // (b) left/right are coherent (direct) rather than diffuse (reverb).
        // This is what keeps a gunshot's high-frequency crack pointing at the
        // shooter instead of wandering with the echo tail.
        let nbins = max_bin + 1;
        if prev_power.len() != nbins {
            prev_power = vec![0.0; nbins];
            coh_re = vec![0.0; nbins];
            coh_im = vec![0.0; nbins];
            coh_ll = vec![1e-12; nbins];
            coh_rr = vec![1e-12; nbins];
        }
        let mut vote_w = vec![0.0f32; nbins];
        let use_coherence = channels == 2 && spec_c1.len() == nbins;
        for i in 0..nbins {
            let p_now: f32 = spectra.iter().map(|s| s[i]).sum();
            let flux_norm = ((p_now - prev_power[i]).max(0.0)) / (p_now + 1e-12);
            prev_power[i] = p_now;
            let mut w = 0.25 + 0.75 * flux_norm;
            if use_coherence {
                let cross = spec_c0[i] * spec_c1[i].conj();
                let k = 0.25f32;
                coh_re[i] += (cross.re - coh_re[i]) * k;
                coh_im[i] += (cross.im - coh_im[i]) * k;
                coh_ll[i] += (spec_c0[i].norm_sqr() - coh_ll[i]) * k;
                coh_rr[i] += (spec_c1[i].norm_sqr() - coh_rr[i]) * k;
                let coh = ((coh_re[i] * coh_re[i] + coh_im[i] * coh_im[i])
                    / (coh_ll[i] * coh_rr[i] + 1e-18))
                    .clamp(0.0, 1.0);
                w *= 0.3 + 0.7 * coh;
            }
            vote_w[i] = w;
        }

        // Speaker angle map with rear emphasis applied.
        let angles = channel_angles(channels);
        let surround = angles.is_some();
        let adjusted: Option<Vec<Option<(f32, f32)>>> = angles.as_ref().map(|map| {
            map.iter()
                .map(|maybe_deg| {
                    maybe_deg.map(|deg| {
                        let mut d = deg;
                        let mut w = 1.0f32;
                        if d.abs() > 90.0 {
                            w = 1.0 + 2.0 * rear_bias;
                            let extra = (180.0 - d.abs()).min(rear_bias * 40.0);
                            d = d.signum() * (d.abs() + extra);
                        }
                        (d, w)
                    })
                })
                .collect()
        });

        let mut pulses: Vec<Pulse> = Vec::new();
        let mut overall = 0.0f32;

        for (bi, (name, lo, hi)) in BANDS.iter().enumerate() {
            let lo_bin = (lo / bin_hz).ceil() as usize;
            let hi_bin = ((hi / bin_hz).floor() as usize).min(max_bin);
            let state = &mut band_states[bi];

            // --- band total (for mono display, comms glow, overall level) ---
            let total: f32 = (lo_bin..=hi_bin)
                .map(|bin| spectra.iter().map(|s| s[bin]).sum::<f32>())
                .sum::<f32>()
                * band_gains[bi];
            let db = 10.0 * (total + 1e-12).log10();
            let k = if db < state.total_floor_db { 0.3 } else { k_up };
            state.total_floor_db += (db - state.total_floor_db) * k;
            let raw_total = ((db - state.total_floor_db - gate_db) / 25.0)
                .clamp(0.0, 1.0)
                .powf(gamma);
            // Piano-key envelope: instant attack, reverb-like decay. This is
            // what makes the display tap with the beat instead of flickering.
            if raw_total > state.total_smoothed {
                state.total_smoothed = raw_total;
            } else {
                state.total_smoothed *= 0.92;
            }
            overall = overall.max(state.total_smoothed);

            let directional_possible = channels >= 2;
            if is_comms || !directional_possible {
                // No wedges this frame; let existing tracks decay.
                for t in state.tracks.iter_mut() {
                    t.strength *= 0.7;
                    t.fresh = false;
                }
                state.tracks.retain(|t| t.strength > 0.03);
                if !directional_possible && state.total_smoothed > 0.01 {
                    pulses.push(Pulse {
                        id: 0,
                        angle: None,
                        strength: state.total_smoothed,
                        band: name,
                        confidence: 0.0,
                        onset: false,
                        subtle: false,
                    });
                }
            } else {
                // --- angular energy histogram from per-bin directions ---
                let mut hist = [0.0f32; NUM_BUCKETS];
                for bin in lo_bin..=hi_bin {
                    let (angle, energy) = if let Some(map) = &adjusted {
                        let mut x = 0.0f32;
                        let mut y = 0.0f32;
                        let mut used = 0.0f32;
                        for (ch, entry) in map.iter().enumerate() {
                            if let Some((d, w)) = entry {
                                let e = spectra[ch][bin] * w;
                                let r = d.to_radians();
                                x += e * r.sin();
                                y += e * r.cos();
                                used += e;
                            }
                        }
                        if used < 1e-12 {
                            continue;
                        }
                        (x.atan2(y).to_degrees(), used)
                    } else {
                        let l = spectra[0][bin];
                        let r = spectra[1][bin];
                        let e = l + r;
                        if e < 1e-12 {
                            continue;
                        }
                        let pan = ((r - l) / e).clamp(-1.0, 1.0);
                        (pan * 90.0, e)
                    };
                    hist[bucket_of(angle)] += energy * vote_w[bin] * band_gains[bi];
                }

                // --- per-bucket adaptive floors -> excess (0..1) ---
                let mut excess = [0.0f32; NUM_BUCKETS];
                for i in 0..NUM_BUCKETS {
                    let bdb = 10.0 * (hist[i] + 1e-12).log10();
                    let floor = &mut state.bucket_floors[i];
                    let k = if bdb < *floor { 0.3 } else { k_up };
                    *floor = (*floor + (bdb - *floor) * k).max(-100.0);
                    excess[i] = ((bdb - *floor - gate_db) / 25.0).clamp(0.0, 1.0).powf(gamma);
                }
                // Circular smoothing merges adjacent buckets into one lobe.
                let mut smoothed = [0.0f32; NUM_BUCKETS];
                for i in 0..NUM_BUCKETS {
                    let prev = excess[(i + NUM_BUCKETS - 1) % NUM_BUCKETS];
                    let next = excess[(i + 1) % NUM_BUCKETS];
                    smoothed[i] = 0.25 * prev + 0.5 * excess[i] + 0.25 * next;
                }

                // --- ambient rejection: subtract the diffuse spatial mean ---
                // Ambience lights up many directions at once; a real source is
                // a localized spike above that spread.
                let spatial_mean = smoothed.iter().sum::<f32>() / NUM_BUCKETS as f32;
                let ambient_cut = ambient * spatial_mean * 1.6;
                for v in smoothed.iter_mut() {
                    *v = (*v - ambient_cut).max(0.0);
                }
                let peak_gate = 0.06 + ambient * 0.18;

                // --- peak picking: local maxima, strongest first ---
                let mut peaks: Vec<(usize, f32)> = (0..NUM_BUCKETS)
                    .filter(|&i| {
                        let prev = smoothed[(i + NUM_BUCKETS - 1) % NUM_BUCKETS];
                        let next = smoothed[(i + 1) % NUM_BUCKETS];
                        smoothed[i] > peak_gate && smoothed[i] >= prev && smoothed[i] >= next
                    })
                    .map(|i| (i, smoothed[i]))
                    .collect();
                peaks.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap());
                let mut chosen: Vec<(f32, f32, f32)> = Vec::new(); // angle, strength, confidence
                for (idx, peak_val) in peaks {
                    if chosen.len() >= MAX_TRACKS {
                        break;
                    }
                    let center = idx as f32 * BUCKET_DEG + BUCKET_DEG / 2.0;
                    if chosen
                        .iter()
                        .any(|(a, _, _)| angular_distance(*a, center) < 30.0)
                    {
                        continue;
                    }
                    // Refine angle: circular weighted mean over +/-2 buckets.
                    let mut x = 0.0f32;
                    let mut y = 0.0f32;
                    let mut region = 0.0f32;
                    for off in -2i32..=2 {
                        let j = (idx as i32 + off).rem_euclid(NUM_BUCKETS as i32) as usize;
                        let a = (j as f32 * BUCKET_DEG + BUCKET_DEG / 2.0).to_radians();
                        x += smoothed[j] * a.sin();
                        y += smoothed[j] * a.cos();
                        region += smoothed[j];
                    }
                    let angle = x.atan2(y).to_degrees();
                    // Sharper lobes -> higher confidence; stereo is capped
                    // because front/back is unknowable from two channels.
                    let sharpness = peak_val / (region / 5.0 + 1e-6);
                    let mut confidence = (0.2 + (sharpness - 1.0) * 0.25).clamp(0.15, 0.95);
                    if !surround {
                        confidence = confidence.min(0.6);
                    }
                    chosen.push((angle, peak_val, confidence));
                }

                // --- track matching for temporal smoothness ---
                for t in state.tracks.iter_mut() {
                    t.fresh = false;
                    t.age += 1;
                }
                let mut matched = vec![false; state.tracks.len()];
                for (angle, mut strength, confidence) in chosen {
                    // Self filter: your own gunshots/footsteps render dead
                    // ahead at near-max loudness; attenuate that signature.
                    if self_filter > 0.0
                        && strength > 0.8
                        && angular_distance(angle, 0.0) < 30.0
                    {
                        strength *= 1.0 - self_filter * 0.85;
                    }
                    let best = state
                        .tracks
                        .iter()
                        .enumerate()
                        .filter(|(i, t)| {
                            !matched[*i] && angular_distance(t.angle_deg(), angle) < 35.0
                        })
                        .min_by(|(_, a), (_, b)| {
                            angular_distance(a.angle_deg(), angle)
                                .partial_cmp(&angular_distance(b.angle_deg(), angle))
                                .unwrap()
                        })
                        .map(|(i, _)| i);
                    let r = angle.to_radians();
                    match best {
                        Some(i) => {
                            let t = &mut state.tracks[i];
                            t.dir_x += (r.sin() - t.dir_x) * 0.4;
                            t.dir_y += (r.cos() - t.dir_y) * 0.4;
                            // Piano-key envelope: attack instantly on a hit,
                            // then fade like a released key. Sustained green
                            // sources hold longer (scaled by faint boost).
                            if strength > t.strength {
                                // Re-onset: a sharp hit on an existing track
                                // (repeated drum beat, next footstep) counts
                                // as a fresh distinct sound again.
                                if strength > t.strength * 1.6 && strength > 0.1 {
                                    t.fresh = true;
                                }
                                t.strength = strength;
                            } else {
                                let sustained = t.age > 20;
                                let decay = if sustained { 0.97 + faint * 0.015 } else { 0.92 };
                                t.strength *= decay;
                            }
                            t.confidence += (confidence - t.confidence) * 0.3;
                            matched[i] = true;
                        }
                        None => {
                            if state.tracks.len() < MAX_TRACKS {
                                state.tracks.push(Track {
                                    id: next_track_id,
                                    dir_x: r.sin(),
                                    dir_y: r.cos(),
                                    strength,
                                    confidence,
                                    fresh: true,
                                    age: 0,
                                });
                                next_track_id = next_track_id.wrapping_add(1).max(1);
                                matched.push(true);
                            }
                        }
                    }
                }
                for (i, t) in state.tracks.iter_mut().enumerate() {
                    if i < matched.len() && !matched[i] {
                        // Reverb-style fade-out rather than an abrupt cut.
                        t.strength *= 0.90;
                    }
                }
                state.tracks.retain(|t| t.strength > 0.03);

                for t in &state.tracks {
                    overall = overall.max(t.strength);
                    // Green channel: sustained, faint, directional sound —
                    // ambience-adjacent signals distinct from the transient
                    // taps (band colors). Faint boost widens its net.
                    let subtle = t.age > 20
                        && t.strength > 0.05
                        && t.strength < (0.35 + 0.35 * faint)
                        && t.confidence > 0.3;
                    pulses.push(Pulse {
                        id: t.id,
                        angle: Some(t.angle_deg()),
                        strength: t.strength,
                        band: name,
                        confidence: t.confidence,
                        onset: t.fresh && t.strength > 0.1,
                        subtle,
                    });
                }
            }
        }

        // --- cross-band spill suppression ---
        // A single source's harmonics leak into neighboring bands AT THE SAME
        // ANGLE. A band only displays a source when it is genuinely distinct
        // there: if another band has a co-located source that is
        // overwhelmingly stronger, this one is treated as spill and dropped.
        // Green (sustained ambient) pulses are exempt — they are a separate
        // semantic layer and already render translucent.
        let mut keep = vec![true; pulses.len()];
        for i in 0..pulses.len() {
            if pulses[i].subtle {
                continue;
            }
            let Some(ai) = pulses[i].angle else { continue };
            for j in 0..pulses.len() {
                if i == j || pulses[j].band == pulses[i].band {
                    continue;
                }
                let Some(aj) = pulses[j].angle else { continue };
                if angular_distance(ai, aj) < 20.0
                    && pulses[j].strength > 2.2 * pulses[i].strength
                {
                    keep[i] = false;
                    break;
                }
            }
        }
        let mut keep_iter = keep.iter();
        pulses.retain(|_| *keep_iter.next().unwrap());

        // Rear alert: a FAINT new source appeared behind you. Loud rear
        // sounds are excluded on purpose — the user can hear those; it's the
        // quiet ones that need the flash.
        let rear_alert = pulses.iter().any(|p| {
            p.onset
                && p.strength > 0.05
                && p.strength < 0.45
                && p.angle
                    .map(|a| angular_distance(a, 180.0) < 60.0)
                    .unwrap_or(false)
        });

        // --- optional session log (JSONL) for offline tuning ---
        if session_log {
            if log_writer.is_none() {
                if let Ok(dir) = app.path().app_config_dir() {
                    let stamp = SystemTime::now()
                        .duration_since(UNIX_EPOCH)
                        .map(|d| d.as_secs())
                        .unwrap_or(0);
                    let path = dir.join(format!("session-{stamp}.jsonl"));
                    if let Ok(f) = File::create(&path) {
                        log_writer = Some(BufWriter::new(f));
                    }
                }
            }
            if let Some(w) = log_writer.as_mut() {
                if !pulses.is_empty() {
                    let line = serde_json::json!({
                        "t": log_epoch.elapsed().as_millis() as u64,
                        "comms": is_comms,
                        "pulses": pulses,
                    });
                    let _ = writeln!(w, "{line}");
                }
                log_frames += 1;
                if log_frames % 120 == 0 {
                    let _ = w.flush();
                }
            }
        } else if let Some(mut w) = log_writer.take() {
            let _ = w.flush();
        }

        let _ = app.emit(
            "audio-frame",
            AudioFrame {
                pulses,
                overall,
                center: if is_comms { overall } else { 0.0 },
                rear_alert,
                channels: channels as u16,
                surround,
            },
        );
    }
}
