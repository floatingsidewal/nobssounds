//! Decoding: every backend turns a file into interleaved f32 frames and can seek.
//! Symphonia (pure Rust) goes first; on Windows, Media Foundation catches the
//! rest (WMA, AMR, AC-3, Opus and anything else a Windows codec is installed for).

use anyhow::{Result, anyhow};
use std::path::Path;
use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::{CODEC_TYPE_NULL, Decoder as SymCodec, DecoderOptions};
use symphonia::core::errors::Error as SymError;
use symphonia::core::formats::{FormatOptions, FormatReader, SeekMode, SeekTo};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::{MetadataOptions, StandardTagKey};
use symphonia::core::probe::Hint;
use symphonia::core::units::Time;

/// What we know about a file, for display.
#[derive(Clone, Debug, Default)]
pub struct Info {
    pub codec: String,
    pub rate: u32,
    pub channels: u16,
    pub bits: Option<u32>,
    pub frames: Option<u64>,
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
}

impl Info {
    pub fn duration(&self) -> Option<f64> {
        self.frames.map(|f| f as f64 / self.rate.max(1) as f64)
    }
}

pub trait Decoder: Send {
    fn info(&self) -> &Info;
    /// Next block of interleaved samples. `None` at the end.
    fn next_block(&mut self) -> Option<Vec<f32>>;
    /// Seek to `secs`; returns the frame actually landed on.
    fn seek(&mut self, secs: f64) -> Result<u64>;
}

pub fn open(path: &Path) -> Result<Box<dyn Decoder>> {
    match Sym::open(path) {
        Ok(d) => Ok(Box::new(d)),
        Err(e) => {
            #[cfg(windows)]
            {
                if let Ok(d) = crate::mf::MfDecoder::open(path) {
                    return Ok(Box::new(d));
                }
            }
            Err(e)
        }
    }
}

/// Decode a whole file into memory (used by exports that need to resample).
pub fn read_all(dec: &mut dyn Decoder, mut progress: impl FnMut(f32)) -> Vec<f32> {
    let total = dec.info().frames.unwrap_or(0) * dec.info().channels as u64;
    let mut out = Vec::with_capacity(total.min(1 << 30) as usize);
    while let Some(b) = dec.next_block() {
        out.extend_from_slice(&b);
        if total > 0 {
            progress(out.len() as f32 / total as f32);
        }
    }
    out
}

struct Sym {
    format: Box<dyn FormatReader>,
    codec: Box<dyn SymCodec>,
    track: u32,
    tb: Option<symphonia::core::units::TimeBase>,
    info: Info,
    /// After an accurate seek, frames still to drop before the target.
    skip_until: Option<u64>,
}

impl Sym {
    fn open(path: &Path) -> Result<Self> {
        let file = std::fs::File::open(path)?;
        let mss = MediaSourceStream::new(Box::new(file), Default::default());
        let mut hint = Hint::new();
        if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
            hint.with_extension(ext);
        }
        let mut probed = symphonia::default::get_probe().format(
            &hint,
            mss,
            &FormatOptions { enable_gapless: true, ..Default::default() },
            &MetadataOptions::default(),
        )?;
        let mut format = probed.format;
        let track = format
            .tracks()
            .iter()
            .find(|t| t.codec_params.codec != CODEC_TYPE_NULL && t.codec_params.sample_rate.is_some())
            .ok_or_else(|| anyhow!("no audio track"))?
            .clone();
        let p = &track.codec_params;
        let codec = symphonia::default::get_codecs().make(p, &DecoderOptions::default())?;
        let mut info = Info {
            codec: symphonia::default::get_codecs()
                .get_codec(p.codec)
                .map(|d| {
                    let n = d.short_name.to_uppercase();
                    if n.starts_with("PCM") { "PCM".to_string() } else { n }
                })
                .unwrap_or_else(|| "?".into()),
            rate: p.sample_rate.unwrap_or(44100),
            channels: p.channels.map(|c| c.count() as u16).unwrap_or(2),
            bits: p.bits_per_sample,
            frames: p.n_frames,
            ..Default::default()
        };
        let mut tags = Vec::new();
        if let Some(m) = probed.metadata.get() {
            if let Some(r) = m.current() {
                tags.extend(r.tags().iter().cloned());
            }
        }
        if let Some(r) = format.metadata().current() {
            tags.extend(r.tags().iter().cloned());
        }
        for t in tags {
            let v = t.value.to_string();
            if v.trim().is_empty() {
                continue;
            }
            match t.std_key {
                Some(StandardTagKey::TrackTitle) => info.title.get_or_insert(v),
                Some(StandardTagKey::Artist) => info.artist.get_or_insert(v),
                Some(StandardTagKey::Album) => info.album.get_or_insert(v),
                _ => continue,
            };
        }
        let mut s = Sym { format, codec, track: track.id, tb: p.time_base, info, skip_until: None };
        // Some containers don't report the channel count until the first packet:
        // decode one so the info is right, then rewind.
        if p.channels.is_none() {
            if let Some(b) = s.next_block_raw() {
                let _ = b;
                let _ = s.seek(0.0);
            }
        }
        Ok(s)
    }

    fn next_block_raw(&mut self) -> Option<(Vec<f32>, u64)> {
        loop {
            let packet = match self.format.next_packet() {
                Ok(p) => p,
                Err(SymError::ResetRequired) => {
                    let p = self.format.tracks().iter().find(|t| t.id == self.track)?.codec_params.clone();
                    self.codec = symphonia::default::get_codecs().make(&p, &DecoderOptions::default()).ok()?;
                    continue;
                }
                Err(_) => return None,
            };
            if packet.track_id() != self.track {
                continue;
            }
            let ts = packet.ts();
            match self.codec.decode(&packet) {
                Ok(buf) => {
                    let spec = *buf.spec();
                    let ch = spec.channels.count();
                    if buf.frames() == 0 {
                        continue;
                    }
                    if ch as u16 != self.info.channels || spec.rate != self.info.rate {
                        self.info.channels = ch as u16;
                        self.info.rate = spec.rate;
                    }
                    let mut sb = SampleBuffer::<f32>::new(buf.capacity() as u64, spec);
                    sb.copy_interleaved_ref(buf);
                    return Some((sb.samples().to_vec(), ts));
                }
                Err(SymError::DecodeError(_)) => continue,
                Err(SymError::IoError(_)) => continue,
                Err(_) => return None,
            }
        }
    }
}

impl Sym {
    /// Track timestamp to frame index.
    fn frame(&self, ts: u64) -> u64 {
        match self.tb {
            Some(tb) if !(tb.numer == 1 && tb.denom == self.info.rate) => {
                let t = tb.calc_time(ts);
                ((t.seconds as f64 + t.frac) * self.info.rate as f64).round() as u64
            }
            _ => ts,
        }
    }
}

impl Decoder for Sym {
    fn info(&self) -> &Info {
        &self.info
    }

    fn next_block(&mut self) -> Option<Vec<f32>> {
        loop {
            let (mut v, ts) = self.next_block_raw()?;
            let ts = self.frame(ts);
            if let Some(target) = self.skip_until {
                let ch = self.info.channels.max(1) as usize;
                let frames = (v.len() / ch) as u64;
                if ts + frames <= target {
                    continue;
                }
                self.skip_until = None;
                if ts < target {
                    v.drain(..((target - ts) as usize * ch).min(v.len()));
                }
            }
            if !v.is_empty() {
                return Some(v);
            }
        }
    }

    fn seek(&mut self, secs: f64) -> Result<u64> {
        let secs = secs.max(0.0);
        let to = SeekTo::Time { time: Time::new(secs as u64, secs.fract()), track_id: Some(self.track) };
        let r = self.format.seek(SeekMode::Accurate, to)?;
        self.codec.reset();
        let f = self.frame(r.required_ts);
        self.skip_until = Some(f);
        Ok(f)
    }
}
