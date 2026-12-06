//! Minimal WAV writer (32-bit float) and reader (PCM 16/24/32, float 32),
//! enough for session recordings and the offline replay tool.

use std::fs::File;
use std::io::{BufWriter, Read, Seek, SeekFrom, Write};
use std::path::Path;

pub struct WavWriter {
    file: BufWriter<File>,
    channels: u16,
    frames: u64,
}

impl WavWriter {
    pub fn create(path: &Path, channels: u16, sample_rate: u32) -> std::io::Result<WavWriter> {
        let mut file = BufWriter::new(File::create(path)?);
        let block = channels as u32 * 4;
        file.write_all(b"RIFF")?;
        file.write_all(&0u32.to_le_bytes())?;
        file.write_all(b"WAVEfmt ")?;
        file.write_all(&16u32.to_le_bytes())?;
        file.write_all(&3u16.to_le_bytes())?; // IEEE float
        file.write_all(&channels.to_le_bytes())?;
        file.write_all(&sample_rate.to_le_bytes())?;
        file.write_all(&(sample_rate * block).to_le_bytes())?;
        file.write_all(&(block as u16).to_le_bytes())?;
        file.write_all(&32u16.to_le_bytes())?;
        file.write_all(b"data")?;
        file.write_all(&0u32.to_le_bytes())?;
        Ok(WavWriter {
            file,
            channels,
            frames: 0,
        })
    }

    pub fn write(&mut self, interleaved: &[f32]) -> std::io::Result<()> {
        for s in interleaved {
            self.file.write_all(&s.to_le_bytes())?;
        }
        self.frames += (interleaved.len() / self.channels.max(1) as usize) as u64;
        Ok(())
    }

    pub fn seconds(&self, sample_rate: u32) -> f64 {
        self.frames as f64 / sample_rate as f64
    }

    pub fn finish(mut self) -> std::io::Result<()> {
        let data = (self.frames * self.channels as u64 * 4).min(u32::MAX as u64 - 36) as u32;
        self.file.flush()?;
        let f = self.file.get_mut();
        f.seek(SeekFrom::Start(4))?;
        f.write_all(&(36 + data).to_le_bytes())?;
        f.seek(SeekFrom::Start(40))?;
        f.write_all(&data.to_le_bytes())?;
        f.flush()
    }
}

pub struct WavData {
    pub channels: usize,
    pub sample_rate: u32,
    pub samples: Vec<f32>,
}

pub fn read(path: &Path) -> Result<WavData, String> {
    let mut bytes = Vec::new();
    File::open(path)
        .and_then(|mut f| f.read_to_end(&mut bytes))
        .map_err(|e| e.to_string())?;
    if bytes.len() < 12 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return Err("not a RIFF/WAVE file".into());
    }
    let u16_at = |i: usize| u16::from_le_bytes([bytes[i], bytes[i + 1]]);
    let u32_at = |i: usize| u32::from_le_bytes([bytes[i], bytes[i + 1], bytes[i + 2], bytes[i + 3]]);
    let mut pos = 12;
    let mut fmt: Option<(u16, usize, u32, u16)> = None;
    while pos + 8 <= bytes.len() {
        let id = &bytes[pos..pos + 4];
        let size = u32_at(pos + 4) as usize;
        let body = pos + 8;
        if id == b"fmt " {
            let mut tag = u16_at(body);
            if tag == 0xFFFE && size >= 26 {
                tag = u16_at(body + 24); // sub-format GUID starts with the tag
            }
            fmt = Some((tag, u16_at(body + 2) as usize, u32_at(body + 4), u16_at(body + 14)));
        } else if id == b"data" {
            let (tag, channels, sample_rate, bits) = fmt.ok_or("data before fmt")?;
            let end = (body + size).min(bytes.len());
            let d = &bytes[body..end];
            let samples: Vec<f32> = match (tag, bits) {
                (3, 32) => d
                    .chunks_exact(4)
                    .map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]]))
                    .collect(),
                (1, 16) => d
                    .chunks_exact(2)
                    .map(|c| i16::from_le_bytes([c[0], c[1]]) as f32 / 32768.0)
                    .collect(),
                (1, 24) => d
                    .chunks_exact(3)
                    .map(|c| ((i32::from_le_bytes([0, c[0], c[1], c[2]])) >> 8) as f32 / 8_388_608.0)
                    .collect(),
                (1, 32) => d
                    .chunks_exact(4)
                    .map(|c| i32::from_le_bytes([c[0], c[1], c[2], c[3]]) as f32 / 2_147_483_648.0)
                    .collect(),
                _ => return Err(format!("unsupported WAV format tag {tag}, {bits} bits")),
            };
            return Ok(WavData {
                channels,
                sample_rate,
                samples,
            });
        }
        pos = body + size + (size & 1);
    }
    Err("no data chunk".into())
}
