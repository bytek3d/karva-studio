//! Açık belge: tabladaki modeller, dosya yolu ve biçimi. Komutlar arka plan iş parçacığından erişir.

use crate::project;
use crate::step_convert;
use mesh_core::io::{self, Format, SaveOptions};
use crate::layers::{self, Layer, LayerInfo, Step};
use crate::objects::{self, Object, ObjectInfo};
use mesh_core::stats::MeshStats;
use mesh_core::{cancel, Mesh};
use serde::Serialize;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};

#[derive(Default)]
pub struct Document {
    /// boşsa açık dosya yok
    pub objects: Vec<Object>,
    pub path: Option<PathBuf>,
    pub format: Option<Format>,
    /// projede modelin geldiği dosyanın biçimi
    source: Option<Format>,
    /// dosyaya yazılmamış değişiklik var (düzenleme araçları işaretler)
    pub dirty: bool,
    /// açılan dosyadaki modeller; katmanlar bunun üstüne uygulanır
    base: Vec<Object>,
    layers: Vec<Layer>,
    undo: Vec<Snapshot>,
    redo: Vec<Snapshot>,
    /// katmanı düzenlenirken gizlenmeden önceki durum; vazgeçilirse geri gelir
    held: Option<Snapshot>,
    /// hesaplanmış ama uygulanmamış işlem
    preview: Option<Preview>,
}

/// Uygulanınca yeniden hesaplanmasın diye saklanan sonuç
struct Preview {
    key: u64,
    objects: Vec<Object>,
    report: crate::edit::OpReport,
    selected: Option<usize>,
}

/// İşlem, hedef ve modeller aynıysa aynı sayı
fn preview_key(objs: &[Object], op: &crate::edit::EditOp, target: Option<usize>) -> u64 {
    use std::fmt::Write;
    use std::hash::{DefaultHasher, Hash, Hasher};
    struct H(DefaultHasher);
    impl Write for H {
        fn write_str(&mut self, s: &str) -> std::fmt::Result {
            s.hash(&mut self.0);
            Ok(())
        }
    }
    let mut h = H(DefaultHasher::new());
    let _ = write!(h, "{op:?}");
    target.hash(&mut h.0);
    objs.iter().for_each(|o| Arc::as_ptr(&o.mesh).hash(&mut h.0));
    h.0.finish()
}

struct Snapshot {
    objects: Vec<Object>,
    dirty: bool,
    layers: Vec<Layer>,
}

/// Belgeye yerleşen değişiklik
enum Change {
    Step(Step),
    Layers(Vec<Layer>),
}

impl Document {
    fn snapshot(&self) -> Snapshot {
        Snapshot { objects: self.objects.clone(), dirty: self.dirty, layers: layers::strip(&self.layers) }
    }

    /// Geçmişi ve katmanların ara sonuçlarını sınırda tutar; boşalan ara sonuç gerektiğinde yeniden hesaplanır
    fn trim(&mut self) {
        while self.undo.len() > UNDO_STEPS {
            self.undo.remove(0);
        }
        while history_bytes(&self.undo, &self.layers) > UNDO_BYTES {
            let last = self.layers.len().saturating_sub(1);
            let old = self.layers[..last].iter_mut().find(|l| l.cache.is_some());
            let any = old.is_some();
            if let Some(l) = old {
                l.cache = None;
            }
            if self.undo.len() > 1 {
                self.undo.remove(0);
            } else if !any {
                break;
            }
        }
    }
}

/// Geri al geçmişi: en çok bu kadar adım ve bellek
const UNDO_STEPS: usize = 40;
const UNDO_BYTES: usize = 1_500_000_000;

fn mesh_bytes(m: &Mesh) -> usize {
    m.vertices.len() * (12 + if m.colors.is_some() { 4 } else { 0 }) + m.faces.len() * (12 + if m.face_colors.is_some() { 4 } else { 0 })
}

/// Geçmişin belleği: adımlar arasında paylaşılan modeller bir kez sayılır
fn history_bytes(h: &[Snapshot], l: &[Layer]) -> usize {
    let mut seen = std::collections::HashSet::new();
    h.iter().flat_map(|s| &s.objects).chain(l.iter().filter_map(|l| l.cache.as_ref()).flatten()).filter(|o| seen.insert(Arc::as_ptr(&o.mesh))).map(|o| mesh_bytes(&o.mesh)).sum()
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EditResult {
    pub stats: MeshStats,
    pub objects: Vec<ObjectInfo>,
    pub layers: Vec<LayerInfo>,
    /// işlemden sonra seçili model
    pub selected: Option<usize>,
    pub report: crate::edit::OpReport,
    pub can_undo: bool,
    pub can_redo: bool,
    pub dirty: bool,
}

#[derive(Clone)]
pub struct AppState {
    pub launch_file: Option<String>,
    doc: Arc<Mutex<Document>>,
    /// süren durdurulabilir işler
    jobs: Arc<Mutex<Vec<cancel::Job>>>,
    /// arayüzün parça parça çektiği ağ verisi: (numara, veri)
    outbox: Arc<Mutex<Outbox>>,
}

#[derive(Default)]
struct Outbox {
    last: u32,
    held: Vec<(u32, Arc<Vec<u8>>)>,
}

/// Tek yanıtta giden en büyük parça. Daha büyüğü pencereyi aktarım boyunca dondurur
const PIECE: usize = 8 << 20;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenResult {
    pub path: String,
    pub name: String,
    pub format: Format,
    pub file_size: u64,
    pub stats: MeshStats,
    pub objects: Vec<ObjectInfo>,
    /// STEP'te tam çevrilemeyen yüz sayısı
    pub step_bad_faces: usize,
    /// `.3bc` projesi: katmanlar ve arayüzün araç ayarları
    pub project: bool,
    pub layers: Vec<LayerInfo>,
    pub ui: serde_json::Value,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PreviewResult {
    pub stats: MeshStats,
    pub report: crate::edit::OpReport,
    /// modellerin yüz sayıları: gizlenen model önizlemede de gizli kalır
    pub parts: Vec<usize>,
}

impl AppState {
    pub fn new(launch_file: Option<String>) -> Self {
        Self { launch_file, doc: Arc::default(), jobs: Arc::default(), outbox: Arc::default() }
    }

    fn lock(&self) -> MutexGuard<'_, Document> {
        self.doc.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Uzun işi ayrı iş parçacığında koşar. `cancel_jobs` çağrılırsa beklemeden `Err("cancelled")` döner; iş ilk ara
    /// noktada kendi durur ve sonucunu yerleştiremez (`cancel::commit`).
    pub fn cancellable<T: Send + 'static>(&self, f: impl FnOnce(&Self) -> Result<T, String> + Send + 'static) -> Result<T, String> {
        use std::sync::mpsc::{channel, RecvTimeoutError};
        let job = cancel::Job::default();
        {
            let mut jobs = self.jobs.lock().unwrap_or_else(|e| e.into_inner());
            jobs.retain(|j| j.running());
            jobs.push(job.clone());
        }
        let (tx, rx) = channel();
        let (st, own) = (self.clone(), job.clone());
        std::thread::spawn(move || {
            let r = cancel::run(&own, || f(&st));
            let _ = tx.send(r.unwrap_or_else(|| Err("cancelled".into())));
        });
        let r = loop {
            match rx.recv_timeout(std::time::Duration::from_millis(50)) {
                Ok(r) => break r,
                Err(RecvTimeoutError::Timeout) if job.cancelled() => break Err("cancelled".into()),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => break Err("Beklenmedik bir hata oluştu (ayrıntı günlükte)".into()),
            }
        };
        job.finish();
        r
    }

    /// Süren işin ilerlemesi (0..1); iş yoksa ya da bildirmiyorsa 0
    pub fn progress(&self) -> f32 {
        let jobs = self.jobs.lock().unwrap_or_else(|e| e.into_inner());
        jobs.iter().rev().find(|j| j.running()).map_or(0.0, cancel::Job::progress)
    }

    /// Büyük veriyi bekletir ve numarasıyla boyunu döner; küçükse verinin kendisini.
    /// Düzen: [numara u32][boy u32] + (numara 0 ise veri)
    pub fn send(&self, data: Vec<u8>) -> Vec<u8> {
        let mut out = Vec::with_capacity(8);
        if data.len() <= PIECE {
            out.extend(0u32.to_le_bytes());
            out.extend((data.len() as u32).to_le_bytes());
            out.extend(data);
            return out;
        }
        let mut b = self.outbox.lock().unwrap_or_else(|e| e.into_inner());
        b.last = b.last.wrapping_add(1).max(1);
        // yarım kalan eski aktarımlar birikmesin
        if b.held.len() > 2 {
            b.held.remove(0);
        }
        let id = b.last;
        out.extend(id.to_le_bytes());
        out.extend((data.len() as u32).to_le_bytes());
        b.held.push((id, Arc::new(data)));
        out
    }

    /// `send` ile bekletilen verinin `at`ten başlayan parçası; sonuncusu alınınca veri bırakılır
    pub fn piece(&self, id: u32, at: usize) -> Result<Vec<u8>, String> {
        let data = {
            let mut b = self.outbox.lock().unwrap_or_else(|e| e.into_inner());
            let i = b.held.iter().position(|x| x.0 == id).ok_or("cancelled")?;
            if at + PIECE >= b.held[i].1.len() { b.held.remove(i).1 } else { b.held[i].1.clone() }
        };
        Ok(data.get(at..(at + PIECE).min(data.len())).ok_or("cancelled")?.to_vec())
    }

    /// Büyük dosyanın kaba görünümü (`mesh_buffer` düzeninde); gerek yoksa boş
    pub fn quick_look(path: &std::path::Path) -> Vec<u8> {
        io::quick::look(path).map_or(Vec::new(), |m| pack(&[Object::new(String::new(), m)]))
    }

    /// Süren işleri durdurur
    pub fn cancel_jobs(&self) {
        for j in self.jobs.lock().unwrap_or_else(|e| e.into_inner()).drain(..) {
            j.cancel();
        }
    }

    /// Dosyadaki modeller (3MF ve STEP'te birden çok olabilir) ve çevrilemeyen STEP yüzü sayısı
    fn read(path: &std::path::Path, format: Format) -> Result<(Vec<Object>, usize), String> {
        let stem = path.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let (parts, bad) = if format == Format::Step {
            let (list, bad) = step_convert::load(path)?;
            (list.into_iter().map(|m| (String::new(), m)).collect(), bad)
        } else {
            (io::load_parts(path)?, 0)
        };
        let many = parts.len() > 1;
        let named = |(i, (name, m)): (usize, (String, Mesh))| {
            Object::new(if !name.is_empty() { name } else if many { format!("{stem} {}", i + 1) } else { stem.clone() }, m)
        };
        Ok((parts.into_iter().enumerate().map(named).collect(), bad))
    }

    pub fn open(&self, path: PathBuf) -> Result<OpenResult, String> {
        if project::is_project(&path) {
            return self.open_project(path);
        }
        let format = Format::from_path(&path).ok_or("Bu dosya türü desteklenmiyor")?;
        let file_size = std::fs::metadata(&path).map_err(|e| format!("Dosya açılamadı: {e}"))?.len();
        let (mut objs, bad) = Self::read(&path, format)?;
        objects::seat(&mut objs);
        let res = OpenResult {
            path: path.to_string_lossy().into_owned(),
            name: path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
            format,
            file_size,
            stats: objects::total(&objs).ok_or("Dosyada model yok")?,
            objects: objects::info(&objs),
            step_bad_faces: bad,
            project: false,
            layers: Vec::new(),
            ui: serde_json::Value::Null,
        };
        cancel::commit();
        *self.lock() = Document { base: objs.clone(), objects: objs, path: Some(path), format: Some(format), ..Default::default() };
        Ok(res)
    }

    fn open_project(&self, path: PathBuf) -> Result<OpenResult, String> {
        let file_size = std::fs::metadata(&path).map_err(|e| format!("Dosya açılamadı: {e}"))?.len();
        let p = project::load(&path)?;
        let res = OpenResult {
            path: path.to_string_lossy().into_owned(),
            name: path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
            format: p.format.unwrap_or(Format::Stl),
            file_size,
            stats: objects::total(&p.objects).ok_or("Dosyada model yok")?,
            objects: objects::info(&p.objects),
            step_bad_faces: 0,
            project: true,
            layers: layers::info(&p.layers),
            ui: p.ui,
        };
        cancel::commit();
        // biçim boş: slicer'a proje dosyası değil 3MF gider
        *self.lock() = Document { base: p.base, layers: p.layers, objects: p.objects, path: Some(path), source: p.format, ..Default::default() };
        Ok(res)
    }

    /// Modeli katmanları ve araç ayarlarıyla proje dosyasına yazar
    pub fn save_project(&self, path: PathBuf, ui: serde_json::Value) -> Result<String, String> {
        // kopya alınır: büyük dosya yazılırken arayüz kilitlenmesin
        let p = {
            let d = self.lock();
            if d.objects.is_empty() {
                return Err("Açık model yok".into());
            }
            project::Project { format: d.source.or(d.format), base: d.base.clone(), layers: layers::strip(&d.layers), objects: d.objects.clone(), ui }
        };
        project::save(&path, &p)?;
        let mut d = self.lock();
        d.path = Some(path.clone());
        d.source = p.format;
        d.format = None;
        d.dirty = false;
        Ok(path.to_string_lossy().into_owned())
    }

    /// İşlemi belgeye dokunmadan hesaplar; `edit` aynı istekle çağrılınca bu sonuç yerleşir
    pub fn preview(&self, op: &crate::edit::EditOp, target: Option<usize>) -> Result<PreviewResult, String> {
        let mut work = self.objects()?;
        let key = preview_key(&work, op, target);
        let (report, selected) = objects::apply(&mut work, op, target)?;
        let stats = objects::total(&work).ok_or("İşlemden sonra model kalmıyor")?;
        let parts = work.iter().map(|o| o.mesh.faces.len()).collect();
        cancel::commit();
        self.lock().preview = Some(Preview { key, objects: work, report: report.clone(), selected });
        Ok(PreviewResult { stats, report, parts })
    }

    pub fn preview_buffer(&self) -> Result<Vec<u8>, String> {
        let objs = self.lock().preview.as_ref().map(|p| p.objects.clone()).ok_or("Önizleme yok")?;
        Ok(pack(&objs))
    }

    pub fn drop_preview(&self) {
        self.lock().preview = None;
    }

    fn objects(&self) -> Result<Vec<Object>, String> {
        let o = self.lock().objects.clone();
        if o.is_empty() { Err("Açık model yok".into()) } else { Ok(o) }
    }

    fn result(d: &Document, report: crate::edit::OpReport, selected: Option<usize>) -> Result<EditResult, String> {
        Ok(EditResult {
            stats: objects::total(&d.objects).ok_or("Açık model yok")?,
            objects: objects::info(&d.objects),
            layers: layers::info(&d.layers),
            selected,
            report,
            can_undo: !d.undo.is_empty(),
            can_redo: !d.redo.is_empty(),
            dirty: d.dirty,
        })
    }

    /// Yeni durumu geçmişe ekleyerek yerleştirir
    fn commit(&self, work: Vec<Object>, change: Change, report: crate::edit::OpReport, selected: Option<usize>) -> Result<EditResult, String> {
        cancel::commit();
        let mut d = self.lock();
        if d.objects.is_empty() {
            return Err("Açık model yok".into());
        }
        let old = d.held.take().unwrap_or_else(|| d.snapshot());
        d.undo.push(old);
        d.redo.clear();
        d.preview = None;
        d.dirty = true;
        match change {
            Change::Step(s) => layers::push(&mut d.layers, s, &work),
            Change::Layers(l) => d.layers = l,
        }
        d.objects = work;
        d.trim();
        Self::result(&d, report, selected)
    }

    /// Düzenleme uygular; başarısız olursa hiçbir model değişmez. `target`: seçili model, yoksa hepsi
    pub fn edit(&self, op: &crate::edit::EditOp, target: Option<usize>) -> Result<EditResult, String> {
        let mut work = self.objects()?;
        let step = Step::edit(&work, op, target)?;
        let ready = self.lock().preview.take().filter(|p| p.key == preview_key(&work, op, target));
        let (report, selected) = match ready {
            Some(p) => {
                work = p.objects;
                (p.report, p.selected)
            }
            None => objects::apply(&mut work, op, target)?,
        };
        self.commit(work, Change::Step(step), report, selected)
    }

    /// Katmanı açar/kapatır (`on`) ya da siler (`None`) ve sonrasını yeniden hesaplar
    pub fn set_layer(&self, id: u64, on: Option<bool>) -> Result<EditResult, String> {
        let (base, mut list) = {
            let d = self.lock();
            (d.base.clone(), d.layers.clone())
        };
        let i = list.iter().position(|l| l.id == id).ok_or("Katman yok")?;
        match on {
            Some(v) => list[i].on = v,
            None => {
                list.remove(i);
            }
        }
        let work = layers::rebuild(&base, &mut list, i);
        self.commit(work, Change::Layers(list), Default::default(), None)
    }

    /// Katmanı düzenlemek için geçmişe yazmadan kapatır. `before`: sonraki katmanlar da gösterilmez, yüz numaraları
    /// işlemin gördüğü modele göre olur
    pub fn hold_layer(&self, id: u64, before: bool) -> Result<EditResult, String> {
        self.release_layer()?;
        let (base, mut list) = {
            let d = self.lock();
            (d.base.clone(), d.layers.clone())
        };
        let i = list.iter().position(|l| l.id == id).ok_or("Katman yok")?;
        list[i].on = false;
        let work = if before { layers::rebuild(&base, &mut list[..i], i) } else { layers::rebuild(&base, &mut list, i) };
        let target = list[i].target(&work);
        cancel::commit();
        let mut d = self.lock();
        let old = d.snapshot();
        d.held = Some(old);
        d.layers = list;
        d.objects = work;
        d.preview = None;
        Self::result(&d, Default::default(), target)
    }

    /// Düzenlemeden vazgeçildi: katman eski haline döner
    pub fn release_layer(&self) -> Result<EditResult, String> {
        let mut d = self.lock();
        if let Some(s) = d.held.take() {
            Self::put_back(&mut d, s);
        }
        Self::result(&d, Default::default(), None)
    }

    /// Katmanın işlemini değiştirir ve sonrasını yeniden hesaplar
    pub fn edit_layer(&self, id: u64, op: &crate::edit::EditOp) -> Result<EditResult, String> {
        let (base, mut list) = {
            let d = self.lock();
            (d.base.clone(), d.layers.clone())
        };
        let i = list.iter().position(|l| l.id == id).ok_or("Katman yok")?;
        let before = layers::rebuild(&base, &mut list[..i], i);
        let target = list[i].target(&before);
        list[i].replace(Step::edit(&before, op, target)?);
        let work = layers::rebuild(&base, &mut list, i);
        if let Some(e) = list[i].failed() {
            return Err(e);
        }
        self.commit(work, Change::Layers(list), Default::default(), None)
    }

    /// Yüzeye oturan parçanın gövdesi
    pub fn wrapped(&self, part: &crate::edit::Part) -> Result<Mesh, String> {
        let objs = self.objects()?;
        let p = part.place.ok_or("Önce modelde bir yere tıklayın")?;
        part.mesh(Some(&objs[objects::nearest(&objs, p.point)].mesh))
    }

    /// Dosyaları açık tablaya ekler
    pub fn add(&self, paths: &[PathBuf]) -> Result<EditResult, String> {
        let mut work = self.objects()?;
        let mut new = Vec::new();
        for p in paths {
            cancel::check();
            if project::is_project(p) {
                new.push(project::load(p)?.objects);
                continue;
            }
            let format = Format::from_path(p).ok_or("Bu dosya türü desteklenmiyor")?;
            new.push(Self::read(p, format)?.0);
        }
        let step = Step::add(&mut work, new);
        let last = work.len() - 1;
        self.commit(work, Change::Step(step), Default::default(), Some(last))
    }

    pub fn undo_redo(&self, redo: bool) -> Result<EditResult, String> {
        let mut d = self.lock();
        if let Some(s) = d.held.take() {
            Self::put_back(&mut d, s);
            return Self::result(&d, Default::default(), None);
        }
        let s = if redo { d.redo.pop() } else { d.undo.pop() }.ok_or("Geri alınacak adım yok")?;
        let cur = d.snapshot();
        if redo { &mut d.undo } else { &mut d.redo }.push(cur);
        Self::put_back(&mut d, s);
        Self::result(&d, Default::default(), None)
    }

    fn put_back(d: &mut Document, s: Snapshot) {
        let old = std::mem::replace(&mut d.layers, s.layers);
        layers::restore(&mut d.layers, &old, &s.objects);
        d.objects = s.objects;
        d.dirty = s.dirty;
    }

    pub fn close(&self) {
        *self.lock() = Document::default();
    }

    /// Kesme bağlantılarının yerlerini denetler ya da seçer (model değişmez)
    pub fn plan_connectors(&self, normal: [f32; 3], offset: f32, k: &mesh_core::ops::connect::Connectors, auto: Option<usize>, target: Option<usize>) -> Result<mesh_core::ops::connect::Plan, String> {
        let objs = self.objects()?;
        let m = match target {
            Some(i) => objs.get(i).ok_or("Geçersiz model")?.mesh.clone(),
            None => objects::merged(&objs),
        };
        mesh_core::ops::connect::plan(&m, normal, offset, k, auto)
    }

    /// Tablaya bölmenin kesim yerleri
    pub fn plan_plate(&self, plate: &mesh_core::ops::plate::Plate, target: Option<usize>) -> Result<mesh_core::ops::plate::Layout, String> {
        let objs = self.objects()?;
        let i = target.or((objs.len() == 1).then_some(0)).ok_or("Önce bir model seçin")?;
        let m = objs.get(i).ok_or("Geçersiz model")?.mesh.clone();
        mesh_core::ops::plate::layout(&m, plate)
    }

    /// Bozuk görünen yerler; yüz numaraları birleşik ağa göre
    pub fn find_defects(&self, angle: f32) -> Result<Vec<Vec<u32>>, String> {
        let mut from = 0;
        let mut out = Vec::new();
        for o in self.objects()? {
            out.extend(mesh_core::ops::heal::find_defects(&o.mesh, angle).into_iter().map(|d| d.into_iter().map(|f| f + from).collect()));
            from += o.mesh.faces.len() as u32;
        }
        Ok(out)
    }

    /// Verilen yönlere bakan yüzler. `target`: yalnız o model.
    /// Düzen: [n u32] + n yüz numarası (birleşik ağda, u32) + yüz başına üç köşenin sınıra uzaklığı (f32 x3)
    pub fn sides(&self, dirs: &[[f32; 3]], angle: f32, visible: bool, target: Option<usize>) -> Result<Vec<u8>, String> {
        let mut from = 0;
        let (mut faces, mut far) = (Vec::new(), Vec::new());
        for (i, o) in self.objects()?.iter().enumerate() {
            if target.map_or(true, |t| t == i) {
                // yüzleri ters duran dosyada ön yerine arka seçilmesin
                let mut m = Mesh::clone(&o.mesh);
                mesh_core::ops::repair::face_outward(&mut m);
                let s = mesh_core::ops::sides::sides(&m, dirs, angle, visible);
                far.extend(mesh_core::ops::sides::border_distance(&o.mesh, &s));
                faces.extend(s.iter().map(|f| f + from));
            }
            from += o.mesh.faces.len() as u32;
        }
        let mut b = Vec::with_capacity(4 + faces.len() * 16);
        b.extend((faces.len() as u32).to_le_bytes());
        b.extend(faces.iter().flat_map(|f| f.to_le_bytes()));
        b.extend(far.iter().flatten().flat_map(|d| d.to_le_bytes()));
        Ok(b)
    }

    /// Yüzün (birleşik ağ numarası) bulunduğu yuvarlak yer; `point`: tıklanan nokta
    pub fn round_at(&self, face: usize, point: [f32; 3]) -> Result<Option<mesh_core::ops::round::Round>, String> {
        let objs = self.objects()?;
        let (i, local) = objects::locate(&objs, face)?;
        Ok(mesh_core::ops::round::find_near(&objs[i].mesh, local, point))
    }

    /// Tıklanan yerin diş açılabilecek mili ya da deliği
    pub fn thread_at(&self, face: usize, point: [f32; 3]) -> Result<Option<mesh_core::ops::round::Round>, String> {
        let objs = self.objects()?;
        let (i, local) = objects::locate(&objs, face)?;
        Ok(mesh_core::ops::thread::target(&objs[i].mesh, local, point))
    }

    /// Tıklanan yer ve karşısındaki yüzeyler (ölçü değiştirme)
    pub fn dim_at(&self, face: usize, point: [f32; 3]) -> Result<Option<mesh_core::ops::dims::Picked>, String> {
        let objs = self.objects()?;
        let (i, local) = objects::locate(&objs, face)?;
        Ok(mesh_core::ops::dims::pick(&objs[i].mesh, local, point))
    }

    /// Bütün modellerdeki açıklıkların ve düz yüzlerin merkezleri; yüz numaraları tablanın bütününe göre
    pub fn centres(&self) -> Result<Vec<(usize, mesh_core::ops::centre::Centre)>, String> {
        let objs = self.objects()?;
        let mut out = Vec::new();
        let mut first = 0;
        for (i, o) in objs.iter().enumerate() {
            out.extend(mesh_core::ops::centre::centres(&o.mesh, 3000).into_iter().map(|mut c| {
                c.face += first;
                (i, c)
            }));
            first += o.mesh.faces.len() as u32;
        }
        Ok(out)
    }

    /// Modellerdeki tam çevreli delik ve miller: (model sırası, yer)
    pub fn rounds(&self, target: Option<usize>, max: usize) -> Result<Vec<(usize, mesh_core::ops::round::Round)>, String> {
        let objs = self.objects()?;
        let mut out = Vec::new();
        for (i, o) in objs.iter().enumerate().filter(|x| target.is_none_or(|t| t == x.0)) {
            out.extend(mesh_core::ops::round::all(&o.mesh, max - out.len()).into_iter().map(|r| (i, r)));
        }
        Ok(out)
    }

    /// İki yerin arasındaki ölçü
    pub fn dim_between(&self, a: mesh_core::ops::dims::Place, b: mesh_core::ops::dims::Place) -> Result<mesh_core::ops::dims::Gap, String> {
        let objs = self.objects()?;
        let i = objects::nearest(&objs, a.point);
        if objects::nearest(&objs, b.point) != i {
            return Err("İki yer de aynı modelde olmalı".into());
        }
        mesh_core::ops::dims::measure(&objs[i].mesh, a, b)
    }

    /// Modellerin tablaya oturabileceği yüzeyler. `target`: yalnız o model
    pub fn rests(&self, target: Option<usize>) -> Result<Vec<mesh_core::ops::rests::Rest>, String> {
        Ok(self.objects()?.iter().enumerate().filter(|(i, o)| target.is_none_or(|t| t == *i) && !o.mesh.is_cloud()).flat_map(|(_, o)| mesh_core::ops::rests::rests(&o.mesh)).collect())
    }

    /// Her amaca en uygun baskı duruşu; hedef tek model olmalı
    pub fn orient_plan(&self, target: Option<usize>) -> Result<Vec<(mesh_core::ops::orient::Goal, mesh_core::ops::orient::Pose)>, String> {
        let objs = self.objects()?;
        let i = target.or((objs.len() == 1).then_some(0));
        Ok(i.and_then(|i| objs.get(i)).map_or(Vec::new(), |o| objects::poses(&o.mesh).to_vec()))
    }

    /// Destek önizlemesi. Düzen: [temas u32][yetişilemeyen u32][alan f32][hacim f32] + noktalar f32 x3 + üçgenler f32 x9
    pub fn support_preview(&self, o: &mesh_core::ops::support::Support, target: Option<usize>) -> Result<Vec<u8>, String> {
        let made = objects::supports(&self.objects()?, o, target, false)?;
        let count = |f: fn(&mesh_core::ops::support::Built) -> usize| made.iter().map(|x| f(&x.1)).sum::<usize>() as u32;
        let (mut area, mut volume) = (0.0, 0.0);
        for (_, b) in &made {
            let s = mesh_core::stats::compute(&b.mesh);
            area += s.area as f32;
            volume += s.volume as f32;
        }
        let mut out: Vec<u8> = Vec::new();
        out.extend(count(|b| b.points.len()).to_le_bytes());
        out.extend(count(|b| b.missed.len()).to_le_bytes());
        out.extend(area.to_le_bytes());
        out.extend(volume.to_le_bytes());
        let points = made.iter().flat_map(|x| &x.1.points).chain(made.iter().flat_map(|x| &x.1.missed)).copied();
        let tris = made.iter().flat_map(|x| (0..x.1.mesh.faces.len()).flat_map(|f| x.1.mesh.tri(f)));
        out.extend(points.chain(tris).flatten().flat_map(f32::to_le_bytes));
        Ok(out)
    }

    /// Yüz başına et kalınlığı (mm), birleşik ağın sırasıyla
    pub fn thickness(&self) -> Result<Vec<f32>, String> {
        Ok(self.objects()?.iter().flat_map(|o| mesh_core::topo::sound_thickness(&o.mesh)).collect())
    }

    pub fn stats(&self) -> Result<MeshStats, String> {
        objects::total(&self.lock().objects).ok_or_else(|| "Açık model yok".into())
    }

    /// Düzen: [köşe sayısı u32][yüz sayısı u32][renk: 0 yok, 1 köşe başına, 2 yüz başına][0 u32]
    /// + köşeler f32 x3 + yüzler u32 x3 + (renk varsa) RGBA u8 x4. Hepsi küçük uçlu.
    pub fn mesh_buffer(&self) -> Result<Vec<u8>, String> {
        Ok(pack(&self.objects()?))
    }

    /// 3MF'de modeller ayrı nesne olarak, diğer biçimlerde tek ağ olarak yazılır
    fn write(objs: &[Object], path: &std::path::Path, format: Format, opt: &SaveOptions) -> Result<(), String> {
        // nokta bulutları kaydedilmez
        let solid: Vec<Object> = objs.iter().filter(|o| !o.mesh.is_cloud()).cloned().collect();
        let objs = if solid.is_empty() { objs } else { &solid[..] };
        if format == Format::ThreeMf {
            let parts: Vec<_> = objs.iter().map(|o| (o.name.as_str(), &*o.mesh)).collect();
            io::save_parts(&parts, path, opt)
        } else {
            io::save(&objects::merged(objs), path, format, opt)
        }
    }

    pub fn save(&self, path: PathBuf, format: Format, opt: SaveOptions) -> Result<String, String> {
        if !format.writable() {
            return Err("Bu biçimde kayıt desteklenmiyor".into());
        }
        // kopya alınır: büyük dosya yazılırken arayüz kilitlenmesin
        Self::write(&self.objects()?, &path, format, &opt)?;
        let mut d = self.lock();
        d.path = Some(path.clone());
        d.format = Some(format);
        d.dirty = false;
        Ok(path.to_string_lossy().into_owned())
    }

    /// Slicer'a verilecek dosya: değişmemiş STL/3MF/OBJ ise özgün dosya; düzenlenmişse ya da biçim
    /// slicer'larda ortak değilse (STEP, PLY, OFF) geçici klasöre yazılır:
    /// renksiz tek model STL (Bambu Studio yabancı 3MF'de "Bambu Lab'e ait değil" notu gösterir), renkli ya da çok model 3MF.
    /// Dönen: (yol, dışa aktarıldı mı)
    pub fn slicer_file(&self) -> Result<(PathBuf, bool), String> {
        let (path, format, dirty) = {
            let d = self.lock();
            if d.objects.is_empty() {
                return Err("Açık model yok".into());
            }
            (d.path.clone(), d.format, d.dirty)
        };
        if let (Some(p), Some(f), false, false) = (&path, format, dirty, self.objects()?.iter().any(|o| o.mesh.is_cloud())) {
            if matches!(f, Format::Stl | Format::ThreeMf | Format::Obj) && p.is_file() {
                return Ok((p.clone(), false));
            }
        }
        let stem = path.as_ref().and_then(|p| p.file_stem()).map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "model".into());
        let dir = std::env::temp_dir().join("KarvaStudio").join("slicer");
        std::fs::create_dir_all(&dir).map_err(|e| format!("Geçici klasör oluşturulamadı: {e}"))?;
        let objs = self.objects()?;
        let (ext, format) = if objs.len() == 1 && !objs[0].mesh.has_colors() { ("stl", Format::Stl) } else { ("3mf", Format::ThreeMf) };
        let out = dir.join(format!("{stem}.{ext}"));
        Self::write(&objs, &out, format, &SaveOptions::default())?;
        Ok((out, true))
    }
}

/// Açık belgeye dokunmadan bir dosyanın slicer'a gidecek hali: ortak biçimler olduğu gibi, ötekiler çevrilerek
pub fn slicer_file_of(path: PathBuf) -> Result<(PathBuf, bool), String> {
    if !path.is_file() {
        return Err("Dosya bulunamadı".into());
    }
    let ext = path.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    if ["stl", "3mf", "obj"].contains(&ext.as_str()) {
        return Ok((path, false));
    }
    let st = AppState::new(None);
    st.open(path)?;
    if st.objects()?.iter().any(|o| o.mesh.is_cloud()) {
        return Err("Nokta bulutu dilimleyiciye gönderilemez, önce katıya çevirin".into());
    }
    st.slicer_file()
}

/// Görüntüleyicinin ikili ağ biçimi: başlık (köşe, yüz, renk türü, 0) + diziler
fn pack(objs: &[Object]) -> Vec<u8> {
    let m = objects::merged(objs);
    let nv = m.vertices.len();
    let nf = m.faces.len();
    let colors = m.face_colors.as_ref().or(m.colors.as_ref());
    let kind = if m.face_colors.is_some() { 2 } else { m.colors.is_some() as u32 };
    let mut b = Vec::with_capacity(16 + nv * 12 + nf * 12 + colors.map_or(0, |c| c.len() * 4));
    for x in [nv as u32, nf as u32, kind, 0] {
        b.extend_from_slice(&x.to_le_bytes());
    }
    for v in &m.vertices {
        for c in v {
            b.extend_from_slice(&c.to_le_bytes());
        }
    }
    for f in &m.faces {
        for i in f {
            b.extend_from_slice(&i.to_le_bytes());
        }
    }
    if let Some(c) = colors {
        for x in c {
            b.extend_from_slice(x);
        }
    }
    b
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(n: &str) -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../samples").join(n)
    }

    /// Büyük veri parçalanıp birleşince aynı kalır, sonunda bellekte durmaz
    #[test]
    fn big_buffers_travel_in_pieces() {
        let st = AppState::new(None);
        let head = |b: &[u8]| [0, 4].map(|i| u32::from_le_bytes(b[i..i + 4].try_into().unwrap()));
        let small = st.send(vec![7; 100]);
        assert_eq!((head(&small), small.len()), ([0, 100], 108));
        let data: Vec<u8> = (0..PIECE * 2 + 5).map(|i| (i * 31 % 251) as u8).collect();
        let [id, n] = head(&st.send(data.clone()));
        let mut got = Vec::new();
        while got.len() < n as usize {
            got.extend(st.piece(id, got.len()).unwrap());
        }
        assert!(got == data);
        assert!(st.piece(id, 0).is_err() && st.outbox.lock().unwrap().held.is_empty());
    }

    #[test]
    fn slicer_file_choice() {
        let (stl, ply) = (sample("kutu.stl"), sample("torus_renkli.ply"));
        if !stl.exists() || !ply.exists() {
            return;
        }
        let st = AppState::new(None);
        st.open(stl.clone()).unwrap();
        assert_eq!(st.slicer_file().unwrap(), (stl.clone(), false));
        // Keşfet: açık belge olmadan dosyadan
        assert_eq!(slicer_file_of(stl.clone()).unwrap(), (stl.clone(), false));
        assert_eq!(slicer_file_of(ply.clone()).unwrap().0.extension().unwrap(), "3mf");
        assert!(slicer_file_of(stl.with_file_name("yok.stl")).is_err());
        // düzenlenmiş renksiz tek model geçici STL, birden çok model 3MF olarak gider
        st.lock().dirty = true;
        let (p, exp) = st.slicer_file().unwrap();
        assert!(exp && p.extension().unwrap() == "stl" && mesh_core::io::load(&p).unwrap().faces.len() == st.lock().objects[0].mesh.faces.len());
        let twin = st.lock().objects[0].clone();
        st.lock().objects.push(twin);
        assert_eq!(st.slicer_file().unwrap().0.extension().unwrap(), "3mf");
        // renkli PLY 3MF'ye çevrilir, renkler korunur
        st.open(ply).unwrap();
        let (p, exp) = st.slicer_file().unwrap();
        assert!(exp);
        let m = mesh_core::io::load(&p).unwrap();
        assert!(m.colors.is_some());
        assert_eq!(m.faces.len(), 11520);
    }

    /// Uzun işlemlerde ilerleme zamana ne kadar uyuyor: PACE_FILE, PACE_OPS (satır başına bir işlem, JSON)
    #[test]
    #[ignore]
    fn pace() {
        let st = AppState::new(None);
        let t = std::time::Instant::now();
        st.open(std::env::var("PACE_FILE").unwrap().into()).unwrap();
        println!("açma {:.2} sn", t.elapsed().as_secs_f32());
        for l in std::env::var("PACE_OPS").unwrap().lines().filter(|l| !l.trim().is_empty()) {
            let op: crate::edit::EditOp = serde_json::from_str(l).unwrap();
            let (s2, t) = (st.clone(), std::time::Instant::now());
            let h = std::thread::spawn(move || s2.cancellable(move |s| s.preview(&op, None)).map(|_| ()));
            let mut seen = vec![];
            while !h.is_finished() {
                seen.push((t.elapsed().as_secs_f32(), st.progress()));
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            let all = t.elapsed().as_secs_f32();
            let at: Vec<String> = (1..10).map(|i| format!("{:.0}", 100.0 * seen.iter().rev().find(|x| x.0 <= all * i as f32 / 10.0).map_or(0.0, |x| x.1))).collect();
            println!("{all:6.2} sn  [{}]  {} {}", at.join(" "), &l[..l.len().min(70)], h.join().unwrap().err().unwrap_or_default());
        }
    }

    #[test]
    fn cancelled_job_changes_nothing() {
        let st = AppState::new(None);
        st.lock().objects = vec![Object::new("k".into(), Mesh::new(vec![[0., 0., 0.], [1., 0., 0.], [0., 1., 0.]], vec![[0, 1, 2]]))];
        let r = st.cancellable(|s| {
            s.cancel_jobs();
            s.commit(Vec::new(), Change::Layers(Vec::new()), Default::default(), None)
        });
        assert_eq!(r.err().as_deref(), Some("cancelled"));
        assert_eq!(st.lock().objects.len(), 1);
        assert_eq!(st.lock().undo.len(), 0);
        let mv = crate::edit::EditOp::Move { x: 1., y: 0., z: 0. };
        assert!(st.cancellable(move |s| s.edit(&mv, None)).unwrap().can_undo);
        // katman kapat, geri al
        let x = |st: &AppState| st.lock().objects[0].stats.aabb.min[0];
        let first = st.lock().undo[0].objects.clone();
        st.lock().base = first;
        assert_eq!(x(&st), 1.0);
        st.set_layer(1, Some(false)).unwrap();
        assert_eq!(x(&st), 0.0);
        st.undo_redo(false).unwrap();
        assert_eq!((x(&st), st.lock().layers[0].on), (1.0, true));
    }

    #[test]
    fn part_layer_is_edited_in_place() {
        let dir = std::env::temp_dir();
        let p = dir.join(format!("karva_part_{}.stl", std::process::id()));
        let cube = mesh_core::ops::shapes::make(mesh_core::ops::shapes::Shape::Box, [20.0; 3], 4).unwrap();
        io::save(&cube, &p, Format::Stl, &SaveOptions::default()).unwrap();
        let st = AppState::new(None);
        st.open(p.clone()).unwrap();
        std::fs::remove_file(&p).unwrap();
        let op = |x: f32, h: f32| -> crate::edit::EditOp {
            serde_json::from_str(&format!(r#"{{"op":"addShape","shape":"box","size":[4,4,{h}],"sides":4,"name":"k","mode":"add","wrap":true,"place":{{"point":[{x},0,20],"rot":[[1,0,0],[0,1,0],[0,0,1]],"base":[{x},0,19]}}}}"#)).unwrap()
        };
        let r = st.edit(&op(0.0, 3.0), None).unwrap();
        let id = serde_json::to_value(&r.layers[0]).unwrap()["id"].as_u64().unwrap();
        assert!((r.stats.volume - 8032.0).abs() < 0.1);
        st.edit(&crate::edit::EditOp::Move { x: 0.0, y: 0.0, z: 5.0 }, None).unwrap();
        // gizle, vazgeç: her şey eskisi gibi
        assert!((st.hold_layer(id, false).unwrap().stats.volume - 8000.0).abs() < 0.1);
        let r = st.release_layer().unwrap();
        assert!((r.stats.volume - 8032.0).abs() < 0.1 && r.can_undo);
        // gizle, değiştir: sonraki katman korunur, tek adımda geri alınır
        st.hold_layer(id, false).unwrap();
        let r = st.edit_layer(id, &op(3.0, 6.0)).unwrap();
        assert!((r.stats.volume - 8080.0).abs() < 0.1 && r.layers.len() == 2 && (r.stats.aabb.max[2] - 30.0).abs() < 1e-3);
        assert!((st.undo_redo(false).unwrap().stats.volume - 8032.0).abs() < 0.1);
        assert!((st.undo_redo(true).unwrap().stats.volume - 8080.0).abs() < 0.1);
    }

    #[test]
    fn point_cloud_to_solid() {
        // altı açık yarım küre
        let mut s = String::new();
        for i in 0..6000 {
            let (z, a) = ((i as f32 + 0.5) / 6000.0, i as f32 * 2.399963);
            let r = (1.0 - z * z).sqrt();
            s += &format!("{} {} {}\n", 20.0 * r * a.cos(), 20.0 * r * a.sin(), 20.0 * z);
        }
        let dir = std::env::temp_dir();
        let (p, out) = (dir.join(format!("karva_{}.xyz", std::process::id())), dir.join(format!("karva_{}.stl", std::process::id())));
        std::fs::write(&p, s).unwrap();
        let st = AppState::new(None);
        let o = st.open(p.clone()).unwrap();
        std::fs::remove_file(&p).unwrap();
        assert_eq!((o.stats.vertices, o.stats.faces, o.stats.watertight), (6000, 0, false));
        assert_eq!(st.mesh_buffer().unwrap().len(), 16 + 6000 * 12);
        assert!(st.edit(&crate::edit::EditOp::Subdivide, None).is_err());
        assert!(st.slicer_file().is_err() && st.save(out.clone(), Format::Stl, SaveOptions::default()).is_err());
        assert!(st.thickness().unwrap().is_empty() && st.find_defects(30.0).unwrap().is_empty());
        st.edit(&crate::edit::EditOp::Move { x: 5.0, y: 0.0, z: 0.0 }, None).unwrap();
        let op = serde_json::from_str(r#"{"op":"reconstruct","kind":"flat","smooth":1,"clean":true}"#).unwrap();
        let r = st.edit(&op, None).unwrap();
        let v = 2.0 / 3.0 * std::f64::consts::PI * 8000.0;
        assert!(r.stats.watertight && (r.stats.volume - v).abs() < v * 0.03, "{:?} {v}", r.stats);
        st.save(out.clone(), Format::Stl, SaveOptions::default()).unwrap();
        std::fs::remove_file(out).unwrap();
        // geri alınca noktalar gelir
        assert_eq!(st.undo_redo(false).unwrap().stats.faces, 0);
    }

    /// Projeden açılan model kaydedildiği gibidir; katmanları kapatılıp düzenlenebilir
    #[test]
    fn project_keeps_layers_and_settings() {
        use crate::edit::EditOp;
        let dir = std::env::temp_dir();
        let src = dir.join(format!("karva_proje_{}.stl", std::process::id()));
        let out = dir.join(format!("karva_proje_{}.3bc", std::process::id()));
        let cube = mesh_core::ops::shapes::make(mesh_core::ops::shapes::Shape::Box, [20.0; 3], 4).unwrap();
        std::fs::write(&src, mesh_core::io::to_bytes(&cube, Format::Stl, &SaveOptions::default()).unwrap()).unwrap();
        let st = AppState::new(None);
        st.open(src.clone()).unwrap();
        let op = |s: &str| serde_json::from_str::<EditOp>(s).unwrap();
        st.edit(&op(r#"{"op":"subdivide"}"#), None).unwrap();
        st.edit(&op(r#"{"op":"region","ranges":[[0,3]],"action":{"kind":"paint","color":[200,10,20,255]}}"#), None).unwrap();
        st.add(&[src.clone()]).unwrap();
        let a = st.edit(&op(r#"{"op":"scale","x":2,"y":1,"z":1}"#), Some(1)).unwrap();
        st.save_project(out.clone(), serde_json::json!({ "4": { "x": 2 } })).unwrap();

        let st = AppState::new(None);
        let r = st.open(out.clone()).unwrap();
        assert!(r.project && r.layers.len() == 4 && r.ui["4"]["x"] == 2);
        assert_eq!((r.objects.len(), r.stats.faces, r.stats.volume), (2, a.stats.faces, a.stats.volume));
        // katmanlar baştan hesaplanınca da aynı sonuç
        let off = st.set_layer(1, Some(false)).unwrap();
        assert_eq!(off.stats.faces, 24);
        assert_eq!(st.set_layer(1, Some(true)).unwrap().stats.faces, a.stats.faces);
        let l = serde_json::to_value(&st.set_layer(2, Some(true)).unwrap().layers).unwrap();
        assert!(l.as_array().unwrap().iter().all(|l| l["error"].is_null()), "{l}");
        // son katman yalnız kendi modelinde düzenlenir
        assert_eq!(st.hold_layer(4, true).unwrap().selected, Some(1));
        let r = st.edit_layer(4, &op(r#"{"op":"scale","x":3,"y":1,"z":1}"#)).unwrap();
        assert!((r.stats.volume - 8000.0 * 4.0).abs() < 1.0, "{}", r.stats.volume);
        assert!(!st.slicer_file().unwrap().0.ends_with(out.file_name().unwrap()));
        // bozuk dosya hata verir, açık belge kalır
        std::fs::write(&out, b"bozuk").unwrap();
        assert!(st.open(out.clone()).is_err() && st.mesh_buffer().is_ok());
        for p in [src, out] {
            std::fs::remove_file(p).unwrap();
        }
    }

    /// Önizleme belgeyi değiştirmez; aynı istek uygulanınca hazır sonuç yerleşir
    #[test]
    fn preview_changes_nothing_until_applied() {
        use crate::edit::EditOp;
        let st = AppState::new(None);
        st.open(sample("kutu.stl")).unwrap();
        let before = st.mesh_buffer().unwrap();
        let op: EditOp = serde_json::from_str(r#"{"op":"subdivide"}"#).unwrap();
        let p = st.preview(&op, None).unwrap();
        assert_eq!(st.mesh_buffer().unwrap(), before);
        let shown = st.preview_buffer().unwrap();
        assert!(shown.len() > before.len());
        let other: EditOp = serde_json::from_str(r#"{"op":"move","x":1,"y":0,"z":0}"#).unwrap();
        assert_ne!(super::preview_key(&st.objects().unwrap(), &op, None), super::preview_key(&st.objects().unwrap(), &other, None));
        let r = st.edit(&op, None).unwrap();
        assert_eq!((r.stats.faces, st.mesh_buffer().unwrap()), (p.stats.faces, shown));
        assert!(st.preview_buffer().is_err());
        assert_eq!(st.undo_redo(false).unwrap().stats.faces * 4, p.stats.faces);
    }

    /// Desen kaydedilen STL'de gerçek geometridir: kabart dışarı taşar, oy içeri girer
    #[test]
    fn texture_is_geometry_in_saved_stl() {
        let dir = std::env::temp_dir();
        let src = dir.join(format!("karva_desen_{}.stl", std::process::id()));
        let out = dir.join(format!("karva_desen_{}_son.stl", std::process::id()));
        let cube = mesh_core::ops::shapes::make(mesh_core::ops::shapes::Shape::Box, [40.0, 10.0, 30.0], 4).unwrap();
        std::fs::write(&src, mesh_core::io::to_bytes(&cube, Format::Stl, &SaveOptions::default()).unwrap()).unwrap();
        for depth in [0.8f64, -0.8] {
            let st = AppState::new(None);
            st.open(src.clone()).unwrap();
            let op = format!(
                r#"{{"op":"texture","pattern":{{"width":2,"height":1,"data":[0,255],"size":8,"gap":0,"angle":0,"shift":[0,0],"stagger":false,"depth":{depth},"detail":0.4,"mapping":{{"kind":"box"}},"keepEdges":true,"skipBase":true}}}}"#
            );
            st.edit(&serde_json::from_str(&op).unwrap(), None).unwrap();
            st.save(out.clone(), Format::Stl, SaveOptions::default()).unwrap();
            let s = mesh_core::stats::compute(&mesh_core::io::load(&out).unwrap());
            assert!(s.watertight && s.faces > 1000);
            assert!((s.volume - 12000.0) * depth.signum() > 700.0, "{depth}: {}", s.volume);
        }
        std::fs::remove_file(src).unwrap();
        std::fs::remove_file(out).unwrap();
    }

    #[test]
    fn many_objects_roundtrip() {
        let (stl, ply) = (sample("kutu.stl"), sample("torus_renkli.ply"));
        if !stl.exists() || !ply.exists() {
            return;
        }
        let st = AppState::new(None);
        st.open(stl).unwrap();
        let r = st.add(&[ply]).unwrap();
        assert_eq!((r.objects.len(), r.selected, r.can_undo), (2, Some(1), true));
        assert!(r.objects[1].stats.aabb.min[0] > r.objects[0].stats.aabb.max[0] + 4.9);
        // 3MF'de ayrı nesneler: ad, renk ve yer korunur
        let p = std::env::temp_dir().join(format!("karva_{}.3mf", std::process::id()));
        st.save(p.clone(), Format::ThreeMf, SaveOptions::default()).unwrap();
        let st2 = AppState::new(None);
        let o = st2.open(p.clone()).unwrap();
        std::fs::remove_file(&p).unwrap();
        assert_eq!(o.objects.len(), 2);
        assert_eq!(o.objects[1].name, "torus_renkli");
        assert!(!o.objects[0].stats.has_colors || o.objects[1].stats.has_colors);
        assert!((o.stats.volume - r.stats.volume).abs() < 1.0);
        let c = o.stats.aabb.center();
        // açılan dosya düzeni bozulmadan tablaya ortalanır ve oturur
        assert!(c[0].abs() < 1e-3 && c[1].abs() < 1e-3 && o.stats.aabb.min[2].abs() < 1e-3);
        assert!((o.stats.aabb.size()[0] - r.stats.aabb.size()[0]).abs() < 1e-3);
        let u = st.undo_redo(false).unwrap();
        assert_eq!((u.objects.len(), u.can_redo), (1, true));
    }
}
