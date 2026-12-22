//! İki parçayı seçilen yüzeylerinden birleştirme: ikinci parça yüzeyine yanaştırılır ya da araları doldurulur.

use super::boolean::{self, Kind};
use super::{boundary_loops, repair};
use crate::mesh::{cross, dot, len, sub, Mesh, DEFAULT_COLOR};
use crate::topo::Surface;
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
    let place = |gap: f32| {
        let mut r = m.clone();
        let (ax, s, c) = between(nb, na.map(|x| -x));
        let (sin, cos) = spin.to_radians().sin_cos();
        for (v, _) in r.vertices.iter_mut().zip(moving).filter(|x| *x.1) {
            let d = turn(turn(sub(*v, cb), ax, s, c), na, sin, cos);
            *v = [0, 1, 2].map(|k| ca[k] + d[k] + na[k] * gap);
        }
        r
    };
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
    let part = |b: bool| {
        let mut p = near.clone();
        p.retain_faces(|f| moving[f[0] as usize] == b);
        p.compact();
        p
    };
    boolean::boolean_any(&part(false), &part(true), Kind::Union)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::{append, color, shapes, transform};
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

    #[test]
    fn fills_between() {
        let (m, mv, fa, fb) = halves();
        let (r, _) = join(&m, &fa, &fb, &mv, true, 0.0).unwrap();
        let s = compute(&r);
        assert!(s.watertight && s.shells == 1 && s.flipped_edges == 0 && s.volume > 3000.0, "{s:?}");
    }
}
