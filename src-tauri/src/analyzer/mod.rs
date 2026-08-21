//! 60 Hz analysis loop: FFT -> frequency bands -> angular energy histogram ->
//! multiple simultaneous direction estimates with honest confidence.
//!
//! Every FFT bin contributes energy to a 10-degree direction bucket, and each
//! bucket keeps its *own* adaptive noise floor. That way a loud sound on one
//! side only desensitizes its own direction — a faint sound elsewhere still
//! spikes above its local floor and gets its own wedge.
//!
//! IMPORTANT design note on gain vs. gate: because every detection is measured
//! as `level - adaptive_floor`, any constant multiplier applied to the input is
//! absorbed by the floor within a second and has no lasting effect. Controls
//! that need to change *how much shows up* (overall sensitivity, per-band
//! weighting) therefore move the detection **gate** in dB rather than scaling
//! energy.

use rustfft::num_complex::Complex;
use rustfft::{Fft, FftPlanner};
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
    /// 0..1 — lowers the detection gate (does NOT scale input energy).
    pub sensitivity: f32,
    pub rear_bias: f32,
    /// Route non-positional (centered/correlated) audio to the center dot.
    pub comms_filter: bool,
    /// Per-band weighting [low, mid, high]; applied as a gate offset in dB.
    pub band_gains: [f32; 3],
    /// Muted bands emit nothing AND are excluded from the cross-band spill
    /// veto, so muting can never hide another band's sources.
    pub band_muted: [bool; 3],
    /// 0..1 — widens the green (sustained faint directional) channel and makes
    /// those sources hold longer.
    pub faint_boost: f32,
    /// 0..1 — suppress diffuse ambient sound. A real source is localized in
    /// one direction; ambience spreads energy over many buckets at once, so
    /// subtracting the spatial average keeps only localized spikes.
    pub ambient_filter: f32,
    /// 0..1 — attenuate the listener's own sounds (front-centered, near-max).
    pub self_filter: f32,
    /// Append per-frame pulse data to a JSONL file for offline tuning.
    pub session_log: bool,
}

// Deliberately non-contiguous bands with guard gaps between them, so that a
// mid-range source's harmonic skirts don't automatically light up low and
// high. Content in the gaps still exists — it just doesn't get to claim a band
// identity. "If everything is mid, nothing is mid."
//
// Edges checked against ~50 min of recorded gameplay: transient energy
// concentrates at 200-1400 Hz (~48%) and below 200 Hz (~28%, peaking in
// 60-120 Hz), with only ~13% landing in 2.6-9 kHz. The low edge was widened to
// 200 Hz to cover the measured LF lobe; the sparse high band is compensated
// with a gate offset instead of a gain (see BAND_GATE_TRIM).
const BANDS: [(&str, f32, f32); 3] = [
    ("low", 40.0, 200.0),
    ("mid", 260.0, 1400.0),
    ("high", 2600.0, 9000.0),
];

/// Per-band gate trim in dB, correcting for how little of a typical event's
/// energy lands in each band. The high band carries ~13% of event energy
/// against the mid band's ~48%, so without this it needs a much louder event
/// to cross the same threshold — which is exactly backwards, since the crisp
/// high-frequency transients are the most localisable cues we have.
/// The low trim targets distant gunfire specifically: air absorption leaves
/// only sub-200 Hz energy at range, so those arrive quiet and would otherwise
/// sit under the gate. Sustained rumble is not boosted with it, because the
/// onset-flux weighting above already suppresses steady content.
const BAND_GATE_TRIM: [f32; 3] = [-2.0, 0.0, -4.0];

/// Probe ranges for the distance estimate. Air absorption strips high
/// frequencies with distance, so an event rich in 2.6-9 kHz is near and one
/// carrying only sub-200 Hz energy is far. Measured HF/LF ratio across
/// recorded gameplay spans p25 0.06 to p75 4.46 — wide enough to be a usable
/// discriminator, and it is ordinary acoustics rather than game knowledge.
const NEAR_PROBE_HZ: (f32, f32) = (2600.0, 9000.0);
const FAR_PROBE_HZ: (f32, f32) = (40.0, 200.0);
/// 10-degree angular buckets around the full circle.
const NUM_BUCKETS: usize = 72;
const BUCKET_DEG: f32 = 360.0 / NUM_BUCKETS as f32;
/// Pulses closer together than this are treated as one physical sound and are
/// snapped onto a shared bearing. Without it each band estimates the same
/// gunshot independently and paints a fan tens of degrees wide.
const CONSENSUS_DEG: f32 = 30.0;
/// A weak local maximum sitting this close to a much stronger one is treated
/// as a shoulder of that source rather than a second sound. Deliberately
/// range-limited: a genuinely faint source on a *different* bearing must still
/// get its own track, which is the whole point of the per-direction floors.
const SIDELOBE_DEG: f32 = 55.0;
const SIDELOBE_RATIO: f32 = 0.5;
/// Max simultaneous directional sources shown per band.
const MAX_TRACKS: usize = 3;
/// Target analysis window length. FFT size scales with the device sample rate
/// so frequency resolution stays constant whether the endpoint runs at 44.1,
/// 48, 96 or 192 kHz (a fixed 2048 gave only 3 usable bins in the low band at
/// 96 kHz).
const TARGET_WINDOW_S: f32 = 0.0427;
/// Highest frequency we analyze.
const MAX_HZ: f32 = 8000.0;
/// Session logs roll over to a new file after this many lines (~2 hours).
const MAX_LOG_LINES: u64 = 400_000;

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct Pulse {
    /// Stable id of the tracked source. 0 = untracked.
    id: u32,
    angle: Option<f32>,
    strength: f32,
    band: &'static str,
    confidence: f32,
    onset: bool,
    /// Subtle-but-distinct directional sound (quiet footsteps above ambience).
    subtle: bool,
    /// 0 = only low frequencies survive (far away), 1 = high frequencies
    /// present (near). Derived from the HF/LF balance *in this direction*.
    proximity: f32,
    /// Sharp attack rather than a sustained tone — footsteps, shots, impacts
    /// rather than engines, wind or music.
    transient: bool,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct AudioFrame {
    pulses: Vec<Pulse>,
    overall: f32,
    /// Non-positional (voice/music/centered) energy, shown as a center glow.
    center: f32,
    /// A faint new source just appeared in the rear 120-degree sector.
    rear_alert: bool,
    channels: u16,
    surround: bool,
    // --- diagnostics: "is audio actually reaching me?" ---
    /// Broadband capture RMS mapped to 0..1 over -90..0 dBFS.
    input_level: f32,
    /// Raw capture level in dBFS (-120 when silent).
    input_db: f32,
    sample_rate: u32,
    fft_size: u32,
    /// Per-band level after gating, for the diagnostics readout.
    band_levels: [f32; 3],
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
    /// Decays after each sharp attack. High = this is an impact-like event
    /// (step, shot, door) rather than a sustained tone (engine, wind, music).
    sharpness: f32,
    /// Smoothed HF/LF balance in this direction: 1 = near, 0 = distant.
    proximity: f32,
}

impl Track {
    fn angle_deg(&self) -> f32 {
        self.dir_x.atan2(self.dir_y).to_degrees()
    }
}

struct BandState {
    /// Adaptive noise floor (dB) per angular bucket.
    bucket_floors: [f32; NUM_BUCKETS],
    /// Adaptive floor for the band's total energy (mono display fallback).
    total_floor_db: f32,
    total_smoothed: f32,
    tracks: Vec<Track>,
}

impl BandState {
    fn new() -> Self {
        BandState {
            bucket_floors: [FLOOR_MIN_DB; NUM_BUCKETS],
            total_floor_db: FLOOR_MIN_DB,
            total_smoothed: 0.0,
            tracks: Vec::new(),
        }
    }
}

/// Lowest value an adaptive floor can hold. Digital silence bottoms out around
/// -120 dB given our epsilon, so this is effectively "no clamp" — the previous
/// -100 clamp interacted badly with quiet sources.
const FLOOR_MIN_DB: f32 = -130.0;

/// Track an adaptive noise floor toward `db`.
///
/// Drops fast (the floor should follow a sound ending immediately) and rises
/// slowly (so a sustained sound gradually stops counting as an event). When
/// the floor is far *below* the signal — startup, or a device change — it
/// catches up quickly instead of leaving the display saturated for seconds.
fn adapt_floor(floor: &mut f32, db: f32) {
    let gap = db - *floor;
    let k = if gap < 0.0 {
        0.3
    } else if gap > 30.0 {
        0.25
    } else {
        0.015
    };
    *floor = (*floor + gap * k).max(FLOOR_MIN_DB);
}

fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    if (edge1 - edge0).abs() < 1e-9 {
        return if x >= edge1 { 1.0 } else { 0.0 };
    }
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// FFT length giving a ~43 ms window at any sample rate (power of two).
fn fft_size_for(rate: u32) -> usize {
    let target = (rate as f32 * TARGET_WINDOW_S).max(1.0);
    let mut n = 1024usize;
    while (n as f32) < target && n < 8192 {
        n *= 2;
    }
    n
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
    let mut fft: Option<Arc<dyn Fft<f32>>> = None;
    let mut fft_size = 0usize;
    let mut hann: Vec<f32> = Vec::new();
    let mut scratch: Vec<Complex<f32>> = Vec::new();

    let mut band_states: Vec<BandState> = (0..BANDS.len()).map(|_| BandState::new()).collect();
    // Non-positional (centered) energy gets its own adaptive floor + envelope.
    let mut center_floor_db = FLOOR_MIN_DB;
    let mut center_smoothed = 0.0f32;

    let mut next_track_id: u32 = 1;
    let mut log_writer: Option<BufWriter<File>> = None;
    let mut log_lines: u64 = 0;
    let mut log_part: u32 = 0;
    let mut log_frames: u32 = 0;
    let log_epoch = Instant::now();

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
    let mut vote_w: Vec<f32> = Vec::new();

    while !stop.load(Ordering::Relaxed) {
        std::thread::sleep(Duration::from_millis(16));

        // Re-plan the FFT if the device sample rate changed.
        let wanted_rate = {
            let b = buffer.lock().unwrap();
            b.sample_rate
        };
        if wanted_rate == 0 {
            continue;
        }
        let wanted_size = fft_size_for(wanted_rate);
        if wanted_size != fft_size {
            fft_size = wanted_size;
            fft = Some(planner.plan_fft_forward(fft_size));
            hann = (0..fft_size)
                .map(|i| {
                    let x = std::f32::consts::PI * i as f32 / (fft_size - 1) as f32;
                    x.sin() * x.sin()
                })
                .collect();
            scratch = vec![Complex::new(0.0f32, 0.0); fft_size];
        }
        let Some(fft) = fft.as_ref() else { continue };

        let (channels, sample_rate) = {
            let b = buffer.lock().unwrap();
            let channels = b.channels;
            let sample_rate = b.sample_rate;
            if channels == 0 || sample_rate == 0 || b.samples.len() < channels * fft_size {
                continue;
            }
            channel_data.resize_with(channels, Vec::new);
            let start = b.samples.len() - channels * fft_size;
            for (ch, out) in channel_data.iter_mut().enumerate() {
                out.clear();
                out.extend(
                    b.samples
                        .iter()
                        .skip(start + ch)
                        .step_by(channels)
                        .take(fft_size),
                );
            }
            (channels, sample_rate)
        };

        let (sens, rear_bias, comms_filter, band_gains, band_muted, faint, ambient, self_filter, session_log) = {
            let p = params.lock().unwrap();
            (
                p.sensitivity,
                p.rear_bias,
                p.comms_filter,
                p.band_gains,
                p.band_muted,
                p.faint_boost,
                p.ambient_filter,
                p.self_filter,
                p.session_log,
            )
        };

        // --- capture level (pre-analysis) so the UI can prove audio arrives ---
        let mut sum_sq = 0.0f64;
        let mut n_samples = 0usize;
        for ch in channel_data.iter() {
            for s in ch.iter() {
                sum_sq += (*s as f64) * (*s as f64);
                n_samples += 1;
            }
        }
        let rms = if n_samples > 0 {
            (sum_sq / n_samples as f64).sqrt() as f32
        } else {
            0.0
        };
        let input_db = 20.0 * (rms + 1e-12).log10();
        let input_level = ((input_db + 90.0) / 90.0).clamp(0.0, 1.0);

        // Sensitivity moves the detection GATE, not the input gain: a constant
        // gain is cancelled by the adaptive floors within a second.
        let gate_db = 18.0 - 16.0 * sens;
        let gamma = 0.7f32;

        let bin_hz = sample_rate as f32 / fft_size as f32;
        let max_bin = ((MAX_HZ / bin_hz).floor() as usize).min(fft_size / 2);
        let nbins = max_bin + 1;

        // FFT per channel, keep power spectra for per-bin direction work.
        spectra.resize_with(channels, Vec::new);
        for (ch, samples) in channel_data.iter().enumerate() {
            for (i, s) in samples.iter().enumerate() {
                scratch[i] = Complex::new(s * hann[i], 0.0);
            }
            fft.process(&mut scratch);
            if ch == 0 {
                spec_c0.clear();
                spec_c0.extend_from_slice(&scratch[..nbins]);
            } else if ch == 1 {
                spec_c1.clear();
                spec_c1.extend_from_slice(&scratch[..nbins]);
            }
            let out = &mut spectra[ch];
            out.clear();
            out.extend((0..nbins).map(|i| scratch[i].norm_sqr() / fft_size as f32));
        }

        if prev_power.len() != nbins {
            prev_power = vec![0.0; nbins];
            coh_re = vec![0.0; nbins];
            coh_im = vec![0.0; nbins];
            coh_ll = vec![1e-12; nbins];
            coh_rr = vec![1e-12; nbins];
            vote_w = vec![0.0; nbins];
        }

        let use_coherence = channels >= 2 && spec_c1.len() == nbins;
        let has_center_channel = matches!(channels, 6 | 8);

        // --- per-bin vote weights + non-positional (center) routing ---
        //
        // Two effects combine per frequency bin:
        //  * Precedence effect: human hearing localizes on the first-arriving
        //    transient and ignores the diffuse reverb tail. Bins whose energy
        //    just jumped (onset flux) and whose channels are coherent (direct
        //    sound, not reverb) vote strongly.
        //  * Center routing: voice chat and centered music are near-perfectly
        //    correlated and dead-centre. Previously ONE global detector blanked
        //    every band when it tripped, so a centered music bed could hide a
        //    panned footstep entirely. Now the decision is per bin: only the
        //    correlated bins are pulled out into the center glow, and anything
        //    genuinely panned keeps its wedge.
        let mut center_energy = 0.0f32;
        for i in 0..nbins {
            let p_now: f32 = spectra.iter().map(|s| s[i]).sum();
            let flux_norm = ((p_now - prev_power[i]).max(0.0)) / (p_now + 1e-12);
            prev_power[i] = p_now;
            // Floor kept low so steady content (wind, engines, rain, music
            // beds) contributes little to the direction histogram, while a
            // sharp arrival still votes at full weight. This is the main lever
            // against ambient clutter, and it also sharpens distant shots,
            // whose onset is abrupt even when the sound is quiet.
            let mut w = 0.15 + 0.85 * flux_norm;

            let mut center_score = 0.0f32;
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

                if has_center_channel {
                    // Surround: "non-positional" means the dedicated C channel
                    // carries this bin.
                    let c = spectra[2][i];
                    let tot: f32 = spectra.iter().map(|s| s[i]).sum::<f32>() + 1e-12;
                    center_score = smoothstep(0.45, 0.80, c / tot);
                } else {
                    // Stereo: highly correlated AND dead-centre.
                    let l = spectra[0][i];
                    let r = spectra[1][i];
                    let e = l + r;
                    let pan = if e > 1e-12 { ((r - l) / e).abs() } else { 1.0 };
                    center_score = smoothstep(0.88, 0.985, coh) * smoothstep(0.12, 0.04, pan);
                }
            }

            center_energy += p_now * center_score;
            if comms_filter {
                w *= 1.0 - center_score;
            }
            vote_w[i] = w;
        }

        // Center glow level, with its own floor so it behaves like a band.
        let center_db = 10.0 * (center_energy + 1e-12).log10();
        adapt_floor(&mut center_floor_db, center_db);
        let center_raw = ((center_db - center_floor_db - gate_db) / 25.0)
            .clamp(0.0, 1.0)
            .powf(gamma);
        if center_raw > center_smoothed {
            center_smoothed = center_raw;
        } else {
            center_smoothed *= 0.92;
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

        // --- per-bin direction, computed once and shared by every band ---
        // Each bin's angle is independent of which band claims it, so deriving
        // it once also lets the distance probes below reuse the same geometry.
        let mut bin_angle = vec![0.0f32; nbins];
        let mut bin_energy = vec![0.0f32; nbins];
        if channels >= 2 {
            for bin in 0..nbins {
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
                        (0.0, 0.0)
                    } else {
                        (x.atan2(y).to_degrees(), used)
                    }
                } else {
                    let l = spectra[0][bin];
                    let r = spectra[1][bin];
                    let e = l + r;
                    if e < 1e-12 {
                        (0.0, 0.0)
                    } else {
                        (((r - l) / e).clamp(-1.0, 1.0) * 90.0, e)
                    }
                };
                bin_angle[bin] = angle;
                bin_energy[bin] = energy;
            }
        }

        // --- directional distance probes ---
        // High frequencies are absorbed by air far more quickly than low ones,
        // so the HF/LF balance *arriving from a given direction* is a physical
        // proxy for how far away that source is. Accumulated per direction so a
        // distant thump on one bearing is not confused by a nearby crack on
        // another.
        let mut near_hist = [0.0f32; NUM_BUCKETS];
        let mut far_hist = [0.0f32; NUM_BUCKETS];
        if channels >= 2 {
            let probe = |lo: f32, hi: f32| {
                let a = ((lo / bin_hz).ceil() as usize).min(max_bin);
                let b = ((hi / bin_hz).floor() as usize).min(max_bin);
                (a, b)
            };
            let (n0, n1) = probe(NEAR_PROBE_HZ.0, NEAR_PROBE_HZ.1);
            let (f0, f1) = probe(FAR_PROBE_HZ.0, FAR_PROBE_HZ.1);
            for bin in n0..=n1.max(n0) {
                if bin_energy[bin] > 0.0 {
                    near_hist[bucket_of(bin_angle[bin])] += bin_energy[bin];
                }
            }
            for bin in f0..=f1.max(f0) {
                if bin_energy[bin] > 0.0 {
                    far_hist[bucket_of(bin_angle[bin])] += bin_energy[bin];
                }
            }
        }
        // Spread each probe over neighbouring buckets so a track sitting on a
        // bucket edge still gets a stable reading.
        let probe_at = |hist: &[f32; NUM_BUCKETS], b: usize| -> f32 {
            let p = hist[(b + NUM_BUCKETS - 1) % NUM_BUCKETS];
            let n = hist[(b + 1) % NUM_BUCKETS];
            0.25 * p + 0.5 * hist[b] + 0.25 * n
        };

        let mut pulses: Vec<Pulse> = Vec::new();
        let mut band_levels = [0.0f32; 3];

        for (bi, (name, lo, hi)) in BANDS.iter().enumerate() {
            let lo_bin = ((lo / bin_hz).ceil() as usize).min(max_bin);
            let hi_bin = ((hi / bin_hz).floor() as usize).min(max_bin);
            if lo_bin > hi_bin {
                continue;
            }
            let state = &mut band_states[bi];

            // Band weighting is a gate offset in dB (a linear multiplier would
            // be swallowed by the adaptive floor). 300% ≈ 9.5 dB more sensitive.
            // BAND_GATE_TRIM compensates for bands that inherently carry less
            // of an event's energy.
            let band_gate =
                gate_db - 20.0 * band_gains[bi].max(0.01).log10() + BAND_GATE_TRIM[bi];

            // --- band total (mono fallback + diagnostics readout) ---
            let total: f32 = (lo_bin..=hi_bin)
                .map(|bin| spectra.iter().map(|s| s[bin]).sum::<f32>())
                .sum();
            let db = 10.0 * (total + 1e-12).log10();
            adapt_floor(&mut state.total_floor_db, db);
            let raw_total = ((db - state.total_floor_db - band_gate) / 25.0)
                .clamp(0.0, 1.0)
                .powf(gamma);
            // Piano-key envelope: instant attack, reverb-like decay. This is
            // what makes the display tap with the beat instead of flickering.
            if raw_total > state.total_smoothed {
                state.total_smoothed = raw_total;
            } else {
                state.total_smoothed *= 0.92;
            }
            band_levels[bi] = state.total_smoothed;

            let directional_possible = channels >= 2;
            if !directional_possible {
                for t in state.tracks.iter_mut() {
                    t.strength *= 0.7;
                    t.fresh = false;
                }
                state.tracks.retain(|t| t.strength > 0.03);
                if state.total_smoothed > 0.01 {
                    pulses.push(Pulse {
                        id: 0,
                        angle: None,
                        strength: state.total_smoothed,
                        band: name,
                        confidence: 0.0,
                        onset: false,
                        subtle: false,
                        proximity: 0.5,
                        transient: false,
                    });
                }
                continue;
            }

            // --- angular energy histogram from the shared per-bin directions ---
            let mut hist = [0.0f32; NUM_BUCKETS];
            for bin in lo_bin..=hi_bin {
                if bin_energy[bin] <= 0.0 {
                    continue;
                }
                hist[bucket_of(bin_angle[bin])] += bin_energy[bin] * vote_w[bin];
            }

            // --- per-bucket adaptive floors -> excess (0..1) ---
            let mut excess = [0.0f32; NUM_BUCKETS];
            for i in 0..NUM_BUCKETS {
                let bdb = 10.0 * (hist[i] + 1e-12).log10();
                adapt_floor(&mut state.bucket_floors[i], bdb);
                excess[i] = ((bdb - state.bucket_floors[i] - band_gate) / 25.0)
                    .clamp(0.0, 1.0)
                    .powf(gamma);
            }
            // Circular smoothing merges adjacent buckets into one lobe.
            let mut smoothed = [0.0f32; NUM_BUCKETS];
            for i in 0..NUM_BUCKETS {
                let prev = excess[(i + NUM_BUCKETS - 1) % NUM_BUCKETS];
                let next = excess[(i + 1) % NUM_BUCKETS];
                smoothed[i] = 0.18 * prev + 0.64 * excess[i] + 0.18 * next;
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
            // total_cmp: NaN-safe. partial_cmp().unwrap() would panic and kill
            // the analyzer thread silently.
            peaks.sort_by(|a, b| b.1.total_cmp(&a.1));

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
                // Sidelobe rejection. `peaks` is sorted strongest-first, so
                // anything already chosen is stronger than this candidate.
                // A much weaker maximum just off a strong one is a shoulder of
                // that source, and those spurious second tracks were the main
                // remaining cause of a sound occupying a wide arc.
                if chosen.iter().any(|(a, s, _)| {
                    angular_distance(*a, center) < SIDELOBE_DEG
                        && peak_val < SIDELOBE_RATIO * *s
                }) {
                    continue;
                }
                // Refine angle: circular weighted mean over the peak and its
                // immediate neighbours only. A wider window drags the estimate
                // toward the centroid of a large region and was a major source
                // of angular smear.
                let mut x = 0.0f32;
                let mut y = 0.0f32;
                let mut region = 0.0f32;
                for off in -1i32..=1 {
                    let j = (idx as i32 + off).rem_euclid(NUM_BUCKETS as i32) as usize;
                    let a = (j as f32 * BUCKET_DEG + BUCKET_DEG / 2.0).to_radians();
                    x += smoothed[j] * a.sin();
                    y += smoothed[j] * a.cos();
                    region += smoothed[j];
                }
                let angle = x.atan2(y).to_degrees();
                // Sharper lobes -> higher confidence; stereo is capped
                // because front/back is unknowable from two channels.
                // Divisor tracks the refinement window width (3 buckets), so
                // confidence stays calibrated if that window changes.
                let sharpness = peak_val / (region / 3.0 + 1e-6);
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
                // Self filter: your own gunshots/footsteps render dead ahead at
                // near-max loudness. Narrower and gentler than before so a
                // genuine frontal contact isn't erased along with them.
                if self_filter > 0.0 && strength > 0.75 && angular_distance(angle, 0.0) < 25.0 {
                    strength *= 1.0 - self_filter * 0.8;
                }
                let best = state
                    .tracks
                    .iter()
                    .enumerate()
                    .filter(|(i, t)| !matched[*i] && angular_distance(t.angle_deg(), angle) < 35.0)
                    .min_by(|(_, a), (_, b)| {
                        angular_distance(a.angle_deg(), angle)
                            .total_cmp(&angular_distance(b.angle_deg(), angle))
                    })
                    .map(|(i, _)| i);
                let r = angle.to_radians();
                match best {
                    Some(i) => {
                        let t = &mut state.tracks[i];
                        t.dir_x += (r.sin() - t.dir_x) * 0.4;
                        t.dir_y += (r.cos() - t.dir_y) * 0.4;
                        // Piano-key envelope: attack instantly on a hit, then
                        // fade like a released key. Sustained green sources
                        // hold longer (scaled by faint boost).
                        if strength > t.strength {
                            // Re-onset: a sharp hit on an existing track
                            // (repeated drum beat, next footstep) counts as a
                            // fresh distinct sound again.
                            if strength > t.strength * 1.6 && strength > 0.1 {
                                t.fresh = true;
                                t.sharpness = 1.0;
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
                                sharpness: 1.0,
                                proximity: 0.5,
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

            // Sample the distance probes along each track's bearing, then emit.
            for t in state.tracks.iter_mut() {
                let b = bucket_of(t.angle_deg());
                let near = probe_at(&near_hist, b);
                let far = probe_at(&far_hist, b);
                if near + far > 1e-12 {
                    // Weight toward HF presence: full-band content reads near,
                    // LF-only reads far.
                    let raw = (near / (near + far)).clamp(0.0, 1.0);
                    t.proximity += (raw - t.proximity) * 0.25;
                }
                t.sharpness *= 0.94;

                // Green channel: sustained, faint, directional sound —
                // ambience-adjacent signals distinct from the transient taps
                // (band colors). Faint boost widens its net.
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
                    proximity: t.proximity,
                    transient: t.sharpness > 0.35,
                });
            }
        }

        // --- cross-band spill suppression ---
        // A single source's harmonics leak into neighboring bands AT THE SAME
        // ANGLE. A band only displays a source when it is genuinely distinct
        // there: if another band has a co-located source that is overwhelmingly
        // stronger, this one is treated as spill and dropped. Muted bands are
        // excluded as veto sources — muting a band must never hide sources in
        // the bands you can still see. Green (sustained ambient) pulses are
        // exempt; they are a separate semantic layer and render translucent.
        let band_index = |b: &str| match b {
            "low" => 0usize,
            "mid" => 1,
            _ => 2,
        };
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
                if band_muted[band_index(pulses[j].band)] {
                    continue;
                }
                let Some(aj) = pulses[j].angle else { continue };
                if angular_distance(ai, aj) < 20.0 && pulses[j].strength > 2.2 * pulses[i].strength {
                    keep[i] = false;
                    break;
                }
            }
        }
        let mut keep_iter = keep.iter();
        pulses.retain(|_| *keep_iter.next().unwrap_or(&true));
        // Muted bands emit nothing at all (the frontend no longer has to
        // filter, and `overall` below stays honest).
        pulses.retain(|p| !band_muted[band_index(p.band)]);

        // --- cross-band angle consensus ---
        // One physical sound reaches several bands, and each band estimates its
        // bearing independently, so a single gunshot used to paint a fan of
        // wedges tens of degrees wide — most of the apparent angular error was
        // this disagreement rather than the underlying estimate. Snap
        // co-located pulses onto their shared, energy-weighted bearing: each
        // band keeps its own colour (agreement between bands is useful
        // corroboration) but they stack on one bearing instead of spreading.
        {
            let n = pulses.len();
            let mut assigned = vec![false; n];
            for i in 0..n {
                if assigned[i] {
                    continue;
                }
                let Some(ai) = pulses[i].angle else { continue };
                let mut group = vec![i];
                for j in (i + 1)..n {
                    if assigned[j] {
                        continue;
                    }
                    if let Some(aj) = pulses[j].angle {
                        if angular_distance(ai, aj) < CONSENSUS_DEG {
                            group.push(j);
                        }
                    }
                }
                for &k in &group {
                    assigned[k] = true;
                }
                if group.len() < 2 {
                    continue;
                }
                let mut x = 0.0f32;
                let mut y = 0.0f32;
                for &k in &group {
                    // Weight by strength AND confidence: a band that localised
                    // this sound sharply should pull the consensus its way.
                    let w = pulses[k].strength.max(1e-6) * (0.3 + 0.7 * pulses[k].confidence);
                    let r = pulses[k].angle.unwrap_or(0.0).to_radians();
                    x += w * r.sin();
                    y += w * r.cos();
                }
                if x.abs() + y.abs() > 1e-9 {
                    let mean = x.atan2(y).to_degrees();
                    for &k in &group {
                        pulses[k].angle = Some(mean);
                    }
                }
            }
        }

        // Center-dot level reflects only what is actually on screen.
        let mut overall = 0.0f32;
        for p in &pulses {
            overall = overall.max(p.strength);
        }

        // Rear alert: a FAINT new source appeared behind you. Loud rear sounds
        // are excluded on purpose — the user can hear those; it's the quiet
        // ones that need the flash. Only meaningful with surround: stereo
        // cannot resolve front from back at all.
        let rear_alert = surround
            && pulses.iter().any(|p| {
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
                    let _ = std::fs::create_dir_all(&dir);
                    let stamp = SystemTime::now()
                        .duration_since(UNIX_EPOCH)
                        .map(|d| d.as_secs())
                        .unwrap_or(0);
                    let path = if log_part == 0 {
                        dir.join(format!("session-{stamp}.jsonl"))
                    } else {
                        dir.join(format!("session-{stamp}-{log_part}.jsonl"))
                    };
                    if let Ok(f) = File::create(&path) {
                        log_writer = Some(BufWriter::new(f));
                        log_lines = 0;
                    }
                }
            }
            if let Some(w) = log_writer.as_mut() {
                if !pulses.is_empty() {
                    let line = serde_json::json!({
                        "t": log_epoch.elapsed().as_millis() as u64,
                        "rate": sample_rate,
                        "ch": channels,
                        "in": input_db,
                        "center": center_smoothed,
                        "pulses": pulses,
                    });
                    let _ = writeln!(w, "{line}");
                    log_lines += 1;
                }
                log_frames += 1;
                if log_frames % 120 == 0 {
                    let _ = w.flush();
                }
                // Roll over instead of growing without bound.
                if log_lines >= MAX_LOG_LINES {
                    let _ = w.flush();
                    log_writer = None;
                    log_part += 1;
                }
            }
        } else if let Some(mut w) = log_writer.take() {
            let _ = w.flush();
            log_part = 0;
        }

        let _ = app.emit(
            "audio-frame",
            AudioFrame {
                pulses,
                overall,
                center: if comms_filter { center_smoothed } else { 0.0 },
                rear_alert,
                channels: channels as u16,
                surround,
                input_level,
                input_db,
                sample_rate,
                fft_size: fft_size as u32,
                band_levels,
            },
        );
    }
}
