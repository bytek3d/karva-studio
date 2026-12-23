//! İşlem katmanları: her düzenleme bir katman olur, kapatılan ya da silinen katman olmadan model baştan hesaplanır.
//! Adımlar kaydedildikleri andaki modele göredir; yeniden hesapta hedef model adıyla, tıklanan yüz bağlantısıyla (ağ
//! değiştiyse yeriyle) bulunur. Bulunamazsa katman atlanır ve nedeni `error`da kalır: başka bir yere uygulanmaz.

use crate::edit::{EditOp, PartMode};
use crate::objects::{self, Object};
use crate::project::{Loaded, Pool, Ref};
use mesh_core::{cancel, ops::repair};
use serde::{Deserialize, Serialize};
use std::hash::{Hash, Hasher};
use std::sync::Arc;

#[derive(Clone)]
pub struct Layer {
    pub id: u64,
    steps: Vec<Arc<Step>>,
    pub on: bool,
    error: Option<String>,
    /// bu katmandan sonraki tabla; bellek için boşaltılabilir
    pub cache: Option<Vec<Object>>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LayerInfo {
    id: u64,
    /// arayüz araç adına çevirir
    op: String,
    /// işlem tek modele uygulandıysa adı
    target: Option<String>,
    steps: usize,
    on: bool,
    error: Option<String>,
}

pub struct Step {
    work: Work,
    /// hedef modelin kayıt anındaki sırası ve adı
    target: Option<(usize, String)>,
    /// gövde işlemindeki iki modelin adı
    bodies: Option<(String, Option<String>)>,
    faces: Option<Anchor>,
}

enum Work {
    Edit(EditOp),
    /// dosya başına modeller: her dosya öncekilerin sağına konur
    Add(Vec<Vec<Object>>),
}

/// Proje dosyasındaki katman
#[derive(Serialize, Deserialize)]
pub struct SavedLayer {
    id: u64,
    on: bool,
    error: Option<String>,
    steps: Vec<SavedStep>,
}

#[derive(Serialize, Deserialize)]
struct SavedStep {
    /// düzenleme ya da eklenen dosyaların modelleri
    op: Option<EditOp>,
    add: Vec<Vec<Ref>>,
    target: Option<(usize, String)>,
    bodies: Option<(String, Option<String>)>,
    faces: Option<Anchor>,
}

/// Proje dosyasına da yazılan özet: `DefaultHasher` sürümden sürüme değişebilir, FNV-1a değişmez
struct Fnv(u64);

impl Hasher for Fnv {
    fn write(&mut self, b: &[u8]) {
        for &x in b {
            self.0 = (self.0 ^ x as u64).wrapping_mul(0x0100_0000_01b3);
        }
    }
    fn finish(&self) -> u64 {
        self.0
    }
}

/// Yüz numarası taşıyan işlemin kayıt anındaki yüzleri
#[derive(Serialize, Deserialize, Clone)]
struct Anchor {
    total: usize,
    /// yüzlerin köşe numaraları: ağ yapısı aynıysa (yalnız taşınmışsa da) numaralar geçerlidir
    sig: u64,
    /// seçim dışındaki işlemlerde her yüzün ortası ve normali
    at: Vec<([f32; 3], [f32; 3])>,
}

/// Arka arkaya gelince tek katmanda toplanan işlemler
const GROUPED: [&str; 7] = ["paint", "sculpt", "brushSmooth", "clay", "fillRegion", "fillShell", "move"];

/// İşlemin adı (`EditOp`'un arayüzdeki "op" değeri). `Debug` çıktısının ilk sözcüğü; gerisi yazılmaz
fn name(op: &EditOp) -> String {
    use crate::edit::RegionAction as R;
    // fırçayla kullanılan araç listede kendi adıyla görünür
    let own = match op {
        EditOp::Region { action, .. } => match action {
            R::Sharpen { .. } => "sharpen",
            R::Subdivide => "subdivide",
            R::Thicken { .. } => "thicken",
            R::Decimate { .. } => "decimate",
            R::Remesh { .. } => "remesh",
            R::Heal => "heal",
            R::Mend { .. } => "mend",
            _ => "",
        },
        EditOp::Sculpt { brush: mesh_core::ops::sculpt::Brush::Smooth, .. } => "brushSmooth",
        _ => "",
    };
    if !own.is_empty() {
        return own.into();
    }
    use std::fmt::Write;
    struct Head(String);
    impl Write for Head {
        fn write_str(&mut self, s: &str) -> std::fmt::Result {
            let word = s.split(|c: char| !c.is_ascii_alphanumeric()).next().unwrap_or("");
            self.0.push_str(word);
            if word.len() == s.len() { Ok(()) } else { Err(std::fmt::Error) }
        }
    }
    if let EditOp::Boolean { kind, .. } = op {
        return format!("{kind:?}").to_lowercase();
    }
    if let EditOp::AddShape(p) = op {
        return match (p.shape, p.mode) {
            (None, _) if p.drawing => "svgPart",
            (None, _) => "text",
            (_, PartMode::Add) => "partAdd",
            (_, PartMode::Cut) => "partCut",
            _ => "addShape",
        }
        .into();
    }
    let mut h = Head(String::new());
    // ilk sözcükten sonra bilerek kesilir; boşluktan önce sözcük bitmeyen adlar tek parçadır
    let _ = write!(h, "{op:?}");
    let mut s = h.0;
    if let Some(c) = s.get_mut(0..1) {
        c.make_ascii_lowercase();
    }
    s
}

/// Tıklanan yüzler (birleşik ağ numarası)
fn faces_of(op: &EditOp) -> Option<Vec<usize>> {
    match op {
        EditOp::PushPull { face, more, .. } => Some(std::iter::once(*face).chain(more.iter().copied()).collect()),
        EditOp::LayFlatFace { face } | EditOp::RemoveShell { face } | EditOp::KeepShell { face } | EditOp::FillShell { face, .. } => Some(vec![*face]),
        // eski projelerde birleştirmenin yüz kaydı yoktur; onlar önceki gibi numarayla uygulanır
        EditOp::FillRegion { faces, .. } | EditOp::JoinFaces { faces, .. } => Some(faces.clone()),
        _ => None,
    }
}

fn total_faces(objs: &[Object]) -> usize {
    objs.iter().map(|o| o.mesh.faces.len()).sum()
}

fn signature(objs: &[Object], faces: impl Iterator<Item = usize>) -> Result<u64, String> {
    let mut h = Fnv(0xcbf2_9ce4_8422_2325);
    for f in faces {
        let (i, local) = objects::locate(objs, f)?;
        // boyutu platforma göre değişmeyen türler
        (i as u64).hash(&mut h);
        objs[i].mesh.faces[local].iter().for_each(|v| v.hash(&mut h));
    }
    Ok(h.finish())
}

impl Anchor {
    fn new(objs: &[Object], op: &EditOp) -> Result<Option<Self>, String> {
        let total = total_faces(objs);
        if let EditOp::Region { ranges, .. } | EditOp::Texture { ranges, .. } = op {
            if ranges.is_empty() {
                return Ok(None);
            }
            let sig = signature(objs, ranges.iter().flat_map(|r| r[0] as usize..r[0] as usize + r[1] as usize))?;
            return Ok(Some(Self { total, sig, at: Vec::new() }));
        }
        let Some(faces) = faces_of(op) else { return Ok(None) };
        let sig = signature(objs, faces.iter().copied())?;
        let mut at = Vec::with_capacity(faces.len());
        for f in faces {
            let (i, local) = objects::locate(objs, f)?;
            let m = &objs[i].mesh;
            let t = m.tri(local);
            at.push(([0, 1, 2].map(|k| (t[0][k] + t[1][k] + t[2][k]) / 3.0), m.face_normal(local)));
        }
        Ok(Some(Self { total, sig, at }))
    }

    /// İşlemi şimdiki ağın yüz numaralarına uyarlar
    fn adapt(&self, objs: &[Object], op: &EditOp) -> Result<EditOp, String> {
        let same = |now: Option<Self>| now.is_some_and(|n| n.total == self.total && n.sig == self.sig);
        // numara yeni ağda yoksa `new` hata verir: yapı değişmiş demektir
        if total_faces(objs) == self.total && same(Self::new(objs, op).unwrap_or(None)) {
            return Ok(op.clone());
        }
        if self.at.is_empty() {
            return Err("Seçilen yüzeyler önceki bir katmanla değişti".into());
        }
        let mut faces = Vec::with_capacity(self.at.len());
        for &(p, n) in &self.at {
            let mut best: Option<(usize, f32)> = None;
            let mut from = 0;
            for o in objs {
                if let Some((f, d)) = repair::nearest_face(&o.mesh, p, n) {
                    if best.is_none_or(|b| d < b.1) {
                        best = Some((from + f, d));
                    }
                }
                from += o.mesh.faces.len();
            }
            match best {
                // 0,1 mm: aynı yüzey, yalnız üçgenleri farklı
                Some((f, d)) if d < 0.01 => faces.push(f),
                _ => return Err("Tıklanan yüzey artık bu yerde değil".into()),
            }
        }
        let mut op = op.clone();
        match &mut op {
            EditOp::PushPull { face, more, .. } => {
                *face = faces[0];
                *more = faces[1..].to_vec();
            }
            EditOp::LayFlatFace { face } | EditOp::RemoveShell { face } | EditOp::KeepShell { face } | EditOp::FillShell { face, .. } => *face = faces[0],
            EditOp::FillRegion { faces: f, .. } | EditOp::JoinFaces { faces: f, .. } => *f = faces,
            _ => {}
        }
        Ok(op)
    }
}

fn find(objs: &[Object], hint: usize, name: &str) -> Result<usize, String> {
    if objs.get(hint).is_some_and(|o| o.name == name) {
        return Ok(hint);
    }
    objs.iter().position(|o| o.name == name).ok_or_else(|| format!("Model yok: {name}"))
}

impl Step {
    /// `objs`: işlemden önceki tabla
    pub fn edit(objs: &[Object], op: &EditOp, target: Option<usize>) -> Result<Self, String> {
        // tek modelde seçim olmasa da hedef odur; sonradan başka model eklenirse ona bulaşmasın
        let target = target.or((objs.len() == 1).then_some(0));
        let of = |i: usize| objs.get(i).map(|o| o.name.clone());
        Ok(Self {
            target: target.and_then(|i| of(i).map(|n| (i, n))),
            bodies: match op {
                EditOp::Boolean { a, b: Some(b), .. } => of(*a).map(|n| (n, of(*b))),
                _ => None,
            },
            faces: Anchor::new(objs, op)?,
            work: Work::Edit(op.clone()),
        })
    }

    /// Dosyaları tablaya ekler ve adımını döner
    pub fn add(objs: &mut Vec<Object>, new: Vec<Vec<Object>>) -> Self {
        for f in &new {
            objects::add(objs, f.clone());
        }
        Self { work: Work::Add(new), target: None, bodies: None, faces: None }
    }

    fn name(&self) -> String {
        match &self.work {
            Work::Edit(op) => name(op),
            Work::Add(_) => "add".into(),
        }
    }

    /// Yeniden uygular. Dönen: değişen bir şey oldu mu
    fn run(&self, objs: &mut Vec<Object>) -> Result<bool, String> {
        let op = match &self.work {
            Work::Add(new) => {
                for f in new {
                    objects::add(objs, f.clone());
                }
                return Ok(true);
            }
            Work::Edit(op) => op,
        };
        let target = match &self.target {
            Some((i, n)) => Some(find(objs, *i, n)?),
            None => None,
        };
        let mut op = match &self.faces {
            Some(a) => a.adapt(objs, op)?,
            None => op.clone(),
        };
        if let (EditOp::Boolean { a, b, .. }, Some((na, nb))) = (&mut op, &self.bodies) {
            *a = find(objs, *a, na)?;
            if let (Some(b), Some(nb)) = (b, nb) {
                *b = find(objs, *b, nb)?;
            }
        }
        let (r, _) = objects::apply(objs, &op, target)?;
        Ok(!matches!(op, EditOp::Paint { .. }) || r.count != Some(0))
    }
}

impl Layer {
    pub fn save(&self, pool: &mut Pool) -> SavedLayer {
        let steps = self.steps.iter().map(|s| {
            let (op, add) = match &s.work {
                Work::Edit(op) => (Some(op.clone()), Vec::new()),
                Work::Add(files) => (None, files.iter().map(|f| f.iter().map(|o| pool.put(o)).collect()).collect()),
            };
            SavedStep { op, add, target: s.target.clone(), bodies: s.bodies.clone(), faces: s.faces.clone() }
        });
        SavedLayer { id: self.id, on: self.on, error: self.error.clone(), steps: steps.collect() }
    }

    pub fn load(l: SavedLayer, meshes: &Loaded) -> Result<Self, String> {
        let step = |s: SavedStep| -> Result<Arc<Step>, String> {
            let work = match s.op {
                Some(op) => Work::Edit(op),
                None => Work::Add(s.add.iter().map(|f| f.iter().map(|r| meshes.get(r)).collect()).collect::<Result<_, _>>()?),
            };
            Ok(Arc::new(Step { work, target: s.target, bodies: s.bodies, faces: s.faces }))
        };
        let steps = l.steps.into_iter().map(step).collect::<Result<Vec<_>, _>>()?;
        if steps.is_empty() {
            return Err("Proje dosyası bozuk: boş katman".into());
        }
        Ok(Self { id: l.id, steps, on: l.on, error: l.error, cache: None })
    }

    /// İlk adımın uygulandığı modelin `objs` içindeki sırası
    pub fn target(&self, objs: &[Object]) -> Option<usize> {
        let (i, n) = self.steps[0].target.as_ref()?;
        find(objs, *i, n).ok()
    }

    /// Katmanın işlemi değişti; sonucu `rebuild` hesaplar
    pub fn replace(&mut self, step: Step) {
        self.steps = vec![Arc::new(step)];
        (self.on, self.cache, self.error) = (true, None, None);
    }

    pub fn failed(&self) -> Option<String> {
        self.error.clone()
    }
}

/// Yeni adımı listeye ekler; aynı türden ardışık fırça darbeleri tek katmanda toplanır
pub fn push(layers: &mut Vec<Layer>, step: Step, after: &[Object]) {
    let cache = Some(after.to_vec());
    let op = step.name();
    if let Some(l) = layers.last_mut() {
        let last = &l.steps[l.steps.len() - 1];
        if l.on && l.error.is_none() && GROUPED.contains(&op.as_str()) && last.name() == op && last.target == step.target {
            l.steps.push(Arc::new(step));
            l.cache = cache;
            return;
        }
    }
    let id = layers.iter().map(|l| l.id).max().unwrap_or(0) + 1;
    layers.push(Layer { id, steps: vec![Arc::new(step)], on: true, error: None, cache });
}

/// `from`. katmandan sonrasını yeniden hesaplar; öncekilerin saklanan sonucu kullanılır. Dönen: son tabla
pub fn rebuild(base: &[Object], layers: &mut [Layer], from: usize) -> Vec<Object> {
    let start = (0..from.min(layers.len())).rev().find(|&i| layers[i].cache.is_some());
    let mut objs = start.map_or_else(|| base.to_vec(), |i| layers[i].cache.clone().unwrap());
    let first = start.map_or(0, |i| i + 1);
    let steps = layers[first..].iter().filter(|l| l.on).map(|l| l.steps.len()).sum::<usize>().max(1) as f32;
    let (p, mut done) = (cancel::Meter::new(), 0.0);
    for l in &mut layers[first..] {
        l.error = None;
        if l.on {
            let mut work = objs.clone();
            let mut changed = false;
            let r = l.steps.iter().try_for_each(|s| {
                let from = done / steps;
                done += 1.0;
                p.span(from, done / steps, || s.run(&mut work)).map(|c| changed |= c)
            });
            match r {
                Ok(()) if changed => objs = work,
                Ok(()) => l.error = Some("Bu yerde artık yüzey yok".into()),
                Err(e) => l.error = Some(e),
            }
        }
        l.cache = Some(objs.clone());
    }
    objs
}

/// Geri al geçmişine giden kopya: ara sonuçlar ayrıca saklanmaz
pub fn strip(layers: &[Layer]) -> Vec<Layer> {
    layers.iter().map(|l| Layer { cache: None, ..l.clone() }).collect()
}

/// Baştan itibaren aynı kalan katmanların ara sonuçlarını `old`dan alır, sonuncuya `now`ı koyar
pub fn restore(layers: &mut [Layer], old: &[Layer], now: &[Object]) {
    for (l, o) in layers.iter_mut().zip(old) {
        if l.id != o.id || l.on != o.on || l.steps.len() != o.steps.len() || l.steps.iter().zip(&o.steps).any(|(a, b)| !Arc::ptr_eq(a, b)) {
            break;
        }
        l.cache = o.cache.clone();
    }
    if let Some(l) = layers.last_mut() {
        l.cache = Some(now.to_vec());
    }
}

pub fn info(layers: &[Layer]) -> Vec<LayerInfo> {
    layers
        .iter()
        .map(|l| {
            let s = &l.steps[0];
            LayerInfo { id: l.id, op: s.name(), target: s.target.as_ref().map(|t| t.1.clone()), steps: l.steps.len(), on: l.on, error: l.error.clone() }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use mesh_core::Mesh;

    fn cube(name: &str, x: f32) -> Object {
        let v = |i: usize| [x + 10.0 * (i & 1) as f32, 10.0 * (i >> 1 & 1) as f32, 10.0 * (i >> 2) as f32];
        let q = [[0, 2, 3, 1], [4, 5, 7, 6], [0, 1, 5, 4], [2, 6, 7, 3], [0, 4, 6, 2], [1, 3, 7, 5]];
        let faces = q.iter().flat_map(|q: &[u32; 4]| [[q[0], q[1], q[2]], [q[0], q[2], q[3]]]).collect();
        Object::new(name.into(), Mesh::new((0..8).map(v).collect(), faces))
    }

    fn op(s: &str) -> EditOp {
        serde_json::from_str(s).unwrap()
    }

    fn edit(objs: &mut Vec<Object>, layers: &mut Vec<Layer>, s: &str, target: Option<usize>) {
        let o = op(s);
        let step = Step::edit(objs, &o, target).unwrap();
        objects::apply(objs, &o, target).unwrap();
        push(layers, step, objs);
    }

    #[test]
    fn names() {
        assert_eq!(name(&op(r#"{"op":"dropToPlate"}"#)), "dropToPlate");
        assert_eq!(name(&op(r#"{"op":"removeSmallShells","percent":5}"#)), "removeSmallShells");
        assert_eq!(name(&op(r#"{"op":"boolean","kind":"union","a":0,"b":1}"#)), "union");
    }

    #[test]
    fn toggle_and_order() {
        let base = vec![cube("k", 0.0)];
        let (mut o, mut l) = (base.clone(), Vec::new());
        edit(&mut o, &mut l, r#"{"op":"scale","x":2,"y":2,"z":2}"#, None);
        edit(&mut o, &mut l, r#"{"op":"move","x":5,"y":0,"z":0}"#, None);
        edit(&mut o, &mut l, r#"{"op":"move","x":5,"y":0,"z":0}"#, None);
        assert_eq!((l.len(), l[1].steps.len()), (2, 2), "ardışık taşıma tek katman");
        l[0].on = false;
        let r = rebuild(&base, &mut l, 0);
        assert!((r[0].stats.volume - 1000.0).abs() < 1.0);
        assert!((r[0].stats.aabb.min[0] - 10.0).abs() < 1e-3);
        l[0].on = true;
        let r = rebuild(&base, &mut l, 0);
        assert!((r[0].stats.volume - 8000.0).abs() < 1.0);
    }

    #[test]
    fn faces_follow_or_fail() {
        let base = vec![cube("k", 0.0)];
        let (mut o, mut l) = (base.clone(), Vec::new());
        edit(&mut o, &mut l, r#"{"op":"subdivide"}"#, None);
        // üst yüzden bir üçgen boyanır; seçimle de ayrıca
        let top = (0..o[0].mesh.faces.len()).find(|&f| o[0].mesh.face_normal(f)[2] > 0.9).unwrap();
        edit(&mut o, &mut l, &format!(r#"{{"op":"fillRegion","faces":[{top}],"angle":30,"color":[1,2,3,255]}}"#), None);
        edit(&mut o, &mut l, r#"{"op":"region","ranges":[[0,2]],"action":{"kind":"paint","color":[9,9,9,255]}}"#, None);
        l[0].on = false;
        let r = rebuild(&base, &mut l, 0);
        let c = r[0].mesh.face_colors.as_ref().unwrap();
        let painted: Vec<usize> = (0..12).filter(|&f| c[f][0] == 1).collect();
        assert!(painted.len() == 2 && painted.iter().all(|&f| r[0].mesh.face_normal(f)[2] > 0.9), "{painted:?}");
        assert!(l[1].error.is_none() && l[2].error.is_some(), "seçim başka yüzlere uygulanmaz");
    }

    #[test]
    fn join_follows_its_faces() {
        let base = vec![cube("a", 0.0), cube("b", 20.0)];
        let (mut o, mut l) = (base.clone(), Vec::new());
        edit(&mut o, &mut l, r#"{"op":"subdivide"}"#, None);
        let na = o[0].mesh.faces.len();
        let find = |i: usize, x: f32| (0..o[i].mesh.faces.len()).find(|&f| o[i].mesh.face_normal(f)[0] * x > 0.9).unwrap();
        let (fa, fb) = (find(0, 1.0), na + find(1, -1.0));
        edit(&mut o, &mut l, &format!(r#"{{"op":"joinFaces","faces":[{fa},{fb}],"angle":30,"fill":true}}"#), None);
        assert!((o[0].stats.volume - 3000.0).abs() < 1.0);
        l[0].on = false;
        let r = rebuild(&base, &mut l, 0);
        assert!(l[1].error.is_none() && r.len() == 1 && (r[0].stats.volume - 3000.0).abs() < 1.0, "{:?}", l[1].error);
    }

    #[test]
    fn missing_model_is_reported() {
        let base = vec![cube("k", 0.0)];
        let (mut o, mut l) = (base.clone(), Vec::new());
        let step = Step::add(&mut o, vec![vec![cube("b", 0.0)]]);
        push(&mut l, step, &o);
        edit(&mut o, &mut l, r#"{"op":"scale","x":2,"y":2,"z":2}"#, Some(1));
        l[0].on = false;
        let r = rebuild(&base, &mut l, 0);
        assert!(r.len() == 1 && l[1].error.is_some() && (r[0].stats.volume - 1000.0).abs() < 1.0);
    }
}
