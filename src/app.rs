//! The window: what's playing, a waveform to click on, play/pause, and one row
//! of export buttons. Nothing else.

use crate::export::{self, Fmt};
use crate::formats::{self, fmt_time};
use crate::player::{Output, Track};
use crate::wave::Wave;
use eframe::egui::{
    self, Align, Color32, CornerRadius, FontFamily, FontId, Key, Layout, Margin, Pos2, Rect, Response, Sense,
    Stroke, Ui, Vec2, pos2, vec2,
};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const BG: Color32 = Color32::from_rgb(17, 18, 23);
const SURF: Color32 = Color32::from_rgb(31, 33, 41);
const SURF2: Color32 = Color32::from_rgb(43, 46, 57);
const LINE: Color32 = Color32::from_rgb(46, 49, 60);
const TEXT: Color32 = Color32::from_rgb(234, 235, 241);
const DIM: Color32 = Color32::from_rgb(146, 150, 165);
const WAVE: Color32 = Color32::from_rgb(70, 74, 90);
/// NoBSSounds orange (assets/brand/BRAND.md).
const ACCENT: Color32 = Color32::from_rgb(245, 161, 59);
/// Brand ink, for glyphs drawn on the accent.
const INK: Color32 = Color32::from_rgb(17, 20, 28);
const OK: Color32 = Color32::from_rgb(72, 210, 150);
const DANGER: Color32 = Color32::from_rgb(255, 110, 110);

pub fn run(path: Option<PathBuf>) -> eframe::Result<()> {
    let (icon, iw, ih) = crate::appicon::rgba(false);
    let opts = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("NoBSSounds")
            .with_inner_size([560.0, 252.0])
            .with_min_inner_size([440.0, 252.0])
            .with_icon(Arc::new(egui::IconData { rgba: icon, width: iw, height: ih }))
            .with_drag_and_drop(true),
        ..Default::default()
    };
    eframe::run_native("NoBSSounds", opts, Box::new(move |cc| Ok(Box::new(App::new(cc, path)))))
}

struct Job {
    fmt: Fmt,
    dest: PathBuf,
    progress: Arc<AtomicU32>,
    result: Arc<Mutex<Option<Result<(), String>>>>,
}

struct Status {
    text: String,
    reveal: Option<PathBuf>,
    error: bool,
    at: Instant,
}

struct App {
    ctx: egui::Context,
    out: Option<Output>,
    track: Option<Track>,
    path: Option<PathBuf>,
    wave: Option<Arc<Mutex<Wave>>>,
    error: Option<String>,
    volume: f32,
    looping: bool,
    jobs: Vec<Job>,
    ask: Option<(Fmt, PathBuf)>,
    status: Option<Status>,
    rx: Receiver<PathBuf>,
    was_playing_before_scrub: Option<bool>,
    mark: Option<egui::TextureHandle>,
}

impl App {
    fn new(cc: &eframe::CreationContext, path: Option<PathBuf>) -> App {
        setup_style(&cc.egui_ctx);
        let (tx, rx) = channel();
        let c = cc.egui_ctx.clone();
        crate::single::listen(tx, move || {
            c.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            c.send_viewport_cmd(egui::ViewportCommand::Focus);
            c.request_repaint();
        });
        let (volume, looping) = load_settings();
        let mut app = App {
            ctx: cc.egui_ctx.clone(),
            out: None,
            track: None,
            path: None,
            wave: None,
            error: None,
            volume,
            looping,
            jobs: Vec::new(),
            ask: None,
            status: None,
            rx,
            was_playing_before_scrub: None,
            mark: None,
        };
        if let Some(p) = path {
            app.open(&p);
        }
        app
    }

    fn open(&mut self, p: &Path) {
        self.track = None; // stop the old one first
        self.ask = None;
        self.path = Some(p.to_path_buf());
        self.wave = None;
        self.error = None;
        if self.out.is_none() {
            match Output::open() {
                Ok(o) => self.out = Some(o),
                Err(e) => {
                    self.error = Some(format!("No audio output: {e}"));
                    return;
                }
            }
        }
        match Track::open(p, self.out.as_ref().unwrap()) {
            Ok(mut t) => {
                t.set_volume(self.volume);
                t.play();
                self.track = Some(t);
                self.wave = Some(crate::wave::compute(p));
            }
            Err(e) => self.error = Some(format!("Can't play this file: {e}")),
        }
        let name = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        self.ctx.send_viewport_cmd(egui::ViewportCommand::Title(format!("{name} - NoBSSounds")));
    }

    fn step(&mut self, d: isize) {
        let Some(p) = self.path.clone() else { return };
        let list = formats::siblings(&p);
        if list.is_empty() {
            return;
        }
        let i = list.iter().position(|x| x == &p).unwrap_or(0) as isize;
        let n = list.len() as isize;
        let next = list[((i + d) % n + n) as usize % n as usize].clone();
        if next != p {
            self.open(&next);
        }
    }

    fn pick(&mut self) {
        let mut dlg = rfd::FileDialog::new().add_filter("Sounds", formats::READ_EXTS);
        if let Some(d) = self.path.as_ref().and_then(|p| p.parent()) {
            dlg = dlg.set_directory(d);
        }
        if let Some(p) = dlg.pick_file() {
            self.open(&p);
        }
    }

    fn start_export(&mut self, fmt: Fmt, overwrite_ok: bool, keep_both: bool) {
        let Some(src) = self.path.clone() else { return };
        let mut dest = export::target(&src, fmt);
        if dest.exists() && !overwrite_ok {
            if keep_both {
                dest = formats::free_name(&dest);
            } else {
                self.ask = Some((fmt, dest));
                return;
            }
        }
        self.ask = None;
        let progress = Arc::new(AtomicU32::new(0));
        let result = Arc::new(Mutex::new(None));
        let (p2, r2, d2, ctx) = (progress.clone(), result.clone(), dest.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let mut last = Instant::now();
            let r = export::export(&src, fmt, &d2, &mut |f| {
                p2.store(f.to_bits(), Relaxed);
                if last.elapsed() > Duration::from_millis(50) {
                    last = Instant::now();
                    ctx.request_repaint();
                }
            });
            *r2.lock().unwrap() = Some(r.map_err(|e| e.to_string()));
            ctx.request_repaint();
        });
        self.jobs.push(Job { fmt, dest, progress, result });
    }

    fn poll(&mut self) {
        while let Ok(p) = self.rx.try_recv() {
            self.open(&p);
        }
        let mut finished = Vec::new();
        self.jobs.retain(|j| {
            if let Some(r) = j.result.lock().unwrap().take() {
                finished.push((j.dest.clone(), r));
                false
            } else {
                true
            }
        });
        for (dest, r) in finished {
            let name = dest.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            self.status = Some(match r {
                Ok(()) => Status { text: format!("Saved {name}"), reveal: Some(dest), error: false, at: Instant::now() },
                Err(e) => Status { text: format!("Export failed: {e}"), reveal: None, error: true, at: Instant::now() },
            });
        }
        if let (Some(t), Some(out)) = (self.track.as_mut(), self.out.as_mut()) {
            t.tick(out);
            if t.is_playing() && t.finished() {
                if self.looping {
                    t.seek(0.0);
                } else {
                    t.pause();
                    t.seek(0.0);
                }
            }
        }
    }

    fn keys(&mut self) {
        let (space, left, right, up, down, home, pgup, pgdn, open, lp) = self.ctx.input_mut(|i| {
            let ctrl = i.modifiers.command;
            (
                i.consume_key(egui::Modifiers::NONE, Key::Space),
                if ctrl { false } else { i.key_pressed(Key::ArrowLeft) },
                if ctrl { false } else { i.key_pressed(Key::ArrowRight) },
                i.key_pressed(Key::ArrowUp),
                i.key_pressed(Key::ArrowDown),
                i.key_pressed(Key::Home),
                i.key_pressed(Key::PageUp) || (ctrl && i.key_pressed(Key::ArrowLeft)),
                i.key_pressed(Key::PageDown) || (ctrl && i.key_pressed(Key::ArrowRight)),
                ctrl && i.key_pressed(Key::O),
                i.key_pressed(Key::L) && !ctrl,
            )
        });
        let shift = self.ctx.input(|i| i.modifiers.shift);
        let jump = if shift { 30.0 } else { 5.0 };
        if let Some(t) = self.track.as_mut() {
            if space {
                t.toggle();
            }
            if left {
                let p = t.position();
                t.seek(p - jump);
            }
            if right {
                let p = t.position();
                t.seek(p + jump);
            }
            if home {
                t.seek(0.0);
            }
        }
        if up || down {
            self.volume = (self.volume + if up { 0.05 } else { -0.05 }).clamp(0.0, 1.0);
            if let Some(t) = self.track.as_mut() {
                t.set_volume(self.volume);
            }
            save_settings(self.volume, self.looping);
        }
        if lp {
            self.looping = !self.looping;
            save_settings(self.volume, self.looping);
        }
        if pgup {
            self.step(-1);
        }
        if pgdn {
            self.step(1);
        }
        if open {
            self.pick();
        }
    }

    fn drops(&mut self) {
        let dropped: Vec<PathBuf> = self
            .ctx
            .input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).filter(|p| !p.as_os_str().is_empty()).collect());
        if let Some(p) = dropped.into_iter().next() {
            self.open(&p);
        }
    }

    // ------------------------------------------------------------------ UI

    fn header(&mut self, ui: &mut Ui) {
        let Some(path) = self.path.clone() else { return };
        let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            let w = ui.available_width() - 40.0;
            ui.allocate_ui_with_layout(vec2(w, 40.0), Layout::top_down(Align::Min), |ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                let title = self.track.as_ref().and_then(|t| t.info.title.clone()).unwrap_or(name.clone());
                ui.add(egui::Label::new(egui::RichText::new(title).font(bold(16.0)).color(TEXT)).truncate());
                let mut sub = Vec::new();
                if let Some(t) = &self.track {
                    let i = &t.info;
                    if let Some(a) = &i.artist {
                        sub.push(a.clone());
                    }
                    if i.title.is_some() {
                        sub.push(name.clone());
                    }
                    sub.push(i.codec.clone());
                    sub.push(format!("{} kHz", trim_khz(i.rate)));
                    sub.push(match i.channels {
                        1 => "mono".into(),
                        2 => "stereo".into(),
                        n => format!("{n} ch"),
                    });
                    if let Some(b) = i.bits {
                        sub.push(format!("{b}-bit"));
                    }
                    if let Ok(m) = std::fs::metadata(&path) {
                        sub.push(size(m.len()));
                    }
                }
                ui.add(egui::Label::new(egui::RichText::new(sub.join("  ·  ")).size(12.0).color(DIM)).truncate());
            });
            ui.with_layout(Layout::right_to_left(Align::Min), |ui| self.menu(ui));
        });
    }

    fn menu(&mut self, ui: &mut Ui) {
        let r = icon_button(ui, 30.0, Icon::More, true, false);
        egui::Popup::menu(&r).show(|ui| {
            ui.set_min_width(220.0);
            if ui.button("Open…   Ctrl+O").clicked() {
                self.pick();
            }
            if let Some(p) = self.path.clone() {
                if ui.button("Show in folder").clicked() {
                    reveal(&p);
                }
            }
            ui.separator();
            #[cfg(any(windows, target_os = "macos"))]
            {
                if ui.button("Register locally (default player + Peek preview)").clicked() {
                    self.status = Some(match crate::register::register() {
                        Ok(m) => Status { text: m, reveal: None, error: false, at: Instant::now() },
                        Err(e) => Status { text: format!("Register failed: {e}"), reveal: None, error: true, at: Instant::now() },
                    });
                }
                if ui.button("Unregister").clicked() {
                    self.status = Some(match crate::register::unregister() {
                        Ok(m) => Status { text: m, reveal: None, error: false, at: Instant::now() },
                        Err(e) => Status { text: format!("Unregister failed: {e}"), reveal: None, error: true, at: Instant::now() },
                    });
                }
                ui.separator();
            }
            ui.label(
                egui::RichText::new(format!(
                    "NoBSSounds {}\nSpace play/pause · ←/→ 5 s (Shift 30 s)\n↑/↓ volume · PgUp/PgDn previous/next file · L loop",
                    env!("CARGO_PKG_VERSION")
                ))
                .size(11.5)
                .color(DIM),
            );
        });
    }

    fn waveform(&mut self, ui: &mut Ui) {
        let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 64.0), Sense::click_and_drag());
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, CornerRadius::same(8), SURF);
        let Some(t) = self.track.as_mut() else { return };
        let dur = t.duration().unwrap_or(0.0);
        let inner = rect.shrink2(vec2(8.0, 6.0));
        let frac = if dur > 0.0 { (t.position() / dur).clamp(0.0, 1.0) as f32 } else { 0.0 };
        let play_x = inner.left() + inner.width() * frac;
        let mid = inner.center().y;
        let h = inner.height() / 2.0;
        let mut drew = false;
        if let Some(w) = &self.wave {
            let w = w.lock().unwrap();
            let total = w.total.max(w.peaks.len());
            if total > 0 && !w.peaks.is_empty() {
                drew = true;
                let cols = inner.width().max(1.0) as usize;
                let step = 2usize; // a bar every 2 px
                let mut x = 0;
                while x < cols {
                    let a = x * total / cols;
                    let b = ((x + step) * total / cols).max(a + 1);
                    if a >= w.peaks.len() {
                        break;
                    }
                    let (mut lo, mut hi) = (0f32, 0f32);
                    for p in &w.peaks[a..b.min(w.peaks.len())] {
                        lo = lo.min(p.0);
                        hi = hi.max(p.1);
                    }
                    let px = inner.left() + x as f32 + 0.5;
                    let col = if px <= play_x { ACCENT } else { WAVE };
                    let top = mid - hi.clamp(0.0, 1.0) * h;
                    let bot = mid - lo.clamp(-1.0, 0.0) * h;
                    painter.line_segment([pos2(px, top.min(mid - 0.5)), pos2(px, bot.max(mid + 0.5))], Stroke::new(1.2, col));
                    x += step;
                }
            }
        }
        if !drew {
            painter.line_segment([pos2(inner.left(), mid), pos2(inner.right(), mid)], Stroke::new(1.0, WAVE));
            painter.line_segment([pos2(inner.left(), mid), pos2(play_x, mid)], Stroke::new(2.0, ACCENT));
        }
        painter.line_segment([pos2(play_x, rect.top() + 3.0), pos2(play_x, rect.bottom() - 3.0)], Stroke::new(2.0, TEXT));

        let to_secs = |x: f32| ((x - inner.left()) / inner.width()).clamp(0.0, 1.0) as f64 * dur;
        if dur > 0.0 {
            if let Some(hp) = resp.hover_pos() {
                painter.line_segment([pos2(hp.x, rect.top() + 3.0), pos2(hp.x, rect.bottom() - 3.0)], Stroke::new(1.0, DIM));
                let txt = fmt_time(to_secs(hp.x));
                let galley = painter.layout_no_wrap(txt, FontId::proportional(11.5), TEXT);
                let x = (hp.x + 6.0).min(rect.right() - galley.size().x - 4.0);
                let r = Rect::from_min_size(pos2(x - 3.0, rect.top() + 2.0), galley.size() + vec2(6.0, 2.0));
                painter.rect_filled(r, CornerRadius::same(4), BG);
                painter.galley(pos2(x, rect.top() + 3.0), galley, TEXT);
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            if resp.drag_started() {
                self.was_playing_before_scrub = Some(t.is_playing());
            }
            if let Some(p) = resp.interact_pointer_pos() {
                if resp.dragged() || resp.clicked() || resp.drag_started() {
                    t.seek(to_secs(p.x));
                }
            }
            if resp.drag_stopped() {
                self.was_playing_before_scrub = None;
            }
        }
    }

    fn transport(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            let has = self.track.is_some();
            let many = self.path.as_ref().map(|p| formats::siblings(p).len() > 1).unwrap_or(false);
            if icon_button(ui, 34.0, Icon::Prev, many, false).on_hover_text("Previous file (PgUp)").clicked() {
                self.step(-1);
            }
            let playing = self.track.as_ref().map(|t| t.is_playing()).unwrap_or(false);
            let r = icon_button(ui, 44.0, if playing { Icon::Pause } else { Icon::Play }, has, true);
            if r.clicked() {
                if let Some(t) = self.track.as_mut() {
                    t.toggle();
                }
            }
            if icon_button(ui, 34.0, Icon::Next, many, false).on_hover_text("Next file (PgDn)").clicked() {
                self.step(1);
            }
            ui.add_space(8.0);
            if let Some(t) = &self.track {
                let pos = fmt_time(t.position());
                let dur = t.duration().map(fmt_time).unwrap_or_else(|| "--:--".into());
                ui.label(egui::RichText::new(format!("{pos} / {dur}")).font(FontId::monospace(13.0)).color(TEXT));
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().slider_width = 86.0;
                let r = ui.add(egui::Slider::new(&mut self.volume, 0.0..=1.0).show_value(false));
                if r.changed() {
                    if let Some(t) = self.track.as_mut() {
                        t.set_volume(self.volume);
                    }
                }
                if r.drag_stopped() || r.clicked() {
                    save_settings(self.volume, self.looping);
                }
                let icon = if self.volume <= 0.001 { Icon::Mute } else { Icon::Speaker };
                if icon_button(ui, 28.0, icon, true, false).on_hover_text("Mute").clicked() {
                    self.volume = if self.volume > 0.0 { 0.0 } else { 0.8 };
                    if let Some(t) = self.track.as_mut() {
                        t.set_volume(self.volume);
                    }
                    save_settings(self.volume, self.looping);
                }
                ui.add_space(6.0);
                let lr = icon_button(ui, 28.0, Icon::Loop, true, self.looping)
                    .on_hover_text(if self.looping { "Loop is on (L)" } else { "Loop is off (L)" });
                if lr.clicked() {
                    self.looping = !self.looping;
                    save_settings(self.volume, self.looping);
                }
            });
        });
    }

    fn export_row(&mut self, ui: &mut Ui) {
        let Some(src) = self.path.clone() else { return };
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            if let Some((fmt, dest)) = self.ask.clone() {
                let name = dest.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                ui.label(egui::RichText::new(format!("{name} already exists.")).color(TEXT));
                if ui.add(egui::Button::new(egui::RichText::new("Overwrite").color(Color32::WHITE)).fill(DANGER.gamma_multiply(0.8))).clicked() {
                    self.start_export(fmt, true, false);
                }
                if ui.button("Keep both").clicked() {
                    self.start_export(fmt, false, true);
                }
                if ui.button("Cancel").clicked() {
                    self.ask = None;
                }
                return;
            }
            ui.label(egui::RichText::new("Save as").color(DIM));
            for &fmt in Fmt::ALL {
                let running = self.jobs.iter().find(|j| j.fmt == fmt);
                let same = export::same_format(&src, fmt);
                let text = match running {
                    Some(j) => format!("{:>3.0}%", f32::from_bits(j.progress.load(Relaxed)) * 100.0),
                    None => fmt.label().to_string(),
                };
                let b = egui::Button::new(egui::RichText::new(text).font(bold(13.0))).min_size(vec2(54.0, 28.0));
                let r = ui
                    .add_enabled(!same && running.is_none() && self.track.is_some(), b)
                    .on_hover_text(format!("{}\nSaved next to the original", fmt.hint()));
                if r.clicked() {
                    self.start_export(fmt, false, false);
                }
            }
            if let Some(s) = &self.status {
                if s.at.elapsed() < Duration::from_secs(if s.error { 12 } else { 8 }) {
                    ui.add_space(4.0);
                    let col = if s.error { DANGER } else { OK };
                    let r = ui.add(
                        egui::Label::new(egui::RichText::new(&s.text).size(12.0).color(col))
                            .truncate()
                            .sense(Sense::click()),
                    );
                    if let Some(p) = &s.reveal {
                        if r.on_hover_text("Show in folder").clicked() {
                            reveal(p);
                        }
                    }
                    ui.ctx().request_repaint_after(Duration::from_millis(500));
                }
            }
        });
    }

    fn empty(&mut self, ui: &mut Ui) {
        let mark = self
            .mark
            .get_or_insert_with(|| {
                let (px, w, h) = crate::appicon::rgba(true);
                let img = egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &px);
                ui.ctx().load_texture("mark", img, egui::TextureOptions::LINEAR)
            })
            .clone();
        ui.vertical_centered(|ui| {
            ui.add_space(4.0);
            ui.add(egui::Image::new(&mark).fit_to_exact_size(vec2(84.0, 84.0)));
            ui.add_space(6.0);
            ui.label(egui::RichText::new("Drop a sound file here").font(bold(17.0)).color(TEXT));
            ui.add_space(4.0);
            ui.label(egui::RichText::new("MP3, WAV, FLAC, OGG, Opus, M4A, AAC, AIFF, WMA and more").size(12.5).color(DIM));
            ui.add_space(8.0);
            if ui.add(egui::Button::new("Open a file…").min_size(vec2(130.0, 30.0))).clicked() {
                self.pick();
            }
        });
    }

    /// Test hook: NBS_SNAPSHOT=<file.png> captures the window once it settles, then quits.
    fn snapshot(&mut self) {
        let Ok(out) = std::env::var("NBS_SNAPSHOT") else { return };
        let frame = self.ctx.cumulative_frame_nr();
        if frame == 20 {
            // NBS_SNAPSHOT_SETUP picks a state to show: ask (overwrite prompt) or saved.
            let setup = std::env::var("NBS_SNAPSHOT_SETUP").unwrap_or_default();
            if let Some(p) = self.path.clone() {
                if setup == "ask" {
                    self.ask = Some((Fmt::Flac, export::target(&p, Fmt::Flac)));
                }
                if setup == "saved" {
                    let dest = export::target(&p, Fmt::Flac);
                    let text = format!("Saved {}", dest.file_name().unwrap_or_default().to_string_lossy());
                    self.status = Some(Status { text, reveal: Some(dest), error: false, at: Instant::now() });
                }
            }
        }
        if frame == 90 {
            let c2 = self.ctx.clone();
            self.ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::ScreenshotCallback::new(move |img| {
                let [w, h] = img.size;
                let bytes: Vec<u8> = img.pixels.iter().flat_map(|c| c.to_array()).collect();
                if let Ok(f) = std::fs::File::create(&out) {
                    let mut enc = png::Encoder::new(std::io::BufWriter::new(f), w as u32, h as u32);
                    enc.set_color(png::ColorType::Rgba);
                    enc.set_depth(png::BitDepth::Eight);
                    if let Ok(mut wr) = enc.write_header() {
                        let _ = wr.write_image_data(&bytes);
                    }
                }
                c2.send_viewport_cmd(egui::ViewportCommand::Close);
                c2.request_repaint();
            })));
        }
        if frame > 600 {
            self.ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        self.ctx.request_repaint();
    }
}

impl eframe::App for App {
    fn ui(&mut self, root: &mut Ui, _frame: &mut eframe::Frame) {
        self.poll();
        self.drops();
        self.keys();
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(BG).inner_margin(Margin::symmetric(16, 14)))
            .show(root, |ui| {
                if self.path.is_none() {
                    self.empty(ui);
                    return;
                }
                self.header(ui);
                ui.add_space(4.0);
                if let Some(e) = &self.error {
                    ui.add_space(10.0);
                    ui.label(egui::RichText::new(e).color(DANGER));
                    ui.add_space(10.0);
                } else {
                    self.waveform(ui);
                }
                ui.add_space(2.0);
                self.transport(ui);
                let r = ui.available_rect_before_wrap();
                ui.painter().line_segment([pos2(r.left(), r.top() + 2.0), pos2(r.right(), r.top() + 2.0)], Stroke::new(1.0, LINE));
                ui.add_space(8.0);
                self.export_row(ui);
            });
        let busy = self.track.as_ref().map(|t| t.is_playing()).unwrap_or(false) || !self.jobs.is_empty();
        let waving = self.wave.as_ref().map(|w| !w.lock().unwrap().done).unwrap_or(false);
        if busy || waving {
            self.ctx.request_repaint_after(Duration::from_millis(33));
        } else {
            // keep watching for the default audio device changing
            self.ctx.request_repaint_after(Duration::from_millis(1000));
        }
        self.snapshot();
    }
}

impl Drop for App {
    fn drop(&mut self) {
        save_settings(self.volume, self.looping);
    }
}

// ------------------------------------------------------------------ widgets

#[derive(Clone, Copy, PartialEq)]
enum Icon {
    Play,
    Pause,
    Prev,
    Next,
    Loop,
    Speaker,
    Mute,
    More,
}

/// A round icon button drawn with shapes (crisp at any scale, no icon font).
fn icon_button(ui: &mut Ui, d: f32, icon: Icon, enabled: bool, strong: bool) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(d), if enabled { Sense::click() } else { Sense::hover() });
    let p = ui.painter_at(rect.expand(1.0));
    let c = rect.center();
    let hovered = enabled && resp.hovered();
    let primary = matches!(icon, Icon::Play | Icon::Pause);
    let (bg, fg) = if primary {
        (if hovered { Color32::from_rgb(250, 182, 98) } else { ACCENT }, INK)
    } else if strong {
        (if hovered { Color32::from_rgb(250, 182, 98) } else { ACCENT }, INK)
    } else {
        (if hovered { SURF2 } else { Color32::TRANSPARENT }, if enabled { TEXT } else { DIM.gamma_multiply(0.5) })
    };
    let bg = if enabled || !primary { bg } else { SURF2 };
    p.circle_filled(c, d / 2.0, bg);
    let s = d * 0.18;
    let tri = |cx: f32, w: f32, dir: f32| -> Vec<Pos2> {
        vec![pos2(cx - w * dir, c.y - w * 1.1), pos2(cx + w * dir, c.y), pos2(cx - w * dir, c.y + w * 1.1)]
    };
    let fill = |pts: Vec<Pos2>| egui::Shape::convex_polygon(pts, fg, Stroke::NONE);
    match icon {
        Icon::Play => {
            p.add(fill(tri(c.x + s * 0.25, s * 1.05, 1.0)));
        }
        Icon::Pause => {
            for dx in [-s * 0.55, s * 0.55] {
                p.rect_filled(Rect::from_center_size(pos2(c.x + dx, c.y), vec2(s * 0.6, s * 2.1)), CornerRadius::same(1), fg);
            }
        }
        Icon::Prev | Icon::Next => {
            let dir = if icon == Icon::Next { 1.0 } else { -1.0 };
            p.add(fill(tri(c.x - s * 0.25 * dir, s * 0.8, dir)));
            p.rect_filled(Rect::from_center_size(pos2(c.x + s * 0.85 * dir, c.y), vec2(s * 0.35, s * 1.8)), CornerRadius::ZERO, fg);
        }
        Icon::Loop => {
            let r = s * 1.05;
            let st = Stroke::new(1.6, fg);
            let n = 20;
            let arc = |a0: f32, a1: f32| -> Vec<Pos2> {
                (0..=n).map(|i| {
                    let a = a0 + (a1 - a0) * i as f32 / n as f32;
                    pos2(c.x + r * a.cos(), c.y + r * a.sin())
                }).collect()
            };
            let a = arc(0.35, std::f32::consts::PI - 0.35);
            let b = arc(std::f32::consts::PI + 0.35, 2.0 * std::f32::consts::PI - 0.35);
            let (ea, eb) = (*a.last().unwrap(), *b.last().unwrap());
            p.add(egui::Shape::line(a, st));
            p.add(egui::Shape::line(b, st));
            let h = s * 0.45;
            p.add(fill(vec![pos2(ea.x - h, ea.y - h * 0.2), pos2(ea.x + h, ea.y - h * 0.2), pos2(ea.x, ea.y + h * 0.9)]));
            p.add(fill(vec![pos2(eb.x - h, eb.y + h * 0.2), pos2(eb.x + h, eb.y + h * 0.2), pos2(eb.x, eb.y - h * 0.9)]));
        }
        Icon::Speaker | Icon::Mute => {
            let x = c.x - s * 0.5;
            p.add(fill(vec![
                pos2(x - s * 0.8, c.y - s * 0.4),
                pos2(x - s * 0.2, c.y - s * 0.4),
                pos2(x + s * 0.4, c.y - s * 0.95),
                pos2(x + s * 0.4, c.y + s * 0.95),
                pos2(x - s * 0.2, c.y + s * 0.4),
                pos2(x - s * 0.8, c.y + s * 0.4),
            ]));
            let st = Stroke::new(1.5, fg);
            if icon == Icon::Mute {
                let o = pos2(c.x + s * 0.65, c.y);
                let k = s * 0.4;
                p.line_segment([pos2(o.x - k, o.y - k), pos2(o.x + k, o.y + k)], st);
                p.line_segment([pos2(o.x - k, o.y + k), pos2(o.x + k, o.y - k)], st);
            } else {
                for (i, rr) in [s * 0.55, s * 1.05].iter().enumerate() {
                    let pts: Vec<Pos2> = (0..=12)
                        .map(|k| {
                            let a = -0.8 + 1.6 * k as f32 / 12.0;
                            pos2(x + s * 0.4 + rr * a.cos(), c.y + rr * a.sin())
                        })
                        .collect();
                    let _ = i;
                    p.add(egui::Shape::line(pts, st));
                }
            }
        }
        Icon::More => {
            for dx in [-s * 0.9, 0.0, s * 0.9] {
                p.circle_filled(pos2(c.x + dx, c.y), d * 0.055, fg);
            }
        }
    }
    resp
}

// ------------------------------------------------------------------ helpers

fn trim_khz(rate: u32) -> String {
    let k = rate as f64 / 1000.0;
    if (k - k.round()).abs() < 0.01 { format!("{}", k.round()) } else { format!("{k:.1}") }
}

fn size(b: u64) -> String {
    if b >= 1 << 30 {
        format!("{:.1} GB", b as f64 / (1u64 << 30) as f64)
    } else if b >= 1 << 20 {
        format!("{:.1} MB", b as f64 / (1u64 << 20) as f64)
    } else {
        format!("{} KB", (b / 1024).max(1))
    }
}

fn reveal(p: &Path) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let _ = std::process::Command::new("explorer.exe")
            .raw_arg(format!("/select,\"{}\"", p.display()))
            .spawn();
    }
    #[cfg(target_os = "macos")]
    {
        let _ = std::process::Command::new("open").arg("-R").arg(p).spawn();
    }
}

fn settings_path() -> Option<PathBuf> {
    let base = std::env::var_os("APPDATA").or_else(|| std::env::var_os("HOME"))?;
    Some(PathBuf::from(base).join("NoBSSounds").join("settings.txt"))
}

fn load_settings() -> (f32, bool) {
    let s = settings_path().and_then(|p| std::fs::read_to_string(p).ok()).unwrap_or_default();
    let mut v = (0.8, false);
    for line in s.lines() {
        if let Some(x) = line.strip_prefix("volume=") {
            v.0 = x.trim().parse::<f32>().unwrap_or(0.8).clamp(0.0, 1.0);
        }
        if let Some(x) = line.strip_prefix("loop=") {
            v.1 = x.trim() == "1";
        }
    }
    v
}

fn save_settings(volume: f32, looping: bool) {
    if let Some(p) = settings_path() {
        if let Some(d) = p.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        let _ = std::fs::write(p, format!("volume={volume:.2}\nloop={}\n", looping as u8));
    }
}

fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("bold".into()))
}

fn setup_style(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    let ui_font = if cfg!(windows) { std::fs::read("C:\\Windows\\Fonts\\segoeui.ttf").ok() } else { None };
    let ui_bold = if cfg!(windows) { std::fs::read("C:\\Windows\\Fonts\\seguisb.ttf").ok() } else { None };
    if let Some(b) = ui_font {
        fonts.font_data.insert("ui".into(), Arc::new(egui::FontData::from_owned(b)));
        fonts.families.entry(FontFamily::Proportional).or_default().insert(0, "ui".into());
    }
    let mut fam = Vec::new();
    if let Some(b) = ui_bold {
        fonts.font_data.insert("ui-bold".into(), Arc::new(egui::FontData::from_owned(b)));
        fam.push("ui-bold".to_string());
    }
    fam.extend(fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default());
    fonts.families.insert(FontFamily::Name("bold".into()), fam);
    ctx.set_fonts(fonts);

    let mut v = egui::Visuals::dark();
    v.panel_fill = BG;
    v.window_fill = SURF;
    v.extreme_bg_color = BG;
    v.faint_bg_color = SURF;
    v.override_text_color = Some(TEXT);
    v.selection.bg_fill = ACCENT.gamma_multiply(0.7);
    v.selection.stroke = Stroke::new(1.0, ACCENT);
    v.hyperlink_color = ACCENT;
    v.window_stroke = Stroke::new(1.0, LINE);
    v.window_corner_radius = CornerRadius::same(12);
    v.menu_corner_radius = CornerRadius::same(10);
    v.slider_trailing_fill = true;
    let r = CornerRadius::same(8);
    v.widgets.noninteractive.corner_radius = r;
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, LINE);
    v.widgets.inactive.corner_radius = r;
    v.widgets.inactive.bg_fill = SURF;
    v.widgets.inactive.weak_bg_fill = SURF;
    v.widgets.inactive.bg_stroke = Stroke::NONE;
    v.widgets.hovered.corner_radius = r;
    v.widgets.hovered.bg_fill = SURF2;
    v.widgets.hovered.weak_bg_fill = SURF2;
    v.widgets.hovered.bg_stroke = Stroke::new(1.0, LINE);
    v.widgets.active.corner_radius = r;
    v.widgets.active.bg_fill = ACCENT;
    v.widgets.active.weak_bg_fill = ACCENT;
    v.widgets.open.corner_radius = r;
    ctx.set_theme(egui::Theme::Dark);
    ctx.all_styles_mut(|s| {
        s.visuals = v.clone();
        s.spacing.item_spacing = vec2(8.0, 6.0);
        s.spacing.button_padding = vec2(10.0, 5.0);
        s.spacing.interact_size.y = 26.0;
        use egui::TextStyle as T;
        s.text_styles.insert(T::Body, FontId::proportional(14.0));
        s.text_styles.insert(T::Button, FontId::proportional(13.5));
        s.text_styles.insert(T::Small, FontId::proportional(12.0));
    });
}
