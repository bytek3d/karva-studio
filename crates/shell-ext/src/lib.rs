//! Karva Studio Windows Gezgini eklentisi: 3B dosyalar için küçük resim sağlayıcı (IThumbnailProvider).
//! DLL uygulama exe'sine gömülür; uygulama onu %LOCALAPPDATA%\KarvaStudio\shell altına çıkarıp yalnız bu kullanıcı için
//! (HKCU) kaydeder. Gezgin içinde çalıştığı için her giriş noktası paniği yakalar (profil `shell`: panic=unwind).
//! Ortak sabitler ve dosya yükleme uygulama tarafından da (fareyle önizleme) kullanılır.

/// Küçük resim sağlayıcı sınıf kimliği
pub const CLSID_STR: &str = "{EA1453F5-2E49-49A5-B441-0D5C6F49FE7F}";
/// Windows'un IThumbnailProvider kabuk uzantısı anahtarı
pub const THUMB_SHELLEX: &str = "{e357fccd-a995-4576-b01f-234630154e96}";
/// Ayarlar: HKCU\Software\KarvaStudio\Preview ("Exe" = uygulama yolu, "Exts" = "stl;obj;...")
pub const PREF_KEY: &str = r"Software\KarvaStudio\Preview";
/// Önizlenebilen uzantılar
pub const EXTS: [&str; 7] = ["stl", "obj", "ply", "off", "3mf", "step", "stp"];
/// Bu boyuttan büyük dosyaların küçük resmi çizilmez (Gezgin donmasın)
pub const MAX_FILE: usize = 768 * 1024 * 1024;
/// STEP çevirisinde beklenecek en uzun süre
pub const STEP_TIMEOUT_MS: u64 = 30_000;

/// Dosya verisini ağa çevirir. STEP ise `exe --step-convert` alt işlemiyle (panik/çökme yalıtımı) çevrilir.
pub fn load_any(data: &[u8], name_hint: Option<&str>, exe: Option<&std::path::Path>) -> Result<mesh_core::Mesh, String> {
    use mesh_core::io::{self, Format};
    let fmt = name_hint.and_then(|n| Format::from_path(std::path::Path::new(n)));
    let is_step = fmt == Some(Format::Step) || data.starts_with(b"ISO-10303");
    if !is_step {
        return io::load_bytes(data, fmt);
    }
    let exe = exe.ok_or("STEP çevirici bulunamadı")?;
    step_via_exe(data, exe)
}

fn step_via_exe(data: &[u8], exe: &std::path::Path) -> Result<mesh_core::Mesh, String> {
    use std::process::{Command, Stdio};
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::time::{Duration, Instant};
    static N: AtomicU32 = AtomicU32::new(0);
    let k = N.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir();
    let input = dir.join(format!("karva_th_{}_{k}.step", std::process::id()));
    let output = dir.join(format!("karva_th_{}_{k}.stl", std::process::id()));
    std::fs::write(&input, data).map_err(|e| e.to_string())?;
    let mut cmd = Command::new(exe);
    cmd.arg("--step-convert").arg(&input).arg(&output).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let r = (|| {
        let mut ch = cmd.spawn().map_err(|e| e.to_string())?;
        let t0 = Instant::now();
        loop {
            if let Some(st) = ch.try_wait().map_err(|e| e.to_string())? {
                if !st.success() {
                    return Err("STEP çevrilemedi".to_string());
                }
                break;
            }
            if t0.elapsed() > Duration::from_millis(STEP_TIMEOUT_MS) {
                let _ = ch.kill();
                let _ = ch.wait();
                return Err("STEP çevirisi zaman aşımı".into());
            }
            std::thread::sleep(Duration::from_millis(15));
        }
        mesh_core::io::load(&output)
    })();
    let _ = std::fs::remove_file(&input);
    let _ = std::fs::remove_file(&output);
    r
}

#[cfg(windows)]
mod com;
#[cfg(windows)]
pub use com::{read_pref, DllCanUnloadNow, DllGetClassObject};
