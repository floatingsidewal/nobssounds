//! Playback. A decode thread keeps about a second of audio buffered; the audio
//! callback only copies from that buffer, so slow disks or codecs never stall it.
//! If the default output device changes (headphones plugged in), playback moves.

use crate::decode::{self, Info};
use anyhow::Result;
use rodio::cpal::traits::{DeviceTrait, HostTrait};
use rodio::{ChannelCount, SampleRate, Source};
use std::collections::VecDeque;
use std::num::NonZero;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

struct Shared {
    buf: Mutex<VecDeque<f32>>,
    /// Frame index of the next frame the device will hear.
    pos: AtomicU64,
    eof: AtomicBool,
    /// Set when a seek is pending, so the feed stops playing stale samples.
    epoch: AtomicU64,
}

enum Cmd {
    Seek(f64),
    Stop,
}

/// The output device. Owned by the app and shared by every track.
pub struct Output {
    sink: rodio::MixerDeviceSink,
    device: String,
    failed: Arc<AtomicBool>,
    checked: Instant,
}

fn default_device_id() -> String {
    rodio::cpal::default_host()
        .default_output_device()
        .and_then(|d| d.id().ok())
        .map(|id| id.to_string())
        .unwrap_or_default()
}

impl Output {
    pub fn open() -> Result<Self> {
        let failed = Arc::new(AtomicBool::new(false));
        let f = failed.clone();
        let mut sink = rodio::DeviceSinkBuilder::from_default_device()?
            .with_error_callback(move |_| f.store(true, Relaxed))
            .open_sink_or_fallback()?;
        sink.log_on_drop(false);
        Ok(Output { sink, device: default_device_id(), failed, checked: Instant::now() })
    }

    /// True if the device went away or the default changed; call about once a second.
    fn stale(&mut self) -> bool {
        if self.failed.load(Relaxed) {
            return true;
        }
        if self.checked.elapsed() < Duration::from_millis(1000) {
            return false;
        }
        self.checked = Instant::now();
        let now = default_device_id();
        !now.is_empty() && now != self.device
    }
}

/// One open file.
pub struct Track {
    pub info: Info,
    shared: Arc<Shared>,
    tx: Sender<Cmd>,
    player: rodio::Player,
    volume: f32,
    paused: bool,
}

impl Track {
    pub fn open(path: &Path, out: &Output) -> Result<Self> {
        let dec = decode::open(path)?;
        let info = dec.info().clone();
        let shared = Arc::new(Shared {
            buf: Mutex::new(VecDeque::new()),
            pos: AtomicU64::new(0),
            eof: AtomicBool::new(false),
            epoch: AtomicU64::new(0),
        });
        let (tx, rx) = channel();
        let sh = shared.clone();
        std::thread::Builder::new().name("decode".into()).spawn(move || decode_loop(dec, sh, rx))?;
        let player = rodio::Player::connect_new(out.sink.mixer());
        player.pause();
        player.append(Feed::new(shared.clone(), &info));
        Ok(Track { info, shared, tx, player, volume: 1.0, paused: true })
    }

    pub fn play(&mut self) {
        if self.finished() {
            self.seek(0.0);
        }
        self.paused = false;
        self.player.play();
    }
    pub fn pause(&mut self) {
        self.paused = true;
        self.player.pause();
    }
    pub fn toggle(&mut self) {
        if self.paused { self.play() } else { self.pause() }
    }
    pub fn is_playing(&self) -> bool {
        !self.paused
    }
    pub fn seek(&mut self, secs: f64) {
        let d = self.duration().unwrap_or(f64::MAX);
        let secs = secs.clamp(0.0, (d - 0.05).max(0.0));
        self.shared.epoch.fetch_add(1, Relaxed);
        self.shared.pos.store((secs * self.info.rate as f64) as u64, Relaxed);
        let _ = self.tx.send(Cmd::Seek(secs));
    }
    pub fn position(&self) -> f64 {
        self.shared.pos.load(Relaxed) as f64 / self.info.rate.max(1) as f64
    }
    pub fn duration(&self) -> Option<f64> {
        self.info.duration()
    }
    /// The decoder hit the end and the device has played everything.
    pub fn finished(&self) -> bool {
        self.shared.eof.load(Relaxed) && self.shared.buf.lock().map(|b| b.is_empty()).unwrap_or(true)
    }
    pub fn set_volume(&mut self, v: f32) {
        self.volume = v;
        // Perceptual curve: the slider feels linear to the ear.
        self.player.set_volume(v * v);
    }

    /// Call every frame: moves playback to a new default device if needed.
    pub fn tick(&mut self, out: &mut Output) {
        if !out.stale() {
            return;
        }
        let Ok(new) = Output::open() else { return };
        *out = new;
        self.player = rodio::Player::connect_new(out.sink.mixer());
        self.player.set_volume(self.volume * self.volume);
        if self.paused {
            self.player.pause();
        }
        self.player.append(Feed::new(self.shared.clone(), &self.info));
    }
}

impl Drop for Track {
    fn drop(&mut self) {
        let _ = self.tx.send(Cmd::Stop);
        self.player.stop();
    }
}

fn decode_loop(mut dec: Box<dyn decode::Decoder>, sh: Arc<Shared>, rx: Receiver<Cmd>) {
    let info = dec.info().clone();
    let high = (info.rate as usize * info.channels.max(1) as usize).max(48000);
    loop {
        let cmd = if sh.eof.load(Relaxed) {
            match rx.recv() {
                Ok(c) => Some(c),
                Err(_) => return,
            }
        } else if sh.buf.lock().unwrap().len() >= high {
            match rx.recv_timeout(Duration::from_millis(15)) {
                Ok(c) => Some(c),
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => continue,
                Err(_) => return,
            }
        } else {
            rx.try_recv().ok()
        };
        match cmd {
            Some(Cmd::Stop) => return,
            Some(Cmd::Seek(mut secs)) => {
                // Collapse a burst of seeks (dragging the playhead) into the last one.
                while let Ok(c) = rx.try_recv() {
                    match c {
                        Cmd::Seek(s) => secs = s,
                        Cmd::Stop => return,
                    }
                }
                let frame = dec.seek(secs).unwrap_or(0);
                let mut b = sh.buf.lock().unwrap();
                b.clear();
                sh.pos.store(frame, Relaxed);
                sh.eof.store(false, Relaxed);
                sh.epoch.fetch_add(1, Relaxed);
                continue;
            }
            None => {}
        }
        match dec.next_block() {
            Some(v) => sh.buf.lock().unwrap().extend(v),
            None => sh.eof.store(true, Relaxed),
        }
    }
}

/// The source the audio device pulls from. It never ends: past the end of the
/// file (or if the decoder falls behind) it plays silence.
struct Feed {
    sh: Arc<Shared>,
    cache: Vec<f32>,
    idx: usize,
    epoch: u64,
    ch: ChannelCount,
    rate: SampleRate,
}

impl Feed {
    fn new(sh: Arc<Shared>, info: &Info) -> Self {
        Feed {
            epoch: sh.epoch.load(Relaxed),
            sh,
            cache: Vec::with_capacity(1024),
            idx: 0,
            ch: NonZero::new(info.channels.max(1)).unwrap(),
            rate: NonZero::new(info.rate.max(1)).unwrap(),
        }
    }
}

impl Iterator for Feed {
    type Item = f32;
    fn next(&mut self) -> Option<f32> {
        if self.idx >= self.cache.len() {
            let ch = self.ch.get() as usize;
            self.cache.clear();
            self.idx = 0;
            self.epoch = self.sh.epoch.load(Relaxed);
            if let Ok(mut b) = self.sh.buf.lock() {
                let n = (b.len().min(512 * ch) / ch) * ch;
                self.cache.extend(b.drain(..n));
                if n > 0 {
                    self.sh.pos.fetch_add((n / ch) as u64, Relaxed);
                }
            }
            if self.cache.is_empty() {
                self.cache.resize(ch, 0.0);
            }
        } else if self.sh.epoch.load(Relaxed) != self.epoch {
            // A seek happened: drop what's left of the old position.
            self.idx = self.cache.len() - (self.cache.len() - self.idx) % self.ch.get() as usize;
            if self.idx >= self.cache.len() {
                return self.next();
            }
        }
        let s = self.cache[self.idx];
        self.idx += 1;
        Some(s)
    }
}

impl Source for Feed {
    fn current_span_len(&self) -> Option<usize> {
        None
    }
    fn channels(&self) -> ChannelCount {
        self.ch
    }
    fn sample_rate(&self) -> SampleRate {
        self.rate
    }
    fn total_duration(&self) -> Option<Duration> {
        None
    }
}
