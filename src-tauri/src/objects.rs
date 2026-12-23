//! Tabladaki modeller. İşlem seçili modele, seçim yoksa hepsine uygulanır; yüz numaraları birleşik ağa göredir.

use crate::edit::{self, EditOp, OpReport, PartMode, RegionAction};
use mesh_core::ops::{append, arrange, boolean, dims::Place, join, cut::Keep, heal, orient, repair, support};
use mesh_core::stats::{self, MeshStats};
use mesh_core::Mesh;
use serde::Serialize;
use std::sync::{Arc, Mutex, Weak};

/// Değişmeyen modeller geri al geçmişiyle paylaşılır
#[derive(Clone)]
pub struct Object {
    pub name: String,
    pub mesh: Arc<Mesh>,
    pub stats: Arc<MeshStats>,
}

#[derive(Serialize)]
pub struct ObjectInfo {
    pub name: String,
    pub stats: Arc<MeshStats>,
}

/// Modeller arası boşluk (mm)
const GAP: f32 = 5.0;

impl Object {
    pub fn new(name: String, mesh: Mesh) -> Self {
        let stats = Arc::new(stats::compute(&mesh));
        Self { name, mesh: Arc::new(mesh), stats }
    }

    fn set(&mut self, mesh: Mesh) {
        *self = Self::new(std::mem::take(&mut self.name), mesh);
    }

    /// İşlemden sonraki ağ. Yalnız rengi ya da duruşu değiştiren işlemde ölçüler baştan hesaplanmaz.
    fn update(&mut self, mesh: Mesh, op: &EditOp) {
        let paint = matches!(
            op,
            EditOp::FillColor { .. } | EditOp::ClearColor | EditOp::Paint { .. } | EditOp::FillRegion { .. } | EditOp::FillShell { .. } | EditOp::Region { action: RegionAction::Paint { .. }, .. }
        );
        // açık modelin hacmi yaklaşıktır ve yere bağlıdır: yeniden hesaplanır
        let rigid = self.stats.watertight
            && matches!(
                op,
                EditOp::Move { .. } | EditOp::Rotate { .. } | EditOp::Mirror { .. } | EditOp::DropToPlate | EditOp::Center | EditOp::Place | EditOp::LayFlatFace { .. } | EditOp::LayDir { .. } | EditOp::AutoOrient { .. }
            );
        if !(paint || rigid) || mesh.faces.len() != self.mesh.faces.len() || mesh.vertices.len() != self.mesh.vertices.len() {
            return self.set(mesh);
        }
        let mut s = (*self.stats).clone();
        s.has_colors = mesh.has_colors();
        if rigid {
            s.aabb = mesh.aabb();
        }
        (self.mesh, self.stats) = (Arc::new(mesh), Arc::new(s));
    }

    fn shifted(&self, t: [f32; 3]) -> Self {
        let mut m = (*self.mesh).clone();
        m.translate(t);
        let mut s = (*self.stats).clone();
        s.aabb = m.aabb();
        Self { name: self.name.clone(), mesh: Arc::new(m), stats: Arc::new(s) }
    }
}

/// Tabladakileri birlikte ortalar ve z = 0'a oturtur; aralarındaki düzen değişmez
pub fn seat(objs: &mut [Object]) {
    let Some(b) = total(objs).map(|s| s.aabb) else { return };
    let c = b.center();
    let t = [-c[0], -c[1], -b.min[2]];
    if t.iter().all(|x| x.is_finite()) && t.iter().any(|x| x.abs() > 1e-4) {
        objs.iter_mut().for_each(|o| *o = o.shifted(t));
    }
}

pub fn info(objs: &[Object]) -> Vec<ObjectInfo> {
    objs.iter().map(|o| ObjectInfo { name: o.name.clone(), stats: o.stats.clone() }).collect()
}

pub fn total(objs: &[Object]) -> Option<MeshStats> {
    stats::combine(objs.iter().map(|o| &*o.stats))
}

/// Bütün modeller tek ağda, sırayla
pub fn merged(objs: &[Object]) -> Arc<Mesh> {
    if let [o] = objs {
        return o.mesh.clone();
    }
    let mut m = Mesh::default();
    for o in objs {
        append(&mut m, &o.mesh);
    }
    Arc::new(m)
}

/// Yeni modelleri var olanların sağına, aynı tabana koyar; kendi aralarındaki yerleşim korunur
pub fn add(objs: &mut Vec<Object>, new: Vec<Object>) {
    if let (Some(a), Some(b)) = (total(objs), total(&new)) {
        let (a, b) = (a.aabb, b.aabb);
        let t = [a.max[0] + GAP - b.min[0], a.center()[1] - b.center()[1], a.min[2] - b.min[2]];
        objs.extend(new.iter().map(|o| o.shifted(t)));
    } else {
        objs.extend(new);
    }
}

pub fn locate(objs: &[Object], mut face: usize) -> Result<(usize, usize), String> {
    for (i, o) in objs.iter().enumerate() {
        if face < o.mesh.faces.len() {
            return Ok((i, face));
        }
        face -= o.mesh.faces.len();
    }
    Err("Geçersiz yüz".into())
}

/// Seçilen yerleri modellerine ayırır; sıra korunur
fn by_object<S>(all: impl Iterator<Item = S>, of: impl Fn(&S) -> usize) -> std::collections::BTreeMap<usize, Vec<S>> {
    let mut by = std::collections::BTreeMap::<usize, Vec<S>>::new();
    for s in all {
        by.entry(of(&s)).or_default().push(s);
    }
    by
}

/// Noktaya yüzeyi en yakın model
pub fn nearest(objs: &[Object], p: [f32; 3]) -> usize {
    let d = |o: &Object| {
        let b = &o.stats.aabb;
        (0..3).map(|k| (b.min[k] - p[k]).max(p[k] - b.max[k]).max(0.0).powi(2)).sum::<f32>()
    };
    let mut best = (f32::MAX, 0);
    for (i, o) in objs.iter().enumerate() {
        // kutusu bile daha uzak olan taranmaz
        if d(o) < best.0 {
            let x = repair::surface_dist2(&o.mesh, p);
            if x < best.0 {
                best = (x, i);
            }
        }
    }
    best.1
}

fn numbered(name: &str, k: usize) -> String {
    format!("{name} {k}")
}

/// Kopyanın adı: "kutu" ya da "kutu 3" → kullanılmayan ilk "kutu N"
fn copy_name(objs: &[Object], name: &str) -> String {
    let base = match name.rsplit_once(' ') {
        Some((b, n)) if !b.is_empty() && n.parse::<u32>().is_ok() => b,
        _ => name,
    };
    (2..).map(|k| numbered(base, k)).find(|n| objs.iter().all(|o| o.name != *n)).unwrap()
}

/// Son önizlenen modellerin hazır ızgaraları: ayar değiştikçe baştan hesaplanmasın
static READY: Mutex<Vec<(Weak<Mesh>, Arc<support::Prepared>)>> = Mutex::new(Vec::new());

type Plan = Vec<(orient::Goal, orient::Pose)>;
/// Son hesaplanan duruşlar: karta basınca ya da uygulayınca aynı modelde baştan aranmasın
static PLANS: Mutex<Vec<(Weak<Mesh>, Arc<Plan>)>> = Mutex::new(Vec::new());

pub fn poses(m: &Arc<Mesh>) -> Arc<Plan> {
    let me = Arc::downgrade(m);
    let keep = || {
        let mut l = PLANS.lock().unwrap_or_else(|e| e.into_inner());
        l.retain(|x| x.0.strong_count() > 0);
        l
    };
    if let Some(x) = keep().iter().find(|x| x.0.ptr_eq(&me)) {
        return x.1.clone();
    }
    // hesap sürerken kilit tutulmaz: durdurulan iş sıradakini bekletmesin
    let p = Arc::new(orient::plan(m));
    keep().push((me, p.clone()));
    p
}

pub fn forget_supports() {
    READY.lock().unwrap_or_else(|e| e.into_inner()).clear();
}

fn prepared(m: &Arc<Mesh>) -> Arc<support::Prepared> {
    let mut l = READY.lock().unwrap_or_else(|e| e.into_inner());
    l.retain(|x| x.0.strong_count() > 0);
    let me = Arc::downgrade(m);
    if let Some(x) = l.iter().find(|x| x.0.ptr_eq(&me)) {
        return x.1.clone();
    }
    let p = Arc::new(support::Prepared::new(m));
    l.push((me, p.clone()));
    p
}

/// Ayrı duran desteğin adı bunlarla biter (arayüzün iki dili); "hepsi" denince ona destek örülmez
const LABELS: [&str; 2] = [" - Destek", " - Support"];

/// Destekler, model model
pub fn supports(objs: &[Object], o: &support::Support, target: Option<usize>, join: bool) -> Result<Vec<(usize, support::Built)>, String> {
    let on: Vec<usize> = (0..objs.len()).filter(|&i| target.map_or(!LABELS.iter().any(|l| objs[i].name.ends_with(l)), |t| t == i) && !objs[i].mesh.is_cloud()).collect();
    // elle seçilen noktalar en yakın modelin
    let own = |l: &[[f32; 3]], i: usize| -> Vec<[f32; 3]> { l.iter().copied().filter(|&p| on.len() < 2 || nearest(objs, p) == i).collect() };
    let mut out = Vec::new();
    let p = mesh_core::cancel::Meter::new();
    for (k, &i) in on.iter().enumerate() {
        let (from, to) = (k as f32 / on.len() as f32, (k + 1) as f32 / on.len() as f32);
        let mine = support::Support { add: own(&o.add, i), skip: own(&o.skip, i), ..o.clone() };
        if mine.auto || !mine.add.is_empty() || !mine.paint.is_empty() {
            let mid = from + (to - from) * 0.6;
            let ready = p.span(from, mid, || prepared(&objs[i].mesh));
            out.push((i, p.span(mid, to, || support::build(&ready, &mine, join))?));
        }
    }
    Ok(out)
}

/// Dönen: rapor ve işlemden sonra seçili olacak model
pub fn apply(objs: &mut Vec<Object>, op: &EditOp, target: Option<usize>) -> Result<(OpReport, Option<usize>), String> {
    let n = objs.len();
    if target.is_some_and(|t| t >= n) {
        return Err("Geçersiz model".into());
    }
    let pick = target.or((n == 1).then_some(0));
    let need = || pick.ok_or("Önce bir model seçin");
    let one = |objs: &mut Vec<Object>, i: usize, op: &EditOp| -> Result<OpReport, String> {
        let mut m = (*objs[i].mesh).clone();
        let r = if let EditOp::AutoOrient { goal: Some(g) } = op {
            orient::turn(&mut m, &poses(&objs[i].mesh), *g);
            OpReport::default()
        } else {
            edit::apply(&mut m, op)?
        };
        objs[i].update(m, op);
        Ok(r)
    };
    // nokta bulutunda yüz yok: yalnız duruşu değişir ya da katıya çevrilir
    let cloudy = |i: usize| objs[i].mesh.is_cloud();
    let any = (0..n).any(cloudy);
    if any && !matches!(
        op,
        EditOp::Reconstruct(_) | EditOp::Duplicate { .. } | EditOp::RemoveObject | EditOp::Arrange | EditOp::Move { .. } | EditOp::Rotate { .. } | EditOp::Scale { .. } | EditOp::Mirror { .. } | EditOp::DropToPlate | EditOp::Center | EditOp::Place
    ) {
        let new = matches!(op, EditOp::AddShape(p) if p.mode == PartMode::New);
        let whole = matches!(op, EditOp::MergeObjects | EditOp::Boolean { .. } | EditOp::JoinFaces { .. });
        if !new && (whole || pick.is_none_or(cloudy)) {
            return Err("Nokta bulutunda yüzey yok. Önce Taramadan katı aracıyla gövdeye çevirin.".into());
        }
    }
    let mut select = target;
    let report = match op {
        EditOp::Duplicate { count } => {
            let i = need()?;
            if !(1..=100).contains(count) {
                return Err("En çok 100 kopya".into());
            }
            for _ in 0..*count {
                let copy = Object { name: copy_name(objs, &objs[i].name), ..objs[i].clone() };
                add(objs, vec![copy]);
            }
            select = Some(objs.len() - 1);
            OpReport::default()
        }
        EditOp::RemoveObject => {
            let i = need()?;
            if n < 2 {
                return Err("Tabladaki tek model silinemez".into());
            }
            objs.remove(i);
            select = None;
            OpReport::default()
        }
        EditOp::SplitObject => {
            let i = need()?;
            let parts = repair::split_solids(&objs[i].mesh);
            if parts.len() < 2 {
                return Err("Model tek parça".into());
            }
            if parts.len() > 500 {
                return Err("Çok fazla parça var (500 üstü). Önce küçük parçaları silin.".into());
            }
            replace(objs, i, parts);
            select = None;
            OpReport { count: Some(objs.len() + 1 - n), ..Default::default() }
        }
        EditOp::SplitPlate(o) => {
            let i = need()?;
            let (parts, report) = mesh_core::ops::plate::split(&objs[i].mesh, o)?;
            replace(objs, i, parts);
            select = None;
            apply(objs, &EditOp::Arrange, None)?;
            OpReport { plate: Some(report), ..Default::default() }
        }
        EditOp::MergeObjects => {
            if n < 2 {
                return Err("Birleştirilecek ikinci model yok".into());
            }
            let m = merged(objs);
            let name = objs[0].name.clone();
            *objs = vec![Object::new(name, Arc::unwrap_or_clone(m))];
            select = None;
            OpReport::default()
        }
        EditOp::Boolean { kind, a, b: Some(b), keep } => {
            let (a, b) = (*a, *b);
            if a >= n || b >= n || a == b {
                return Err("İki ayrı model seçin".into());
            }
            let (m, rebuilt) = boolean::boolean_any(&objs[a].mesh, &objs[b].mesh, *kind)?;
            let before = objs[a].mesh.faces.len();
            let after = m.faces.len();
            objs[a].set(m);
            if *keep {
                select = Some(a);
            } else {
                objs.remove(b);
                select = (n > 2).then_some(a - (b < a) as usize);
            }
            OpReport { faces: Some((before, after)), rebuilt, ..Default::default() }
        }
        EditOp::Boolean { b: None, .. } => {
            let (m, joined, rebuilt) = boolean::fuse_any(&merged(objs))?;
            if joined == 0 {
                return Err("Birbirine değen gövde yok".into());
            }
            let name = objs[0].name.clone();
            *objs = vec![Object::new(name, m)];
            select = None;
            OpReport { count: Some(joined), rebuilt, ..Default::default() }
        }
        EditOp::JoinFaces { faces, angle, fill, spin, rounds } => {
            let at = faces.iter().map(|&f| locate(objs, f)).collect::<Result<Vec<_>, _>>()?;
            let a = at.first().ok_or("Önce iki parçada birer yüzey seçin")?.0;
            let other = at.iter().map(|x| x.0).find(|&i| i != a);
            if at.iter().any(|x| x.0 != a && Some(x.0) != other) {
                return Err("Yalnız iki parçada yüzey seçin".into());
            }
            let mut m = (*objs[a].mesh).clone();
            let mut first: Vec<usize> = at.iter().filter(|x| x.0 == a).map(|x| x.1).collect();
            let (second, moving): (Vec<usize>, Vec<bool>) = if let Some(b) = other {
                let (nv, nf) = (m.vertices.len(), m.faces.len());
                append(&mut m, &objs[b].mesh);
                (at.iter().filter(|x| x.0 == b).map(|x| x.1 + nf).collect(), (0..m.vertices.len()).map(|v| v >= nv).collect())
            } else {
                // tek modelin kopuk iki gövdesi ya da aynı gövdenin iki yüzeyi
                let label = stats::shell_labels(&m);
                let of = |f: usize| label[m.faces[f][0] as usize];
                let home = of(first[0]);
                let far = first.iter().map(|&f| of(f)).find(|&l| l != home);
                match far {
                    Some(l) => {
                        let b = first.iter().copied().filter(|&f| of(f) == l).collect();
                        first.retain(|&f| of(f) == home);
                        (b, label.iter().map(|&x| x == l).collect())
                    }
                    None if *fill && first.len() == 2 => (vec![first.pop().unwrap()], vec![false; label.len()]),
                    None => return Err("İkinci parçada da bir yüzey seçin".into()),
                }
            };
            let (r, rebuilt) = match rounds[..] {
                [] => {
                    let (fa, fb) = (join::side(&m, &first, *angle), join::side(&m, &second, *angle));
                    if fa.iter().any(|f| fb.binary_search(f).is_ok()) {
                        return Err("İki seçim aynı yüzey".into());
                    }
                    join::join(&m, &fa, &fb, &moving, *fill, *spin)?
                }
                // `first` ve `second` tıklama sırasını korur: birer yüz varsa sıra `rounds` ile aynıdır
                [ca, cb] if first.len() == 1 && second.len() == 1 => join::join_round(&m, [first[0], second[0]], [ca, cb], &moving, *fill, *spin)?,
                _ => return Err("İki parçada birer yuvarlak alan seçin".into()),
            };
            let before = m.faces.len();
            let after = r.faces.len();
            objs[a].set(r);
            select = Some(a);
            if let Some(b) = other {
                objs.remove(b);
                select = (n > 2).then_some(a - (b < a) as usize);
            }
            OpReport { faces: Some((before, after)), rebuilt, ..Default::default() }
        }
        EditOp::Arrange => {
            let sizes: Vec<[f32; 2]> = objs.iter().map(|o| o.stats.aabb.size()).map(|s| [s[0], s[1]]).collect();
            for (o, p) in objs.iter_mut().zip(arrange::arrange(&sizes, GAP)) {
                let (c, z) = (o.stats.aabb.center(), o.stats.aabb.min[2]);
                *o = o.shifted([p[0] - c[0], p[1] - c[1], -z]);
            }
            OpReport::default()
        }
        EditOp::PushPull { face, distance, more } if !more.is_empty() => {
            let all = std::iter::once(*face).chain(more.iter().copied()).map(|f| locate(objs, f)).collect::<Result<Vec<_>, _>>()?;
            for (i, l) in by_object(all.into_iter(), |x| x.0) {
                one(objs, i, &EditOp::PushPull { face: l[0].1, distance: *distance, more: l[1..].iter().map(|x| x.1).collect() })?;
            }
            OpReport::default()
        }
        // yüze göre: tıklanan model
        EditOp::LayFlatFace { face } | EditOp::PushPull { face, .. } | EditOp::RemoveShell { face } | EditOp::KeepShell { face } | EditOp::FillShell { face, .. } => {
            let (i, local) = locate(objs, *face)?;
            if n > 1 && matches!(op, EditOp::RemoveShell { .. }) && objs[i].stats.shells < 2 {
                objs.remove(i);
                return Ok((OpReport::default(), None));
            }
            let mut op = op.clone();
            if let EditOp::LayFlatFace { face } | EditOp::PushPull { face, .. } | EditOp::RemoveShell { face } | EditOp::KeepShell { face } | EditOp::FillShell { face, .. } = &mut op {
                *face = local;
            }
            one(objs, i, &op)?
        }
        // noktaya göre: altındaki model
        EditOp::SetDistance { a, b, .. } => {
            let i = nearest(objs, a.point);
            if nearest(objs, b.point) != i {
                return Err("İki yer de aynı modelde olmalı".into());
            }
            one(objs, i, op)?
        }
        // birden çok yerde: her yer altındaki modelde
        EditOp::Drill { point, normal, fill, more, .. } if !more.is_empty() => {
            let all = std::iter::once(edit::Spot { point: *point, normal: *normal, fill: *fill }).chain(more.iter().copied());
            let mut sum = OpReport::default();
            for (i, l) in by_object(all, |s| nearest(objs, s.point)) {
                let mut op = op.clone();
                if let EditOp::Drill { point, normal, fill, more, .. } = &mut op {
                    (*point, *normal, *fill, *more) = (l[0].point, l[0].normal, l[0].fill, l[1..].to_vec());
                }
                sum.rebuilt = sum.rebuilt.or(one(objs, i, &op)?.rebuilt);
            }
            sum
        }
        EditOp::ResizeRound { point, normal, more, .. } | EditOp::ScrewThread { point, normal, more, .. } if !more.is_empty() => {
            let all = std::iter::once(Place { point: *point, normal: *normal }).chain(more.iter().copied());
            let mut sum = OpReport::default();
            for (i, l) in by_object(all, |s| nearest(objs, s.point)) {
                let mut op = op.clone();
                if let EditOp::ResizeRound { point, normal, more, .. } | EditOp::ScrewThread { point, normal, more, .. } = &mut op {
                    (*point, *normal, *more) = (l[0].point, l[0].normal, l[1..].to_vec());
                }
                sum.rebuilt = sum.rebuilt.or(one(objs, i, &op)?.rebuilt);
            }
            sum
        }
        EditOp::CloseHole { point, flat, more } if !more.is_empty() => {
            for (i, l) in by_object(std::iter::once(*point).chain(more.iter().copied()), |p| nearest(objs, *p)) {
                one(objs, i, &EditOp::CloseHole { point: l[0], flat: *flat, more: l[1..].to_vec() })?;
            }
            OpReport::default()
        }
        EditOp::Drill { point, .. } | EditOp::ResizeRound { point, .. } | EditOp::ScrewThread { point, .. } | EditOp::CloseHole { point, .. } | EditOp::LayDir { point, .. } => {
            let i = nearest(objs, *point);
            one(objs, i, op)?
        }
        EditOp::Clay(g) => {
            let i = nearest(objs, g.at);
            one(objs, i, op)?
        }
        EditOp::Sculpt { points, .. } if !points.is_empty() => {
            let i = nearest(objs, points[0]);
            one(objs, i, op)?
        }
        EditOp::AddShape(all) => {
            let mut rebuilt = None;
            let mut first = all.clone();
            let more = std::mem::take(&mut first.more);
            let rest: Vec<_> = more.iter().map(|s| edit::Part { place: Some(s.place), wrap: s.wrap, ..first.clone() }).collect();
            // tek parçada ilerlemeyi işlemin kendisi bildirir
            let bar = (!rest.is_empty()).then(mesh_core::cancel::Meter::new);
            for (k, part) in std::iter::once(&first).chain(&rest).enumerate() {
                if let Some(b) = &bar {
                    b.at(k as f32 / (rest.len() + 1) as f32);
                }
                let under = part.place.filter(|_| part.wrap).map(|p| nearest(objs, p.point));
                let mut m = part.mesh(under.map(|i| &*objs[i].mesh))?;
                if part.mode == PartMode::New {
                    // yazıda üst üste binen harfler tek gövde olsun
                    if part.shape.is_none() {
                        if let Ok((f, 1.., _)) = boolean::fuse_any(&m) {
                            m = f;
                        }
                    }
                    let name = &part.name;
                    let new = Object::new(if objs.iter().any(|o| o.name == *name) { copy_name(objs, name) } else { name.clone() }, m);
                    match part.place {
                        Some(_) => objs.push(new),
                        None => add(objs, vec![new]),
                    }
                    select = Some(objs.len() - 1);
                } else {
                    let i = nearest(objs, part.place.ok_or("Önce modelde bir yere tıklayın")?.point);
                    let kind = if part.mode == PartMode::Add { boolean::Kind::Union } else { boolean::Kind::Subtract };
                    let (m, h) = boolean::boolean_any(&objs[i].mesh, &m, kind)?;
                    rebuilt = rebuilt.or(h);
                    if m.faces.is_empty() {
                        return Err("İşlem sonunda model boş kaldı".into());
                    }
                    objs[i].set(m);
                }
            }
            OpReport { rebuilt, ..Default::default() }
        }
        EditOp::Support { options } => {
            let made = supports(objs, options, target, true);
            forget_supports();
            let mut count = 0;
            for (i, b) in made? {
                if b.mesh.faces.is_empty() {
                    continue;
                }
                count += b.points.len();
                if let Some(name) = &options.separate {
                    let name = format!("{} - {name}", objs[i].name);
                    let name = if objs.iter().any(|o| o.name == name) { copy_name(objs, &name) } else { name };
                    objs.push(Object::new(name, b.mesh));
                    continue;
                }
                let mut m = (*objs[i].mesh).clone();
                append(&mut m, &b.mesh);
                objs[i].set(m);
            }
            if count == 0 {
                return Err("Destek konacak yer bulunamadı".into());
            }
            OpReport { count: Some(count), ..Default::default() }
        }
        EditOp::Region { ranges, .. } if ranges.is_empty() => return Err("Önce bir alan seçin".into()),
        EditOp::Region { ranges, .. } | EditOp::Texture { ranges, .. } if !ranges.is_empty() => {
            // seçim birden çok modele yayılabilir
            let mut per: Vec<(usize, Vec<[u32; 2]>)> = Vec::new();
            let mut at = 0u32;
            let total: usize = objs.iter().map(|o| o.mesh.faces.len()).sum();
            edit::expand(ranges, total)?;
            for (i, o) in objs.iter().enumerate() {
                let end = at + o.mesh.faces.len() as u32;
                let part: Vec<[u32; 2]> =
                    ranges.iter().map(|r| (r[0].max(at), (r[0] + r[1]).min(end))).filter(|(a, b)| a < b).map(|(a, b)| [a - at, b - a]).collect();
                if !part.is_empty() {
                    per.push((i, part));
                }
                at = end;
            }
            if per.is_empty() {
                return Err("Önce bir alan seçin".into());
            }
            let mut sum = OpReport::default();
            // sondan başa: eklenen modeller sırayı kaydırmasın
            for (i, ranges) in per.into_iter().rev() {
                if let EditOp::Region { action: RegionAction::Separate { close }, .. } = op {
                    let mut m = (*objs[i].mesh).clone();
                    let sel = edit::expand(&ranges, m.faces.len())?;
                    let part = heal::separate(&mut m, &sel, *close)?;
                    let name = copy_name(objs, &objs[i].name);
                    objs[i].set(m);
                    objs.push(Object::new(name, part));
                    select = Some(objs.len() - 1);
                } else {
                    let mut op = op.clone();
                    if let EditOp::Region { ranges: r, .. } | EditOp::Texture { ranges: r, .. } = &mut op {
                        *r = ranges;
                    }
                    sum.add(one(objs, i, &op)?);
                }
            }
            sum
        }
        EditOp::FillRegion { faces, angle, color } => {
            // alanlar farklı modellerde olabilir
            let mut per = vec![Vec::new(); n];
            for &f in faces {
                let (i, local) = locate(objs, f)?;
                per[i].push(local);
            }
            let mut sum = OpReport::default();
            for (i, faces) in per.into_iter().enumerate().filter(|x| !x.1.is_empty()) {
                sum.add(one(objs, i, &EditOp::FillRegion { faces, angle: *angle, color: *color })?);
            }
            sum
        }
        EditOp::Paint { points, limit: Some(_), .. } if !points.is_empty() => {
            let i = nearest(objs, points[0]);
            one(objs, i, op)?
        }
        EditOp::Paint { points, radius, .. } => {
            let mut count = 0;
            for i in 0..n {
                let b = &objs[i].stats.aabb;
                if points.iter().any(|p| (0..3).all(|k| p[k] > b.min[k] - radius && p[k] < b.max[k] + radius)) {
                    let mut m = (*objs[i].mesh).clone();
                    let c = edit::apply(&mut m, op)?.count.unwrap_or(0);
                    if c > 0 {
                        objs[i].update(m, op);
                        count += c;
                    }
                }
            }
            OpReport { count: Some(count), ..Default::default() }
        }
        EditOp::Cut { keep, .. } => {
            let i = need()?;
            let whole = objs[i].stats.shells == 1;
            let r = one(objs, i, op)?;
            // tek parça model ikiye ayrıldıysa parçalar ayrı ayrı taşınabilsin
            if *keep == Keep::Both && whole && (2..=500).contains(&objs[i].stats.shells) {
                let parts = repair::split_solids(&objs[i].mesh);
                replace(objs, i, parts);
                select = None;
            }
            if n > 1 && *keep == Keep::Both {
                // yan yana konan parçalar komşu modele binmesin
                apply(objs, &EditOp::Arrange, None)?;
            }
            r
        }
        EditOp::Reconstruct(_) if pick.is_none() => {
            let mut sum = OpReport::default();
            for i in 0..n {
                if objs[i].mesh.is_cloud() {
                    sum.add(one(objs, i, op)?);
                }
            }
            sum
        }
        // bütün tabla birlikte hareket eder
        EditOp::Move { .. } | EditOp::Rotate { .. } | EditOp::Scale { .. } | EditOp::Mirror { .. } | EditOp::Center | EditOp::Place if pick.is_none() => {
            let mut m = Arc::unwrap_or_clone(merged(objs));
            let r = edit::apply(&mut m, op)?;
            // dönüşüm köşe ve yüz sırasını değiştirmez
            let (mut v0, mut f0) = (0, 0);
            for o in objs.iter_mut() {
                let (nv, nf) = (o.mesh.vertices.len(), o.mesh.faces.len());
                let mut part = (*o.mesh).clone();
                part.vertices.copy_from_slice(&m.vertices[v0..v0 + nv]);
                for (a, b) in part.faces.iter_mut().zip(&m.faces[f0..f0 + nf]) {
                    *a = b.map(|i| i - v0 as u32);
                }
                if let (Some(a), Some(b)) = (part.normals.as_mut(), &m.normals) {
                    a.copy_from_slice(&b[v0..v0 + nv]);
                }
                (v0, f0) = (v0 + nv, f0 + nf);
                o.update(part, op);
            }
            r
        }
        _ => {
            let list = pick.map_or(0..n, |i| i..i + 1);
            let before = total(&objs[list.clone()]).map_or(0.0, |s| s.volume);
            let mut sum = OpReport::default();
            // her model yüz sayısı kadar pay alır
            let p = mesh_core::cancel::Meter::new();
            let all = objs[list.clone()].iter().map(|o| o.mesh.faces.len()).sum::<usize>().max(1) as f32;
            let mut done = 0;
            for i in list.clone() {
                let from = done as f32 / all;
                done += objs[i].mesh.faces.len();
                let r = p.span(from, done as f32 / all, || one(objs, i, op)).map_err(|e| if list.len() > 1 { format!("{}: {e}", objs[i].name) } else { e })?;
                sum.add(r);
            }
            if matches!(op, EditOp::Hollow { .. }) {
                // azalan malzeme (%)
                let after = total(&objs[list]).map_or(0.0, |s| s.volume);
                sum.count = Some(((1.0 - after / before.max(1e-9)) * 100.0).round() as usize);
            }
            sum
        }
    };
    Ok((report, select))
}

fn replace(objs: &mut Vec<Object>, i: usize, parts: Vec<Mesh>) {
    let name = objs[i].name.clone();
    objs.splice(i..=i, parts.into_iter().enumerate().map(|(k, m)| Object::new(numbered(&name, k + 1), m)));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sphere(mode: PartMode, at: Option<[f32; 3]>) -> edit::Part {
        edit::Part {
            shape: Some(mesh_core::ops::shapes::Shape::Sphere),
            glyphs: vec![],
            size: [10., 0., 0.],
            sides: 32,
            name: "Küre".into(),
            mode,
            color: None,
            wrap: false,
            drawing: false,
            more: vec![],
            place: at.map(|p| edit::PartPlace { point: p, rot: [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]], base: p, turn: None }),
        }
    }

    /// Eski proje kayıtları açılır; destek yalnız seçili ya da noktaya yakın modele eklenir
    #[test]
    fn supports_go_to_the_right_model() {
        let old = |s: &str| serde_json::from_str::<EditOp>(s).unwrap();
        assert!(matches!(old(r#"{"op":"autoOrient"}"#), EditOp::AutoOrient { goal: None }));
        assert!(matches!(old(r#"{"op":"drill","point":[0,0,0],"normal":[0,0,1],"diameter":5,"depth":0,"sides":0}"#), EditOp::Drill { thread: None, .. }));
        let table = |x: f32| {
            let mut t = mesh_core::ops::shapes::make(mesh_core::ops::shapes::Shape::Box, [30., 30., 4.], 4).unwrap();
            t.translate([x, 0., 20.]);
            let mut leg = mesh_core::ops::shapes::make(mesh_core::ops::shapes::Shape::Box, [8., 8., 21.], 4).unwrap();
            leg.translate([x, 0., 0.]);
            Object::new(format!("masa {x}"), boolean::boolean(&t, &leg, boolean::Kind::Union).unwrap())
        };
        let run = |target: Option<usize>, extra: &str| {
            let mut o = vec![table(0.), table(60.)];
            let before = o[0].stats.volume;
            let op = old(&format!(r#"{{"op":"support","options":{{"kind":"tree","angle":40,"spacing":5,"tip":0.8,"width":2,"gap":0.2{extra}}}}}"#));
            // kaydedilip açılınca aynı
            let op = old(&serde_json::to_string(&op).unwrap());
            let r = apply(&mut o, &op, target).unwrap().0;
            assert!(o.iter().all(|x| x.stats.watertight));
            (r.count.unwrap(), o.iter().map(|x| x.stats.volume > before + 1.).collect::<Vec<_>>())
        };
        let (all, both) = run(None, "");
        assert_eq!(both, [true, true]);
        let (one, right) = run(Some(1), "");
        assert_eq!((right, one * 2), (vec![false, true], all));
        assert_eq!(run(None, r#","auto":false,"add":[[70,0,20]]"#), (1, vec![false, true]));
        // ayrı model: asıl model değişmez, destek adıyla yanına gelir
        let mut o = vec![table(0.), table(60.)];
        let was = o[1].stats.volume;
        let op = old(r#"{"op":"support","options":{"kind":"tree","angle":40,"spacing":5,"tip":0.8,"width":2,"gap":0.2,"separate":"Destek"}}"#);
        assert_eq!(apply(&mut o, &op, Some(1)).unwrap().0.count, Some(one));
        assert_eq!((o.len(), o[1].stats.volume, o[2].name.as_str()), (3, was, "masa 60 - Destek"));
        assert!(o[2].stats.watertight && o[2].stats.aabb.min[0] > 40.);
    }

    #[test]
    fn parts_join_and_carve_the_clicked_model() {
        let mut o = Vec::new();
        for x in [0.0, 50.0] {
            let mut m = mesh_core::ops::shapes::make(mesh_core::ops::shapes::Shape::Box, [20.; 3], 4).unwrap();
            m.translate([x, 0., 0.]);
            o.push(Object::new(format!("kutu {x}"), m));
        }
        let mut part = sphere(PartMode::Cut, Some([50., 0., 20.]));
        part.place.as_mut().unwrap().base[2] = 15.;
        apply(&mut o, &EditOp::AddShape(part.clone()), None).unwrap();
        assert_eq!(o.len(), 2);
        assert!(o[0].stats.volume > 7999. && o[1].stats.volume < 7800. && o[1].stats.watertight);
        part.mode = PartMode::Add;
        part.place.as_mut().unwrap().point[0] = 0.;
        part.place.as_mut().unwrap().base[0] = 0.;
        part.color = Some([255, 0, 0, 255]);
        apply(&mut o, &EditOp::AddShape(part.clone()), None).unwrap();
        assert!(o[0].stats.volume > 8200. && o[0].stats.has_colors && o[0].stats.watertight);
        // yüzeye oturan levha kürede eğrilir, hacmi aynı kalır
        let ball = mesh_core::ops::shapes::make(mesh_core::ops::shapes::Shape::Sphere, [40., 0., 0.], 128).unwrap();
        let mut b = vec![Object::new("top".into(), ball)];
        let full = b[0].stats.volume;
        let plate = edit::Part { shape: Some(mesh_core::ops::shapes::Shape::Box), size: [20., 8., 2.], wrap: true, place: Some(edit::PartPlace { point: [0., 0., 40.], base: [0., 0., 39.], ..part.place.unwrap() }), ..part.clone() };
        apply(&mut b, &EditOp::AddShape(plate), None).unwrap();
        assert!(b[0].stats.watertight && (b[0].stats.volume - full - 160.).abs() < 20., "{}", b[0].stats.volume - full);
        // aynı parça iki yere birden: ikisi de eklenir
        let mut b = vec![cube(40.0, 0.0)];
        let mut two = part.clone();
        let spot = |x: f32| edit::PartPlace { point: [x, 20., 40.], base: [x, 20., 40.], rot: [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]], turn: None };
        (two.mode, two.wrap, two.place, two.more) = (PartMode::Add, false, Some(spot(10.0)), vec![edit::PartSpot { place: spot(30.0), wrap: false }]);
        let bare = b[0].stats.volume;
        apply(&mut b, &EditOp::AddShape(edit::Part { more: vec![], ..two.clone() }), None).unwrap();
        let one = b[0].stats.volume - bare;
        let mut b = vec![cube(40.0, 0.0)];
        apply(&mut b, &EditOp::AddShape(two.clone()), None).unwrap();
        assert!(one > 0.0 && (b[0].stats.volume - bare - 2.0 * one).abs() < one * 0.02);
        two.mode = PartMode::New;
        apply(&mut b, &EditOp::AddShape(two), None).unwrap();
        assert_eq!(b.len(), 3);
        part.place = None;
        assert!(apply(&mut o, &EditOp::AddShape(part), None).is_err());
    }

    #[test]
    fn region_spans_objects_and_shapes() {
        let mut o = vec![cube(10.0, 0.0), cube(10.0, 20.0)];
        // iki kutunun birer yüzü: aralıklar iki modele de uzanır
        let op = EditOp::Region { ranges: vec![[10, 4]], action: RegionAction::Paint { color: [1, 2, 3, 255] } };
        apply(&mut o, &op, None).unwrap();
        assert!(o.iter().all(|o| o.mesh.face_colors.as_ref().unwrap().iter().filter(|c| c[0] == 1).count() == 2));
        assert!(apply(&mut o, &EditOp::Region { ranges: vec![[20, 9]], action: RegionAction::Heal }, None).is_err());
        let sep = EditOp::Region { ranges: vec![[0, 2]], action: RegionAction::Separate { close: true } };
        assert_eq!(apply(&mut o, &sep, None).unwrap().1, Some(2));
        let shape = |at| EditOp::AddShape(sphere(PartMode::New, at));
        apply(&mut o, &shape(Some([0., 0., 10.])), None).unwrap();
        assert!((o[3].stats.aabb.min[2] - 10.0).abs() < 1e-4);
        let (_, sel) = apply(&mut o, &shape(None), None).unwrap();
        assert!(sel == Some(4) && o[4].name == "Küre 2" && o[4].stats.watertight);
    }

    fn cube(size: f32, x: f32) -> Object {
        let v = |i: usize| [x + size * (i & 1) as f32, size * (i >> 1 & 1) as f32, size * (i >> 2) as f32];
        let q = [[0, 2, 3, 1], [4, 5, 7, 6], [0, 1, 5, 4], [2, 6, 7, 3], [0, 4, 6, 2], [1, 3, 7, 5]];
        let faces = q.iter().flat_map(|q: &[u32; 4]| [[q[0], q[1], q[2]], [q[0], q[2], q[3]]]).collect();
        Object::new("k".into(), Mesh::new((0..8).map(v).collect(), faces))
    }

    #[test]
    fn round_join_spans_objects() {
        let join = |fill: bool| op(&format!(r#"{{"op":"joinFaces","faces":[10,20],"angle":30,"fill":{fill},"rounds":[{{"at":[10,5,5],"dir":[1,0,0],"radius":2}},{{"at":[20,5,5],"dir":[-1,0,0],"radius":2}}]}}"#));
        let mut o = vec![cube(10.0, 0.0), cube(10.0, 20.0)];
        apply(&mut o, &join(true), None).unwrap();
        assert!(o.len() == 1 && o[0].stats.watertight && vols(&o)[0] > 2120 && vols(&o)[0] < 2130, "{:?}", vols(&o));
        let mut o = vec![cube(10.0, 0.0), cube(10.0, 20.0)];
        apply(&mut o, &join(false), None).unwrap();
        assert!(o.len() == 1 && o[0].stats.watertight && (o[0].stats.aabb.size()[0] - 19.98).abs() < 0.01);
    }

    fn op(s: &str) -> EditOp {
        serde_json::from_str(s).unwrap()
    }

    fn vols(o: &[Object]) -> Vec<i64> {
        o.iter().map(|x| x.stats.volume.round() as i64).collect()
    }

    #[test]
    fn target_and_all() {
        let mut o = vec![cube(10., 0.), cube(20., 50.)];
        assert_eq!(vols(&o), [1000, 8000]);
        // yalnız seçili model
        apply(&mut o, &op(r#"{"op":"scale","x":2,"y":2,"z":2}"#), Some(0)).unwrap();
        assert_eq!(vols(&o), [8000, 8000]);
        apply(&mut o, &op(r#"{"op":"move","x":0,"y":0,"z":7}"#), Some(1)).unwrap();
        assert_eq!((o[0].stats.aabb.min[2], o[1].stats.aabb.min[2]), (0.0, 7.0));
        // seçim yok: aradaki uzaklık da ölçeklenir, yüzler dışa bakar
        let gap = o[1].stats.aabb.min[0] - o[0].stats.aabb.max[0];
        apply(&mut o, &op(r#"{"op":"scale","x":0.5,"y":0.5,"z":0.5}"#), None).unwrap();
        assert!((o[1].stats.aabb.min[0] - o[0].stats.aabb.max[0] - gap / 2.0).abs() < 1e-3);
        apply(&mut o, &op(r#"{"op":"mirror","axis":0}"#), None).unwrap();
        assert!(o.iter().all(|x| x.stats.watertight && x.stats.flipped_edges == 0 && stats::signed_volume(x.mesh.tri(0)).is_finite()));
        // birleşik yüz numarası ikinci modele gider
        apply(&mut o, &op(r#"{"op":"fillShell","face":13,"color":[255,0,0,255]}"#), None).unwrap();
        assert!(!o[0].mesh.has_colors() && o[1].mesh.has_colors());
        assert!(merged(&o).has_colors());
        // iki modelde birer alan: 2 + 2 üçgen
        let (r, _) = apply(&mut o, &op(r#"{"op":"fillRegion","faces":[0,14],"angle":30,"color":[0,0,255,255]}"#), Some(0)).unwrap();
        assert_eq!(r.count, Some(4));
        assert!(o[0].mesh.has_colors());
        apply(&mut o, &op(r#"{"op":"removeShell","face":13}"#), None).unwrap();
        assert_eq!(o.len(), 1);
        assert!(apply(&mut o, &op(r#"{"op":"removeObject"}"#), Some(0)).is_err());
    }

    #[test]
    fn boolean_objects() {
        let set = || vec![cube(10., 0.), cube(10., 5.), cube(10., 50.)];
        let mut o = set();
        let (_, sel) = apply(&mut o, &op(r#"{"op":"boolean","kind":"subtract","a":1,"b":0}"#), None).unwrap();
        assert_eq!((vols(&o), sel), (vec![500, 1000], Some(0)));
        let mut o = set();
        apply(&mut o, &op(r#"{"op":"boolean","kind":"intersect","a":0,"b":1,"keep":true}"#), None).unwrap();
        assert_eq!(vols(&o), vec![500, 1000, 1000]);
        // değmeyen modeller değişmez
        assert!(apply(&mut o, &op(r#"{"op":"boolean","kind":"subtract","a":0,"b":2}"#), None).is_err());
        assert!(apply(&mut o, &op(r#"{"op":"boolean","kind":"union","a":0,"b":0}"#), None).is_err());
        let mut o = set();
        apply(&mut o, &op(r#"{"op":"boolean","kind":"union","a":0,"b":null}"#), None).unwrap();
        assert_eq!((vols(&o), o[0].stats.shells, o[0].stats.watertight), (vec![2500], 2, true));
    }

    #[test]
    fn copy_arrange_cut_split_merge() {
        let mut o = vec![cube(20., 0.)];
        let (_, sel) = apply(&mut o, &op(r#"{"op":"duplicate","count":4}"#), None).unwrap();
        assert_eq!((o.len(), sel, o[4].name.as_str()), (5, Some(4), "k 5"));
        assert_eq!(copy_name(&o, "k 3"), "k 6");
        apply(&mut o, &op(r#"{"op":"arrange"}"#), None).unwrap();
        let apart = |o: &[Object]| {
            for i in 0..o.len() {
                for j in 0..i {
                    let (a, b) = (o[i].stats.aabb, o[j].stats.aabb);
                    assert!((0..2).any(|k| a.min[k] > b.max[k] + 4.9 || b.min[k] > a.max[k] + 4.9), "{i} {j}");
                }
            }
        };
        apart(&o);
        let cut = r#"{"op":"cut","normal":[0,0,1],"offset":8,"keep":"both"}"#;
        assert!(apply(&mut o, &op(cut), None).is_err());
        apply(&mut o, &op(cut), Some(1)).unwrap();
        assert_eq!(o.len(), 6);
        apart(&o);
        assert_eq!(vols(&o).iter().sum::<i64>(), 40000);
        // delik yalnız altındaki modeli değiştirir
        let c = o[3].stats.aabb;
        let d = format!(r#"{{"op":"drill","point":[{},{},{}],"normal":[0,0,1],"diameter":4,"depth":0,"sides":0}}"#, c.center()[0], c.center()[1], c.max[2]);
        let before = vols(&o);
        apply(&mut o, &op(&d), Some(0)).unwrap();
        let after = vols(&o);
        assert!((0..6).all(|i| (before[i] == after[i]) == (i != 3)));
        // tek işlemde iki modele üç delik; biri olmazsa hiçbiri açılmaz
        let (a, c) = (o[1].stats.aabb, o[3].stats.aabb);
        let at = |b: mesh_core::mesh::Aabb, dx: f32| format!(r#""point":[{},{},{}],"normal":[0,0,1]"#, b.center()[0] + dx, b.center()[1], b.max[2]);
        let many = |last: String| format!(r#"{{"op":"drill",{},"diameter":2,"depth":0,"sides":0,"more":[{{{}}},{{{last}}}]}}"#, at(c, 5.0), at(a, 3.0));
        let before = vols(&o);
        let mut w = o.clone();
        apply(&mut w, &op(&many(at(c, -5.0))), None).unwrap();
        let lost: Vec<i64> = before.iter().zip(vols(&w)).map(|(a, b)| a - b).collect();
        assert!(lost[1] > 0 && lost[3] > lost[1] && lost.iter().filter(|&&x| x != 0).count() == 2, "{lost:?}");
        assert!(w.iter().all(|o| o.stats.open_edges == 0));
        let e = apply(&mut o.clone(), &op(&many(r#""point":[0,0,900],"normal":[0,0,1]"#.into())), None).unwrap_err();
        assert!(e.starts_with("Seçilen yer (0.0, 0.0, 900.0): "), "{e}");
        // iki modelin üst yüzü birlikte çekilir
        let mut w = o.clone();
        let top = |i: usize| o[..i].iter().map(|o| o.mesh.faces.len()).sum::<usize>() + (0..o[i].mesh.faces.len()).find(|&f| o[i].mesh.face_normal(f)[2] > 0.9).unwrap();
        apply(&mut w, &op(&format!(r#"{{"op":"pushPull","face":{},"distance":1,"more":[{}]}}"#, top(1), top(0))), None).unwrap();
        let grown: Vec<bool> = before.iter().zip(vols(&w)).map(|(a, b)| b > *a).collect();
        assert_eq!(grown, [true, true, false, false, false, false]);
        apply(&mut o, &op(r#"{"op":"mergeObjects"}"#), None).unwrap();
        assert_eq!((o.len(), o[0].stats.shells), (1, 6));
        apply(&mut o, &op(r#"{"op":"splitObject"}"#), None).unwrap();
        assert_eq!(o.len(), 6);
    }

    /// El yazısı tipleri gerçek modelde: GLYPHS=glyphs.json MODEL=x.stl cargo test --release -p karva-studio --lib text_fonts -- --ignored --nocapture
    #[test]
    #[ignore]
    fn text_fonts() {
        let base = mesh_core::io::load(std::path::Path::new(&std::env::var("MODEL").unwrap())).unwrap();
        let fonts: std::collections::BTreeMap<String, Vec<mesh_core::ops::text::Glyph>> = serde_json::from_str(&std::fs::read_to_string(std::env::var("GLYPHS").unwrap()).unwrap()).unwrap();
        let (b, near) = (base.aabb(), mesh_core::topo::Surface::new(&base));
        let mut bad = 0;
        for (font, glyphs) in &fonts {
            for (x, wrap) in [(0.0, true), (0.3, true), (0.0, false)] {
                let c = b.center();
                let point = near.closest([c[0] + b.size()[0] * x, b.min[1] - 5.0, c[2]]);
                for mode in [PartMode::Add, PartMode::Cut, PartMode::New] {
                    let rot = [[1.0, 0.0, 0.0], [0.0, 0.0, -1.0], [0.0, 1.0, 0.0]];
                    let place = edit::PartPlace { point, rot, base: [point[0], point[1] + 1.0, point[2]], turn: None };
                    let part = edit::Part { shape: None, drawing: false, glyphs: glyphs.clone(), size: [0.0, 0.0, 2.0], sides: 0, name: "yazı".into(), mode, color: None, place: Some(place), wrap, more: vec![] };
                    let mut objs = vec![Object::new("m".into(), base.clone())];
                    let t = std::time::Instant::now();
                    let mut r = apply(&mut objs, &EditOp::AddShape(part), None).map(|_| ());
                    if r.is_ok() && objs.len() == 2 {
                        r = apply(&mut objs, &op(r#"{"op":"boolean","kind":"union","a":0,"b":1}"#), None).map(|_| ());
                    }
                    let s = &objs[0].stats;
                    let grown = s.volume - mesh_core::stats::compute(&base).volume;
                    if r.is_err() || !s.watertight || grown.abs() < 1.0 {
                        bad += 1;
                        println!("BOZUK {font} x={x} sar={wrap} {mode:?}: {r:?} kapalı {} hacim {grown:.1} {} ms", s.watertight, t.elapsed().as_millis());
                    } else {
                        println!("tamam {font} x={x} sar={wrap} {mode:?}: hacim {grown:.1} kabuk {} {} ms", s.shells, t.elapsed().as_millis());
                    }
                }
            }
        }
        println!("bozuk {bad}");
    }
}
