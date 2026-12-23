//! Windows Gezgini: gömülü küçük resim DLL'i, HKCU kaydı (yönetici izni gerekmez), "Birlikte aç", fareyle önizleme ajanı.
//! Başka bir uygulamanın uzantı bağını açarken eskisini saklarız, kapatınca geri koyarız.

use super::{clean_exts, IntegrationSettings, IntegrationStatus};
use karva_shell::{CLSID_STR, EXTS, PREF_KEY, THUMB_SHELLEX};
use std::ffi::c_void;
use std::path::PathBuf;
use windows::core::PCWSTR;
use windows::Win32::System::Registry::{
    RegCloseKey, RegCopyTreeW, RegCreateKeyExW, RegDeleteKeyValueW, RegOpenKeyExW, KEY_READ, RegDeleteTreeW, RegGetValueW, RegSetValueExW, HKEY, HKEY_CURRENT_USER, KEY_ALL_ACCESS,
    REG_DWORD, REG_OPTION_NON_VOLATILE, REG_SZ, RRF_RT_REG_SZ,
};
use windows::Win32::UI::Shell::{SHChangeNotify, SHCNE_ASSOCCHANGED, SHCNF_IDLIST};

static DLL: &[u8] = include_bytes!(env!("SHELL_DLL"));
const PROGID: &str = "KarvaStudio.Model";
const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN_NAME: &str = "KarvaStudioPreview";
const APPROVED: &str = r"Software\Microsoft\Windows\CurrentVersion\Shell Extensions\Approved";
pub const AGENT_ARG: &str = "--preview-agent";
pub const AGENT_CLASS: &str = "KarvaStudioHoverAgent";

fn w(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn reg_set(sub: &str, name: Option<&str>, val: &str) -> Result<(), String> {
    unsafe {
        let mut k = HKEY::default();
        RegCreateKeyExW(HKEY_CURRENT_USER, PCWSTR(w(sub).as_ptr()), None, PCWSTR::null(), REG_OPTION_NON_VOLATILE, KEY_ALL_ACCESS, None, &mut k, None)
            .ok()
            .map_err(|e| format!("Kayıt defteri yazılamadı ({sub}): {e}"))?;
        let data = w(val);
        let bytes = std::slice::from_raw_parts(data.as_ptr() as *const u8, data.len() * 2);
        let nm = name.map(w);
        let r = RegSetValueExW(k, nm.as_ref().map_or(PCWSTR::null(), |v| PCWSTR(v.as_ptr())), None, REG_SZ, Some(bytes));
        let _ = RegCloseKey(k);
        r.ok().map_err(|e| format!("Kayıt defteri değeri yazılamadı ({sub}): {e}"))
    }
}

fn reg_set_dword(sub: &str, name: &str, val: u32) -> Result<(), String> {
    unsafe {
        let mut k = HKEY::default();
        RegCreateKeyExW(HKEY_CURRENT_USER, PCWSTR(w(sub).as_ptr()), None, PCWSTR::null(), REG_OPTION_NON_VOLATILE, KEY_ALL_ACCESS, None, &mut k, None)
            .ok()
            .map_err(|e| format!("Kayıt defteri yazılamadı ({sub}): {e}"))?;
        let r = RegSetValueExW(k, PCWSTR(w(name).as_ptr()), None, REG_DWORD, Some(&val.to_le_bytes()));
        let _ = RegCloseKey(k);
        r.ok().map_err(|e| format!("Kayıt defteri değeri yazılamadı ({sub}): {e}"))
    }
}

fn reg_get(sub: &str, name: Option<&str>) -> Option<String> {
    let mut buf = vec![0u16; 2048];
    let mut n = (buf.len() * 2) as u32;
    let nm = name.map(w);
    let r = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            PCWSTR(w(sub).as_ptr()),
            nm.as_ref().map_or(PCWSTR::null(), |v| PCWSTR(v.as_ptr())),
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr() as *mut c_void),
            Some(&mut n),
        )
    };
    if r.is_err() {
        return None;
    }
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    Some(String::from_utf16_lossy(&buf[..len]))
}

fn reg_del_tree(sub: &str) {
    unsafe {
        let _ = RegDeleteTreeW(HKEY_CURRENT_USER, PCWSTR(w(sub).as_ptr()));
    }
}

fn reg_del_value(sub: &str, name: &str) {
    unsafe {
        let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, PCWSTR(w(sub).as_ptr()), PCWSTR(w(name).as_ptr()));
    }
}

fn notify_assoc() {
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None) }
}

fn exe() -> Result<PathBuf, String> {
    std::env::current_exe().map_err(|e| e.to_string())
}

// ------------------------------------------------------------------ DLL

fn shell_dir() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    base.join("KarvaStudio").join("shell")
}

/// İçerik özetiyle adlandırılır: Gezgin eski DLL'i kilitli tutsa da yeni sürüm yanına yazılabilir
fn dll_name() -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in DLL {
        h = (h ^ *b as u64).wrapping_mul(0x0100_0000_01b3);
    }
    format!("karva_shell_{h:016x}.dll")
}

fn ensure_dll() -> Result<PathBuf, String> {
    let dir = shell_dir();
    std::fs::create_dir_all(&dir).map_err(|e| format!("Klasör oluşturulamadı: {e}"))?;
    let name = dll_name();
    let path = dir.join(&name);
    if std::fs::metadata(&path).map(|m| m.len() != DLL.len() as u64).unwrap_or(true) {
        let tmp = dir.join(format!("{name}.tmp"));
        std::fs::write(&tmp, DLL).map_err(|e| format!("DLL yazılamadı: {e}"))?;
        std::fs::rename(&tmp, &path).map_err(|e| format!("DLL yerleştirilemedi: {e}"))?;
    }
    // eski sürümler: kilitliyse sonraki açılışta silinir
    if let Ok(rd) = std::fs::read_dir(&dir) {
        for e in rd.flatten() {
            let n = e.file_name().to_string_lossy().to_string();
            if n.starts_with("karva_shell_") && n != name {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
    Ok(path)
}

// ------------------------------------------------------------------ küçük resim

fn clsid_key() -> String {
    format!(r"Software\Classes\CLSID\{CLSID_STR}")
}

fn ext_keys(e: &str) -> [String; 2] {
    [
        format!(r"Software\Classes\.{e}\ShellEx\{THUMB_SHELLEX}"),
        format!(r"Software\Classes\SystemFileAssociations\.{e}\ShellEx\{THUMB_SHELLEX}"),
    ]
}

fn thumbs_enabled() -> bool {
    reg_get(&format!(r"{}\InprocServer32", clsid_key()), None).is_some()
}

fn selected_exts() -> Vec<String> {
    match reg_get(PREF_KEY, Some("Exts")) {
        Some(v) => clean_exts(&v.split(';').map(str::to_string).collect::<Vec<_>>()),
        None => EXTS.iter().map(|e| e.to_string()).collect(),
    }
}

/// Uzantı anahtarlarını bize bağlar; başka bir CLSID varsa onu "Prev.<i>.<ext>" olarak saklar.
fn bind_ext(e: &str) -> Result<(), String> {
    for (i, k) in ext_keys(e).iter().enumerate() {
        if let Some(old) = reg_get(k, None) {
            if !old.eq_ignore_ascii_case(CLSID_STR) {
                reg_set(PREF_KEY, Some(&format!("Prev.{i}.{e}")), &old)?;
            }
        }
        reg_set(k, None, CLSID_STR)?;
    }
    Ok(())
}

/// Bizim bağımızı kaldırır, varsa öncekini geri koyar (başkasının bağına dokunmaz).
fn unbind_ext(e: &str) {
    for (i, k) in ext_keys(e).iter().enumerate() {
        if reg_get(k, None).is_some_and(|v| v.eq_ignore_ascii_case(CLSID_STR)) {
            let prev_name = format!("Prev.{i}.{e}");
            match reg_get(PREF_KEY, Some(&prev_name)) {
                Some(prev) => {
                    let _ = reg_set(k, None, &prev);
                    reg_del_value(PREF_KEY, &prev_name);
                }
                None => reg_del_tree(k),
            }
        }
    }
}

fn set_thumbs(on: bool, exts: &[String]) -> Result<(), String> {
    for e in EXTS {
        unbind_ext(e);
    }
    if on {
        let dll = ensure_dll()?;
        let ck = clsid_key();
        reg_set(&ck, None, "Karva Studio 3D Thumbnail")?;
        reg_set(&format!(r"{ck}\InprocServer32"), None, &dll.to_string_lossy())?;
        reg_set(&format!(r"{ck}\InprocServer32"), Some("ThreadingModel"), "Apartment")?;
        // Windows'un yalıtım yardımcısı HKCU kaydını görmüyor: Gezgin içinde çalışır (DLL paniği yakalar)
        reg_set_dword(&ck, "DisableProcessIsolation", 1)?;
        reg_set(APPROVED, Some(CLSID_STR), "Karva Studio 3D Thumbnail")?;
        for e in exts {
            bind_ext(e)?;
        }
    } else {
        reg_del_tree(&clsid_key());
        reg_del_value(APPROVED, CLSID_STR);
    }
    Ok(())
}

// ------------------------------------------------------------------ Birlikte aç

fn open_with_enabled() -> bool {
    reg_get(&format!(r"Software\Classes\{PROGID}\shell\open\command"), None).is_some()
}

fn set_open_with(on: bool) -> Result<(), String> {
    let pk = format!(r"Software\Classes\{PROGID}");
    if on {
        let exe = exe()?;
        let exe_s = exe.to_string_lossy();
        reg_set(&pk, None, "3D Model (Karva Studio)")?;
        reg_set(&format!(r"{pk}\DefaultIcon"), None, &format!("\"{exe_s}\",0"))?;
        reg_set(&format!(r"{pk}\shell\open\command"), None, &format!("\"{exe_s}\" \"%1\""))?;
        let app = format!(r"Software\Classes\Applications\{}", exe.file_name().unwrap_or_default().to_string_lossy());
        reg_set(&app, Some("FriendlyAppName"), "Karva Studio")?;
        reg_set(&format!(r"{app}\shell\open\command"), None, &format!("\"{exe_s}\" \"%1\""))?;
        for e in EXTS {
            reg_set(&format!(r"Software\Classes\.{e}\OpenWithProgids"), Some(PROGID), "")?;
            reg_set(&format!(r"{app}\SupportedTypes"), Some(&format!(".{e}")), "")?;
        }
    } else {
        for e in EXTS {
            reg_del_value(&format!(r"Software\Classes\.{e}\OpenWithProgids"), PROGID);
        }
        if let Ok(exe) = exe() {
            reg_del_tree(&format!(r"Software\Classes\Applications\{}", exe.file_name().unwrap_or_default().to_string_lossy()));
        }
        reg_del_tree(&pk);
    }
    Ok(())
}

// ------------------------------------------------------------------ proje dosyası (.3bc)

const PROJECT_EXT: &str = r"Software\Classes\.3bc";
const PROJECT_ID: &str = "KarvaStudio.Project";

/// Uygulamanın kendi dosya türü: çift tıklayınca bu exe açar. Uzantı başka bir programdaysa dokunulmaz. Dönen: değişti mi
fn bind_project() -> Result<bool, String> {
    let (pk, exe) = (format!(r"Software\Classes\{PROJECT_ID}"), exe()?);
    let cmd = format!("\"{}\" \"%1\"", exe.display());
    let owner = reg_get(PROJECT_EXT, None).filter(|o| !o.is_empty());
    if owner.as_deref().is_some_and(|o| o != PROJECT_ID) || (owner.is_some() && reg_get(&format!(r"{pk}\shell\open\command"), None).as_deref() == Some(&*cmd)) {
        return Ok(false);
    }
    reg_set(&pk, None, "Karva Studio Project")?;
    reg_set(&format!(r"{pk}\DefaultIcon"), None, &format!("\"{}\",0", exe.display()))?;
    reg_set(&format!(r"{pk}\shell\open\command"), None, &cmd)?;
    reg_set(PROJECT_EXT, None, PROJECT_ID)?;
    Ok(true)
}

fn unbind_project() {
    if reg_get(PROJECT_EXT, None).as_deref() == Some(PROJECT_ID) {
        reg_del_tree(PROJECT_EXT);
    }
    reg_del_tree(&format!(r"Software\Classes\{PROJECT_ID}"));
}

// ------------------------------------------------------------------ fareyle önizleme ajanı

fn hover_enabled() -> bool {
    reg_get(PREF_KEY, Some("Hover")).as_deref() == Some("1")
}

fn autostart_pref() -> bool {
    reg_get(PREF_KEY, Some("Autostart")).as_deref() != Some("0")
}

fn set_run(on: bool) -> Result<(), String> {
    if on {
        reg_set(RUN_KEY, Some(RUN_NAME), &format!("\"{}\" {AGENT_ARG}", exe()?.display()))
    } else {
        reg_del_value(RUN_KEY, RUN_NAME);
        Ok(())
    }
}

fn agent_window() -> isize {
    use windows::Win32::UI::WindowsAndMessaging::FindWindowW;
    unsafe { FindWindowW(PCWSTR(w(AGENT_CLASS).as_ptr()), PCWSTR::null()).map(|h| h.0 as isize).unwrap_or(0) }
}

fn spawn_agent() -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    if agent_window() != 0 {
        return Ok(());
    }
    std::process::Command::new(exe()?)
        .arg(AGENT_ARG)
        .creation_flags(0x0800_0000 | 0x0000_0008) // CREATE_NO_WINDOW | DETACHED_PROCESS
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("Önizleme başlatılamadı: {e}"))
}

fn stop_agent() {
    use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_CLOSE};
    let h = agent_window();
    if h == 0 {
        return;
    }
    unsafe {
        let _ = PostMessageW(Some(HWND(h as *mut c_void)), WM_CLOSE, WPARAM(0), LPARAM(0));
    }
    for _ in 0..30 {
        std::thread::sleep(std::time::Duration::from_millis(100));
        if agent_window() == 0 {
            break;
        }
    }
}

/// Tepsi menüsünden "Fareyle önizlemeyi kapat"
pub fn disable_hover_from_agent() -> Result<(), String> {
    reg_set(PREF_KEY, Some("Hover"), "0")?;
    set_run(false)
}

// ------------------------------------------------------------------ dış arayüz

pub fn status() -> IntegrationStatus {
    IntegrationStatus {
        supported: true,
        hover_supported: true,
        thumbs: thumbs_enabled(),
        hover: hover_enabled(),
        autostart: autostart_pref(),
        open_with: open_with_enabled(),
        exts: selected_exts(),
    }
}

/// Yalnız değiştiyse yazar; panel dili her gösterimde okur
pub fn set_lang(lang: &str) {
    if karva_shell::read_pref("Lang").as_deref() != Some(lang) {
        let _ = reg_set(PREF_KEY, Some("Lang"), lang);
    }
}

pub fn set(s: &IntegrationSettings) -> Result<IntegrationStatus, String> {
    reg_set(PREF_KEY, Some("Lang"), &s.lang)?;
    let exts = clean_exts(&s.exts);
    reg_set(PREF_KEY, Some("Exts"), &exts.join(";"))?;
    reg_set(PREF_KEY, Some("Exe"), &exe()?.to_string_lossy())?;
    reg_set(PREF_KEY, Some("Autostart"), if s.autostart { "1" } else { "0" })?;
    set_thumbs(s.thumbs, &exts)?;
    set_open_with(s.open_with)?;
    reg_set(PREF_KEY, Some("Hover"), if s.hover { "1" } else { "0" })?;
    if s.hover {
        stop_agent(); // uzantı seçimi değişmiş olabilir: yeniden başlat
        set_run(s.autostart)?;
        spawn_agent()?;
    } else {
        set_run(false)?;
        stop_agent();
    }
    notify_assoc();
    Ok(status())
}

/// Uygulamanın önceki adları, eskiden yeniye: kayıt defteri, sınıf ve klasör adları bunlarla başlıyordu
const OLD_NAMES: [&str; 2] = ["3DCraft", "3DCraftora"];

/// Eski adla yapılmış kayıtları yeni ada taşır. Eski kayıt yoksa hiçbir şey yapmaz.
fn migrate_legacy() -> bool {
    OLD_NAMES.iter().fold(false, |done, old| migrate_name(old) || done)
}

fn migrate_name(old: &str) -> bool {
    let old_key = format!(r"Software\{old}");
    unsafe {
        let mut src = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, PCWSTR(w(&old_key).as_ptr()), None, KEY_READ, &mut src).is_err() {
            return false;
        }
        let mut dst = HKEY::default();
        let new_root = PREF_KEY.rsplit_once('\\').map_or(PREF_KEY, |(a, _)| a);
        let copied = RegCreateKeyExW(HKEY_CURRENT_USER, PCWSTR(w(new_root).as_ptr()), None, PCWSTR::null(), REG_OPTION_NON_VOLATILE, KEY_ALL_ACCESS, None, &mut dst, None).is_ok() && {
            let r = RegCopyTreeW(src, PCWSTR::null(), dst);
            let _ = RegCloseKey(dst);
            r.is_ok()
        };
        let _ = RegCloseKey(src);
        // ayarlar kopyalanamadıysa eskisi silinmez
        if !copied {
            return false;
        }
        // eski adla çalışan önizleme ajanını kapat
        use windows::Win32::Foundation::{LPARAM, WPARAM};
        use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, PostMessageW, WM_CLOSE};
        if let Ok(h) = FindWindowW(PCWSTR(w(&format!("{old}HoverAgent")).as_ptr()), PCWSTR::null()) {
            let _ = PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
    }
    reg_del_value(RUN_KEY, &format!("{old}Preview"));
    let (model, project) = (format!("{old}.Model"), format!("{old}.Project"));
    let had_open_with = reg_get(&format!(r"Software\Classes\{model}\shell\open\command"), None).is_some();
    for e in EXTS {
        reg_del_value(&format!(r"Software\Classes\.{e}\OpenWithProgids"), &model);
    }
    // exe'nin eski adı
    reg_del_tree(r"Software\Classes\Applications\craft3d.exe");
    reg_del_tree(&format!(r"Software\Classes\{model}"));
    if had_open_with {
        let _ = set_open_with(true);
    }
    // .3bc'yi `bind_project` yeni adla bağlar
    if reg_get(PROJECT_EXT, None).as_deref() == Some(&*project) {
        reg_del_tree(PROJECT_EXT);
    }
    reg_del_tree(&format!(r"Software\Classes\{project}"));
    reg_del_tree(&old_key);
    true
}

/// Eski addan kalan klasörler (küçük resim DLL'i, günlük). Gezgin DLL'i kilitli tutuyorsa sonraki açılışta silinir
fn remove_old_dirs() {
    let Some(base) = shell_dir().parent().and_then(|p| p.parent()).map(PathBuf::from) else { return };
    let dll = reg_get(&format!(r"{}\InprocServer32", clsid_key()), None).map(PathBuf::from);
    for old in OLD_NAMES {
        let dir = base.join(old);
        if dir.is_dir() && !dll.as_ref().is_some_and(|d| d.starts_with(&dir)) {
            let _ = std::fs::remove_dir_all(dir);
        }
    }
}

/// Kaldırma programı çağırır (`--uninstall-cleanup`): bütün HKCU kayıtları ve DLL klasörü silinir,
/// uzantıların önceki sahibi geri konur. Kayıt başka bir yerdeki kopyaya aitse dokunulmaz.
pub fn cleanup() {
    let Ok(me) = exe() else { return };
    let other = |p: String| !p.eq_ignore_ascii_case(&me.to_string_lossy()) && std::path::Path::new(&p).is_file();
    if reg_get(PREF_KEY, Some("Exe")).is_some_and(other) {
        return;
    }
    stop_agent();
    let _ = set_run(false);
    let _ = set_thumbs(false, &[]);
    let _ = set_open_with(false);
    unbind_project();
    reg_del_tree(PREF_KEY.rsplit_once('\\').map_or(PREF_KEY, |(a, _)| a));
    notify_assoc();
    // Gezgin DLL'i kilitli tutuyorsa dosya kalır; kayıt silindiği için zararsızdır
    if let Some(dir) = shell_dir().parent() {
        let _ = std::fs::remove_dir_all(dir);
    }
}

/// Uygulama açılışında: exe taşındıysa yolu ve DLL sürümünü güncelle, önizleme ajanı açık değilse başlat.
pub fn startup() {
    let Ok(exe) = exe() else { return };
    let exe_s = exe.to_string_lossy().to_string();
    let migrated = migrate_legacy();
    if bind_project() == Ok(true) {
        notify_assoc();
    }
    let moved = migrated || reg_get(PREF_KEY, Some("Exe")).is_some_and(|p| p != exe_s);
    if thumbs_enabled() {
        let _ = reg_set(PREF_KEY, Some("Exe"), &exe_s);
        let dll_now = reg_get(&format!(r"{}\InprocServer32", clsid_key()), None);
        let want = shell_dir().join(dll_name());
        if dll_now.as_deref() != Some(&*want.to_string_lossy()) || !want.exists() {
            let _ = set_thumbs(true, &selected_exts());
            notify_assoc();
        }
    }
    if moved && open_with_enabled() {
        let _ = set_open_with(true);
    }
    if hover_enabled() {
        if moved && autostart_pref() {
            let _ = set_run(true);
        }
        let _ = spawn_agent();
    }
    // yalnız fareyle önizleme ya da "Birlikte aç" etkinse de yeni yol yazılır
    if moved {
        let _ = reg_set(PREF_KEY, Some("Exe"), &exe_s);
    }
    remove_old_dirs();
}
