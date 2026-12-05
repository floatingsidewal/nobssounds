//! The shell preview handler: what PowerToys Peek (spacebar) and the Explorer
//! preview pane show for a sound file. COM starts `nbs.exe -Embedding`; we serve
//! one preview and exit when the host lets go of it.
//!
//! The preview is a small player: a big play/pause button, the title, and a
//! waveform you can click to seek. It starts playing as soon as it opens.

use crate::decode::Info;
use crate::formats::fmt_time;
use crate::player::{Output, Track};
use crate::wave::Wave;
use std::cell::RefCell;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use tiny_skia::{Color, FillRule, Paint, PathBuilder, Pixmap, Rect as SkRect, Transform};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Ole::{IObjectWithSite, IObjectWithSite_Impl, IOleWindow, IOleWindow_Impl};
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture};
use windows::Win32::UI::Shell::PropertiesSystem::{IInitializeWithFile, IInitializeWithFile_Impl};
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

const CLSID: GUID = GUID::from_u128(0x6E0B5A1C_4F2D_4B8E_9C3A_2D7F1B5E8A41);
const TICK: usize = 1;
const WATCH: usize = 2;

thread_local! {
    static VIEW: RefCell<Option<View>> = const { RefCell::new(None) };
    static PARENT: RefCell<HWND> = const { RefCell::new(HWND(std::ptr::null_mut())) };
}

/// Debug log for the preview server. COM starts it with no console, so it
/// writes to %TEMP%\nbs-preview.log, but only if that file already exists.
pub fn log(msg: &str) {
    let p = std::env::temp_dir().join("nbs-preview.log");
    if p.exists() {
        use std::io::Write;
        if let Ok(mut f) = std::fs::OpenOptions::new().append(true).open(p) {
            let _ = writeln!(f, "{:?} {msg}", std::time::SystemTime::now());
        }
    }
}

pub fn serve() {
    log("serve start");
    std::panic::set_hook(Box::new(|i| log(&format!("PANIC {i}"))));
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let factory: IClassFactory = Factory.into();
        let Ok(cookie) = CoRegisterClassObject(&CLSID, &factory, CLSCTX_LOCAL_SERVER, REGCLS_SINGLEUSE) else {
            return;
        };
        // Quit if nobody asks for a preview soon, or if the host window goes away.
        let started = std::time::Instant::now();
        SetTimer(None, WATCH, 1000, None);
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            if msg.message == WM_TIMER && msg.hwnd.0.is_null() {
                let parent = PARENT.with(|p| *p.borrow());
                let alive = if parent.0.is_null() { started.elapsed().as_secs() < 30 } else { IsWindow(Some(parent)).as_bool() };
                if !alive {
                    break;
                }
                continue;
            }
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        VIEW.with(|v| v.borrow_mut().take());
        let _ = CoRevokeClassObject(cookie);
        CoUninitialize();
    }
    std::process::exit(0);
}

// Not agile: COM must call us on this STA thread, which owns the preview
// window and pumps its messages. (windows-rs objects are agile by default;
// then out-of-process calls arrive on RPC threads that have no message loop,
// and the preview window never paints.)
#[implement(IClassFactory, Agile = false)]
struct Factory;

impl IClassFactory_Impl for Factory_Impl {
    fn CreateInstance(&self, outer: Ref<IUnknown>, riid: *const GUID, ppv: *mut *mut core::ffi::c_void) -> Result<()> {
        if outer.is_some() {
            return Err(CLASS_E_NOAGGREGATION.into());
        }
        let unk: IUnknown = Preview { st: RefCell::new(State::default()) }.into();
        unsafe { unk.query(riid, ppv).ok() }
    }
    fn LockServer(&self, _lock: BOOL) -> Result<()> {
        Ok(())
    }
}

#[derive(Default)]
struct State {
    parent: HWND,
    rect: RECT,
    path: Option<PathBuf>,
    site: Option<IUnknown>,
    bg: Option<COLORREF>,
    fg: Option<COLORREF>,
}

#[implement(IPreviewHandler, IPreviewHandlerVisuals, IInitializeWithFile, IInitializeWithItem, IObjectWithSite, IOleWindow, Agile = false)]
struct Preview {
    st: RefCell<State>,
}

impl Drop for Preview {
    fn drop(&mut self) {
        VIEW.with(|v| v.borrow_mut().take());
        unsafe { PostQuitMessage(0) };
    }
}

impl IInitializeWithFile_Impl for Preview_Impl {
    fn Initialize(&self, path: &PCWSTR, _mode: u32) -> Result<()> {
        self.st.borrow_mut().path = Some(PathBuf::from(unsafe { path.to_string() }.map_err(|_| Error::from(E_INVALIDARG))?));
        Ok(())
    }
}

impl IInitializeWithItem_Impl for Preview_Impl {
    fn Initialize(&self, item: Ref<IShellItem>, _mode: u32) -> Result<()> {
        let item = item.ok()?;
        unsafe {
            let p = item.GetDisplayName(SIGDN_FILESYSPATH)?;
            let s = p.to_string();
            CoTaskMemFree(Some(p.0 as _));
            self.st.borrow_mut().path = Some(PathBuf::from(s.map_err(|_| Error::from(E_INVALIDARG))?));
        }
        Ok(())
    }
}

impl IObjectWithSite_Impl for Preview_Impl {
    fn SetSite(&self, site: Ref<IUnknown>) -> Result<()> {
        self.st.borrow_mut().site = site.cloned();
        Ok(())
    }
    fn GetSite(&self, riid: *const GUID, ppv: *mut *mut core::ffi::c_void) -> Result<()> {
        match &self.st.borrow().site {
            Some(s) => unsafe { s.query(riid, ppv).ok() },
            None => Err(E_FAIL.into()),
        }
    }
}

impl IOleWindow_Impl for Preview_Impl {
    fn GetWindow(&self) -> Result<HWND> {
        Ok(VIEW.with(|v| v.borrow().as_ref().map(|v| v.hwnd)).unwrap_or(self.st.borrow().parent))
    }
    fn ContextSensitiveHelp(&self, _enter: BOOL) -> Result<()> {
        Err(E_NOTIMPL.into())
    }
}

impl IPreviewHandlerVisuals_Impl for Preview_Impl {
    fn SetBackgroundColor(&self, color: COLORREF) -> Result<()> {
        self.st.borrow_mut().bg = Some(color);
        with_view(|v| v.bg = rgb_of(color));
        Ok(())
    }
    fn SetFont(&self, _font: *const LOGFONTW) -> Result<()> {
        Ok(())
    }
    fn SetTextColor(&self, color: COLORREF) -> Result<()> {
        self.st.borrow_mut().fg = Some(color);
        with_view(|v| v.fg = rgb_of(color));
        Ok(())
    }
}

impl IPreviewHandler_Impl for Preview_Impl {
    fn SetWindow(&self, hwnd: HWND, prc: *const RECT) -> Result<()> {
        let mut st = self.st.borrow_mut();
        st.parent = hwnd;
        if !prc.is_null() {
            st.rect = unsafe { *prc };
        }
        PARENT.with(|p| *p.borrow_mut() = hwnd);
        let r = st.rect;
        with_view(|v| unsafe {
            let _ = SetParent(v.hwnd, Some(hwnd));
            let _ = MoveWindow(v.hwnd, r.left, r.top, r.right - r.left, r.bottom - r.top, true);
        });
        Ok(())
    }

    fn SetRect(&self, prc: *const RECT) -> Result<()> {
        if prc.is_null() {
            return Err(E_INVALIDARG.into());
        }
        let r = unsafe { *prc };
        self.st.borrow_mut().rect = r;
        with_view(|v| unsafe {
            let _ = MoveWindow(v.hwnd, r.left, r.top, r.right - r.left, r.bottom - r.top, true);
        });
        Ok(())
    }

    fn DoPreview(&self) -> Result<()> {
        let st = self.st.borrow();
        let path = st.path.clone().ok_or_else(|| Error::from(E_FAIL))?;
        let frame: Option<IPreviewHandlerFrame> = st.site.as_ref().and_then(|s| s.cast().ok());
        VIEW.with(|v| v.borrow_mut().take());
        log(&format!("DoPreview {path:?}"));
        let hwnd = create_window(st.parent, st.rect).inspect_err(|e| log(&format!("create_window: {e}")))?;
        let dark = dark_mode();
        let mut view = View::new(hwnd, path, frame, dark);
        if let Some(c) = st.bg {
            view.bg = rgb_of(c);
        }
        if let Some(c) = st.fg {
            view.fg = rgb_of(c);
        }
        VIEW.with(|v| *v.borrow_mut() = Some(view));
        unsafe {
            SetTimer(Some(hwnd), TICK, 33, None);
            let _ = InvalidateRect(Some(hwnd), None, false);
        }
        Ok(())
    }

    fn Unload(&self) -> Result<()> {
        if let Some(v) = VIEW.with(|v| v.borrow_mut().take()) {
            unsafe {
                let _ = DestroyWindow(v.hwnd);
            }
        }
        self.st.borrow_mut().site = None;
        Ok(())
    }

    fn SetFocus(&self) -> Result<()> {
        with_view(|v| unsafe {
            let _ = windows::Win32::UI::Input::KeyboardAndMouse::SetFocus(Some(v.hwnd));
        });
        Ok(())
    }

    fn QueryFocus(&self) -> Result<HWND> {
        let h = unsafe { windows::Win32::UI::Input::KeyboardAndMouse::GetFocus() };
        if h.0.is_null() { Err(E_FAIL.into()) } else { Ok(h) }
    }

    fn TranslateAccelerator(&self, msg: *const MSG) -> Result<()> {
        let frame = VIEW.with(|v| v.borrow().as_ref().and_then(|v| v.frame.clone()));
        match frame {
            Some(f) => unsafe { f.TranslateAccelerator(msg) },
            None => Err(S_FALSE.into()),
        }
    }
}

fn with_view(f: impl FnOnce(&mut View)) {
    VIEW.with(|v| {
        if let Ok(mut b) = v.try_borrow_mut() {
            if let Some(v) = b.as_mut() {
                f(v);
            }
        }
    });
}

fn rgb_of(c: COLORREF) -> [u8; 3] {
    [(c.0 & 0xFF) as u8, (c.0 >> 8 & 0xFF) as u8, (c.0 >> 16 & 0xFF) as u8]
}

fn colorref([r, g, b]: [u8; 3]) -> COLORREF {
    COLORREF(r as u32 | (g as u32) << 8 | (b as u32) << 16)
}

fn dark_mode() -> bool {
    winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER)
        .open_subkey("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize")
        .and_then(|k| k.get_value::<u32, _>("AppsUseLightTheme"))
        .map(|v| v == 0)
        .unwrap_or(true)
}

fn create_window(parent: HWND, r: RECT) -> Result<HWND> {
    unsafe {
        let inst: HINSTANCE = GetModuleHandleW(None)?.into();
        let class = w!("NoBSSoundsPreview");
        let wc = WNDCLASSW {
            lpfnWndProc: Some(wndproc),
            hInstance: inst,
            lpszClassName: class,
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            ..Default::default()
        };
        RegisterClassW(&wc); // fails harmlessly if already registered
        CreateWindowExW(
            WINDOW_EX_STYLE::default(),
            class,
            w!(""),
            WS_CHILD | WS_VISIBLE | WS_CLIPSIBLINGS,
            r.left,
            r.top,
            r.right - r.left,
            r.bottom - r.top,
            Some(parent),
            None,
            Some(inst),
            None,
        )
    }
}

struct View {
    hwnd: HWND,
    out: Option<Output>,
    track: Option<Track>,
    info: Info,
    wave: Arc<Mutex<Wave>>,
    title: String,
    sub: String,
    err: Option<String>,
    frame: Option<IPreviewHandlerFrame>,
    bg: [u8; 3],
    fg: [u8; 3],
    dragging: bool,
    /// Layout from the last paint, for hit testing.
    button: (f32, f32, f32),
    wave_rect: (f32, f32, f32, f32),
}

impl View {
    fn new(hwnd: HWND, path: PathBuf, frame: Option<IPreviewHandlerFrame>, dark: bool) -> View {
        let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        let (mut out, mut track, mut err) = (None, None, None);
        match Output::open() {
            Ok(o) => {
                match Track::open(&path, &o) {
                    Ok(mut t) => {
                        t.set_volume(0.85);
                        t.play();
                        track = Some(t);
                    }
                    Err(e) => err = Some(format!("Can't play this file: {e}")),
                }
                out = Some(o);
            }
            Err(e) => err = Some(format!("No audio output: {e}")),
        }
        let info = track.as_ref().map(|t| t.info.clone()).unwrap_or_default();
        let title = info.title.clone().unwrap_or_else(|| name.clone());
        let mut sub = Vec::new();
        if let Some(a) = &info.artist {
            sub.push(a.clone());
        }
        if info.rate > 0 {
            sub.push(info.codec.clone());
            sub.push(format!("{:.1} kHz", info.rate as f64 / 1000.0).replace(".0 ", " "));
            sub.push(match info.channels {
                1 => "mono".into(),
                2 => "stereo".into(),
                n => format!("{n} ch"),
            });
        }
        View {
            hwnd,
            out,
            track,
            info,
            wave: crate::wave::compute(&path),
            title,
            sub: sub.join("  ·  "),
            err,
            frame,
            bg: if dark { [32, 32, 32] } else { [243, 243, 243] },
            fg: if dark { [240, 240, 240] } else { [26, 26, 26] },
            dragging: false,
            button: (0.0, 0.0, 0.0),
            wave_rect: (0.0, 0.0, 0.0, 0.0),
        }
    }

    fn scale(&self) -> f32 {
        unsafe { GetDpiForWindow(self.hwnd) as f32 / 96.0 }.max(1.0)
    }

    fn seek_to(&mut self, x: f32) {
        let (wx, _, ww, _) = self.wave_rect;
        if let Some(t) = self.track.as_mut() {
            if let Some(d) = t.duration() {
                t.seek(((x - wx) / ww).clamp(0.0, 1.0) as f64 * d);
            }
        }
    }

    fn paint(&mut self, hdc: HDC, w: i32, h: i32) {
        if w <= 0 || h <= 0 {
            return;
        }
        let s = self.scale();
        let Some(mut pm) = Pixmap::new(w as u32, h as u32) else { return };
        let [br, bgc, bb] = self.bg;
        pm.fill(Color::from_rgba8(br, bgc, bb, 255));
        let dark = (br as u32 + bgc as u32 + bb as u32) < 384;
        let accent = Color::from_rgba8(245, 161, 59, 255); // NoBSSounds orange
        let dim = if dark { Color::from_rgba8(90, 94, 108, 255) } else { Color::from_rgba8(190, 192, 200, 255) };

        // Layout: centred block, at most 760 px (scaled) wide.
        let pad = 24.0 * s;
        let pw = (w as f32 - 2.0 * pad).min(760.0 * s).max(10.0);
        let x0 = (w as f32 - pw) / 2.0;
        let bd = 64.0 * s;
        let wave_h = (90.0 * s).min(h as f32 * 0.35);
        let block_h = bd + 18.0 * s + wave_h + 28.0 * s;
        let y0 = ((h as f32 - block_h) / 2.0).max(8.0 * s);

        // play / pause button
        let (cx, cy, r) = (x0 + bd / 2.0, y0 + bd / 2.0, bd / 2.0);
        self.button = (cx, cy, r);
        let mut paint = Paint { anti_alias: true, ..Default::default() };
        paint.set_color(if self.track.is_some() { accent } else { dim });
        if let Some(p) = PathBuilder::from_circle(cx, cy, r) {
            pm.fill_path(&p, &paint, FillRule::Winding, Transform::identity(), None);
        }
        paint.set_color(Color::from_rgba8(17, 20, 28, 255)); // brand ink on the orange
        let playing = self.track.as_ref().map(|t| t.is_playing()).unwrap_or(false);
        let u = bd * 0.16;
        if playing {
            for dx in [-u * 0.6, u * 0.6] {
                if let Some(rc) = SkRect::from_xywh(cx + dx - u * 0.32, cy - u * 1.1, u * 0.64, u * 2.2) {
                    pm.fill_rect(rc, &paint, Transform::identity(), None);
                }
            }
        } else {
            let mut pb = PathBuilder::new();
            pb.move_to(cx - u * 0.75, cy - u * 1.2);
            pb.line_to(cx + u * 1.35, cy);
            pb.line_to(cx - u * 0.75, cy + u * 1.2);
            pb.close();
            if let Some(p) = pb.finish() {
                pm.fill_path(&p, &paint, FillRule::Winding, Transform::identity(), None);
            }
        }

        // waveform
        let (wx, wy, ww, wh) = (x0, y0 + bd + 18.0 * s, pw, wave_h);
        self.wave_rect = (wx, wy, ww, wh);
        let (pos, dur) = self.track.as_ref().map(|t| (t.position(), t.duration().unwrap_or(0.0))).unwrap_or((0.0, 0.0));
        let frac = if dur > 0.0 { (pos / dur).clamp(0.0, 1.0) as f32 } else { 0.0 };
        let play_x = wx + ww * frac;
        let mid = wy + wh / 2.0;
        let bar = (2.0 * s).max(2.0);
        let stepx = bar + (1.0 * s).max(1.0);
        {
            let wv = self.wave.lock().unwrap();
            let total = wv.total.max(wv.peaks.len());
            let cols = (ww / stepx) as usize;
            if total > 0 && !wv.peaks.is_empty() && cols > 0 {
                for i in 0..cols {
                    let a = i * total / cols;
                    let b = ((i + 1) * total / cols).max(a + 1);
                    if a >= wv.peaks.len() {
                        break;
                    }
                    let mut amp = 0f32;
                    for p in &wv.peaks[a..b.min(wv.peaks.len())] {
                        amp = amp.max(p.1).max(-p.0);
                    }
                    let hh = (amp.min(1.0) * wh / 2.0).max(1.0 * s);
                    let x = wx + i as f32 * stepx;
                    paint.set_color(if x <= play_x { accent } else { dim });
                    if let Some(rc) = SkRect::from_xywh(x, mid - hh, bar, hh * 2.0) {
                        pm.fill_rect(rc, &paint, Transform::identity(), None);
                    }
                }
            } else {
                paint.set_color(dim);
                if let Some(rc) = SkRect::from_xywh(wx, mid - 1.0 * s, ww, 2.0 * s) {
                    pm.fill_rect(rc, &paint, Transform::identity(), None);
                }
            }
        }
        paint.set_color(if dark { Color::WHITE } else { Color::from_rgba8(30, 30, 30, 255) });
        if let Some(rc) = SkRect::from_xywh(play_x - s, wy - 4.0 * s, 2.0 * s, wh + 8.0 * s) {
            pm.fill_rect(rc, &paint, Transform::identity(), None);
        }

        unsafe {
            // Pixmap (RGBA) to a BGRA DIB.
            let mut px = pm.take();
            for c in px.chunks_exact_mut(4) {
                c.swap(0, 2);
            }
            let bmi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w,
                    biHeight: -h,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            SetDIBitsToDevice(hdc, 0, 0, w as u32, h as u32, 0, 0, 0, h as u32, px.as_ptr() as _, &bmi, DIB_RGB_COLORS);

            // Text, with GDI (ClearType).
            SetBkMode(hdc, TRANSPARENT);
            let tx = (x0 + bd + 18.0 * s) as i32;
            let right = (x0 + pw) as i32;
            let title_font = font((20.0 * s) as i32, 600);
            let small_font = font((13.0 * s) as i32, 400);
            let mono_font = font((13.0 * s) as i32, 400);
            let old = SelectObject(hdc, title_font.into());
            SetTextColor(hdc, colorref(self.fg));
            let mut r = RECT { left: tx, top: (y0 + 6.0 * s) as i32, right, bottom: (y0 + 34.0 * s) as i32 };
            let mut t: Vec<u16> = self.title.encode_utf16().collect();
            DrawTextW(hdc, &mut t, &mut r, DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX | DT_VCENTER);
            SelectObject(hdc, small_font.into());
            let dimc = if dark { [160, 164, 176] } else { [96, 98, 108] };
            SetTextColor(hdc, colorref(dimc));
            let line = self.err.clone().unwrap_or_else(|| self.sub.clone());
            let mut r = RECT { left: tx, top: (y0 + 36.0 * s) as i32, right, bottom: (y0 + 58.0 * s) as i32 };
            let mut t: Vec<u16> = line.encode_utf16().collect();
            DrawTextW(hdc, &mut t, &mut r, DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX | DT_VCENTER);
            if self.track.is_some() {
                SelectObject(hdc, mono_font.into());
                let d = self.info.duration().map(fmt_time).unwrap_or_else(|| "--:--".into());
                let mut t: Vec<u16> = format!("{} / {}", fmt_time(pos), d).encode_utf16().collect();
                let mut r = RECT {
                    left: wx as i32,
                    top: (wy + wh + 8.0 * s) as i32,
                    right: (wx + ww) as i32,
                    bottom: (wy + wh + 28.0 * s) as i32,
                };
                DrawTextW(hdc, &mut t, &mut r, DT_SINGLELINE | DT_NOPREFIX | DT_LEFT);
                let mut t: Vec<u16> = "Click the waveform to jump".encode_utf16().collect();
                DrawTextW(hdc, &mut t, &mut r, DT_SINGLELINE | DT_NOPREFIX | DT_RIGHT);
            }
            SelectObject(hdc, old);
            let _ = DeleteObject(title_font.into());
            let _ = DeleteObject(small_font.into());
            let _ = DeleteObject(mono_font.into());
        }
    }
}

fn font(px: i32, weight: i32) -> HFONT {
    unsafe {
        CreateFontW(
            -px,
            0,
            0,
            0,
            weight,
            0,
            0,
            0,
            DEFAULT_CHARSET,
            OUT_DEFAULT_PRECIS,
            CLIP_DEFAULT_PRECIS,
            CLEARTYPE_QUALITY,
            0,
            w!("Segoe UI"),
        )
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let xy = || ((lp.0 & 0xFFFF) as i16 as f32, ((lp.0 >> 16) & 0xFFFF) as i16 as f32);
    unsafe {
        match msg {
            WM_ERASEBKGND => return LRESULT(1),
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let hdc = BeginPaint(hwnd, &mut ps);
                let mut rc = RECT::default();
                let _ = GetClientRect(hwnd, &mut rc);
                with_view(|v| v.paint(hdc, rc.right, rc.bottom));
                let _ = EndPaint(hwnd, &ps);
                return LRESULT(0);
            }
            WM_TIMER if wp.0 == TICK => {
                let mut repaint = false;
                with_view(|v| {
                    if let (Some(t), Some(o)) = (v.track.as_mut(), v.out.as_mut()) {
                        t.tick(o);
                        if t.is_playing() && t.finished() {
                            t.pause();
                            t.seek(0.0);
                        }
                        repaint = t.is_playing() || v.dragging || !v.wave.lock().unwrap().done;
                    }
                });
                if repaint {
                    let _ = InvalidateRect(Some(hwnd), None, false);
                }
                return LRESULT(0);
            }
            WM_LBUTTONDOWN => {
                let (x, y) = xy();
                with_view(|v| {
                    let (cx, cy, r) = v.button;
                    if (x - cx).powi(2) + (y - cy).powi(2) <= r * r {
                        if let Some(t) = v.track.as_mut() {
                            t.toggle();
                        }
                    } else {
                        let (wx, wy, ww, wh) = v.wave_rect;
                        if x >= wx - 4.0 && x <= wx + ww + 4.0 && y >= wy - 8.0 && y <= wy + wh + 8.0 {
                            v.dragging = true;
                            SetCapture(hwnd);
                            v.seek_to(x);
                        }
                    }
                });
                let _ = InvalidateRect(Some(hwnd), None, false);
                return LRESULT(0);
            }
            WM_MOUSEMOVE => {
                let (x, _) = xy();
                with_view(|v| {
                    if v.dragging {
                        v.seek_to(x);
                    }
                });
                return LRESULT(0);
            }
            WM_LBUTTONUP => {
                with_view(|v| v.dragging = false);
                let _ = ReleaseCapture();
                return LRESULT(0);
            }
            WM_SETCURSOR => {
                let mut p = POINT::default();
                let _ = GetCursorPos(&mut p);
                let _ = ScreenToClient(hwnd, &mut p);
                let (x, y) = (p.x as f32, p.y as f32);
                let mut hand = false;
                with_view(|v| {
                    let (cx, cy, r) = v.button;
                    let (wx, wy, ww, wh) = v.wave_rect;
                    hand = (x - cx).powi(2) + (y - cy).powi(2) <= r * r
                        || (x >= wx && x <= wx + ww && y >= wy - 8.0 && y <= wy + wh + 8.0);
                });
                if hand {
                    if let Ok(c) = LoadCursorW(None, IDC_HAND) {
                        SetCursor(Some(c));
                        return LRESULT(1);
                    }
                }
            }
            WM_KEYDOWN | WM_SYSKEYDOWN => {
                // Hand keys to the host (Peek uses arrows to move between files).
                let frame = VIEW.with(|v| v.try_borrow().ok().and_then(|b| b.as_ref().and_then(|v| v.frame.clone())));
                if let Some(f) = frame {
                    let m = MSG { hwnd, message: msg, wParam: wp, lParam: lp, ..Default::default() };
                    if f.TranslateAccelerator(&m).is_ok() {
                        return LRESULT(0);
                    }
                }
            }
            _ => {}
        }
        DefWindowProcW(hwnd, msg, wp, lp)
    }
}
