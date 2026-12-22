//! Linux: freedesktop thumbnailer (Nautilus, Nemo, Caja, Thunar/tumbler) ve "Birlikte aç" için .desktop dosyası.
//! Kullanıcı klasörüne yazılır (~/.local/share), yönetici izni gerekmez.

use super::{clean_exts, IntegrationSettings, IntegrationStatus};
use std::path::PathBuf;

const MIME: &[(&str, &[&str])] = &[
    ("stl", &["model/stl", "model/x.stl-ascii", "model/x.stl-binary", "application/sla"]),
    ("obj", &["model/obj", "application/x-tgif"]),
    ("ply", &["model/ply", "application/x-ply"]),
    ("off", &["model/x-off", "application/x-off"]),
    ("3mf", &["model/3mf", "application/vnd.ms-3mfdocument"]),
    ("step", &["model/step", "application/step", "application/x-step"]),
    ("stp", &["model/step", "application/step", "application/x-step"]),
];

fn data_dir() -> PathBuf {
    std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
        .unwrap_or_else(|| PathBuf::from("/tmp"))
}

fn thumbnailer_file() -> PathBuf {
    data_dir().join("thumbnailers/karva-studio.thumbnailer")
}

fn desktop_file() -> PathBuf {
    data_dir().join("applications/karva-studio.desktop")
}

/// `.3bc` proje dosyasının türü
const PROJECT_MIME: &str = "application/x-karva-studio";

fn mime_file() -> PathBuf {
    data_dir().join("mime/packages/karva-studio.xml")
}

fn pref_file() -> PathBuf {
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        .unwrap_or_else(|| PathBuf::from("/tmp"))
        .join("karva-studio/preview-exts")
}

fn mimes(exts: &[String]) -> String {
    let mut v: Vec<&str> = MIME.iter().filter(|(e, _)| exts.iter().any(|x| x == e)).flat_map(|(_, m)| m.iter().copied()).collect();
    v.dedup();
    v.iter().map(|m| format!("{m};")).collect()
}

fn exe() -> Result<PathBuf, String> {
    std::env::current_exe().map_err(|e| e.to_string())
}

fn selected_exts() -> Vec<String> {
    std::fs::read_to_string(pref_file())
        .map(|s| clean_exts(&s.split(';').map(str::to_string).collect::<Vec<_>>()))
        .unwrap_or_else(|_| karva_shell::EXTS.iter().map(|e| e.to_string()).collect())
}

fn write(path: &PathBuf, text: &str) -> Result<(), String> {
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    std::fs::write(path, text).map_err(|e| format!("{}: {e}", path.display()))
}

pub fn status() -> IntegrationStatus {
    IntegrationStatus {
        supported: true,
        hover_supported: false,
        thumbs: thumbnailer_file().exists(),
        hover: false,
        autostart: false,
        open_with: desktop_file().exists(),
        exts: selected_exts(),
    }
}

pub fn set(s: &IntegrationSettings) -> Result<IntegrationStatus, String> {
    let exts = clean_exts(&s.exts);
    write(&pref_file(), &exts.join(";"))?;
    let exe = exe()?;
    if s.thumbs {
        write(
            &thumbnailer_file(),
            &format!("[Thumbnailer Entry]\nTryExec={0}\nExec={0} --thumbnail %i %o %s\nMimeType={1}\n", exe.display(), mimes(&exts)),
        )?;
    } else {
        let _ = std::fs::remove_file(thumbnailer_file());
    }
    if s.open_with {
        let all: Vec<String> = karva_shell::EXTS.iter().map(|e| e.to_string()).collect();
        write(
            &desktop_file(),
            &format!(
                "[Desktop Entry]\nType=Application\nName=Karva Studio\nComment=3D model viewer and editor\nExec=\"{}\" %f\nTerminal=false\nCategories=Graphics;3DGraphics;Viewer;\nMimeType={}{PROJECT_MIME};\n",
                exe.display(),
                mimes(&all)
            ),
        )?;
        write(
            &mime_file(),
            &format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<mime-info xmlns=\"http://www.freedesktop.org/standards/shared-mime-info\">\n  <mime-type type=\"{PROJECT_MIME}\">\n    <comment>Karva Studio Project</comment>\n    <glob pattern=\"*.3bc\"/>\n  </mime-type>\n</mime-info>\n"),
        )?;
        // veritabanı yenilenmeden dosya türü tanınmaz; araç yoksa oturum açılışında yenilenir
        let _ = std::process::Command::new("update-mime-database").arg(data_dir().join("mime")).status();
    } else {
        let _ = std::fs::remove_file(desktop_file());
        let _ = std::fs::remove_file(mime_file());
    }
    Ok(status())
}

/// Eski addan (3D Craftora) kalan dosyaları yeni ada taşır
fn migrate_legacy() {
    let new = pref_file();
    if let Some(dir) = new.parent() {
        let old = dir.with_file_name("3dcraftora");
        if old.is_dir() && !dir.exists() {
            let _ = std::fs::rename(old, dir);
        }
    }
    let data = data_dir();
    let (thumb, desktop, mime) = (data.join("thumbnailers/3dcraftora.thumbnailer"), data.join("applications/3dcraftora.desktop"), data.join("mime/packages/3dcraftora.xml"));
    let (thumbs, open_with) = (thumb.exists(), desktop.exists());
    if !thumbs && !open_with {
        return;
    }
    let s = IntegrationSettings { thumbs, hover: false, autostart: false, open_with, exts: selected_exts(), lang: String::new() };
    if set(&s).is_ok() {
        for f in [thumb, desktop, mime] {
            let _ = std::fs::remove_file(f);
        }
    }
}

/// exe taşındıysa kayıtlar yeni yolla yeniden yazılır
pub fn startup() {
    migrate_legacy();
    let st = status();
    if st.thumbs || st.open_with {
        if let Ok(t) = std::fs::read_to_string(thumbnailer_file()).or_else(|_| std::fs::read_to_string(desktop_file())) {
            if exe().is_ok_and(|e| !t.contains(&*e.to_string_lossy())) {
                let _ = set(&IntegrationSettings { thumbs: st.thumbs, hover: false, autostart: false, open_with: st.open_with, exts: st.exts, lang: String::new() });
            }
        }
    }
}
