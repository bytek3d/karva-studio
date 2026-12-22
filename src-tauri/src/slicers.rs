//! Sistemde kurulu dilimleyicileri (slicer) bulur, tercih edileni saklar ve dosyayı onlarla açar.
//! Windows: STL/3MF "Birlikte aç" işleyicileri + kaldırma kayıtları; varsayılan = .stl'in varsayılan uygulaması.
//! Linux: .desktop dosyaları; varsayılan = `xdg-mime query default model/stl`. macOS: /Applications.

use serde::Serialize;
use std::path::Path;

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Slicer {
    /// açma bilgisi: Windows'ta exe yolu, Linux'ta .desktop yolu, macOS'ta .app yolu
    pub id: String,
    pub name: String,
    /// sistemin varsayılan STL uygulaması
    pub is_default: bool,
}

/// Bilinen dilimleyici adları (küçük harf). Adında "slicer" geçen her uygulama da sayılır.
const KNOWN: &[&str] = &[
    "bambu studio", "bambu-studio", "orca", "prusa", "cura", "creality print", "crealityprint", "chitubox", "lychee",
    "ideamaker", "simplify3d", "anycubic", "photon workshop", "elegoo", "flashprint", "luban", "makerbot", "qidi",
    "voxeldance", "flsun", "slic3r", "kiri", "eufymake", "snapmaker", "raise3d",
];

pub fn is_slicer(name: &str) -> bool {
    let n = name.to_lowercase();
    !n.contains("3dcraft") && !n.contains("craftora") && !n.contains("karva") && (n.contains("slicer") || KNOWN.iter().any(|k| n.contains(k)))
}

/// Varsayılan önce, sonra ada göre sıralı liste
pub fn list() -> Vec<Slicer> {
    let mut v = imp::list();
    let mut seen = std::collections::HashSet::new();
    v.retain(|s| seen.insert(s.id.to_lowercase()));
    v.sort_by(|a, b| b.is_default.cmp(&a.is_default).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())));
    v
}

/// Tercih: kaydedilen (hâlâ kuruluysa), yoksa varsayılan, yoksa ilk
pub fn preferred(list: &[Slicer]) -> Option<&Slicer> {
    let p = pref();
    list.iter().find(|s| p.as_deref().is_some_and(|p| p.eq_ignore_ascii_case(&s.id))).or_else(|| list.first())
}

pub fn pref() -> Option<String> {
    imp::pref()
}

pub fn set_pref(id: &str) -> Result<(), String> {
    imp::set_pref(id)
}

pub fn open(id: &str, file: &Path) -> Result<(), String> {
    imp::open(id, file)
}

#[cfg(windows)]
mod imp {
    use super::{is_slicer, Slicer};
    use karva_shell::PREF_KEY;
    use std::ffi::c_void;
    use std::path::{Path, PathBuf};
    use windows::core::{PCWSTR, PWSTR};
    use windows::Win32::Foundation::ERROR_SUCCESS;
    use windows::Win32::System::Com::{CoInitializeEx, CoTaskMemFree, CoUninitialize, COINIT_APARTMENTTHREADED};
    use windows::Win32::System::Registry::*;
    use windows::Win32::UI::Shell::{AssocQueryStringW, IAssocHandler, SHAssocEnumHandlers, ASSOCF_NONE, ASSOCSTR_EXECUTABLE, ASSOC_FILTER_NONE};

    fn w(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn take(p: PWSTR) -> String {
        if p.is_null() {
            return String::new();
        }
        let s = unsafe { p.to_string().unwrap_or_default() };
        unsafe { CoTaskMemFree(Some(p.0 as *const c_void)) };
        s
    }

    fn reg_str(root: HKEY, sub: &str, name: &str) -> Option<String> {
        let (sub, name) = (w(sub), w(name));
        let mut buf = vec![0u16; 1024];
        let mut n = (buf.len() * 2) as u32;
        let r = unsafe {
            RegGetValueW(root, PCWSTR(sub.as_ptr()), PCWSTR(name.as_ptr()), RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ, None, Some(buf.as_mut_ptr() as *mut c_void), Some(&mut n))
        };
        if r != ERROR_SUCCESS {
            return None;
        }
        let len = buf.iter().position(|&c| c == 0).unwrap_or(0);
        Some(String::from_utf16_lossy(&buf[..len]))
    }

    fn subkeys(root: HKEY, sub: &str) -> Vec<String> {
        let mut out = Vec::new();
        let s = w(sub);
        let mut k = HKEY::default();
        unsafe {
            if RegOpenKeyExW(root, PCWSTR(s.as_ptr()), None, KEY_READ, &mut k) != ERROR_SUCCESS {
                return out;
            }
            for i in 0.. {
                let mut buf = [0u16; 256];
                let mut n = buf.len() as u32;
                if RegEnumKeyExW(k, i, Some(PWSTR(buf.as_mut_ptr())), &mut n, None, None, None, None) != ERROR_SUCCESS {
                    break;
                }
                out.push(String::from_utf16_lossy(&buf[..n as usize]));
            }
            let _ = RegCloseKey(k);
        }
        out
    }

    /// DisplayIcon değeri -> exe yolu (`"C:\a\b.exe",0` gibi)
    fn icon_exe(s: &str) -> Option<PathBuf> {
        let s = s.trim();
        let s = s.rsplit_once(',').filter(|(_, n)| n.trim().parse::<i32>().is_ok()).map_or(s, |(a, _)| a);
        let p = PathBuf::from(s.trim().trim_matches('"'));
        (p.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe")) && p.is_file()).then_some(p)
    }

    fn own_exe(p: &Path) -> bool {
        std::env::current_exe().is_ok_and(|e| e == p) || { let l = p.to_string_lossy().to_lowercase(); l.contains("3dcraft") || l.contains("craftora") || l.contains("karva") }
    }

    fn default_exe(ext: &str) -> Option<String> {
        let (e, verb) = (w(ext), w("open"));
        let mut buf = vec![0u16; 1024];
        let mut n = buf.len() as u32;
        unsafe { AssocQueryStringW(ASSOCF_NONE, ASSOCSTR_EXECUTABLE, PCWSTR(e.as_ptr()), PCWSTR(verb.as_ptr()), Some(PWSTR(buf.as_mut_ptr())), &mut n) }.ok().ok()?;
        let len = buf.iter().position(|&c| c == 0).unwrap_or(0);
        Some(String::from_utf16_lossy(&buf[..len]))
    }

    pub fn list() -> Vec<Slicer> {
        let com = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_ok();
        let mut v: Vec<Slicer> = Vec::new();
        // 1) "Birlikte aç" işleyicileri
        for ext in [".stl", ".3mf", ".obj"] {
            let e = w(ext);
            let Ok(en) = (unsafe { SHAssocEnumHandlers(PCWSTR(e.as_ptr()), ASSOC_FILTER_NONE) }) else { continue };
            loop {
                let mut h: [Option<IAssocHandler>; 1] = [None];
                let mut got = 0u32;
                if unsafe { en.Next(&mut h, Some(&mut got)) }.is_err() || got == 0 {
                    break;
                }
                let Some(h) = h[0].take() else { break };
                let path = unsafe { h.GetName() }.map(take).unwrap_or_default();
                let name = unsafe { h.GetUIName() }.map(take).unwrap_or_default();
                let p = PathBuf::from(&path);
                let file = p.file_stem().map(|f| f.to_string_lossy().to_string()).unwrap_or_default();
                if p.is_file() && !own_exe(&p) && (is_slicer(&name) || is_slicer(&file)) {
                    v.push(Slicer { id: path, name: if name.is_empty() { file } else { name }, is_default: false });
                }
            }
        }
        // 2) kaldırma kayıtları: dosya ilişkisi kurmayan dilimleyiciler
        for (root, base) in [
            (HKEY_LOCAL_MACHINE, r"Software\Microsoft\Windows\CurrentVersion\Uninstall"),
            (HKEY_LOCAL_MACHINE, r"Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall"),
            (HKEY_CURRENT_USER, r"Software\Microsoft\Windows\CurrentVersion\Uninstall"),
        ] {
            for k in subkeys(root, base) {
                let sub = format!(r"{base}\{k}");
                let Some(name) = reg_str(root, &sub, "DisplayName") else { continue };
                if !is_slicer(&name) {
                    continue;
                }
                if let Some(p) = reg_str(root, &sub, "DisplayIcon").and_then(|i| icon_exe(&i)) {
                    let id = p.to_string_lossy().to_string();
                    if !own_exe(&p) && !v.iter().any(|s| s.id.eq_ignore_ascii_case(&id)) {
                        v.push(Slicer { id, name, is_default: false });
                    }
                }
            }
        }
        if let Some(d) = default_exe(".stl").or_else(|| default_exe(".3mf")) {
            for s in &mut v {
                s.is_default = s.id.eq_ignore_ascii_case(&d);
            }
        }
        if com {
            unsafe { CoUninitialize() };
        }
        v
    }

    pub fn pref() -> Option<String> {
        reg_str(HKEY_CURRENT_USER, PREF_KEY, "Slicer").filter(|s| !s.is_empty())
    }

    pub fn set_pref(id: &str) -> Result<(), String> {
        let (k, n, val) = (w(PREF_KEY), w("Slicer"), w(id));
        let r = unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, PCWSTR(k.as_ptr()), PCWSTR(n.as_ptr()), REG_SZ.0, Some(val.as_ptr() as *const c_void), (val.len() * 2) as u32) };
        if r == ERROR_SUCCESS {
            Ok(())
        } else {
            Err(format!("kayıt yazılamadı ({})", r.0))
        }
    }

    pub fn open(id: &str, file: &Path) -> Result<(), String> {
        let exe = PathBuf::from(id);
        let mut c = std::process::Command::new(&exe);
        c.arg(file);
        if let Some(d) = exe.parent() {
            c.current_dir(d);
        }
        c.spawn().map(|_| ()).map_err(|e| e.to_string())
    }
}

#[cfg(target_os = "linux")]
mod imp {
    use super::{is_slicer, Slicer};
    use std::path::{Path, PathBuf};

    fn home() -> PathBuf {
        std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default()
    }

    fn app_dirs() -> Vec<PathBuf> {
        let data_home = std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).unwrap_or_else(|| home().join(".local/share"));
        let mut v = vec![data_home.join("applications"), data_home.join("flatpak/exports/share/applications")];
        let dirs = std::env::var("XDG_DATA_DIRS").unwrap_or_else(|_| "/usr/local/share:/usr/share".into());
        v.extend(dirs.split(':').filter(|d| !d.is_empty()).map(|d| PathBuf::from(d).join("applications")));
        v.push("/var/lib/flatpak/exports/share/applications".into());
        v
    }

    fn entry(text: &str, key: &str) -> Option<String> {
        let mut in_main = false;
        for l in text.lines() {
            let l = l.trim();
            if l.starts_with('[') {
                in_main = l == "[Desktop Entry]";
            } else if in_main {
                if let Some(v) = l.strip_prefix(key).and_then(|r| r.trim_start().strip_prefix('=')) {
                    return Some(v.trim().to_string());
                }
            }
        }
        None
    }

    pub fn list() -> Vec<Slicer> {
        let default = std::process::Command::new("xdg-mime")
            .args(["query", "default", "model/stl"])
            .output()
            .ok()
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
            .unwrap_or_default();
        let mut v = Vec::new();
        let mut names = std::collections::HashSet::new();
        for d in app_dirs() {
            let Ok(rd) = std::fs::read_dir(&d) else { continue };
            for e in rd.flatten() {
                let p = e.path();
                if p.extension().is_none_or(|x| x != "desktop") {
                    continue;
                }
                let Ok(t) = std::fs::read_to_string(&p) else { continue };
                let (Some(name), Some(_)) = (entry(&t, "Name"), entry(&t, "Exec")) else { continue };
                if entry(&t, "NoDisplay").as_deref() == Some("true") || !is_slicer(&name) || !names.insert(name.to_lowercase()) {
                    continue;
                }
                let is_default = !default.is_empty() && p.file_name().is_some_and(|f| f.to_string_lossy() == default);
                v.push(Slicer { id: p.to_string_lossy().to_string(), name, is_default });
            }
        }
        v
    }

    fn pref_file() -> PathBuf {
        std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).unwrap_or_else(|| home().join(".config")).join("karva-studio/slicer")
    }

    pub fn pref() -> Option<String> {
        std::fs::read_to_string(pref_file()).ok().map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
    }

    pub fn set_pref(id: &str) -> Result<(), String> {
        let f = pref_file();
        if let Some(d) = f.parent() {
            std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
        }
        std::fs::write(f, id).map_err(|e| e.to_string())
    }

    /// Exec satırı: %f/%F/%u/%U dosyayla değişir, diğer alan kodları atılır
    pub(super) fn exec_args(exec: &str, file: &Path) -> Vec<String> {
        let mut args = Vec::new();
        let mut cur = String::new();
        let mut quoted = false;
        for c in exec.chars() {
            match c {
                '"' => quoted = !quoted,
                ' ' if !quoted => {
                    if !cur.is_empty() {
                        args.push(std::mem::take(&mut cur));
                    }
                }
                _ => cur.push(c),
            }
        }
        if !cur.is_empty() {
            args.push(cur);
        }
        let f = file.to_string_lossy().to_string();
        let mut used = false;
        let mut out: Vec<String> = args
            .into_iter()
            .filter_map(|a| match a.as_str() {
                "%f" | "%F" | "%u" | "%U" => {
                    used = true;
                    Some(f.clone())
                }
                s if s.len() == 2 && s.starts_with('%') => None,
                _ => Some(a),
            })
            .collect();
        if !used {
            out.push(f);
        }
        out
    }

    pub fn open(id: &str, file: &Path) -> Result<(), String> {
        let t = std::fs::read_to_string(id).map_err(|e| e.to_string())?;
        let exec = entry(&t, "Exec").ok_or("Exec yok")?;
        let a = exec_args(&exec, file);
        let (cmd, rest) = a.split_first().ok_or("Exec boş")?;
        std::process::Command::new(cmd).args(rest).spawn().map(|_| ()).map_err(|e| e.to_string())
    }
}

#[cfg(target_os = "macos")]
mod imp {
    use super::{is_slicer, Slicer};
    use std::path::{Path, PathBuf};

    fn home() -> PathBuf {
        std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default()
    }

    pub fn list() -> Vec<Slicer> {
        let mut v = Vec::new();
        for d in [PathBuf::from("/Applications"), home().join("Applications")] {
            let Ok(rd) = std::fs::read_dir(&d) else { continue };
            for e in rd.flatten() {
                let p = e.path();
                let Some(stem) = p.file_stem().map(|s| s.to_string_lossy().to_string()) else { continue };
                if p.extension().is_some_and(|x| x == "app") && is_slicer(&stem) {
                    v.push(Slicer { id: p.to_string_lossy().to_string(), name: stem, is_default: false });
                }
            }
        }
        v
    }

    fn pref_file() -> PathBuf {
        home().join("Library/Application Support/Karva Studio/slicer")
    }

    pub fn pref() -> Option<String> {
        std::fs::read_to_string(pref_file()).ok().map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
    }

    pub fn set_pref(id: &str) -> Result<(), String> {
        let f = pref_file();
        if let Some(d) = f.parent() {
            std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
        }
        std::fs::write(f, id).map_err(|e| e.to_string())
    }

    pub fn open(id: &str, file: &Path) -> Result<(), String> {
        std::process::Command::new("open").arg("-a").arg(id).arg(file).spawn().map(|_| ()).map_err(|e| e.to_string())
    }
}

#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
mod imp {
    use super::Slicer;
    use std::path::Path;
    pub fn list() -> Vec<Slicer> {
        Vec::new()
    }
    pub fn pref() -> Option<String> {
        None
    }
    pub fn set_pref(_: &str) -> Result<(), String> {
        Err("desteklenmiyor".into())
    }
    pub fn open(_: &str, _: &Path) -> Result<(), String> {
        Err("desteklenmiyor".into())
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn names() {
        for n in ["Bambu Studio", "OrcaSlicer", "PrusaSlicer 2.8", "UltiMaker Cura 5.7", "Creality Print 7.0", "CHITUBOX Basic"] {
            assert!(super::is_slicer(n), "{n}");
        }
        for n in ["Blender 4.3", "3D Viewer", "Karva Studio", "MeshLab", "Paint 3D"] {
            assert!(!super::is_slicer(n), "{n}");
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn exec_parse() {
        let a = super::imp::exec_args(r#"env "A=1" /opt/orca/orca-slicer %U --x"#, std::path::Path::new("/t/a b.stl"));
        assert_eq!(a, ["env", "A=1", "/opt/orca/orca-slicer", "/t/a b.stl", "--x"]);
    }

    /// Bu makinedeki listeyi yazdırır: cargo test -p karva-studio slicers -- --ignored --nocapture
    #[test]
    #[ignore]
    fn print_list() {
        let l = super::list();
        for s in &l {
            println!("{}{}  ->  {}", s.name, if s.is_default { " (varsayılan)" } else { "" }, s.id);
        }
        println!("tercih: {:?}", super::preferred(&l).map(|s| &s.name));
    }
}
