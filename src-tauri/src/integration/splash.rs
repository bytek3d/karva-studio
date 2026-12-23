//! Açılış penceresi (Windows): WebView2 başlayana dek hareketli giriş (simge, ad, ByTEK 3D logosu).
//! WebView'i beklemesin diye doğrudan Windows ile, kendi iş parçacığında çizilir.

use super::hover::{fill_round, text, turkish};
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use windows::core::w;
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

/// 0..1 arası yumuşak geçiş
fn ease(t: f32, from: f32, to: f32) -> f32 {
    let x = ((t - from) / (to - from)).clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// Hafifçe taşıp yerine oturan geçiş
fn pop(t: f32, from: f32, to: f32) -> f32 {
    let x = ((t - from) / (to - from)).clamp(0.0, 1.0) - 1.0;
    1.0 + 2.4 * x * x * x + 1.4 * x * x
}

fn mix(d: u32, c: [f32; 3], a: f32) -> u32 {
    let one = |k: usize, shift: u32| {
        let was = (d >> shift & 255) as f32;
        ((was + (c[k] - was) * a).round().clamp(0.0, 255.0) as u32) << shift
    };
    d & 0xff00_0000 | one(0, 16) | one(1, 8) | one(2, 0)
}

type Picture = (usize, usize, Vec<u8>);

/// Resmi alan ortalamasıyla ölçekleyip basar. `look(x, y)` (0..1): (görünürlük, parlama)
fn stamp(img: &mut [u32], cw: i32, at: (i32, i32), size: (i32, i32), (w, h, p): &Picture, look: impl Fn(f32, f32) -> (f32, f32)) {
    let cut = |i: i32, n: i32, of: usize| (i as usize * of / n as usize)..((i as usize + 1) * of).div_ceil(n as usize).min(of);
    for y in 0..size.1 {
        for x in 0..size.0 {
            let (show, shine) = look(x as f32 / size.0 as f32, y as f32 / size.1 as f32);
            if show <= 0.0 {
                continue;
            }
            let (mut c, mut a, mut n) = ([0f32; 3], 0f32, 0f32);
            for v in cut(y, size.1, *h) {
                for u in cut(x, size.0, *w) {
                    let q = &p[(v * w + u) * 4..][..4];
                    (0..3).for_each(|k| c[k] += q[k] as f32 * q[3] as f32);
                    a += q[3] as f32;
                    n += 255.0;
                }
            }
            if a > 0.0 {
                if let Some(d) = img.get_mut(((at.1 + y) * cw + at.0 + x) as usize) {
                    *d = mix(*d, c.map(|v| v / a + (255.0 - v / a) * shine), a / n * show);
                }
            }
        }
    }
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
    let (cw, ch) = (px(360.0), px(280.0));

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
    let base = img.to_vec();
    // yazılı hali ayrı tutulur, zemine karıştırılarak belirir
    let word = if turkish() { "Yükleniyor…" } else { "Loading…" };
    text(img, cw, rect(0, px(128.0), cw, px(160.0)), "Karva Studio", px(23.0), true, fg, DT_CENTER);
    text(img, cw, rect(0, px(160.0), cw, px(182.0)), word, px(13.0), false, muted, DT_CENTER);
    let words = img.to_vec();

    let icon = mesh_core::render::decode_png(include_bytes!("../../../src/assets/logo.png"));
    // yapımcı logosu: tema zeminine göre açık ya da koyu yazılı olanı
    let maker: &[u8] = if light { include_bytes!("../../../assets/bytek-light.png") } else { include_bytes!("../../../assets/bytek-dark.png") };
    let maker = mesh_core::render::decode_png(maker);

    let glow_at = (cw as f32 / 2.0, px(76.0) as f32);
    let glow: Vec<f32> = (0..cw * ch)
        .map(|i| {
            let (x, y) = ((i % cw) as f32 - glow_at.0, (i / cw) as f32 - glow_at.1);
            (-(x * x + y * y) / (58.0 * k).powi(2)).exp()
        })
        .collect();
    // kenar çizgisindeki noktalar ve çevredeki yerleri (0..1): üstünde ışık dolaşır
    let border = 0xff00_0000 | (line[0] as u32) << 16 | (line[1] as u32) << 8 | line[2] as u32;
    let (mw, mh) = (cw as f32 / 2.0, ch as f32 / 2.0);
    let edge: Vec<(usize, f32)> = (0..base.len())
        .filter(|&i| base[i] == border)
        .map(|i| (i, ((i as i32 / cw) as f32 - mh).atan2((i as i32 % cw) as f32 - mw) / std::f32::consts::TAU + 0.5))
        .collect();
    let green = accent.map(|c| c as f32);
    let bright = green.map(|c| c + (255.0 - c) * 0.45);

    let (bw, bh) = (px(180.0), px(3.0).max(2));
    let (bx, by) = ((cw - bw) / 2, px(196.0));
    let run = bw * 2 / 5;
    let m = mi.rcMonitor;
    let at = POINT { x: (m.left + m.right - cw) / 2, y: (m.top + m.bottom - ch) / 2 };
    let t0 = Instant::now();
    let mut shown = false;
    let mut leaving: Option<Instant> = None;
    loop {
        if leaving.is_none() && (CLOSE.load(Ordering::Relaxed) || t0.elapsed() > LIMIT) {
            leaving = Some(Instant::now());
        }
        // ana pencerenin üstünde yumuşakça silinir; açılışı bekletmez
        let out = leaving.map_or(0.0, |l| l.elapsed().as_secs_f32() / 0.18);
        if out >= 1.0 {
            break;
        }
        let t = t0.elapsed().as_secs_f32();

        img.copy_from_slice(&base);
        let breath = ease(t, 0.0, 0.3) * (0.2 + 0.07 * (t * 2.6).sin());
        for (d, g) in img.iter_mut().zip(&glow) {
            if *g > 0.02 && *d >> 24 == 255 {
                *d = mix(*d, green, g * breath);
            }
        }
        // yazılar aşağıdan yerine kayar
        let (seen, lift) = (ease(t, 0.06, 0.28), ((1.0 - ease(t, 0.06, 0.32)) * 10.0 * k) as i32);
        for y in px(128.0)..px(182.0) {
            for x in px(20.0)..cw - px(20.0) {
                let i = (y * cw + x) as usize;
                if words[i] != base[i] {
                    let j = ((y + lift) * cw + x) as usize;
                    let c = [16, 8, 0].map(|s| (words[i] >> s & 255) as f32);
                    img[j] = mix(img[j], c, seen);
                }
            }
        }
        // ışık önce simgeden, hemen ardından logodan geçer
        let beam = |x: f32, y: f32, from: f32, wide: f32| {
            let p = ((t - from).max(0.0) % 2.4) / 0.5 * 1.6 - 0.3;
            if t < from { 0.0 } else { (1.0 - ((x + y * 0.35 - p) / wide).abs()).max(0.0) * 0.6 }
        };
        if let Some(p) = &icon {
            let side = (px(84.0) as f32 * pop(t, 0.0, 0.32).max(0.05)) as i32;
            let c = (glow_at.0 as i32 - side / 2, glow_at.1 as i32 - side / 2);
            let show = ease(t, 0.0, 0.14);
            stamp(img, cw, c, (side, side), p, |x, y| (show, beam(x, y, 0.24, 0.16)));
        }
        if let Some(p) = &maker {
            let lh = px(26.0);
            let lw = lh * p.0 as i32 / p.1 as i32;
            let open = ease(t, 0.14, 0.46) * 1.2;
            stamp(img, cw, ((cw - lw) / 2, px(224.0)), (lw, lh), p, |x, y| (((open - x) / 0.2).clamp(0.0, 1.0), beam(x, y, 0.36, 0.09)));
        }
        // yumuşak gidip gelen çizgi
        let s = (1.0 - (t * std::f32::consts::PI / 0.9).cos()) / 2.0;
        let x = bx + ((bw - run) as f32 * s) as i32;
        fill_round(img, cw, rect(bx, by, bx + bw, by + bh), bh as f32 / 2.0, track, 255);
        fill_round(img, cw, rect(x, by, x + run, by + bh), bh as f32 / 2.0, accent, 255);
        // kenarda karşılıklı iki ışık döner
        let turn = t * 0.45;
        for &(i, a) in &edge {
            let d = (a - turn).rem_euclid(0.5);
            img[i] = mix(img[i], bright, (1.0 - d.min(0.5 - d) / 0.13).max(0.0) * ease(t, 0.05, 0.25));
        }

        let alpha = ease(t, 0.0, 0.1) * (1.0 - out);
        let bf = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: (alpha * 255.0) as u8, AlphaFormat: AC_SRC_ALPHA as u8 };
        let _ = UpdateLayeredWindow(wnd, Some(scr), Some(&at), Some(&SIZE { cx: cw, cy: ch }), Some(mem), Some(&POINT::default()), COLORREF(0), Some(&bf), ULW_ALPHA);
        if !shown {
            let _ = ShowWindow(wnd, SW_SHOWNOACTIVATE);
            shown = true;
        }
        let mut msg = MSG::default();
        while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
            DispatchMessageW(&msg);
        }
        std::thread::sleep(Duration::from_millis(12));
    }
    let _ = DestroyWindow(wnd);
    SelectObject(mem, old);
    let _ = DeleteObject(bmp.into());
    let _ = DeleteDC(mem);
    ReleaseDC(None, scr);
    Some(())
}
