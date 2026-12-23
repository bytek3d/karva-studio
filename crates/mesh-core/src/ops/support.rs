//! Baskı desteği: sarkan yerlerde temas noktaları seçilir, oradan tablaya (gerekirse modelin üstüne) inen gövdeler örülür.
//! Yol, modele uzaklık ızgarasında katman katman aranır: tablaya inebilen hücreler alttan yukarı işaretlenir, dallar
//! yukarıdan aşağı yalnız bu hücrelerden geçer. Böylece destek modele girmez, inecek yol varsa bulunur.

use super::hollow::{inside, nearest, Grid};
use super::{append, boolean, repair};
use crate::mesh::{cross, len, sub, Mesh};
use crate::topo::{self, Surface};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::f32::consts::PI;

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Kind {
    /// uçları birleşen dallar
    Tree,
    /// düz direkler
    Pillar,
    /// ince duvar ızgarası
    Wall,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Support {
    pub kind: Kind,
    /// yatayla bu açıdan (derece) yatık alt yüzeyler desteklenir
    pub angle: f32,
    /// temas noktaları ya da duvarlar arası (mm)
    pub spacing: f32,
    /// modele değen ucun çapı (mm)
    pub tip: f32,
    /// gövde çapı, duvarda kalınlık (mm)
    pub width: f32,
    /// modelle destek arasındaki dikey boşluk (mm); 0: yapışık
    pub gap: f32,
    /// arayüz: desteğin üstündeki sık çizgi katmanının kalınlığı (mm); 0: yok
    #[serde(default)]
    pub roof: f32,
    /// arayüz çizgileri arası (mm)
    #[serde(default = "one")]
    pub roof_gap: f32,
    /// üst arayüzle model arası (mm); verilmezse `gap`
    #[serde(default)]
    pub roof_dist: Option<f32>,
    /// arayüz iki yönde de sık (ızgara); değilse çizgi
    #[serde(default)]
    pub roof_grid: bool,
    /// modelin üstüne basan ucun modelle boşluğu (mm); verilmezse `gap`
    #[serde(default)]
    pub gap_low: Option<f32>,
    /// alt arayüz: modelin üstüne basan yerdeki çizgi katmanının kalınlığı (mm); 0: yok
    #[serde(default)]
    pub floor: f32,
    #[serde(default = "one")]
    pub floor_gap: f32,
    /// alt arayüzle model arası (mm); verilmezse `gap_low`
    #[serde(default)]
    pub floor_dist: Option<f32>,
    /// destekle modelin yan yüzleri arası (mm)
    #[serde(default = "half")]
    pub side: f32,
    /// ağaçta dalın dikeyden en çok yatması (derece)
    #[serde(default = "forty")]
    pub lean: f32,
    /// tabladaki tabanın gövdeden taşması (mm)
    #[serde(default = "wide")]
    pub foot: f32,
    /// duvarlar iki yönde de aynı sıklıkta
    #[serde(default)]
    pub grid: bool,
    /// yalnız kritik yerler: havada başlayan ve çok uzayan çıkıntılar
    #[serde(default)]
    pub critical: bool,
    /// iki yanı tutan kısa düz geçişler (köprü) desteklenmez
    #[serde(default)]
    pub skip_bridges: bool,
    /// yalnız tabladan: modelin üstüne basmaz
    #[serde(default)]
    pub plate_only: bool,
    /// yerleri program seçsin
    #[serde(default = "yes")]
    pub auto: bool,
    /// elle eklenen temas noktaları
    #[serde(default)]
    pub add: Vec<[f32; 3]>,
    /// bu noktaların çevresine destek konmaz
    #[serde(default)]
    pub skip: Vec<[f32; 3]>,
    /// fırçayla boyanan yerler (merkez, yarıçap): eğimi eşiği geçmese de desteklenir
    #[serde(default)]
    pub paint: Vec<[f32; 4]>,
    /// destek engelleyici fırça
    #[serde(default)]
    pub block: Vec<[f32; 4]>,
    /// verilirse destek bu adla ayrı model olur; yoksa modele eklenir
    #[serde(default)]
    pub separate: Option<String>,
}

fn half() -> f32 {
    0.5
}

fn forty() -> f32 {
    40.0
}

fn wide() -> f32 {
    1.5
}

fn one() -> f32 {
    1.0
}

fn yes() -> bool {
    true
}

#[derive(Debug, Default)]
pub struct Built {
    pub mesh: Mesh,
    /// desteklenen yerler
    pub points: Vec<[f32; 3]>,
    /// yol bulunamayan yerler
    pub missed: Vec<[f32; 3]>,
}

/// Izgara hücresi (en çok)
const CELLS: f32 = 1.5e6;
const MAX_POINTS: usize = 6000;
/// iki yanı tutulan geçiş bu boya (mm) kadar köprü sayılır
const BRIDGE: f32 = 10.0;
/// uzaklık bu değerden sonra ölçülmez (mm)
const FAR: f32 = 8.0;

#[derive(Clone, Copy)]
struct Spot {
    p: [f32; 3],
    n: [f32; 3],
    /// ucun tepesi yüzeyin bu kadar altında
    drop: f32,
    /// uç yarıçapı
    r: f32,
}

impl Support {
    fn drop(&self) -> f32 {
        // yapışık uç yüzeyin biraz içinden başlar
        if self.gap > 0.0 { self.gap } else { -0.1 }
    }
    fn roof_drop(&self) -> f32 {
        let d = self.roof_dist.unwrap_or(self.gap);
        if d > 0.0 { d } else { -0.1 }
    }
    fn low(&self) -> f32 {
        self.gap_low.unwrap_or(self.gap)
    }
    fn floor_low(&self) -> f32 {
        self.floor_dist.unwrap_or(self.low())
    }
    /// Yüksekliği `z` olan yüzeye basan destek nerede biter; `room` üstündeki boy. Alt arayüze sığıyorsa ona girer
    fn land(&self, z: f32, room: f32) -> (f32, bool) {
        let pad = self.floor > 0.0 && room > self.floor_low() + self.floor + 0.5;
        (z + if pad { self.floor_low() + self.floor * 0.5 } else { self.low() }, pad)
    }
    fn wants(&self, c: &Group, p: [f32; 3]) -> bool {
        (!c.painted || dabbed(&self.paint, p)) && !dabbed(&self.block, p) && !skipped(self, p)
    }
    fn spot(&self, p: [f32; 3], n: [f32; 3]) -> Spot {
        Spot { p, n, drop: self.drop(), r: self.tip / 2.0 }
    }
}

fn dabbed(l: &[[f32; 4]], p: [f32; 3]) -> bool {
    l.iter().any(|s| len(sub([s[0], s[1], s[2]], p)) < s[3])
}

/// Birlikte desteklenen komşu yüzler
struct Group {
    faces: Vec<u32>,
    /// elle boyandı: yalnız fırçanın değdiği noktaları
    painted: bool,
}

/// Modele işaretli uzaklık (içeride eksi)
struct Field {
    g: Grid,
    d: Vec<f32>,
}

impl Field {
    fn new(m: &Mesh, floor: f32, top: f32, done: &crate::cancel::Ticks) -> Self {
        let b = m.aabb();
        let pad = 9.0;
        let size = [b.max[0] - b.min[0] + 2.0 * pad, b.max[1] - b.min[1] + 2.0 * pad, top - floor + 1.0];
        let h = (size[0] * size[1] * size[2] / CELLS).cbrt().max(0.5);
        let n = size.map(|s| (s / h).ceil() as usize + 2);
        let g = Grid { n, o: [b.min[0] - pad, b.min[1] - pad, floor], h };
        let (mut d, _) = nearest(m, &g, FAR);
        done.tick();
        for (d, i) in d.iter_mut().zip(inside(m, &g)) {
            if i {
                *d = -*d;
            }
        }
        done.tick();
        Self { g, d }
    }

    fn id(&self, i: usize, j: usize, k: usize) -> usize {
        (k * self.g.n[1] + j) * self.g.n[0] + i
    }

    fn cell(&self, p: [f32; 2]) -> Option<(usize, usize)> {
        let f = |a: usize| ((p[a] - self.g.o[a]) / self.g.h).round();
        let (i, j) = (f(0), f(1));
        (i >= 0.0 && j >= 0.0 && (i as usize) < self.g.n[0] && (j as usize) < self.g.n[1]).then_some((i as usize, j as usize))
    }

    fn at(&self, p: [f32; 3]) -> f32 {
        let mut c = [0usize; 3];
        let mut t = [0f32; 3];
        for a in 0..3 {
            let x = ((p[a] - self.g.o[a]) / self.g.h).clamp(0.0, (self.g.n[a] - 1) as f32 - 1e-3);
            c[a] = x as usize;
            t[a] = x - c[a] as f32;
        }
        let mut s = 0.0;
        for q in 0..8 {
            let b = [q & 1, q >> 1 & 1, q >> 2];
            let w: f32 = (0..3).map(|a| if b[a] == 1 { t[a] } else { 1.0 - t[a] }).product();
            s += w * self.d[self.id(c[0] + b[0], c[1] + b[1], c[2] + b[2])];
        }
        s
    }
}

/// Modelden bir kez çıkarılanlar: ayar değiştikçe önizleme bunlarla hızlı yenilenir
pub struct Prepared {
    m: Mesh,
    surf: Surface,
    field: Field,
    nb: Vec<[u32; 3]>,
    vf: topo::VertFaces,
}

impl Prepared {
    pub fn new(m: &Mesh) -> Self {
        let mut m = m.clone();
        repair::face_outward(&mut m);
        let b = m.aabb();
        // havada duran modelde destek tablaya kadar iner
        let floor = if b.min[2] > 0.5 { 0.0 } else { b.min[2] };
        let p = crate::cancel::Meter::new();
        p.at(0.1);
        let done = p.ticks(0.1, 1.0, 4);
        let surf = || {
            let s = Surface::new(&m);
            done.tick();
            s
        };
        let nb = || {
            let n = topo::neighbors(&m.faces);
            done.tick();
            n
        };
        let (surf, (field, nb)) = rayon::join(surf, || rayon::join(|| Field::new(&m, floor, b.max[2], &done), nb));
        Self { surf, field, nb, vf: topo::VertFaces::new(m.vertices.len(), &m.faces), m }
    }
}

/// Sarkan yüzlerin öbekleri. `painted`: fırçanın değdiği alt yüzler, eğimine bakılmadan
fn hanging(a: &Prepared, o: &Support, painted: bool, taken: &[Group]) -> Vec<Group> {
    let (m, nb, vf, floor) = (&a.m, &a.nb, &a.vf, a.field.g.o[2]);
    let limit = -o.angle.clamp(1.0, 89.0).to_radians().cos();
    let low = |f: usize, lim: f32| {
        let t = m.tri(f);
        let n = m.face_normal(f);
        n[2] < lim && t.iter().any(|v| v[2] > floor + 0.05)
    };
    let mut on = vec![false; m.faces.len()];
    let touched = |f: usize| {
        let t = m.tri(f);
        o.paint.iter().any(|s| len(sub(topo::closest_on([s[0], s[1], s[2]], t), [s[0], s[1], s[2]])) < s[3])
    };
    on.par_iter_mut().enumerate().for_each(|(f, x)| *x = if painted { low(f, -0.08) && touched(f) } else { low(f, limit) });
    taken.iter().flat_map(|g| &g.faces).for_each(|&f| on[f as usize] = false);
    let mut seen = vec![false; on.len()];
    let mut out = Vec::new();
    for s in 0..on.len() {
        if !on[s] || std::mem::replace(&mut seen[s], true) {
            continue;
        }
        let mut all = vec![s as u32];
        let mut i = 0;
        while i < all.len() {
            for g in nb[all[i] as usize] {
                if g != u32::MAX && on[g as usize] && !std::mem::replace(&mut seen[g as usize], true) {
                    all.push(g);
                }
            }
            i += 1;
        }
        out.push(all);
    }
    // havada başlayan yer (altında gövde yok) ne kadar küçük olsa da destek ister; duvara bağlı ince şerit istemez
    out.retain(|c| {
        if painted {
            return true;
        }
        let set: HashSet<u32> = c.iter().copied().collect();
        let (mut area, mut rim) = (0.0, 0.0);
        let mut least = f32::MAX;
        for &f in c {
            let t = m.tri(f as usize);
            area += cross(sub(t[1], t[0]), sub(t[2], t[0]))[2].abs() * 0.5;
            for k in 0..3 {
                least = least.min(t[k][2]);
                if !set.contains(&nb[f as usize][k]) {
                    rim += (t[(k + 1) % 3][0] - t[k][0]).hypot(t[(k + 1) % 3][1] - t[k][1]);
                }
            }
        }
        let island = || {
            least > floor + 0.05
                && c.iter().flat_map(|&f| m.faces[f as usize]).filter(|&v| m.vertices[v as usize][2] < least + 1e-3).all(|v| {
                    vf.of(v).iter().all(|&f| m.tri(f as usize).iter().all(|q| q[2] > least - 1e-3))
                })
        };
        2.0 * area / f32::max(rim, 1e-6) > if o.critical { 4.0 } else { 0.6 } || island()
    });
    out.into_iter().map(|faces| Group { faces, painted }).collect()
}

/// `f` yüzünün izdüşümündeki kafes noktaları (`q` aralıklı) ve yükseklikleri
fn raster(t: [[f32; 3]; 3], q: [f32; 2], mut each: impl FnMut(i32, i32, [f32; 3])) {
    let n = cross(sub(t[1], t[0]), sub(t[2], t[0]));
    if n[2].abs() < 1e-9 {
        return;
    }
    let lim = |a: usize| {
        let (lo, hi) = t.iter().fold((f32::MAX, f32::MIN), |s, v| (s.0.min(v[a]), s.1.max(v[a])));
        (lo / q[a]).ceil() as i32..=(hi / q[a]).floor() as i32
    };
    for i in lim(0) {
        for j in lim(1) {
            let (x, y) = (i as f32 * q[0], j as f32 * q[1]);
            let e = |a: usize, b: usize| (t[b][0] - t[a][0]) * (y - t[a][1]) - (t[b][1] - t[a][1]) * (x - t[a][0]);
            let s = [e(0, 1), e(1, 2), e(2, 0)];
            if s.iter().all(|v| *v <= 0.0) || s.iter().all(|v| *v >= 0.0) {
                each(i, j, [x, y, t[0][2] - (n[0] * (x - t[0][0]) + n[1] * (y - t[0][1])) / n[2]]);
            }
        }
    }
}

/// Birbirine en az `gap` uzakta kalan noktalar
struct Sparse {
    gap: f32,
    map: HashMap<[i32; 3], Vec<[f32; 3]>>,
}

impl Sparse {
    fn new(gap: f32) -> Self {
        Self { gap, map: HashMap::new() }
    }
    fn key(&self, p: [f32; 3]) -> [i32; 3] {
        p.map(|x| (x / self.gap).floor() as i32)
    }
    fn near(&self, p: [f32; 3]) -> bool {
        let k = self.key(p);
        (0..27).any(|c| {
            let q = [k[0] + c % 3 - 1, k[1] + c / 3 % 3 - 1, k[2] + c / 9 - 1];
            self.map.get(&q).is_some_and(|l| l.iter().any(|x| len(sub(*x, p)) < self.gap))
        })
    }
    fn add(&mut self, p: [f32; 3]) {
        self.map.entry(self.key(p)).or_default().push(p);
    }
}

impl Prepared {
    /// Uç yandaki duvara girer mi: duvarın tuttuğu dipte destek de gerekmez
    fn beside(&self, s: &Spot) -> bool {
        s.n[2] < -0.7 && {
            let q = [s.p[0], s.p[1], s.p[2] - s.r - 0.3];
            let v = sub(self.surf.closest(q), q);
            len(v) < s.r + 0.1 && v[0].hypot(v[1]) >= v[2].abs()
        }
    }

    /// Düz tavanın bu noktasını iki yandan duvar tutuyor mu
    fn bridged(&self, p: [f32; 3], n: [f32; 3]) -> bool {
        n[2] < -0.98
            && [[1.0, 0.0], [0.0, 1.0], [0.7071, 0.7071], [0.7071, -0.7071]].iter().any(|d: &[f32; 2]| {
                let q = [p[0], p[1], p[2] - 0.3];
                let (a, b) = (self.surf.enter(q, [d[0], d[1], 0.0]), self.surf.enter(q, [-d[0], -d[1], 0.0]));
                // tavan arada kesilmemeli
                a + b <= BRIDGE && (0..=8).map(|i| -b + 0.1 + (a + b - 0.2) * i as f32 / 8.0).all(|t| self.field.at([p[0] + d[0] * t, p[1] + d[1] * t, p[2] + 0.4]) < 0.2)
            })
    }

    /// Altı gerçekten boş mu: üst üste binen gövdelerin içinde kalan yüzey ve ilk katmanda tablaya değen yer desteklenmez
    fn bare(&self, p: [f32; 3], gap: f32) -> bool {
        p[2] - self.field.g.o[2] > gap + 0.3 && {
            let below = |d: f32| self.field.at([p[0], p[1], p[2] - d]);
            // tek ızgara değeri ince boşlukta yanılır: ışın ya da daha aşağısı da içeride demeli
            below(0.3) > -0.15 || !(below(0.3 + self.field.g.h) < 0.0 || self.within([p[0], p[1], p[2] - 0.02]))
        }
    }

    /// Nokta gövdenin içinde mi: yukarı bakınca önce çıkış mı görünüyor
    fn within(&self, p: [f32; 3]) -> bool {
        let down = [0.0, 0.0, -1.0];
        self.surf.exit(p, down) < self.surf.enter(p, down)
    }
}

fn skipped(o: &Support, p: [f32; 3]) -> bool {
    o.skip.iter().any(|s| len(sub(*s, p)) < o.spacing * 0.6)
}

/// Temas noktaları: önce her öbeğin en alçak yeri, sonra düzgün kafes, sonra aralarda kalan yerler
fn spots(a: &Prepared, o: &Support, groups: &[Group]) -> Result<Vec<Spot>, String> {
    let m = &a.m;
    let q = (o.spacing / 4.0).max(0.3);
    let mut list: Vec<(u8, i32, i32, Spot)> = Vec::new();
    for c in groups {
        let (mut low, mut at) = (f32::MAX, None);
        for &f in &c.faces {
            let (t, n) = (m.tri(f as usize), m.face_normal(f as usize));
            let z = t.iter().map(|v| v[2]).sum::<f32>() / 3.0;
            if z < low {
                (low, at) = (z, Some(o.spot([0, 1, 2].map(|k| (t[0][k] + t[1][k] + t[2][k]) / 3.0), n)));
            }
            raster(t, [q, q], |i, j, p| {
                if !o.wants(c, p) || (o.skip_bridges && !c.painted && a.bridged(p, n)) {
                    return;
                }
                let even = (i.div_euclid(4)) & 1;
                let main = i.rem_euclid(4) == 0 && j.rem_euclid(4) == 2 * even;
                list.push((if main { 1 } else { 2 }, i, j, o.spot(p, n)));
            });
        }
        // geniş düz yerin rastgele bir köşesinden başlanmasın: yalnız küçük ya da eğimli öbekte
        if let Some(s) = at.filter(|s| o.wants(c, s.p) && !(o.skip_bridges && !c.painted && a.bridged(s.p, s.n))) {
            let flat = c.faces.len() > 1 && s.n[2] < -0.999;
            list.push((if flat { 3 } else { 0 }, 0, 0, s));
        }
    }
    list.sort_by(|a, b| (a.0, a.1, a.2).cmp(&(b.0, b.1, b.2)).then(a.3.p[2].total_cmp(&b.3.p[2])));
    let mut near = Sparse::new(o.spacing * 0.8);
    let mut out = Vec::new();
    for (_, _, _, s) in list {
        if !near.near(s.p) && a.bare(s.p, o.gap) && !a.beside(&s) {
            near.add(s.p);
            out.push(s);
            if out.len() > MAX_POINTS {
                return Err("Çok fazla destek noktası çıktı. Aralığı büyütün.".into());
            }
        }
    }
    Ok(out)
}

struct Knot {
    p: [f32; 3],
    r: f32,
    /// üstündeki düğümler; ilki ana dal
    up: Vec<usize>,
    /// temas ucunda yüzeyin yönü
    n: Option<[f32; 3]>,
}

struct Tip {
    knot: usize,
    top: f32,
    plate: bool,
}

const STEPS: [[f32; 2]; 8] = [[1.0, 0.0], [0.7071, 0.7071], [0.0, 1.0], [-0.7071, 0.7071], [-1.0, 0.0], [-0.7071, -0.7071], [0.0, -1.0], [0.7071, -0.7071]];

/// Ağaç ve direk
fn grow(a: &Prepared, o: &Support, spots: &[Spot], lands: &mut Vec<Land>, out: &mut Built) -> Vec<Mesh> {
    let (f, surf) = (&a.field, &a.surf);
    let (h, floor) = (f.g.h, f.g.o[2]);
    let tree = o.kind == Kind::Tree;
    let tip = o.tip / 2.0;
    let slant = if tree { o.lean } else { 40.0 }.clamp(10.0, 45.0).to_radians().tan();
    // dalın en ince yeri
    let thin = if tree { (o.width * 0.3).max(tip).max(0.5) } else { o.width / 2.0 };
    let [nx, ny, nz] = f.g.n;
    let free: Vec<bool> = f.d.iter().map(|&d| d >= thin + o.side * 0.8).collect();
    // tablaya inebilen hücreler
    let mut reach = free.clone();
    for k in 1..nz {
        for j in 0..ny {
            for i in 0..nx {
                let c = f.id(i, j, k);
                if reach[c] {
                    let b = c - nx * ny;
                    reach[c] = reach[b] || (i > 0 && reach[b - 1]) || (i + 1 < nx && reach[b + 1]) || (j > 0 && reach[b - nx]) || (j + 1 < ny && reach[b + nx]);
                }
            }
        }
    }
    crate::cancel::check();
    let open = |plate: bool, p: [f32; 2], k: usize| f.cell(p).is_some_and(|(i, j)| if plate { reach[f.id(i, j, k)] } else { free[f.id(i, j, k)] });
    let z_of = |k: usize| floor + k as f32 * h;

    let mut knots: Vec<Knot> = Vec::new();
    let mut start: Vec<Vec<Tip>> = (0..nz).map(|_| Vec::new()).collect();
    let clear = |a: [f32; 3], b: [f32; 3], r: f32| {
        let l = len(sub(b, a));
        let n = (l / 0.4).ceil() as usize;
        (1..=n).all(|i| {
            let t = i as f32 / n as f32;
            let s = t * l;
            // uca yakın yerde model zaten yanı başındadır
            f.at([0, 1, 2].map(|c| a[c] + (b[c] - a[c]) * t)) > if s < 1.5 { -0.1 + s * 0.15 } else { r.min(0.3) }
        })
    };
    for s in spots {
        let top = [s.p[0], s.p[1], s.p[2] - s.drop];
        let head = knots.len();
        let mut found = None;
        for plate in [true, false] {
            if found.is_some() || (!plate && o.plate_only) {
                break;
            }
            let k0 = ((top[2] - 1.0 - floor) / h).floor();
            if k0 < 1.0 {
                break;
            }
            let mut best = f32::MAX;
            for k in (1..=k0 as usize).rev() {
                let drop = top[2] - z_of(k);
                if drop > 14.0 || drop * 0.5 >= best {
                    break;
                }
                let w = (drop * slant * 0.95 / h).floor() as i32;
                let Some((ci, cj)) = f.cell([top[0], top[1]]) else { break };
                for (dj, di) in (-w..=w).flat_map(|a| (-w..=w).map(move |b| (a, b))) {
                    let (i, j) = (ci as i32 + di, cj as i32 + dj);
                    if i < 0 || j < 0 || i as usize >= nx || j as usize >= ny {
                        continue;
                    }
                    let c = f.id(i as usize, j as usize, k);
                    if !(if plate { reach[c] } else { free[c] }) {
                        continue;
                    }
                    // tam altı açıksa hücre ortasına kaymaz
                    let q = if di == 0 && dj == 0 { top } else { f.g.pos(i as usize, j as usize, k) };
                    let (dx, dy) = (q[0] - top[0], q[1] - top[1]);
                    let side = dx.hypot(dy);
                    let cost = drop * 0.5 + side - 0.2 * (dx * s.n[0] + dy * s.n[1]);
                    let q = [q[0], q[1], z_of(k)];
                    if side <= drop * slant * 1.01 && cost < best && clear(top, q, thin) {
                        (best, found) = (cost, Some((q, k, plate)));
                    }
                }
            }
        }
        if let Some((q, k, plate)) = found {
            knots.push(Knot { p: top, r: s.r, up: Vec::new(), n: Some(s.n) });
            knots.push(Knot { p: q, r: thin, up: vec![head], n: None });
            start[k].push(Tip { knot: head + 1, top: top[2], plate });
            out.points.push(s.p);
            continue;
        }
        // dar yer ya da tablaya çok yakın: dümdüz aşağı
        let d = surf.enter([top[0], top[1], top[2] - 0.02], [0.0, 0.0, -1.0]);
        let (z, plate, pad) = if top[2] - d > floor + 0.02 {
            let (z, pad) = o.land(top[2] - d, d);
            (z, false, pad)
        } else {
            (floor, true, false)
        };
        let l = top[2] - z;
        if l > 0.15 && (plate || !o.plate_only) && f.at([top[0], top[1], top[2] - l * 0.5]) > -0.05 {
            let room = [0.15, 0.5, 0.75].iter().map(|t| f.at([top[0], top[1], z + l * t])).fold(FAR, f32::min) - 0.3;
            let r = if plate && l > 1.0 { thin.min(room).max(tip) } else if pad { tip.max(o.floor_gap * 0.6) } else { tip };
            if pad {
                lands.push(Land { p: [top[0], top[1], top[2] - d], r });
            }
            knots.push(Knot { p: top, r: s.r, up: Vec::new(), n: Some(s.n) });
            knots.push(Knot { p: [top[0], top[1], z + l * 0.4], r, up: vec![head], n: None });
            knots.push(Knot { p: [top[0], top[1], z], r, up: vec![head + 1], n: None });
            out.points.push(s.p);
        } else {
            out.missed.push(s.p);
        }
    }

    // yukarıdan aşağı iniş
    let mut live: Vec<Tip> = Vec::new();
    let most = if tree { o.width } else { o.width / 2.0 };
    for k in (1..nz).rev() {
        live.append(&mut start[k]);
        if live.is_empty() {
            continue;
        }
        crate::cancel::check();
        let z = k as f32 * h;
        let xy = |t: &Tip, knots: &[Knot]| [knots[t.knot].p[0], knots[t.knot].p[1]];
        // yakın dallar tek gövde olur
        if tree {
            let mut i = 0;
            while i < live.len() {
                let a = xy(&live[i], &knots);
                let close = (i + 1..live.len()).find(|&j| {
                    let b = xy(&live[j], &knots);
                    live[i].plate == live[j].plate && (a[0] - b[0]).hypot(a[1] - b[1]) < (knots[live[i].knot].r + knots[live[j].knot].r) * 0.6
                });
                let Some(j) = close else {
                    i += 1;
                    continue;
                };
                let t = live.swap_remove(j);
                let (u, v) = (live[i].knot, t.knot);
                let (big, small) = if knots[u].r >= knots[v].r { (u, v) } else { (v, u) };
                // yanında yer yoksa kalınlaşmaz
                let room = f.at(knots[big].p) - o.side * 0.6;
                let r = knots[u].r.hypot(knots[v].r).min(most).min(room).max(knots[big].r);
                // yeni düğüm ana dalın yerinde: gövde kırılmaz
                let p = knots[big].p;
                let mut up = std::mem::take(&mut knots[big].up);
                up.push(small);
                let n = knots[big].n;
                knots[big] = Knot { p, r, up, n };
                live[i] = Tip { knot: big, top: live[i].top.max(t.top), plate: t.plate };
            }
        }
        let at: Vec<[f32; 2]> = live.iter().map(|t| xy(t, &knots)).collect();
        let step = h * slant;
        let mut next = Vec::with_capacity(live.len());
        for (i, t) in live.iter().enumerate() {
            let p = at[i];
            let want = {
                let grown = if tree { thin + (t.top - floor - z) * 0.02 } else { thin };
                knots[t.knot].r.max(grown).min(most.max(thin))
            };
            let mut go = [0.0f32; 2];
            if tree {
                let mut best = f32::MAX;
                for (j, q) in at.iter().enumerate() {
                    let d = (q[0] - p[0]).hypot(q[1] - p[1]);
                    // buluşacak yükseklik kalmışsa birbirine yönelirler
                    if j != i && live[j].plate == t.plate && d < best && d < 30.0 && d * 0.5 < z * 0.7 {
                        best = d;
                        let s = step.min(d * 0.5) / d.max(1e-6);
                        go = [(q[0] - p[0]) * s, (q[1] - p[1]) * s];
                    }
                }
            }
            let zz = z_of(k - 1);
            let room = f.at([p[0], p[1], zz]);
            if go == [0.0; 2] && room < want + o.side {
                // gövde sığsın diye yüzeyden uzaklaş
                let g = [[h, 0.0], [0.0, h]].map(|e| f.at([p[0] + e[0], p[1] + e[1], zz]) - f.at([p[0] - e[0], p[1] - e[1], zz]));
                let l = g[0].hypot(g[1]);
                if l > 1e-4 {
                    let s = (want + o.side - room).min(step * 0.6) / l;
                    go = [g[0] * s, g[1] * s];
                }
            }
            let try_at = |d: [f32; 2]| {
                let q = [p[0] + d[0], p[1] + d[1]];
                (open(t.plate, q, k - 1) && f.at([q[0], q[1], zz]) >= thin + o.side * 0.5).then_some(q)
            };
            let turn = |a: f32| [go[0] * a.cos() - go[1] * a.sin(), go[0] * a.sin() + go[1] * a.cos()];
            let q = try_at(go)
                .or_else(|| [0.6f32, -0.6, 1.1, -1.1].iter().find_map(|&a| if go == [0.0; 2] { None } else { try_at(turn(a)) }))
                .or_else(|| try_at([0.0; 2]))
                .or_else(|| STEPS.iter().find_map(|s| try_at([s[0] * step, s[1] * step])))
                .or_else(|| {
                    // hücreler yuvarlanınca kaçan yer: inilebilen komşu hücre
                    let (ci, cj) = f.cell(p)?;
                    let mut best: Option<([f32; 2], f32)> = None;
                    for (dj, di) in (-1..=1i32).flat_map(|a| (-1..=1i32).map(move |b| (a, b))) {
                        let (i, j) = (ci as i32 + di, cj as i32 + dj);
                        if i < 0 || j < 0 || i as usize >= nx || j as usize >= ny {
                            continue;
                        }
                        let c = f.id(i as usize, j as usize, k - 1);
                        if if t.plate { reach[c] } else { free[c] } {
                            let q = f.g.pos(i as usize, j as usize, k - 1);
                            let d = (q[0] - p[0]).hypot(q[1] - p[1]);
                            if best.is_none_or(|b| d < b.1) {
                                best = Some(([q[0], q[1]], d));
                            }
                        }
                    }
                    best.map(|b| b.0)
                });
            match q {
                Some(q) => {
                    let room = f.at([q[0], q[1], zz]) - o.side * 0.6;
                    knots.push(Knot { p: [q[0], q[1], zz], r: want.min(room).max(thin * 0.9), up: vec![t.knot], n: None });
                    next.push(Tip { knot: knots.len() - 1, ..*t });
                }
                None => {
                    // altta model var: üstüne basar
                    let p = knots[t.knot].p;
                    let d = surf.enter(p, [0.0, 0.0, -1.0]);
                    let (foot, pad) = o.land(p[2] - d, d);
                    let foot = foot.max(floor);
                    if d.is_finite() && foot < p[2] - 0.05 {
                        let mut r = (tip * 1.5).min(knots[t.knot].r);
                        if pad {
                            r = r.max(o.floor_gap * 0.6);
                            lands.push(Land { p: [p[0], p[1], p[2] - d], r });
                        }
                        knots.push(Knot { p: [p[0], p[1], foot], r, up: vec![t.knot], n: None });
                    }
                }
            }
        }
        live = next;
    }
    drop(live);

    smooth(&mut knots, f, o.side);
    tubes(&knots, f, o, floor)
}

/// Dalların kıvrımını yumuşatır; modele yaklaştırmaz
fn smooth(knots: &mut [Knot], f: &Field, side: f32) {
    let mut down = vec![usize::MAX; knots.len()];
    for (i, k) in knots.iter().enumerate() {
        k.up.iter().for_each(|&u| down[u] = i);
    }
    for _ in 0..8 {
        for i in 0..knots.len() {
            let (d, k) = (down[i], &knots[i]);
            if d == usize::MAX || k.up.len() != 1 || k.n.is_some() || knots[k.up[0]].n.is_some() {
                continue;
            }
            let (a, b) = (knots[k.up[0]].p, knots[d].p);
            let q = [0, 1].map(|c| k.p[c] * 0.4 + (a[c] + b[c]) * 0.3);
            let q = [q[0], q[1], k.p[2]];
            if f.at(q) >= (k.r + side * 0.6).min(f.at(k.p)) {
                knots[i].p = q;
            }
        }
    }
}

/// Düğüm zincirlerini yatay halkalardan kapalı borulara çevirir
fn tubes(knots: &[Knot], f: &Field, o: &Support, floor: f32) -> Vec<Mesh> {
    let mut down = vec![usize::MAX; knots.len()];
    for (i, k) in knots.iter().enumerate() {
        k.up.iter().for_each(|&u| down[u] = i);
    }
    // birbirine değen gövdeler aynı kümede
    let mut root: Vec<usize> = (0..knots.len()).collect();
    fn find(r: &mut [usize], mut x: usize) -> usize {
        while r[x] != x {
            r[x] = r[r[x]];
            x = r[x];
        }
        x
    }
    for i in 0..knots.len() {
        if down[i] != usize::MAX {
            let (a, b) = (find(&mut root, i), find(&mut root, down[i]));
            root[a] = b;
        }
    }
    let mut level: HashMap<i32, Vec<usize>> = HashMap::new();
    for (i, k) in knots.iter().enumerate() {
        level.entry((k.p[2] / f.g.h).round() as i32).or_default().push(i);
    }
    for l in level.values() {
        for (n, &i) in l.iter().enumerate() {
            for &j in &l[n + 1..] {
                let (a, b) = (&knots[i], &knots[j]);
                // tabanlar gövdeden geniştir
                let wide = if a.p[2] < floor + 3.0 { 2.0 * (o.width + o.foot) } else { a.r + b.r + 0.2 };
                if (a.p[0] - b.p[0]).hypot(a.p[1] - b.p[1]) < wide {
                    let (a, b) = (find(&mut root, i), find(&mut root, j));
                    root[a] = b;
                }
            }
        }
    }
    let mut parts: std::collections::BTreeMap<usize, Mesh> = Default::default();
    for (i, k) in knots.iter().enumerate() {
        if !k.up.is_empty() {
            continue;
        }
        let out = parts.entry(find(&mut root, i)).or_default();
        // (merkez, yarıçap)
        let mut line = vec![(k.p, k.r)];
        let mut at = i;
        while down[at] != usize::MAX {
            let d = down[at];
            let main = knots[d].up[0] == at;
            line.push((knots[d].p, if main { knots[d].r } else { knots[d].r.min(line.last().unwrap().1) * 0.92 }));
            at = d;
            if !main {
                // ana dalın içinde bir düğüm daha iner, orada biter
                if down[d] != usize::MAX {
                    let e = &knots[down[d]];
                    line.push((e.p, e.r.min(line.last().unwrap().1) * 0.92));
                }
                break;
            }
        }
        let last = line[line.len() - 1];
        if last.0[2] <= floor + 1e-3 && line.len() > 1 {
            foot(&mut line, f, o, floor);
        }
        tube(out, &line, k.n, i as f32 * 0.37);
    }
    parts.into_values().collect()
}

/// Tablaya basan gövdenin tabanını genişletir
fn foot(line: &mut Vec<([f32; 3], f32)>, f: &Field, o: &Support, floor: f32) {
    let (p, r) = line[line.len() - 1];
    // koninin bütün boyunca model bu kadar uzakta
    let want = (r + o.foot).max(if o.foot > 0.0 { o.width } else { r });
    let room = (0..=4).map(|i| f.at([p[0], p[1], floor + 0.1 + (want - r + 0.4) * i as f32 / 4.0])).fold(FAR, f32::min) - o.side;
    let wide = want.min(room).max(r);
    let tall = line[0].0[2] - floor;
    if wide < r + 0.2 || tall < 1.2 {
        return;
    }
    // 0,4 mm düz taban, üstü 45° koni
    let at = |line: &[([f32; 3], f32)], z: f32| {
        let i = line.iter().position(|x| x.0[2] <= z).unwrap_or(line.len() - 1).max(1);
        let ((a, ra), (b, rb)) = (line[i - 1], line[i]);
        let t = ((a[2] - z) / (a[2] - b[2]).max(1e-6)).clamp(0.0, 1.0);
        (i, ([a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, z], ra + (rb - ra) * t))
    };
    let cone = (wide - r).min(tall * 0.5 - 0.4).max(0.1);
    let (i, neck) = at(line, floor + 0.4 + cone);
    if neck.1 >= wide || i == 0 {
        return;
    }
    let base = (at(line, floor + 0.4).1 .0, wide);
    line.truncate(i);
    line.extend([neck, base, ([p[0], p[1], floor], wide)]);
}

/// `turn`: halkanın başlangıç açısı; iç içe borularda kenarlar çakışmasın diye her boruda başka
fn tube(out: &mut Mesh, line: &[([f32; 3], f32)], n: Option<[f32; 3]>, turn: f32) {
    if line.len() < 2 {
        return;
    }
    let big = line.iter().map(|x| x.1).fold(0.0, f32::max);
    let k = if big > 2.5 { 20 } else { 12 };
    let base = out.vertices.len() as u32;
    let mut z_top = f32::MAX;
    let mut rings = 0u32;
    for (i, &(p, r)) in line.iter().enumerate() {
        if p[2] > z_top - 1e-3 {
            continue;
        }
        // ucun üstü yüzeyin eğimini izler
        let slope = match n {
            Some(n) if i == 0 && n[2] < -0.1 => {
                let s = [-n[0] / n[2], -n[1] / n[2]];
                let l = s[0].hypot(s[1]);
                let c = if l > 1.2 { 1.2 / l } else { 1.0 };
                [s[0] * c, s[1] * c]
            }
            _ => [0.0; 2],
        };
        let mut lowest = p[2];
        for j in 0..k {
            let a = turn + 2.0 * PI * j as f32 / k as f32;
            let (x, y) = (r * a.cos(), r * a.sin());
            let z = p[2] + slope[0] * x + slope[1] * y;
            lowest = lowest.min(z);
            out.vertices.push([p[0] + x, p[1] + y, z]);
        }
        z_top = lowest;
        rings += 1;
    }
    if rings < 2 {
        out.vertices.truncate(base as usize);
        return;
    }
    let k = k as u32;
    for i in 0..rings - 1 {
        for j in 0..k {
            let (a, b) = (base + i * k + j, base + i * k + (j + 1) % k);
            out.faces.extend([[a, a + k, b + k], [a, b + k, b]]);
        }
    }
    let end = base + (rings - 1) * k;
    for j in 1..k - 1 {
        out.faces.push([base, base + j, base + j + 1]);
        out.faces.push([end, end + j + 1, end + j]);
    }
}

/// Duvar ızgarası: bir yönde `spacing`, öbür yönde onun üç katı aralıkla
fn walls(a: &Prepared, o: &Support, groups: &[Group], roof: &Roof, seeds: &mut Vec<[f32; 3]>, lands: &mut Vec<Land>, out: &mut Built) -> (Vec<Mesh>, Vec<Spot>) {
    let (m, f, surf) = (&a.m, &a.field, &a.surf);
    let floor = f.g.o[2];
    let fine = FINE;
    let half = o.width / 2.0;
    let mut parts = Vec::new();
    let mut bare = Vec::new();
    for c in groups {
        let mut mesh = Mesh::default();
        for (along, gap) in [(1usize, o.spacing), (0, o.spacing * if o.grid { 1.0 } else { 3.0 })] {
            let across = 1 - along;
            let mut q = [0.0; 2];
            (q[along], q[across]) = (fine, gap);
            let mut rows = Rows::new();
            for &t in &c.faces {
                let n = m.face_normal(t as usize);
                raster(m.tri(t as usize), q, |i, j, p| {
                    if !o.wants(c, p) || !a.bare(p, o.gap) || (o.skip_bridges && !c.painted && a.bridged(p, n)) {
                        return;
                    }
                    let top = p[2] - if roof.covers(p, o.roof_gap) { o.roof_drop() + o.roof * 0.5 } else { o.drop() };
                    let d = surf.enter([p[0], p[1], p[2] - 0.05], [0.0, 0.0, -1.0]);
                    let hit = p[2] - 0.05 - d;
                    let (bottom, pad) = if hit > floor + 0.02 { o.land(hit, top - hit) } else { (floor, false) };
                    if top - bottom < 0.3 || (bottom > floor && o.plate_only) {
                        return;
                    }
                    // yan duvara sürtmesin
                    if f.at([p[0], p[1], (top + bottom) / 2.0]) < half.min((top - bottom) * 0.3) {
                        return;
                    }
                    let mut z = bottom + 1.0;
                    while z < top - 1.0 {
                        if f.at([p[0], p[1], z]) < half + 0.3 {
                            return;
                        }
                        z += 1.0;
                    }
                    let s = (-n[across] / n[2]).clamp(-1.2, 1.2);
                    let (line, k) = if along == 1 { (i, j) } else { (j, i) };
                    if pad && k % 3 == 0 {
                        lands.push(Land { p: [p[0], p[1], hit], r: half });
                    }
                    rows.entry(line).or_default().push((k, top, bottom, s));
                });
            }
            runs(rows, |line, run| {
                let at = line as f32 * gap;
                strip(&mut mesh, run, along, at, fine, half);
                let place = |x: &Bit| {
                    let mut p = [0.0, 0.0, x.1];
                    (p[along], p[across]) = (x.0 as f32 * fine, at);
                    p
                };
                out.points.extend([place(&run[0]), place(&run[run.len() - 1])]);
                if o.roof > 0.0 {
                    seeds.extend(run.iter().map(place));
                }
            });
        }
        if mesh.faces.is_empty() {
            // hiçbir duvarın geçmediği küçük yer: direk konur
            bare.push(Group { faces: c.faces.clone(), painted: c.painted });
        } else {
            parts.push(mesh);
        }
    }
    let rest = spots(a, o, &bare).unwrap_or_default();
    (parts, rest)
}

/// Hat üstündeki örnek: (sıra, üst, alt, eğim)
type Bit = (i32, f32, f32, f32);
type Rows = HashMap<i32, Vec<Bit>>;
/// hat boyunca örnek aralığı (mm)
const FINE: f32 = 0.5;

/// Hatları kesintisiz parçalara ayırır
fn runs(mut rows: Rows, mut each: impl FnMut(i32, &[Bit])) {
    let mut keys: Vec<i32> = rows.keys().copied().collect();
    keys.sort_unstable();
    for line in keys {
        let row = rows.get_mut(&line).unwrap();
        row.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
        row.dedup_by_key(|x| x.0);
        for run in row.chunk_by(|a, b| b.0 == a.0 + 1 && (a.1 - b.1).abs() < FINE * 3.0 && (a.2 - b.2).abs() < FINE * 3.0) {
            if run.len() > 3 {
                each(line, run);
            }
        }
    }
}

/// Desteğin modelin üstüne bastığı yer
struct Land {
    p: [f32; 3],
    r: f32,
}

/// Arayüz çizgisi
struct Bar {
    along: usize,
    at: f32,
    run: Vec<Bit>,
}

impl Bar {
    fn place(&self, b: &Bit) -> [f32; 3] {
        let mut p = [0.0, 0.0, b.1];
        (p[self.along], p[1 - self.along]) = (b.0 as f32 * FINE, self.at);
        p
    }
}

/// Arayüz: yüzeyin hemen altında sık çizgiler (X boyunca), gerekirse altlarında onları taşıyan çubuklar (Y boyunca)
#[derive(Default)]
struct Roof {
    bars: Vec<Bar>,
    /// yarım mm'lik sütun → çizgi ve yüksekliği
    map: HashMap<[i32; 2], Vec<(usize, f32)>>,
}

/// arayüz çizgisinin genişliği (mm): tek geçişte basılır
const LINE: f32 = 0.45;

impl Roof {
    fn new(a: &Prepared, o: &Support, groups: &[Group], beams: bool) -> Self {
        let mut all = Self::default();
        if o.roof <= 0.0 {
            return all;
        }
        let floor = a.field.g.o[2];
        for c in groups {
            let under = (o.spacing / 2.0).max(1.5);
            let cross = if o.roof_grid { (1, o.roof_gap, 0.05, 1.0) } else { (1, under, 0.4, 1.0) };
            for (along, gap, from, to) in [(0usize, o.roof_gap, 0.0, 0.8), cross] {
                if along == 1 && !beams && !o.roof_grid {
                    continue;
                }
                let across = 1 - along;
                let mut q = [0.0; 2];
                (q[along], q[across]) = (FINE, gap);
                let mut rows = Rows::new();
                for &t in &c.faces {
                    let n = a.m.face_normal(t as usize);
                    raster(a.m.tri(t as usize), q, |i, j, p| {
                        let top = p[2] - o.roof_drop();
                        // altında arayüz ve ona uzanan destek için yer olmalı
                        let end = top - o.roof - 0.6;
                        if !o.wants(c, p) || end < floor || !a.bare(p, o.gap) || (o.skip_bridges && !c.painted && a.bridged(p, n)) || a.surf.enter([p[0], p[1], p[2] - 0.05], [0.0, 0.0, -1.0]) < p[2] - 0.05 - end {
                            return;
                        }
                        // yan duvara sürtmesin
                        if a.field.at([p[0], p[1], top - o.roof * 0.6]) < (LINE / 2.0).min(o.roof * 0.3) {
                            return;
                        }
                        let s = (-n[across] / n[2]).clamp(-1.2, 1.2);
                        let (line, k) = if along == 1 { (i, j) } else { (j, i) };
                        rows.entry(line).or_default().push((k, top - o.roof * from, top - o.roof * to, s));
                    });
                }
                runs(rows, |line, run| all.lay(Bar { along, at: line as f32 * gap, run: run.to_vec() }, o.roof));
            }
            crate::cancel::check();
        }
        all
    }

    /// Alt arayüz: modelin üstüne basan ayakların çevresinde yüzeyi izleyen çizgiler
    fn under(a: &Prepared, o: &Support, lands: &[Land]) -> Self {
        let mut all = Self::default();
        let reach = |l: &Land| l.r + o.floor_gap.max(1.4);
        let cell = 2.0 * lands.iter().map(reach).fold(1.0, f32::max);
        // değen ayaklar tek yastıkta; üst üste duran rafların ayakları karışmasın
        let mut root: Vec<usize> = (0..lands.len()).collect();
        fn find(r: &mut [usize], mut x: usize) -> usize {
            while r[x] != x {
                r[x] = r[r[x]];
                x = r[x];
            }
            x
        }
        let mut map: HashMap<[i32; 2], Vec<usize>> = HashMap::new();
        for (i, l) in lands.iter().enumerate() {
            let k = [0, 1].map(|c| (l.p[c] / cell).floor() as i32);
            for q in (-1..=1).flat_map(|x| (-1..=1).map(move |y| [k[0] + x, k[1] + y])) {
                for &j in map.get(&q).into_iter().flatten() {
                    let d = sub(lands[j].p, l.p);
                    if d[0].hypot(d[1]) < reach(l) + reach(&lands[j]) && d[2].abs() < 2.0 {
                        let (x, y) = (find(&mut root, i), find(&mut root, j));
                        root[x] = y;
                    }
                }
            }
            map.entry(k).or_default().push(i);
        }
        let mut sets: std::collections::BTreeMap<usize, Vec<&Land>> = Default::default();
        for (i, l) in lands.iter().enumerate() {
            sets.entry(find(&mut root, i)).or_default().push(l);
        }
        let low = o.floor_low().max(0.0);
        for set in sets.values() {
            crate::cancel::check();
            for (along, gap, from, to) in [(0usize, o.floor_gap, 0.0, 0.8), (1, o.floor_gap.max(1.4), 0.3, 1.0)] {
                let across = 1 - along;
                let mut q = [0.0; 2];
                (q[along], q[across]) = (FINE, gap);
                let mut rows = Rows::new();
                let mut seen: HashSet<[i32; 2]> = HashSet::new();
                for l in set {
                    let r = reach(l);
                    let lim = |c: usize| ((l.p[c] - r) / q[c]).ceil() as i32..=((l.p[c] + r) / q[c]).floor() as i32;
                    for (i, j) in lim(0).flat_map(|i| lim(1).map(move |j| (i, j))) {
                        let (x, y) = (i as f32 * q[0], j as f32 * q[1]);
                        if (x - l.p[0]).hypot(y - l.p[1]) > r || seen.contains(&[i, j]) {
                            continue;
                        }
                        let z = l.p[2] + 1.5 - a.surf.enter([x, y, l.p[2] + 1.5], [0.0, 0.0, -1.0]);
                        if !z.is_finite() || (z - l.p[2]).abs() > 1.4 {
                            continue;
                        }
                        let n = a.surf.closest_normal([x, y, z]).1;
                        let mid = [x, y, z + low + o.floor * 0.6];
                        // dik yüzeyde ve duvar dibinde çizgi yatmaz
                        if n[2] < 0.6 || a.field.at(mid) < (LINE / 2.0).min(o.floor * 0.3) || a.within(mid) {
                            continue;
                        }
                        seen.insert([i, j]);
                        let s = -n[across] / n[2];
                        let (line, k) = if along == 1 { (i, j) } else { (j, i) };
                        let lift = low + s.abs() * LINE / 2.0;
                        rows.entry(line).or_default().push((k, z + lift + o.floor * to, z + lift + o.floor * from, 0.0));
                    }
                }
                runs(rows, |line, run| all.push(Bar { along, at: line as f32 * gap, run: run.to_vec() }));
            }
        }
        all
    }

    /// Çizgiyi ekler; üst üste binen gövdelerde aynı çizgi iki kez örülmez
    fn lay(&mut self, b: Bar, thick: f32) {
        let twice = |x: &Bit| {
            let p = b.place(x);
            self.map.get(&Self::key(p)).is_some_and(|l| l.iter().any(|y| self.bars[y.0].along == b.along && (y.1 - p[2]).abs() < thick + 0.1))
        };
        let new: Vec<Vec<Bit>> = b.run.chunk_by(|x, y| twice(x) == twice(y)).filter(|r| r.len() > 3 && !twice(&r[0])).map(<[Bit]>::to_vec).collect();
        new.into_iter().for_each(|run| self.push(Bar { run, ..b }));
    }

    fn key(p: [f32; 3]) -> [i32; 2] {
        [0, 1].map(|c| (p[c] / FINE).round() as i32)
    }

    fn push(&mut self, b: Bar) {
        let id = self.bars.len();
        for x in &b.run {
            let p = b.place(x);
            self.map.entry(Self::key(p)).or_default().push((id, p[2]));
        }
        self.bars.push(b);
    }

    /// `p` çevresinde `r` içindeki çizgiler
    fn around(&self, p: [f32; 3], r: f32) -> impl Iterator<Item = usize> + '_ {
        let (k, n) = (Self::key(p), (r / FINE).ceil() as i32);
        let cells = (-n..=n).flat_map(move |i| (-n..=n).map(move |j| [k[0] + i, k[1] + j]));
        cells.filter_map(|c| self.map.get(&c)).flatten().filter(move |x| (x.1 - p[2]).abs() < 3.0).map(|x| x.0)
    }

    fn covers(&self, p: [f32; 3], r: f32) -> bool {
        !self.map.is_empty() && self.around(p, r).next().is_some()
    }

    /// Yalnız bir desteğe bağlı çizgiler kalır; destek inemeyen yerin üstü boş bırakılır
    fn meshes(self, o: &Support, seeds: &[[f32; 3]], missed: &[[f32; 3]]) -> Vec<[Mesh; 2]> {
        let (mut no, mut yes) = (Sparse::new(o.spacing * 0.8), Sparse::new(o.spacing * 0.8));
        missed.iter().for_each(|&p| no.add(p));
        seeds.iter().for_each(|&p| yes.add(p));
        let mut left = Self::default();
        for b in self.bars {
            for run in b.run.chunk_by(|x, y| {
                let ok = |x: &Bit| !no.near(b.place(x)) || yes.near(b.place(x));
                ok(x) == ok(y)
            }) {
                let p = b.place(&run[0]);
                if run.len() > 3 && (!no.near(p) || yes.near(p)) {
                    left.push(Bar { run: run.to_vec(), ..b });
                }
            }
        }
        // kesişen çizgiler boyunca desteklerden yayılır
        let mut part = vec![usize::MAX; left.bars.len()];
        let mut out: Vec<[Mesh; 2]> = Vec::new();
        for &s in seeds {
            let mut todo: Vec<usize> = left.around(s, (o.roof_gap * 0.6).max(o.tip / 2.0)).collect();
            if todo.iter().all(|&b| part[b] != usize::MAX) {
                continue;
            }
            // aynı yöndeki çizgiler birbirine değmez: iki yön tek adımda birleşir
            let mut two = [Mesh::default(), Mesh::default()];
            while let Some(i) = todo.pop() {
                if std::mem::replace(&mut part[i], out.len()) != usize::MAX {
                    continue;
                }
                let b = &left.bars[i];
                // yuvarlak ölçülerde kenarlar üst üste gelip birleştirmeyi bozmasın: gözle görülmez kaydırma
                let from = two[b.along].vertices.len();
                strip(&mut two[b.along], &b.run, b.along, b.at, FINE, LINE / 2.0);
                let d = [0.0137 + 0.0061 * (i % 5) as f32, 0.0113 + 0.0047 * (i % 7) as f32];
                two[b.along].vertices[from..].iter_mut().for_each(|v| (v[0], v[1]) = (v[0] + d[0], v[1] + d[1]));
                for x in &b.run {
                    let p = b.place(x);
                    let near = left.map.get(&Self::key(p)).into_iter().flatten();
                    todo.extend(near.filter(|y| part[y.0] == usize::MAX && (y.1 - p[2]).abs() < o.roof + 0.5).map(|y| y.0));
                }
            }
            if two.iter().any(|m| !m.faces.is_empty()) {
                out.push(two);
            }
        }
        out
    }
}

/// Bir hattaki duvar parçası
fn strip(out: &mut Mesh, run: &[(i32, f32, f32, f32)], along: usize, at: f32, fine: f32, half: f32) {
    let base = out.vertices.len() as u32;
    // düz giden yerdeki ara örnekler atılır
    let mut keep: Vec<Bit> = vec![run[0]];
    for w in run.windows(3) {
        let bent = |f: fn(&Bit) -> f32| (f(&w[0]) + f(&w[2]) - 2.0 * f(&w[1])).abs() > 0.004;
        if bent(|x| x.1) || bent(|x| x.2) || bent(|x| x.3) {
            keep.push(w[1]);
        }
    }
    keep.push(run[run.len() - 1]);
    let run = &keep[..];
    for &(k, top, bottom, s) in run {
        for (side, z) in [(-half, top - s * half), (half, top + s * half), (half, bottom), (-half, bottom)] {
            let mut p = [0.0, 0.0, z.max(bottom + 0.1).min(top + half)];
            if z == bottom {
                p[2] = bottom;
            }
            (p[along], p[1 - along]) = (k as f32 * fine, at + side);
            out.vertices.push(p);
        }
    }
    // hat Y boyuncaysa halka sırası dışa bakar, X boyuncaysa ters
    let mut tri = |a: u32, b: u32, c: u32| out.faces.push(if along == 1 { [base + a, base + b, base + c] } else { [base + a, base + c, base + b] });
    let n = run.len() as u32;
    for i in 0..n - 1 {
        for j in 0..4 {
            let (a, b) = (i * 4 + j, i * 4 + (j + 1) % 4);
            tri(a, b, b + 4);
            tri(a, b + 4, a + 4);
        }
    }
    let e = (n - 1) * 4;
    tri(0, 2, 1);
    tri(0, 3, 2);
    tri(e, e + 1, e + 2);
    tri(e, e + 2, e + 3);
}

/// Yarı yarıya birleştirir: büyüyen gövdeye tek tek eklemekten çok daha hızlı
fn union(l: &[Mesh]) -> Option<Mesh> {
    match l {
        [] => None,
        [m] => Some(m.clone()),
        _ => {
            let (a, b) = l.split_at(l.len() / 2);
            let (a, b) = rayon::join(|| union(a), || union(b));
            boolean::merge(&a?, &b?).ok()
        }
    }
}

fn both(mut a: Mesh, b: &Mesh) -> Mesh {
    append(&mut a, b);
    a
}

/// Destek gövdesi. `join`: üst üste binen dallar tek kabuk olur
pub fn build(a: &Prepared, o: &Support, join: bool) -> Result<Built, String> {
    let ok = |x: f32, lo: f32, hi: f32| x.is_finite() && x >= lo && x <= hi;
    if !(ok(o.angle, 0.0, 90.0) && ok(o.spacing, 0.8, 100.0) && ok(o.tip, 0.2, 20.0) && ok(o.width, 0.3, 40.0) && ok(o.gap, 0.0, 3.0) && ok(o.roof, 0.0, 10.0) && ok(o.roof_gap, 0.5, 20.0)
        && ok(o.floor, 0.0, 10.0)
        && ok(o.floor_gap, 0.5, 20.0)
        && [o.roof_dist, o.gap_low, o.floor_dist].iter().flatten().all(|&x| ok(x, 0.0, 5.0))
        && ok(o.side, 0.1, 5.0)
        && ok(o.lean, 5.0, 60.0)
        && ok(o.foot, 0.0, 20.0)
        && o.paint.iter().chain(&o.block).flatten().all(|x| x.is_finite()))
        || o.add.iter().chain(&o.skip).flatten().any(|x| !x.is_finite()) {
        return Err("Geçersiz destek ölçüsü".into());
    }
    let mut out = Built::default();
    let meter = crate::cancel::Meter::new();
    let mut groups = if o.auto { hanging(a, o, false, &[]) } else { Vec::new() };
    if !o.paint.is_empty() {
        let more = hanging(a, o, true, &groups);
        groups.extend(more);
    }
    meter.at(0.1);
    let mut all: Vec<Spot> = Vec::new();
    for &p in &o.add {
        let (at, n) = a.surf.closest_normal(p);
        // yukarı bakan yüze destek konmaz
        if n[2] < 0.3 && a.bare(at, o.gap) {
            all.push(o.spot(at, if n[2] < -0.1 { n } else { [n[0], n[1], -0.1] }));
        }
    }
    let roof = Roof::new(a, o, &groups, o.kind != Kind::Wall);
    meter.at(0.2);
    // arayüze değen uç yüzeye değil ona uzanır ve en az bir çizgiyi tutar
    let under = |l: &mut [Spot]| {
        for s in l {
            let r = s.r.max(o.roof_gap * 0.6);
            if roof.covers(s.p, r * 0.7) && !a.beside(&Spot { r, ..*s }) {
                (s.drop, s.r) = (o.roof_drop() + o.roof * 0.5, r);
            }
        }
    };
    let mut seeds: Vec<[f32; 3]> = Vec::new();
    let mut lands: Vec<Land> = Vec::new();
    let mut parts = if o.kind == Kind::Wall {
        let (mut w, rest) = walls(a, o, &groups, &roof, &mut seeds, &mut lands, &mut out);
        all.extend(rest);
        under(&mut all);
        // duvarın yetişmediği yerlere ince direk
        let post = Support { kind: Kind::Pillar, width: o.width.max(1.6), ..o.clone() };
        w.extend(grow(a, &post, &all, &mut lands, &mut out));
        w
    } else {
        let hand = all.len();
        all.extend(spots(a, o, &groups)?);
        // elle eklenen noktanın dibine bir tane daha konmaz
        let (own, auto) = all.split_at(hand);
        let auto = auto.iter().filter(|s| own.iter().all(|h| len(sub(h.p, s.p)) > o.spacing * 0.4));
        let mut all: Vec<Spot> = own.iter().chain(auto).copied().collect();
        under(&mut all);
        grow(a, o, &all, &mut lands, &mut out)
    };
    meter.at(0.5);
    let fused = |p: &[Mesh]| union(p).filter(|u| {
        let s = crate::stats::compute(u);
        s.watertight && s.degenerate_faces == 0
    });
    let mut top = Vec::new();
    if !roof.bars.is_empty() {
        seeds.extend(&out.points);
        top = roof.meshes(o, &seeds, &out.missed);
    }
    if !lands.is_empty() {
        // çizgileri taşıyan ayaklardan başlayarak toplanır, `roof` ile aynı kurallarla
        let like = Support { roof: o.floor, roof_gap: o.floor_gap, ..o.clone() };
        let at: Vec<[f32; 3]> = lands.iter().map(|l| [l.p[0], l.p[1], l.p[2] + o.floor_low() + o.floor]).collect();
        top.extend(Roof::under(a, o, &lands).meshes(&like, &at, &[]));
    }
    if join {
        // olmazsa üst üste binen gövdeler kalır; dilimleyiciler onları da birleştirir
        let ticks = meter.ticks(0.5, 1.0, parts.len());
        let one = |p: Mesh| {
            let u = fused(&repair::split_solids(&p)).unwrap_or(p);
            ticks.tick();
            u
        };
        parts = parts.into_par_iter().map(one).collect();
    }
    // arayüz çizgileri gövdelere girer ama ayrı kapalı gövde kalır: yüzlerce ince çubuğu kaynatmak yavaş ve kırılgan
    parts.extend(top.into_iter().map(|[x, y]| both(x, &y)));
    for p in &parts {
        append(&mut out.mesh, p);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::shapes::{make, Shape};
    use crate::stats::compute;

    fn build(m: &Mesh, o: &Support, join: bool) -> Result<Built, String> {
        super::build(&Prepared::new(m), o, join)
    }

    fn opts(kind: Kind) -> Support {
        Support { kind, angle: 40.0, spacing: 5.0, tip: 1.0, width: if kind == Kind::Wall { 0.8 } else { 3.0 }, gap: 0.2, roof: 0.0, roof_gap: 1.0, roof_dist: None, roof_grid: false, gap_low: None, floor: 0.0, floor_gap: 1.0, floor_dist: None, side: 0.5, lean: 40.0, foot: 1.5, grid: false, critical: false, skip_bridges: false, plate_only: false, auto: true, add: vec![], skip: vec![], paint: vec![], block: vec![], separate: None }
    }

    /// Dört yanı açık masa: 40x30 tabla, ortada 8 mm ayak, 30 mm yükseklik
    fn table() -> Mesh {
        let mut t = make(Shape::Box, [40.0, 30.0, 5.0], 4).unwrap();
        t.translate([0.0, 0.0, 30.0]);
        let leg = make(Shape::Box, [8.0, 8.0, 31.0], 4).unwrap();
        boolean::boolean(&t, &leg, boolean::Kind::Union).unwrap()
    }

    /// Destek modele girmemeli: boşluklu destekte ortak hacim yok
    fn apart(m: &Mesh, s: &Mesh) -> f64 {
        match boolean::boolean(m, s, boolean::Kind::Intersect) {
            Ok(x) => compute(&x).volume,
            Err(e) if e.contains("değmiyor") => 0.0,
            // ölçülemedi
            Err(_) => f64::NAN,
        }
    }

    /// Destek yüzeyinin modele girdiği yerler: (nokta sayısı, en derini mm). Ağ birleştirmeden bağımsız ölçü
    fn dig(a: &Prepared, s: &Mesh) -> (usize, f32, [f32; 3]) {
        let pts = (0..s.faces.len()).map(|f| s.tri(f)).flat_map(|t| [t[0], t[1], [0, 1, 2].map(|k| (t[0][k] + t[1][k] + t[2][k]) / 3.0)]);
        let deep = |p: [f32; 3]| if a.within(p) { len(sub(a.surf.closest(p), p)) } else { 0.0 };
        pts.map(|p| (deep(p), p)).filter(|d| d.0 > 0.05).fold((0, 0.0, [0.0; 3]), |s, d| if d.0 > s.1 { (s.0 + 1, d.0, d.1) } else { (s.0 + 1, s.1, s.2) })
    }

    /// Arayüz: yüzeyin altı sık çizgilerle dolar, havada çizgi kalmaz, model temiz kalır
    #[test]
    fn roof_lines_rest_on_supports() {
        let m = table();
        for kind in [Kind::Tree, Kind::Pillar, Kind::Wall] {
            let o = Support { roof: 0.8, ..opts(kind) };
            let b = build(&m, &o, true).unwrap();
            let s = compute(&b.mesh);
            assert!(s.watertight && s.degenerate_faces == 0, "{kind:?} {s:?}");
            assert_eq!(dig(&Prepared::new(&m), &b.mesh).0, 0, "{kind:?}");
            assert!((b.mesh.aabb().max[2] - 29.8).abs() < 0.02, "{kind:?} {:?}", b.mesh.aabb());
            // masanın altında rastgele bir yerden yukarı bakınca en çok 1,5 mm yanda çizgi var
            let top = Surface::new(&b.mesh);
            let hit = (0..200).filter(|i| {
                let (x, y) = (-18.0 + (i % 20) as f32 * 1.87, 6.0 + (i / 20) as f32 * 0.83);
                len(sub(top.closest([x, y, 29.8]), [x, y, 29.8])) < 0.8
            });
            assert!(hit.count() > 190, "{kind:?}");
            // her kabuk, değdikleri üzerinden tablaya bağlı
            let l: Vec<_> = repair::split_solids(&b.mesh).iter().map(Mesh::aabb).collect();
            let mut held: Vec<bool> = l.iter().map(|b| b.min[2] < 0.01).collect();
            for _ in 0..4 {
                for i in 0..l.len() {
                    held[i] |= (0..l.len()).any(|j| held[j] && (0..3).all(|k| l[i].min[k] < l[j].max[k] && l[i].max[k] > l[j].min[k]));
                }
            }
            assert!(held.iter().all(|x| *x), "{kind:?} havada çizgi");
        }
    }

    #[test]
    fn table_is_held_up() {
        let m = table();
        for kind in [Kind::Tree, Kind::Pillar, Kind::Wall] {
            let b = build(&m, &opts(kind), true).unwrap();
            let s = compute(&b.mesh);
            assert!(s.watertight && s.degenerate_faces == 0, "{kind:?} {s:?}");
            assert!(b.missed.is_empty(), "{kind:?} {:?}", b.missed);
            let bb = b.mesh.aabb();
            assert!(bb.min[2].abs() < 1e-3 && (bb.max[2] - 29.8).abs() < 0.02, "{kind:?} {bb:?}");
            assert!(apart(&m, &b.mesh) < 0.01, "{kind:?} {}", apart(&m, &b.mesh));
            assert_eq!(dig(&Prepared::new(&m), &b.mesh).0, 0, "{kind:?}");
            // her sarkan nokta bir temasa yakın
            if kind != Kind::Wall {
                for (x, y) in [(-19.0, -14.0), (19.0, 14.0), (0.0, 14.0), (12.0, 0.0), (-19.0, 0.0)] {
                    let d = b.points.iter().map(|p| (p[0] - x).hypot(p[1] - y)).fold(f32::MAX, f32::min);
                    assert!(d < 5.5, "{kind:?} {x} {y}: {d}");
                }
            }
        }
    }

    #[test]
    fn tree_uses_less_than_pillars_and_cube_needs_none() {
        let m = table();
        let v = |k| compute(&build(&m, &opts(k), true).unwrap().mesh).volume;
        assert!(v(Kind::Tree) < v(Kind::Pillar));
        let cube = make(Shape::Box, [20.0, 20.0, 20.0], 4).unwrap();
        assert!(build(&cube, &opts(Kind::Tree), false).unwrap().mesh.faces.is_empty());
        // havadaki küpün altı tablaya kadar desteklenir
        let mut up = cube.clone();
        up.translate([0.0, 0.0, 10.0]);
        let b = build(&up, &opts(Kind::Tree), false).unwrap();
        assert!(b.points.len() >= 9 && b.mesh.aabb().min[2].abs() < 1e-3);
    }

    #[test]
    fn shelf_over_shelf() {
        // üst raf alttakinin üstünde: tablaya dolanarak ya da rafa basarak desteklenir
        let mut m = make(Shape::Box, [60.0, 40.0, 4.0], 4).unwrap();
        m.translate([0.0, 0.0, 15.0]);
        let mut top = make(Shape::Box, [60.0, 40.0, 4.0], 4).unwrap();
        top.translate([0.0, 0.0, 40.0]);
        let mut back = make(Shape::Box, [60.0, 4.0, 44.0], 4).unwrap();
        back.translate([0.0, 18.0, 0.0]);
        let u = |a: &Mesh, b: &Mesh| boolean::boolean(a, b, boolean::Kind::Union).unwrap();
        let m = u(&u(&m, &back), &top);
        let b = build(&m, &opts(Kind::Tree), true).unwrap();
        assert!(b.missed.is_empty(), "{:?}", b.missed);
        assert!(compute(&b.mesh).watertight && apart(&m, &b.mesh) < 0.2, "{:?} {}", compute(&b.mesh), apart(&m, &b.mesh));
        // yalnız tabladan istenince rafa basmaz
        let only = Support { plate_only: true, ..opts(Kind::Pillar) };
        let b = build(&m, &only, true).unwrap();
        for s in repair::split_solids(&b.mesh) {
            assert!(s.aabb().min[2].abs() < 1e-3);
        }
    }

    /// Alt arayüz rafın üstüne serilir; üst ve alt boşluklar birbirinden bağımsızdır
    #[test]
    fn floor_and_gaps_are_separate() {
        let mut m = make(Shape::Box, [60.0, 40.0, 4.0], 4).unwrap();
        let mut top = make(Shape::Box, [40.0, 30.0, 4.0], 4).unwrap();
        top.translate([0.0, 0.0, 24.0]);
        let mut back = make(Shape::Box, [30.0, 4.0, 26.0], 4).unwrap();
        back.translate([0.0, 17.0, 0.0]);
        let u = |a: &Mesh, b: &Mesh| boolean::boolean(a, b, boolean::Kind::Union).unwrap();
        m = u(&u(&m, &back), &top);
        for kind in [Kind::Tree, Kind::Pillar, Kind::Wall] {
            let o = Support { roof: 0.6, roof_dist: Some(0.1), gap: 0.3, floor: 0.6, floor_dist: Some(0.25), gap_low: Some(0.4), ..opts(kind) };
            let b = build(&m, &o, true).unwrap();
            let s = compute(&b.mesh);
            assert!(s.watertight && s.degenerate_faces == 0, "{kind:?} {s:?}");
            let deep = dig(&Prepared::new(&m), &b.mesh);
            assert_eq!(deep.0, 0, "{kind:?} {deep:?}");
            // üst arayüz tavana 0,1 mm; alt arayüz rafa 0,25 mm; hepsi raftan başlar
            let inside: Vec<_> = b.mesh.vertices.iter().filter(|v| v[0].abs() < 29.0 && v[1].abs() < 19.0).map(|v| v[2]).collect();
            // uzun arayüz çizgisinin köşeleri kenardadır: üst sınır bütün destekten
            let (lo, hi) = (inside.iter().copied().fold(f32::MAX, f32::min), b.mesh.aabb().max[2]);
            assert!((hi - 23.9).abs() < 0.02 && (lo - 4.25).abs() < 0.02, "{kind:?} {lo} {hi}");
            // arayüz yokken gövdenin kendi boşlukları
            let b = build(&m, &Support { roof: 0.0, floor: 0.0, ..o }, true).unwrap();
            let inside: Vec<_> = b.mesh.vertices.iter().filter(|v| v[0].abs() < 29.0 && v[1].abs() < 19.0).map(|v| v[2]).collect();
            // uzun arayüz çizgisinin köşeleri kenardadır: üst sınır bütün destekten
            let (lo, hi) = (inside.iter().copied().fold(f32::MAX, f32::min), b.mesh.aabb().max[2]);
            assert!((hi - 23.7).abs() < 0.02 && (lo - 4.4).abs() < 0.02, "{kind:?} {lo} {hi}");
        }
    }

    #[test]
    fn bridges_and_small_ledges_can_be_left_out() {
        let u = |a: &Mesh, b: &Mesh| boolean::boolean(a, b, boolean::Kind::Union).unwrap();
        let slab = |s: [f32; 3], at: [f32; 3]| {
            let mut m = make(Shape::Box, s, 4).unwrap();
            m.translate(at);
            m
        };
        // 8 mm açıklıklı köprü
        let gate = |w: f32| u(&u(&slab([w + 10.0, 20.0, 4.0], [0.0, 0.0, 20.0]), &slab([5.0, 20.0, 21.0], [-(w + 5.0) / 2.0, 0.0, 0.0])), &slab([5.0, 20.0, 21.0], [(w + 5.0) / 2.0, 0.0, 0.0]));
        for kind in [Kind::Tree, Kind::Wall] {
            let count = |m: &Mesh, o: Support| build(m, &o, false).unwrap().points.len();
            let o = Support { skip_bridges: true, spacing: 3.0, ..opts(kind) };
            assert!(count(&gate(8.0), Support { skip_bridges: false, ..o.clone() }) > 2, "{kind:?}");
            assert_eq!(count(&gate(8.0), o.clone()), 0, "{kind:?}");
            assert!(count(&gate(24.0), o) > 5, "{kind:?}");
        }
        // 3 mm çıkıntı kritik değil, geniş masa ve havada duran küp kritik
        let step = u(&slab([20.0, 20.0, 30.0], [0.0; 3]), &slab([26.0, 26.0, 4.0], [0.0, 0.0, 20.0]));
        let o = Support { critical: true, ..opts(Kind::Tree) };
        assert_eq!(build(&step, &o, false).unwrap().points.len(), 0);
        assert!(!build(&step, &opts(Kind::Tree), false).unwrap().points.is_empty());
        assert!(!build(&table(), &o, false).unwrap().points.is_empty());
        assert!(!build(&slab([3.0; 3], [0.0, 0.0, 10.0]), &o, false).unwrap().points.is_empty());
    }

    /// Yeni ayarların uçları: dar yan boşluk, az yatan dal, taban yok, ızgara
    #[test]
    fn option_limits_hold() {
        let m = table();
        for kind in [Kind::Tree, Kind::Pillar, Kind::Wall] {
            for o in [
                Support { side: 0.2, lean: 15.0, foot: 0.0, ..opts(kind) },
                Support { side: 1.5, lean: 45.0, foot: 6.0, grid: true, roof: 0.6, roof_grid: true, ..opts(kind) },
            ] {
                let b = build(&m, &o, true).unwrap();
                let s = compute(&b.mesh);
                assert!(s.watertight && !b.points.is_empty() && b.missed.is_empty(), "{kind:?} {s:?} {:?}", b.missed);
                assert_eq!(dig(&Prepared::new(&m), &b.mesh).0, 0, "{kind:?}");
            }
        }
    }

    #[test]
    fn hand_picked_points() {
        let m = table();
        let none = Support { auto: false, add: vec![[15.0, 10.0, 30.0]], ..opts(Kind::Pillar) };
        let b = build(&m, &none, true).unwrap();
        assert_eq!((b.points.len(), compute(&b.mesh).shells), (1, 1));
        let all = build(&m, &opts(Kind::Tree), false).unwrap();
        let gone = all.points[3];
        let less = build(&m, &Support { skip: vec![gone], ..opts(Kind::Tree) }, false).unwrap();
        assert!(less.points.iter().all(|p| len(sub(*p, gone)) > 2.5));
        // fırça: yalnız boyanan yer ya da engellenen yer dışındaki her yer; tavan iki büyük üçgen olsa da
        let dab = [15.0, 10.0, 30.0, 6.0];
        let far = |p: &[f32; 3]| (p[0] - 15.0).hypot(p[1] - 10.0);
        for kind in [Kind::Tree, Kind::Pillar, Kind::Wall] {
            let hand = build(&m, &Support { auto: false, paint: vec![dab], ..opts(kind) }, true).unwrap();
            assert!(!hand.points.is_empty() && hand.points.iter().all(|p| far(p) < 6.6), "{kind:?}");
            let not = build(&m, &Support { block: vec![dab], ..opts(kind) }, true).unwrap();
            assert!(not.points.len() > 5 && not.points.iter().all(|p| far(p) > 5.4), "{kind:?}");
        }
        // boyanmış yer otomatikle üst üste binmez
        assert_eq!(build(&m, &Support { paint: vec![dab], ..opts(Kind::Tree) }, false).unwrap().points.len(), all.points.len());
    }

    /// `SUPPORT_FILES=a;b [SUPPORT_OUT=klasör] cargo test --release -p mesh-core support_files -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn support_files() {
        for file in std::env::var("SUPPORT_FILES").unwrap().split(';') {
            let path = std::path::Path::new(file);
            let mut m = crate::io::load(path).unwrap();
            crate::ops::transform::place(&mut m);
            let t = std::time::Instant::now();
            let ready = Prepared::new(&m);
            println!("hazırlık {:.2} sn", t.elapsed().as_secs_f32());
            let space = std::env::var("SUPPORT_SPACING").map_or(5.0, |x| x.parse().unwrap());
            for kind in [Kind::Tree, Kind::Pillar, Kind::Wall] {
                let roof = std::env::var("SUPPORT_ROOF").map_or(0.0, |x| x.parse().unwrap());
                let opts = |k| Support { spacing: space, roof, ..opts(k) };
                let t = std::time::Instant::now();
                let raw = super::build(&ready, &opts(kind), false).unwrap();
                let t1 = t.elapsed().as_secs_f32();
                let b = super::build(&ready, &opts(kind), true).unwrap();
                let s = compute(&b.mesh);
                println!(
                    "{file} {kind:?}: {:.2} sn, birleşik {:.2} sn; {} temas, {} yetişilemedi; {} yüz, {} parça, kapalı {}, {:.1} cm³, modele giren {:?}",
                    t1,
                    t.elapsed().as_secs_f32() - t1,
                    b.points.len(),
                    b.missed.len(),
                    b.mesh.faces.len(),
                    s.shells,
                    s.watertight,
                    s.volume / 1000.0,
                    dig(&ready, &raw.mesh)
                );
                for p in b.missed.iter().step_by(1 + b.missed.len() / 6) {
                    println!("   yetişilemedi {p:.1?}, altı {:.2}, uzaklık {:.2}", ready.surf.enter([p[0], p[1], p[2] - 0.05], [0.0, 0.0, -1.0]), ready.field.at([p[0], p[1], p[2] - 0.5]));
                }
                if let Ok(d) = std::env::var("SUPPORT_OUT") {
                    let mut x = m.clone();
                    x.colors = None;
                    x.face_colors = Some(vec![[190, 190, 195, 255]; x.faces.len()]);
                    let mut y = b.mesh.clone();
                    y.face_colors = Some(vec![[240, 140, 40, 255]; y.faces.len()]);
                    append(&mut x, &y);
                    let name = format!("{}-{kind:?}.ply", path.file_stem().unwrap().to_string_lossy());
                    crate::io::save(&x, &std::path::Path::new(&d).join(name), crate::io::Format::Ply, &Default::default()).unwrap();
                }
            }
        }
    }
}
