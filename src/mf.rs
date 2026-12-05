//! Windows Media Foundation: a decoder fallback for anything Windows has a codec
//! for, and the AAC (.m4a) encoder.

use crate::decode::{Decoder, Info};
use anyhow::{Result, anyhow};
use std::path::Path;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
use windows::Win32::System::Variant::VT_I8;
use windows::core::{GUID, HSTRING};

fn startup() {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let _ = MFStartup(MF_VERSION, MFSTARTUP_FULL);
    }
}

const AUDIO: u32 = MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32;

pub struct MfDecoder {
    reader: IMFSourceReader,
    info: Info,
    done: bool,
    skip_until: Option<i64>,
}

// The source reader is free-threaded; we only ever use it from one thread at a time.
unsafe impl Send for MfDecoder {}

impl MfDecoder {
    pub fn open(path: &Path) -> Result<Self> {
        startup();
        unsafe {
            let reader = MFCreateSourceReaderFromURL(&HSTRING::from(path.as_os_str()), None)?;
            reader.SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false)?;
            reader.SetStreamSelection(AUDIO, true)?;
            let native = reader.GetNativeMediaType(AUDIO, 0)?;
            let sub = native.GetGUID(&MF_MT_SUBTYPE).unwrap_or_default();
            let mt = MFCreateMediaType()?;
            mt.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
            mt.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_Float)?;
            reader.SetCurrentMediaType(AUDIO, None, &mt)?;
            let out = reader.GetCurrentMediaType(AUDIO)?;
            let channels = out.GetUINT32(&MF_MT_AUDIO_NUM_CHANNELS)? as u16;
            let rate = out.GetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND)?;
            let frames = reader
                .GetPresentationAttribute(MF_SOURCE_READER_MEDIASOURCE.0 as u32, &MF_PD_DURATION)
                .ok()
                .map(|pv| pv.Anonymous.Anonymous.Anonymous.uhVal)
                .filter(|d| *d > 0)
                .map(|d| (d as f64 / 1e7 * rate as f64) as u64);
            let info = Info {
                codec: codec_name(&sub),
                rate,
                channels,
                bits: native.GetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE).ok().filter(|b| *b > 0),
                frames,
                ..Default::default()
            };
            Ok(MfDecoder { reader, info, done: false, skip_until: None })
        }
    }
}

fn codec_name(g: &GUID) -> String {
    let d1 = g.data1;
    match d1 {
        0x0161 | 0x0162 | 0x0163 => "WMA".into(),
        0x1610 | 0xFF => "AAC".into(),
        0x55 => "MP3".into(),
        0x2000 => "AC-3".into(),
        0x704F => "OPUS".into(),
        0xF1AC => "FLAC".into(),
        0x6C61 => "ALAC".into(),
        _ if g.data2 == 0 && g.data3 == 0x0010 => format!("0x{d1:04X}"),
        _ => {
            // FourCC subtypes ("samr", "sawb", ...)
            let b = d1.to_le_bytes();
            if b.iter().all(|c| c.is_ascii_alphanumeric()) {
                String::from_utf8_lossy(&b).to_uppercase()
            } else {
                "Audio".into()
            }
        }
    }
}

impl Decoder for MfDecoder {
    fn info(&self) -> &Info {
        &self.info
    }

    fn next_block(&mut self) -> Option<Vec<f32>> {
        while !self.done {
            unsafe {
                let mut flags = 0u32;
                let mut ts = 0i64;
                let mut sample: Option<IMFSample> = None;
                if self
                    .reader
                    .ReadSample(AUDIO, 0, None, Some(&mut flags), Some(&mut ts), Some(&mut sample))
                    .is_err()
                {
                    self.done = true;
                    return None;
                }
                if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
                    self.done = true;
                }
                let Some(sample) = sample else { continue };
                let Ok(buf) = sample.ConvertToContiguousBuffer() else { continue };
                let mut p = std::ptr::null_mut();
                let mut len = 0u32;
                if buf.Lock(&mut p, None, Some(&mut len)).is_err() {
                    continue;
                }
                let n = len as usize / 4;
                let mut v = std::slice::from_raw_parts(p as *const f32, n).to_vec();
                let _ = buf.Unlock();
                if let Some(target) = self.skip_until {
                    // MF seeks to the nearest earlier key point; drop frames before the target.
                    let ch = self.info.channels.max(1) as usize;
                    let start = (ts as f64 / 1e7 * self.info.rate as f64) as i64;
                    let frames = (v.len() / ch) as i64;
                    if start + frames <= target {
                        continue;
                    }
                    self.skip_until = None;
                    if start < target {
                        v.drain(..(((target - start) as usize) * ch).min(v.len()));
                    }
                }
                if !v.is_empty() {
                    return Some(v);
                }
            }
        }
        None
    }

    fn seek(&mut self, secs: f64) -> Result<u64> {
        unsafe {
            let mut pv = PROPVARIANT::default();
            (*pv.Anonymous.Anonymous).vt = VT_I8;
            (*pv.Anonymous.Anonymous).Anonymous.hVal = (secs.max(0.0) * 1e7) as i64;
            self.reader.SetCurrentPosition(&GUID::zeroed(), &pv)?;
        }
        self.done = false;
        let f = (secs.max(0.0) * self.info.rate as f64) as i64;
        self.skip_until = Some(f);
        Ok(f as u64)
    }
}

/// Encode interleaved f32 (44.1 or 48 kHz, 1, 2 or 6 channels) to AAC in an MP4 (.m4a) container.
pub fn encode_aac(
    pcm: &[f32],
    rate: u32,
    channels: u16,
    dest: &Path,
    mut progress: impl FnMut(f32),
) -> Result<()> {
    startup();
    unsafe {
        let attrs = {
            let mut a: Option<IMFAttributes> = None;
            MFCreateAttributes(&mut a, 2)?;
            let a = a.ok_or_else(|| anyhow!("no attributes"))?;
            a.SetGUID(&MF_TRANSCODE_CONTAINERTYPE, &MFTranscodeContainerType_MPEG4)?;
            a
        };
        let writer = MFCreateSinkWriterFromURL(&HSTRING::from(dest.as_os_str()), None, &attrs)?;
        let out = MFCreateMediaType()?;
        out.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
        out.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_AAC)?;
        out.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
        out.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, rate)?;
        out.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, channels as u32)?;
        // 192 kbps: the highest rate the Windows AAC encoder offers.
        out.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, 24000)?;
        let stream = writer.AddStream(&out)?;
        let inp = MFCreateMediaType()?;
        inp.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
        inp.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_PCM)?;
        inp.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
        inp.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, rate)?;
        inp.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, channels as u32)?;
        inp.SetUINT32(&MF_MT_AUDIO_BLOCK_ALIGNMENT, channels as u32 * 2)?;
        inp.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, rate * channels as u32 * 2)?;
        writer.SetInputMediaType(stream, &inp, None)?;
        writer.BeginWriting()?;

        let ch = channels as usize;
        let chunk_frames = rate as usize / 10;
        let total = pcm.len() / ch;
        let mut frame = 0usize;
        while frame < total {
            let n = chunk_frames.min(total - frame);
            let bytes = (n * ch * 2) as u32;
            let buf = MFCreateMemoryBuffer(bytes)?;
            let mut p = std::ptr::null_mut();
            buf.Lock(&mut p, None, None)?;
            let dst = std::slice::from_raw_parts_mut(p as *mut i16, n * ch);
            for (d, s) in dst.iter_mut().zip(&pcm[frame * ch..(frame + n) * ch]) {
                *d = (s.clamp(-1.0, 1.0) * 32767.0).round() as i16;
            }
            buf.Unlock()?;
            buf.SetCurrentLength(bytes)?;
            let sample = MFCreateSample()?;
            sample.AddBuffer(&buf)?;
            sample.SetSampleTime((frame as f64 / rate as f64 * 1e7) as i64)?;
            sample.SetSampleDuration((n as f64 / rate as f64 * 1e7) as i64)?;
            writer.WriteSample(stream, &sample)?;
            frame += n;
            progress(frame as f32 / total.max(1) as f32);
        }
        writer.Finalize()?;
    }
    Ok(())
}
