//! Karva Studio uygulama arka ucu: belge durumu ve arayüz komutları. Geometri `mesh-core` içindedir.

mod assistant;
mod crash;
mod document;
mod edit;
mod explore;
mod explore_watch;
mod fonts;
mod objects;
mod pc;
mod project;
mod integration;
mod layers;
mod slicers;
mod step_convert;
mod update;

use tauri::window::Color;
use document::{AppState, OpenResult};
use mesh_core::io::{Format, SaveOptions};
use mesh_core::stats::MeshStats;
use serde::Serialize;
use std::path::PathBuf;
use tauri::ipc::Response;
use tauri::{Manager, State};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Yayın sayfası (denetim `src/lib/update.ts` içinde)
const RELEASES: &str = "https://github.com/bytek3d/karva-studio/releases";

/// Yayının adresi; etiket ağdan geldiği için yalnız sürüm biçimindeyse kullanılır
fn release_url(tag: &str) -> Result<String, String> {
    let v = tag.strip_prefix('v').unwrap_or(tag);
    let ok = v.split('.').count() == 3 && v.split('.').all(|p| !p.is_empty() && p.len() < 10 && p.bytes().all(|b| b.is_ascii_digit()));
    if ok { Ok(format!("{RELEASES}/tag/{tag}")) } else { Err("Geçersiz sürüm etiketi".into()) }
}

/// Yeni sürümün sayfasını varsayılan tarayıcıda açar
#[tauri::command]
fn open_release(tag: String) -> Result<(), String> {
    shell_open(&release_url(&tag)?)
}

/// Hakkında penceresindeki bağlantılar; adres arayüzden alınmaz
#[tauri::command]
fn open_page(page: String) -> Result<(), String> {
    shell_open(match page.as_str() {
        "maker" => "https://github.com/bytek3d",
        "license" => "https://github.com/bytek3d/karva-studio/blob/main/LICENSE",
        _ => "https://github.com/bytek3d/karva-studio",
    })
}

/// Adresi ya da dosyayı varsayılan uygulamada açar (yalnız sabit/denetlenmiş hedefler)
fn shell_open(target: &str) -> Result<(), String> {
    #[cfg(windows)]
    {
        use windows::core::{w, HSTRING, PCWSTR};
        use windows::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL};
        let r = unsafe { ShellExecuteW(None, w!("open"), &HSTRING::from(target), PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL) };
        // 32 ve altı hata kodudur
        if r.0 as isize > 32 { Ok(()) } else { Err("Açılamadı".into()) }
    }
    #[cfg(not(windows))]
    {
        let cmd = if cfg!(target_os = "macos") { "open" } else { "xdg-open" };
        std::process::Command::new(cmd).arg(target).spawn().map(|_| ()).map_err(|e| e.to_string())
    }
}

/// Arayüzdeki yakalanmamış hatalar
#[tauri::command]
fn log_ui(text: String) {
    crash::log(&format!("arayüz hatası: {}", text.chars().take(2000).collect::<String>()));
}

/// Günlük dosyasının klasörünü açar
#[tauri::command]
fn open_log() -> Result<(), String> {
    crash::log("günlük açıldı");
    shell_open(&crash::log_path().parent().ok_or("Klasör yok")?.to_string_lossy())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct LaunchInfo {
    /// komut satırından gelen dosya (Gezgin'de "Birlikte aç")
    file: Option<String>,
    version: &'static str,
    read_exts: Vec<&'static str>,
    /// uygulama içinden güncellenebilir mi
    can_update: bool,
}

#[tauri::command]
fn launch_info(state: State<'_, AppState>) -> LaunchInfo {
    crash::log("arayüz yüklendi");
    LaunchInfo { file: state.launch_file.clone(), version: VERSION, read_exts: mesh_core::io::READ_EXTENSIONS.iter().copied().chain([project::EXT]).collect(), can_update: update::supported() }
}

#[tauri::command]
async fn open_file(state: State<'_, AppState>, path: String) -> Result<OpenResult, String> {
    let st = state.inner().clone();
    crash::log(&format!("dosya açılıyor: {path} ({} bayt)", std::fs::metadata(&path).map_or(0, |m| m.len())));
    let r = tauri::async_runtime::spawn_blocking(move || st.cancellable(move |s| s.open(PathBuf::from(path))))
        .await
        .unwrap_or_else(|_| Err("Dosya okunurken beklenmedik bir hata oluştu (ayrıntı günlükte)".into()));
    match &r {
        Ok(o) => crash::log(&format!("dosya açıldı: {} üçgen", o.stats.faces)),
        Err(e) => crash::log(&format!("dosya açılamadı: {e}")),
    }
    r
}

/// Görüntüleyici için ikili ağ verisi (bkz. `document::mesh_buffer`)
// arka planda: büyük modelde pencere (ve fare) donmasın
#[tauri::command]
async fn mesh_buffer(state: State<'_, AppState>) -> Result<Response, String> {
    let st = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || st.mesh_buffer().map(|b| Response::new(st.send(b)))).await.map_err(|e| e.to_string())?
}

/// Büyük verinin sıradaki parçası (bkz. `AppState::send`)
#[tauri::command]
async fn buffer_piece(state: State<'_, AppState>, id: u32, at: usize) -> Result<Response, String> {
    let st = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || st.piece(id, at).map(Response::new)).await.map_err(|e| e.to_string())?
}

/// Büyük dosya okunurken gösterilecek kaba görünüm; küçük dosyada boş
#[tauri::command]
async fn quick_look(state: State<'_, AppState>, path: String) -> Result<Response, String> {
    let st = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let b = AppState::quick_look(&PathBuf::from(path));
        Response::new(if b.is_empty() { b } else { st.send(b) })
    })
    .await
    .map_err(|e| e.to_string())
}

/// Eklenecek parçanın önizlemesi: üçgenlerin köşeleri (f32 x, y, z). Yüzeye oturuyorsa yerinde, değilse yerine konmamış
#[tauri::command]
async fn part_mesh(state: State<'_, AppState>, part: edit::Part) -> Result<Response, String> {
    let st = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let m = if part.wrap && part.place.is_some() { st.wrapped(&part)? } else { part.local()? };
        Ok(Response::new((0..m.faces.len()).flat_map(|f| m.tri(f)).flatten().flat_map(f32::to_le_bytes).collect::<Vec<u8>>()))
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Kurulu yazı tiplerinin adları
#[tauri::command]
async fn font_list() -> Result<Vec<String>, String> {
    tauri::async_runtime::spawn_blocking(fonts::list).await.map_err(|e| e.to_string())
}

#[tauri::command]
async fn font_read(name: String) -> Result<Response, String> {
    tauri::async_runtime::spawn_blocking(move || fonts::read(&name).map(Response::new)).await.map_err(|e| e.to_string())?
}

#[tauri::command]
fn mesh_stats(state: State<'_, AppState>) -> Result<MeshStats, String> {
    state.stats()
}

#[tauri::command]
async fn save_file(state: State<'_, AppState>, path: String, format: Format, options: Option<SaveOptions>) -> Result<String, String> {
    let st = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || st.save(PathBuf::from(path), format, options.unwrap_or_default()))
        .await
        .map_err(|e| e.to_string())?
}

/// Görüntüleyici ekran görüntüsü (data:image/png;base64,...) yalnız .png dosyasına yazılır
#[tauri::command]
fn save_png(path: String, data_url: String) -> Result<(), String> {
    let p = PathBuf::from(&path);
    if !p.extension().is_some_and(|e| e.eq_ignore_ascii_case("png")) {
        return Err("Yalnız PNG kaydedilebilir".into());
    }
    let b64 = data_url.strip_prefix("data:image/png;base64,").ok_or("Geçersiz görüntü verisi")?;
    let bytes = base64_decode(b64).ok_or("Geçersiz görüntü verisi")?;
    std::fs::write(p, bytes).map_err(|e| format!("Dosya yazılamadı: {e}"))
}

fn base64_decode(s: &str) -> Option<Vec<u8>> {
    let val = |c: u8| -> Option<u32> {
        Some(match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        } as u32)
    };
    let clean: Vec<u8> = s.bytes().filter(|c| !c.is_ascii_whitespace() && *c != b'=').collect();
    let mut out = Vec::with_capacity(clean.len() * 3 / 4);
    for chunk in clean.chunks(4) {
        let mut acc = 0u32;
        for (i, &c) in chunk.iter().enumerate() {
            acc |= val(c)? << (18 - 6 * i);
        }
        let n = chunk.len().saturating_sub(1);
        out.extend_from_slice(&acc.to_be_bytes()[1..1 + n]);
    }
    Some(out)
}

#[tauri::command]
fn integration_status() -> integration::IntegrationStatus {
    integration::status()
}

/// Son tema burada durur: pencere, arayüzün kendi kaydı okunamadan önce açılır
fn theme_file() -> PathBuf {
    match std::env::var_os("KARVA_DATA") {
        Some(d) => PathBuf::from(d).join("theme"),
        None => crash::log_path().with_file_name("karva-theme"),
    }
}

fn light_theme() -> bool {
    std::fs::read(theme_file()).is_ok_and(|t| t == b"light")
}

/// Başlık çubuğu ve sayfa çizilmeden önceki boş görüntü sistemin değil uygulamanın temasında olsun
fn window_theme(light: bool) -> tauri::Theme {
    if light { tauri::Theme::Light } else { tauri::Theme::Dark }
}

/// Windows'ta pencere arayüz hazır olunca (`ui_ready`) gösterilir, o ana dek açılış penceresi durur.
/// Arayüz haber vermezse yine de açılır. Diğer sistemlerde gizli sayfa bekletilebildiği için hemen gösterilir.
fn first_show(app: &tauri::AppHandle) {
    let Some(w) = app.get_webview_window("main") else { return };
    if cfg!(windows) {
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_secs(8));
            reveal(&w);
        });
    } else {
        let _ = w.show();
    }
}

fn reveal(w: &tauri::WebviewWindow) {
    static DONE: std::sync::Once = std::sync::Once::new();
    DONE.call_once(|| {
        let _ = w.show();
        let _ = w.set_focus();
        // sayfanın ilk karesi ekrana gelsin, sonra kapansın
        #[cfg(windows)]
        std::thread::spawn(|| {
            std::thread::sleep(std::time::Duration::from_millis(30));
            integration::splash::close();
        });
    });
}

/// Arayüzün ilk çizimi bitti
#[tauri::command]
fn ui_ready(window: tauri::WebviewWindow) {
    reveal(&window);
}

#[tauri::command]
fn set_theme(window: tauri::WebviewWindow, light: bool) {
    let _ = window.set_theme(Some(window_theme(light)));
    if light != light_theme() {
        let _ = std::fs::write(theme_file(), if light { "light" } else { "dark" });
    }
}

/// Arayüz dili: Gezgin önizleme paneli de bunu kullanır
#[tauri::command]
fn set_language(lang: String) {
    #[cfg(windows)]
    if std::env::var_os("KARVA_NO_INTEGRATION").is_none() && matches!(lang.as_str(), "tr" | "en") {
        integration::set_lang(&lang);
    }
    #[cfg(not(windows))]
    let _ = lang;
}

#[tauri::command]
async fn integration_set(settings: integration::IntegrationSettings) -> Result<integration::IntegrationStatus, String> {
    tauri::async_runtime::spawn_blocking(move || integration::set(&settings)).await.map_err(|e| e.to_string())?
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct SlicerList {
    slicers: Vec<slicers::Slicer>,
    preferred: Option<String>,
}

#[tauri::command]
async fn slicer_list() -> Result<SlicerList, String> {
    tauri::async_runtime::spawn_blocking(|| {
        let slicers = slicers::list();
        let preferred = slicers::preferred(&slicers).map(|s| s.id.clone());
        SlicerList { slicers, preferred }
    })
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
fn slicer_set(id: String) -> Result<(), String> {
    slicers::set_pref(&id)
}

#[tauri::command]
fn slicer_open(id: String, path: String) -> Result<(), String> {
    slicers::open(&id, std::path::Path::new(&path))
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct SentToSlicer {
    slicer: String,
    path: String,
    exported: bool,
}

/// Donanım ve gerekli yazılım bilgisi; `measure` ile işlemci hızı da ölçülür (~1 sn)
#[tauri::command]
async fn pc_info(measure: bool) -> Result<pc::PcInfo, String> {
    tauri::async_runtime::spawn_blocking(move || pc::info(measure)).await.map_err(|e| e.to_string())?
}

/// Kurulu yapay zekâ ajanları
#[tauri::command]
async fn assistant_list() -> Result<Vec<assistant::Found>, String> {
    tauri::async_runtime::spawn_blocking(assistant::list).await.map_err(|e| e.to_string())
}

#[tauri::command]
async fn assistant_ask(agent: String, prompt: String) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || assistant::ask(&agent, &prompt)).await.map_err(|e| e.to_string())?
}

#[tauri::command]
async fn assistant_login(agent: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || assistant::login(&agent)).await.map_err(|e| e.to_string())?
}

#[tauri::command]
fn assistant_stop() {
    assistant::stop();
}

/// Açık modeli (`path` verilirse o dosyayı, belgeye dokunmadan) slicer'a gönderir; `id` verilirse o slicer tercih olarak kaydedilir
#[tauri::command]
async fn send_to_slicer(state: State<'_, AppState>, id: Option<String>, path: Option<String>) -> Result<SentToSlicer, String> {
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let list = slicers::list();
        let sl = match &id {
            Some(id) => list.iter().find(|s| s.id.eq_ignore_ascii_case(id)),
            None => slicers::preferred(&list),
        }
        .cloned()
        .ok_or("Kurulu dilimleyici bulunamadı")?;
        if id.is_some() {
            slicers::set_pref(&sl.id)?;
        }
        let (path, exported) = match path {
            Some(p) => document::slicer_file_of(PathBuf::from(p))?,
            None => state.slicer_file()?,
        };
        slicers::open(&sl.id, &path)?;
        Ok(SentToSlicer { slicer: sl.name, path: path.to_string_lossy().into_owned(), exported })
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn edit_mesh(state: State<'_, AppState>, op: edit::EditOp, target: Option<usize>) -> Result<document::EditResult, String> {
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || state.cancellable(move |s| s.edit(&op, target))).await.map_err(|e| e.to_string())?
}

/// İşlemin sonucunu belgeyi değiştirmeden hesaplar; ağı `preview_buffer` verir
#[tauri::command]
async fn preview_edit(state: State<'_, AppState>, op: edit::EditOp, target: Option<usize>) -> Result<document::PreviewResult, String> {
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || state.cancellable(move |s| s.preview(&op, target))).await.map_err(|e| e.to_string())?
}

#[tauri::command]
async fn preview_buffer(state: State<'_, AppState>) -> Result<Response, String> {
    let st = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || st.preview_buffer().map(|b| Response::new(st.send(b)))).await.map_err(|e| e.to_string())?
}

#[tauri::command]
fn drop_preview(state: State<'_, AppState>) {
    state.drop_preview();
}

/// `.3bc` projesi: model, katmanlar ve arayüzün araç ayarları (`ui`)
#[tauri::command]
async fn save_project(state: State<'_, AppState>, path: String, ui: serde_json::Value) -> Result<String, String> {
    let st = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || st.save_project(PathBuf::from(path), ui)).await.map_err(|e| e.to_string())?
}

/// İşlem katmanını açar/kapatır; `on` yoksa siler
#[tauri::command]
async fn set_layer(state: State<'_, AppState>, id: u64, on: Option<bool>) -> Result<document::EditResult, String> {
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || state.cancellable(move |s| s.set_layer(id, on))).await.map_err(|e| e.to_string())?
}

/// Parçayı düzenlemek için katmanını geçici gizler (geçmişe yazılmaz)
#[tauri::command]
async fn hold_layer(state: State<'_, AppState>, id: u64, before: bool) -> Result<document::EditResult, String> {
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || state.cancellable(move |s| s.hold_layer(id, before))).await.map_err(|e| e.to_string())?
}

#[tauri::command]
async fn release_layer(state: State<'_, AppState>) -> Result<document::EditResult, String> {
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || state.release_layer()).await.map_err(|e| e.to_string())?
}

/// Katmanın işlemini değiştirir
#[tauri::command]
async fn edit_layer(state: State<'_, AppState>, id: u64, op: edit::EditOp) -> Result<document::EditResult, String> {
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || state.cancellable(move |s| s.edit_layer(id, &op))).await.map_err(|e| e.to_string())?
}

/// Süren açma, ekleme ya da düzenlemeyi durdurur; o komut "cancelled" hatasıyla döner
#[tauri::command]
fn cancel_work(state: State<'_, AppState>) {
    state.cancel_jobs();
}

/// Süren işin ilerlemesi, 0..1 (0: bilinmiyor)
#[tauri::command]
fn work_progress(state: State<'_, AppState>) -> f32 {
    state.progress()
}

#[tauri::command]
async fn plan_connectors(
    state: State<'_, AppState>,
    normal: [f32; 3],
    offset: f32,
    connectors: mesh_core::ops::connect::Connectors,
    auto: Option<usize>,
    target: Option<usize>,
) -> Result<mesh_core::ops::connect::Plan, String> {
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || state.plan_connectors(normal, offset, &connectors, auto, target)).await.map_err(|e| e.to_string())?
}

/// Tablaya bölmede kesimlerin yeri
#[tauri::command]
async fn plan_plate(state: State<'_, AppState>, plate: mesh_core::ops::plate::Plate, target: Option<usize>) -> Result<mesh_core::ops::plate::Layout, String> {
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || state.plan_plate(&plate, target)).await.map_err(|e| e.to_string())?
}

/// Bozuk görünen küçük yerler; yüzler birleşik ağın numaralarıyla
#[tauri::command]
async fn find_defects(state: State<'_, AppState>, angle: f32) -> Result<Vec<Vec<u32>>, String> {
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || state.find_defects(angle)).await.map_err(|e| e.to_string())?
}

/// Öne, arkaya, yana bakan yüzler (ikili, bkz. `Document::sides`)
#[tauri::command]
async fn side_faces(state: State<'_, AppState>, dirs: Vec<[f32; 3]>, angle: f32, visible: bool, target: Option<usize>) -> Result<Response, String> {
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || state.sides(&dirs, angle, visible, target).map(Response::new)).await.map_err(|e| e.to_string())?
}

/// Tıklanan yerdeki delik ya da mil
#[tauri::command]
async fn round_at(state: State<'_, AppState>, face: usize, point: [f32; 3]) -> Result<Option<mesh_core::ops::round::Round>, String> {
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || state.round_at(face, point)).await.map_err(|e| e.to_string())?
}

/// Ölçüsü değiştirilecek yer: tıklanan yuvarlak ya da düz yüz ve karşısındakiler
#[tauri::command]
async fn dim_at(state: State<'_, AppState>, face: usize, point: [f32; 3]) -> Result<Option<mesh_core::ops::dims::Picked>, String> {
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || state.dim_at(face, point)).await.map_err(|e| e.to_string())?
}

/// Tam çevreli bütün delik ve miller (asistan için)
#[tauri::command]
async fn round_list(state: State<'_, AppState>, target: Option<usize>) -> Result<Vec<(usize, mesh_core::ops::round::Round)>, String> {
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || state.cancellable(move |s| s.rounds(target, 80))).await.map_err(|e| e.to_string())?
}

/// Açıklıkların ve düz yüzlerin merkezleri: yer seçen araçlar bunlara oturur
#[tauri::command]
async fn centre_list(state: State<'_, AppState>) -> Result<Vec<(usize, mesh_core::ops::centre::Centre)>, String> {
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || state.centres()).await.map_err(|e| e.to_string())?
}

/// İki yerin arasındaki ölçü
#[tauri::command]
async fn dim_between(state: State<'_, AppState>, a: mesh_core::ops::dims::Place, b: mesh_core::ops::dims::Place) -> Result<mesh_core::ops::dims::Gap, String> {
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || state.dim_between(a, b)).await.map_err(|e| e.to_string())?
}

/// Tablaya oturabilecek yüzeyler
#[tauri::command]
async fn rest_faces(state: State<'_, AppState>, target: Option<usize>) -> Result<Vec<mesh_core::ops::rests::Rest>, String> {
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || state.rests(target)).await.map_err(|e| e.to_string())?
}

/// Amaç başına en uygun baskı duruşu ve ölçüleri
#[tauri::command]
async fn orient_plan(state: State<'_, AppState>, target: Option<usize>) -> Result<Vec<(mesh_core::ops::orient::Goal, mesh_core::ops::orient::Pose)>, String> {
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || state.cancellable(move |s| s.orient_plan(target))).await.map_err(|e| e.to_string())?
}

/// Destek önizlemesi (ikili, bkz. `Document::support_preview`)
#[tauri::command]
async fn support_preview(state: State<'_, AppState>, options: mesh_core::ops::support::Support, target: Option<usize>) -> Result<Response, String> {
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || state.cancellable(move |s| s.support_preview(&options, target)).map(Response::new)).await.map_err(|e| e.to_string())?
}

/// Destek aracı kapandı: önizleme belleği boşalır
#[tauri::command]
fn support_done() {
    objects::forget_supports();
}

/// Yüz başına et kalınlığı (f32)
#[tauri::command]
async fn wall_thickness(state: State<'_, AppState>) -> Result<Response, String> {
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || Ok(Response::new(state.thickness()?.into_iter().flat_map(f32::to_le_bytes).collect::<Vec<u8>>())))
        .await
        .map_err(|e| e.to_string())?
}

/// Dosyaları açık tablaya ekler
#[tauri::command]
async fn add_files(state: State<'_, AppState>, paths: Vec<String>) -> Result<document::EditResult, String> {
    let state = state.inner().clone();
    let paths: Vec<PathBuf> = paths.into_iter().map(PathBuf::from).collect();
    tauri::async_runtime::spawn_blocking(move || state.cancellable(move |s| s.add(&paths))).await.map_err(|e| e.to_string())?
}

#[tauri::command]
async fn undo_redo(state: State<'_, AppState>, redo: bool) -> Result<document::EditResult, String> {
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || state.undo_redo(redo)).await.map_err(|e| e.to_string())?
}

#[tauri::command]
fn close_file(state: State<'_, AppState>) {
    state.close();
}

#[cfg(test)]
mod tests {
    #[test]
    fn release_url_accepts_only_versions() {
        assert_eq!(super::release_url("v1.2.3").unwrap(), "https://github.com/bytek3d/karva-studio/releases/tag/v1.2.3");
        for bad in ["", "v1.2", "1.2.3/../../x", "v1.2.3&calc", "v1..3", "latest"] {
            assert!(super::release_url(bad).is_err(), "{bad}");
        }
    }

    /// Şeritteki her aracın bağlı ajanda karşılığı olmalı: kılavuzda anlatılan bir komut ya da `HAND`de nedeni
    #[test]
    fn tools_have_agent_commands() {
        let tools = include_str!("../../src/lib/tools.ts");
        let code = include_str!("../../src/lib/assistant.ts").replace("\r\n", "\n");
        let guide = include_str!("../../src/lib/assistant-guide.md");
        let table = |name: &str| code.split(&format!("export const {name}: Record<string, string> = {{")).nth(1).unwrap().split("\n};").next().unwrap().to_string();
        let (alias, hand) = (table("ALIAS"), table("HAND"));
        let after = |t: &str, key: &str| t.split([' ', '\n']).collect::<Vec<_>>().windows(2).find(|w| w[0] == format!("{key}:")).map(|w| w[1].trim_matches([',', '"']).to_string());
        let mut missing = Vec::new();
        let mut seen = 0;
        for t in tools.split("{ id: \"").skip(1).filter(|t| t.split('}').next().unwrap().contains("key: \"tool")) {
            let id = t.split('"').next().unwrap();
            seen += 1;
            if after(&hand, id).is_some() {
                continue;
            }
            let name = after(&alias, id).unwrap_or(id.into());
            // komut hem kılavuzda hem kodda olmalı
            if !guide.contains(&format!("`{name}`")) || !(code.contains(&format!("\n  {name}: ")) || code.contains(&format!("case \"{name}\":"))) {
                missing.push(id.to_string());
            }
        }
        assert!(seen > 40, "{seen}");
        assert!(missing.is_empty(), "ajan komutu eksik araçlar: {missing:?}");
    }

    /// Arka uçtaki her Türkçe metnin `errors.ts` içinde İngilizcesi olmalı
    #[test]
    fn errors_are_translated() {
        let known = include_str!("../../src/lib/errors.ts");
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        // kendi iki dilli metinleri olanlar
        let own = ["hover.rs", "splash.rs", "crash.rs", "main.rs"];
        let (mut dirs, mut missing, mut seen) = (vec![root.join("src"), root.join("../crates/mesh-core/src")], Vec::new(), 0);
        while let Some(d) = dirs.pop() {
            for e in std::fs::read_dir(d).unwrap().flatten().map(|e| e.path()) {
                if e.is_dir() {
                    dirs.push(e);
                    continue;
                }
                let name = e.file_name().unwrap().to_string_lossy().into_owned();
                if !name.ends_with(".rs") || own.contains(&name.as_str()) {
                    continue;
                }
                let text = std::fs::read_to_string(&e).unwrap().replace("\r\n", "\n");
                for line in text.split("#[cfg(test)]\nmod tests").next().unwrap().split("#[cfg(test)]\npub(crate) mod tests").next().unwrap().lines() {
                    let line = line.trim();
                    if line.starts_with("//") || ["log(", "expect(", "assert", "println!", "fatal("].iter().any(|x| line.contains(x)) {
                        continue;
                    }
                    for s in line.split('"').skip(1).step_by(2).filter(|s| s.chars().any(|c| "çğıöşüÇĞİÖŞÜ".contains(c))) {
                        // {e}, {:.2}, {fmt} hepsi {}
                        let mut key = String::new();
                        let mut skip = false;
                        for c in s.chars() {
                            match c {
                                '{' => { key.push_str("{}"); skip = true }
                                '}' => skip = false,
                                _ if !skip => key.push(c),
                                _ => {}
                            }
                        }
                        seen += 1;
                        if !known.contains(&format!("[\"{key}\"")) {
                            missing.push(format!("{name}: {key}"));
                        }
                    }
                }
            }
        }
        assert!(seen > 150 && missing.is_empty(), "{seen} metin, İngilizcesi olmayan: {missing:#?}");
    }

    /// Sürüm kaynağı kökteki Cargo.toml; tauri.conf.json'da sürüm yazılmaz, package.json elle eşlenir
    #[test]
    fn versions_match() {
        let v: serde_json::Value = serde_json::from_str(include_str!("../../package.json")).unwrap();
        assert_eq!(v["version"], super::VERSION);
        let c: serde_json::Value = serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        assert!(c.get("version").is_none());
    }

    #[test]
    fn ui_data_moves_once() {
        let base = std::env::temp_dir().join(format!("karva_tasi_{}", std::process::id()));
        let (old, new) = (base.join("com.bytek3d.craftora"), base.join("com.bytek3d.karvastudio"));
        assert!(!super::migrate_ui_data(&base));
        std::fs::create_dir_all(old.join("EBWebView/Default")).unwrap();
        std::fs::write(old.join("EBWebView/Default/a"), "ayar").unwrap();
        std::fs::create_dir_all(new.join("EBWebView")).unwrap();
        assert!(super::migrate_ui_data(&base));
        assert_eq!(std::fs::read_to_string(new.join("EBWebView/Default/a")).unwrap(), "ayar");
        // yeni veri varken eski üstüne yazmaz
        std::fs::create_dir_all(&old).unwrap();
        assert!(!super::migrate_ui_data(&base));
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn b64() {
        assert_eq!(super::base64_decode("aGVsbG8=").unwrap(), b"hello");
        assert_eq!(super::base64_decode("aGk=").unwrap(), b"hi");
        assert_eq!(super::base64_decode("YWJj").unwrap(), b"abc");
    }
}

/// Arayüz verisi (ayarlar, kayıtlı SVG'ler) uygulama kimliğiyle adlanan klasörde durur: eski kimlikten taşınır.
/// Eski program açıksa klasör kilitlidir, o zaman kopyalanır. Yeni klasörde veri varsa dokunulmaz.
fn migrate_ui_data(base: &std::path::Path) -> bool {
    let (old, new) = (base.join("com.bytek3d.craftora"), base.join("com.bytek3d.karvastudio"));
    fn has_file(d: &std::path::Path) -> bool {
        std::fs::read_dir(d).is_ok_and(|r| r.flatten().any(|e| if e.path().is_dir() { has_file(&e.path()) } else { true }))
    }
    if !old.is_dir() || has_file(&new) {
        return false;
    }
    // boş açılmış klasör ad değiştirmeyi engellemesin
    let _ = std::fs::remove_dir_all(&new);
    if std::fs::rename(&old, &new).is_ok() {
        return true;
    }
    fn copy(a: &std::path::Path, b: &std::path::Path) -> std::io::Result<()> {
        std::fs::create_dir_all(b)?;
        for e in std::fs::read_dir(a)?.flatten() {
            let to = b.join(e.file_name());
            if e.file_type()?.is_dir() {
                copy(&e.path(), &to)?;
            } else {
                // kilit dosyaları kopyalanamaz, gerekmez de
                let _ = std::fs::copy(e.path(), to);
            }
        }
        Ok(())
    }
    copy(&old, &new).is_ok()
}

/// Arayüz verisinin durduğu klasörün üstü
fn ui_data_base() -> Option<PathBuf> {
    let home = || std::env::var_os("HOME").map(PathBuf::from);
    if cfg!(windows) {
        std::env::var_os("LOCALAPPDATA").map(PathBuf::from)
    } else if cfg!(target_os = "macos") {
        home().map(|h| h.join("Library/WebKit"))
    } else {
        std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).or_else(|| home().map(|h| h.join(".local/share")))
    }
}

pub fn run() {
    // STEP çevirici alt işlemi: arayüz açılmadan çalışıp çıkar
    let args: Vec<std::ffi::OsString> = std::env::args_os().collect();
    if let Some(k) = args.iter().position(|a| a == step_convert::CONVERT_ARG) {
        let (Some(i), Some(o)) = (args.get(k + 1), args.get(k + 2)) else { std::process::exit(2) };
        std::process::exit(mesh_core::step::run_convert(i.as_ref(), o.as_ref()));
    }
    // küçük resim (Linux thumbnailer): --thumbnail girdi çıktı.png boyut
    if let Some(k) = args.iter().position(|a| a == "--thumbnail") {
        std::process::exit(integration::run_thumbnail_cli(&args[k + 1..]));
    }
    // kaldırma programı: Gezgin kayıtlarını temizle (src-tauri/windows/hooks.nsh)
    #[cfg(windows)]
    if args.iter().any(|a| a == "--uninstall-cleanup") {
        integration::cleanup();
        return;
    }
    // fareyle önizleme ajanı (Windows tepsisi)
    #[cfg(windows)]
    if args.iter().any(|a| a == "--preview-agent") {
        crash::init(false);
        let code = integration::hover::run();
        crash::log(&format!("önizleme ajanı kapandı, kod {code}"));
        std::process::exit(code);
    }
    crash::init(true);
    #[cfg(windows)]
    integration::splash::open(light_theme());
    // deneme koşusu kullanıcının verisini taşımasın
    if std::env::var_os("KARVA_NO_INTEGRATION").is_none() && ui_data_base().is_some_and(|b| migrate_ui_data(&b)) {
        crash::log("arayüz verisi yeni ada taşındı");
    }
    // iki ekran kartlı bilgisayarda görüntüyü güçlü olan çizsin (WebView2 kendiliğinden tasarruflu olanı seçer)
    #[cfg(windows)]
    {
        const ARGS: &str = "WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS";
        let old = std::env::var(ARGS).unwrap_or_default();
        std::env::set_var(ARGS, format!("{old} --force_high_performance_gpu").trim());
    }
    // uzun hesapta bilgisayar ve fare akıcı kalsın: bir iki çekirdek boş, hesap düşük öncelikli
    let cores = std::thread::available_parallelism().map_or(4, |n| n.get());
    mesh_core::init_threads(if cores > 4 { cores - 2 } else { cores.max(2) - 1 }, || {
        #[cfg(windows)]
        unsafe {
            use windows::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL};
            let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL);
        }
    });
    let launch_file = args
        .iter()
        .skip(1)
        .map(PathBuf::from)
        .find(|p| p.is_file() && (mesh_core::io::is_supported(p) || project::is_project(p)))
        .map(|p| p.to_string_lossy().into_owned());

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(AppState::new(launch_file))
        .setup(|app| {
            // pencere, arayüz yüklenene dek beyaz değil temanın renginde durur; hemen gösterilirse ilk kare beyaz çıkar
            let conf = app.config().app.windows[0].clone();
            let light = light_theme();
            let c = if light { Color(0xec, 0xee, 0xf0, 255) } else { Color(0x1c, 0x1d, 0x20, 255) };
            tauri::WebviewWindowBuilder::from_config(app.handle(), &conf)?.background_color(c).theme(Some(window_theme(light))).visible(false).build()?;
            first_show(app.handle());
            crash::log("pencere kuruldu");
            // exe taşındıysa kayıtları düzelt, önizleme ajanını başlat (arka planda)
            // deneme sırasında kurulu kopyanın kayıtları değişmesin: KARVA_NO_INTEGRATION=1
            if std::env::var_os("KARVA_NO_INTEGRATION").is_none() {
                std::thread::spawn(integration::startup);
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![launch_info, pc_info, open_release, open_page, open_log, log_ui, open_file, quick_look, mesh_buffer, buffer_piece, mesh_stats, save_file, save_png, integration_status, integration_set, set_language, set_theme, ui_ready, slicer_list, slicer_set, slicer_open, send_to_slicer, assistant_list, assistant_ask, assistant_login, assistant_stop, edit_mesh, preview_edit, preview_buffer, drop_preview, save_project, set_layer, hold_layer, release_layer, edit_layer, cancel_work, work_progress, find_defects, side_faces, rest_faces, round_at, dim_at, dim_between, round_list, centre_list, orient_plan, support_preview, support_done, add_files, plan_connectors, plan_plate, part_mesh, wall_thickness, font_list, font_read, undo_redo, close_file, explore::explore_scan, explore::explore_stop, explore::explore_clear, explore::explore_list, explore::explore_thumb, explore::explore_reveal, explore::explore_turn, explore::explore_turn_done, explore::explore_delete, update::update_install])
        .build(tauri::generate_context!())
        .unwrap_or_else(|e| {
            #[cfg(windows)]
            integration::splash::close();
            crash::fatal(&format!("Başlatılamadı: {e}"));
            std::process::exit(1)
        })
        .run(|_app, _event| {
            if let tauri::RunEvent::Exit = &_event {
                crash::log("kapandı");
            }
            // macOS'ta Finder'dan açılan dosya komut satırıyla değil sistem olayıyla gelir
            #[cfg(target_os = "macos")]
            if let tauri::RunEvent::Opened { urls } = &_event {
                use tauri::Emitter;
                for u in urls {
                    if let Ok(p) = u.to_file_path() {
                        let _ = _app.emit("open-file", p.to_string_lossy().to_string());
                    }
                }
            }
        });
}
