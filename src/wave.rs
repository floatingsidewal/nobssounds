//! The waveform overview, computed in the background while the file plays.

use std::path::Path;
use std::sync::{Arc, Mutex};

#[derive(Default)]
pub struct Wave {
    /// (min, max) of each block, across all channels.
    pub peaks: Vec<(f32, f32)>,
    /// Number of blocks the whole file will have (estimated until done).
    pub total: usize,
    pub done: bool,
}

pub const BLOCKS: u64 = 1600;

pub fn compute(path: &Path) -> Arc<Mutex<Wave>> {
    let w = Arc::new(Mutex::new(Wave::default()));
    let out = w.clone();
    let path = path.to_path_buf();
    let _ = std::thread::Builder::new().name("wave".into()).spawn(move || {
        let Ok(mut dec) = crate::decode::open(&path) else {
            out.lock().unwrap().done = true;
            return;
        };
        let info = dec.info().clone();
        let ch = info.channels.max(1) as usize;
        let frames = info.frames.unwrap_or(0);
        let block = if frames > 0 { (frames / BLOCKS).max(1) } else { (info.rate / 50).max(1) as u64 } as usize;
        out.lock().unwrap().total = if frames > 0 { frames.div_ceil(block as u64) as usize } else { 0 };
        let (mut lo, mut hi, mut n) = (0f32, 0f32, 0usize);
        let mut batch = Vec::new();
        while let Some(b) = dec.next_block() {
            for f in b.chunks_exact(ch) {
                for s in f {
                    lo = lo.min(*s);
                    hi = hi.max(*s);
                }
                n += 1;
                if n == block {
                    batch.push((lo, hi));
                    lo = 0.0;
                    hi = 0.0;
                    n = 0;
                }
            }
            if batch.len() >= 32 {
                let mut w = out.lock().unwrap();
                w.peaks.append(&mut batch);
                if w.total < w.peaks.len() {
                    w.total = w.peaks.len();
                }
            }
            if Arc::strong_count(&out) == 1 {
                return; // nobody is looking any more
            }
        }
        if n > 0 {
            batch.push((lo, hi));
        }
        let mut w = out.lock().unwrap();
        w.peaks.append(&mut batch);
        w.total = w.peaks.len();
        w.done = true;
    });
    w
}
