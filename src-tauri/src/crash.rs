//! Açılış ve çökme günlüğü. Yayın exe'sinde konsol yoktur: panik ya da sistem hatası sessizce kapanma gibi görünür.
//! Dosya: Windows `%LOCALAPPDATA%\KarvaStudio\log.txt`, diğerleri geçici klasör. Dışarı gönderilmez.

use std::io::Write;
use std::path::PathBuf;

const MAX: u64 = 256 * 1024;

pub fn log_path() -> PathBuf {
    match std::env::var_os("LOCALAPPDATA") {
        Some(b) if cfg!(windows) => PathBuf::from(b).join("KarvaStudio").join("log.txt"),
        _ => std::env::temp_dir().join("karva-studio-log.txt"),
    }
}

/// Bir satır ekler; hata olursa sessizce geçer (günlük uygulamayı durdurmamalı)
pub fn log(text: &str) {
    let path = log_path();
    if let Some(d) = path.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let big = std::fs::metadata(&path).is_ok_and(|m| m.len() > MAX);
    let file = std::fs::OpenOptions::new().create(true).write(true).append(!big).truncate(big).open(&path);
    if let Ok(mut f) = file {
        let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        // gün içi saat (UTC) + Unix zamanı: ek paket olmadan sıralanabilir
        let _ = writeln!(f, "{t} {:02}:{:02}:{:02}Z [{}] {text}", t / 3600 % 24, t / 60 % 60, t % 60, std::process::id());
    }
}

/// Günlüğe yazar ve kullanıcıya gösterir
pub fn fatal(text: &str) {
    log(&format!("HATA {text}"));
    #[cfg(windows)]
    unsafe {
        use windows::core::HSTRING;
        use windows::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR, MB_OK, MB_SETFOREGROUND};
        let body = format!("Karva Studio beklenmedik biçimde kapandı.\nKarva Studio closed unexpectedly.\n\n{text}\n\n{}", log_path().display());
        MessageBoxW(None, &HSTRING::from(body), &HSTRING::from("Karva Studio"), MB_OK | MB_ICONERROR | MB_SETFOREGROUND);
    }
    #[cfg(not(windows))]
    eprintln!("{text}");
}

/// Erişim ihlali gibi, Rust paniği olmayan hatalar
#[cfg(windows)]
unsafe extern "system" fn on_exception(p: *const windows::Win32::System::Diagnostics::Debug::EXCEPTION_POINTERS) -> i32 {
    let rec = p.as_ref().and_then(|p| p.ExceptionRecord.as_ref());
    let (code, addr) = rec.map_or((0, 0), |r| (r.ExceptionCode.0, r.ExceptionAddress as usize));
    let base = windows::Win32::System::LibraryLoader::GetModuleHandleW(None).map_or(0, |h| h.0 as usize);
    fatal(&format!("Sistem hatası 0x{code:08X}, adres exe+0x{:X}", addr.wrapping_sub(base)));
    0 // EXCEPTION_CONTINUE_SEARCH: Windows hata bildirimi de çalışsın
}

/// Windows sürümü (yapı numarası); diğerlerinde işletim sistemi adı
fn os_version() -> String {
    #[cfg(windows)]
    unsafe {
        use windows::core::w;
        use windows::Win32::System::Registry::{RegGetValueW, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ};
        let read = |name| {
            let mut b = [0u16; 128];
            let mut n = 256u32;
            let key = w!(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion");
            let r = RegGetValueW(HKEY_LOCAL_MACHINE, key, name, RRF_RT_REG_SZ, None, Some(b.as_mut_ptr().cast()), Some(&mut n));
            if r.is_err() { String::new() } else { String::from_utf16_lossy(&b[..b.iter().position(|&c| c == 0).unwrap_or(0)]) }
        };
        format!("Windows {} yapı {}", read(w!("DisplayVersion")), read(w!("CurrentBuild")))
    }
    #[cfg(not(windows))]
    std::env::consts::OS.into()
}

/// `window`: ana uygulama (hata penceresi gösterir); önizleme ajanı yalnız günlüğe yazar
pub fn init(window: bool) {
    let args: Vec<String> = std::env::args_os().map(|a| a.to_string_lossy().into_owned()).collect();
    log(&format!("başladı {} | {} | {args:?}", crate::VERSION, os_version()));
    if window {
        // pencere açılmadan: WebView2 yoksa ya da bozuksa burada görünür
        log(&format!("webview: {}", tauri::webview_version().unwrap_or_else(|e| format!("yok ({e})"))));
    }
    std::panic::set_hook(Box::new(move |i| {
        let msg = i.payload().downcast_ref::<&str>().map(|s| s.to_string()).or_else(|| i.payload().downcast_ref::<String>().cloned()).unwrap_or_default();
        let at = i.location().map(|l| format!("{}:{}", l.file(), l.line())).unwrap_or_default();
        let text = format!("{msg} ({at})");
        // komut iş parçacığındaki panik yakalanır, arayüz hatayı gösterir; ana iş parçacığındaki programı kapatır
        if window && std::thread::current().name() == Some("main") { fatal(&text) } else { log(&format!("HATA {text}")) }
    }));
    #[cfg(windows)]
    if window {
        unsafe { windows::Win32::System::Diagnostics::Debug::SetUnhandledExceptionFilter(Some(on_exception)) };
    }
    // günlüğü sınamak için: --crash-test panic | fault
    if let Some(k) = args.iter().position(|a| a == "--crash-test") {
        if args.get(k + 1).is_some_and(|a| a == "fault") {
            unsafe { std::ptr::write_volatile(std::hint::black_box(8usize) as *mut u8, 0) };
        }
        panic!("deneme");
    }
}
