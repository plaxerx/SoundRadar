//! Speaker layouts and direction-from-channel-gains.
//!
//! Angles are degrees, 0 = straight ahead, positive = clockwise (to the right),
//! so 90 = right, 180 / -180 = behind, -90 = left.
//!
//! WASAPI hands us interleaved channels in the standard WAVE_FORMAT_EXTENSIBLE
//! order. cpal does not expose the channel mask, so the layout is inferred from
//! the channel count, which matches the Windows defaults for every
//! configuration the Sound control panel offers.

use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum LayoutKind {
    Mono,
    Stereo,
    Quad,
    Surround51,
    Surround71,
    Other,
}

#[derive(Clone, Debug)]
pub struct Speaker {
    pub name: &'static str,
    /// `None` for the LFE channel, which carries no direction.
    pub angle: Option<f32>,
}

#[derive(Clone, Debug)]
pub struct Layout {
    pub kind: LayoutKind,
    pub speakers: Vec<Speaker>,
    /// Indices of directional channels sorted by angle.
    pub directional: Vec<usize>,
    pub lfe: Option<usize>,
}

fn sp(name: &'static str, angle: Option<f32>) -> Speaker {
    Speaker { name, angle }
}

impl Layout {
    pub fn for_channels(channels: usize) -> Layout {
        let (kind, speakers) = match channels {
            1 => (LayoutKind::Mono, vec![sp("M", Some(0.0))]),
            2 => (
                LayoutKind::Stereo,
                vec![sp("L", Some(-90.0)), sp("R", Some(90.0))],
            ),
            4 => (
                LayoutKind::Quad,
                vec![
                    sp("FL", Some(-45.0)),
                    sp("FR", Some(45.0)),
                    sp("BL", Some(-135.0)),
                    sp("BR", Some(135.0)),
                ],
            ),
            6 => (
                LayoutKind::Surround51,
                vec![
                    sp("FL", Some(-30.0)),
                    sp("FR", Some(30.0)),
                    sp("C", Some(0.0)),
                    sp("LFE", None),
                    sp("SL", Some(-110.0)),
                    sp("SR", Some(110.0)),
                ],
            ),
            8 => (
                LayoutKind::Surround71,
                vec![
                    sp("FL", Some(-30.0)),
                    sp("FR", Some(30.0)),
                    sp("C", Some(0.0)),
                    sp("LFE", None),
                    sp("BL", Some(-150.0)),
                    sp("BR", Some(150.0)),
                    sp("SL", Some(-90.0)),
                    sp("SR", Some(90.0)),
                ],
            ),
            n => {
                // Unknown: treat the first two as a stereo pair, ignore the rest.
                let mut v = vec![sp("L", Some(-90.0)), sp("R", Some(90.0))];
                for _ in 2..n {
                    v.push(sp("?", None));
                }
                (LayoutKind::Other, v)
            }
        };
        let mut directional: Vec<usize> = speakers
            .iter()
            .enumerate()
            .filter(|(_, s)| s.angle.is_some())
            .map(|(i, _)| i)
            .collect();
        if kind == LayoutKind::Other {
            directional.truncate(2);
        }
        directional.sort_by(|a, b| {
            speakers[*a]
                .angle
                .unwrap()
                .total_cmp(&speakers[*b].angle.unwrap())
        });
        let lfe = speakers.iter().position(|s| s.name == "LFE");
        Layout {
            kind,
            speakers,
            directional,
            lfe,
        }
    }

    pub fn channels(&self) -> usize {
        self.speakers.len()
    }

    pub fn is_stereo_like(&self) -> bool {
        matches!(self.kind, LayoutKind::Stereo | LayoutKind::Other)
    }

    pub fn has_rear(&self) -> bool {
        matches!(
            self.kind,
            LayoutKind::Quad | LayoutKind::Surround51 | LayoutKind::Surround71
        )
    }

    /// Direction of a sound from per-channel amplitudes (not energies).
    ///
    /// Returns `(angle, diffuseness)`. Diffuseness is 0 for a sound panned
    /// cleanly between neighbouring speakers and approaches 1 when it is spread
    /// evenly over all of them (reverb, the player's own sounds, music).
    ///
    /// Game engines position sounds with amplitude panning between speaker
    /// pairs (VBAP or a close relative). Summing speaker unit vectors weighted
    /// by amplitude inverts that exactly for a two-speaker pan. A floor of half
    /// the median amplitude is removed first so diffuse reverb in the other
    /// channels does not drag every sound toward the middle.
    pub fn direction(&self, amps: &[f32]) -> Option<(f32, f32)> {
        if self.kind == LayoutKind::Mono {
            return None;
        }
        if self.is_stereo_like() {
            let l = amps[0].max(0.0);
            let r = amps[1].max(0.0);
            let sum = l + r;
            if sum <= 1e-12 {
                return None;
            }
            // VBAP with speakers at ±45°, stretched to ±90° so a hard-panned
            // sound reaches the side edges.
            let a = (r - l).atan2(l + r).to_degrees() * 2.0;
            // Stereo cannot tell a centred sound from a diffuse one.
            let diffuse = 1.0 - ((r - l).abs() / sum);
            return Some((a, diffuse * 0.5));
        }
        let mut vals: Vec<f32> = self.directional.iter().map(|&c| amps[c].max(0.0)).collect();
        let mut sorted = vals.clone();
        sorted.sort_by(|a, b| a.total_cmp(b));
        let median = sorted[sorted.len() / 2];
        let floor = median * 0.5;
        for v in vals.iter_mut() {
            *v = (*v - floor).max(0.0);
        }
        let (mut x, mut y, mut total) = (0.0f32, 0.0f32, 0.0f32);
        for (i, &c) in self.directional.iter().enumerate() {
            let a = self.speakers[c].angle.unwrap().to_radians();
            x += vals[i] * a.sin();
            y += vals[i] * a.cos();
            total += vals[i];
        }
        if total <= 1e-12 {
            return None;
        }
        let len = (x * x + y * y).sqrt();
        let angle = x.atan2(y).to_degrees();
        // A clean pair at most 60° apart already loses ~13% of vector length;
        // rescale so such a pan reads as ~0 diffuse.
        let diffuse = ((1.0 - len / total) / 0.6).clamp(0.0, 1.0);
        Some((angle, diffuse))
    }

    /// Like `direction`, but splits sounds that arrive at the same moment from
    /// clearly different directions (speaker peaks more than ~65° apart) into
    /// separate directions, each with its share of the energy.
    ///
    /// Peaks closer than that are one sound: a front-centre sound in a game
    /// that leaves the centre channel silent shows up as equal FL and FR with
    /// a dip between them, and must read as straight ahead, not as two.
    pub fn directions(&self, amps: &[f32]) -> Vec<(f32, f32, f32)> {
        let single = |amps: &[f32]| {
            self.direction(amps)
                .map(|(a, d)| vec![(a, d, 1.0)])
                .unwrap_or_default()
        };
        if self.is_stereo_like() || self.directional.len() < 4 {
            return single(amps);
        }
        let n = self.directional.len();
        let vals: Vec<f32> = self.directional.iter().map(|&c| amps[c].max(0.0)).collect();
        let max = vals.iter().cloned().fold(0.0f32, f32::max);
        if max <= 1e-12 {
            return Vec::new();
        }
        let angle_of = |i: usize| self.speakers[self.directional[i]].angle.unwrap();
        let mut peaks: Vec<usize> = (0..n)
            .filter(|&i| {
                let prev = vals[(i + n - 1) % n];
                let next = vals[(i + 1) % n];
                vals[i] >= 0.35 * max && vals[i] >= prev && vals[i] > next
            })
            .collect();
        if peaks.len() < 2 {
            return single(amps);
        }
        // Group peaks within 65° of each other.
        peaks.sort_by(|a, b| angle_of(*a).total_cmp(&angle_of(*b)));
        let mut groups: Vec<Vec<usize>> = Vec::new();
        for &p in &peaks {
            match groups.last_mut() {
                Some(g) if angle_diff(angle_of(*g.last().unwrap()), angle_of(p)).abs() <= 65.0 => {
                    g.push(p)
                }
                _ => groups.push(vec![p]),
            }
        }
        if groups.len() > 1 {
            let first = groups[0][0];
            let last = *groups.last().unwrap().last().unwrap();
            if angle_diff(angle_of(last), angle_of(first)).abs() <= 65.0 {
                let tail = groups.pop().unwrap();
                groups[0].splice(0..0, tail);
            }
        }
        if groups.len() < 2 {
            return single(amps);
        }
        // Each channel belongs to the group with the nearest peak.
        let mut out = Vec::new();
        let total_e: f32 = vals.iter().map(|v| v * v).sum();
        for gi in 0..groups.len() {
            let mut sub = vec![0.0f32; amps.len()];
            let mut e = 0.0;
            for i in 0..n {
                let a = angle_of(i);
                let nearest = groups
                    .iter()
                    .enumerate()
                    .map(|(k, gg)| {
                        let d = gg
                            .iter()
                            .map(|&p| angle_diff(angle_of(p), a).abs())
                            .fold(f32::MAX, f32::min);
                        (k, d)
                    })
                    .min_by(|x, y| x.1.total_cmp(&y.1))
                    .map(|(k, _)| k);
                if nearest == Some(gi) {
                    sub[self.directional[i]] = vals[i];
                    e += vals[i] * vals[i];
                }
            }
            if let Some((a, d)) = self.direction(&sub) {
                out.push((a, d, e / total_e.max(1e-12)));
            }
        }
        out
    }

    /// How much channel `c` contributes to sound arriving from `angle`.
    /// Used to pull a sound's own spectrum out of the mix.
    pub fn channel_weight(&self, c: usize, angle: f32) -> f32 {
        match self.speakers.get(c).and_then(|s| s.angle) {
            None => 0.0,
            Some(_) if self.is_stereo_like() => {
                // Equal-power pan weights.
                let p = ((angle.clamp(-90.0, 90.0) + 90.0) / 180.0) * std::f32::consts::FRAC_PI_2;
                if c == 0 {
                    p.cos()
                } else {
                    p.sin()
                }
            }
            Some(a) => {
                let d = angle_diff(a, angle).abs();
                if d >= 90.0 {
                    0.0
                } else {
                    let w = d.to_radians().cos();
                    w * w
                }
            }
        }
    }

    pub fn names(&self) -> Vec<String> {
        self.speakers.iter().map(|s| s.name.to_string()).collect()
    }
}

/// Signed smallest difference `b - a`, in (-180, 180].
pub fn angle_diff(a: f32, b: f32) -> f32 {
    let mut d = (b - a) % 360.0;
    if d > 180.0 {
        d -= 360.0;
    }
    if d <= -180.0 {
        d += 360.0;
    }
    d
}

pub fn wrap_angle(a: f32) -> f32 {
    angle_diff(0.0, a)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vbap_pair(l: &Layout, a1: usize, a2: usize, target: f32) -> Vec<f32> {
        // Solve g1*u1 + g2*u2 = u(target)
        let t1 = l.speakers[a1].angle.unwrap().to_radians();
        let t2 = l.speakers[a2].angle.unwrap().to_radians();
        let t = target.to_radians();
        let det = t1.sin() * t2.cos() - t2.sin() * t1.cos();
        let g1 = (t.sin() * t2.cos() - t2.sin() * t.cos()) / det;
        let g2 = (t1.sin() * t.cos() - t.sin() * t1.cos()) / det;
        let mut amps = vec![0.0; l.channels()];
        amps[a1] = g1;
        amps[a2] = g2;
        amps
    }

    #[test]
    fn surround71_pairs_invert_exactly() {
        let l = Layout::for_channels(8);
        // FR(30) .. SR(90)
        for target in [35.0f32, 50.0, 60.0, 85.0] {
            let amps = vbap_pair(&l, 1, 7, target);
            let (a, d) = l.direction(&amps).unwrap();
            assert!((a - target).abs() < 0.5, "target {target} got {a}");
            assert!(d < 0.3, "diffuse {d}");
        }
        // BL(-150) .. BR(150) through the back
        let amps = vbap_pair(&l, 4, 5, 180.0);
        let (a, _) = l.direction(&amps).unwrap();
        assert!(angle_diff(a, 180.0).abs() < 0.5, "got {a}");
    }

    #[test]
    fn front_without_centre_reads_straight_ahead() {
        let l = Layout::for_channels(8);
        let mut amps = vec![0.0; 8];
        amps[0] = 1.0;
        amps[1] = 1.0;
        let (a, _) = l.direction(&amps).unwrap();
        assert!(a.abs() < 0.5);
    }

    #[test]
    fn stereo_hard_pans_reach_sides() {
        let l = Layout::for_channels(2);
        let (a, _) = l.direction(&[1.0, 0.0]).unwrap();
        assert!((a + 90.0).abs() < 0.5);
        let (a, _) = l.direction(&[0.5, 0.5]).unwrap();
        assert!(a.abs() < 0.5);
    }

    #[test]
    fn distant_simultaneous_sounds_split() {
        let l = Layout::for_channels(8);
        let mut amps = vec![0.0; 8];
        amps[6] = 1.0; // SL
        amps[5] = 0.8; // BR
        let d = l.directions(&amps);
        assert_eq!(d.len(), 2, "{d:?}");
        assert!(d.iter().any(|x| angle_diff(x.0, -90.0).abs() < 1.0));
        assert!(d.iter().any(|x| angle_diff(x.0, 150.0).abs() < 1.0));
        // FL + FR with a silent centre is one sound straight ahead.
        let mut amps = vec![0.0; 8];
        amps[0] = 1.0;
        amps[1] = 1.0;
        let d = l.directions(&amps);
        assert_eq!(d.len(), 1, "{d:?}");
        assert!(d[0].0.abs() < 0.5);
    }

    #[test]
    fn diffuse_sound_is_flagged() {
        let l = Layout::for_channels(8);
        let amps = vec![1.0, 1.0, 1.0, 0.0, 1.0, 1.0, 1.0, 1.0];
        let (_, d) = l.direction(&amps).unwrap();
        assert!(d > 0.8, "diffuse {d}");
    }
}
