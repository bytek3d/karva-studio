//! Yüzeye desen işleme: gri tonlu karo (hazır desen ya da SVG, arayüzde çizilir) yüzeye kabartılır ya da oyulur.
//! Döşeme kuralı arayüzdeki önizleme gölgelendiricisiyle (scene.ts `PATTERN_GLSL`) aynıdır.

use super::refine::split_where;
use crate::mesh::{cross, dot, len, normalize, sub, Mesh, Rgba};
use crate::stats::edge_key;
use crate::topo::{neighbors, Surface, NONE};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

const MAX_FACES: usize = 5_000_000;
/// Bu açıdan (derece) keskin kenarlar "keskin kenarları koru"da yerinde kalır
const SHARP: f32 = 35.0;

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Mapping {
    /// altı yönden; yüzeyin baktığı yöne göre karışır
    Box,
    /// dik eksen çevresine sarılır; üst ve alt yüz düz kaplanır
    Cylinder { center: [f32; 2], radius: f32 },
    /// Dik eksen çevresine yüzey boyunca ölçülerek sarılır: köşelerde bölünmez, köşeli gövdede de çekilmez.
    /// `around`: -π..π açı düğümlerinde, `along`: z0..z1 yükseklik düğümlerinde alınan yol (mm)
    Wrap { center: [f32; 2], around: Vec<f32>, along: Vec<f32>, z0: f32, z1: f32 },
    /// `normal` yönünden tek izdüşüm
    Flat { normal: [f32; 3] },
}

#[derive(Serialize, Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Pattern {
    /// karo: satırlar yukarıdan aşağı, 255 en yüksek
    pub width: usize,
    pub height: usize,
    pub data: Vec<u8>,
    /// karonun eni ve karolar arası boşluk (mm)
    pub size: f32,
    pub gap: f32,
    /// derece
    pub angle: f32,
    pub shift: [f32; 2],
    /// tek sıralar yarım karo kayar
    pub stagger: bool,
    /// mm; eksi değer oyar, 0 yalnız boyar
    pub depth: f32,
    /// desen kenarındaki üçgen boyu (mm)
    pub detail: f32,
    pub mapping: Mapping,
    /// X, Y, Z yönüne bakan yüzeylerde desen çeyrek tur döner (yatay / dikey seçimi)
    #[serde(default)]
    pub turn: [bool; 3],
    /// mm; alanın yuvarlak yüzeyden geçen sınırında desen bu mesafede eriyerek başlar
    #[serde(default)]
    pub soften: f32,
    pub keep_edges: bool,
    /// tablaya oturan yüz düz kalsın
    pub skip_base: bool,
    /// yüzey temizliği: iğne üçgenli alan önce düzgün örülür, işlendikten sonra fazla üçgenler atılır
    #[serde(default)]
    pub clean: bool,
    /// verilirse desenin yüksek yerleri boyanır
    #[serde(default)]
    pub color: Option<Rgba>,
}

/// Eşit aralıklı çizelgeden ara değer; `t` 0..1
fn lookup(table: &[f32], t: f32) -> f32 {
    let x = t.clamp(0.0, 1.0) * (table.len() - 1) as f32;
    let i = (x as usize).min(table.len() - 2);
    table[i] + (table[i + 1] - table[i]) * (x - i as f32)
}

/// Düz izdüşümün yatay ve dikey yönü: yan yüzde dikey yön yukarıdır
fn frame(n: [f32; 3]) -> ([f32; 3], [f32; 3]) {
    if n[2].abs() > 0.9 {
        return ([n[2].signum(), 0., 0.], [0., 1., 0.]);
    }
    let u = normalize(cross([0., 0., 1.], n));
    (u, cross(n, u))
}

impl Pattern {
    fn check(&self) -> Result<(), String> {
        let nums = [self.size, self.gap, self.angle, self.shift[0], self.shift[1], self.depth, self.detail, self.soften];
        if self.width == 0 || self.height == 0 || self.data.len() != self.width * self.height || nums.iter().any(|x| !x.is_finite()) {
            return Err("Geçersiz desen".into());
        }
        if self.size < 0.1 || self.gap < 0.0 || self.detail < 0.02 || self.depth.abs() > 100.0 {
            return Err("Desen ölçüleri geçersiz".into());
        }
        if let Mapping::Wrap { center, around, along, z0, z1 } = &self.mapping {
            let ok = |t: &[f32]| (2..=4096).contains(&t.len()) && t.iter().all(|x| x.is_finite());
            if !ok(around) || !ok(along) || !(z1 > z0) || !(center[0] + center[1] + z0 + z1).is_finite() {
                return Err("Geçersiz desen".into());
            }
        }
        if self.depth == 0.0 && self.color.is_none() {
            return Err("Derinlik 0 olamaz".into());
        }
        Ok(())
    }

    /// Basamakları üçgen boyunca yayılan karo: daha dik geçiş ağda testere dişi olur
    fn smoothed(&self) -> Pattern {
        let (w, h) = (self.width, self.height);
        let r = (self.detail / self.size * w as f32) as i64;
        let mut p = self.clone();
        if r < 1 || r as usize * 4 > w.min(h) {
            return p;
        }
        let mut src: Vec<f32> = self.data.iter().map(|&x| x as f32).collect();
        // yatay ve dikey ikişer kez kutu ortalaması
        for pass in 0..4 {
            let (len, step, next, lines) = if pass % 2 == 0 { (w, 1, w, h) } else { (h, w, 1, w) };
            let mut out = vec![0.0f32; src.len()];
            for l in 0..lines {
                let at = |i: i64| {
                    let i = if self.gap > 0.0 { i.clamp(0, len as i64 - 1) } else { i.rem_euclid(len as i64) };
                    src[l * next + i as usize * step]
                };
                let mut sum: f32 = (-r..=r).map(at).sum();
                for i in 0..len as i64 {
                    out[l * next + i as usize * step] = sum / (2 * r + 1) as f32;
                    sum += at(i + r + 1) - at(i - r);
                }
            }
            src = out;
        }
        p.data = src.iter().map(|x| x.round().clamp(0.0, 255.0) as u8).collect();
        p
    }

    /// Yüzeydeki (u, v) mm noktasında yükseklik, 0..1
    fn tile(&self, u: f32, v: f32) -> f32 {
        let (s, c) = self.angle.to_radians().sin_cos();
        let (mut x, y) = (u * c + v * s + self.shift[0], v * c - u * s + self.shift[1]);
        let (w, h) = (self.size, self.size * self.height as f32 / self.width as f32);
        let (cw, ch) = (w + self.gap, h + self.gap);
        let row = (y / ch).floor();
        if self.stagger && row.rem_euclid(2.0) >= 1.0 {
            x += cw * 0.5;
        }
        let (fx, fy) = (x.rem_euclid(cw), y - row * ch);
        if fx > w || fy > h {
            return 0.0;
        }
        let (px, py) = (fx / w * self.width as f32 - 0.5, (1.0 - fy / h) * self.height as f32 - 0.5);
        let (ix, iy) = (px.floor(), py.floor());
        let at = |i: f32, j: f32| {
            let wrap = |i: f32, n: usize| if self.gap > 0.0 { i.clamp(0.0, n as f32 - 1.0) as usize } else { (i as i64).rem_euclid(n as i64) as usize };
            self.data[wrap(j, self.height) * self.width + wrap(i, self.width)] as f32 / 255.0
        };
        let (tx, ty) = (px - ix, py - iy);
        let mix = |a: f32, b: f32, t: f32| a + (b - a) * t;
        mix(mix(at(ix, iy), at(ix + 1.0, iy), tx), mix(at(ix, iy + 1.0), at(ix + 1.0, iy + 1.0), tx), ty)
    }

    /// `p` noktasında, `n` yönüne bakan yüzeyde yükseklik
    fn at(&self, p: [f32; 3], n: [f32; 3]) -> f32 {
        let tile = |k: usize, u: f32, v: f32| if self.turn[k] { self.tile(v, -u) } else { self.tile(u, v) };
        let flat = |n: [f32; 3]| {
            let (u, v) = frame(n);
            let k = if n[2].abs() > 0.9 { 2 } else { (n[0].abs() <= n[1].abs()) as usize };
            tile(k, dot(p, u), dot(p, v))
        };
        match &self.mapping {
            Mapping::Flat { normal } => flat(normalize(*normal)),
            Mapping::Wrap { center, around, along, z0, z1 } if n[2].abs() < 0.9 => {
                let a = (p[1] - center[1]).atan2(p[0] - center[0]) / std::f32::consts::TAU + 0.5;
                tile(0, lookup(around, a), lookup(along, (p[2] - z0) / (z1 - z0)))
            }
            Mapping::Wrap { .. } => flat([0., 0., n[2].signum()]),
            Mapping::Cylinder { center, radius } if n[2].abs() < 0.75 => tile(0, (p[1] - center[1]).atan2(p[0] - center[0]) * *radius, p[2]),
            Mapping::Cylinder { .. } => flat([0., 0., n[2].signum()]),
            Mapping::Box => {
                let w = n.map(|x| x.abs().powi(6));
                let sum: f32 = w.iter().sum();
                (0..3)
                    .filter(|&k| w[k] > sum * 0.02)
                    .map(|k| {
                        let mut a = [0.0; 3];
                        a[k] = n[k].signum();
                        (flat(a) * w[k], w[k])
                    })
                    .fold((0.0, 0.0), |s, x| (s.0 + x.0, s.1 + x.1))
                    .pipe(|(h, w)| if w > 0.0 { h / w } else { 0.0 })
            }
        }
    }
}

trait Pipe: Sized {
    fn pipe<R>(self, f: impl FnOnce(Self) -> R) -> R {
        f(self)
    }
}
impl Pipe for (f32, f32) {}

/// Üçgen içi yoklama noktaları (kenar ağırlıkları)
const PROBES: [[f32; 3]; 13] = [
    [0.5, 0.5, 0.0], [0.0, 0.5, 0.5], [0.5, 0.0, 0.5], [0.75, 0.25, 0.0], [0.25, 0.75, 0.0], [0.0, 0.75, 0.25], [0.0, 0.25, 0.75],
    [0.75, 0.0, 0.25], [0.25, 0.0, 0.75], [0.34, 0.33, 0.33], [0.6, 0.2, 0.2], [0.2, 0.6, 0.2], [0.2, 0.2, 0.6],
];

/// Deseni `sel` yüzlerine (boşsa hepsine) işler. Alanın sınırı yerinde kalır, ağ kapalı kalır.
/// Sonuç sığmazsa ayrıntı sığana dek kabalaşır; kullanılan ayrıntıyı (mm) döndürür.
pub fn apply(m: &mut Mesh, sel: &[u32], p: &Pattern) -> Result<f32, String> {
    // kabartma yüzün yönüne göredir: içi dışına dönük ya da düğümlü dosyada içeri gitmesin
    if sel.is_empty() && super::untangle::tangled(m) > 0 {
        super::repair::auto_repair(m);
    }
    super::repair::face_outward(m);
    apply_within(m, sel, p, MAX_FACES)
}

fn apply_within(m: &mut Mesh, sel: &[u32], p: &Pattern, limit: usize) -> Result<f32, String> {
    p.check()?;
    let mut p = p.clone();
    let meter = crate::cancel::Meter::new();
    let even = if p.clean { meter.span(0.0, 0.3, || even_out(m, sel, &p, limit)) } else { None };
    // yeniden örülen alanda yalnız özgün modelde de keskin olan kenar keskin sayılır: örme kırışığı desende oyuk açmasın
    let real = (even.is_some() && p.keep_edges).then(|| {
        let mut on = vec![sel.is_empty(); m.faces.len()];
        sel.iter().for_each(|&f| on[f as usize] = true);
        creases(m, &on, &neighbors(&m.faces), 0.0).into_iter().map(|(a, b)| [m.vertices[a as usize], m.vertices[b as usize]]).collect::<Vec<_>>()
    });
    let real = real.map(|l| (!l.is_empty()).then(|| Surface::lines(l.into_iter())));
    let (m_in, sel) = even.as_ref().map_or((&*m, sel), |(a, s)| (a, s.as_slice()));
    // model zaten sınırdaysa yine de işlenecek yer kalsın
    let limit = limit.max(m_in.faces.len() + limit / 5);
    for i in 0..10 {
        meter.at(0.3 + 0.03 * i as f32);
        let mut out = m_in.clone();
        let q = if p.clean { p.smoothed() } else { p.clone() };
        if let Some(done) = emboss(&mut out, sel, &q, limit, real.as_ref().map(|r| r.as_ref()))? {
            meter.at(0.7);
            if p.clean {
                super::decimate::tidy(&mut out, &done, (p.depth.abs() * 0.03).clamp(0.003, 0.015));
            }
            *m = out;
            return Ok(p.detail);
        }
        p.detail *= 1.4;
    }
    Err("Sonuç çok büyük olur: desen boyunu büyütün ya da önce modeli sadeleştirin".into())
}

/// CAD'den çıkan uzun iğne üçgenler bölününce yine iğne kalır: desen kenarı tırtıklanır, üçgen sayısı şişer.
/// Alanda bunlar çoksa alan önce düzgün üçgenlerle yeniden örülür. Dönen: yeni ağ ve seçili yüzleri
fn even_out(m: &Mesh, sel: &[u32], p: &Pattern, limit: usize) -> Option<(Mesh, Vec<u32>)> {
    let all: Vec<u32> = if sel.is_empty() { (0..m.faces.len() as u32).collect() } else { sel.to_vec() };
    if all.iter().any(|&f| f as usize >= m.faces.len()) {
        return None;
    }
    // (alan, desenden uzun ve yüksekliği enine göre çok az olanların alanı)
    let (area, thin) = all
        .par_iter()
        .map(|&f| {
            let t = m.tri(f as usize);
            let e = (0..3).map(|k| len(sub(t[(k + 1) % 3], t[k]))).fold(0.0, f32::max);
            let a = len(cross(sub(t[1], t[0]), sub(t[2], t[0]))) as f64 / 2.0;
            // yüksekliği ayrıntıdan çok büyük olan üçgen bölünürken kendiliğinden düzelir
            let h = 2.0 * a as f32 / e.max(1e-12);
            (a, if e > p.detail * 2.0 && h < e * 0.2 && h < p.detail * 4.0 { a } else { 0.0 })
        })
        .reduce(|| (0.0, 0.0), |x, y| (x.0 + y.0, x.1 + y.1));
    if thin < area * 0.05 {
        return None;
    }
    // desen payı kalsın diye en çok sınırın dörtte biri kadar üçgen
    let edge = (p.detail * 2.5).max((area / 0.433 / (limit as f64 / 4.0)).sqrt() as f32);
    let mut out = m.clone();
    let on = super::remesh::remesh_tracked(&mut out, edge, &all, 6).ok()?;
    let sel = (0..on.len() as u32).filter(|&f| on[f as usize]).collect();
    Some((out, sel))
}

/// Alanın içindeki keskin kenarlar. Tek tük yamuk üçgenin doğurduğu, `min` mm'den kısa parçalar sayılmaz:
/// yoksa düzgün yüzeyin ortasında desen söner ve oyuk gibi görünür.
fn creases(m: &Mesh, on: &[bool], nb: &[[u32; 3]], min: f32) -> Vec<(u32, u32)> {
    let limit = SHARP.to_radians().cos();
    // yüksekliği yuvarlama payına yakın üçgenin yönü rastgeledir
    let sure = |f: usize| {
        let t = m.tri(f);
        let e = (0..3).map(|k| len(sub(t[(k + 1) % 3], t[k]))).fold(0.0, f32::max);
        len(cross(sub(t[1], t[0]), sub(t[2], t[0]))) > e * 0.002
    };
    let mut edges: Vec<(u32, u32)> = (0..m.faces.len())
        .into_par_iter()
        .flat_map_iter(|f| {
            (0..3).filter_map(move |k| {
                let g = nb[f][k] as usize;
                let hit = on[f] && nb[f][k] != NONE && f < g && on[g] && dot(m.face_normal(f), m.face_normal(g)) < limit && sure(f) && sure(g);
                hit.then(|| edge_key(m.faces[f][k], m.faces[f][(k + 1) % 3]))
            })
        })
        .collect();
    // birbirine değen kenarlar tek çizgidir; boyu, kapladığı kutunun köşegeni
    let mut root: Vec<u32> = (0..m.vertices.len() as u32).collect();
    fn find(r: &mut [u32], mut x: u32) -> u32 {
        while r[x as usize] != x {
            r[x as usize] = r[r[x as usize] as usize];
            x = r[x as usize];
        }
        x
    }
    for &(a, b) in &edges {
        let (a, b) = (find(&mut root, a), find(&mut root, b));
        root[a as usize] = b;
    }
    let mut span: std::collections::HashMap<u32, ([f32; 3], [f32; 3])> = Default::default();
    for &(a, b) in &edges {
        let r = find(&mut root, a);
        let s = span.entry(r).or_insert(([f32::MAX; 3], [f32::MIN; 3]));
        for v in [a, b] {
            let p = m.vertices[v as usize];
            for k in 0..3 {
                s.0[k] = s.0[k].min(p[k]);
                s.1[k] = s.1[k].max(p[k]);
            }
        }
    }
    edges.retain(|&(a, _)| {
        let s = span[&find(&mut root, a)];
        len(sub(s.1, s.0)) >= min
    });
    edges
}

/// `real`: verilirse özgün modelin keskin kenarları (yoksa None); bunlara değmeyen kenar keskin sayılmaz.
/// İşlenen yüzleri verir. `None`: üçgen sayısı `limit`i aştı, ağ yarım kaldı
fn emboss(m: &mut Mesh, sel: &[u32], p: &Pattern, limit_faces: usize, real: Option<Option<&Surface>>) -> Result<Option<Vec<u32>>, String> {
    let mut on = vec![sel.is_empty(); m.faces.len()];
    for &f in sel {
        *on.get_mut(f as usize).ok_or("Geçersiz yüz")? = true;
    }
    if p.skip_base {
        let z = m.aabb().min[2] + 0.02;
        for f in 0..m.faces.len() {
            if on[f] && m.tri(f).iter().all(|v| v[2] < z) && m.face_normal(f)[2] < -0.9 {
                on[f] = false;
            }
        }
    }
    if !on.contains(&true) {
        return Err("Desen işlenecek yüzey yok".into());
    }
    // yerinde kalan kenarlar: alan sınırı ve istenirse keskin kenarlar
    let mut fixed = vec![false; m.vertices.len()];
    let mut lines: HashSet<(u32, u32)> = HashSet::new();
    let nb = neighbors(&m.faces);
    for f in 0..m.faces.len() {
        for k in 0..3 {
            if on[f] && nb[f][k] != NONE && !on[nb[f][k] as usize] {
                lines.insert(edge_key(m.faces[f][k], m.faces[f][(k + 1) % 3]));
            }
        }
    }
    if p.keep_edges {
        let near = |v: u32| real.is_none_or(|r| r.is_some_and(|s| { let q = m.vertices[v as usize]; len(sub(s.closest(q), q)) < p.detail * 0.5 }));
        lines.extend(creases(m, &on, &nb, p.detail * 8.0).into_iter().filter(|&(a, b)| near(a) && near(b)));
    }
    for &(a, b) in &lines {
        fixed[a as usize] = true;
        fixed[b as usize] = true;
    }
    // alana yalnız köşesiyle değen yüzler de oynamasın
    for (f, t) in m.faces.iter().enumerate() {
        if !on[f] {
            t.iter().for_each(|&v| fixed[v as usize] = true);
        }
    }
    // desen yerinde kalan kenarlara doğru söner: yoksa kenar boyunca tırtıklı biter
    let border = (!lines.is_empty()).then(|| Surface::lines(lines.iter().map(|&(a, b)| [m.vertices[a as usize], m.vertices[b as usize]])));
    let fade = p.detail * 2.0;
    let soft = if p.soften > 0.0 { super::sides::soft_border(m, &on) } else { None };
    let blend = |q: [f32; 3]| match &soft {
        Some(b) => {
            let x = (len(sub(b.closest(q), q)) / p.soften).min(1.0);
            x * x * (3.0 - 2.0 * x)
        }
        None => 1.0,
    };
    let level = |q: [f32; 3], n: [f32; 3]| {
        let mut h = p.at(q, n);
        if h > 0.0 {
            h *= blend(q);
        }
        match &border {
            Some(b) if h > 0.0 => h * (len(sub(b.closest(q), q)) / fade).min(1.0),
            _ => h,
        }
    };
    let coarse = (p.detail * 4.0).min(p.size * 0.25).max(p.detail);
    let gain = p.depth.abs().max(if p.color.is_some() { 1.0 } else { 0.0 });
    let fixed = std::sync::RwLock::new(fixed);
    let split = split_where(
        m,
        limit_faces,
        |m, f, from| {
            if !on[from] {
                return None;
            }
            let t = m.tri(f);
            let e = [0, 1, 2].map(|k| len(sub(t[(k + 1) % 3], t[k])));
            let k = (0..3).fold(0, |b, k| if e[k] > e[b] { k } else { b });
            if e[k] <= p.detail {
                return None;
            }
            if e[k] > coarse {
                return Some(k);
            }
            let n = m.face_normal(f);
            let h = {
                let fixed = fixed.read().unwrap();
                [0, 1, 2].map(|i| if fixed[m.faces[f][i] as usize] { 0.0 } else { level(t[i], n) })
            };
            PROBES
                .iter()
                .any(|w| {
                    let q = [0, 1, 2].map(|i| t[0][i] * w[0] + t[1][i] * w[1] + t[2][i] * w[2]);
                    (level(q, n) - h[0] * w[0] - h[1] * w[1] - h[2] * w[2]).abs() * gain > 0.04
                })
                .then_some(k)
        },
        |m, mid| {
            let mut fixed = fixed.write().unwrap();
            fixed.resize(m.vertices.len(), false);
            for (&(a, b), &x) in mid {
                if lines.remove(&(a, b)) {
                    lines.insert(edge_key(a, x));
                    lines.insert(edge_key(x, b));
                    fixed[x as usize] = true;
                }
            }
        },
    );
    let Ok(origin) = split else { return Ok(None) };
    let fixed = fixed.into_inner().unwrap();
    if let Some(c) = p.color {
        let hit: Vec<bool> = (0..m.faces.len())
            .into_par_iter()
            .map(|f| {
                let t = m.tri(f);
                let c = [0, 1, 2].map(|i| (t[0][i] + t[1][i] + t[2][i]) / 3.0);
                on[origin[f] as usize] && p.at(c, m.face_normal(f)) > 0.5 && blend(c) > 0.5
            })
            .collect();
        for (x, _) in m.to_face_colors().iter_mut().zip(hit).filter(|x| x.1) {
            *x = c;
        }
    }
    if p.depth != 0.0 {
        let mut free = vec![false; m.vertices.len()];
        for (f, t) in m.faces.iter().enumerate() {
            if on[origin[f] as usize] {
                t.iter().for_each(|&v| free[v as usize] = !fixed[v as usize]);
            }
        }
        let n = m.vertex_normals();
        m.vertices.par_iter_mut().enumerate().filter(|(i, _)| free[*i]).for_each(|(i, v)| {
            let d = level(*v, n[i]) * p.depth;
            *v = [0, 1, 2].map(|k| v[k] + n[i][k] * d);
        });
    }
    Ok(Some((0..m.faces.len() as u32).filter(|&f| on[origin[f as usize] as usize]).collect()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::shapes::{make, Shape};
    use crate::stats::compute;

    /// sağ yarısı yüksek 8×8 karo
    fn half() -> Pattern {
        Pattern {
            width: 8,
            height: 8,
            data: (0..64).map(|i| if i % 8 >= 4 { 255 } else { 0 }).collect(),
            size: 4.0,
            gap: 0.0,
            angle: 0.0,
            shift: [0.0; 2],
            stagger: false,
            depth: 1.0,
            detail: 0.3,
            mapping: Mapping::Box,
            turn: [false; 3],
            soften: 0.0,
            keep_edges: true,
            skip_base: true,
            clean: true,
            color: None,
        }
    }

    #[test]
    fn emboss_and_engrave_whole_box() {
        let cube = make(Shape::Box, [20.0; 3], 4).unwrap();
        for depth in [1.0, -1.0] {
            let mut m = cube.clone();
            apply(&mut m, &[], &Pattern { depth, ..half() }).unwrap();
            let s = compute(&m);
            assert!(s.watertight && s.flipped_edges == 0);
            // beş yüzün yarısı, 1 mm; kenarlarda biraz eksik
            let d = (s.volume - 8000.0) * depth as f64;
            assert!((800.0..1050.0).contains(&d), "{d}");
            assert!((s.aabb.min[2]).abs() < 1e-5);
        }
    }

    #[test]
    fn inside_out_model_still_grows() {
        let mut m = make(Shape::Box, [20.0; 3], 4).unwrap();
        crate::ops::repair::flip_all(&mut m);
        apply(&mut m, &[], &Pattern { depth: 1.0, ..half() }).unwrap();
        assert!(compute(&m).volume > 8800.0);
    }

    #[test]
    fn selection_border_stays_and_color_needs_no_depth() {
        let cube = make(Shape::Box, [20.0; 3], 4).unwrap();
        let top: Vec<u32> = (0..12).filter(|&f| cube.face_normal(f as usize)[2] > 0.9).collect();
        let mut m = cube.clone();
        apply(&mut m, &top, &half()).unwrap();
        let s = compute(&m);
        assert!(s.watertight);
        assert!((s.aabb.max[2] - 21.0).abs() < 0.01 && (s.aabb.max[0] - 10.0).abs() < 1e-4);
        let mut m = cube.clone();
        apply(&mut m, &top, &Pattern { depth: 0.0, color: Some([1, 2, 3, 255]), ..half() }).unwrap();
        assert!((compute(&m).volume - 8000.0).abs() < 0.1);
        let painted: f32 = (0..m.faces.len()).filter(|&f| m.face_colors.as_ref().unwrap()[f] == [1, 2, 3, 255]).map(|f| { let t = m.tri(f); len(cross(sub(t[1], t[0]), sub(t[2], t[0]))) / 2.0 }).sum();
        assert!((painted - 200.0).abs() < 25.0, "{painted}");
        assert!(apply(&mut cube.clone(), &top, &Pattern { depth: 0.0, ..half() }).is_err());
    }

    #[test]
    fn soften_fades_toward_round_border() {
        let ball = make(Shape::Sphere, [40.0; 3], 64).unwrap();
        let front = crate::ops::sides::sides(&ball, &[[0.0, -1.0, 0.0]], 45.0, true);
        let full = Pattern { width: 1, height: 1, data: vec![255], ..half() };
        let grow = |soften: f32| {
            let mut m = ball.clone();
            apply(&mut m, &front, &Pattern { soften, ..full.clone() }).unwrap();
            let s = compute(&m);
            assert!(s.watertight);
            // ortası tam yükseklikte kalır
            assert!((s.aabb.min[1] - ball.aabb().min[1] + 1.0).abs() < 0.05);
            s.volume - compute(&ball).volume
        };
        let (hard, soft) = (grow(0.0), grow(5.0));
        assert!(soft < hard * 0.85 && soft > hard * 0.4, "{hard} {soft}");
        // keskin kenarda biten alan etkilenmez
        let cube = make(Shape::Box, [20.0; 3], 4).unwrap();
        let top = crate::ops::sides::sides(&cube, &[[0.0, 0.0, 1.0]], 45.0, true);
        assert!(crate::ops::sides::border_distance(&cube, &top).iter().flatten().all(|&d| d > 1e5));
    }

    /// Yatay iğne üçgenlerden (30 × 0,25 mm) örülü, kavisli duvarlı gövde: CAD'den çıkan vazo gibi
    fn needles() -> Mesh {
        let (n, h) = (160, 40.0f32);
        let at = |i: usize, k: usize| {
            let z = h * k as f32 / n as f32;
            let r = 13.0 + 3.0 * (z / h * 2.6).sin();
            [[r, -r, z], [r, r, z], [-r, r, z], [-r, -r, z]][i % 4]
        };
        let mut t = Vec::new();
        for i in 0..4 {
            for k in 0..n {
                t.push([at(i, k), at(i + 1, k), at(i + 1, k + 1)]);
                t.push([at(i, k), at(i + 1, k + 1), at(i, k + 1)]);
            }
            t.push([[0.0, 0.0, 0.0], at(i + 1, 0), at(i, 0)]);
            t.push([[0.0, 0.0, h], at(i, n), at(i + 1, n)]);
        }
        Mesh::from_triangle_soup(t.into_iter()).unwrap()
    }

    /// İşlenen yüzeyin olması gereken yükseklikten sapması (mm, karesel ortalama) ve iğne üçgenlerin alan payı
    fn roughness(m: &Mesh, base: &Mesh, p: &Pattern) -> (f32, f32) {
        let s = Surface::new(base);
        let (mut sum, mut area, mut thin) = (0.0, 0.0, 0.0);
        for f in 0..m.faces.len() {
            let t = m.tri(f);
            let c = [0, 1, 2].map(|k| (t[0][k] + t[1][k] + t[2][k]) / 3.0);
            // ön duvar, kenarlardan uzakta
            if c[1] > -11.0 || c[0].abs() > 10.0 || c[2] < 4.0 || c[2] > 36.0 {
                continue;
            }
            let q = s.closest(c);
            let a = len(cross(sub(t[1], t[0]), sub(t[2], t[0]))) / 2.0;
            let want = p.at(q, [0.0, -1.0, 0.0]) * p.depth;
            let have = dot(sub(c, q), [0.0, -1.0, 0.0]);
            let e = (0..3).map(|k| len(sub(t[(k + 1) % 3], t[k]))).fold(0.0, f32::max);
            sum += (have - want).powi(2) * a;
            area += a;
            thin += if 2.0 * a / e < 0.2 * e { a } else { 0.0 };
        }
        ((sum / area).sqrt(), thin / area)
    }

    /// Süre: cargo test --release -p mesh-core big_pattern -- --ignored --nocapture
    #[test]
    #[ignore]
    fn big_pattern() {
        let base = make(Shape::Box, [150.0, 150.0, 200.0], 4).unwrap();
        for clean in [false, true] {
            let mut m = base.clone();
            let t = std::time::Instant::now();
            apply(&mut m, &[], &Pattern { detail: 0.8, clean, ..half() }).unwrap();
            println!("temizlik {clean}: {} üçgen, {} ms", m.faces.len(), t.elapsed().as_millis());
        }
    }

    /// Adım adım süre: PATTERN_FILE=... cargo test --release -p mesh-core pattern_file -- --ignored --nocapture
    #[test]
    #[ignore]
    fn pattern_file() {
        let m = crate::io::load(std::path::Path::new(&std::env::var("PATTERN_FILE").unwrap())).unwrap();
        let sel = crate::ops::sides::sides(&m, &[[1.0, 0.0, 0.0], [0.0, -1.0, 0.0]], 45.0, true);
        let p = Pattern { size: 10.0, detail: 0.22, depth: 0.6, soften: 2.0, ..half() };
        let t = std::time::Instant::now();
        let (mut a, s) = even_out(&m, &sel, &p, MAX_FACES).unwrap_or((m.clone(), sel.clone()));
        println!("örme {} ms, {} → {} yüz (seçili {} → {})", t.elapsed().as_millis(), m.faces.len(), a.faces.len(), sel.len(), s.len());
        let mut on = vec![false; a.faces.len()];
        s.iter().for_each(|&f| on[f as usize] = true);
        let nb = neighbors(&a.faces);
        println!("keskin kenar ms, hepsi {}, gerçek {}", creases(&a, &on, &nb, 0.0).len(), creases(&a, &on, &nb, p.detail * 8.0).len());
        let t = std::time::Instant::now();
        let done = emboss(&mut a, &s, &p, MAX_FACES, None).unwrap().unwrap();
        println!("işleme {} ms, {} yüz", t.elapsed().as_millis(), a.faces.len());
        let t = std::time::Instant::now();
        crate::ops::decimate::tidy(&mut a, &done, 0.015);
        println!("sadeleştirme {} ms, {} yüz", t.elapsed().as_millis(), a.faces.len());
    }

    /// Bozuk yer sayımı: PATTERN_FILE=... cargo test --release -p mesh-core pattern_defects -- --ignored --nocapture
    #[test]
    #[ignore]
    fn pattern_defects() {
        let m = crate::io::load(std::path::Path::new(&std::env::var("PATTERN_FILE").unwrap())).unwrap();
        let sel = crate::ops::sides::sides(&m, &[[1.0, 0.0, 0.0], [0.0, -1.0, 0.0]], 45.0, true);
        let surface = Surface::new(&m);
        let bad = |a: &Mesh, on: &[bool], name: &str| {
            let nb = neighbors(&a.faces);
            for lim in [0.9f32, 0.75, 0.5, 0.0] {
                let mut n = 0;
                let mut at = Vec::new();
                for f in 0..a.faces.len() {
                    for k in 0..3 {
                        let g = nb[f][k] as usize;
                        if on[f] && nb[f][k] != NONE && f < g && on[g] && dot(a.face_normal(f), a.face_normal(g)) < lim {
                            n += 1;
                            if at.len() < 4 { at.push(a.tri(f)[0]); }
                        }
                    }
                }
                println!("{name}: kosinüs < {lim}: {n} {at:?}");
            }
            let far = a.vertices.iter().map(|&v| len(sub(surface.closest(v), v))).fold(0.0, f32::max);
            println!("{name}: yüzeye en uzak {far:.4}, {} yüz", a.faces.len());
        };
        let mask = |n: usize, s: &[u32]| { let mut on = vec![false; n]; s.iter().for_each(|&f| on[f as usize] = true); on };
        bad(&m, &mask(m.faces.len(), &sel), "özgün");
        for detail in [0.15f32, 0.22, 0.3] {
            let p = Pattern { size: 12.0, detail, depth: 0.4, soften: 2.0, ..half() };
            let Some((a, s)) = even_out(&m, &sel, &p, MAX_FACES) else { println!("örme yok"); continue };
            let on = mask(a.faces.len(), &s);
            bad(&a, &on, &format!("örme {detail}"));
            let nb = neighbors(&a.faces);
            println!("sabit kenar {}", creases(&a, &on, &nb, detail * 8.0).len());
        }
    }

    #[test]
    fn needle_triangles_do_not_roughen() {
        let base = needles();
        assert!(compute(&base).watertight);
        // yumuşak geçişli dikey şeritler
        let data = (0..64 * 64).map(|i| { let x = (i % 64) as f32 / 64.0; ((x * std::f32::consts::TAU).sin() * 6.0 + 0.5).clamp(0.0, 1.0) * 255.0 }).map(|x| x as u8).collect();
        let p = Pattern { width: 64, height: 64, data, size: 8.0, depth: 0.8, detail: 0.25, ..half() };
        let mut m = base.clone();
        apply(&mut m, &[], &p).unwrap();
        let (rough, thin) = roughness(&m, &base, &p.smoothed());
        println!("sapma {rough:.4} mm, iğne payı {thin:.3}, {} üçgen", m.faces.len());
        assert!(compute(&m).watertight);
        assert!(rough < 0.04 && thin < 0.1, "{rough} {thin}");
    }

    #[test]
    fn stray_spike_does_not_stop_pattern() {
        // düz yüzün ortasında tek köşesi kaymış ağ: çevresindeki kenarlar keskin görünür
        let mut m = make(Shape::Box, [40.0; 3], 4).unwrap();
        crate::ops::remesh::remesh(&mut m, 1.0, &[]).unwrap();
        let v = (0..m.vertices.len()).filter(|&i| m.vertices[i][2] > 39.9).min_by(|&a, &b| { let d = |i: usize| m.vertices[i][0].hypot(m.vertices[i][1]); d(a).total_cmp(&d(b)) }).unwrap();
        m.vertices[v][2] -= 1.0;
        let on = vec![true; m.faces.len()];
        let nb = neighbors(&m.faces);
        let count = |min: f32| creases(&m, &on, &nb, min).iter().filter(|&&(a, b)| [a, b].iter().all(|&i| { let p = m.vertices[i as usize]; p[0].abs() < 15.0 && p[1].abs() < 15.0 && p[2] > 30.0 })).count();
        assert!(count(0.0) > 0);
        assert_eq!(count(4.0), 0);
        // küpün gerçek kenarları kalır
        assert!(creases(&m, &on, &nb, 4.0).len() > 200);
    }

    #[test]
    fn coarsens_instead_of_failing() {
        let mut m = make(Shape::Box, [40.0; 3], 4).unwrap();
        let used = apply_within(&mut m, &[], &Pattern { detail: 0.05, ..half() }, 150_000).unwrap();
        assert!(used > 0.05 && m.faces.len() <= 150_000 && m.faces.len() > 20_000, "{used} {}", m.faces.len());
        assert!(compute(&m).watertight);
    }

    #[test]
    fn turn_rotates_only_the_chosen_side() {
        let p = Pattern { turn: [false, true, false], ..half() };
        // ön yüzde artık yükseklikle değişir, yan yüzde eskisi gibi
        let (front, side) = ([0.0, -1.0, 0.0], [1.0, 0.0, 0.0]);
        assert_eq!(p.at([0.7, -10.0, 1.0], front), p.at([2.9, -10.0, 1.0], front));
        assert_ne!(p.at([0.7, -10.0, 1.0], front), p.at([0.7, -10.0, 3.0], front));
        assert_eq!(p.at([10.0, 1.0, 0.7], side), p.at([10.0, 1.0, 2.9], side));
    }

    #[test]
    fn wraps_box_without_a_break_at_corners() {
        // 20 mm'lik karenin çevresi 80 mm: 4 mm'lik karodan 20 tane sığar
        let steps = 256;
        let half_side = |a: f32| 10.0 / a.cos().abs().max(a.sin().abs());
        let mut around = vec![0.0f32];
        for i in 0..steps {
            let at = |i: usize| { let a = (i as f32 / steps as f32 - 0.5) * std::f32::consts::TAU; let r = half_side(a); [r * a.cos(), r * a.sin(), 0.0] };
            around.push(around[i] + len(sub(at(i + 1), at(i))));
        }
        let p = Pattern { mapping: Mapping::Wrap { center: [0.0; 2], around, along: vec![0.0, 20.0], z0: 0.0, z1: 20.0 }, ..half() };
        p.check().unwrap();
        // köşenin iki yanında, dikişte de desen aynı aralıkla sürer
        for s in [1.0f32, -1.0] {
            for d in [0.5, 1.0, 1.5, 2.5, 3.0, 3.5] {
                let before = p.at([10.0 * s, s * (10.0 - d), 5.0], [s, 0.0, 0.0]);
                let after = p.at([s * (10.0 - (4.0 - d)), 10.0 * s, 5.0], [0.0, s, 0.0]);
                assert!((before - after).abs() < 0.2, "{s} {d}: {before} {after}");
            }
        }
        let (a, b) = (p.at([-10.0, 0.01, 5.0], [-1.0, 0.0, 0.0]), p.at([-10.0, -0.01, 5.0], [-1.0, 0.0, 0.0]));
        assert!((a - b).abs() < 0.1, "{a} {b}");
        let mut m = make(Shape::Box, [20.0; 3], 4).unwrap();
        apply(&mut m, &[], &p).unwrap();
        assert!(compute(&m).watertight);
        assert!(Pattern { mapping: Mapping::Wrap { center: [0.0; 2], around: vec![], along: vec![], z0: 0.0, z1: 1.0 }, ..half() }.check().is_err());
    }

    #[test]
    fn wraps_cylinder() {
        let mut m = make(Shape::Cylinder, [20.0, 0.0, 20.0], 64).unwrap();
        let radius = 4.0 * 16.0 / std::f32::consts::TAU;
        apply(&mut m, &[], &Pattern { mapping: Mapping::Cylinder { center: [0.0; 2], radius }, gap: 0.0, stagger: true, ..half() }).unwrap();
        let s = compute(&m);
        assert!(s.watertight && s.volume > 6300.0 + 500.0, "{}", s.volume);
    }
}
