//! One-click export. Every format has one good setting; nothing to choose.
//! Output goes next to the source; we write to a temp file and rename it in,
//! so a failed export never leaves half a file behind.

use crate::decode::{self, Decoder, Info};
use anyhow::{Result, anyhow, bail};
use std::io::Write;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Fmt {
    Mp3,
    M4a,
    Wav,
    Flac,
    Ogg,
}

impl Fmt {
    #[cfg(windows)]
    pub const ALL: &[Fmt] = &[Fmt::Mp3, Fmt::M4a, Fmt::Wav, Fmt::Flac, Fmt::Ogg];
    #[cfg(not(windows))]
    pub const ALL: &[Fmt] = &[Fmt::Mp3, Fmt::Wav, Fmt::Flac, Fmt::Ogg];

    pub fn ext(self) -> &'static str {
        match self {
            Fmt::Mp3 => "mp3",
            Fmt::M4a => "m4a",
            Fmt::Wav => "wav",
            Fmt::Flac => "flac",
            Fmt::Ogg => "ogg",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Fmt::Mp3 => "MP3",
            Fmt::M4a => "M4A",
            Fmt::Wav => "WAV",
            Fmt::Flac => "FLAC",
            Fmt::Ogg => "OGG",
        }
    }
    pub fn hint(self) -> &'static str {
        match self {
            Fmt::Mp3 => "MP3, VBR ~245 kbps (LAME V0)",
            Fmt::M4a => "AAC in M4A, 192 kbps",
            Fmt::Wav => "WAV, uncompressed (16 or 24 bit, as the source)",
            Fmt::Flac => "FLAC, lossless (16 or 24 bit, as the source)",
            Fmt::Ogg => "Ogg Vorbis, quality 6 (~192 kbps)",
        }
    }
    pub fn parse(s: &str) -> Option<Fmt> {
        let s = s.trim_start_matches('.').to_ascii_lowercase();
        Fmt::ALL.iter().copied().find(|f| f.ext() == s || (s == "aac" && *f == Fmt::M4a))
    }
}

/// `song.flac` + MP3 -> `song.mp3`, in the same folder.
pub fn target(src: &Path, fmt: Fmt) -> PathBuf {
    src.with_extension(fmt.ext())
}

/// The format a file already is, so the UI can grey out a no-op export.
pub fn same_format(src: &Path, fmt: Fmt) -> bool {
    src.extension()
        .and_then(|e| e.to_str())
        .map(|e| e.eq_ignore_ascii_case(fmt.ext()))
        .unwrap_or(false)
}

pub fn export(src: &Path, fmt: Fmt, dest: &Path, progress: &mut dyn FnMut(f32)) -> Result<()> {
    if dest == src {
        bail!("{} is already {}", src.display(), fmt.label());
    }
    let mut dec = decode::open(src)?;
    let name = dest.file_stem().and_then(|s| s.to_str()).unwrap_or("out");
    let tmp = dest.with_file_name(format!(".{name}.nbs-tmp.{}", fmt.ext()));
    let r = match fmt {
        Fmt::Wav => wav(&mut *dec, &tmp, progress),
        Fmt::Flac => flac(&mut *dec, &tmp, progress),
        Fmt::Mp3 => mp3(&mut *dec, &tmp, progress),
        Fmt::Ogg => ogg(&mut *dec, &tmp, progress),
        #[cfg(windows)]
        Fmt::M4a => m4a(&mut *dec, &tmp, progress),
        #[cfg(not(windows))]
        Fmt::M4a => Err(anyhow!("M4A export needs Windows")),
    };
    match r {
        Ok(()) => {
            std::fs::rename(&tmp, dest)?;
            Ok(())
        }
        Err(e) => {
            let _ = std::fs::remove_file(&tmp);
            Err(e)
        }
    }
}

/// Feeds whole frames to `f` and reports progress.
fn pump(dec: &mut dyn Decoder, progress: &mut dyn FnMut(f32), mut f: impl FnMut(&[f32]) -> Result<()>) -> Result<()> {
    let total = dec.info().frames.unwrap_or(0) as f64;
    let ch = dec.info().channels.max(1) as f64;
    let mut done = 0f64;
    while let Some(b) = dec.next_block() {
        f(&b)?;
        done += b.len() as f64 / ch;
        if total > 0.0 {
            progress((done / total).min(1.0) as f32);
        }
    }
    Ok(())
}

/// Lossless targets keep 24 bits when the source has more than 16.
fn lossless_bits(info: &Info) -> u16 {
    if info.bits.unwrap_or(16) > 16 { 24 } else { 16 }
}

fn wav(dec: &mut dyn Decoder, dest: &Path, progress: &mut dyn FnMut(f32)) -> Result<()> {
    let info = dec.info().clone();
    let bits = lossless_bits(&info);
    let spec = hound::WavSpec {
        channels: info.channels,
        sample_rate: info.rate,
        bits_per_sample: bits,
        sample_format: hound::SampleFormat::Int,
    };
    let mut w = hound::WavWriter::create(dest, spec)?;
    let scale = ((1i64 << (bits - 1)) - 1) as f32;
    pump(dec, progress, |b| {
        for s in b {
            w.write_sample((s.clamp(-1.0, 1.0) * scale).round() as i32)?;
        }
        Ok(())
    })?;
    w.finalize()?;
    Ok(())
}

/// Adapts a decoder to flacenc's pull-based source.
struct FlacSrc<'a> {
    dec: &'a mut dyn Decoder,
    pending: Vec<i32>,
    bits: usize,
    ch: usize,
    rate: usize,
    done: f64,
    total: f64,
    progress: &'a mut dyn FnMut(f32),
}

impl flacenc::source::Source for FlacSrc<'_> {
    fn channels(&self) -> usize {
        self.ch
    }
    fn bits_per_sample(&self) -> usize {
        self.bits
    }
    fn sample_rate(&self) -> usize {
        self.rate
    }
    fn read_samples<F: flacenc::source::Fill>(
        &mut self,
        block_size: usize,
        dest: &mut F,
    ) -> Result<usize, flacenc::error::SourceError> {
        let want = block_size * self.ch;
        let scale = ((1i64 << (self.bits - 1)) - 1) as f32;
        while self.pending.len() < want {
            match self.dec.next_block() {
                Some(b) => self.pending.extend(b.iter().map(|s| (s.clamp(-1.0, 1.0) * scale).round() as i32)),
                None => break,
            }
        }
        let n = want.min(self.pending.len());
        let n = n - n % self.ch;
        dest.fill_interleaved(&self.pending[..n])?;
        self.pending.drain(..n);
        self.done += (n / self.ch) as f64;
        if self.total > 0.0 {
            (self.progress)((self.done / self.total).min(1.0) as f32);
        }
        Ok(n / self.ch)
    }
}

fn flac(dec: &mut dyn Decoder, dest: &Path, progress: &mut dyn FnMut(f32)) -> Result<()> {
    use flacenc::component::BitRepr;
    use flacenc::error::Verify;
    let info = dec.info().clone();
    if info.channels > 8 {
        bail!("FLAC supports up to 8 channels");
    }
    let config = flacenc::config::Encoder::default()
        .into_verified()
        .map_err(|e| anyhow!("flac config: {e:?}"))?;
    let src = FlacSrc {
        dec,
        pending: Vec::new(),
        bits: lossless_bits(&info) as usize,
        ch: info.channels as usize,
        rate: info.rate as usize,
        done: 0.0,
        total: info.frames.unwrap_or(0) as f64,
        progress,
    };
    let stream = flacenc::encode_with_fixed_block_size(&config, src, config.block_size)
        .map_err(|e| anyhow!("flac: {e:?}"))?;
    let mut sink = flacenc::bitsink::ByteSink::new();
    stream.write(&mut sink).map_err(|e| anyhow!("flac: {e:?}"))?;
    std::fs::write(dest, sink.as_slice())?;
    Ok(())
}

/// Down-mixes anything with more than two channels to stereo.
fn to_stereo(b: &[f32], ch: usize) -> Vec<f32> {
    if ch <= 2 {
        return b.to_vec();
    }
    let mut out = Vec::with_capacity(b.len() / ch * 2);
    for f in b.chunks_exact(ch) {
        let (l, r) = if ch >= 6 {
            // FL FR FC LFE BL BR (...)
            let c = f[2] * 0.7071;
            (f[0] + c + f[4] * 0.7071, f[1] + c + f[5] * 0.7071)
        } else {
            let l: f32 = f.iter().step_by(2).sum();
            let r: f32 = f.iter().skip(1).step_by(2).sum();
            (l, r)
        };
        let norm = if ch >= 6 { 1.0 / 2.4142 } else { 2.0 / ch as f32 };
        out.push(l * norm);
        out.push(r * norm);
    }
    out
}

fn mp3(dec: &mut dyn Decoder, dest: &Path, progress: &mut dyn FnMut(f32)) -> Result<()> {
    use mp3lame_encoder::{Builder, DualPcm, FlushGap, Id3Tag, MonoPcm, Quality, VbrMode};
    let info = dec.info().clone();
    let ch = info.channels.max(1) as usize;
    let out_ch = ch.min(2);
    let e = |e: mp3lame_encoder::BuildError| anyhow!("mp3: {e:?}");
    let mut b = Builder::new().ok_or_else(|| anyhow!("mp3: no LAME"))?;
    b.set_num_channels(out_ch as u8).map_err(e)?;
    b.set_sample_rate(info.rate).map_err(e)?;
    if info.rate > 48000 {
        b.set_output_sample_rate(std::num::NonZeroU32::new(48000)).map_err(e)?;
    }
    b.set_vbr_mode(VbrMode::Mtrh).map_err(e)?;
    b.set_vbr_quality(Quality::Best).map_err(e)?;
    b.set_quality(Quality::NearBest).map_err(e)?;
    b.set_to_write_vbr_tag(true).map_err(e)?;
    let (t, a, al) = (
        info.title.clone().unwrap_or_default(),
        info.artist.clone().unwrap_or_default(),
        info.album.clone().unwrap_or_default(),
    );
    if !(t.is_empty() && a.is_empty() && al.is_empty()) {
        let _ = b.set_id3_tag(Id3Tag {
            title: t.as_bytes(),
            artist: a.as_bytes(),
            album: al.as_bytes(),
            album_art: &[],
            year: &[],
            comment: &[],
        });
    }
    let mut enc = b.build().map_err(e)?;
    let mut data: Vec<u8> = Vec::new();
    let (mut l, mut r) = (Vec::new(), Vec::new());
    let ee = |e: mp3lame_encoder::EncodeError| anyhow!("mp3: {e:?}");
    pump(dec, progress, |blk| {
        let st = to_stereo(blk, ch);
        l.clear();
        r.clear();
        if out_ch == 1 {
            l.extend_from_slice(&st);
            data.reserve(mp3lame_encoder::max_required_buffer_size(l.len()));
            enc.encode_to_vec(MonoPcm(&l[..]), &mut data).map_err(ee)?;
        } else {
            for f in st.chunks_exact(2) {
                l.push(f[0]);
                r.push(f[1]);
            }
            data.reserve(mp3lame_encoder::max_required_buffer_size(l.len()));
            enc.encode_to_vec(DualPcm { left: &l[..], right: &r[..] }, &mut data).map_err(ee)?;
        }
        Ok(())
    })?;
    data.reserve(7200);
    enc.flush_to_vec::<FlushGap>(&mut data).map_err(ee)?;
    let mut f = std::io::BufWriter::new(std::fs::File::create(dest)?);
    let id3 = enc.id3v2_tag_size().min(data.len());
    let mut tag = Vec::with_capacity(4096);
    // LAME leaves a placeholder frame after the ID3 tag; the final LAME/Xing
    // frame (duration, gapless info) replaces it in place.
    if enc.lame_tag_size() > 0 && enc.lame_tag_encode_to_vec(&mut tag).is_some() && data.len() >= id3 + tag.len() {
        data[id3..id3 + tag.len()].copy_from_slice(&tag);
    }
    f.write_all(&data)?;
    f.flush()?;
    Ok(())
}

fn ogg(dec: &mut dyn Decoder, dest: &Path, progress: &mut dyn FnMut(f32)) -> Result<()> {
    use std::num::{NonZeroU8, NonZeroU32};
    use vorbis_rs::{VorbisBitrateManagementStrategy, VorbisEncoderBuilder};
    let info = dec.info().clone();
    let ch = info.channels.max(1) as usize;
    let file = std::io::BufWriter::new(std::fs::File::create(dest)?);
    let mut b = VorbisEncoderBuilder::new(
        NonZeroU32::new(info.rate).ok_or_else(|| anyhow!("bad rate"))?,
        NonZeroU8::new(ch.min(255) as u8).ok_or_else(|| anyhow!("bad channels"))?,
        file,
    )?;
    b.bitrate_management_strategy(VorbisBitrateManagementStrategy::QualityVbr { target_quality: 0.6 });
    let mut tags = Vec::new();
    if let Some(t) = &info.title {
        tags.push(("TITLE", t.clone()));
    }
    if let Some(t) = &info.artist {
        tags.push(("ARTIST", t.clone()));
    }
    if let Some(t) = &info.album {
        tags.push(("ALBUM", t.clone()));
    }
    b.comment_tags(tags)?;
    let mut enc = b.build()?;
    let mut planar: Vec<Vec<f32>> = vec![Vec::new(); ch];
    pump(dec, progress, |blk| {
        for p in planar.iter_mut() {
            p.clear();
        }
        for f in blk.chunks_exact(ch) {
            for (c, s) in f.iter().enumerate() {
                planar[c].push(*s);
            }
        }
        enc.encode_audio_block(&planar)?;
        Ok(())
    })?;
    enc.finish()?.flush()?;
    Ok(())
}

#[cfg(windows)]
fn m4a(dec: &mut dyn Decoder, dest: &Path, progress: &mut dyn FnMut(f32)) -> Result<()> {
    let info = dec.info().clone();
    let ch = info.channels.max(1) as usize;
    let mut pcm = decode::read_all(dec, |p| progress(p * 0.4));
    let mut out_ch = ch;
    if !matches!(ch, 1 | 2 | 6) {
        pcm = to_stereo(&pcm, ch);
        out_ch = 2;
    }
    let mut rate = info.rate;
    if rate != 44100 && rate != 48000 {
        let to = if rate % 11025 == 0 { 44100 } else { 48000 };
        pcm = resample(&pcm, out_ch, rate, to)?;
        rate = to;
    }
    crate::mf::encode_aac(&pcm, rate, out_ch as u16, dest, |p| progress(0.4 + p * 0.6))
}

/// Resamples a whole clip in memory (FFT resampler, good quality).
#[cfg(windows)]
fn resample(pcm: &[f32], ch: usize, from: u32, to: u32) -> Result<Vec<f32>> {
    use rubato::audioadapter_buffers::direct::InterleavedSlice;
    use rubato::{Fft, FixedSync, Resampler};
    let frames = pcm.len() / ch;
    let mut r = Fft::<f32>::new(from as usize, to as usize, 1024, ch, FixedSync::Input)
        .map_err(|e| anyhow!("resampler: {e}"))?;
    let out_len = r.process_all_needed_output_len(frames);
    let mut out = vec![0f32; out_len * ch];
    let input = InterleavedSlice::new(&pcm[..frames * ch], ch, frames).map_err(|e| anyhow!("{e}"))?;
    let mut output = InterleavedSlice::new_mut(&mut out, ch, out_len).map_err(|e| anyhow!("{e}"))?;
    let (_, written) = r
        .process_all_into_buffer(&input, &mut output, frames, None)
        .map_err(|e| anyhow!("resample: {e}"))?;
    out.truncate(written * ch);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every format round-trips: export a 2 s tone, decode it again, and check
    /// the length and that the sound is still there.
    #[test]
    fn round_trip_every_format() {
        let dir = std::env::temp_dir().join(format!("nbs-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let src = dir.join("tone.wav");
        let spec = hound::WavSpec { channels: 2, sample_rate: 44100, bits_per_sample: 16, sample_format: hound::SampleFormat::Int };
        let mut w = hound::WavWriter::create(&src, spec).unwrap();
        for i in 0..88200 {
            let s = ((i as f32 * 440.0 * std::f32::consts::TAU / 44100.0).sin() * 12000.0) as i16;
            w.write_sample(s).unwrap();
            w.write_sample(s).unwrap();
        }
        w.finalize().unwrap();
        for &fmt in Fmt::ALL {
            if same_format(&src, fmt) {
                continue;
            }
            let dest = target(&src, fmt);
            export(&src, fmt, &dest, &mut |_| {}).unwrap_or_else(|e| panic!("{fmt:?}: {e}"));
            let mut d = decode::open(&dest).unwrap();
            let pcm = decode::read_all(&mut *d, |_| {});
            let frames = pcm.len() / d.info().channels as usize;
            assert!((frames as i64 - 88200).abs() < 3000, "{fmt:?}: {frames} frames");
            let peak = pcm.iter().fold(0f32, |m, s| m.max(s.abs()));
            assert!(peak > 0.3 && peak < 0.5, "{fmt:?}: peak {peak}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
