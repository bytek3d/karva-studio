//! Dosya yöneticisi entegrasyonu: küçük resim, "Birlikte aç" kaydı, fareyle önizleme.
//! Windows: Gezgin (HKCU kaydı, gömülü COM DLL). Linux: freedesktop thumbnailer + .desktop. macOS: henüz yok.

use serde::{Deserialize, Serialize};

#[cfg(windows)]
pub mod hover;
#[cfg(windows)]
pub mod splash;
#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use self::windows::{cleanup, set, set_lang, startup, status};

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
pub use self::linux::{set, startup, status};

#[derive(Serialize, Clone, Default)]
#[serde(rename_all = "camelCase")]
pub struct IntegrationStatus {
    /// bu platformda entegrasyon var mı
    pub supported: bool,
    /// fareyle önizleme bu platformda var mı
    pub hover_supported: bool,
    pub thumbs: bool,
    pub hover: bool,
    /// fareyle önizleme oturum açılışında başlasın
    pub autostart: bool,
    /// "Birlikte aç" listesinde
    pub open_with: bool,
    /// önizlenecek uzantılar
    pub exts: Vec<String>,
}

#[derive(Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct IntegrationSettings {
    pub thumbs: bool,
    pub hover: bool,
    pub autostart: bool,
    pub open_with: bool,
    pub exts: Vec<String>,
    /// arayüz dili (önizleme paneli metinleri için)
    #[serde(default)]
    pub lang: String,
}

#[cfg(not(any(windows, target_os = "linux")))]
pub fn status() -> IntegrationStatus {
    IntegrationStatus::default()
}

#[cfg(not(any(windows, target_os = "linux")))]
pub fn set(_s: &IntegrationSettings) -> Result<IntegrationStatus, String> {
    Err("Bu platformda dosya yöneticisi entegrasyonu henüz yok".into())
}

#[cfg(not(any(windows, target_os = "linux")))]
pub fn startup() {}

/// `--thumbnail girdi çıktı.png boyut`: küçük resmi PNG olarak yazar (Linux thumbnailer ve testler için).
pub fn run_thumbnail_cli(args: &[std::ffi::OsString]) -> i32 {
    let (Some(input), Some(output)) = (args.first(), args.get(1)) else { return 2 };
    let size: u32 = args.get(2).and_then(|s| s.to_str()).and_then(|s| s.parse().ok()).unwrap_or(256).clamp(16, 1024);
    let input = std::path::Path::new(input);
    let r = (|| -> Result<(), String> {
        let data = std::fs::read(input).map_err(|e| e.to_string())?;
        if data.len() > karva_shell::MAX_FILE {
            return Err("dosya çok büyük".into());
        }
        let exe = std::env::current_exe().ok();
        let mesh = karva_shell::load_any(&data, input.to_str(), exe.as_deref())?;
        let img = mesh_core::render::render(&mesh, size, &mesh_core::render::View::default());
        std::fs::write(output, mesh_core::render::encode_png(&img)).map_err(|e| e.to_string())
    })();
    match r {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("{e}");
            1
        }
    }
}

/// Seçimde geçersiz uzantılar atılır; boşsa hepsi
pub(crate) fn clean_exts(exts: &[String]) -> Vec<String> {
    let mut v: Vec<String> = exts
        .iter()
        .map(|e| e.trim().trim_start_matches('.').to_ascii_lowercase())
        .filter(|e| karva_shell::EXTS.contains(&e.as_str()))
        .collect();
    v.sort();
    v.dedup();
    v
}
