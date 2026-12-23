//! Keşfet: bilgisayardaki 3B dosyaları bulur, listesini ve küçük resimlerini saklar. Hiçbir şey dışarı gönderilmez,
//! kullanıcının dosyalarına yazılmaz (yalnız kendisi isteyip onaylarsa çöp kutusuna taşınır). Liste `explore-db.txt` (ilk satır başlık, sonra satır başına bir model, JSON),
//! resimler `thumbs/` içinde durur; önbellek temizlenince ya da mod kapanınca silinir.

use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::explore_watch::{self as watch, Msg};

/// Bulunan dosya; zamanlar 1970'ten beri milisaniye, bilinmiyorsa 0
#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct Item {
    pub path: String,
    pub size: u64,
    pub modified: u64,
    pub created: u64,
    pub accessed: u64,
    /// içeriği yalnız bulutta (OneDrive): okumak indirmeyi başlatır, küçük resmi çizilmez
    #[serde(default)]
    pub cloud: bool,
    /// içeriğine türünü anlamak için baktığımız an; o erişim kullanıcının sayılmaz
    #[serde(default)]
    pub seen: u64,
    /// içerik özeti; yalnız aynı boyda başka dosya varsa hesaplanır. Aynı özet = aynı model
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub hash: String,
}

/// Listenin ilk satırı
#[derive(Serialize, Deserialize)]
struct Head {
    app: String,
    version: u32,
    finished: u64,
}
const VERSION: u32 = 1;

fn to_text(finished: u64, items: &[Item]) -> String {
    let line = |s: Result<String, serde_json::Error>| s.map(|s| s + "\n").unwrap_or_default();
    let head = line(serde_json::to_string(&Head { app: "Karva Studio".into(), version: VERSION, finished }));
    items.iter().fold(head, |t, i| t + &line(serde_json::to_string(i)))
}

/// Bozuk satır atlanır, kalanı kullanılır
fn from_text(text: &str) -> Option<(u64, Vec<Item>)> {
    let mut lines = text.lines();
    let head: Head = serde_json::from_str(lines.next()?).ok()?;
    (head.version == VERSION).then(|| (head.finished, lines.filter_map(|l| serde_json::from_str(l).ok()).collect()))
}

#[derive(Default)]
struct State {
    loaded: bool,
    /// liste baştan kurulunca artar: arayüz elindekini bırakır
    gen: u32,
    items: Vec<Item>,
    /// eski liste ekrandayken süren taramanın buldukları
    next: Vec<Item>,
    run: Option<Arc<Run>>,
    finished: u64,
    /// canlı izleme; açık değilse ya da bu sistemde yoksa boş
    live: Option<Arc<watch::Watch>>,
}

#[derive(Default)]
struct Run {
    stop: AtomicBool,
    dirs: AtomicUsize,
    /// aynı dosyaları arama: okunan ve okunacak dosya
    compared: AtomicUsize,
    compare: AtomicUsize,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

fn with<R>(f: impl FnOnce(&mut State) -> R) -> R {
    let mut g: MutexGuard<Option<State>> = STATE.lock().unwrap_or_else(|e| e.into_inner());
    let s = g.get_or_insert_with(State::default);
    if !s.loaded {
        s.loaded = true;
        if let Some(x) = std::fs::read_to_string(index_file()).ok().and_then(|b| from_text(&b)) {
            (s.finished, s.items) = x;
        }
    }
    f(s)
}

fn data_dir() -> PathBuf {
    match std::env::var_os("KARVA_DATA") {
        Some(d) => PathBuf::from(d),
        None if cfg!(windows) => crate::crash::log_path().parent().map(Path::to_path_buf).unwrap_or_else(std::env::temp_dir),
        None => crate::ui_data_base().unwrap_or_else(std::env::temp_dir).join("karva-studio"),
    }
}

fn index_file() -> PathBuf {
    data_dir().join("explore-db.txt")
}

fn thumb_dir() -> PathBuf {
    data_dir().join("thumbs")
}

fn millis(t: std::io::Result<SystemTime>) -> u64 {
    t.ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_millis() as u64)
}

/// Karşılaştırma için yol: Windows'ta büyük/küçük harf ayrımı yok
fn key(p: &str) -> String {
    let t = p.trim_end_matches(['/', '\\']);
    if cfg!(windows) { t.replace('/', "\\").to_lowercase() } else { t.to_string() }
}

/// Yol bu klasörlerden birinin kendisi ya da içi mi
fn inside(path: &str, dirs: &HashSet<String>) -> bool {
    !dirs.is_empty() && Path::new(&key(path)).ancestors().any(|a| dirs.contains(a.to_string_lossy().trim_end_matches(['/', '\\'])))
}

fn is_model(ext: &str) -> bool {
    ext == crate::project::EXT || mesh_core::io::READ_EXTENSIONS.contains(&ext)
}

/// Sistem ve program klasörleri: içlerinde kullanıcının modeli olmaz, taramayı uzatır
fn skipped(name: &str, at_root: bool) -> bool {
    let n = name.to_lowercase();
    if n.starts_with('.') || n.starts_with('$') || ["appdata", "node_modules", "__pycache__", "system volume information", "windowsapps"].contains(&n.as_str()) {
        return true;
    }
    if cfg!(target_os = "macos") && n == "library" {
        return true;
    }
    at_root && cfg!(windows) && ["windows", "windows.old", "program files", "program files (x86)", "programdata", "recovery", "perflogs", "msocache"].contains(&n.as_str())
}

/// Taranacak kökler. Ağ sürücüleri yavaştır, kullanıcı isterse ek klasör olarak ekler
fn roots() -> Vec<PathBuf> {
    // deneme: yalnız verilen klasörler
    if let Some(v) = std::env::var_os("KARVA_EXPLORE") {
        return std::env::split_paths(&v).collect();
    }
    #[cfg(windows)]
    {
        use windows::Win32::Storage::FileSystem::{GetDriveTypeW, GetLogicalDrives};
        const REMOVABLE: u32 = 2;
        const FIXED: u32 = 3;
        let mask = unsafe { GetLogicalDrives() };
        (0..26u8)
            .filter(|i| mask >> i & 1 == 1)
            .map(|i| format!("{}:\\", (b'A' + i) as char))
            .filter(|d| [REMOVABLE, FIXED].contains(&unsafe { GetDriveTypeW(&windows::core::HSTRING::from(d.as_str())) }))
            .map(PathBuf::from)
            .collect()
    }
    #[cfg(not(windows))]
    {
        let more: &[&str] = if cfg!(target_os = "macos") { &["/Volumes"] } else { &["/media", "/mnt", "/run/media"] };
        std::env::var_os("HOME").map(PathBuf::from).into_iter().chain(more.iter().map(PathBuf::from)).collect()
    }
}

#[cfg(windows)]
fn in_cloud(m: &std::fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    // OFFLINE | RECALL_ON_OPEN | RECALL_ON_DATA_ACCESS
    m.file_attributes() & (0x1000 | 0x4_0000 | 0x40_0000) != 0
}
#[cfg(not(windows))]
fn in_cloud(_m: &std::fs::Metadata) -> bool {
    false
}

/// Uzantısı başka işlerde de kullanılanlar: derleyici çıktısı .obj, imza dosyası .asc ...
fn doubtful(ext: &str) -> bool {
    ["obj", "off", "xyz", "pts", "asc"].contains(&ext)
}

fn looks_right(path: &Path, ext: &str) -> bool {
    use std::io::Read;
    let mut b = [0u8; 1024];
    let Ok(n) = std::fs::File::open(path).and_then(|mut f| f.read(&mut b)) else { return false };
    let b = &b[..n];
    if b.is_empty() || b.contains(&0) {
        return false;
    }
    let text = String::from_utf8_lossy(b);
    let mut lines = text.trim_start_matches('\u{feff}').lines().map(str::trim).filter(|l| !l.is_empty());
    match ext {
        "obj" => true,
        "off" => lines.next().is_some_and(|l| l.contains("OFF")),
        // başlık satırları olabilir: sayıyla başlayan bir satır yeter
        _ => !text.starts_with("-----BEGIN") && lines.any(|l| l.split([' ', '\t', ',', ';']).next().is_some_and(|w| w.parse::<f64>().is_ok())),
    }
}

/// Kendi okumamız "son erişim"i değiştirmişse kullanıcının eski erişimi korunur
fn true_access(now: &Item, old: &Item) -> u64 {
    let a = now.accessed;
    let near = |t: u64, before: u64| t > 0 && a + before >= t && a <= t + 2_000;
    if a == old.accessed || near(old.seen, 40_000) || near(thumb_time(old), 40_000) { old.accessed } else { a }
}

fn thumb_time(i: &Item) -> u64 {
    std::fs::metadata(thumb_file(&i.path, i.modified, i.size)).map_or(0, |m| millis(m.modified()))
}

fn examine(path: PathBuf, ext: &str, m: &std::fs::Metadata, old: &HashMap<String, Item>) -> Option<Item> {
    if m.len() == 0 {
        return None;
    }
    let mut it = Item { path: path.to_string_lossy().into_owned(), size: m.len(), modified: millis(m.modified()), created: millis(m.created()), accessed: millis(m.accessed()), cloud: in_cloud(m), seen: 0, hash: String::new() };
    let before = old.get(&it.path);
    if let Some(o) = before {
        it.accessed = true_access(&it, o);
        it.seen = o.seen;
    }
    let same = before.is_some_and(|o| o.size == it.size && o.modified == it.modified);
    if let Some(o) = before.filter(|_| same) {
        it.hash = o.hash.clone();
    }
    if doubtful(ext) && !it.cloud && !same {
        if !looks_right(&path, ext) {
            return None;
        }
        it.seen = millis(Ok(SystemTime::now()));
    }
    Some(it)
}

struct Queue {
    dirs: Vec<(PathBuf, bool)>,
    working: usize,
}

/// Klasörleri birkaç iş parçacığıyla gezer; bulunanları `found`a verir
fn walk(roots: Vec<PathBuf>, exclude: &HashSet<String>, old: &HashMap<String, Item>, run: &Run, found: impl Fn(Vec<Item>) + Sync) {
    let dirs = roots.into_iter().filter(|r| !inside(&r.to_string_lossy(), exclude)).map(|r| {
        let top = r.parent().is_none();
        (r, top)
    }).collect();
    let (queue, wake) = (Mutex::new(Queue { dirs, working: 0 }), Condvar::new());
    let one = || loop {
        let mut q = queue.lock().unwrap_or_else(|e| e.into_inner());
        let (dir, root) = loop {
            if run.stop.load(Relaxed) || (q.dirs.is_empty() && q.working == 0) {
                wake.notify_all();
                return;
            }
            if let Some(d) = q.dirs.pop() {
                q.working += 1;
                break d;
            }
            q = wake.wait(q).unwrap_or_else(|e| e.into_inner());
        };
        drop(q);
        let (mut sub, mut list) = (Vec::new(), Vec::new());
        // izin verilmeyen klasör sessizce geçilir
        for e in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let Ok(ty) = e.file_type() else { continue };
            // bağlantılar izlenmez: aynı yer iki kez gezilmesin, döngüye girilmesin
            if ty.is_symlink() {
                continue;
            }
            let name = e.file_name();
            let name = name.to_string_lossy();
            if ty.is_dir() {
                if !skipped(&name, root) && (exclude.is_empty() || !exclude.contains(&key(&e.path().to_string_lossy()))) {
                    sub.push((e.path(), false));
                }
                continue;
            }
            // "._ad.stl": macOS'un yan dosyası, model değil
            let Some(ext) = name.rsplit_once('.').map(|x| x.1.to_ascii_lowercase()).filter(|x| is_model(x) && !name.starts_with("._")) else { continue };
            if let Ok(m) = e.metadata() {
                list.extend(examine(e.path(), &ext, &m, old));
            }
        }
        run.dirs.fetch_add(1, Relaxed);
        if !list.is_empty() {
            found(list);
        }
        let mut q = queue.lock().unwrap_or_else(|e| e.into_inner());
        q.working -= 1;
        q.dirs.extend(sub);
        drop(q);
        wake.notify_all();
    };
    let n = std::thread::available_parallelism().map_or(4, |n| n.get()).clamp(2, 8);
    std::thread::scope(|s| {
        for _ in 0..n {
            s.spawn(one);
        }
    });
}

/// Dosya içeriğinin 128 bitlik özeti. İkili STL'nin başlığı (yazan programın adı) katılmaz: üçgenleri aynıysa aynı modeldir;
/// yalnız renk taşıyan başlık katılır. `None`: okunamadı ya da durduruldu
fn digest(path: &Path, stop: &AtomicBool) -> Option<String> {
    use std::io::Read;
    let mut f = std::fs::File::open(path).ok()?;
    let len = f.metadata().ok()?.len();
    let mut buf = vec![0u8; 1 << 20];
    let (mut a, mut b, mut total) = (0x9e37_79b9_7f4a_7c15u64, 0xc2b2_ae3d_27d4_eb4fu64, 0u64);
    loop {
        // parça hep dolu gelsin: sözcük sınırları okuma boyuna bağlı kalmasın
        let mut n = 0;
        while n < buf.len() {
            match f.read(&mut buf[n..]) {
                Ok(0) => break,
                Ok(k) => n += k,
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                Err(_) => return None,
            }
        }
        if stop.load(Relaxed) {
            return None;
        }
        if total == 0 && n >= 84 && path.extension().is_some_and(|e| e.eq_ignore_ascii_case("stl")) {
            let faces = u32::from_le_bytes([buf[80], buf[81], buf[82], buf[83]]) as u64;
            if len == 84 + 50 * faces && !buf[..80].windows(6).any(|w| w == b"COLOR=") {
                buf[..80].fill(0);
            }
        }
        total += n as u64;
        buf[n..(n + 7).min(1 << 20)].fill(0);
        for w in buf[..n.div_ceil(8) * 8].chunks_exact(8) {
            let w = u64::from_le_bytes(w.try_into().unwrap());
            a = (a ^ w).wrapping_mul(0x9fb2_1c65_1e98_df25).rotate_left(29);
            b = (b.rotate_left(23) ^ w.wrapping_mul(0xff51_afd7_ed55_8ccd)).wrapping_mul(0xc4ce_b9fe_1a85_ec53);
            b ^= b >> 31;
        }
        if n < buf.len() {
            break;
        }
    }
    // okurken değişen dosyanın özeti tutulmaz
    (total == len).then(|| format!("{total:x}-{:016x}{:016x}", a ^ (a >> 32), b ^ (b >> 29)))
}

/// Aynı dosyaları bulur: önce boy, sonra içerik. Yalnız boyu başka bir dosyayla aynı olanlar okunur; buluttakiler hiç okunmaz.
/// Dönen: yol → (özet, okuduğumuz an)
fn compare(items: &[Item], run: &Run) -> HashMap<String, (String, u64)> {
    let mut sizes: HashMap<u64, usize> = HashMap::new();
    items.iter().filter(|i| !i.cloud).for_each(|i| *sizes.entry(i.size).or_default() += 1);
    let todo: Vec<&Item> = items.iter().filter(|i| !i.cloud && i.hash.is_empty() && sizes[&i.size] > 1).collect();
    run.compare.store(todo.len(), Relaxed);
    let (at, out) = (AtomicUsize::new(0), Mutex::new(HashMap::new()));
    std::thread::scope(|s| {
        for _ in 0..3 {
            s.spawn(|| {
                while let Some(i) = todo.get(at.fetch_add(1, Relaxed)).filter(|_| !run.stop.load(Relaxed)) {
                    if let Some(h) = digest(Path::new(&i.path), &run.stop) {
                        out.lock().unwrap_or_else(|e| e.into_inner()).insert(i.path.clone(), (h, millis(Ok(SystemTime::now()))));
                    }
                    run.compared.fetch_add(1, Relaxed);
                }
            });
        }
    });
    out.into_inner().unwrap_or_else(|e| e.into_inner())
}

/// Listeyi dosyaya yazar. Önce geçici dosya: yarım kalan yazma eskiyi bozmasın. Mod bu arada kapatıldıysa yazılmaz
fn store() {
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let (finished, text) = with(|s| (s.finished, to_text(s.finished, &s.items)));
    if finished == 0 {
        return;
    }
    let _ = std::fs::create_dir_all(data_dir());
    let tmp = index_file().with_extension("tmp");
    if std::fs::write(&tmp, text).is_ok() && !with(|s| s.finished >= finished && std::fs::rename(&tmp, index_file()).is_ok()) {
        let _ = std::fs::remove_file(&tmp);
    }
}

/// Taramayı başlatır; süren tarama varsa bırakılıp yeni ayarla baştan başlanır. `live`: bitince de değişiklikler izlenir
#[tauri::command]
pub async fn explore_scan(app: tauri::AppHandle, exclude: Vec<String>, extra: Vec<String>, live: bool) {
    let exclude: Arc<HashSet<String>> = Arc::new(exclude.iter().map(|p| key(p)).collect());
    let extra: Vec<PathBuf> = extra.into_iter().map(PathBuf::from).collect();
    // önce izleme, sonra tarama: arada değişen dosya kaçmasın
    drop(with(|s| s.live.take()));
    if live {
        follow(app, exclude.clone(), extra.clone());
    }
    scan(exclude, extra);
}

/// Bildirim bu yolla ilgilenmeli mi: model dosyası ya da (yalnız içeriği değişmemişse) klasör olabilecek bir ad
fn wanted(root: &Path, name: &str, touched: bool, exclude: &HashSet<String>) -> bool {
    let top = root.parent().is_none();
    let (dir, file) = name.rsplit_once('\\').unwrap_or(("", name));
    if dir.split('\\').filter(|x| !x.is_empty()).enumerate().any(|(i, x)| skipped(x, top && i == 0)) || file.starts_with("._") {
        return false;
    }
    let model = file.rsplit_once('.').is_some_and(|x| is_model(&x.1.to_ascii_lowercase()));
    (model || (!touched && !skipped(file, top && dir.is_empty()))) && !inside(&root.join(name).to_string_lossy(), exclude)
}

/// Bildirilen yolları listeye işler; liste değiştiyse `true`
fn settle(items: &mut Vec<Item>, paths: &HashSet<PathBuf>, exclude: &HashSet<String>) -> bool {
    // silinen, taşınan ve yeniden yazılanlar: eski kayıtları tek geçişte ayrılır
    let keys: HashSet<String> = paths.iter().map(|p| key(&p.to_string_lossy())).collect();
    let (gone, kept): (Vec<Item>, Vec<Item>) = std::mem::take(items).into_iter().partition(|i| inside(&i.path, &keys));
    *items = kept;
    let old: HashMap<String, Item> = gone.into_iter().map(|i| (i.path.clone(), i)).collect();
    let (mut dirs, mut found) = (Vec::new(), HashMap::new());
    for p in paths {
        let Ok(m) = std::fs::symlink_metadata(p) else { continue };
        if m.is_dir() {
            dirs.push(p.clone());
        } else if let Some(ext) = p.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).filter(|e| m.is_file() && is_model(e)) {
            found.extend(examine(p.clone(), &ext, &m, &old).map(|i| (key(&i.path), i)));
        }
    }
    if !dirs.is_empty() {
        let more = Mutex::new(Vec::new());
        walk(dirs, exclude, &old, &Run::default(), |l| more.lock().unwrap_or_else(|e| e.into_inner()).extend(l));
        found.extend(more.into_inner().unwrap_or_else(|e| e.into_inner()).into_iter().map(|i| (key(&i.path), i)));
    }
    let same = found.len() == old.len() && found.values().all(|i| old.get(&i.path).is_some_and(|o| (o.size, o.modified, o.cloud) == (i.size, i.modified, i.cloud)));
    items.extend(if same { old.into_values().collect::<Vec<_>>() } else { found.into_values().collect() });
    !same
}

/// Değişiklikler bu kadar durulunca işlenir; sürekli yazılan dosya en çok `LONGEST` bekletir
const QUIET: Duration = Duration::from_millis(1500);
const LONGEST: Duration = Duration::from_secs(10);
/// Bildirim kaçınca yeniden tarama en sık bu aralıkla
const RESCAN: Duration = Duration::from_secs(600);

/// Canlı izlemeyi başlatır; bildirim gelmedikçe iş parçacıkları uyur
fn follow(app: tauri::AppHandle, exclude: Arc<HashSet<String>>, extra: Vec<PathBuf>) {
    use std::sync::mpsc::{channel, RecvTimeoutError};
    use tauri::Emitter;
    let list: Vec<PathBuf> = roots().into_iter().chain(extra.iter().cloned()).filter(|p| watch::watchable(p) && !inside(&p.to_string_lossy(), &exclude)).collect();
    if list.is_empty() {
        return;
    }
    let (tx, rx) = channel();
    let ex = exclude.clone();
    let Some(w) = watch::start(list, tx, move |root, name, touched| wanted(root, name, touched, &ex)) else { return };
    let w = Arc::new(w);
    let weak = Arc::downgrade(&w);
    with(|s| s.live = Some(w));
    std::thread::spawn(move || {
        let mine = |s: &State| s.live.as_ref().is_some_and(|l| std::ptr::eq(Arc::as_ptr(l), weak.as_ptr()));
        let (mut paths, mut missed, mut first, mut scanned) = (HashSet::new(), false, None::<Instant>, Instant::now());
        loop {
            let wait = match first {
                Some(_) => QUIET,
                None if missed => RESCAN.saturating_sub(scanned.elapsed()).max(QUIET),
                None => Duration::from_secs(86_400),
            };
            match rx.recv_timeout(wait) {
                Ok(Msg::Path(p)) => {
                    paths.insert(p);
                    if first.get_or_insert_with(Instant::now).elapsed() < LONGEST {
                        continue;
                    }
                }
                Ok(Msg::Missed) => {
                    missed = true;
                    continue;
                }
                Err(RecvTimeoutError::Timeout) => {}
                // izleme durduruldu
                Err(RecvTimeoutError::Disconnected) => return,
            }
            // süren tarama bitsin, sonra işlenir
            if with(|s| s.run.is_some()) {
                continue;
            }
            if missed && scanned.elapsed() >= RESCAN {
                (missed, first, scanned) = (false, None, Instant::now());
                paths.clear();
                if !with(|s| mine(s)) {
                    return;
                }
                scan(exclude.clone(), extra.clone());
                let _ = app.emit("explore-changed", ());
                continue;
            }
            if paths.is_empty() {
                continue;
            }
            let batch = std::mem::take(&mut paths);
            first = None;
            let Some((gen, mut items)) = with(|s| mine(s).then(|| (s.gen, s.items.clone()))) else { return };
            if !settle(&mut items, &batch, &exclude) {
                continue;
            }
            for (p, (h, at)) in compare(&items, &Run::default()) {
                if let Some(i) = items.iter_mut().find(|i| i.path == p) {
                    (i.hash, i.seen) = (h, at);
                }
            }
            let put = with(|s| {
                let ok = mine(s) && s.gen == gen && s.run.is_none();
                if ok {
                    s.items = items;
                    s.gen += 1;
                }
                ok
            });
            if put {
                store();
                let _ = app.emit("explore-changed", ());
            } else {
                // liste bu arada değişti: aynı yollar yeniden işlenir
                paths = batch;
                first = Some(Instant::now());
            }
        }
    });
}

fn scan(exclude: Arc<HashSet<String>>, extra: Vec<PathBuf>) {
    let run = Arc::new(Run::default());
    let old = with(|s| {
        if let Some(r) = s.run.replace(run.clone()) {
            r.stop.store(true, Relaxed);
        }
        s.next.clear();
        // hariç tutulan klasör taramayı beklemeden listeden çıkar
        let n = s.items.len();
        s.items.retain(|i| !inside(&i.path, &exclude));
        if s.items.len() != n {
            s.gen += 1;
        }
        s.items.clone()
    });
    std::thread::spawn(move || {
        // ilk taramada bulunanlar hemen görünür; sonrakilerde eski liste durur, bitince yenisi gelir
        let live = old.is_empty();
        let old: HashMap<String, Item> = old.into_iter().map(|i| (i.path.clone(), i)).collect();
        let mine = |s: &State| s.run.as_ref().is_some_and(|r| Arc::ptr_eq(r, &run));
        let paths = Mutex::new(HashSet::new());
        let all = roots().into_iter().chain(extra).collect();
        walk(all, &exclude, &old, &run, |mut l| {
            // ek klasör zaten taranan bir yerin içinde olabilir
            let mut p = paths.lock().unwrap_or_else(|e| e.into_inner());
            l.retain(|i| p.insert(key(&i.path)));
            drop(p);
            with(|s| {
                if mine(s) {
                    if live { &mut s.items } else { &mut s.next }.extend(l);
                }
            });
        });
        // gezme yarıda kesildiyse eski liste kalır
        let Some(list) = with(|s| {
            if !mine(s) {
                return None;
            }
            if run.stop.load(Relaxed) {
                s.run = None;
                s.next = Vec::new();
                return None;
            }
            Some(if live { s.items.clone() } else { s.next.clone() })
        }) else {
            return;
        };
        // karşılaştırma yarıda kesilirse liste yine geçerlidir, kalanlar sonraki taramada okunur
        let same = compare(&list, &run);
        let done = with(|s| {
            if !mine(s) {
                return None;
            }
            s.run = None;
            if !live {
                s.items = std::mem::take(&mut s.next);
            }
            for i in &mut s.items {
                if let Some((h, at)) = same.get(&i.path) {
                    (i.hash, i.seen) = (h.clone(), *at);
                }
            }
            s.gen += 1;
            s.finished = millis(Ok(SystemTime::now()));
            Some(s.items.len())
        });
        if let Some(n) = done {
            crate::crash::log(&format!("keşfet: {n} model, {} klasör, {} dosya karşılaştırıldı", run.dirs.load(Relaxed), same.len()));
            store();
            prune(THUMBS_MAX);
        }
    });
}

#[tauri::command]
pub fn explore_stop() {
    with(|s| {
        if let Some(r) = &s.run {
            r.stop.store(true, Relaxed);
        }
    });
}

/// Önbelleği temizler: liste ve küçük resimler silinir
#[tauri::command]
pub async fn explore_clear() {
    drop(with(|s| s.live.take()));
    with(|s| {
        if let Some(r) = s.run.take() {
            r.stop.store(true, Relaxed);
        }
        *s = State { loaded: true, gen: s.gen + 1, ..Default::default() };
    });
    let _ = std::fs::remove_file(index_file());
    // yalnız kendi yazdığımız dosyalar
    prune(0);
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Listing {
    gen: u32,
    items: Vec<Item>,
    total: usize,
    running: bool,
    /// gezilen klasör
    dirs: usize,
    /// aynı dosyaları arama: [okunan, okunacak]; başlamadıysa 0
    compare: [usize; 2],
    /// canlı izlenen yerler
    live: Vec<String>,
    /// son taramanın bittiği an, hiç bitmediyse 0
    finished: u64,
}

/// Listenin `from`dan sonrası; `gen` eskiyse baştan
#[tauri::command]
pub async fn explore_list(gen: u32, from: usize) -> Listing {
    with(|s| {
        let from = if gen == s.gen { from.min(s.items.len()) } else { 0 };
        Listing { gen: s.gen, items: s.items[from..].to_vec(), total: s.items.len(), running: s.run.is_some(), dirs: s.run.as_ref().map_or(0, |r| r.dirs.load(Relaxed)), compare: s.run.as_ref().map_or([0; 2], |r| [r.compared.load(Relaxed), r.compare.load(Relaxed)]), live: s.live.as_ref().map_or_else(Vec::new, |l| l.roots()), finished: s.finished }
    })
}

// ---- küçük resimler ----

const SIZE: u32 = 320;
const THUMBS_MAX: u64 = 400 * 1024 * 1024;
/// Bundan büyük dosyalar teker teker okunur, bellek dolmasın
const BIG: u64 = 60 * 1024 * 1024;

fn thumb_file(path: &str, modified: u64, size: u64) -> PathBuf {
    let h = format!("1|{path}|{modified}|{size}").bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3));
    thumb_dir().join(format!("{h:016x}.kth"))
}

/// Toplamı `max`ı aşınca en eski küçük resimleri siler
fn prune(max: u64) {
    let mut l: Vec<(u64, u64, PathBuf)> = std::fs::read_dir(thumb_dir())
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "kth"))
        .filter_map(|e| e.metadata().ok().map(|m| (millis(m.modified()), m.len(), e.path())))
        .collect();
    l.sort();
    let mut sum: u64 = l.iter().map(|x| x.1).sum();
    for (_, n, p) in l {
        if sum <= max {
            break;
        }
        sum -= n;
        let _ = std::fs::remove_file(p);
    }
}

/// Modeli ve üçgen sayısını okur (büyük STL'de kaba hali); okunamayan dosyada `None`
fn read_model(path: &Path, size: u64) -> Result<Option<(mesh_core::Mesh, u32)>, String> {
    static ONE: Mutex<()> = Mutex::new(());
    let _one = (size > BIG).then(|| ONE.lock().unwrap_or_else(|e| e.into_inner()));
    let count = |m: mesh_core::Mesh| {
        let n = m.faces.len() as u32;
        (m, n)
    };
    let mesh = if let Some(m) = mesh_core::io::quick::look(path) {
        Some((m, (size.saturating_sub(84) / 50) as u32))
    } else if size > karva_shell::MAX_FILE as u64 {
        None
    } else if crate::project::is_project(path) {
        crate::project::load(path).ok().map(|p| {
            let mut all = mesh_core::Mesh::default();
            p.objects.iter().for_each(|o| mesh_core::ops::append(&mut all, &o.mesh));
            count(all)
        })
    } else {
        let data = std::fs::read(path).map_err(|e| format!("Dosya açılamadı: {e}"))?;
        let exe = std::env::current_exe().ok();
        karva_shell::load_any(&data, path.to_str(), exe.as_deref()).ok().map(count)
    };
    Ok(mesh.filter(|(m, _)| !m.vertices.is_empty()))
}

/// Üçgen sayısı, X/Y/Z ölçüsü ve PNG. Çizilemeyen dosyada PNG boştur
fn draw(path: &Path, size: u64) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let Some((m, faces)) = read_model(path, size)? else { return Ok(vec![0; 16]) };
    let b = m.aabb();
    out.extend_from_slice(&faces.to_le_bytes());
    (0..3).for_each(|k| out.extend_from_slice(&(b.max[k] - b.min[k]).to_le_bytes()));
    if !m.faces.is_empty() {
        out.extend(mesh_core::render::encode_png(&mesh_core::render::render(&m, SIZE, &Default::default())));
    }
    Ok(out)
}

/// Okunabilir model dosyası mı; buluttaki dosyada `None`
fn model_file(path: &str) -> Result<Option<std::fs::Metadata>, String> {
    let p = Path::new(path);
    let ok = p.extension().is_some_and(|e| is_model(&e.to_string_lossy().to_ascii_lowercase()));
    let m = std::fs::metadata(p).ok().filter(|m| ok && m.is_file()).ok_or("Dosya bulunamadı")?;
    Ok((!in_cloud(&m)).then_some(m))
}

/// Fareyle döndürülen modeller: son ikisi bellekte kalır
struct Held {
    key: PathBuf,
    mesh: Option<Arc<mesh_core::Mesh>>,
}
static HELD: Mutex<Vec<Held>> = Mutex::new(Vec::new());

fn held(path: &str) -> Result<Option<Arc<mesh_core::Mesh>>, String> {
    let Some(m) = model_file(path)? else { return Ok(None) };
    let key = thumb_file(path, millis(m.modified()), m.len());
    // kilit okuma boyunca durur: art arda gelen istekler aynı dosyayı yeniden okumasın
    let mut l = HELD.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(i) = l.iter().position(|h| h.key == key) {
        let h = l.remove(i);
        let mesh = h.mesh.clone();
        l.push(h);
        return Ok(mesh);
    }
    let mesh = std::panic::catch_unwind(|| read_model(Path::new(path), m.len())).unwrap_or(Ok(None))?;
    let mesh = mesh.map(|x| x.0).filter(|m| !m.faces.is_empty()).map(Arc::new);
    if l.len() > 1 {
        l.remove(0);
    }
    l.push(Held { key, mesh: mesh.clone() });
    Ok(mesh)
}

/// Modelin verilen bakıştan resmi: `size`×`size` RGBA; çizilemeyen dosyada boş
#[tauri::command]
pub async fn explore_turn(path: String, yaw: f32, pitch: f32, zoom: f32, pan: [f32; 2], size: u32) -> Result<tauri::ipc::Response, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let view = mesh_core::render::View { yaw, pitch: pitch.clamp(-1.55, 1.55), zoom: zoom.clamp(0.4, 8.0), pan };
        let img = held(&path)?.map(|m| mesh_core::render::render(&m, size.clamp(32, 640), &view).rgba);
        Ok(tauri::ipc::Response::new(img.unwrap_or_default()))
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Ekrandan çıkınca bellek boşalır
#[tauri::command]
pub async fn explore_turn_done() {
    HELD.lock().unwrap_or_else(|e| e.into_inner()).clear();
}

/// Dosyayı çöp kutusuna taşır; kalıcı silmez
#[cfg(windows)]
fn recycle(path: &str) -> Result<(), String> {
    use windows::Win32::UI::Shell::{SHFileOperationW, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT, FOF_WANTNUKEWARNING, FO_DELETE, SHFILEOPSTRUCTW};
    // çift sıfırla biten liste; yalnız ters bölü kabul edilir
    let from: Vec<u16> = path.replace('/', "\\").encode_utf16().chain([0, 0]).collect();
    // çöp kutusu olmayan sürücüde (USB, ağ) Windows kalıcı silmeden önce kendisi sorar
    let flags = FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_WANTNUKEWARNING | FOF_NOERRORUI | FOF_SILENT;
    let mut op = SHFILEOPSTRUCTW { wFunc: FO_DELETE, pFrom: windows::core::PCWSTR(from.as_ptr()), fFlags: flags.0 as u16, ..Default::default() };
    let r = unsafe { SHFileOperationW(&mut op) };
    if op.fAnyOperationsAborted.as_bool() {
        return Err("Silmekten vazgeçildi".into());
    }
    if r != 0 { Err("Dosya silinemedi. Başka bir programda açık ya da yazmaya kapalı olabilir.".into()) } else { Ok(()) }
}
#[cfg(not(windows))]
fn recycle(path: &str) -> Result<(), String> {
    let mut c = if cfg!(target_os = "macos") {
        let mut c = std::process::Command::new("osascript");
        c.args(["-e", "on run a", "-e", "tell application \"Finder\" to delete (POSIX file (item 1 of a) as alias)", "-e", "end run"]);
        c
    } else {
        let mut c = std::process::Command::new("gio");
        c.args(["trash", "--"]);
        c
    };
    let ok = c.arg(path).stdout(std::process::Stdio::null()).status().is_ok_and(|s| s.success());
    if ok { Ok(()) } else { Err("Dosya silinemedi. Başka bir programda açık ya da yazmaya kapalı olabilir.".into()) }
}

/// Yalnız Keşfet'in listesindeki bir dosya silinir. Kullanıcıya soran arayüzdür
#[tauri::command]
pub async fn explore_delete(path: String) -> Result<(), String> {
    if !with(|s| s.items.iter().any(|i| i.path == path)) {
        return Err("Dosya bulunamadı".into());
    }
    if Path::new(&path).exists() {
        let p = path.clone();
        // kabuk işlemi kendi iş parçacığında: COM kipi karışmasın
        std::thread::spawn(move || recycle(&p)).join().map_err(|_| "Beklenmedik bir hata oluştu (ayrıntı günlükte)")??;
        if Path::new(&path).exists() {
            return Err("Silmekten vazgeçildi".into());
        }
    }
    with(|s| {
        s.items.retain(|i| i.path != path);
        s.next.retain(|i| i.path != path);
        s.gen += 1;
    });
    store();
    Ok(())
}

fn thumb(path: &str) -> Result<Vec<u8>, String> {
    let p = Path::new(path);
    let Some(m) = model_file(path)? else { return Ok(vec![0; 16]) };
    let file = thumb_file(path, millis(m.modified()), m.len());
    if let Some(b) = std::fs::read(&file).ok().filter(|b| b.len() >= 16) {
        return Ok(b);
    }
    // bozuk dosyada okuyucu panikleyebilir: o dosya resimsiz kalır
    let b = std::panic::catch_unwind(|| draw(p, m.len())).unwrap_or_else(|_| Ok(vec![0; 16]))?;
    let _ = std::fs::create_dir_all(thumb_dir());
    let _ = std::fs::write(&file, &b);
    Ok(b)
}

#[tauri::command]
pub async fn explore_thumb(path: String) -> Result<tauri::ipc::Response, String> {
    tauri::async_runtime::spawn_blocking(move || thumb(&path).map(tauri::ipc::Response::new)).await.map_err(|e| e.to_string())?
}

/// Dosyayı dosya yöneticisinde seçili gösterir
#[tauri::command]
pub fn explore_reveal(path: String) -> Result<(), String> {
    let p = Path::new(&path);
    if !p.exists() {
        return Err("Dosya bulunamadı".into());
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // yolda tırnak olamaz; explorer kendi ayrıştırıcısını kullanır, normal argüman kaçışı bozar
        std::process::Command::new("explorer.exe").raw_arg(format!("/select,\"{path}\"")).spawn().map(|_| ()).map_err(|e| e.to_string())
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open").arg("-R").arg(p).spawn().map(|_| ()).map_err(|e| e.to_string())
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        crate::shell_open(&p.parent().unwrap_or(p).to_string_lossy())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(root: &Path, exclude: &[&Path], old: &HashMap<String, Item>) -> Vec<Item> {
        let out = Mutex::new(Vec::new());
        let ex = exclude.iter().map(|p| key(&p.to_string_lossy())).collect();
        walk(vec![root.to_path_buf()], &ex, old, &Run::default(), |l| out.lock().unwrap().extend(l));
        let mut v = out.into_inner().unwrap();
        v.sort_by(|a, b| a.path.cmp(&b.path));
        v
    }

    #[test]
    fn finds_models_and_leaves_the_rest() {
        let d = std::env::temp_dir().join(format!("karva_kesfet_{}", std::process::id()));
        let put = |n: &str, b: &[u8]| {
            let p = d.join(n);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, b).unwrap();
        };
        put("a/Küp.STL", b"solid x");
        put("a/b/c/model.obj", b"# not\nv 0 0 0\n");
        put("a/derleme.obj", &[0x64, 0x86, 0, 0, 1]);
        put("a/imza.asc", b"-----BEGIN PGP SIGNATURE-----\n12 a");
        put("a/tarama.asc", b"// x y z\n1.5 2 3\n");
        put("a/bos.stl", b"");
        put("a/not.txt", b"x");
        put("node_modules/x/y.stl", b"solid");
        put(".git/y.stl", b"solid");
        put("gizli/y.stl", b"solid");
        put("gizli2/y.stl", b"solid");
        let names = |v: &[Item]| v.iter().map(|i| Path::new(&i.path).strip_prefix(&d).unwrap().to_string_lossy().replace('\\', "/")).collect::<Vec<_>>();
        let v = list(&d, &[&d.join("gizli")], &HashMap::new());
        let mut n = names(&v);
        n.sort();
        assert_eq!(n, ["a/Küp.STL", "a/b/c/model.obj", "a/tarama.asc", "gizli2/y.stl"]);
        assert!(v.iter().all(|i| i.size > 0 && i.modified > 0));

        // hariç tutma yalnız o klasörü alır, adı benzeyeni değil
        let ex: HashSet<String> = [key(&d.join("gizli").to_string_lossy())].into();
        assert!(inside(&d.join("gizli/y.stl").to_string_lossy(), &ex) && !inside(&d.join("gizli2/y.stl").to_string_lossy(), &ex));

        // kendi okumamız son erişimi değiştirmiş sayılmaz, kullanıcınınki sayılır
        let old = Item { accessed: 1_000, seen: 500_000, ..v[0].clone() };
        assert_eq!(true_access(&Item { accessed: 500_900, ..old.clone() }, &old), 1_000);
        assert_eq!(true_access(&Item { accessed: 900_000, ..old.clone() }, &old), 900_000);
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn list_survives_a_broken_line() {
        let i = Item { path: "C:\\a \"b\"\\ş.stl".into(), size: 5, modified: 1, created: 2, accessed: 3, cloud: false, seen: 0, hash: "5-ab".into() };
        let text = to_text(9, &[i.clone(), i.clone()]);
        assert_eq!(text.lines().count(), 3);
        let (t, l) = from_text(&(text + "{yarım")).unwrap();
        assert_eq!((t, l.len(), l[1].path.as_str()), (9, 2, i.path.as_str()));
        assert!(from_text("").is_none());
    }

    #[test]
    fn same_content_is_found_whatever_the_name() {
        let d = std::env::temp_dir().join(format!("karva_ayni_{}", std::process::id()));
        std::fs::create_dir_all(d.join("alt")).unwrap();
        let stl = |head: &[u8], last: u8| {
            let mut b = vec![0u8; 84 + 50 * 2];
            b[..head.len()].copy_from_slice(head);
            b[80] = 2;
            *b.last_mut().unwrap() = last;
            b
        };
        let put = |n: &str, b: &[u8]| std::fs::write(d.join(n), b).unwrap();
        put("a.stl", &stl(b"bir program", 0));
        put("alt/baska ad.stl", &stl(b"baska program", 0));
        put("ayni boy.stl", &stl(b"bir program", 1));
        put("renkli.stl", &stl(b"COLOR=abcd", 0));
        put("c.obj", b"v 0 0 0\n");
        let v = list(&d, &[], &HashMap::new());
        let run = Run::default();
        let same = compare(&v, &run);
        let of = |n: &str| same.iter().find(|(p, _)| p.ends_with(n)).map(|(_, h)| h.0.clone());
        // tek boylu dosya hiç okunmaz
        assert_eq!((same.len(), run.compare.load(Relaxed), of("c.obj")), (4, 4, None));
        assert_eq!(of("a.stl"), of("baska ad.stl"));
        assert_ne!(of("a.stl"), of("ayni boy.stl"));
        assert_ne!(of("a.stl"), of("renkli.stl"));
        // değişmeyen dosyanın özeti sonraki taramada yeniden hesaplanmaz
        let old = v.into_iter().map(|mut i| { i.hash = "eski".into(); (i.path.clone(), i) }).collect();
        assert!(list(&d, &[], &old).iter().all(|i| i.hash == "eski"));
        // uzun dosyada son bayt da sayılır
        let mut big = vec![7u8; (1 << 20) + 5];
        put("x.ply", &big);
        *big.last_mut().unwrap() = 8;
        put("y.ply", &big);
        let go = AtomicBool::new(false);
        assert_ne!(digest(&d.join("x.ply"), &go), digest(&d.join("y.ply"), &go));
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn only_useful_changes_are_followed() {
        let ex: HashSet<String> = [key("C:\\Eski")].into();
        let w = |n: &str, touched: bool| wanted(Path::new("C:\\"), n, touched, &ex);
        if cfg!(windows) {
            assert!(w("Baski\\a.STL", true) && w("Baski\\yeni klasor", false));
            assert!(!w("Baski\\not.txt", true) && !w("Windows\\Temp\\a.stl", false) && !w("Eski\\a.stl", false) && !w("Users\\x\\AppData\\a.stl", false));
        }
    }

    /// Gerçek klasörde: ekleme, klasör adı değiştirme ve silme bildirilir, liste ona uyar
    #[test]
    #[cfg(windows)]
    fn folder_changes_reach_the_list() {
        let d = std::env::temp_dir().join(format!("karva_canli_{}", std::process::id()));
        std::fs::create_dir_all(d.join("a")).unwrap();
        std::fs::write(d.join("a/ilk.stl"), b"solid").unwrap();
        let none = HashSet::new();
        let mut items = list(&d, &[], &HashMap::new());
        let (tx, rx) = std::sync::mpsc::channel();
        let w = watch::start(vec![d.clone()], tx, |r, n, t| wanted(r, n, t, &HashSet::new())).unwrap();
        assert_eq!(w.roots().len(), 1);
        let mut step = |f: &dyn Fn()| {
            f();
            let mut p = HashSet::new();
            while let Ok(m) = rx.recv_timeout(Duration::from_millis(400)) {
                if let Msg::Path(x) = m {
                    p.insert(x);
                }
            }
            let changed = settle(&mut items, &p, &none);
            let mut n: Vec<String> = items.iter().map(|i| Path::new(&i.path).strip_prefix(&d).unwrap().to_string_lossy().replace('\\', "/")).collect();
            n.sort();
            (changed, n.join(" "))
        };
        assert_eq!(step(&|| std::fs::write(d.join("a/yeni.stl"), b"solid 2").unwrap()), (true, "a/ilk.stl a/yeni.stl".into()));
        assert_eq!(step(&|| std::fs::write(d.join("a/not.txt"), b"x").unwrap()), (false, "a/ilk.stl a/yeni.stl".into()));
        assert_eq!(step(&|| std::fs::rename(d.join("a"), d.join("b")).unwrap()), (true, "b/ilk.stl b/yeni.stl".into()));
        assert_eq!(step(&|| std::fs::remove_file(d.join("b/ilk.stl")).unwrap()), (true, "b/yeni.stl".into()));
        drop(w);
        // durunca iş parçacığı biter, kanal kapanır
        assert!(matches!(rx.recv_timeout(Duration::from_secs(5)), Err(std::sync::mpsc::RecvTimeoutError::Disconnected)));
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn thumbnail_has_size_and_picture() {
        let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("../samples/kutu.stl");
        let b = draw(&p, std::fs::metadata(&p).unwrap().len()).unwrap();
        assert!(u32::from_le_bytes(b[..4].try_into().unwrap()) >= 12);
        assert!(f32::from_le_bytes(b[4..8].try_into().unwrap()) > 0.0);
        assert_eq!(&b[16..20], b"\x89PNG");
        // bozuk dosya: resim yok, hata da yok
        let bad = std::env::temp_dir().join(format!("karva_bozuk_{}.3mf", std::process::id()));
        std::fs::write(&bad, b"PK bozuk").unwrap();
        assert_eq!(draw(&bad, 8).unwrap().len(), 16);
        std::fs::remove_file(&bad).unwrap();
    }

    /// Bu bilgisayarın tamamı: `cargo test -p karva-studio --lib whole_disk -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn whole_disk() {
        let (t, run, n) = (std::time::Instant::now(), Run::default(), Mutex::new(HashMap::<String, usize>::new()));
        walk(roots(), &HashSet::new(), &HashMap::new(), &run, |l| l.iter().for_each(|i| *n.lock().unwrap().entry(i.path.rsplit('.').next().unwrap().to_lowercase()).or_default() += 1));
        println!("KESFET {:?} klasör {} türler {:?}", t.elapsed(), run.dirs.load(Relaxed), n.lock().unwrap());
    }
}
