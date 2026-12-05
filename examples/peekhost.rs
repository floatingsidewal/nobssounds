//! Test host: loads the registered preview handler out of process, the way
//! PowerToys Peek does, shows it in a window, and saves a screenshot.
//! cargo run --release --example peekhost -- <sound file> <out.bmp>
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Shell::PropertiesSystem::IInitializeWithFile;
use windows::Win32::UI::Shell::IPreviewHandler;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

unsafe extern "system" fn proc_(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe { DefWindowProcW(h, m, w, l) }
}

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().collect();
    unsafe {
        let _ = windows::Win32::UI::HiDpi::SetProcessDpiAwarenessContext(windows::Win32::UI::HiDpi::DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        let clsid = GUID::from_u128(0x6E0B5A1C_4F2D_4B8E_9C3A_2D7F1B5E8A41);
        let h: IPreviewHandler = CoCreateInstance(&clsid, None, CLSCTX_LOCAL_SERVER)?;
        let init: IInitializeWithFile = h.cast()?;
        init.Initialize(&HSTRING::from(args[1].as_str()), 0)?;
        let inst: HINSTANCE = GetModuleHandleW(None)?.into();
        let wc = WNDCLASSW { lpfnWndProc: Some(proc_), hInstance: inst, lpszClassName: w!("host"), ..Default::default() };
        RegisterClassW(&wc);
        let hwnd = CreateWindowExW(WS_EX_TOPMOST, w!("host"), w!("peek host"), WS_OVERLAPPEDWINDOW | WS_VISIBLE,
            100, 100, 1000, 560, None, None, Some(inst), None)?;
        let mut rc = RECT::default();
        GetClientRect(hwnd, &mut rc)?;
        h.SetWindow(hwnd, &rc)?;
        h.DoPreview()?;
        SetTimer(Some(hwnd), 7, 3000, None);
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            if msg.message == WM_TIMER && msg.wParam.0 == 7 { break; }
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        // grab the client area from the screen
        let mut p = POINT::default();
        let _ = ClientToScreen(hwnd, &mut p);
        let (w, hh) = (rc.right, rc.bottom);
        let sdc = GetDC(None);
        let mdc = CreateCompatibleDC(Some(sdc));
        let bmp = CreateCompatibleBitmap(sdc, w, hh);
        SelectObject(mdc, bmp.into());
        BitBlt(mdc, 0, 0, w, hh, Some(sdc), p.x, p.y, SRCCOPY)?;
        let mut bmi = BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: 40, biWidth: w, biHeight: hh, biPlanes: 1, biBitCount: 24, ..Default::default() }, ..Default::default() };
        let stride = ((w * 3 + 3) & !3) as usize;
        let mut px = vec![0u8; stride * hh as usize];
        GetDIBits(mdc, bmp, 0, hh as u32, Some(px.as_mut_ptr() as _), &mut bmi, DIB_RGB_COLORS);
        let mut f = Vec::new();
        f.extend_from_slice(b"BM"); f.extend_from_slice(&((54 + px.len()) as u32).to_le_bytes()); f.extend_from_slice(&[0;4]); f.extend_from_slice(&54u32.to_le_bytes());
        f.extend_from_slice(&40u32.to_le_bytes()); f.extend_from_slice(&w.to_le_bytes()); f.extend_from_slice(&hh.to_le_bytes());
        f.extend_from_slice(&1u16.to_le_bytes()); f.extend_from_slice(&24u16.to_le_bytes()); f.extend_from_slice(&[0;24]);
        f.extend_from_slice(&px);
        std::fs::write(&args[2], f).unwrap();
        h.Unload()?;
        println!("ok");
    }
    Ok(())
}
