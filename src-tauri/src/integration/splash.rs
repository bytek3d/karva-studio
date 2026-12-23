//! Açılış penceresi (Windows): WebView2 başlayana dek hareketli "Yükleniyor".
//! WebView'i beklemesin diye doğrudan Windows ile, kendi iş parçacığında çizilir.

use super::hover::{fill_round, text, turkish};
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, SetThreadDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging::*;

/// Arayüz hiç hazır olmazsa pencere ekranda asılı kalmasın
const LIMIT: Duration = Duration::from_secs(20);

static CLOSE: AtomicBool = AtomicBool::new(false);

pub fn close() {
    CLOSE.store(true, Ordering::Relaxed);
}

pub fn open(light: bool) {
    std::thread::spawn(move || unsafe { show(light) });
}

unsafe extern "system" fn proc(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    DefWindowProcW(h, m, wp, lp)
}

unsafe fn show(light: bool) -> Option<()> {
    SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    let mon = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
    let mut mi = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    if !GetMonitorInfoW(mon, &mut mi).as_bool() {
        return None;
    }
    let (mut dx, mut dy) = (96, 96);
    let _ = GetDpiForMonitor(mon, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
    let k = dx as f32 / 96.0;
    let px = |v: f32| (v * k).round() as i32;
    let (cw, ch) = (px(280.0), px(196.0));

    let hi = GetModuleHandleW(None).ok()?;
    let wc = WNDCLASSW { lpfnWndProc: Some(proc), hInstance: hi.into(), lpszClassName: w!("KarvaStudioSplash"), hCursor: LoadCursorW(None, IDC_APPSTARTING).unwrap_or_default(), ..Default::default() };
    RegisterClassW(&wc);
    let ex = WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
    let wnd = CreateWindowExW(ex, w!("KarvaStudioSplash"), w!("Karva Studio"), WS_POPUP, 0, 0, cw, ch, None, None, Some(hi.into()), None).ok()?;

    let mut bi = BITMAPINFO::default();
    bi.bmiHeader = BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: cw, biHeight: -ch, biPlanes: 1, biBitCount: 32, ..Default::default() };
    let scr = GetDC(None);
    let mem = CreateCompatibleDC(Some(scr));
    let mut bits: *mut c_void = std::ptr::null_mut();
    let Ok(bmp) = CreateDIBSection(Some(scr), &bi, DIB_RGB_COLORS, &mut bits, None, 0) else {
        let _ = DeleteDC(mem);
        ReleaseDC(None, scr);
        let _ = DestroyWindow(wnd);
        return None;
    };
    let old = SelectObject(mem, bmp.into());
    let img = std::slice::from_raw_parts_mut(bits as *mut u32, (cw * ch) as usize);

    // renkler `src/index.css` ile aynı: çizgi, zemin, yazı, vurgu
    let (line, bg, fg, muted, track, accent) = if light {
        ([0xd9, 0xdc, 0xe0], [0xec, 0xee, 0xf0], 0x22, 0x6c, [0xd9, 0xdc, 0xe0], [0x13, 0x8a, 0x50])
    } else {
        ([0x3a, 0x3d, 0x42], [0x1c, 0x1d, 0x20], 0xe7, 0x99, [0x3a, 0x3d, 0x42], [0x1f, 0xa4, 0x63])
    };
    let rect = |l: i32, t: i32, r: i32, b: i32| RECT { left: l, top: t, right: r, bottom: b };
    let one = px(1.0).max(1);
    fill_round(img, cw, rect(0, 0, cw, ch), 12.0 * k, line, 255);
    fill_round(img, cw, rect(one, one, cw - one, ch - one), 11.0 * k, bg, 255);
    // exe'nin kendi simgesi (Tauri 32512 numarasıyla gömer)
    let side = px(64.0);
    let (ix, iy) = ((cw - side) / 2, px(26.0));
    if let Ok(ic) = LoadImageW(Some(hi.into()), PCWSTR(32512 as *const u16), IMAGE_ICON, side, side, LR_DEFAULTCOLOR) {
        let ic = HICON(ic.0);
        let _ = DrawIconEx(mem, ix, iy, ic, side, side, 0, None, DI_NORMAL);
        let _ = GdiFlush();
        let _ = DestroyIcon(ic);
        for y in iy..iy + side {
            for p in &mut img[(y * cw + ix) as usize..(y * cw + ix + side) as usize] {
                *p |= 0xff00_0000;
            }
        }
    }
    let word = if turkish() { "Yükleniyor…" } else { "Loading…" };
    text(img, cw, rect(0, px(98.0), cw, px(124.0)), "Karva Studio", px(18.0), true, fg, DT_CENTER);
    text(img, cw, rect(0, px(124.0), cw, px(146.0)), word, px(13.0), false, muted, DT_CENTER);
    let still = img.to_vec();

    let (bw, bh) = (px(160.0), px(4.0));
    let (bx, by) = ((cw - bw) / 2, px(162.0));
    let run = bw * 2 / 5;
    let m = mi.rcMonitor;
    let at = POINT { x: (m.left + m.right - cw) / 2, y: (m.top + m.bottom - ch) / 2 };
    let t0 = Instant::now();
    let mut shown = false;
    while !CLOSE.load(Ordering::Relaxed) && t0.elapsed() < LIMIT {
        img.copy_from_slice(&still);
        // yumuşak gidip gelen çizgi
        let s = (1.0 - (t0.elapsed().as_secs_f32() * std::f32::consts::PI / 0.9).cos()) / 2.0;
        let x = bx + ((bw - run) as f32 * s) as i32;
        fill_round(img, cw, rect(bx, by, bx + bw, by + bh), bh as f32 / 2.0, track, 255);
        fill_round(img, cw, rect(x, by, x + run, by + bh), bh as f32 / 2.0, accent, 255);
        let bf = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
        let _ = UpdateLayeredWindow(wnd, Some(scr), Some(&at), Some(&SIZE { cx: cw, cy: ch }), Some(mem), Some(&POINT::default()), COLORREF(0), Some(&bf), ULW_ALPHA);
        if !shown {
            let _ = ShowWindow(wnd, SW_SHOWNOACTIVATE);
            shown = true;
        }
        let mut msg = MSG::default();
        while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
            DispatchMessageW(&msg);
        }
        std::thread::sleep(Duration::from_millis(15));
    }
    let _ = DestroyWindow(wnd);
    SelectObject(mem, old);
    let _ = DeleteObject(bmp.into());
    let _ = DeleteDC(mem);
    ReleaseDC(None, scr);
    Some(())
}
