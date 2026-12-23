//! Düzenleme işlemleri: arayüzden gelen istek -> mesh-core ops. Geri al/yinele belgede tutulur.

use mesh_core::ops::{boolean, centre, clay, color, connect, cut, decimate, deform, dims, ends, heal, hollow, imprint, join, mend, orient, pattern, plate, remesh, repair, round, scan, sculpt, shapes, smooth, support, text, thicken, thread, transform, wrap};
use mesh_core::Mesh;
use serde::{Deserialize, Serialize};

/// Birden çok yerde yapılan işlemde hangi yerin olmadığını söyler
fn spot_error(e: String, [x, y, z]: [f32; 3], only: bool) -> String {
    if only {
        return e;
    }
    format!("Seçilen yer ({x:.1}, {y:.1}, {z:.1}): {e}")
}

/// Aynı işlemdeki deliklerden birinin yeri
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
pub struct Spot {
    pub point: [f32; 3],
    pub normal: [f32; 3],
    #[serde(default)]
    pub fill: bool,
}

#[derive(Serialize, Deserialize, Debug, Clone)]
#[serde(tag = "op", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum EditOp {
    Move { x: f32, y: f32, z: f32 },
    Rotate { x: f32, y: f32, z: f32 },
    Scale { x: f32, y: f32, z: f32 },
    Mirror { axis: usize },
    DropToPlate,
    Center,
    Place,
    LayFlatFace { face: usize },
    /// `dir` yönünü tablaya çevirir; `point` modelin üstünde (hangi model olduğu)
    LayDir { dir: [f32; 3], point: [f32; 3] },
    /// `goal` yoksa (eski projeler) en geniş taban
    AutoOrient { #[serde(default)] goal: Option<orient::Goal> },
    /// Baskı desteği modelin ağına eklenir ya da (`separate`) ayrı model olur
    Support { options: support::Support },
    Repair { #[serde(default)] options: repair::RepairOptions },
    FixNormals,
    FlipAll,
    /// `rim`: açık yüzeyin dış kenarı da kapanır (alanı olmayan eski projelerde öyleydi)
    FillHoles { #[serde(default = "all")] rim: bool, /** > 0: yalnız uçlar bu kalınlıkla kapanır */ #[serde(default)] wall: f32 },
    RemoveSmallShells { percent: f32 },
    /// `keep`: bu açıdan (derece) keskin kenarlar yerinde kalır
    Smooth { iterations: u32, strength: f32, #[serde(default)] keep: Option<f32> },
    Sharpen { amount: f32 },
    Decimate { ratio: f32 },
    Subdivide,
    /// düzlem: normal · p = offset
    Cut { normal: [f32; 3], offset: f32, keep: cut::Keep, #[serde(default)] connectors: Option<connect::Connectors> },
    /// `point`: yüzeydeki nokta, `normal`: yüzey normali; `depth` 0 = boydan boya, negatif = yalnız ilk duvar, `sides` 0 = daire
    Drill { point: [f32; 3], normal: [f32; 3], diameter: f32, depth: f32, sides: usize, /** verilirse `diameter` vidanın M ölçüsüdür */ #[serde(default)] thread: Option<thread::Thread>, /** `point` var olan yuvarlak deliğin merkezidir, delmeden önce doldurulur */ #[serde(default)] fill: bool, /** aynı ölçüde öteki delikler */ #[serde(default, skip_serializing_if = "Vec::is_empty")] more: Vec<Spot> },
    /// Yuvarlak yerin (delik, mil) çapını değiştirir; `point`, `normal`: yüzeyindeki bir nokta
    ResizeRound { point: [f32; 3], normal: [f32; 3], diameter: f32, /** aynı çapa getirilecek öteki yerler */ #[serde(default, skip_serializing_if = "Vec::is_empty")] more: Vec<dims::Place> },
    /// Milin dışına ya da deliğin içine vida dişi; `point`, `normal`: yanında ya da düz ucunda bir nokta. `length` 0: baştan sona,
    /// değilse o noktaya yakın uçtan. `diameter` vidanın M ölçüsüdür
    ScrewThread { point: [f32; 3], normal: [f32; 3], diameter: f32, #[serde(default)] length: f32, thread: thread::Thread, #[serde(default, skip_serializing_if = "Vec::is_empty")] more: Vec<dims::Place> },
    /// Yüzeydeki iki yerin arasını `distance` mm yapar; yalnız `moving` olan yer kayar (bkz. mesh-core ops/dims.rs)
    SetDistance { a: dims::Place, b: dims::Place, distance: f32, moving: dims::Moving },
    Hollow { wall: f32 },
    // tabladaki modeller (bkz. objects.rs)
    Duplicate { count: usize },
    RemoveObject,
    SplitObject,
    MergeObjects,
    Arrange,
    /// tablaya sığan parçalara ayırır
    SplitPlate(plate::Plate),
    /// `b` yoksa bütün gövdeler kaynaşır; `keep`: ikinci model tablada kalsın
    Boolean { kind: boolean::Kind, a: usize, b: Option<usize>, #[serde(default)] keep: bool },
    /// İnce duvarları en az `min` mm yapar
    Thicken { min: f32, #[serde(default)] soft: bool },
    /// İki parçayı seçilen yüzeylerinden birleştirir: ilk yüzün parçası yerinde kalır. `faces`, `angle`: FillRegion gibi.
    /// `rounds` doluysa yüzeyin tamamı yerine, `faces` sırasıyla bu yuvarlak alanlar birleşir
    JoinFaces { faces: Vec<usize>, angle: f32, #[serde(default)] fill: bool, #[serde(default)] spin: f32, #[serde(default)] rounds: Vec<join::Round> },
    PushPull { face: usize, distance: f32, /** aynı kadar itilecek öteki yüzeyler */ #[serde(default, skip_serializing_if = "Vec::is_empty")] more: Vec<usize> },
    Sculpt { points: Vec<[f32; 3]>, radius: f32, strength: f32, brush: sculpt::Brush },
    /// hamur gibi çekme, bükme, burma, şişirme
    Clay(clay::Grip),
    RemoveShell { face: usize },
    KeepShell { face: usize },
    FillColor { color: [u8; 4] },
    ClearColor,
    /// `limit`: verilirse fırça ilk noktanın alanından (kenar açısı, derece) taşmaz
    Paint { points: Vec<[f32; 3]>, radius: f32, color: [u8; 4], #[serde(default)] limit: Option<f32> },
    /// Kenarlarla sınırlı alanlar: `faces` her alandan bir yüz, `angle` sınır sayılan kenar açısı
    FillRegion { faces: Vec<usize>, angle: f32, color: [u8; 4] },
    FillShell { face: usize, color: [u8; 4] },
    /// Seçili yüzlerle işlem. `ranges`: [ilk yüz, adet] çiftleri (büyük seçimde kısa kalsın diye)
    Region { ranges: Vec<[u32; 2]>, action: RegionAction },
    /// Bozuk görünen küçük yerleri bulup onarır
    HealAll { angle: f32 },
    /// `point`e en yakın deliği kapatır
    CloseHole { point: [f32; 3], flat: bool, #[serde(default, skip_serializing_if = "Vec::is_empty")] more: Vec<[f32; 3]> },
    /// Bütün modeli `edge` mm kenarlı eşit üçgenlerle yeniden örer
    Remesh { edge: f32 },
    /// Tek kapalı gövde olarak baştan örer, istenirse kalınlaştırır
    Solidify { detail: f32, offset: f32 },
    /// nokta bulutundan katı gövde
    Reconstruct(scan::Options),
    /// Hazır şekil ya da yazı: ayrı model olur, modele eklenir ya da modelden oyulur
    AddShape(Part),
    /// Yüzey deseni; `ranges` boşsa bütün modele
    Texture { #[serde(default)] ranges: Vec<[u32; 2]>, pattern: pattern::Pattern },
    /// Bir eksen boyunca burma, bükme, daraltma
    Deform { kind: deform::Kind, amount: f32, #[serde(default)] dir: f32, #[serde(default = "up")] axis: usize },
}

fn all() -> bool {
    true
}

fn up() -> usize {
    2
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub enum PartMode {
    #[default]
    New,
    /// pozitif parça
    Add,
    /// negatif parça
    Cut,
}

#[derive(Serialize, Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Part {
    /// yoksa yazı (`glyphs`)
    pub shape: Option<shapes::Shape>,
    #[serde(default)]
    pub glyphs: Vec<text::Glyph>,
    /// yazıda yalnız yükseklik kullanılır
    pub size: [f32; 3],
    pub sides: usize,
    pub name: String,
    #[serde(default)]
    pub mode: PartMode,
    #[serde(default)]
    pub color: Option<[u8; 4]>,
    #[serde(default)]
    pub place: Option<PartPlace>,
    /// parça düz kalmaz, altındaki yüzeyin biçimini alır (`place` gerekir)
    #[serde(default)]
    pub wrap: bool,
    /// `glyphs` yazı değil, SVG çizimidir (katman adı için)
    #[serde(default)]
    pub drawing: bool,
    /// aynı parçanın konacağı öteki yerler
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub more: Vec<PartSpot>,
}

/// Aynı parçanın bir başka yeri
#[derive(Serialize, Deserialize, Debug, Clone, Copy)]
pub struct PartSpot {
    pub place: PartPlace,
    #[serde(default)]
    pub wrap: bool,
}

/// Parçanın yeri (arayüzdeki önizlemeyle aynı dönüşüm)
#[derive(Serialize, Deserialize, Debug, Clone, Copy)]
#[serde(rename_all = "camelCase")]
pub struct PartPlace {
    /// tıklanan nokta: parça bu noktaya en yakın modele uygulanır
    pub point: [f32; 3],
    /// dönme (satırlar) ve kaydırma
    pub rot: transform::Mat3,
    pub base: [f32; 3],
    /// yüzeye oturan parçada sarmadan önceki eğim
    #[serde(default)]
    pub turn: Option<transform::Mat3>,
}

impl Part {
    /// Yerine konmamış gövde: tabanı z = 0'da
    pub fn local(&self) -> Result<Mesh, String> {
        match self.shape {
            Some(s) => shapes::make(s, self.size, self.sides),
            None => text::extrude(&self.glyphs, self.size[2]),
        }
    }

    /// Yerindeki gövde; `base`: `wrap` ise üstüne oturduğu model
    pub fn mesh(&self, base: Option<&Mesh>) -> Result<Mesh, String> {
        let mut m = self.local()?;
        if let Some(p) = &self.place {
            if p.rot.iter().flatten().chain(&p.base).chain(&p.point).any(|x| !x.is_finite()) {
                return Err("Geçersiz yer".into());
            }
            match base.filter(|_| self.wrap) {
                Some(b) => {
                    if let Some(t) = p.turn {
                        m.transform(t, [0.0; 3]);
                    }
                    // tıklanan noktadan kaydırma, parçanın kendi eksenlerinde
                    let d = [0, 1, 2].map(|k| p.base[k] - p.point[k]);
                    m.translate([0, 1, 2].map(|c| (0..3).map(|r| p.rot[r][c] * d[r]).sum()));
                    wrap::wrap(&mut m, b, p.point, p.rot)?;
                }
                None => m.transform(p.rot, p.base),
            }
        }
        if let Some(c) = self.color {
            m.face_colors = Some(vec![c; m.faces.len()]);
        }
        Ok(m)
    }
}

#[derive(Serialize, Deserialize, Debug, Clone)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum RegionAction {
    Heal,
    Relax { strength: f32 },
    Delete,
    Extrude { distance: f32, straight: bool },
    Flatten,
    Remesh { edge: f32 },
    /// yüzlerin `ratio` kadarı kalır
    Decimate { ratio: f32 },
    Paint { color: [u8; 4] },
    Sharpen { amount: f32 },
    Subdivide,
    Thicken { min: f32, #[serde(default)] soft: bool },
    /// ayrı model yapar; `close` ise açılan yerler kapanır
    Separate { close: bool },
    /// kırık yeri tamamlar
    Mend { way: mend::Way },
}

/// [ilk, adet] çiftleri → yüz numaraları
pub fn expand(ranges: &[[u32; 2]], faces: usize) -> Result<Vec<u32>, String> {
    if ranges.iter().any(|r| r[0] as usize + r[1] as usize > faces) || ranges.iter().map(|r| r[1] as usize).sum::<usize>() > faces {
        return Err("Geçersiz yüz".into());
    }
    Ok(ranges.iter().flat_map(|r| r[0]..r[0] + r[1]).collect())
}

/// İşlem sonucunda kullanıcıya gösterilecek sayılar (arayüz çevirir)
#[derive(Serialize, Default, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct OpReport {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub repair: Option<repair::RepairReport>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub count: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub faces: Option<(usize, usize)>,
    /// desen sığmadığı için kabalaşan ayrıntı (mm)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<f32>,
    /// çözülemeyen yüzey baştan örüldü: ızgara adımı (mm)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rebuilt: Option<f32>,
    /// ince duvarların yüzeydeki oranı (0..1): önce, sonra
    #[serde(skip_serializing_if = "Option::is_none")]
    pub thin: Option<(f32, f32)>,
    /// kırık yerin nasıl tamamlandığı
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mended: Option<mend::Used>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub plate: Option<plate::Report>,
}

impl OpReport {
    /// Birden çok modele uygulanan işlemin toplamı
    pub fn add(&mut self, o: OpReport) {
        self.mended = o.mended.or(self.mended);
        self.plate = o.plate.or(self.plate.take());
        if let Some(d) = o.detail {
            self.detail = Some(self.detail.map_or(d, |x| x.max(d)));
        }
        if let Some(b) = o.repair {
            let a = self.repair.get_or_insert_with(Default::default);
            a.welded += b.welded;
            a.removed_faces += b.removed_faces;
            a.flipped += b.flipped;
            a.holes += b.holes;
            a.shells += b.shells;
            a.removed_shells += b.removed_shells;
            a.left_open += b.left_open;
            a.closed_ends += b.closed_ends;
            a.untangled += b.untangled;
        }
        if let Some(b) = o.rebuilt {
            self.rebuilt = Some(self.rebuilt.map_or(b, |x| x.max(b)));
        }
        if let Some(b) = o.thin {
            let a = self.thin.get_or_insert((0.0, 0.0));
            *a = (a.0.max(b.0), a.1.max(b.1));
        }
        if let Some(c) = o.count {
            *self.count.get_or_insert(0) += c;
        }
        if let Some((a, b)) = o.faces {
            let f = self.faces.get_or_insert((0, 0));
            *f = (f.0 + a, f.1 + b);
        }
    }
}

/// En çok üçgen (alt bölümleme sınırı)
const MAX_FACES: usize = 24_000_000;

pub fn apply(m: &mut Mesh, op: &EditOp) -> Result<OpReport, String> {
    let mut r = OpReport::default();
    let before = m.faces.len();
    match op {
        EditOp::Move { x, y, z } => transform::translate(m, [*x, *y, *z]),
        EditOp::Rotate { x, y, z } => transform::rotate_deg(m, [*x, *y, *z]),
        EditOp::Scale { x, y, z } => transform::scale(m, [*x, *y, *z])?,
        EditOp::Mirror { axis } => transform::mirror(m, *axis),
        EditOp::DropToPlate => transform::drop_to_plate(m),
        EditOp::Center => transform::center_on_plate(m),
        EditOp::Place => transform::place(m),
        EditOp::LayFlatFace { face } => transform::lay_flat_face(m, *face)?,
        EditOp::LayDir { dir, .. } => transform::lay_flat_dir(m, *dir),
        EditOp::AutoOrient { goal: None } => {
            transform::auto_orient(m);
        }
        EditOp::AutoOrient { goal: Some(g) } => orient::orient(m, *g),
        EditOp::Repair { options } => r.repair = Some(repair::repair_with(m, options)),
        EditOp::FixNormals => r.count = Some(repair::fix_orientation(m)),
        EditOp::FlipAll => repair::flip_all(m),
        EditOp::FillHoles { wall, .. } if *wall > 0.0 => {
            let n = repair::fill_inner_holes(m, f32::INFINITY).0;
            r.count = Some(n + ends::close_ends(m, *wall)?);
        }
        EditOp::FillHoles { rim: true, .. } => r.count = Some(repair::fill_holes(m, 100_000)),
        EditOp::FillHoles { rim: false, .. } => r.count = Some(repair::fill_inner_holes(m, f32::INFINITY).0),
        EditOp::RemoveSmallShells { percent } => r.count = Some(repair::remove_small_shells(m, *percent)),
        EditOp::Smooth { iterations, strength, keep } => smooth::smooth_keep(m, *iterations, *strength, *keep),
        EditOp::Sharpen { amount } => smooth::sharpen(m, *amount),
        EditOp::Decimate { ratio } => {
            let target = ((before as f32) * ratio.clamp(0.01, 1.0)).round() as usize;
            decimate::decimate(m, target.max(4));
        }
        EditOp::Subdivide => smooth::subdivide(m, MAX_FACES)?,
        EditOp::Cut { normal, offset, keep, connectors } => {
            *m = match connectors {
                Some(k) if !k.points.is_empty() => connect::cut_with(m, *normal, *offset, *keep, k)?,
                _ => cut::cut_plane(m, *normal, *offset, *keep)?,
            }
        }
        EditOp::Drill { point, normal, diameter, depth, sides, thread, fill, more } => {
            let mut w = m.clone();
            let bar = mesh_core::cancel::Meter::new();
            let all = (more.len() + 1) as f32;
            let first = Spot { point: *point, normal: *normal, fill: *fill };
            // biri açılamazsa hiçbiri açılmaz: hangisi olduğu söylenir
            for (k, s) in std::iter::once(&first).chain(more).enumerate() {
                let one = |w: &mut Mesh| {
                    if s.fill {
                        centre::fill(w, s.point, s.normal)?;
                    }
                    match thread {
                        Some(t) => thread::tap(w, s.point, s.normal, *diameter, *depth, t),
                        None => imprint::drill_any(w, s.point, s.normal, *diameter, *depth, *sides),
                    }
                };
                let step = bar.span(k as f32 / all, (k + 1) as f32 / all, || one(&mut w));
                let step = step.map_err(|e| spot_error(e, s.point, more.is_empty()))?;
                r.rebuilt = r.rebuilt.or(step);
            }
            *m = w;
        }
        EditOp::SetDistance { a, b, distance, moving } => r.rebuilt = dims::set_distance(m, *a, *b, *distance, *moving)?,
        EditOp::ScrewThread { point, normal, diameter, length, thread, more } => {
            let mut w = m.clone();
            let bar = mesh_core::cancel::Meter::new();
            let all = (more.len() + 1) as f32;
            let first = dims::Place { point: *point, normal: *normal };
            for (k, p) in std::iter::once(&first).chain(more).enumerate() {
                let step = bar.span(k as f32 / all, (k + 1) as f32 / all, || thread::on_round(&mut w, p.point, p.normal, *diameter, *length, thread));
                r.rebuilt = r.rebuilt.or(step.map_err(|e| spot_error(e, p.point, more.is_empty()))?);
            }
            *m = w;
        }
        EditOp::ResizeRound { point, normal, diameter, more } => {
            let bar = mesh_core::cancel::Meter::new();
            let all = (more.len() + 1) as f32;
            let first = dims::Place { point: *point, normal: *normal };
            for (k, p) in std::iter::once(&first).chain(more).enumerate() {
                let step = bar.span(k as f32 / all, (k + 1) as f32 / all, || round::resize(m, p.point, p.normal, *diameter));
                r.rebuilt = r.rebuilt.or(step.map_err(|e| spot_error(e, p.point, more.is_empty()))?);
            }
        }
        EditOp::Hollow { wall } => {
            hollow::hollow(m, *wall)?;
        }
        EditOp::PushPull { face, distance, more } => {
            let faces: Vec<usize> = std::iter::once(*face).chain(more.iter().copied()).collect();
            sculpt::push_pull_all(m, &faces, *distance)?
        }
        EditOp::Sculpt { points, radius, strength, brush } => sculpt::sculpt(m, points, *radius, *strength, *brush)?,
        EditOp::Clay(g) => clay::clay(m, g)?,
        EditOp::RemoveShell { face } => {
            repair::split_shell(m, *face, false)?;
        }
        EditOp::KeepShell { face } => {
            repair::split_shell(m, *face, true)?;
        }
        EditOp::FillColor { color: c } => color::fill(m, *c),
        EditOp::ClearColor => color::clear(m),
        EditOp::Paint { points, radius, color: c, limit } => {
            r.count = Some(match limit {
                Some(a) => color::paint_within(m, points, *radius, *a, *c),
                None => color::paint(m, points, *radius, *c),
            })
        }
        EditOp::FillRegion { faces, angle, color: c } => r.count = Some(color::fill_region(m, faces, *angle, *c)?),
        EditOp::FillShell { face, color: c } => color::fill_shell(m, *face, *c)?,
        EditOp::Region { ranges, action } => {
            let sel = expand(ranges, before)?;
            match action {
                RegionAction::Heal => r.count = Some(heal::heal(m, &sel)?),
                RegionAction::Relax { strength } => heal::relax(m, &sel, *strength)?,
                RegionAction::Delete => heal::delete(m, &sel)?,
                RegionAction::Extrude { distance, straight } => heal::extrude(m, &sel, *distance, *straight)?,
                RegionAction::Flatten => heal::flatten(m, &sel)?,
                RegionAction::Remesh { edge } => remesh::remesh(m, *edge, &sel)?,
                RegionAction::Decimate { ratio } => decimate::decimate_region(m, &sel, *ratio)?,
                RegionAction::Paint { color } => heal::paint(m, &sel, *color)?,
                RegionAction::Sharpen { amount } => smooth::sharpen_region(m, &sel, *amount)?,
                RegionAction::Subdivide => smooth::subdivide_region(m, &sel, MAX_FACES)?,
                RegionAction::Thicken { min, soft } => {
                    let t = thicken::thicken(m, *min, *soft, &sel)?;
                    r.thin = Some((t.before, t.after));
                    r.rebuilt = t.rebuilt;
                }
                RegionAction::Mend { way } => {
                    let (x, used) = mend::mend(m, &sel, way)?;
                    *m = x;
                    r.mended = Some(used);
                }
                RegionAction::Separate { .. } => return Err("Geçersiz işlem".into()),
            }
        }
        EditOp::Texture { ranges, pattern: p } => r.detail = Some(pattern::apply(m, &expand(ranges, before)?, p)?).filter(|d| *d > p.detail),
        EditOp::Deform { kind, amount, dir, axis } => deform::deform(m, *kind, *amount, *dir, *axis)?,
        EditOp::HealAll { angle } => r.count = Some(heal::heal_all(m, *angle)?),
        EditOp::CloseHole { point, flat, more } => {
            for p in std::iter::once(point).chain(more) {
                heal::close_hole(m, *p, *flat).map_err(|e| spot_error(e, *p, more.is_empty()))?;
            }
        }
        EditOp::Remesh { edge } => remesh::remesh(m, *edge, &[])?,
        EditOp::Reconstruct(o) => scan::reconstruct(m, o)?,
        EditOp::Solidify { detail, offset } => hollow::solidify(m, *detail, *offset)?,
        EditOp::Thicken { min, soft } => {
            let t = thicken::thicken(m, *min, *soft, &[])?;
            r.thin = Some((t.before, t.after));
            r.rebuilt = t.rebuilt;
        }
        EditOp::Support { .. } | EditOp::AddShape(_) | EditOp::Duplicate { .. } | EditOp::RemoveObject | EditOp::SplitObject | EditOp::MergeObjects | EditOp::Arrange | EditOp::SplitPlate(_) | EditOp::Boolean { .. } | EditOp::JoinFaces { .. } => return Err("Geçersiz işlem".into()),
    }
    // nokta bulutunda yüz yoktur; ona yalnız duruş işlemleri gelir (bkz. objects::apply)
    if m.faces.is_empty() && before > 0 {
        return Err("İşlem sonunda model boş kaldı".into());
    }
    // sayı olmayan ya da sonsuz köşe görüntüyü ve dosyayı bozar
    if m.vertices.iter().flatten().any(|x| !x.is_finite()) {
        return Err("İşlem bu modelde geçersiz bir sonuç verdi, model değişmedi. Önce Otomatik onar'ı deneyin.".into());
    }
    // fırça büyük üçgenleri böler; her darbede bildirim göstermeye değmez
    if m.faces.len() != before && !matches!(op, EditOp::Paint { .. } | EditOp::Sculpt { .. } | EditOp::Clay(_) | EditOp::Drill { .. } | EditOp::ResizeRound { .. } | EditOp::ScrewThread { .. } | EditOp::SetDistance { .. } | EditOp::PushPull { .. } | EditOp::Region { .. } | EditOp::HealAll { .. } | EditOp::CloseHole { .. }) {
        r.faces = Some((before, m.faces.len()));
    }
    Ok(r)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ops_parse_from_json() {
        let ops: Vec<EditOp> = serde_json::from_str(
            r#"[{"op":"move","x":1,"y":2,"z":3},{"op":"dropToPlate"},{"op":"layFlatFace","face":4},{"op":"layDir","dir":[0,0,1],"point":[0,0,0]},
                {"op":"cut","normal":[0,0,1],"offset":5.5,"keep":"both"},{"op":"removeShell","face":3},{"op":"removeSmallShells","percent":5},
                {"op":"paint","points":[[0,0,0]],"radius":2,"color":[255,0,0,255]},
                {"op":"cut","normal":[0,0,1],"offset":5.5,"keep":"both","connectors":{"kind":"screw","shape":"tongue","size":3,"depth":8,"gap":0.15,"angle":0,"hold":"insert","grip":0,"flip":false,"points":[[0,0,0]]}},
                {"op":"drill","point":[0,0,0],"normal":[0,0,1],"diameter":3,"depth":0,"sides":0},{"op":"drill","point":[0,0,0],"normal":[0,0,1],"diameter":5,"depth":0,"sides":0,"thread":{"pitch":0.8,"gap":0.3},"fill":true,"more":[{"point":[5,0,0],"normal":[0,0,1]}]},{"op":"resizeRound","point":[0,0,0],"normal":[1,0,0],"diameter":6},{"op":"screwThread","point":[0,0,0],"normal":[1,0,0],"diameter":10,"length":12,"thread":{"pitch":1.5,"gap":0.3,"form":"trapezoid"},"more":[{"point":[9,0,0],"normal":[1,0,0]}]},{"op":"setDistance","a":{"point":[0,0,0],"normal":[1,0,0]},"b":{"point":[9,0,0],"normal":[-1,0,0]},"distance":12,"moving":"second"},{"op":"pushPull","face":1,"distance":-2},{"op":"hollow","wall":2},
                {"op":"sculpt","points":[[0,0,0]],"radius":2,"strength":0.5,"brush":"grab"},
                {"op":"clay","kind":"bend","at":[0,0,0],"center":[0,0,0],"axis":[0,0,1],"radius":5,"drag":[1,0,0],"linked":true},
                {"op":"region","ranges":[[4,2]],"action":{"kind":"extrude","distance":2,"straight":true}},{"op":"region","ranges":[[0,1]],"action":{"kind":"heal"}},
                {"op":"healAll","angle":30},{"op":"closeHole","point":[0,0,0],"flat":false},{"op":"remesh","edge":1},{"op":"solidify","detail":0.5,"offset":0},{"op":"thicken","min":2,"soft":true},{"op":"joinFaces","faces":[0,9],"angle":20},{"op":"joinFaces","faces":[0,9],"angle":20,"rounds":[{"at":[0,0,0],"dir":[0,0,1],"radius":2}]},{"op":"reconstruct","kind":"flat","detail":0,"smooth":1,"clean":true,"base":2},
                {"op":"addShape","shape":"torus","size":[20,5,0],"sides":64,"name":"Halka"},
                {"op":"addShape","shape":null,"glyphs":[[[[0,0],[1,0],[0,1]]]],"size":[0,0,2],"sides":0,"name":"Yazı","mode":"cut","color":[1,2,3,255],
                 "place":{"point":[0,0,0],"rot":[[1,0,0],[0,1,0],[0,0,1]],"base":[0,0,-1]}},
                {"op":"texture","ranges":[[0,2]],"pattern":{"width":1,"height":1,"data":[255],"size":5,"gap":0,"angle":0,"shift":[0,0],"stagger":false,"depth":0.5,"detail":0.4,
                 "mapping":{"kind":"cylinder","center":[0,0],"radius":4},"keepEdges":true,"skipBase":true}},{"op":"deform","kind":"twist","amount":90}]"#,
        )
        .unwrap();
        assert_eq!(ops.len(), 32);
        assert!(matches!(ops[4], EditOp::Cut { keep: cut::Keep::Both, .. }));
    }
}
