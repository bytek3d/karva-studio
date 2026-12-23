//! Uygulama içinden güncelleme: yayındaki `latest.json` okunur, paket indirilir, imzası denetlenir ve kurulur.
//! İmzanın açık anahtarı `tauri.conf.json` `plugins.updater.pubkey`; gizli anahtar yalnız GitHub Secrets'ta ve yapımcıdadır.

use crate::{crash, document::AppState};
use mesh_core::cancel;
use tauri::State;
use tauri_plugin_updater::UpdaterExt;

/// Bu kopya kendini yenileyebilir mi. Taşınabilir exe ve .deb yenileyemez: onlarda yayın sayfası açılır
pub fn supported() -> bool {
    let Ok(exe) = std::env::current_exe() else { return false };
    if cfg!(windows) {
        // kurulum programının koyduğu kaldırıcı: yalnız kurulu kopyada vardır
        exe.with_file_name("uninstall.exe").is_file()
    } else if cfg!(target_os = "macos") {
        let p = exe.to_string_lossy();
        // disk görüntüsünden ya da karantina kopyasından çalışırken yerine yazılamaz
        p.contains(".app/Contents/MacOS/") && !p.starts_with("/Volumes/") && !p.contains("/AppTranslocation/")
    } else {
        std::env::var_os("APPIMAGE").is_some()
    }
}

/// Kurulum programı açık bütün Karva Studio pencerelerini kapatır; ötekilerde kaydedilmemiş iş olabilir
#[cfg(windows)]
fn others_open(window: &tauri::WebviewWindow) -> bool {
    use windows::core::BOOL;
    use windows::Win32::Foundation::{HWND, LPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{EnumWindows, GetClassNameW, GetWindowTextW, GetWindowThreadProcessId, IsWindowVisible};

    struct Find {
        class: Vec<u16>,
        own: u32,
        found: bool,
    }
    unsafe fn class(h: HWND) -> Vec<u16> {
        let mut b = [0u16; 128];
        let n = GetClassNameW(h, &mut b).max(0) as usize;
        b[..n].to_vec()
    }
    unsafe extern "system" fn each(h: HWND, p: LPARAM) -> BOOL {
        let f = &mut *(p.0 as *mut Find);
        let mut pid = 0;
        GetWindowThreadProcessId(h, Some(&mut pid));
        if pid != f.own && IsWindowVisible(h).as_bool() && class(h) == f.class {
            let mut b = [0u16; 512];
            let n = GetWindowTextW(h, &mut b).max(0) as usize;
            f.found |= String::from_utf16_lossy(&b[..n]).contains("Karva Studio");
        }
        BOOL(1)
    }
    let Ok(h) = window.hwnd() else { return false };
    unsafe {
        let mut f = Find { class: class(HWND(h.0)), own: std::process::id(), found: false };
        let _ = EnumWindows(Some(each), LPARAM(&mut f as *mut Find as isize));
        f.found
    }
}

#[cfg(not(windows))]
fn others_open(_: &tauri::WebviewWindow) -> bool {
    false
}

/// Yeni sürümü indirip kurar; başarılıysa dönmez, uygulama yeni sürümle açılır. İndirirken durdurulabilir
#[tauri::command]
pub async fn update_install(app: tauri::AppHandle, window: tauri::WebviewWindow, state: State<'_, AppState>) -> Result<(), String> {
    let st = state.inner().clone();
    let r = tauri::async_runtime::spawn_blocking(move || {
        st.cancellable(move |_| {
            let open = "Önce diğer Karva Studio pencerelerini kapatın";
            if others_open(&window) {
                return Err(open.into());
            }
            let none = "Bu sistem için yeni sürüm bulunamadı";
            let failed = |e: tauri_plugin_updater::Error| {
                use tauri_plugin_updater::Error::{TargetNotFound, TargetsNotFound};
                crash::log(&format!("güncelleme: {e}"));
                if matches!(e, TargetNotFound(_) | TargetsNotFound(_)) {
                    return none.to_string();
                }
                "Güncelleme indirilemedi, internet bağlantısını kontrol edin".to_string()
            };
            let meter = cancel::Meter::new();
            // blok bu iş parçacığında döner: `check` indirmeyi de durdurur
            let (update, data) = tauri::async_runtime::block_on(async {
                let Some(u) = app.updater().map_err(failed)?.check().await.map_err(failed)? else {
                    return Err(none.to_string());
                };
                cancel::check();
                crash::log(&format!("güncelleme indiriliyor: {}", u.version));
                let mut got = 0u64;
                let data = u
                    .download(
                        |n, all| {
                            cancel::check();
                            got += n as u64;
                            if let Some(all) = all.filter(|a| *a > 0) {
                                meter.at(got as f32 / all as f32);
                            }
                        },
                        || {},
                    )
                    .await
                    .map_err(|e| match e {
                        tauri_plugin_updater::Error::Minisign(_) | tauri_plugin_updater::Error::Base64(_) | tauri_plugin_updater::Error::SignatureUtf8(_) => {
                            crash::log(&format!("güncelleme imzası: {e}"));
                            "İndirilen dosyanın imzası doğrulanamadı, kurulmadı".to_string()
                        }
                        e => failed(e),
                    })?;
                Ok((u, data))
            })?;
            // indirirken açılmış olabilir
            if others_open(&window) {
                return Err(open.into());
            }
            cancel::commit();
            crash::log("güncelleme kuruluyor");
            // Windows'ta kurulum programını başlatıp süreci bitirir
            update.install(&data).map_err(|e| {
                crash::log(&format!("güncelleme kurulamadı: {e}"));
                "Güncelleme kurulamadı".to_string()
            })?;
            app.restart()
        })
    });
    r.await.unwrap_or_else(|_| Err("Beklenmedik bir hata oluştu (ayrıntı günlükte)".into()))
}
