//! Passthrough: plays the monitored (virtual 7.1) device's audio on the real
//! headset or speakers, downmixed to their channel count.
//!
//! The two devices run on independent clocks, so the reader resamples by a
//! ratio that a slow controller nudges to hold the buffer near its target.
//! Without that the buffer would slowly drain (dropouts) or grow (latency).

use cpal::traits::{DeviceTrait, StreamTrait};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::sync::Mutex;

use super::{find_output_device, lock, PassStatus, Shared};

pub struct PassRing {
    buf: VecDeque<f32>,
    channels: usize,
    sample_rate: u32,
    max_samples: usize,
    pub underruns: u64,
}

impl PassRing {
    pub fn new(channels: usize, sample_rate: u32) -> PassRing {
        PassRing {
            buf: VecDeque::with_capacity(channels * sample_rate as usize / 2),
            channels,
            sample_rate,
            // 500 ms hard cap.
            max_samples: channels * sample_rate as usize / 2,
            underruns: 0,
        }
    }

    pub fn push(&mut self, data: &[f32]) {
        self.buf.extend(data.iter().copied());
        let len = self.buf.len();
        if len > self.max_samples {
            let excess = (len - self.max_samples) / self.channels * self.channels;
            self.buf.drain(..excess);
        }
    }
}

pub struct Passthrough {
    _stream: cpal::Stream,
    failed: Arc<AtomicBool>,
    status: PassStatus,
}

impl Passthrough {
    pub fn start(
        device_name: &str,
        ring: Arc<Mutex<PassRing>>,
        shared: &Arc<Shared>,
        buffer_ms: u32,
    ) -> Result<Passthrough, String> {
        let device = find_output_device(Some(device_name))
            .ok_or_else(|| format!("Passthrough device not found: {device_name}"))?;
        let cfg = device.default_output_config().map_err(|e| e.to_string())?;
        if cfg.sample_format() != cpal::SampleFormat::F32 {
            return Err(format!("Unsupported sample format {:?}", cfg.sample_format()));
        }
        let out_ch = cfg.channels() as usize;
        let out_sr = cfg.sample_rate();
        let (in_ch, in_sr) = {
            let r = lock(&ring);
            (r.channels, r.sample_rate)
        };
        let target = (in_sr as f64 * buffer_ms.clamp(5, 200) as f64 / 1000.0).max(64.0);
        let base_ratio = in_sr as f64 / out_sr as f64;
        let failed = Arc::new(AtomicBool::new(false));
        let cb_failed = failed.clone();
        let shared = shared.clone();

        let mut pos = 0.0f64;
        let mut fill = target;
        let mut primed = false;
        let mut frame_in = vec![0.0f32; in_ch];

        let stream = device
            .build_output_stream(
                cfg.config(),
                move |data: &mut [f32], _| {
                    let gain = f32::from_bits(shared.passthrough_gain.load(Ordering::Relaxed));
                    let mut r = lock(&ring);
                    let avail = r.buf.len() / in_ch;
                    if !primed {
                        if (avail as f64) < target {
                            data.iter_mut().for_each(|s| *s = 0.0);
                            return;
                        }
                        primed = true;
                        pos = 0.0;
                        fill = avail as f64;
                    }
                    // Far too much buffered (stall, device hiccup): jump back
                    // to the target instead of playing it all late.
                    if avail as f64 > target * 4.0 + 64.0 {
                        let drop = avail - target as usize;
                        r.buf.drain(..drop * in_ch);
                        pos = 0.0;
                        fill = target;
                    }
                    let avail = r.buf.len() / in_ch;
                    fill = 0.98 * fill + 0.02 * avail as f64;
                    let correction = ((fill - target) / target).clamp(-1.0, 1.0) * 0.004;
                    let ratio = base_ratio * (1.0 + correction);

                    let mut underrun = false;
                    for out in data.chunks_mut(out_ch) {
                        let i = pos.floor() as usize;
                        if underrun || i + 1 >= avail {
                            underrun = true;
                            out.iter_mut().for_each(|s| *s = 0.0);
                            continue;
                        }
                        let frac = (pos - i as f64) as f32;
                        for c in 0..in_ch {
                            let a = r.buf[i * in_ch + c];
                            let b = r.buf[(i + 1) * in_ch + c];
                            frame_in[c] = a + (b - a) * frac;
                        }
                        downmix(&frame_in, out, gain);
                        pos += ratio;
                    }
                    if underrun {
                        r.underruns += 1;
                        primed = false;
                    }
                    let consumed = (pos.floor() as usize).min(r.buf.len() / in_ch);
                    r.buf.drain(..consumed * in_ch);
                    pos -= consumed as f64;
                },
                move |err| {
                    super::diag(&format!("passthrough stream error: {err}"));
                    cb_failed.store(true, Ordering::Relaxed);
                },
                None,
            )
            .map_err(|e| e.to_string())?;
        stream.play().map_err(|e| e.to_string())?;
        Ok(Passthrough {
            _stream: stream,
            failed,
            status: PassStatus {
                device: device_name.to_string(),
                ok: true,
                channels: out_ch as u16,
                sample_rate: out_sr,
                error: None,
                underruns: 0,
            },
        })
    }

    pub fn failed(&self) -> bool {
        self.failed.load(Ordering::Relaxed)
    }

    pub fn status(&self) -> PassStatus {
        self.status.clone()
    }
}

fn soft_clip(x: f32) -> f32 {
    let a = x.abs();
    if a <= 0.8 {
        x
    } else {
        x.signum() * (0.8 + 0.2 * ((a - 0.8) / 0.2).tanh())
    }
}

/// Fold one input frame into the output channel count.
///
/// 7.1/5.1 → stereo uses the usual ITU-style coefficients (centre and
/// surrounds at -3 dB), scaled so a typical game mix does not clip, with a
/// soft limiter for the peaks that remain.
pub fn downmix(input: &[f32], out: &mut [f32], gain: f32) {
    let in_ch = input.len();
    let out_ch = out.len();
    if out_ch >= in_ch {
        if in_ch == 1 && out_ch >= 2 {
            out[0] = soft_clip(input[0] * gain);
            out[1] = soft_clip(input[0] * gain);
            out[2..].iter_mut().for_each(|s| *s = 0.0);
            return;
        }
        for c in 0..out_ch {
            out[c] = if c < in_ch { soft_clip(input[c] * gain) } else { 0.0 };
        }
        return;
    }
    const H: f32 = std::f32::consts::FRAC_1_SQRT_2;
    let (l, r) = match in_ch {
        8 => (
            input[0] + H * input[2] + H * input[6] + H * input[4] + 0.3 * input[3],
            input[1] + H * input[2] + H * input[7] + H * input[5] + 0.3 * input[3],
        ),
        6 => (
            input[0] + H * input[2] + H * input[4] + 0.3 * input[3],
            input[1] + H * input[2] + H * input[5] + 0.3 * input[3],
        ),
        4 => (input[0] + H * input[2], input[1] + H * input[3]),
        _ => (input[0], input[1.min(in_ch - 1)]),
    };
    let scale = if in_ch >= 6 { 0.6 } else { 0.8 };
    let (l, r) = (l * scale * gain, r * scale * gain);
    match out_ch {
        1 => out[0] = soft_clip(0.5 * (l + r)),
        _ => {
            out[0] = soft_clip(l);
            out[1] = soft_clip(r);
            out[2..].iter_mut().for_each(|s| *s = 0.0);
        }
    }
}
