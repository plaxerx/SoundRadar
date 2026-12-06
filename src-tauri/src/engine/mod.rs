//! Direction and sound-type analysis of a multichannel game mix.
//!
//! The engine is Tauri-free: the live audio thread and `examples/replay.rs`
//! feed it the same interleaved samples and get the same events back.
//!
//! Pipeline, every 10 ms hop:
//!
//! 1. **Per-channel spectrum.** Hann-windowed FFT (~21 ms) per channel, folded
//!    into 24 log-spaced bands (80 Hz–16 kHz).
//! 2. **Onset per band.** Level of the band summed over the directional
//!    channels against its own recent level (`attack`) and against a slow
//!    adaptive floor (`gate`). Sensitivity moves both thresholds; it never
//!    scales the signal, because the floor would absorb a gain within seconds.
//! 3. **Direction per band** from the *rise* in each channel (new energy only),
//!    so an ongoing sound elsewhere does not pull a new one toward it. With
//!    discrete 5.1/7.1 channels this inverts the game's own amplitude panning.
//! 4. **Clustering.** Onset bands that agree on direction form one sound;
//!    several sounds at once in different directions stay separate.
//! 5. **Classification.** A sound is shown at once with a provisional
//!    category, then re-classified once the analysis window (default 60 ms)
//!    has its spectrum and envelope. See `classify.rs`.
//! 6. **Tracking.** Hits close in angle and time refresh one light instead of
//!    stacking new ones (footstep sequences, automatic fire), then hold and
//!    fade.
//! 7. **Sustained layer.** Steady energy well above the floor (engines) is
//!    accumulated into 72 direction sectors and drawn as a soft glow.

pub mod classify;
pub mod layout;

use rustfft::num_complex::Complex;
use rustfft::{Fft, FftPlanner};
use serde::Serialize;
use std::sync::Arc;

use classify::{Classifier, Features};
use layout::{angle_diff, wrap_angle, Layout};

pub const NUM_BANDS: usize = 24;
pub const SECTORS: usize = 72;
const BAND_LO_HZ: f32 = 80.0;
const BAND_HI_HZ: f32 = 16_000.0;
const HOP_SECONDS: f32 = 0.010;
/// Start-up time spent learning the background before anything is reported.
const WARMUP_SECONDS: f32 = 0.3;
/// A band that just had an onset feeds no sustained glow for this long: what
/// follows a shot in that band is its echo, not an engine.
const ECHO_HOLD_SECONDS: f32 = 1.5;
/// A direction must stay sustained this long before it is drawn. Engines hum
/// for seconds; tails and short noises do not last.
const SUSTAINED_PERSIST_SECONDS: f32 = 0.6;
/// Raw per-sector level that counts as "still sustained" for persistence.
const SUSTAINED_ON: f32 = 0.02;
/// Onset bands within this angle of a cluster join it.
const CLUSTER_DEG: f32 = 30.0;
/// A new cluster this close to an event that started in the last few frames is
/// the same sound still arriving (the FFT window slides over a transient).
const MERGE_DEG: f32 = 35.0;
const MERGE_FRAMES: u64 = 3;
/// Hits this close in angle within `TRACK_SECONDS` refresh the same light.
const TRACK_DEG: f32 = 22.0;
const TRACK_SECONDS: f32 = 1.5;
const MAX_TRACKED: usize = 24;
/// A weak onset this soon after a louder sound from the same direction is
/// treated as that sound's tail (1 s).
const TAIL_FRAMES: u64 = 100;
/// Floor follows a rising level at this rate (dB per hop): ~1.5 dB/s.
const FLOOR_RISE_DB: f32 = 0.015;
const FLOOR_MIN_DB: f32 = -100.0;

#[derive(Clone, Debug)]
pub struct EngineParams {
    /// 0–1. Higher shows fainter sounds.
    pub sensitivity: f32,
    /// 0–1. How aggressively loud, centred/diffuse sounds (your own gun,
    /// your own footsteps) are hidden.
    pub hide_own: f32,
    pub hold_ms: f32,
    pub fade_ms: f32,
    /// Show only the N highest-priority sounds; 0 = all.
    pub max_sources: usize,
    pub sustained: bool,
    /// Length of the window used to classify a sound.
    pub classify_ms: f32,
}

impl Default for EngineParams {
    fn default() -> Self {
        EngineParams {
            sensitivity: 0.5,
            hide_own: 0.5,
            hold_ms: 450.0,
            fade_ms: 900.0,
            max_sources: 0,
            sustained: true,
            classify_ms: 60.0,
        }
    }
}

/// A sound after classification. Sent to the settings window's Sound log and
/// collected by the Learn tool.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SoundEvent {
    pub id: u64,
    /// Seconds of audio processed when the sound started.
    pub t: f64,
    pub angle: f32,
    pub intensity: f32,
    pub category: usize,
    pub signature: Option<String>,
    pub score: f32,
    pub own: bool,
    pub features: Features,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceView {
    pub id: u64,
    pub angle: f32,
    /// 0–1 display strength after hold/fade.
    pub strength: f32,
    pub category: usize,
    /// 0–1, widens the glow.
    pub spread: f32,
    /// Hits in this track (a footstep sequence counts up).
    pub hits: u32,
}

#[derive(Clone, Debug)]
struct Source {
    id: u64,
    angle: f32,
    peak: f32,
    strength: f32,
    category: usize,
    spread: f32,
    last_hit: u64,
    hits: u32,
    own: bool,
    /// Level of the most recent hit, dBFS.
    level_db: f32,
}

#[derive(Clone, Debug)]
struct Pending {
    id: u64,
    source_id: Option<u64>,
    start: u64,
    sx: f32,
    sy: f32,
    sw: f32,
    diffuse: f32,
    attack_db: f32,
    bands: usize,
    intensity: f32,
    acc: [f32; NUM_BANDS],
    acc_floor: [f32; NUM_BANDS],
    levels: Vec<f32>,
}

impl Pending {
    fn angle(&self) -> f32 {
        self.sx.atan2(self.sy).to_degrees()
    }
}

struct Cluster {
    sx: f32,
    sy: f32,
    sw: f32,
    diffuse: f32,
    o_sum: f32,
    o_max: f32,
    bands: Vec<usize>,
}

impl Cluster {
    fn angle(&self) -> f32 {
        self.sx.atan2(self.sy).to_degrees()
    }
}

pub struct Engine {
    sample_rate: u32,
    layout: Layout,
    n: usize,
    hop: usize,
    fft: Arc<dyn Fft<f32>>,
    window: Vec<f32>,
    fft_buf: Vec<Complex<f32>>,
    scratch: Vec<Complex<f32>>,
    /// Per-channel analysis windows (newest `n` samples).
    win: Vec<Vec<f32>>,
    input: Vec<f32>,
    band_bins: Vec<(usize, usize)>,
    band_fc: Vec<f32>,
    energy_scale: f32,
    e: Vec<[f32; NUM_BANDS]>,
    eref: Vec<[f32; NUM_BANDS]>,
    floor_db: [f32; NUM_BANDS],
    channel_db: Vec<f32>,
    /// Hops at start-up that only learn the floor and emit nothing.
    warmup_hops: u64,
    frame: u64,
    next_id: u64,
    pending: Vec<Pending>,
    sources: Vec<Source>,
    sustained: Vec<f32>,
    sustained_target: Vec<f32>,
    /// Hops each sector has stayed above `SUSTAINED_ON`.
    sustained_run: Vec<u32>,
    /// Frame of each band's last onset (0 = none yet).
    band_last_onset: [u64; NUM_BANDS],
}

fn db(x: f32) -> f32 {
    10.0 * (x.max(1e-12)).log10()
}

fn undb(x: f32) -> f32 {
    10f32.powf(x / 10.0)
}

fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

impl Engine {
    pub fn new(sample_rate: u32, channels: usize) -> Engine {
        let layout = Layout::for_channels(channels.max(1));
        let hop = ((sample_rate as f32 * HOP_SECONDS).round() as usize).max(64);
        // ~21 ms window: 1024 at 48 kHz, 2048 at 96 kHz.
        let n = (sample_rate as f32 * 0.021).round().max(256.0) as usize;
        let n = n.next_power_of_two();
        let fft = FftPlanner::new().plan_fft_forward(n);
        let scratch = vec![Complex::new(0.0, 0.0); fft.get_inplace_scratch_len()];
        let window: Vec<f32> = (0..n)
            .map(|i| {
                0.5 - 0.5 * (2.0 * std::f32::consts::PI * i as f32 / n as f32).cos()
            })
            .collect();
        let bin_hz = sample_rate as f32 / n as f32;
        let hi = BAND_HI_HZ.min(sample_rate as f32 * 0.45);
        let mut band_bins = Vec::with_capacity(NUM_BANDS);
        let mut band_fc = Vec::with_capacity(NUM_BANDS);
        let ratio = (hi / BAND_LO_HZ).powf(1.0 / NUM_BANDS as f32);
        let mut prev_hi_bin = 0usize;
        for b in 0..NUM_BANDS {
            let f_lo = BAND_LO_HZ * ratio.powi(b as i32);
            let f_hi = f_lo * ratio;
            let lo_bin = ((f_lo / bin_hz).round() as usize).max(prev_hi_bin).max(1);
            let hi_bin = ((f_hi / bin_hz).round() as usize).max(lo_bin + 1).min(n / 2);
            prev_hi_bin = hi_bin;
            band_bins.push((lo_bin, hi_bin));
            band_fc.push((f_lo * f_hi).sqrt());
        }
        let ch = layout.channels();
        Engine {
            sample_rate,
            n,
            hop,
            fft,
            window,
            fft_buf: vec![Complex::new(0.0, 0.0); n],
            scratch,
            win: vec![vec![0.0; n]; ch],
            input: Vec::new(),
            band_bins,
            band_fc,
            // A full-scale sine reads ~0 dB: Hann one-sided energy is 3n²/32.
            energy_scale: 32.0 / (3.0 * (n as f32) * (n as f32)),
            e: vec![[0.0; NUM_BANDS]; ch],
            eref: vec![[0.0; NUM_BANDS]; ch],
            floor_db: [FLOOR_MIN_DB; NUM_BANDS],
            channel_db: vec![-120.0; ch],
            warmup_hops: (WARMUP_SECONDS / HOP_SECONDS).round() as u64,
            frame: 0,
            next_id: 1,
            pending: Vec::new(),
            sources: Vec::new(),
            sustained: vec![0.0; SECTORS],
            sustained_target: vec![0.0; SECTORS],
            sustained_run: vec![0; SECTORS],
            band_last_onset: [0; NUM_BANDS],
            layout,
        }
    }

    pub fn layout(&self) -> &Layout {
        &self.layout
    }

    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    pub fn channels(&self) -> usize {
        self.layout.channels()
    }

    /// Seconds of audio processed.
    pub fn time(&self) -> f64 {
        self.frame as f64 * self.hop as f64 / self.sample_rate as f64
    }

    pub fn hop_frames(&self) -> usize {
        self.hop
    }

    pub fn channel_db(&self) -> &[f32] {
        &self.channel_db
    }

    /// Feed interleaved samples; returns sounds classified during this call.
    pub fn process(
        &mut self,
        samples: &[f32],
        params: &EngineParams,
        classifier: &Classifier,
    ) -> Vec<SoundEvent> {
        let ch = self.layout.channels();
        self.input.extend_from_slice(samples);
        let step = self.hop * ch;
        let mut out = Vec::new();
        let mut consumed = 0;
        while self.input.len() - consumed >= step {
            for c in 0..ch {
                let w = &mut self.win[c];
                w.copy_within(self.hop.., 0);
                let base = self.n - self.hop;
                for i in 0..self.hop {
                    let s = self.input[consumed + i * ch + c];
                    w[base + i] = if s.is_finite() { s } else { 0.0 };
                }
            }
            consumed += step;
            self.analyze(params, classifier, &mut out);
        }
        self.input.drain(..consumed);
        out
    }

    fn band_energies(&mut self, c: usize) -> [f32; NUM_BANDS] {
        for (i, (dst, src)) in self.fft_buf.iter_mut().zip(self.win[c].iter()).enumerate() {
            *dst = Complex::new(src * self.window[i], 0.0);
        }
        self.fft
            .process_with_scratch(&mut self.fft_buf, &mut self.scratch);
        let mut out = [0.0f32; NUM_BANDS];
        for (b, &(lo, hi)) in self.band_bins.iter().enumerate() {
            let mut s = 0.0;
            for k in lo..hi {
                s += self.fft_buf[k].norm_sqr();
            }
            out[b] = s * self.energy_scale;
        }
        out
    }

    fn analyze(&mut self, params: &EngineParams, classifier: &Classifier, out: &mut Vec<SoundEvent>) {
        let ch = self.layout.channels();
        self.frame += 1;

        // Meters: newest hop, peak-hold with ~100 dB/s fall.
        for c in 0..ch {
            let w = &self.win[c];
            let ms: f32 =
                w[self.n - self.hop..].iter().map(|s| s * s).sum::<f32>() / self.hop as f32;
            let level = db(ms * 2.0);
            self.channel_db[c] = level.max(self.channel_db[c] - 1.0).max(-120.0);
        }

        for c in 0..ch {
            self.e[c] = self.band_energies(c);
        }
        let dirs = self.layout.directional.clone();
        let mut total = [0.0f32; NUM_BANDS];
        let mut total_ref = [0.0f32; NUM_BANDS];
        for &c in &dirs {
            for b in 0..NUM_BANDS {
                total[b] += self.e[c][b];
                total_ref[b] += self.eref[c][b];
            }
        }
        let total_db: Vec<f32> = total.iter().map(|&x| db(x)).collect();

        if self.frame <= self.warmup_hops {
            // Warm-up: only learn. The analysis window starts out empty, so
            // the first frames read lower than whatever is already playing;
            // priming the floor from them made ongoing game ambience look like
            // a burst of new sounds after every (re)start. The reference
            // follows the input and the floor takes the loudest level seen.
            self.eref = self.e.clone();
            for b in 0..NUM_BANDS {
                self.floor_db[b] = self.floor_db[b].max(total_db[b]);
            }
            return;
        }

        let sens = params.sensitivity.clamp(0.0, 1.0);
        let gate_db = 4.0 + (1.0 - sens) * 14.0;
        let attack_thr = 4.0 + (1.0 - sens) * 6.0;

        // --- onset bands and their directions ---
        let mut onset = [0.0f32; NUM_BANDS];
        let mut cands: Vec<(usize, f32, f32, f32)> = Vec::new(); // band, angle, diffuse, weight
        let mut amps = vec![0.0f32; ch];
        for b in 0..NUM_BANDS {
            let o = total_db[b] - db(total_ref[b]);
            onset[b] = o;
            if o < attack_thr || total_db[b] - self.floor_db[b] < gate_db {
                continue;
            }
            self.band_last_onset[b] = self.frame;
            for c in 0..ch {
                amps[c] = (self.e[c][b] - self.eref[c][b]).max(0.0).sqrt();
            }
            for (angle, diffuse, share) in self.layout.directions(&amps) {
                if share >= 0.15 {
                    cands.push((b, angle, diffuse, o * share.sqrt()));
                }
            }
        }
        cands.sort_by(|a, b| b.3.total_cmp(&a.3));

        let mut clusters: Vec<Cluster> = Vec::new();
        for &(b, angle, diffuse, o) in &cands {
            let r = angle.to_radians();
            let w = o;
            if let Some(cl) = clusters
                .iter_mut()
                .find(|cl| angle_diff(cl.angle(), angle).abs() < CLUSTER_DEG)
            {
                cl.sx += w * r.sin();
                cl.sy += w * r.cos();
                cl.sw += w;
                cl.diffuse += w * diffuse;
                cl.o_sum += o;
                cl.o_max = cl.o_max.max(o);
                cl.bands.push(b);
            } else if clusters.len() < 4 {
                clusters.push(Cluster {
                    sx: w * r.sin(),
                    sy: w * r.cos(),
                    sw: w,
                    diffuse: w * diffuse,
                    o_sum: o,
                    o_max: o,
                    bands: vec![b],
                });
            }
        }

        let floor_lin: Vec<f32> = self.floor_db.iter().map(|&f| undb(f)).collect();
        for cl in clusters {
            if cl.bands.len() < 2 && cl.o_max < 12.0 {
                continue;
            }
            let angle = cl.angle();
            let diffuse = cl.diffuse / cl.sw.max(1e-6);
            let attack = cl.o_sum / cl.bands.len() as f32;
            let e_sum: f32 = cl.bands.iter().map(|&b| total[b]).sum();
            let f_sum: f32 = cl.bands.iter().map(|&b| floor_lin[b]).sum();
            let rel = db(e_sum) - db(f_sum);
            let level = db(e_sum);
            let intensity = (0.5 * ((rel - gate_db * 0.5) / 30.0).clamp(0.0, 1.0)
                + 0.5 * ((level + 60.0) / 50.0).clamp(0.0, 1.0))
            .clamp(0.08, 1.0);

            let frame = self.frame;
            // The decaying tail of a loud sound flickers in a few bands and
            // would re-trigger as new sounds. A weak onset in only a few bands
            // shortly after a louder sound from the same direction is treated
            // as its tail.
            let tail = attack < 14.0
                && cl.bands.len() <= 4
                && self.sources.iter().any(|s| {
                    frame - s.last_hit <= TAIL_FRAMES
                        && angle_diff(s.angle, angle).abs() < TRACK_DEG
                        && level < s.level_db
                });
            if tail {
                continue;
            }
            if let Some(p) = self.pending.iter_mut().find(|p| {
                frame - p.start <= MERGE_FRAMES && angle_diff(p.angle(), angle).abs() < MERGE_DEG
            }) {
                let r = angle.to_radians();
                p.sx += cl.sw * r.sin();
                p.sy += cl.sw * r.cos();
                p.sw += cl.sw;
                p.attack_db = p.attack_db.max(attack);
                p.bands = p.bands.max(cl.bands.len());
                p.diffuse = p.diffuse.min(diffuse);
                if intensity > p.intensity {
                    p.intensity = intensity;
                    if let Some(sid) = p.source_id {
                        if let Some(s) = self.sources.iter_mut().find(|s| s.id == sid) {
                            s.peak = s.peak.max(intensity);
                            s.strength = s.strength.max(intensity);
                            s.level_db = s.level_db.max(level);
                        }
                    }
                }
                continue;
            }

            let id = self.next_id;
            self.next_id += 1;
            let r = angle.to_radians();
            let mut pending = Pending {
                id,
                source_id: None,
                start: frame,
                sx: cl.sw * r.sin(),
                sy: cl.sw * r.cos(),
                sw: cl.sw,
                diffuse,
                attack_db: attack,
                bands: cl.bands.len(),
                intensity,
                acc: [0.0; NUM_BANDS],
                acc_floor: [0.0; NUM_BANDS],
                levels: Vec::new(),
            };
            // Provisional category from this first frame, so the light appears
            // now instead of after the classification window.
            let mut first = pending.clone();
            self.accumulate(&mut first, &floor_lin);
            let mut f = self.features(&first, true);
            f.level_dbfs = f.level_dbfs.max(level);
            let cls = classifier.classify(&f);
            let own = is_own(params, &f, angle);
            pending.source_id = Some(self.trigger(
                angle,
                intensity,
                level,
                cls.category,
                diffuse,
                own,
            ));
            self.pending.push(pending);
        }

        // --- accumulate and finalize pending sounds ---
        let k = ((params.classify_ms / (HOP_SECONDS * 1000.0)).round() as usize).clamp(2, 30);
        let mut i = 0;
        while i < self.pending.len() {
            let mut p = self.pending[i].clone();
            self.accumulate(&mut p, &floor_lin);
            if p.levels.len() >= k {
                self.pending.swap_remove(i);
                let f = self.features(&p, false);
                let cls = classifier.classify(&f);
                let angle = wrap_angle(p.angle());
                let own = is_own(params, &f, angle);
                if let Some(sid) = p.source_id {
                    if let Some(s) = self.sources.iter_mut().find(|s| s.id == sid) {
                        s.category = cls.category;
                        s.own = own;
                        s.level_db = s.level_db.max(f.level_dbfs);
                    }
                }
                out.push(SoundEvent {
                    id: p.id,
                    t: p.start as f64 * self.hop as f64 / self.sample_rate as f64,
                    angle,
                    intensity: p.intensity,
                    category: cls.category,
                    signature: cls.signature,
                    score: cls.score,
                    own,
                    features: f,
                });
            } else {
                self.pending[i] = p;
                i += 1;
            }
        }

        // --- sustained layer ---
        for v in self.sustained_target.iter_mut() {
            *v = 0.0;
        }
        if params.sustained {
            let echo_hold = (ECHO_HOLD_SECONDS / HOP_SECONDS) as u64;
            for b in 0..NUM_BANDS {
                if onset[b] >= attack_thr {
                    continue;
                }
                let last = self.band_last_onset[b];
                if last > 0 && self.frame - last < echo_hold {
                    continue;
                }
                let x = total_db[b] - self.floor_db[b] - 6.0 - (1.0 - sens) * 6.0;
                if x <= 0.0 {
                    continue;
                }
                for c in 0..ch {
                    amps[c] = self.e[c][b].sqrt();
                }
                let Some((angle, diffuse)) = self.layout.direction(&amps) else {
                    continue;
                };
                if diffuse > 0.7 {
                    continue;
                }
                let w = (x / 24.0).min(1.0) * (1.0 - diffuse) * (3.0 / NUM_BANDS as f32);
                let pos = (wrap_angle(angle) + 360.0) % 360.0 / (360.0 / SECTORS as f32);
                for d in -4i32..=4 {
                    let s = ((pos.round() as i32 + d).rem_euclid(SECTORS as i32)) as usize;
                    let dist = (pos - (pos.round() + d as f32)).abs();
                    self.sustained_target[s] += w * (-0.5 * (dist / 1.6).powi(2)).exp();
                }
            }
        }
        let persist = (SUSTAINED_PERSIST_SECONDS / HOP_SECONDS) as u32;
        for s in 0..SECTORS {
            let raw = self.sustained_target[s].min(1.0);
            self.sustained_run[s] = if raw >= SUSTAINED_ON { self.sustained_run[s] + 1 } else { 0 };
            let t = if self.sustained_run[s] >= persist { raw } else { 0.0 };
            let cur = self.sustained[s];
            let a = if t > cur { 0.08 } else { 0.03 };
            self.sustained[s] = cur + a * (t - cur);
        }

        // --- references, floor, tracker ---
        for c in 0..ch {
            for b in 0..NUM_BANDS {
                self.eref[c][b] = 0.65 * self.eref[c][b] + 0.35 * self.e[c][b];
            }
        }
        for b in 0..NUM_BANDS {
            let t = total_db[b].max(FLOOR_MIN_DB);
            let f = self.floor_db[b];
            self.floor_db[b] = if t < f {
                f + 0.3 * (t - f)
            } else {
                (f + FLOOR_RISE_DB).min(t)
            };
        }
        self.update_sources(params, classifier);
    }

    /// Add this hop's share of energy from the event's direction.
    fn accumulate(&self, p: &mut Pending, floor_lin: &[f32]) {
        let angle = p.angle();
        let dirs = &self.layout.directional;
        let weights: Vec<f32> = (0..self.layout.channels())
            .map(|c| self.layout.channel_weight(c, angle))
            .collect();
        let wsum: f32 = dirs.iter().map(|&c| weights[c]).sum::<f32>().max(1e-6);
        let share = wsum / dirs.len().max(1) as f32;
        let mut frame_total = 0.0;
        for b in 0..NUM_BANDS {
            let mut e = 0.0;
            for &c in dirs {
                e += self.e[c][b] * weights[c];
            }
            p.acc[b] += e;
            p.acc_floor[b] += floor_lin[b] * share;
            frame_total += e;
        }
        p.levels.push(db(frame_total));
    }

    fn features(&self, p: &Pending, partial: bool) -> Features {
        let mut clean = [0.0f32; NUM_BANDS];
        for b in 0..NUM_BANDS {
            clean[b] = (p.acc[b] - p.acc_floor[b]).max(p.acc[b] * 0.05).max(1e-14);
        }
        let sum: f32 = clean.iter().sum();
        let (mut lf, mut hf, mut cent) = (0.0, 0.0, 0.0);
        let mut log_sum = 0.0;
        for b in 0..NUM_BANDS {
            let fc = self.band_fc[b];
            if fc < 250.0 {
                lf += clean[b];
            }
            if fc > 4000.0 {
                hf += clean[b];
            }
            cent += clean[b] * fc;
            log_sum += clean[b].ln();
        }
        let mean = sum / NUM_BANDS as f32;
        let geo = (log_sum / NUM_BANDS as f32).exp();
        let shape_db: Vec<f32> = clean.iter().map(|&x| db(x)).collect();
        let shape_mean = shape_db.iter().sum::<f32>() / NUM_BANDS as f32;
        let peak = p.levels.iter().cloned().fold(f32::NEG_INFINITY, f32::max);
        let last = *p.levels.last().unwrap_or(&peak);
        Features {
            level_dbfs: peak,
            attack_db: p.attack_db,
            lf_ratio: lf / sum.max(1e-14),
            hf_ratio: hf / sum.max(1e-14),
            centroid_hz: cent / sum.max(1e-14),
            flatness: (geo / mean.max(1e-14)).clamp(0.0, 1.0),
            decay_db: (peak - last).max(0.0),
            diffuse: p.diffuse,
            bands: p.bands as f32,
            shape: shape_db.iter().map(|x| x - shape_mean).collect(),
            partial,
        }
    }

    fn trigger(
        &mut self,
        angle: f32,
        intensity: f32,
        level_db: f32,
        category: usize,
        diffuse: f32,
        own: bool,
    ) -> u64 {
        let frame = self.frame;
        let track_frames = (TRACK_SECONDS / HOP_SECONDS) as u64;
        let angle = wrap_angle(angle);
        if let Some(s) = self.sources.iter_mut().find(|s| {
            frame - s.last_hit <= track_frames && angle_diff(s.angle, angle).abs() < TRACK_DEG
        }) {
            s.angle = wrap_angle(s.angle + angle_diff(s.angle, angle) * 0.6);
            s.peak = intensity.max(s.strength * 0.8);
            s.strength = s.strength.max(intensity);
            s.category = category;
            s.spread = diffuse;
            s.last_hit = frame;
            s.hits += 1;
            s.own = own;
            s.level_db = level_db;
            return s.id;
        }
        let id = self.next_id;
        self.next_id += 1;
        self.sources.push(Source {
            id,
            angle,
            peak: intensity,
            strength: intensity,
            category,
            spread: diffuse,
            last_hit: frame,
            hits: 1,
            own,
            level_db,
        });
        if self.sources.len() > MAX_TRACKED {
            if let Some((i, _)) = self
                .sources
                .iter()
                .enumerate()
                .min_by(|a, b| a.1.strength.total_cmp(&b.1.strength))
            {
                self.sources.swap_remove(i);
            }
        }
        id
    }

    fn update_sources(&mut self, params: &EngineParams, classifier: &Classifier) {
        let frame = self.frame;
        let hop_ms = HOP_SECONDS * 1000.0;
        self.sources.retain_mut(|s| {
            let scale = classifier.hold_scale.get(s.category).copied().unwrap_or(1.0);
            let hold = params.hold_ms.max(0.0) * scale;
            let fade = params.fade_ms.max(10.0) * scale;
            let age = (frame - s.last_hit) as f32 * hop_ms;
            if age <= hold {
                s.strength = s.peak * (1.0 - 0.2 * age / hold.max(1.0));
                true
            } else if age <= hold + fade {
                let t = (age - hold) / fade;
                s.strength = s.peak * 0.8 * (1.0 - t).powf(1.6);
                true
            } else {
                false
            }
        });
    }

    /// Lights to draw now, highest priority first.
    pub fn sources(&self, params: &EngineParams, classifier: &Classifier) -> Vec<SourceView> {
        let mut v: Vec<&Source> = self
            .sources
            .iter()
            .filter(|s| classifier.enabled.get(s.category).copied().unwrap_or(true))
            .filter(|s| !(s.own && params.hide_own > 0.0))
            .filter(|s| s.strength > 0.005)
            .collect();
        v.sort_by(|a, b| {
            let pa = classifier.priority.get(a.category).copied().unwrap_or(0);
            let pb = classifier.priority.get(b.category).copied().unwrap_or(0);
            pb.cmp(&pa).then(b.strength.total_cmp(&a.strength))
        });
        if params.max_sources > 0 {
            v.truncate(params.max_sources);
        }
        v.into_iter()
            .map(|s| SourceView {
                id: s.id,
                angle: s.angle,
                strength: s.strength,
                category: s.category,
                spread: s.spread,
                hits: s.hits,
            })
            .collect()
    }

    /// Sustained-sound intensity per 5° sector, starting straight ahead and
    /// going clockwise. Empty when nothing is above the display threshold.
    pub fn sustained(&self) -> Vec<f32> {
        if self.sustained.iter().all(|&v| v < 0.01) {
            return Vec::new();
        }
        self.sustained.iter().map(|v| (v * 1000.0).round() / 1000.0).collect()
    }
}

/// Your own gun and footsteps are loud and either centred or spread over every
/// speaker. Enemy sounds are panned.
fn is_own(params: &EngineParams, f: &Features, angle: f32) -> bool {
    if params.hide_own <= 0.0 {
        return false;
    }
    let central = f.diffuse > 0.55 || angle.abs() < 12.0;
    if !central {
        return false;
    }
    // hide_own 0.5 → loudness above ~-14 dBFS; 1.0 → above ~-26 dBFS.
    let threshold = -2.0 - 24.0 * params.hide_own.clamp(0.0, 1.0);
    smoothstep(threshold - 4.0, threshold + 4.0, f.level_dbfs) > 0.5
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Noise burst panned by VBAP between two speakers of a 7.1 layout.
    /// VBAP gains for a 7.1 layout: the adjacent speaker pair around `angle`.
    fn pan_gains_71(angle: f32) -> Vec<f32> {
        let l = Layout::for_channels(8);
        let dirs = &l.directional;
        let mut gains = vec![0.0f32; 8];
        for i in 0..dirs.len() {
            let a = dirs[i];
            let b = dirs[(i + 1) % dirs.len()];
            let ta = l.speakers[a].angle.unwrap();
            let tb = l.speakers[b].angle.unwrap();
            let span = angle_diff(ta, tb);
            let off = angle_diff(ta, angle);
            if (span > 0.0 && off >= 0.0 && off <= span) || (span < 0.0 && off <= 0.0 && off >= span) {
                let t1 = ta.to_radians();
                let t2 = tb.to_radians();
                let t = angle.to_radians();
                let det = t1.sin() * t2.cos() - t2.sin() * t1.cos();
                let g1 = (t.sin() * t2.cos() - t2.sin() * t.cos()) / det;
                let g2 = (t1.sin() * t.cos() - t.sin() * t1.cos()) / det;
                let norm = (g1 * g1 + g2 * g2).sqrt();
                gains[a] = g1 / norm;
                gains[b] = g2 / norm;
                break;
            }
        }
        gains
    }

    fn burst_71(sr: u32, angle: f32, start: f32, dur: f32, total: f32, amp: f32) -> Vec<f32> {
        let frames = (sr as f32 * total) as usize;
        let mut out = vec![0.0f32; frames * 8];
        let gains = pan_gains_71(angle);
        let mut seed = 12345u32;
        let s0 = (start * sr as f32) as usize;
        let s1 = ((start + dur) * sr as f32) as usize;
        for i in s0..s1.min(frames) {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            let n = (seed >> 9) as f32 / (1u32 << 23) as f32 * 2.0 - 1.0;
            let env = (-((i - s0) as f32) / (sr as f32 * 0.03)).exp();
            for c in 0..8 {
                out[i * 8 + c] = n * env * amp * gains[c];
            }
        }
        out
    }

    #[test]
    fn panned_bursts_are_located() {
        let sr = 48_000;
        let classifier = Classifier::empty();
        let params = EngineParams::default();
        for target in [0.0f32, 45.0, 90.0, 135.0, 180.0, -60.0, -120.0] {
            let mut eng = Engine::new(sr, 8);
            let mut audio = burst_71(sr, target, 0.5, 0.08, 1.2, 0.3);
            // faint background noise so the floor is realistic
            let mut seed = 99u32;
            for s in audio.iter_mut() {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                *s += ((seed >> 9) as f32 / (1u32 << 23) as f32 * 2.0 - 1.0) * 0.0005;
            }
            let events = eng.process(&audio, &params, &classifier);
            assert!(!events.is_empty(), "no event for {target}");
            let best = events
                .iter()
                .max_by(|a, b| a.intensity.total_cmp(&b.intensity))
                .unwrap();
            assert!(
                angle_diff(best.angle, target).abs() < 6.0,
                "target {target} got {}",
                best.angle
            );
            assert!(events.len() <= 2, "{} events for one burst", events.len());
        }
    }

    #[test]
    fn simultaneous_sounds_stay_separate() {
        let sr = 48_000;
        let mut a = burst_71(sr, -90.0, 0.5, 0.08, 1.2, 0.3);
        let b = burst_71(sr, 150.0, 0.5, 0.08, 1.2, 0.3);
        for (x, y) in a.iter_mut().zip(b.iter()) {
            *x += y;
        }
        let mut eng = Engine::new(sr, 8);
        let events = eng.process(&a, &EngineParams::default(), &Classifier::empty());
        let near = |t: f32| events.iter().any(|e| angle_diff(e.angle, t).abs() < 10.0);
        assert!(near(-90.0) && near(150.0), "{:?}", events.iter().map(|e| e.angle).collect::<Vec<_>>());
    }

    #[test]
    fn silence_produces_nothing() {
        let mut eng = Engine::new(48_000, 8);
        let audio = vec![0.0f32; 48_000 * 8];
        let events = eng.process(&audio, &EngineParams::default(), &Classifier::empty());
        assert!(events.is_empty());
    }

    /// Game ambience already playing when the analyzer (re)starts must not
    /// read as sounds. Regression: the floor was primed from the stream's
    /// first (silent) frame, so the ambience arriving a moment later logged
    /// as loud sounds in every direction after each restart (t ≈ 0.12 s).
    #[test]
    fn ambience_at_start_produces_nothing() {
        let sr = 48_000u32;
        let mut seed = 0x1234_5678u32;
        let mut noise = || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 8) as f32 / (1u32 << 24) as f32 * 2.0 - 1.0
        };
        // A freshly opened loopback stream delivers silence first, then the
        // game's ongoing audio: 0.12 s of zeros, then 2 s of steady
        // broadband noise on every channel, about -26 dBFS.
        let lead = (sr as f32 * 0.12) as usize * 8;
        let audio: Vec<f32> = (0..sr as usize * 2 * 8)
            .map(|i| if i < lead { 0.0 } else { 0.05 * noise() })
            .collect();
        for _ in 0..3 {
            let mut eng = Engine::new(sr, 8);
            let events = eng.process(&audio, &EngineParams::default(), &Classifier::empty());
            assert!(
                events.is_empty(),
                "{} events from steady ambience: {:?}",
                events.len(),
                events.iter().map(|e| (e.t, e.angle)).collect::<Vec<_>>()
            );
        }
    }

    fn max_sustained_after(eng: &mut Engine, audio: &[f32], from_s: f32) -> f32 {
        let params = EngineParams::default();
        let cls = Classifier::empty();
        let block = 480 * 8;
        let mut m = 0.0f32;
        for (i, chunk) in audio.chunks(block).enumerate() {
            eng.process(chunk, &params, &cls);
            if i as f32 * 0.01 >= from_s {
                m = m.max(eng.sustained().into_iter().fold(0.0, f32::max));
            }
        }
        m
    }

    /// A steady engine-like hum from the right must still light the
    /// sustained layer, once it has lasted.
    #[test]
    fn steady_hum_lights_sustained() {
        let sr = 48_000usize;
        let gains = pan_gains_71(90.0);
        let mut audio = vec![0.0f32; sr * 4 * 8];
        for i in sr / 2..sr * 4 {
            let t = i as f32 / sr as f32;
            let x: f32 = [110.0f32, 220.0, 330.0, 440.0, 880.0, 1760.0]
                .iter()
                .map(|f| (2.0 * std::f32::consts::PI * f * t).sin())
                .sum::<f32>()
                * 0.03;
            for c in 0..8 {
                audio[i * 8 + c] = x * gains[c];
            }
        }
        let mut eng = Engine::new(sr as u32, 8);
        let m = max_sustained_after(&mut eng, &audio, 2.0);
        assert!(m > 0.05, "hum gave sustained {m}");
    }

    /// The echo tail after a shot must not light the sustained layer.
    #[test]
    fn shot_echo_does_not_light_sustained() {
        let sr = 48_000usize;
        let gains = pan_gains_71(-40.0);
        let mut seed = 0x9e37_79b9u32;
        let mut noise = || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 8) as f32 / (1u32 << 24) as f32 * 2.0 - 1.0
        };
        let mut audio = vec![0.0f32; sr * 4 * 8];
        // Three shots, each a sharp burst with a 1.2 s exponential tail
        // (outdoor echo), the tail starting 12 dB under the shot.
        for shot in [0.8f32, 1.6, 2.4] {
            let start = (shot * sr as f32) as usize;
            for k in 0..(sr * 12 / 10) {
                let i = start + k;
                if i >= sr * 4 {
                    break;
                }
                let t = k as f32 / sr as f32;
                let env = if t < 0.03 { 0.6 } else { 0.15 * (-t / 0.35).exp() };
                let x = env * noise();
                for c in 0..8 {
                    audio[i * 8 + c] += x * gains[c];
                }
            }
        }
        let mut eng = Engine::new(sr as u32, 8);
        let m = max_sustained_after(&mut eng, &audio, 0.5);
        assert!(m < 0.016, "echo gave sustained {m}");
    }
}
