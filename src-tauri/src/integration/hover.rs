//! Fareyle önizleme ajanı (`karva-studio --preview-agent`): tepside çalışır. Gezgin'de ya da masaüstünde bir 3B dosyanın
//! üzerinde fare durunca imlecin yanında modelin görüntüsünü ve bilgisini gösterir.
//! Dosya bulma: UI Automation (imleç altındaki öğenin adı) + IShellWindows (o Gezgin penceresinin klasörü/öğeleri).
//! Çizim: mesh-core yazılım çizicisi (küçük resimle aynı). Panel: katmanlı pencere (UpdateLayeredWindow, ön çarpımlı BGRA).

use super::windows::AGENT_CLASS;
use mesh_core::render::{render, View};
use mesh_core::Mesh;
use crate::slicers::{self, Slicer};
use std::cell::RefCell;
use std::collections::VecDeque;
use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::time::{Instant, SystemTime};
use windows::core::{w, Interface, BSTR, PCWSTR, PWSTR};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, ReleaseCapture, SetCapture, VK_LBUTTON, VK_RBUTTON};
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const WM_RENDERED: u32 = WM_APP + 1;
const WM_TRAY: u32 = WM_APP + 2;
const WM_SLICERS: u32 = WM_APP + 3;
/// düğmeler: 0 yok, 1 Karva Studio, 2 slicer, 3 slicer listesi
const HIT_APP: u8 = 1;
const HIT_SLICER: u8 = 2;
const HIT_MENU: u8 = 3;
const POPUP_CLASS: PCWSTR = w!("KarvaStudioHoverPopup");
/// mantıksal piksel (96 dpi) ölçüleri; ekran ölçeğiyle çarpılır
const IMG: i32 = 256;
const PAD: i32 = 8;
const NAMEH: i32 = 20;
const LINEH: i32 = 15;
const BTNH: i32 = 30;

struct Cached {
    path: PathBuf,
    mtime: Option<SystemTime>,
    img: Vec<u8>,
    size: i32,
    lines: Vec<String>,
}

struct Job {
    gen: u32,
    path: PathBuf,
    mtime: Option<SystemTime>,
    size: i32,
    result: Option<(Vec<u8>, Vec<String>)>,
}

struct State {
    wnd: HWND,
    popup: HWND,
    uia: Option<IUIAutomation>,
    exe: PathBuf,
    tr: bool,
    last: POINT,
    still: Instant,
    checked: bool,
    shown: Option<PathBuf>,
    gen: u32,
    paused: bool,
    cache: VecDeque<Cached>,
    /// döndürme için bellekteki ağ
    mesh: Option<(PathBuf, Mesh)>,
    view: View,
    drag: Option<(POINT, bool)>,
    pop_pos: POINT,
    scale: f32,
    btn: RECT,
    sbtn: RECT,
    sarrow: RECT,
    hot: u8,
    down: u8,
    slicers: Vec<Slicer>,
    slicers_at: Option<Instant>,
    /// slicer listesi menüsü açıkken panel gizlenmesin
    menu: bool,
    /// ekrandaki görüntü (düğme vurgusu değişince yeniden çizmek için)
    current: Option<(Vec<u8>, i32, Vec<String>, PathBuf)>,
    taskbar_created: u32,
}

thread_local! {
    static ST: RefCell<Option<State>> = const { RefCell::new(None) };
}

impl State {
    fn new(wnd: HWND, popup: HWND, uia: Option<IUIAutomation>) -> Self {
        State {
            wnd,
            popup,
            uia,
            exe: std::env::current_exe().unwrap_or_default(),
            tr: turkish(),
            last: POINT { x: -1, y: -1 },
            still: Instant::now(),
            checked: false,
            shown: None,
            gen: 0,
            paused: false,
            cache: VecDeque::new(),
            mesh: None,
            view: View::default(),
            drag: None,
            pop_pos: POINT::default(),
            scale: 1.0,
            btn: RECT::default(),
            sbtn: RECT::default(),
            sarrow: RECT::default(),
            hot: 0,
            down: 0,
            slicers: Vec::new(),
            slicers_at: None,
            menu: false,
            current: None,
            taskbar_created: unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) },
        }
    }
}

/// Durum kullanımdayken gelen ileti atlanır (None). Win32 çağrıları iç içe ileti gönderebilir: `ReleaseCapture`
/// dönmeden WM_CAPTURECHANGED gelir. `borrow_mut` burada paniklerdi ve paneldeki düğme ajanı kapatırdı (0.1.0).
fn with<R>(f: impl FnOnce(&mut State) -> R) -> Option<R> {
    ST.with(|s| s.try_borrow_mut().ok()?.as_mut().map(f))
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn pref(name: &str) -> Option<String> {
    karva_shell::read_pref(name)
}

/// Uygulamadaki dil; uygulama hiç açılmadıysa sistemin dili
pub(super) fn turkish() -> bool {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetUserDefaultUILanguage() -> u16;
    }
    // alt 10 bit ana dil: 0x1f Türkçe
    pref("Lang").map_or_else(|| unsafe { GetUserDefaultUILanguage() } & 0x3ff == 0x1f, |l| l != "en")
}

fn selected_exts() -> Vec<String> {
    pref("Exts").map(|v| v.split(';').map(|s| s.trim().to_ascii_lowercase()).filter(|s| !s.is_empty()).collect()).unwrap_or_else(|| {
        karva_shell::EXTS.iter().map(|e| e.to_string()).collect()
    })
}

fn supported(p: &Path) -> bool {
    let Some(e) = p.extension().and_then(|e| e.to_str()) else { return false };
    let e = e.to_ascii_lowercase();
    karva_shell::EXTS.contains(&e.as_str()) && selected_exts().contains(&e)
}

// ------------------------------------------------------------------ imleç altındaki dosya

/// klasör + görünen ad -> dosya yolu (uzantılar gizliyse sırayla dener)
fn resolve_name(dir: &Path, name: &str) -> Option<PathBuf> {
    if dir.as_os_str().is_empty() || name.is_empty() {
        return None;
    }
    let p = dir.join(name);
    if supported(&p) && p.is_file() {
        return Some(p);
    }
    for e in karva_shell::EXTS {
        for e in [e.to_string(), e.to_ascii_uppercase()] {
            let p = dir.join(format!("{name}.{e}"));
            if supported(&p) && p.is_file() {
                return Some(p);
            }
        }
    }
    None
}

fn pwstr_take(p: PWSTR) -> String {
    if p.is_null() {
        return String::new();
    }
    let s = unsafe { p.to_string().unwrap_or_default() };
    unsafe { CoTaskMemFree(Some(p.0 as *const c_void)) };
    s
}

fn known(id: &windows::core::GUID) -> PathBuf {
    unsafe { SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None) }.map(|p| PathBuf::from(pwstr_take(p))).unwrap_or_default()
}

fn folder_of_view(sv: &IShellView) -> Option<PathBuf> {
    unsafe {
        let fv: IFolderView = sv.cast().ok()?;
        let pf: IPersistFolder2 = fv.GetFolder().ok()?;
        let pidl = pf.GetCurFolder().ok()?;
        let mut buf = vec![0u16; 1024];
        let ok = SHGetPathFromIDListEx(pidl, &mut buf, GPFIDL_DEFAULT).as_bool();
        CoTaskMemFree(Some(pidl as *const c_void));
        ok.then(|| PathBuf::from(String::from_utf16_lossy(&buf[..buf.iter().position(|&c| c == 0).unwrap_or(0)])))
    }
}

/// Görünümün öğe listesinden ada göre dosya yolu: arama sonuçları, Hızlı erişim, kitaplıklar gibi görünümlerde de çalışır
fn path_in_view(sv: &IShellView, name: &str) -> Option<PathBuf> {
    unsafe {
        let fv: IFolderView2 = sv.cast().ok()?;
        let n = fv.ItemCount(SVGIO_ALLVIEW).ok()?;
        for i in 0..n.min(50_000) {
            let Ok(si) = fv.GetItem::<IShellItem>(i) else { continue };
            let matched = [SIGDN_PARENTRELATIVEFORUI, SIGDN_NORMALDISPLAY, SIGDN_PARENTRELATIVEEDITING]
                .iter()
                .any(|&k| si.GetDisplayName(k).map(pwstr_take).is_ok_and(|d| d.eq_ignore_ascii_case(name)));
            if matched {
                if let Ok(fp) = si.GetDisplayName(SIGDN_FILESYSPATH) {
                    let p = PathBuf::from(pwstr_take(fp));
                    if supported(&p) && p.is_file() {
                        return Some(p);
                    }
                }
            }
        }
        None
    }
}

fn explorer_file(root: HWND, pt: POINT, name: &str) -> Option<PathBuf> {
    unsafe {
        let sw: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_ALL).ok()?;
        let n = sw.Count().ok()?;
        for i in 0..n {
            let Ok(d) = sw.Item(&VARIANT::from(i)) else { continue };
            let Ok(wb) = d.cast::<IWebBrowserApp>() else { continue };
            let Ok(h) = wb.HWND() else { continue };
            if h.0 as isize != root.0 as isize {
                continue;
            }
            let Ok(sp) = wb.cast::<IServiceProvider>() else { continue };
            let Ok(sb) = sp.QueryService::<IShellBrowser>(&SID_STopLevelBrowser) else { continue };
            let Ok(sv) = sb.QueryActiveShellView() else { continue };
            let Ok(vh) = sv.GetWindow() else { continue };
            let mut r = RECT::default();
            if IsWindowVisible(vh).as_bool() && GetWindowRect(vh, &mut r).is_ok() && pt_in(&r, pt) {
                // Win11 sekmeleri aynı pencereyi paylaşır: bulunamazsa sonraki sekmeyle devam
                if let Some(p) = folder_of_view(&sv).and_then(|d| resolve_name(&d, name)).or_else(|| path_in_view(&sv, name)) {
                    return Some(p);
                }
            }
        }
        None
    }
}

fn pt_in(r: &RECT, p: POINT) -> bool {
    p.x >= r.left && p.x < r.right && p.y >= r.top && p.y < r.bottom
}

fn class_name(h: HWND) -> String {
    let mut buf = [0u16; 64];
    let n = unsafe { GetClassNameW(h, &mut buf) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

fn file_under_cursor(uia: &IUIAutomation, pt: POINT) -> Option<PathBuf> {
    unsafe {
        let w = WindowFromPoint(pt);
        if w.0.is_null() {
            return None;
        }
        let root = GetAncestor(w, GA_ROOT);
        let cls = class_name(root);
        let desk = cls == "Progman" || cls == "WorkerW";
        if !desk && cls != "CabinetWClass" {
            return None;
        }
        let mut el = uia.ElementFromPoint(pt).ok();
        let walker = uia.ControlViewWalker().ok()?;
        let mut name = String::new();
        // ad hücresi / metin -> liste öğesine çık
        for _ in 0..6 {
            let Some(e) = el.take() else { break };
            let ct = e.CurrentControlType().unwrap_or_default();
            if ct == UIA_ListItemControlTypeId || ct == UIA_DataItemControlTypeId {
                name = e.CurrentName().map(|b: BSTR| b.to_string()).unwrap_or_default();
                break;
            }
            el = walker.GetParentElement(&e).ok();
        }
        if name.is_empty() {
            return None;
        }
        if desk {
            resolve_name(&known(&FOLDERID_Desktop), &name).or_else(|| resolve_name(&known(&FOLDERID_PublicDesktop), &name))
        } else {
            explorer_file(root, pt, &name)
        }
    }
}

// ------------------------------------------------------------------ bilgi satırları

fn fmt_num(v: f64, dec: usize, tr: bool) -> String {
    let s = format!("{v:.dec$}");
    let (ip, fp) = s.split_once('.').map_or((s.as_str(), ""), |(a, b)| (a, b));
    let (neg, ip) = ip.strip_prefix('-').map_or((false, ip), |r| (true, r));
    let mut o = String::new();
    for (i, c) in ip.chars().enumerate() {
        if i > 0 && (ip.len() - i) % 3 == 0 {
            o.push(if tr { '.' } else { ',' });
        }
        o.push(c);
    }
    if neg {
        o.insert(0, '-');
    }
    if fp.is_empty() {
        o
    } else {
        format!("{o}{}{fp}", if tr { ',' } else { '.' })
    }
}

fn info_lines(path: &Path, m: &Mesh, tr: bool) -> Vec<String> {
    let md = std::fs::metadata(path).ok();
    let bytes = md.as_ref().map_or(0, |m| m.len()) as f64;
    let size = if bytes >= 1048576.0 { format!("{} MB", fmt_num(bytes / 1048576.0, 1, tr)) } else { format!("{} KB", fmt_num(bytes / 1024.0, 0, tr)) };
    let ext = path.extension().map(|e| e.to_string_lossy().to_ascii_uppercase()).unwrap_or_default();
    let s = m.aabb().size();
    let tri = fmt_num(m.faces.len() as f64, 0, tr);
    let modified = md
        .and_then(|m| m.modified().ok())
        .map(|t| {
            // yerel saat dilimi olmadan: gün.ay.yıl ss:dd (UTC'ye göre değil, FileTime ile)
            filetime_local(t)
        })
        .unwrap_or_default();
    vec![
        format!("{ext}  ·  {size}  ·  {tri} {}", if tr { "üçgen" } else { "triangles" }),
        format!("{}: {} × {} × {} mm", if tr { "Ölçü" } else { "Size" }, fmt_num(s[0] as f64, 1, tr), fmt_num(s[1] as f64, 1, tr), fmt_num(s[2] as f64, 1, tr)),
        format!("{}: {modified}", if tr { "Değiştirme" } else { "Modified" }),
        if tr { "Sürükle: döndür · Sağ: kaydır · Teker: yakınlaş".into() } else { "Drag: rotate · Right: pan · Wheel: zoom".into() },
    ]
}

fn filetime_local(t: SystemTime) -> String {
    use windows::Win32::Foundation::{FILETIME, SYSTEMTIME};
    use windows::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};
    let Ok(d) = t.duration_since(SystemTime::UNIX_EPOCH) else { return String::new() };
    let ticks = d.as_nanos() as u64 / 100 + 116_444_736_000_000_000;
    let ft = FILETIME { dwLowDateTime: ticks as u32, dwHighDateTime: (ticks >> 32) as u32 };
    let mut utc = SYSTEMTIME::default();
    let mut st = SYSTEMTIME::default();
    unsafe {
        if FileTimeToSystemTime(&ft, &mut utc).is_err() || SystemTimeToTzSpecificLocalTime(None, &utc, &mut st).is_err() {
            return String::new();
        }
    }
    format!("{:02}.{:02}.{:04} {:02}:{:02}", st.wDay, st.wMonth, st.wYear, st.wHour, st.wMinute)
}

// ------------------------------------------------------------------ panel çizimi (ön çarpımlı BGRA u32)

#[inline]
fn blend(dst: &mut u32, src: u32) {
    let sa = src >> 24;
    let ia = 255 - sa;
    let d = *dst;
    let ch = |s: u32| ((src >> s) & 255) + (((d >> s) & 255) * ia + 127) / 255;
    *dst = (ch(24) << 24) | (ch(16) << 16) | (ch(8) << 8) | ch(0);
}

pub(super) fn fill_round(px: &mut [u32], pw: i32, r: RECT, rad: f32, rgb: [u32; 3], alpha: u32) {
    for y in r.top..r.bottom {
        for x in r.left..r.right {
            let dx = (r.left as f32 + rad - x as f32 - 0.5).max(x as f32 + 0.5 - (r.right as f32 - rad)).max(0.0);
            let dy = (r.top as f32 + rad - y as f32 - 0.5).max(y as f32 + 0.5 - (r.bottom as f32 - rad)).max(0.0);
            let cov = (rad + 0.5 - (dx * dx + dy * dy).sqrt()).clamp(0.0, 1.0);
            if cov <= 0.0 {
                continue;
            }
            let a = (alpha as f32 * cov) as u32;
            blend(&mut px[(y * pw + x) as usize], (a << 24) | ((rgb[0] * a / 255) << 16) | ((rgb[1] * a / 255) << 8) | (rgb[2] * a / 255));
        }
    }
}

/// Metni ayrı tamponda beyaz çizer, parlaklığı alfa yapıp panele bindirir
pub(super) fn text(px: &mut [u32], pw: i32, r: RECT, t: &str, font_px: i32, bold: bool, gray: u32, flags: DRAW_TEXT_FORMAT) {
    let (w, h) = (r.right - r.left, r.bottom - r.top);
    if w <= 0 || h <= 0 || t.is_empty() {
        return;
    }
    unsafe {
        let mut bi = BITMAPINFO::default();
        bi.bmiHeader = BITMAPINFOHEADER { biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, ..Default::default() };
        let scr = GetDC(None);
        let mut bits: *mut c_void = std::ptr::null_mut();
        let Ok(hb) = CreateDIBSection(Some(scr), &bi, DIB_RGB_COLORS, &mut bits, None, 0) else {
            ReleaseDC(None, scr);
            return;
        };
        let dc = CreateCompatibleDC(Some(scr));
        let ob = SelectObject(dc, hb.into());
        std::ptr::write_bytes(bits as *mut u8, 0, (w * h * 4) as usize);
        let f = CreateFontW(-font_px, 0, 0, 0, if bold { 600 } else { 400 }, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, CLEARTYPE_QUALITY, 0, w!("Segoe UI"));
        let of = SelectObject(dc, f.into());
        SetBkMode(dc, TRANSPARENT);
        SetTextColor(dc, COLORREF(0x00FF_FFFF));
        let mut lr = RECT { left: 0, top: 0, right: w, bottom: h };
        let mut wt: Vec<u16> = t.encode_utf16().collect();
        DrawTextW(dc, &mut wt, &mut lr, flags | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS);
        let _ = GdiFlush();
        let tp = std::slice::from_raw_parts(bits as *const u32, (w * h) as usize);
        for y in 0..h {
            for x in 0..w {
                let v = tp[(y * w + x) as usize];
                let l = ((v >> 16) & 255).max((v >> 8) & 255).max(v & 255);
                if l == 0 {
                    continue;
                }
                let c = l * gray / 255;
                let i = ((y + r.top) * pw + x + r.left) as usize;
                if i < px.len() {
                    blend(&mut px[i], (l << 24) | (c << 16) | (c << 8) | c);
                }
            }
        }
        SelectObject(dc, of);
        let _ = DeleteObject(f.into());
        SelectObject(dc, ob);
        let _ = DeleteObject(hb.into());
        let _ = DeleteDC(dc);
        ReleaseDC(None, scr);
    }
}

/// liste düğmesindeki aşağı ok (kenarı yumuşatılmış üçgen)
fn chevron(px: &mut [u32], pw: i32, r: RECT, s: f32) {
    let (cx, cy) = ((r.left + r.right) as f32 / 2.0, (r.top + r.bottom) as f32 / 2.0);
    let (hw, hh) = (4.5 * s, 2.8 * s);
    for y in r.top..r.bottom {
        for x in r.left..r.right {
            let (fx, fy) = (x as f32 + 0.5 - cx, y as f32 + 0.5 - (cy - hh));
            // üst kenar y=0, alt köşe y=2hh; genişlik aşağı doğru daralır
            let half = hw * (1.0 - fy / (2.0 * hh));
            let cov = (half - fx.abs() + 0.5).clamp(0.0, 1.0) * (fy + 0.5).clamp(0.0, 1.0) * (2.0 * hh - fy + 0.5).clamp(0.0, 1.0);
            if cov > 0.0 {
                let a = (230.0 * cov) as u32;
                blend(&mut px[(y * pw + x) as usize], (a << 24) | (a << 16) | (a << 8) | a);
            }
        }
    }
}

fn monitor_scale(pt: POINT) -> f32 {
    unsafe {
        let mon = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
        let (mut x, mut y) = (96u32, 96u32);
        if GetDpiForMonitor(mon, MDT_EFFECTIVE_DPI, &mut x, &mut y).is_ok() {
            (x as f32 / 96.0).clamp(1.0, 3.0)
        } else {
            1.0
        }
    }
}

/// Paneli çizip gösterir. `keep` doğruysa önceki konumda kalır (döndürme / düğme vurgusu).
fn show_popup(st: &mut State, img: &[u8], isz: i32, lines: &[String], path: &Path, pt: POINT, keep: bool) {
    st.current = Some((img.to_vec(), isz, lines.to_vec(), path.to_path_buf()));
    let s = st.scale;
    let sc = |v: i32| (v as f32 * s).round() as i32;
    let (pad, nameh, lineh, btnh) = (sc(PAD), sc(NAMEH), sc(LINEH), sc(BTNH));
    let pw = isz + pad * 2;
    let txt = nameh + lineh * lines.len() as i32 + sc(6);
    let slicer = slicers::preferred(&st.slicers).cloned();
    let ph = isz + pad * 2 + txt + btnh + sc(4) + if slicer.is_some() { btnh + sc(6) } else { 0 };
    let mut px = vec![0u32; (pw * ph) as usize];
    // koyu yuvarlak panel
    fill_round(&mut px, pw, RECT { left: 0, top: 0, right: pw, bottom: ph }, 10.0 * s, [0x25, 0x27, 0x2b], 240);
    // model görüntüsü (düz RGBA -> ön çarpımlı BGRA)
    for y in 0..isz {
        for x in 0..isz {
            let o = ((y * isz + x) * 4) as usize;
            let a = img[o + 3] as u32;
            if a == 0 {
                continue;
            }
            let c = |k: usize| (img[o + k] as u32 * a + 127) / 255;
            blend(&mut px[((y + pad) * pw + x + pad) as usize], (a << 24) | (c(0) << 16) | (c(1) << 8) | c(2));
        }
    }
    let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let top = pad + isz;
    text(&mut px, pw, RECT { left: pad + 4, top, right: pw - pad - 4, bottom: top + nameh }, &name, sc(13), true, 240, DT_CENTER);
    for (i, l) in lines.iter().enumerate() {
        let y = top + nameh + sc(2) + i as i32 * lineh;
        text(&mut px, pw, RECT { left: pad + 6, top: y, right: pw - pad - 6, bottom: y + lineh }, l, sc(11), false, 175, DT_LEFT);
    }
    // "Karva Studio ile aç" düğmesi
    st.btn = RECT { left: pad, top: top + txt + sc(2), right: pw - pad, bottom: top + txt + sc(2) + btnh };
    let col = if st.down == HIT_APP { [0x16, 0x7d, 0x4b] } else if st.hot == HIT_APP { [0x2b, 0xb8, 0x74] } else { [0x1f, 0xa4, 0x63] };
    fill_round(&mut px, pw, st.btn, 7.0 * s, col, 245);
    let label = if st.tr { "Karva Studio ile aç" } else { "Open in Karva Studio" };
    text(&mut px, pw, st.btn, label, sc(13), true, 255, DT_CENTER);
    // "<slicer> ile aç" + birden çok slicer varsa liste oku
    st.sbtn = RECT::default();
    st.sarrow = RECT::default();
    if let Some(sl) = &slicer {
        let row = RECT { left: pad, top: st.btn.bottom + sc(6), right: pw - pad, bottom: st.btn.bottom + sc(6) + btnh };
        let multi = st.slicers.len() > 1;
        let aw = if multi { sc(30) } else { 0 };
        st.sbtn = RECT { right: row.right - if multi { aw + sc(2) } else { 0 }, ..row };
        let shade = |h: u8| if st.down == h { [0x26, 0x28, 0x2c] } else if st.hot == h { [0x40, 0x43, 0x48] } else { [0x33, 0x35, 0x3a] };
        fill_round(&mut px, pw, st.sbtn, 7.0 * s, shade(HIT_SLICER), 250);
        let label = if st.tr { format!("{} ile aç", sl.name) } else { format!("Open in {}", sl.name) };
        let inner = RECT { left: st.sbtn.left + sc(8), right: st.sbtn.right - sc(8), ..st.sbtn };
        text(&mut px, pw, inner, &label, sc(13), true, 235, DT_CENTER);
        if multi {
            st.sarrow = RECT { left: row.right - aw, ..row };
            fill_round(&mut px, pw, st.sarrow, 7.0 * s, shade(HIT_MENU), 250);
            chevron(&mut px, pw, st.sarrow, s);
        }
    }

    unsafe {
        let mon = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(mon, &mut mi);
        let wa = mi.rcWork;
        let (mut x, mut y) = (pt.x + sc(10), pt.y + sc(12));
        if x + pw > wa.right {
            x = pt.x - sc(18) - pw;
        }
        if y + ph > wa.bottom {
            y = pt.y - sc(12) - ph;
        }
        x = x.max(wa.left);
        y = y.max(wa.top);
        if keep {
            x = st.pop_pos.x;
            y = st.pop_pos.y;
        } else {
            st.pop_pos = POINT { x, y };
        }
        let mut bi = BITMAPINFO::default();
        bi.bmiHeader = BITMAPINFOHEADER { biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32, biWidth: pw, biHeight: -ph, biPlanes: 1, biBitCount: 32, ..Default::default() };
        let scr = GetDC(None);
        let mem = CreateCompatibleDC(Some(scr));
        let mut bits: *mut c_void = std::ptr::null_mut();
        if let Ok(hb) = CreateDIBSection(Some(scr), &bi, DIB_RGB_COLORS, &mut bits, None, 0) {
            std::ptr::copy_nonoverlapping(px.as_ptr(), bits as *mut u32, px.len());
            let old = SelectObject(mem, hb.into());
            let dst = POINT { x, y };
            let src = POINT { x: 0, y: 0 };
            let size = SIZE { cx: pw, cy: ph };
            let bf = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
            let _ = UpdateLayeredWindow(st.popup, Some(scr), Some(&dst), Some(&size), Some(mem), Some(&src), COLORREF(0), Some(&bf), ULW_ALPHA);
            let _ = ShowWindow(st.popup, SW_SHOWNOACTIVATE);
            let _ = SetWindowPos(st.popup, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            SelectObject(mem, old);
            let _ = DeleteObject(hb.into());
        }
        let _ = DeleteDC(mem);
        ReleaseDC(None, scr);
    }
}

fn redraw_current(st: &mut State) {
    if let Some((img, isz, lines, path)) = st.current.take() {
        let pos = st.pop_pos;
        show_popup(st, &img, isz, &lines, &path, pos, true);
    }
}

fn hide_popup(st: &mut State) {
    if st.drag.take().is_some() {
        unsafe {
            let _ = ReleaseCapture();
        }
    }
    unsafe {
        if IsWindowVisible(st.popup).as_bool() {
            let _ = ShowWindow(st.popup, SW_HIDE);
        }
    }
    st.shown = None;
    st.gen = st.gen.wrapping_add(1);
    st.mesh = None;
    st.current = None;
}

// ------------------------------------------------------------------ çizim işi

fn load_mesh(path: &Path, exe: &Path) -> Option<Mesh> {
    let data = std::fs::read(path).ok()?;
    if data.len() > karva_shell::MAX_FILE {
        return None;
    }
    karva_shell::load_any(&data, path.to_str(), Some(exe)).ok()
}

fn request(st: &mut State, p: PathBuf) {
    if st.shown.as_ref().is_some_and(|s| s == &p) {
        return;
    }
    st.shown = Some(p.clone());
    st.gen = st.gen.wrapping_add(1);
    st.view = View::default();
    st.mesh = None;
    st.hot = 0;
    st.down = 0;
    // slicer listesi: ilk kez ya da 5 dakikada bir arka planda yenilenir
    if st.slicers_at.is_none_or(|t| t.elapsed().as_secs() > 300) {
        st.slicers_at = Some(Instant::now());
        let wnd = st.wnd.0 as isize;
        std::thread::spawn(move || {
            let l = Box::into_raw(Box::new(std::panic::catch_unwind(slicers::list).unwrap_or_default()));
            unsafe {
                if PostMessageW(Some(HWND(wnd as *mut c_void)), WM_SLICERS, WPARAM(0), LPARAM(l as isize)).is_err() {
                    drop(Box::from_raw(l));
                }
            }
        });
    }
    let mtime = std::fs::metadata(&p).and_then(|m| m.modified()).ok();
    let mut pt = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut pt);
    }
    st.scale = monitor_scale(pt);
    let isz = (IMG as f32 * st.scale).round() as i32;
    let was = std::mem::replace(&mut st.tr, turkish());
    if was != st.tr {
        st.cache.clear(); // bilgi satırları eski dilde
    }
    if let Some(i) = st.cache.iter().position(|c| c.path == p) {
        if st.cache[i].mtime == mtime && st.cache[i].size == isz {
            let c = st.cache.remove(i).unwrap();
            show_popup(st, &c.img, c.size, &c.lines, &c.path, pt, false);
            st.cache.push_front(c);
            return;
        }
        st.cache.remove(i);
    }
    unsafe {
        let _ = ShowWindow(st.popup, SW_HIDE);
    }
    let (wnd, gen, exe, tr) = (st.wnd.0 as isize, st.gen, st.exe.clone(), st.tr);
    std::thread::spawn(move || {
        let r = std::panic::catch_unwind(|| {
            let m = load_mesh(&p, &exe)?;
            let img = render(&m, isz as u32, &View::default());
            Some((img.rgba, info_lines(&p, &m, tr)))
        });
        let job = Box::new(Job { gen, path: p, mtime, size: isz, result: r.ok().flatten() });
        let ptr = Box::into_raw(job);
        unsafe {
            if PostMessageW(Some(HWND(wnd as *mut c_void)), WM_RENDERED, WPARAM(0), LPARAM(ptr as isize)).is_err() {
                drop(Box::from_raw(ptr));
            }
        }
    });
}

/// Döndürme/yakınlaştırma sonrası yeniden çizim (ağ bellekte tutulur)
fn rerender(st: &mut State) {
    let Some(path) = st.shown.clone() else { return };
    if st.mesh.as_ref().is_none_or(|(p, _)| p != &path) {
        unsafe {
            SetCursor(LoadCursorW(None, IDC_WAIT).ok());
        }
        st.mesh = load_mesh(&path, &st.exe).map(|m| (path.clone(), m));
    }
    let Some((_, m)) = &st.mesh else { return };
    let isz = (IMG as f32 * st.scale).round() as i32;
    let img = render(m, isz as u32, &st.view);
    let lines = st.current.as_ref().map(|c| c.2.clone()).unwrap_or_default();
    let pos = st.pop_pos;
    show_popup(st, &img.rgba, isz, &lines, &path, pos, true);
}

fn tick(st: &mut State) {
    if st.paused || st.drag.is_some() || st.menu {
        return;
    }
    let mut pt = POINT::default();
    unsafe {
        if GetCursorPos(&mut pt).is_err() {
            return;
        }
        // panel üzerindeyken açık kalsın (düğme / döndürme)
        if IsWindowVisible(st.popup).as_bool() {
            let mut r = RECT::default();
            let _ = GetWindowRect(st.popup, &mut r);
            if pt_in(&r, pt) {
                st.last = pt;
                st.checked = true;
                return;
            }
            if st.hot != 0 {
                st.hot = 0;
                st.down = 0;
                redraw_current(st);
            }
        }
        let btn = (GetAsyncKeyState(VK_LBUTTON.0 as i32) as u16 | GetAsyncKeyState(VK_RBUTTON.0 as i32) as u16) & 0x8000 != 0;
        if btn {
            hide_popup(st);
            st.last = pt;
            st.still = Instant::now();
            st.checked = true;
            return;
        }
    }
    if pt.x != st.last.x || pt.y != st.last.y {
        st.last = pt;
        st.still = Instant::now();
        st.checked = false;
        return;
    }
    // fare durdu: panel açıksa kısa, değilse biraz daha uzun bekle
    let wait = if st.shown.is_some() { 120 } else { 450 };
    if st.checked || st.still.elapsed().as_millis() < wait {
        return;
    }
    st.checked = true;
    let found = st.uia.as_ref().and_then(|u| file_under_cursor(u, pt));
    match found {
        Some(p) => request(st, p),
        None => hide_popup(st),
    }
}

// ------------------------------------------------------------------ pencere işlevleri

fn lparam_pt(lp: LPARAM) -> POINT {
    POINT { x: (lp.0 & 0xFFFF) as i16 as i32, y: ((lp.0 >> 16) & 0xFFFF) as i16 as i32 }
}

fn open_in_app(exe: &Path, file: &Path) {
    let r = std::process::Command::new(exe).arg(file).spawn();
    crate::crash::log(&format!("önizlemeden açma: {} {} -> {:?}", exe.display(), file.display(), r.map(|c| c.id())));
}

unsafe extern "system" fn popup_proc(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let r = std::panic::catch_unwind(|| popup_msg(h, m, wp, lp));
    r.unwrap_or(LRESULT(0))
}

fn popup_msg(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match m {
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        WM_SETCURSOR => {
            let (drag, hot) = with(|s| (s.drag.is_some(), s.hot != 0)).unwrap_or((false, false));
            unsafe {
                SetCursor(LoadCursorW(None, if drag { IDC_SIZEALL } else if hot { IDC_HAND } else { IDC_ARROW }).ok());
            }
            return LRESULT(1);
        }
        WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN => {
            let p = lparam_pt(lp);
            with(|s| {
                unsafe {
                    SetCapture(h);
                }
                let hit = hit_test(s, p);
                if m == WM_LBUTTONDOWN && hit != 0 {
                    s.down = hit;
                    redraw_current(s);
                } else {
                    // sol: döndür (Shift ile kaydır), sağ/orta: kaydır
                    let pan = m != WM_LBUTTONDOWN || (wp.0 & 0x0004) != 0;
                    s.drag = Some((p, pan));
                }
            });
            return LRESULT(0);
        }
        WM_MOUSEMOVE => {
            let p = lparam_pt(lp);
            with(|s| {
                let hot = if s.drag.is_none() { hit_test(s, p) } else { 0 };
                if hot != s.hot {
                    s.hot = hot;
                    redraw_current(s);
                }
                if let Some((p0, pan)) = s.drag {
                    let isz = IMG as f32 * s.scale;
                    if pan {
                        s.view.pan[0] = (s.view.pan[0] + 2.0 * (p.x - p0.x) as f32 / isz).clamp(-1.5, 1.5);
                        s.view.pan[1] = (s.view.pan[1] - 2.0 * (p.y - p0.y) as f32 / isz).clamp(-1.5, 1.5);
                    } else {
                        s.view.yaw -= (p.x - p0.x) as f32 * 0.012;
                        s.view.pitch = (s.view.pitch + (p.y - p0.y) as f32 * 0.012).clamp(-1.55, 1.55);
                    }
                    s.drag = Some((p, pan));
                    rerender(s);
                }
            });
            return LRESULT(0);
        }
        WM_LBUTTONUP | WM_RBUTTONUP | WM_MBUTTONUP | WM_CAPTURECHANGED => {
            let p = lparam_pt(lp);
            let act = with(|s| {
                let mut act = None;
                if s.down != 0 {
                    let d = std::mem::take(&mut s.down);
                    if m == WM_LBUTTONUP && hit_test(s, p) == d {
                        act = s.shown.clone().map(|f| (d, f));
                    }
                }
                s.drag = None;
                if m != WM_CAPTURECHANGED {
                    unsafe {
                        let _ = ReleaseCapture();
                    }
                }
                match act {
                    Some((HIT_APP | HIT_SLICER, _)) => {
                        s.hot = 0;
                        hide_popup(s);
                    }
                    _ => redraw_current(s),
                }
                act.map(|(d, f)| (d, f, s.exe.clone(), slicers::preferred(&s.slicers).map(|x| x.id.clone()), s.slicers.clone(), s.tr))
            })
            .flatten();
            // RefCell ödünç alınmışken mesaj döngüsüne girilmez: açma ve menü dışarıda
            match act {
                Some((HIT_APP, f, exe, ..)) => open_in_app(&exe, &f),
                Some((HIT_SLICER, f, _, Some(id), ..)) => {
                    let _ = slicers::open(&id, &f);
                }
                Some((HIT_MENU, f, _, cur, list, tr)) => slicer_menu(h, &f, cur.as_deref(), &list, tr),
                _ => {}
            }
            return LRESULT(0);
        }
        WM_LBUTTONDBLCLK => {
            with(|s| {
                s.view = View::default();
                rerender(s);
            });
            return LRESULT(0);
        }
        WM_MOUSEWHEEL => {
            let delta = ((wp.0 >> 16) & 0xFFFF) as i16;
            with(|s| {
                let f = if delta > 0 { 1.15 } else { 1.0 / 1.15 };
                s.view.zoom = (s.view.zoom * f).clamp(0.4, 8.0);
                rerender(s);
            });
            return LRESULT(0);
        }
        _ => {}
    }
    unsafe { DefWindowProcW(h, m, wp, lp) }
}

fn hit_test(s: &State, p: POINT) -> u8 {
    if pt_in(&s.btn, p) {
        HIT_APP
    } else if pt_in(&s.sbtn, p) {
        HIT_SLICER
    } else if pt_in(&s.sarrow, p) {
        HIT_MENU
    } else {
        0
    }
}

/// Kurulu slicer'lar: seçilen tercih olarak kaydedilir ve dosya onunla açılır
fn slicer_menu(popup: HWND, file: &Path, cur: Option<&str>, list: &[Slicer], tr: bool) {
    let Some((wnd, pos, arrow)) = with(|s| {
        s.menu = true;
        (s.wnd, s.pop_pos, s.sarrow)
    }) else {
        return;
    };
    let _ = popup;
    let chosen = unsafe {
        let Ok(mn) = CreatePopupMenu() else { return };
        for (i, sl) in list.iter().enumerate() {
            let def = if sl.is_default { if tr { "  (varsayılan)" } else { "  (default)" } } else { "" };
            let t = wide(&format!("{}{def}", sl.name));
            let on = cur.is_some_and(|c| c.eq_ignore_ascii_case(&sl.id));
            let _ = AppendMenuW(mn, MF_STRING | if on { MF_CHECKED } else { MF_UNCHECKED }, i + 1, PCWSTR(t.as_ptr()));
        }
        let _ = SetForegroundWindow(wnd);
        let c = TrackPopupMenu(mn, TPM_RETURNCMD | TPM_LEFTBUTTON | TPM_RIGHTALIGN, pos.x + arrow.right, pos.y + arrow.bottom + 2, None, wnd, None);
        let _ = DestroyMenu(mn);
        c.0
    };
    with(|s| {
        s.menu = false;
        if chosen > 0 {
            hide_popup(s);
        }
    });
    if let Some(sl) = list.get((chosen as usize).wrapping_sub(1)) {
        let _ = slicers::set_pref(&sl.id);
        let _ = slicers::open(&sl.id, file);
    }
}

fn tray(st: &State, msg: NOTIFY_ICON_MESSAGE) {
    unsafe {
        let mut n = NOTIFYICONDATAW { cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32, hWnd: st.wnd, uID: 1, ..Default::default() };
        n.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
        n.uCallbackMessage = WM_TRAY;
        let exe_w = wide(&st.exe.to_string_lossy());
        let hi = GetModuleHandleW(None).ok();
        let icon = ExtractIconW(hi.map(|h| h.into()), PCWSTR(exe_w.as_ptr()), 0);
        n.hIcon = if icon.0.is_null() || icon.0 as isize == 1 { LoadIconW(None, IDI_APPLICATION).unwrap_or_default() } else { icon };
        let tip = wide(if st.tr { "Karva Studio - 3B önizleme" } else { "Karva Studio - 3D preview" });
        n.szTip[..tip.len().min(127)].copy_from_slice(&tip[..tip.len().min(127)]);
        let _ = Shell_NotifyIconW(msg, &n);
    }
}

fn tray_menu(h: HWND) {
    let Some((tr, paused, exe)) = with(|s| { s.tr = turkish(); (s.tr, s.paused, s.exe.clone()) }) else { return };
    unsafe {
        let Ok(mn) = CreatePopupMenu() else { return };
        let item = |id: usize, t: &str, flags: MENU_ITEM_FLAGS| {
            let wt = wide(t);
            let _ = AppendMenuW(mn, flags, id, PCWSTR(wt.as_ptr()));
        };
        item(1, if tr { "Karva Studio'yu aç" } else { "Open Karva Studio" }, MF_STRING);
        item(2, if tr { "Önizlemeyi duraklat" } else { "Pause preview" }, MF_STRING | if paused { MF_CHECKED } else { MF_UNCHECKED });
        let _ = AppendMenuW(mn, MF_SEPARATOR, 0, PCWSTR::null());
        item(3, if tr { "Fareyle önizlemeyi kapat" } else { "Turn off hover preview" }, MF_STRING);
        item(4, if tr { "Çıkış" } else { "Exit" }, MF_STRING);
        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        let _ = SetForegroundWindow(h);
        let c = TrackPopupMenu(mn, TPM_RETURNCMD | TPM_RIGHTBUTTON, pt.x, pt.y, None, h, None);
        let _ = DestroyMenu(mn);
        match c.0 {
            1 => {
                let _ = std::process::Command::new(&exe).spawn();
            }
            2 => {
                with(|s| {
                    s.paused = !s.paused;
                    hide_popup(s);
                });
            }
            3 => {
                // tercih kapatılır, açılışta başlatma kaydı silinir
                let _ = super::windows::disable_hover_from_agent();
                let _ = DestroyWindow(h);
            }
            4 => {
                let _ = DestroyWindow(h);
            }
            _ => {}
        }
    }
}

unsafe extern "system" fn main_proc(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let r = std::panic::catch_unwind(|| main_msg(h, m, wp, lp));
    r.unwrap_or(LRESULT(0))
}

fn main_msg(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if m != 0 && with(|s| s.taskbar_created == m).unwrap_or(false) {
        with(|s| tray(s, NIM_ADD));
        return LRESULT(0);
    }
    match m {
        WM_TIMER => {
            with(tick);
            return LRESULT(0);
        }
        WM_RENDERED => {
            let job = unsafe { Box::from_raw(lp.0 as *mut Job) };
            with(|s| {
                let Some((img, lines)) = job.result else { return };
                let c = Cached { path: job.path, mtime: job.mtime, img, size: job.size, lines };
                if job.gen == s.gen {
                    let mut pt = POINT::default();
                    unsafe {
                        let _ = GetCursorPos(&mut pt);
                    }
                    show_popup(s, &c.img, c.size, &c.lines, &c.path, pt, false);
                }
                s.cache.push_front(c);
                s.cache.truncate(12);
            });
            return LRESULT(0);
        }
        WM_SLICERS => {
            let l = unsafe { Box::from_raw(lp.0 as *mut Vec<Slicer>) };
            with(|s| {
                if s.slicers != *l {
                    s.slicers = *l;
                    if s.current.is_some() {
                        redraw_current(s);
                    }
                }
            });
            return LRESULT(0);
        }
        WM_TRAY => {
            let ev = (lp.0 & 0xFFFF) as u32;
            if ev == WM_RBUTTONUP || ev == WM_LBUTTONUP {
                tray_menu(h);
            }
            return LRESULT(0);
        }
        WM_CLOSE => {
            unsafe {
                let _ = DestroyWindow(h);
            }
            return LRESULT(0);
        }
        WM_DESTROY => {
            with(|s| tray(s, NIM_DELETE));
            unsafe { PostQuitMessage(0) };
            return LRESULT(0);
        }
        _ => {}
    }
    unsafe { DefWindowProcW(h, m, wp, lp) }
}

/// Ajanın ana döngüsü. Zaten çalışıyorsa hemen döner.
pub fn run() -> i32 {
    unsafe {
        let Ok(_mx) = CreateMutexW(None, true, w!("Local\\KarvaStudioHoverAgent")) else { return 1 };
        if windows::Win32::Foundation::GetLastError() == windows::Win32::Foundation::ERROR_ALREADY_EXISTS {
            return 0;
        }
        if CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_err() {
            return 4;
        }
        let uia: Option<IUIAutomation> = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).ok();
        if uia.is_none() {
            return 5;
        }
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let Ok(hi) = GetModuleHandleW(None) else { return 6 };
        let cls = wide(AGENT_CLASS);
        let wc = WNDCLASSW { lpfnWndProc: Some(main_proc), hInstance: hi.into(), lpszClassName: PCWSTR(cls.as_ptr()), ..Default::default() };
        RegisterClassW(&wc);
        let pc = WNDCLASSW {
            style: CS_DBLCLKS,
            lpfnWndProc: Some(popup_proc),
            hInstance: hi.into(),
            lpszClassName: POPUP_CLASS,
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            ..Default::default()
        };
        RegisterClassW(&pc);
        let Ok(wnd) = CreateWindowExW(WINDOW_EX_STYLE(0), PCWSTR(cls.as_ptr()), w!("Karva Studio preview"), WINDOW_STYLE(0), 0, 0, 0, 0, None, None, Some(hi.into()), None) else {
            return 7;
        };
        let Ok(popup) = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            POPUP_CLASS,
            w!(""),
            WS_POPUP,
            0,
            0,
            IMG,
            IMG,
            None,
            None,
            Some(hi.into()),
            None,
        ) else {
            return 8;
        };
        let st = State::new(wnd, popup, uia);
        tray(&st, NIM_ADD);
        ST.with(|s| *s.borrow_mut() = Some(st));
        SetTimer(Some(wnd), 1, 60, None);
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        ST.with(|s| *s.borrow_mut() = None);
        CoUninitialize();
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Paneldeki "aç" düğmesine tıklama: iç içe WM_CAPTURECHANGED panik yapmamalı ve dosya açılmalı
    #[test]
    fn popup_button_click_opens_without_panic() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static PANICS: AtomicUsize = AtomicUsize::new(0);
        let me = std::thread::current().id();
        let old = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |i| {
            if std::thread::current().id() == me {
                PANICS.fetch_add(1, Ordering::SeqCst);
            }
            old(i);
        }));
        let dir = std::env::temp_dir().join(format!("karva_click_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (bat, out) = (dir.join("ac.bat"), dir.join("acildi.txt"));
        std::fs::write(&bat, "@echo %~nx1> \"%~dp0acildi.txt\"\r\n").unwrap();
        unsafe {
            let hi = GetModuleHandleW(None).unwrap();
            let wc = WNDCLASSW { lpfnWndProc: Some(popup_proc), hInstance: hi.into(), lpszClassName: w!("KarvaClickTest"), ..Default::default() };
            RegisterClassW(&wc);
            let h = CreateWindowExW(WINDOW_EX_STYLE(0), w!("KarvaClickTest"), w!(""), WS_POPUP, 0, 0, 50, 50, None, None, Some(hi.into()), None).unwrap();
            let mut st = State::new(h, h, None);
            st.exe = bat;
            st.shown = Some(PathBuf::from("model.stl"));
            st.btn = RECT { left: 0, top: 0, right: 40, bottom: 40 };
            ST.with(|s| *s.borrow_mut() = Some(st));
            let at = LPARAM(10 | (10 << 16));
            SendMessageW(h, WM_LBUTTONDOWN, Some(WPARAM(1)), Some(at));
            SendMessageW(h, WM_LBUTTONUP, Some(WPARAM(0)), Some(at));
            ST.with(|s| *s.borrow_mut() = None);
            let _ = DestroyWindow(h);
        }
        for _ in 0..50 {
            if out.exists() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        let ok = out.exists();
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(PANICS.load(Ordering::SeqCst), 0, "tıklama panikledi");
        assert!(ok, "dosya açılmadı");
    }

    /// README görüntüsü: açık Gezgin penceresinde bir dosyanın üzerindeki panel. Fare oynatılmaz; imleç yeri dosya adından
    /// bulunur, gerisi (dosya bulma, çizim, panel) ajanın kendi kodudur. Yalnız dosya listesi alınır: adres çubuğu ve
    /// gezinti bölmesi kişisel veri gösterir.
    /// `SHOT_DIR=<klasör> SHOT_FILE=vase.stl SHOT_OUT=<klasör> cargo test … explorer_shot -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn explorer_shot() {
        let var = |k: &str| std::env::var(k).unwrap();
        let (dir, name, out) = (PathBuf::from(var("SHOT_DIR")), var("SHOT_FILE"), PathBuf::from(var("SHOT_OUT")));
        let stem = Path::new(&name).file_stem().unwrap().to_string_lossy().to_string();
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            let uia: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).unwrap();
            // klasörü gösteren pencere: başlığı klasörün adıyla başlar
            let title = dir.file_name().unwrap().to_string_lossy().to_string();
            let mut root = HWND::default();
            let mut prev = None;
            while let Ok(h) = FindWindowExW(None, prev, w!("CabinetWClass"), PCWSTR::null()) {
                let mut b = [0u16; 260];
                let n = GetWindowTextW(h, &mut b) as usize;
                if String::from_utf16_lossy(&b[..n]).starts_with(&title) {
                    root = h;
                    break;
                }
                prev = Some(h);
            }
            assert!(!root.0.is_null(), "Gezgin penceresi açık değil");
            // öğe adında uzantı görünmeyebilir
            let find = |n: &str| uia.CreatePropertyCondition(UIA_NamePropertyId, &VARIANT::from(BSTR::from(n))).and_then(|c| uia.ElementFromHandle(root)?.FindFirst(TreeScope_Descendants, &c));
            let item = find(&name).or_else(|_| find(&stem)).expect("dosya pencerede yok");
            let r = item.CurrentBoundingRectangle().unwrap();
            let list = uia.ControlViewWalker().unwrap().GetParentElement(&item).unwrap().CurrentBoundingRectangle().unwrap();
            // ayrıntı görünümünde satır geniştir: dosya adının üstünde dur
            let pt = POINT { x: r.left + ((r.right - r.left) / 2).min(60), y: r.top + (r.bottom - r.top) / 2 };
            let path = file_under_cursor(&uia, pt).unwrap_or_else(|| {
                let top = GetAncestor(WindowFromPoint(pt), GA_ROOT);
                panic!("imleç altındaki dosya bulunamadı: nokta {pt:?}, öğe {r:?}, liste {list:?}, üstteki pencere {} (Gezgin {})", class_name(top), top == root)
            });
            assert_eq!(path.file_name().unwrap().to_string_lossy(), name);

            let hi = GetModuleHandleW(None).unwrap();
            let wc = WNDCLASSW { lpfnWndProc: Some(popup_proc), hInstance: hi.into(), lpszClassName: w!("KarvaShot"), ..Default::default() };
            RegisterClassW(&wc);
            let popup = CreateWindowExW(WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, w!("KarvaShot"), w!(""), WS_POPUP, 0, 0, IMG, IMG, None, None, Some(hi.into()), None).unwrap();
            let mut st = State::new(popup, popup, None);
            st.slicers = slicers::list();
            st.scale = monitor_scale(pt);
            let isz = (IMG as f32 * st.scale).round() as i32;
            let mesh = load_mesh(&path, &st.exe).unwrap();
            let img = render(&mesh, isz as u32, &View::default());
            for (lang, tr) in [("tr", true), ("en", false)] {
                st.tr = tr;
                show_popup(&mut st, &img.rgba, isz, &info_lines(&path, &mesh, tr), &path, pt, false);
                std::thread::sleep(std::time::Duration::from_millis(300));
                let (w, h) = (list.right - list.left, list.bottom - list.top);
                let scr = GetDC(None);
                let mem = CreateCompatibleDC(Some(scr));
                let mut bi = BITMAPINFO::default();
                bi.bmiHeader = BITMAPINFOHEADER { biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, ..Default::default() };
                let mut bits: *mut c_void = std::ptr::null_mut();
                let hb = CreateDIBSection(Some(scr), &bi, DIB_RGB_COLORS, &mut bits, None, 0).unwrap();
                let old = SelectObject(mem, hb.into());
                BitBlt(mem, 0, 0, w, h, Some(scr), list.left, list.top, SRCCOPY | CAPTUREBLT).unwrap();
                let _ = DrawIconEx(mem, pt.x - list.left, pt.y - list.top, LoadCursorW(None, IDC_ARROW).unwrap().into(), 0, 0, 0, None, DI_NORMAL | DI_DEFAULTSIZE);
                let _ = GdiFlush();
                let bgra = std::slice::from_raw_parts(bits as *const u8, (w * h * 4) as usize);
                let rgba: Vec<u8> = bgra.chunks_exact(4).flat_map(|p| [p[2], p[1], p[0], 255]).collect();
                std::fs::write(out.join(format!("{lang}-explorer.png")), mesh_core::render::encode_png(&mesh_core::render::Image { rgba, width: w as u32, height: h as u32 })).unwrap();
                SelectObject(mem, old);
                let _ = DeleteObject(hb.into());
                let _ = DeleteDC(mem);
                ReleaseDC(None, scr);
            }
            let _ = DestroyWindow(popup);
        }
    }

    #[test]
    fn numbers() {
        assert_eq!(super::fmt_num(1234567.891, 1, true), "1.234.567,9");
        assert_eq!(super::fmt_num(1234.6, 0, false), "1,235");
        assert_eq!(super::fmt_num(12.0, 1, true), "12,0");
    }
}
