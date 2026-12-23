//! İki parçayı seçilen yüzeylerinden birleştirme: ikinci parça yüzeyine yanaştırılır ya da araları doldurulur.

use super::boolean::{self, Kind};
use super::{boundary_loops, color, repair};
use crate::mesh::{cross, dot, len, sub, Mesh, DEFAULT_COLOR};
use crate::topo::{self, Surface};
use std::collections::HashMap;

/// Yanaştırınca çevreler arasında kalan şerit (mm)
const SEAM: f32 = 0.02;

/// Seçili yüzlerin alan ağırlıklı ortası ve yönü
fn plane(m: &Mesh, faces: &[usize]) -> Option<([f32; 3], [f32; 3])> {
    let (mut c, mut n, mut a) = ([0.0f64; 3], [0.0f32; 3], 0.0f64);
    for &f in faces {
        let t = m.tri(f);
        let x = cross(sub(t[1], t[0]), sub(t[2], t[0]));
        let w = len(x) as f64;
        a += w;
        for k in 0..3 {
            c[k] += w * (t[0][k] + t[1][k] + t[2][k]) as f64 / 3.0;
            n[k] += x[k];
        }
    }
    let l = len(n);
    // kapalı bir yüzey seçildiyse yönü yoktur
    (l as f64 > a * 0.2 && a > 0.0).then(|| (c.map(|x| (x / a) as f32), n.map(|x| x / l)))
}

/// `seeds` yüzlerinin birleştirilecek alanları: `color::region` gibi keskin kenarda durur. Kenar yumuşaksa alan gövdeyi
/// dolanıp yönünü yitirir; o zaman yalnız tıklanan düz yüz alınır. Arayüzdeki vurguyla (scene.ts `sideOf`) aynı kural.
pub fn side(m: &Mesh, seeds: &[usize], angle: f32) -> Vec<usize> {
    let mut hit = vec![false; m.faces.len()];
    for &s in seeds.iter().filter(|&&s| s < m.faces.len()) {
        if hit[s] {
            continue;
        }
        let r = color::region(m, &[s], angle);
        let (mut n, mut a) = ([0.0f64; 3], 0.0f64);
        for f in (0..r.len()).filter(|&f| r[f]) {
            let t = m.tri(f);
            let x = cross(sub(t[1], t[0]), sub(t[2], t[0]));
            a += len(x) as f64;
            (0..3).for_each(|k| n[k] += x[k] as f64);
        }
        if n.iter().map(|x| x * x).sum::<f64>().sqrt() >= a * 0.5 {
            hit.iter_mut().zip(r).for_each(|(h, r)| *h |= r);
        } else {
            flat(m, s, &mut hit);
        }
    }
    (0..hit.len()).filter(|&f| hit[f]).collect()
}

/// `seed` ile bağlı, onunla aynı yöne bakan yüzleri işaretler
fn flat(m: &Mesh, seed: usize, hit: &mut [bool]) {
    let adj = topo::neighbors(&m.faces);
    let n = m.face_normal(seed);
    let mut stack = vec![seed];
    hit[seed] = true;
    while let Some(f) = stack.pop() {
        for &g in adj[f].iter().filter(|&&g| g != topo::NONE) {
            let g = g as usize;
            if !hit[g] && dot(m.face_normal(g), n) >= 0.9985 {
                hit[g] = true;
                stack.push(g);
            }
        }
    }
}

fn turn(v: [f32; 3], axis: [f32; 3], sin: f32, cos: f32) -> [f32; 3] {
    let (c, d) = (cross(axis, v), dot(axis, v));
    [0, 1, 2].map(|i| v[i] * cos + c[i] * sin + axis[i] * d * (1.0 - cos))
}

/// `from` yönünü `to` yönüne getiren en kısa dönüş: eksen, sin, cos
fn between(from: [f32; 3], to: [f32; 3]) -> ([f32; 3], f32, f32) {
    let (x, c) = (cross(from, to), dot(from, to));
    let s = len(x);
    if s > 1e-6 {
        return (x.map(|v| v / s), s, c);
    }
    if c > 0.0 {
        return ([0.0, 0.0, 1.0], 0.0, 1.0);
    }
    // aynı yöne bakıyorlar: parça ayakta kalsın diye olabiliyorsa dikey eksende yarım tur
    let up = if from[2].abs() < 0.9 { [0.0, 0.0, 1.0] } else { [1.0, 0.0, 0.0] };
    let k = dot(up, from);
    let a = [0, 1, 2].map(|i| up[i] - from[i] * k);
    let l = len(a);
    (a.map(|v| v / l), 0.0, -1.0)
}

/// Karşılıklı iki halkayı üçgen şeridiyle örer (toplam çapraz uzunluğu en kısa eşleme). `p` ağdaki yüzlerin yönünde, `q` tersinde dolaşır.
fn strip(v: &[[f32; 3]], p: &[u32], q: &[u32]) -> Vec<[u32; 3]> {
    let d = |a: u32, b: u32| len(sub(v[a as usize], v[b as usize]));
    let (n, k) = (p.len(), q.len());
    // başlangıç: birbirine en yakın köşeler
    let mut best = (f32::MAX, 0, 0);
    for (i, &a) in p.iter().enumerate() {
        for (j, &b) in q.iter().enumerate() {
            let x = d(a, b);
            if x < best.0 {
                best = (x, i, j);
            }
        }
    }
    let (a, b) = (|i: usize| p[(best.1 + i) % n], |j: usize| q[(best.2 + j) % k]);
    let w = k + 1;
    let mut cost = vec![f32::INFINITY; (n + 1) * w];
    cost[0] = 0.0;
    for i in 0..=n {
        for j in 0..=k {
            if i + j == 0 {
                continue;
            }
            let up = if i > 0 { cost[(i - 1) * w + j] } else { f32::INFINITY };
            let left = if j > 0 { cost[i * w + j - 1] } else { f32::INFINITY };
            cost[i * w + j] = up.min(left) + d(a(i), b(j));
        }
    }
    let (mut i, mut j) = (n, k);
    let mut out = Vec::with_capacity(n + k);
    while i + j > 0 {
        let up = if i > 0 { cost[(i - 1) * w + j] } else { f32::INFINITY };
        let left = if j > 0 { cost[i * w + j - 1] } else { f32::INFINITY };
        if up <= left {
            out.push([a(i), a(i - 1), b(j)]);
            i -= 1;
        } else {
            out.push([b(j - 1), b(j), a(i)]);
            j -= 1;
        }
    }
    out
}

/// Seçili yüzleri siler, çevrelerini karşılıklı örer. Halkalar eşleşmiyorsa `None`; ikinci değer çevrelerin en büyük uzaklığı.
/// `mated`: köşelerin, yüzeyler karşılıklı getirilmiş yerleri (eşleme buna göre yapılır)
fn stitch(m: &Mesh, mated: &[[f32; 3]], fa: &[usize], fb: &[usize]) -> Option<(Mesh, f32)> {
    let pick = |s: &[usize]| s.iter().map(|&f| m.faces[f]).collect::<Vec<_>>();
    // silinen yüzlerin çevresi: kalan yüzlerin yönü bunun tersidir
    let (la, mut lb) = (boundary_loops(&pick(fa)), boundary_loops(&pick(fb)));
    if la.is_empty() || la.len() != lb.len() || la.iter().chain(&lb).any(|l| l.len() > 6000) {
        return None;
    }
    let mid = |l: &[u32]| l.iter().fold([0.0f32; 3], |s, &i| [0, 1, 2].map(|k| s[k] + mated[i as usize][k] / l.len() as f32));
    let mut r = m.clone();
    let mut col = HashMap::new();
    if let Some(c) = &m.face_colors {
        for (f, &c) in m.faces.iter().zip(c) {
            f.iter().for_each(|&v| {
                col.entry(v).or_insert(c);
            });
        }
    }
    let mut far = 0.0f32;
    let mut add = Vec::new();
    for a in la {
        let c = mid(&a);
        let j = (0..lb.len()).min_by(|&i, &j| len(sub(mid(&lb[i]), c)).total_cmp(&len(sub(mid(&lb[j]), c))))?;
        let b = lb.swap_remove(j);
        let p: Vec<u32> = a.into_iter().rev().collect();
        for (x, y) in [(&p, &b), (&b, &p)] {
            let at = |i: u32| mated[i as usize];
            let line = Surface::lines((0..y.len()).map(|i| [at(y[i]), at(y[(i + 1) % y.len()])]));
            far = x.iter().map(|&i| len(sub(at(i), line.closest(at(i))))).fold(far, f32::max);
        }
        add.extend(strip(mated, &p, &b));
    }
    let mut kill = vec![false; m.faces.len()];
    fa.iter().chain(fb).for_each(|&f| kill[f] = true);
    let mut i = 0;
    r.retain_faces(|_| {
        i += 1;
        !kill[i - 1]
    });
    if let Some(c) = r.face_colors.as_mut() {
        c.extend(add.iter().map(|t| col.get(&t[0]).copied().unwrap_or(DEFAULT_COLOR)));
    }
    r.faces.extend(add);
    r.compact();
    Some((r, far))
}

/// `fa` ve `fb`: iki parçadaki seçili yüzler. `moving`: ikinci parçanın köşeleri.
/// `fill` ise parçalar yerinde kalır ve araları doldurulur; değilse ikinci parça `fb` yüzeyi `fa`ya oturacak biçimde taşınır,
/// `spin` derece kendi yüzeyinde döner. Dönen sayı: baştan örüldüyse ızgara adımı.
pub fn join(m: &Mesh, fa: &[usize], fb: &[usize], moving: &[bool], fill: bool, spin: f32) -> Result<(Mesh, Option<f32>), String> {
    let (Some((ca, na)), Some((cb, nb))) = (plane(m, fa), plane(m, fb)) else {
        return Err("Seçilen yüzeyin belli bir yönü yok; daha küçük bir alan seçin".into());
    };
    let ok = |r: &Mesh| {
        let (s, o) = (crate::stats::compute(r), crate::stats::compute(m));
        s.open_edges <= o.open_edges && s.non_manifold_edges <= o.non_manifold_edges
    };
    let place = |gap: f32| mate(m, moving, (ca, na), (cb, nb), spin, gap);
    if fill {
        let r = stitch(m, &place(0.0).vertices, fa, fb).filter(|r| ok(&r.0)).ok_or("Bu iki yüzeyin çevresi birbirine örülemedi. Aynı biçimde yüzeyler seçin ya da Yanaştır'ı kullanın.")?;
        return Ok((r.0, None));
    }
    let size = |f: &[usize]| repair::extent(&f.iter().flat_map(|&f| m.tri(f)).collect::<Vec<_>>());
    // çevreler örtüşüyorsa kenar kenara örülür: iki parça da olduğu gibi kalır
    let near = place(SEAM);
    if let Some((r, far)) = stitch(&near, &near.vertices, fa, fb) {
        if far < size(fa).min(size(fb)) * 0.05 && ok(&r) {
            return Ok((r, None));
        }
    }
    let near = place(-SEAM);
    boolean::boolean_any(&part(&near, moving, false), &part(&near, moving, true), Kind::Union)
}

/// `moving` köşelerini, `b` düzlemi `a`nın karşısına `gap` mm arayla gelecek biçimde taşır
fn mate(m: &Mesh, moving: &[bool], (ca, na): ([f32; 3], [f32; 3]), (cb, nb): ([f32; 3], [f32; 3]), spin: f32, gap: f32) -> Mesh {
    let mut r = m.clone();
    let (ax, s, c) = between(nb, na.map(|x| -x));
    let (sin, cos) = spin.to_radians().sin_cos();
    for (v, _) in r.vertices.iter_mut().zip(moving).filter(|x| *x.1) {
        let d = turn(turn(sub(*v, cb), ax, s, c), na, sin, cos);
        *v = [0, 1, 2].map(|k| ca[k] + d[k] + na[k] * gap);
    }
    r
}

fn part(m: &Mesh, moving: &[bool], b: bool) -> Mesh {
    let mut p = m.clone();
    p.retain_faces(|f| moving[f[0] as usize] == b);
    p.compact();
    p
}

/// Yüzeyde seçilen yuvarlak alan: ortası, dışarı bakan yönü (birim) ve yarıçapı
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Round {
    pub at: [f32; 3],
    pub dir: [f32; 3],
    pub radius: f32,
}

/// Yuvarlak alanın yüzeye oturuşu
struct Seat {
    /// çemberin yüzeye değdiği düzlemin ortası
    at: [f32; 3],
    /// yüzeyin bu düzlemin altına en çok indiği yer
    dip: f32,
    /// çemberin her yeri yüzeyin üstünde mi
    whole: bool,
}

/// `dir`e dik iki eksen; `u` ipucuna en yakın olanı ilk
fn axes(dir: [f32; 3], u: [f32; 3]) -> ([f32; 3], [f32; 3]) {
    let k = dot(u, dir);
    let a = crate::mesh::normalize([0, 1, 2].map(|i| u[i] - dir[i] * k));
    (a, cross(dir, a))
}

/// `dir`e en az paralel eksen
fn aside(dir: [f32; 3]) -> [f32; 3] {
    let k = (0..3).min_by(|&a, &b| dir[a].abs().total_cmp(&dir[b].abs())).unwrap();
    [0, 1, 2].map(|i| (i == k) as u8 as f32)
}

fn seat(m: &Mesh, own: impl Fn(usize) -> bool, face: usize, c: &Round) -> Seat {
    // ince levhanın arka yüzü karışmasın: yalnız tıklanan yüzle aynı yana bakanlar
    let s = if dot(m.face_normal(face), c.dir) < 0.0 { -1.0 } else { 1.0 };
    let mut near = m.clone();
    near.face_colors = None;
    let far = (1.5 * c.radius).powi(2);
    let mut i = 0;
    near.retain_faces(|_| {
        i += 1;
        own(i - 1) && dot(m.face_normal(i - 1), c.dir) * s > 0.2 && super::refine::dist2(c.at, m.tri(i - 1)) < far
    });
    let top = Surface::new(&near);
    let (u, v) = axes(c.dir, aside(c.dir));
    let height = |r: f32, k: usize| {
        let (sin, cos) = (k as f32 / 48.0 * std::f32::consts::TAU).sin_cos();
        let p = [0, 1, 2].map(|i| c.at[i] + r * (u[i] * cos + v[i] * sin));
        let d = sub(top.closest(p), p);
        let h = dot(d, c.dir);
        // yana kaçan en yakın nokta: çember orada yüzeyin dışına taşıyor
        (!top.is_empty() && len([0, 1, 2].map(|i| d[i] - c.dir[i] * h)) < 0.05 * c.radius + h.abs()).then_some(h)
    };
    let rim: Vec<f32> = (0..48).filter_map(|k| height(c.radius, k)).collect();
    let h = if rim.is_empty() { 0.0 } else { rim.iter().sum::<f32>() / rim.len() as f32 };
    let low = (0..48).flat_map(|k| [0.0, 0.33, 0.66].map(|r| height(r * c.radius, k))).flatten().chain(rim.iter().copied()).fold(h, f32::min);
    Seat { at: [0, 1, 2].map(|i| c.at[i] + c.dir[i] * h), dip: h - low, whole: rim.len() == 48 }
}

/// İki çember arasına örülen kapalı kolon; uçları yüzeylerin içine girer
fn column(a: ([f32; 3], [f32; 3], f32), b: ([f32; 3], [f32; 3], f32)) -> Option<Mesh> {
    const N: u32 = 96;
    let to = crate::mesh::normalize(sub(b.0, a.0));
    let back = b.1.map(|x| -x);
    if dot(a.1, to) < 0.2 || dot(back, to) < 0.2 {
        return None;
    }
    let u = axes(to, aside(to)).0;
    let mut r = Mesh::default();
    for (c, d, rad) in [a, (b.0, back, b.2)] {
        let (u, v) = axes(d, u);
        r.vertices.extend((0..N).map(|k| {
            let (sin, cos) = (k as f32 / N as f32 * std::f32::consts::TAU).sin_cos();
            [0, 1, 2].map(|i| c[i] + rad * (u[i] * cos + v[i] * sin))
        }));
    }
    r.vertices.extend([a.0, b.0]);
    for k in 0..N {
        let j = (k + 1) % N;
        r.faces.extend([[k, j, N + j], [k, N + j, N + k], [2 * N, j, k], [2 * N + 1, N + k, N + j]]);
    }
    Some(r)
}

/// Yüzeyin tamamı yerine seçilen yuvarlak alanlardan birleştirir. `fill` değilse ikinci parça, çemberler üst üste gelecek
/// biçimde taşınır (kavisli yüzey çember genişliğinde değene dek gömülür); `fill` ise çemberlerin arasına kolon örülür.
/// `faces`: tıklanan yüzler. Diğerleri `join` gibi.
pub fn join_round(m: &Mesh, faces: [usize; 2], c: [Round; 2], moving: &[bool], fill: bool, spin: f32) -> Result<(Mesh, Option<f32>), String> {
    if c.iter().any(|c| !(c.radius > 0.05 && c.radius.is_finite() && (len(c.dir) - 1.0).abs() < 0.01) || c.at.iter().any(|x| !x.is_finite())) || faces.iter().any(|&f| f >= m.faces.len()) {
        return Err("Geçersiz alan".into());
    }
    let side = |f: usize| moving[m.faces[f][0] as usize];
    let [a, b] = [0, 1].map(|i| seat(m, |f| side(f) == side(faces[i]), faces[i], &c[i]));
    let end = |s: &Seat, at: [f32; 3], dir: [f32; 3], r: f32| ([0, 1, 2].map(|i| at[i] - dir[i] * (s.dip + 2.5 * SEAM)), dir, r);
    let (near, plug) = if fill {
        let p = column(end(&a, a.at, c[0].dir, c[0].radius), end(&b, b.at, c[1].dir, c[1].radius));
        (m.clone(), Some(p.ok_or("Seçilen alanlar birbirine bakmıyor; arası doldurulamaz. Yanaştır'ı kullanın.")?))
    } else {
        // çukur ya da pürüzlü yüzeylerin arasında boşluk kalmasın
        let gap = a.dip.max(b.dip) > 2.0 * SEAM && a.whole && b.whole;
        let r = c[0].radius.min(c[1].radius);
        let p = gap.then(|| column(end(&a, a.at, c[0].dir, r), end(&b, a.at, c[0].dir.map(|x| -x), r))).flatten();
        (mate(m, moving, (a.at, c[0].dir), (b.at, c[1].dir), spin, -SEAM), p)
    };
    let mut r = part(&near, moving, false);
    let mut rebuilt: Option<f32> = None;
    let mut add = |x: &Mesh| -> Result<(), String> {
        let (y, h) = boolean::boolean_any(&r, x, Kind::Union)?;
        r = y;
        rebuilt = rebuilt.into_iter().chain(h).reduce(f32::max);
        Ok(())
    };
    if let Some(mut p) = plug {
        let col = m.face_colors.as_ref().map(|x| x[faces[0]]).or(m.colors.as_ref().map(|x| x[m.faces[faces[0]][0] as usize]));
        p.face_colors = col.map(|x| vec![x; p.faces.len()]);
        add(&p)?;
    }
    if moving.contains(&true) {
        add(&part(&near, moving, true))?;
    }
    Ok((r, rebuilt))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::{append, cut, shapes, transform};
    use crate::stats::compute;

    /// Kesilip aynalanmış L parçanın iki yarısı: biri döndürülüp uzağa konmuş
    fn halves() -> (Mesh, Vec<bool>, Vec<usize>, Vec<usize>) {
        let a = shapes::make(shapes::Shape::Box, [20.0, 10.0, 6.0], 4).unwrap();
        let mut b = shapes::make(shapes::Shape::Box, [20.0, 10.0, 6.0], 4).unwrap();
        transform::rotate_deg(&mut b, [0.0, 0.0, 35.0]);
        b.translate([50.0, 20.0, 3.0]);
        let mut m = a.clone();
        append(&mut m, &b);
        let moving = (0..m.vertices.len()).map(|i| i >= a.vertices.len()).collect();
        let side = |m: &Mesh, lo: usize, hi: usize, d: [f32; 3]| (lo..hi).max_by(|&x, &y| dot(m.face_normal(x), d).total_cmp(&dot(m.face_normal(y), d))).unwrap();
        let n = a.faces.len();
        let s = 35f32.to_radians();
        let pick = |f: usize| (0..m.faces.len()).zip(color::region(&m, &[f], 10.0)).filter(|x| x.1).map(|x| x.0).collect();
        let (fa, fb) = (pick(side(&m, 0, n, [1.0, 0.0, 0.0])), pick(side(&m, n, m.faces.len(), [-s.cos(), -s.sin(), 0.0])));
        (m, moving, fa, fb)
    }

    #[test]
    fn mates_faces() {
        let (m, mv, fa, fb) = halves();
        let (r, rebuilt) = join(&m, &fa, &fb, &mv, false, 0.0).unwrap();
        let s = compute(&r);
        assert!(s.watertight && s.shells == 1 && rebuilt.is_none(), "{s:?}");
        let b = r.aabb().size();
        assert!((b[0] - 40.02).abs() < 0.01 && (b[1] - 10.0).abs() < 0.01 && (b[2] - 6.0).abs() < 0.01, "{b:?}");
        assert!((s.volume - 2401.2).abs() < 1.0, "{}", s.volume);
        // çeyrek dönünce çevreler uymaz: gövdeler kaynaşır
        let s = compute(&join(&m, &fa, &fb, &mv, false, 90.0).unwrap().0);
        assert!(s.watertight && s.shells == 1 && (s.volume - 2400.0).abs() < 3.0, "{s:?}");
    }

    /// Altı düz kesilmiş küre: kesik kenarı yumuşak (~17°), 30° sınırla alan bütün küreye taşar
    #[test]
    fn flat_foot_of_a_ball() {
        let mut m = shapes::make(shapes::Shape::Sphere, [20.0, 0.0, 0.0], 96).unwrap();
        let c = m.aabb().center();
        m.translate(c.map(|x| -x));
        let h = m.aabb().size()[2];
        let m = cut::cut(&m, 2, -19.0 * h / 40.0, cut::Keep::Above).unwrap();
        let foot = (0..m.faces.len()).find(|&f| m.face_normal(f)[2] < -0.9999).unwrap();
        assert!(color::region(&m, &[foot], 30.0).iter().all(|&x| x), "sınama koşulu: alan taşmalı");
        let s = side(&m, &[foot], 30.0);
        let low = m.aabb().min[2];
        assert!(s.len() > 10 && s.iter().all(|&f| m.tri(f).iter().all(|v| (v[2] - low).abs() < 1e-3)), "{}", s.len());
        // kenarı belli yüzeyde alan değişmez
        let (b, _, fa, _) = halves();
        assert_eq!(side(&b, &fa[..1], 30.0), fa);
    }

    #[test]
    fn round_areas() {
        // yan yana iki kutu, aralarında 10 mm
        let a = shapes::make(shapes::Shape::Box, [20.0; 3], 4).unwrap();
        let (lo, s) = (a.aabb().min, 20.0);
        let mut m = a.clone();
        let mut b = a.clone();
        b.translate([30.0, 0.0, 0.0]);
        append(&mut m, &b);
        let moving: Vec<bool> = (0..m.vertices.len()).map(|i| i >= a.vertices.len()).collect();
        let n = a.faces.len();
        let face = |m: &Mesh, lo: usize, hi: usize, d: [f32; 3]| (lo..hi).max_by(|&x, &y| dot(m.face_normal(x), d).total_cmp(&dot(m.face_normal(y), d))).unwrap();
        let mid = |x: f32| [lo[0] + x, lo[1] + s / 2.0, lo[2] + s / 2.0];
        let f = [face(&m, 0, n, [1.0, 0.0, 0.0]), face(&m, n, 2 * n, [-1.0, 0.0, 0.0])];
        let c = [Round { at: mid(s), dir: [1.0, 0.0, 0.0], radius: 5.0 }, Round { at: mid(30.0), dir: [-1.0, 0.0, 0.0], radius: 5.0 }];
        // arası: 5 mm yarıçaplı kolon
        let r = compute(&join_round(&m, f, c, &moving, true, 0.0).unwrap().0);
        let rod = std::f64::consts::PI * 25.0 * 10.0;
        assert!(r.watertight && r.shells == 1 && (r.volume as f64 - 16000.0 - rod).abs() < 5.0, "{r:?}");
        // yanaştır: seçilen yere kayar
        let mut d = c;
        d[0].at[1] += 4.0;
        let r = join_round(&m, f, d, &moving, false, 0.0).unwrap().0;
        let (q, st) = (r.aabb().size(), compute(&r));
        assert!(st.watertight && st.shells == 1 && (q[0] - 39.98).abs() < 0.01 && (q[1] - 24.0).abs() < 0.01, "{q:?}");
        // aynı yöne bakan alanların arası dolmaz
        let mut e = c;
        e[1].dir = [1.0, 0.0, 0.0];
        assert!(join_round(&m, f, e, &moving, true, 0.0).is_err());
        // küre, 5 mm yarıçaplı çemberle değene dek gömülür: 20 - √(20² - 5²) = 0,635
        let mut ball = shapes::make(shapes::Shape::Sphere, [40.0, 0.0, 0.0], 128).unwrap();
        let k = ball.aabb().center();
        ball.translate([100.0 - k[0], -k[1], -k[2]]);
        let big = ball.aabb().size()[0] / 2.0;
        let mut m = a.clone();
        append(&mut m, &ball);
        let moving: Vec<bool> = (0..m.vertices.len()).map(|i| i >= a.vertices.len()).collect();
        let g = face(&m, n, m.faces.len(), [-1.0, 0.0, 0.0]);
        let r = join_round(&m, [f[0], g], [c[0], Round { at: [100.0 - big, 0.0, 0.0], dir: [-1.0, 0.0, 0.0], radius: 5.0 }], &moving, false, 0.0).unwrap().0;
        let sink = big - (big * big - 25.0).sqrt();
        let (q, st) = (r.aabb().size(), compute(&r));
        assert!(st.watertight && st.shells == 1 && (q[0] - (s + 2.0 * big - sink)).abs() < 0.1, "{q:?} {sink}");
    }

    /// Kullanıcı modeli: `JOIN_FILE=…/cup.3mf`
    #[test]
    #[ignore]
    fn cup_ball_joins() {
        let m = crate::io::load(std::path::Path::new(&std::env::var("JOIN_FILE").unwrap())).unwrap();
        let label = crate::stats::shell_labels(&m);
        let of = |f: usize| label[m.faces[f][0] as usize];
        let area = |f: usize| {
            let t = m.tri(f);
            len(cross(sub(t[1], t[0]), sub(t[2], t[0]))) / 2.0
        };
        // küre: en küçük büyük kabuk; tabanı ve öteki parçaların tabanı
        let mut count: HashMap<_, usize> = HashMap::new();
        (0..m.faces.len()).for_each(|f| *count.entry(of(f)).or_default() += 1);
        let ball = *count.iter().filter(|x| *x.1 > 50_000).min_by_key(|x| x.1).unwrap().0;
        let big = |b: bool| (0..m.faces.len()).filter(|&f| (of(f) == ball) == b && m.face_normal(f)[2] < -0.9999).max_by(|&x, &y| area(x).total_cmp(&area(y))).unwrap();
        let (fa, fb) = (side(&m, &[big(false)], 30.0), side(&m, &[big(true)], 30.0));
        let sum = |s: &[usize]| s.iter().map(|&f| area(f)).sum::<f32>();
        println!("taban {} yüz {:.0} mm², küre {} yüz {:.0} mm²", fa.len(), sum(&fa), fb.len(), sum(&fb));
        assert!((sum(&fb) - 1873.0).abs() < 5.0);
        let moving: Vec<bool> = label.iter().map(|&l| l == ball).collect();
        let t = std::time::Instant::now();
        let (r, rebuilt) = join(&m, &fa, &fb, &moving, false, 0.0).unwrap();
        let (s, o) = (compute(&r), compute(&m));
        println!("{:?} {rebuilt:?} kabuk {} -> {}", t.elapsed(), o.shells, s.shells);
        assert!(s.shells < o.shells);
    }

    #[test]
    fn fills_between() {
        let (m, mv, fa, fb) = halves();
        let (r, _) = join(&m, &fa, &fb, &mv, true, 0.0).unwrap();
        let s = compute(&r);
        assert!(s.watertight && s.shells == 1 && s.flipped_edges == 0 && s.volume > 3000.0, "{s:?}");
    }
}
