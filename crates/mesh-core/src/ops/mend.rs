//! Kırık ya da kopuk yeri tamamlama. Eksik hacim bir "sağlam" gövdeden (`T`) alınır: parçanın aynası, çevredeki düz
//! yüzlerin uzantısı ya da kullanıcının çizdiği biçim. `T`nin modelde olmayan ve kırığa değen kısmı modele kaynatılır;
//! kırıktan uzaktaki yüzeye dokunulmaz.

use super::hollow::{inside, isosurface, nearest, Grid};
use super::{boolean, cut, heal, repair, shapes, text, transform};
use crate::mesh::{cross, dot, len, normalize, sub, Mesh};
use crate::stats;
use crate::topo::Surface;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Serialize, Debug, Clone, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum Way {
    /// simetri, düz yüzler, çevre sırasıyla denenir
    Auto,
    Mirror,
    /// çevredeki yüzeyi sürdür
    Around,
    /// `points`: çizilen dış hat, `dir`: bakış yönü; kalınlık kırığın o yöndeki boyu
    Draw { points: Vec<[f32; 3]>, dir: [f32; 3] },
}

/// Kullanılan yol
#[derive(Serialize, Debug, Clone, Copy, PartialEq)]
#[serde(rename_all = "camelCase")]
pub enum Used {
    Mirror,
    Planes,
    Around,
    Draw,
}

const NO_MIRROR: &str = "Parça simetrik görünmüyor. Çizerek ya da çevreden tamamlamayı deneyin.";
const NOT_ENOUGH: &str = "Çevredeki yüzey burayı tamamlamaya yetmiyor. Biçimi çizerek tamamlayın.";
const NOTHING: &str = "Kırık yerde tamamlanacak boşluk bulunamadı. Kırık yüzeyin tamamını boyayın ya da çizerek tamamlayın.";

/// `faces`: kırık yüzeydeki yüzler
pub fn mend(m: &Mesh, faces: &[u32], way: &Way) -> Result<(Mesh, Used), String> {
    if faces.is_empty() || faces.iter().any(|&f| f as usize >= m.faces.len()) {
        return Err("Önce kırık yeri boyayın".into());
    }
    let faces = &spread(m, &tidy(m, faces))[..];
    let hurt = Hurt::new(m, faces);
    if *way == Way::Around {
        return around(m, faces);
    }
    let p = crate::cancel::Meter::new();
    let mut body = m.clone();
    if !stats::compute(&body).watertight {
        p.span(0.0, 0.2, || repair::auto_repair(&mut body));
    }
    p.at(0.2);
    if (0..body.faces.len()).map(|f| stats::signed_volume(body.tri(f))).sum::<f64>() < 0.0 {
        repair::flip_all(&mut body);
    }
    match way {
        Way::Draw { points, dir } => fuse(&body, &drawn(points, *dir, &hurt)?, &hurt, false).map(|x| (x, Used::Draw)),
        Way::Mirror => mirror(&body, &hurt).map(|x| (x, Used::Mirror)),
        _ => {
            if let Ok(x) = mirror(&body, &hurt) {
                return Ok((x, Used::Mirror));
            }
            p.at(0.6);
            if let Some(t) = planes(m, faces, &hurt) {
                if let Ok(x) = fuse(&body, &t, &hurt, true) {
                    return Ok((x, Used::Planes));
                }
            }
            p.at(0.8);
            around(m, faces)
        }
    }
}

/// Fırçanın kenardan taşıp aldığı sağlam yüzleri atar, çoğu boyanmış yüzeyi bütünüyle alır. Yüzeyler keskin
/// kenarlarla ayrılır; hepsi tek yüzeyse boyama olduğu gibi kalır.
fn tidy(m: &Mesh, faces: &[u32]) -> Vec<u32> {
    let nb = crate::topo::neighbors(&m.faces);
    let normal = |f: u32| {
        let t = m.tri(f as usize);
        normalize(cross(sub(t[1], t[0]), sub(t[2], t[0])))
    };
    let mut painted = vec![false; m.faces.len()];
    faces.iter().for_each(|&f| painted[f as usize] = true);
    let mut seen = vec![false; m.faces.len()];
    let (mut out, mut kept, mut all) = (Vec::new(), 0.0, 0.0);
    for &f in faces {
        if std::mem::replace(&mut seen[f as usize], true) {
            continue;
        }
        let mut part = vec![f];
        let mut i = 0;
        while i < part.len() {
            let n = normal(part[i]);
            for g in nb[part[i] as usize] {
                if (g as usize) < seen.len() && !seen[g as usize] && dot(normal(g), n) > 0.9 {
                    seen[g as usize] = true;
                    part.push(g);
                }
            }
            i += 1;
        }
        let sum = |only: bool| part.iter().filter(|&&f| !only || painted[f as usize]).map(|&f| area(m.tri(f as usize))).sum::<f32>();
        let (on, whole) = (sum(true), sum(false));
        all += on;
        if on > 0.6 * whole {
            out.extend(part);
        } else if on > 0.25 * whole {
            out.extend(part.into_iter().filter(|&f| painted[f as usize]));
        } else {
            continue;
        }
        kept += on;
    }
    if kept < 0.5 * all { faces.to_vec() } else { out }
}

/// Boyanmadan kalan kenar şeridini ve aradaki boşlukları seçime katar: yumuşak kenardan geçilir, boyanan yerden
/// uzaklaşılmaz
fn spread(m: &Mesh, faces: &[u32]) -> Vec<u32> {
    let mut b = ([f32::MAX; 3], [f32::MIN; 3]);
    let mut seen = vec![false; m.faces.len()];
    let mut near = std::collections::HashSet::new();
    for &f in faces {
        seen[f as usize] = true;
        for (v, &i) in m.tri(f as usize).iter().zip(&m.faces[f as usize]) {
            near.insert(i);
            for k in 0..3 {
                b.0[k] = b.0[k].min(v[k]);
                b.1[k] = b.1[k].max(v[k]);
            }
        }
    }
    let reach = 0.12 * len(sub(b.1, b.0));
    let normal = |f: usize| {
        let t = m.tri(f);
        normalize(cross(sub(t[1], t[0]), sub(t[2], t[0])))
    };
    let nb = crate::topo::neighbors(&m.faces);
    let mut out = faces.to_vec();
    // (yüz, geldiği boyalı köşe)
    let mut stack: Vec<(u32, [f32; 3])> = faces.iter().map(|&f| (f, m.tri(f as usize)[0])).collect();
    let painted = faces.len();
    let mut i = 0;
    while i < stack.len() {
        let (f, from) = stack[i];
        let n = normal(f as usize);
        for (k, &g) in nb[f as usize].iter().enumerate() {
            if g as usize >= seen.len() || seen[g as usize] || dot(normal(g as usize), n) < 0.9 {
                continue;
            }
            let from = if i < painted { m.tri(f as usize)[k] } else { from };
            if m.tri(g as usize).iter().zip(&m.faces[g as usize]).all(|(v, i)| near.contains(i) || len(sub(*v, from)) < reach) {
                seen[g as usize] = true;
                out.push(g);
                stack.push((g, from));
            }
        }
        i += 1;
    }
    out
}

fn around(m: &Mesh, faces: &[u32]) -> Result<(Mesh, Used), String> {
    // kırık iki ayrı parçadaysa (kol tümüyle kopuk) yüzeyi sürdürmek aradaki boşluğu doldurmaz, uçları kapatır
    let shell = stats::shell_labels(m);
    let part = |f: u32| shell[m.faces[f as usize][0] as usize];
    if faces.iter().any(|&f| part(f) != part(faces[0])) {
        return Err(NOT_ENOUGH.into());
    }
    let mut x = m.clone();
    let (hurt, was) = (Hurt::new(m, faces), m.aabb());
    heal::heal(&mut x, faces)?;
    // geniş ağızlı kırıkta eğim dışarı sürüp taşabilir: böyle sonuç gösterilmez
    let (now, room) = (x.aabb(), 0.15 * hurt.size());
    if (0..3).any(|k| now.min[k] < was.min[k] - room || now.max[k] > was.max[k] + room) {
        return Err(NOT_ENOUGH.into());
    }
    Ok((x, Used::Around))
}

/// Kırık yüzeyin örnek noktaları ve kutusu
struct Hurt {
    points: Vec<[f32; 3]>,
    min: [f32; 3],
    max: [f32; 3],
}

impl Hurt {
    fn new(m: &Mesh, faces: &[u32]) -> Self {
        let all: Vec<u32> = faces.to_vec();
        let area: f32 = all.iter().map(|&f| area(m.tri(f as usize))).sum();
        let points = scatter(m, &all, (area / 3000.0).max(1e-9));
        let mut b = ([f32::MAX; 3], [f32::MIN; 3]);
        for v in all.iter().flat_map(|&f| m.tri(f as usize)) {
            for k in 0..3 {
                b.0[k] = b.0[k].min(v[k]);
                b.1[k] = b.1[k].max(v[k]);
            }
        }
        Self { points, min: b.0, max: b.1 }
    }
    fn size(&self) -> f32 {
        len(sub(self.max, self.min))
    }
}

fn area(t: [[f32; 3]; 3]) -> f32 {
    len(cross(sub(t[1], t[0]), sub(t[2], t[0]))) * 0.5
}

/// Yüzlere alanla orantılı, düzgün dağılmış noktalar (her `cell` mm² için bir; her koşuda aynı)
fn scatter(m: &Mesh, faces: &[u32], cell: f32) -> Vec<[f32; 3]> {
    let mut out = Vec::new();
    let (mut left, mut k) = (0.0f32, 0u32);
    for &f in faces {
        let t = m.tri(f as usize);
        left += area(t);
        while left >= cell {
            left -= cell;
            k = k.wrapping_add(1);
            let (mut u, mut v) = ((k as f32 * 0.754_877_7).fract(), (k as f32 * 0.569_840_3).fract());
            if u + v > 1.0 {
                (u, v) = (1.0 - u, 1.0 - v);
            }
            out.push([0, 1, 2].map(|i| t[0][i] + (t[1][i] - t[0][i]) * u + (t[2][i] - t[0][i]) * v));
        }
    }
    if out.is_empty() {
        out.extend(faces.iter().map(|&f| m.tri(f as usize)[0]));
    }
    out
}

// ---------------------------------------------------------------- simetri

#[derive(Clone, Copy)]
struct Plane {
    n: [f32; 3],
    d: f32,
}

impl Plane {
    fn flip(&self, p: [f32; 3]) -> [f32; 3] {
        let s = 2.0 * (dot(self.n, p) - self.d);
        [0, 1, 2].map(|k| p[k] - s * self.n[k])
    }
}

/// Simetrik 3×3 matrisin en küçük özdeğerinin yönü (Jacobi)
fn least_axis(mut a: [[f64; 3]; 3]) -> [f32; 3] {
    let mut v = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    for _ in 0..24 {
        for (p, q) in [(0, 1), (0, 2), (1, 2)] {
            if a[p][q].abs() < 1e-14 {
                continue;
            }
            let th = 0.5 * (2.0 * a[p][q]).atan2(a[q][q] - a[p][p]);
            let (s, c) = th.sin_cos();
            for k in 0..3 {
                let (x, y) = (a[k][p], a[k][q]);
                (a[k][p], a[k][q]) = (c * x - s * y, s * x + c * y);
            }
            for k in 0..3 {
                let (x, y) = (a[p][k], a[q][k]);
                (a[p][k], a[q][k]) = (c * x - s * y, s * x + c * y);
            }
            for r in &mut v {
                let (x, y) = (r[p], r[q]);
                (r[p], r[q]) = (c * x - s * y, s * x + c * y);
            }
        }
    }
    let k = (0..3).min_by(|&i, &j| a[i][i].total_cmp(&a[j][j])).unwrap();
    normalize([v[0][k] as f32, v[1][k] as f32, v[2][k] as f32])
}

/// Parçanın simetri düzlemleri: (düzlem, uyan nokta oranı)
fn symmetries(m: &Mesh, on: &Surface, hurt: &Hurt, tol: f32) -> Vec<(Plane, f32)> {
    let all: Vec<u32> = (0..m.faces.len() as u32).collect();
    let total: f32 = all.iter().map(|&f| area(m.tri(f as usize))).sum();
    let near = 0.02 * hurt.size();
    let broken = |p: [f32; 3]| (0..3).all(|k| p[k] >= hurt.min[k] - near && p[k] <= hurt.max[k] + near);
    // kırığın çevresi düzlemi yanıltmasın
    let pts: Vec<[f32; 3]> = scatter(m, &all, total / 4000.0).into_iter().filter(|p| !broken(*p)).collect();
    if pts.len() < 100 {
        return Vec::new();
    }
    let few: Vec<[f32; 3]> = pts.iter().step_by((pts.len() / 400).max(1)).copied().collect();
    let c = [0, 1, 2].map(|k| pts.iter().map(|p| p[k]).sum::<f32>() / pts.len() as f32);
    let mid = m.aabb().center();
    let size = len(m.aabb().size());
    // uzaklıkların en iyi %75'inin ortalaması: kopuk kısmın karşılığı olmayan noktalar sayılmaz
    let miss = |pl: &Plane, pts: &[[f32; 3]]| {
        let mut d: Vec<f32> = pts.iter().map(|p| { let q = pl.flip(*p); len(sub(on.closest(q), q)) }).collect();
        d.sort_by(f32::total_cmp);
        let n = (d.len() * 3 / 4).max(1);
        d[..n].iter().sum::<f32>() / n as f32
    };
    const DIRS: usize = 400;
    let mut first: Vec<(f32, Plane)> = (0..DIRS + 3)
        .into_par_iter()
        .flat_map_iter(|i| {
            let n = if i < 3 {
                let mut n = [0.0; 3];
                n[i] = 1.0;
                n
            } else {
                // yarım kürede düzgün dağılmış yönler
                let z = (i - 3) as f32 / DIRS as f32;
                let (r, a) = ((1.0 - z * z).sqrt(), i as f32 * 2.399_963);
                [r * a.cos(), r * a.sin(), z]
            };
            [c, mid].map(|c| Plane { n, d: dot(n, c) }).map(|p| (miss(&p, &few), p))
        })
        .collect();
    first.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut seeds: Vec<Plane> = Vec::new();
    for (_, p) in first {
        if seeds.iter().all(|s| dot(s.n, p.n).abs() < 0.985) {
            seeds.push(p);
            if seeds.len() == 24 {
                break;
            }
        }
    }
    crate::cancel::check();
    seeds
        .into_par_iter()
        .filter_map(|mut pl| {
            for turn in 0..24 {
                if turn % 8 == 0 {
                    // düzleme paralel uzun yüzler eşleşmeyi yavaşlatır: yer ayrıca taranır
                    let step = size * if turn == 0 { 0.01 } else { 0.0015 };
                    pl.d = (-10..=10).map(|k| pl.d + k as f32 * step).map(|d| (miss(&Plane { n: pl.n, d }, &few), d)).min_by(|a, b| a.0.total_cmp(&b.0)).unwrap().1;
                }
                let mut pairs: Vec<(f32, [f32; 3], [f32; 3])> = pts.iter().step_by(3).map(|p| { let q = pl.flip(*p); let r = on.closest(q); (len(sub(q, r)), *p, r) }).collect();
                pairs.sort_by(|a, b| a.0.total_cmp(&b.0));
                pairs.truncate((pairs.len() * 3 / 4).max(3));
                let k = pairs.len() as f64;
                let mean = |f: fn(&(f32, [f32; 3], [f32; 3])) -> [f32; 3]| [0, 1, 2].map(|i| pairs.iter().map(|x| f(x)[i] as f64).sum::<f64>() / k);
                let (a, b) = (mean(|x| x.1), mean(|x| x.2));
                let mut s = [[0.0f64; 3]; 3];
                for (_, p, q) in &pairs {
                    for i in 0..3 {
                        for j in 0..3 {
                            let v = (p[i] as f64 - a[i]) * (q[j] as f64 - b[j]);
                            s[i][j] += v;
                            s[j][i] += v;
                        }
                    }
                }
                let n = least_axis(s);
                pl = Plane { n, d: (0..3).map(|i| n[i] * ((a[i] + b[i]) * 0.5) as f32).sum() };
            }
            // karşılığı kopan yere düşen noktalar simetriyi bozmaz
            let gap = 0.5 * hurt.size();
            let lost = |q: [f32; 3]| (0..3).all(|k| q[k] >= hurt.min[k] - gap && q[k] <= hurt.max[k] + gap);
            let (mut ok, mut all) = (0, 0);
            for p in &pts {
                let q = pl.flip(*p);
                let fits = len(sub(on.closest(q), q)) < tol;
                ok += fits as usize;
                all += (fits || !lost(q)) as usize;
            }
            let share = ok as f32 / all.max(1) as f32;
            (share > 0.85).then_some((pl, share))
        })
        .collect()
}

fn mirror(m: &Mesh, hurt: &Hurt) -> Result<Mesh, String> {
    let on = Surface::new(m);
    let tol = (0.005 * len(m.aabb().size())).max(0.02);
    let found = symmetries(m, &on, hurt, tol);
    // birden çok simetride kırığı en çok dolduran: kırığın aynası gövdenin ne kadar içinde
    let gain = |p: &Plane| {
        let few: Vec<_> = hurt.points.iter().step_by((hurt.points.len() / 500).max(1)).collect();
        few.par_iter()
            .map(|x| {
                let q = p.flip(**x);
                let (at, n) = on.closest_normal(q);
                -dot(sub(q, at), n)
            })
            .sum::<f32>()
            / few.len() as f32
    };
    let mut best: Vec<(f32, Plane)> = found.iter().map(|(p, share)| (gain(p) * share, *p)).filter(|x| x.0 > tol).collect();
    best.sort_by(|a, b| b.0.total_cmp(&a.0));
    if found.is_empty() {
        return Err(NO_MIRROR.into());
    }
    let mut why = Err(NOTHING.to_string());
    for (_, p) in best.into_iter().take(3) {
        crate::cancel::check();
        let mut t = m.clone();
        t.vertices.par_iter_mut().for_each(|v| *v = p.flip(*v));
        repair::flip_all(&mut t);
        why = fuse(m, &t, hurt, false);
        if why.is_ok() {
            break;
        }
    }
    why
}

// ---------------------------------------------------------------- düz yüzler

/// Kırığı çevreleyen düz yüzlerin arasında kalan hacim (kutunun içinde); çevre düz değilse yok
fn planes(m: &Mesh, faces: &[u32], hurt: &Hurt) -> Option<Mesh> {
    let hit: std::collections::HashSet<u32> = faces.iter().copied().collect();
    let tol = 0.01 * hurt.size();
    let mut sides: Vec<(Plane, f32)> = Vec::new();
    let (mut flat, mut total) = (0.0, 0.0);
    for (f, nb) in crate::topo::neighbors(&m.faces).iter().enumerate() {
        if hit.contains(&(f as u32)) {
            continue;
        }
        let t = m.tri(f);
        // kırıkla ortak kenarın boyu kadar söz hakkı
        let edge: f32 = (0..3).filter(|&k| hit.contains(&nb[k])).map(|k| len(sub(t[(k + 1) % 3], t[k]))).sum();
        if edge == 0.0 {
            continue;
        }
        total += edge;
        let n = normalize(cross(sub(t[1], t[0]), sub(t[2], t[0])));
        if n == [0.0; 3] {
            continue;
        }
        match sides.iter_mut().find(|(p, _)| dot(p.n, n) > 0.9986 && (dot(p.n, t[0]) - p.d).abs() < tol) {
            Some(s) => s.1 += edge,
            None => sides.push((Plane { n, d: dot(n, t[0]) }, edge)),
        }
    }
    sides.retain(|s| s.1 > 0.03 * total);
    // kırık yüzey düzlemin dışına taşıyorsa orası içbükey bir komşudur, sınır olamaz
    sides.retain(|(p, w)| {
        let ok = hurt.points.iter().filter(|x| dot(p.n, **x) <= p.d + tol).count() * 100 >= hurt.points.len() * 97;
        if ok {
            flat += w;
        }
        ok
    });
    if sides.is_empty() || sides.len() > 8 || flat < 0.7 * total {
        return None;
    }
    let grow = 0.35 * hurt.size();
    let size = [0, 1, 2].map(|k| hurt.max[k] - hurt.min[k] + 2.0 * grow);
    let mut t = shapes::make(shapes::Shape::Box, size, 4).ok()?;
    let (a, b) = (t.aabb().center(), [0, 1, 2].map(|k| (hurt.max[k] + hurt.min[k]) * 0.5));
    t.translate(sub(b, a));
    for (p, _) in &sides {
        t = match cut::cut_plane(&t, p.n, p.d, cut::Keep::Below) {
            Ok(x) => x,
            Err(_) => continue,
        };
    }
    Some(t)
}

// ---------------------------------------------------------------- çizim

fn drawn(points: &[[f32; 3]], dir: [f32; 3], hurt: &Hurt) -> Result<Mesh, String> {
    let dir = normalize(dir);
    if points.len() < 3 || dir == [0.0; 3] || points.iter().flatten().any(|x| !x.is_finite()) {
        return Err("Tamamlanacak biçimi en az üç nokta ile çizin".into());
    }
    let r = transform::align(dir, [0.0, 0.0, 1.0]);
    let to = |p: [f32; 3]| [0, 1, 2].map(|i| dot(r[i], p));
    let mut line: Vec<[f32; 2]> = points.iter().map(|&p| { let q = to(p); [q[0], q[1]] }).collect();
    let turn: f32 = (0..line.len()).map(|i| { let (a, b) = (line[i], line[(i + 1) % line.len()]); a[0] * b[1] - a[1] * b[0] }).sum();
    if turn < 0.0 {
        line.reverse();
    }
    let (lo, hi) = hurt.points.iter().map(|&p| to(p)[2]).fold((f32::MAX, f32::MIN), |a, z| (a.0.min(z), a.1.max(z)));
    // yüzle tam aynı düzlemde kalmasın diye değil: kırığın boyu tam alınır, düz yanlar uyuşur
    let mut t = text::extrude(&[vec![line]], (hi - lo).max(0.05))?;
    let b = t.aabb();
    t.translate([0.0, 0.0, lo - b.min[2]]);
    t.transform([0, 1, 2].map(|i| [r[0][i], r[1][i], r[2][i]]), [0.0; 3]);
    Ok(t)
}

// ---------------------------------------------------------------- kaynatma

/// `t`nin modelde olmayan, kırığa değen kısmını modele ekler. `bounded`: eksik kısım `t`nin dış kutusuna dayanıyorsa
/// sınırı bilinmiyordur, vazgeçilir.
fn fuse(m: &Mesh, t: &Mesh, hurt: &Hurt, bounded: bool) -> Result<Mesh, String> {
    // yalnız `t` ile modelin ortak bölgesi değil, `t`nin bütünü taranır: kopan parça kırıktan uzağa gidebilir
    let bb = t.aabb();
    let size = bb.size();
    let vol = size.iter().map(|&x| x as f64).product::<f64>().max(1e-9);
    let h = ((vol / 2.5e6).cbrt() as f32).max(len(size) / 600.0);
    let g = Grid { n: size.map(|x| (x / h) as usize + 8), o: [0, 1, 2].map(|i| bb.min[i] - h * [3.371, 3.293, 3.417][i]), h };
    let tol = 1.5 * h;
    let far = 4.0 * h;
    let ((in_t, near_t), (in_m, near_m)) = rayon::join(
        || rayon::join(|| inside(t, &g), || nearest(t, &g, far).0),
        || rayon::join(|| inside(m, &g), || nearest(m, &g, far).0),
    );
    crate::cancel::check();
    let n = in_t.len();
    // çekirdek: `t`nin içinde, modelden belirgin uzakta
    let core: Vec<bool> = (0..n).map(|i| in_t[i] && !in_m[i] && near_m[i] > tol * 0.7 && near_t[i] > 0.2 * h).collect();
    let step = [1, g.n[0], g.n[0] * g.n[1]];
    let cell = |p: [f32; 3]| [0, 1, 2].map(|k| ((p[k] - g.o[k]) / h).round());
    let mut keep = vec![false; n];
    let mut stack = Vec::new();
    for p in &hurt.points {
        let c = cell(*p);
        for dz in -3i32..=3 {
            for dy in -3i32..=3 {
                for dx in -3i32..=3 {
                    let q = [c[0] as i32 + dx, c[1] as i32 + dy, c[2] as i32 + dz];
                    if (0..3).all(|k| q[k] >= 0 && (q[k] as usize) < g.n[k]) {
                        let i = q[0] as usize + q[1] as usize * step[1] + q[2] as usize * step[2];
                        if core[i] && !keep[i] {
                            keep[i] = true;
                            stack.push(i);
                        }
                    }
                }
            }
        }
    }
    while let Some(i) = stack.pop() {
        for s in step {
            for j in [i.wrapping_sub(s), i + s] {
                if j < n && core[j] && !keep[j] {
                    keep[j] = true;
                    stack.push(j);
                }
            }
        }
    }
    let count = keep.iter().filter(|x| **x).count();
    if count < 8 {
        return Err(NOTHING.into());
    }
    if bounded {
        // kutunun düzlemlerle kesilmeyen yanına dayanan boşluk
        let b = [0, 1, 2].map(|k| [hurt.min[k] - 0.35 * hurt.size(), hurt.max[k] + 0.35 * hurt.size()]);
        let open = (0..n).filter(|&i| keep[i]).any(|i| {
            let p = g.pos(i % g.n[0], i / step[1] % g.n[1], i / step[2]);
            (0..3).any(|k| p[k] < b[k][0] + 1.5 * h || p[k] > b[k][1] - 1.5 * h)
        });
        if open {
            return Err(NOTHING.into());
        }
    }
    // çekirdeğin çevresi: modelin içine de girsin ki kaynasın
    let r = 3i32;
    let reach = 2.6 * h;
    let mut f = vec![-h; n];
    for i in (0..n).filter(|&i| keep[i]) {
        f[i] = reach;
        if step.iter().all(|&s| keep.get(i.wrapping_sub(s)) == Some(&true) && keep.get(i + s) == Some(&true)) {
            continue;
        }
        let c = [i % g.n[0], i / step[1] % g.n[1], i / step[2]];
        for dz in -r..=r {
            for dy in -r..=r {
                for dx in -r..=r {
                    let q = [c[0] as i32 + dx, c[1] as i32 + dy, c[2] as i32 + dz];
                    if (0..3).all(|k| q[k] > 0 && (q[k] as usize) < g.n[k] - 1) {
                        let j = q[0] as usize + q[1] as usize * step[1] + q[2] as usize * step[2];
                        f[j] = f[j].max(reach - h * ((dx * dx + dy * dy + dz * dz) as f32).sqrt());
                    }
                }
            }
        }
    }
    for x in &mut f {
        if x.abs() < h * 1e-3 {
            *x = -h * 1e-3;
        }
    }
    let mut zone = isosurface(&g, &f);
    zone.faces.iter_mut().for_each(|t| t.swap(1, 2));
    crate::cancel::check();
    let mut piece = boolean::boolean(t, &zone, boolean::Kind::Intersect)?;
    if let Some(c) = super::color::common(m) {
        super::color::fill(&mut piece, c);
    }
    crate::cancel::check();
    let out = boolean::boolean(m, &piece, boolean::Kind::Union)?;
    if out.faces.is_empty() {
        return Err(NOTHING.into());
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use boolean::Kind::Subtract;

    fn body(s: shapes::Shape, size: [f32; 3], at: [f32; 3]) -> Mesh {
        let mut m = shapes::make(s, size, 64).unwrap();
        let c = m.aabb().center();
        m.translate(sub(at, c));
        m
    }

    /// Kırılınca oluşan yeni yüzler
    fn wound(whole: &Mesh, m: &Mesh) -> Vec<u32> {
        let on = Surface::new(whole);
        (0..m.faces.len() as u32)
            .filter(|&f| {
                let t = m.tri(f as usize);
                let c = [0, 1, 2].map(|k| (t[0][k] + t[1][k] + t[2][k]) / 3.0);
                len(sub(on.closest(c), c)) > 1e-3
            })
            .collect()
    }

    fn check(whole: &Mesh, tool: &Mesh, way: &Way, want: Used, tol: f64) -> Mesh {
        let m = boolean::boolean(whole, tool, Subtract).unwrap();
        let (v0, v1) = (stats::compute(whole).volume, stats::compute(&m).volume);
        let (x, used) = mend(&m, &wound(whole, &m), way).unwrap();
        let s = stats::compute(&x);
        println!("{used:?}: bütün {v0:.1} kırık {v1:.1} onarılmış {:.1} kabuk {}", s.volume, s.shells);
        assert_eq!(used, want);
        assert!(s.watertight && s.shells == 1, "{s:?}");
        assert!((s.volume - v0).abs() < tol * (v0 - v1), "{} yerine {}", v0, s.volume);
        x
    }

    #[test]
    fn mirrored_arm_comes_back() {
        // iki kollu, ön ve arkası farklı parça: tek simetri düzlemi
        let mut w = body(shapes::Shape::Box, [20.0, 12.0, 30.0], [0.0, 0.0, 15.0]);
        for (s, at) in [([60.0, 6.0, 6.0], [0.0, 1.0, 22.0]), ([8.0, 9.0, 8.0], [0.0, -8.0, 9.0])] {
            w = boolean::boolean(&w, &body(shapes::Shape::Box, s, at), boolean::Kind::Union).unwrap();
        }
        let mut r = w.clone();
        r.transform(transform::align([0.0, 0.0, 1.0], normalize([0.3, 0.5, 0.8])), [5.0, 3.0, 1.0]);
        let mut tool = body(shapes::Shape::Sphere, [30.0; 3], [30.0, 1.0, 22.0]);
        tool.transform(transform::align([0.0, 0.0, 1.0], normalize([0.3, 0.5, 0.8])), [5.0, 3.0, 1.0]);
        check(&r, &tool, &Way::Auto, Used::Mirror, 0.05);
    }

    #[test]
    fn chipped_corner_of_a_wedge_gets_its_planes() {
        // simetrisi olmayan, düz yüzlü parça
        let mut w = body(shapes::Shape::Box, [40.0, 25.0, 15.0], [0.0; 3]);
        w = cut::cut_plane(&w, [0.5, 0.3, 0.9], 4.0, cut::Keep::Below).unwrap();
        w = cut::cut_plane(&w, [-0.2, 0.9, 0.1], 9.0, cut::Keep::Below).unwrap();
        let tool = body(shapes::Shape::Sphere, [9.0; 3], [-20.0, -12.5, -7.5]);
        check(&w, &tool, &Way::Auto, Used::Planes, 0.05);
    }

    #[test]
    fn sloppy_paint_is_enough() {
        let mut w = body(shapes::Shape::Box, [40.0, 25.0, 6.0], [0.0; 3]);
        w = boolean::boolean(&w, &body(shapes::Shape::Box, [6.0, 9.0, 9.0], [-9.0, 5.0, 3.0]), boolean::Kind::Union).unwrap();
        let m = boolean::boolean(&w, &body(shapes::Shape::Sphere, [16.0; 3], [20.0, 0.0, 0.0]), Subtract).unwrap();
        // kenardaki şerit boyanmamış
        let inner: Vec<u32> = wound(&w, &m).into_iter().filter(|&f| m.tri(f as usize).iter().all(|p| p[2].abs() < 2.6 && p[1].abs() < 6.6)).collect();
        assert!(!inner.is_empty());
        // fırça üst yüzün kenara yakın üçgenlerini de almış
        let mid = |f: u32| { let t = m.tri(f as usize); [0, 1, 2].map(|k| (t[0][k] + t[1][k] + t[2][k]) / 3.0) };
        let inner: Vec<u32> = (0..m.faces.len() as u32).filter(|&f| inner.contains(&f) || inner.iter().any(|&g| len(sub(mid(f), mid(g))) < 1.9)).collect();
        assert!(inner.iter().any(|&f| m.tri(f as usize).iter().all(|p| p[2] > 2.999)));
        let (x, used) = mend(&m, &inner, &Way::Auto).unwrap();
        let (a, b) = (stats::compute(&w).volume, stats::compute(&x));
        assert!(used != Used::Around && b.watertight && (a - b.volume).abs() < 30.0, "{used:?} {a} {b:?}");
    }

    #[test]
    fn drawing_fills_the_break() {
        let w = body(shapes::Shape::Box, [40.0, 25.0, 6.0], [0.0; 3]);
        let tool = body(shapes::Shape::Sphere, [16.0; 3], [20.0, 0.0, 0.0]);
        let points = vec![[8.0, -9.0, 30.0], [20.0, -9.0, 30.0], [20.0, 9.0, 30.0], [8.0, 9.0, 30.0]];
        check(&w, &tool, &Way::Draw { points, dir: [0.0, 0.0, -1.0] }, Used::Draw, 0.05);
    }

    #[test]
    fn severed_part_asks_for_a_drawing() {
        let w = body(shapes::Shape::Cylinder, [6.0, 6.0, 60.0], [0.0; 3]);
        let m = boolean::boolean(&w, &body(shapes::Shape::Sphere, [16.0; 3], [0.0; 3]), Subtract).unwrap();
        assert_eq!(mend(&m, &wound(&w, &m), &Way::Around).unwrap_err(), NOT_ENOUGH);
    }

    #[test]
    fn asymmetric_part_refuses_mirror() {
        let mut w = body(shapes::Shape::Box, [40.0, 25.0, 15.0], [0.0; 3]);
        w = boolean::boolean(&w, &body(shapes::Shape::Box, [6.0, 9.0, 30.0], [11.0, 5.0, 8.0]), boolean::Kind::Union).unwrap();
        w = cut::cut_plane(&w, [0.5, 0.3, 0.9], 9.0, cut::Keep::Below).unwrap();
        let m = boolean::boolean(&w, &body(shapes::Shape::Sphere, [9.0; 3], [-20.0, -12.5, -7.5]), Subtract).unwrap();
        assert!(mend(&m, &wound(&w, &m), &Way::Mirror).is_err());
        assert!(mend(&m, &[], &Way::Auto).is_err());
    }

    /// Gerçek modeli birkaç yerinden kırıp onarır, özgünüyle karşılaştırır:
    /// `MEND_FILES="a.stl;b.3mf" cargo test --profile fast-release -p mesh-core --lib mend_files -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn mend_files() {
        for f in std::env::var("MEND_FILES").unwrap().split(';') {
            let parts = crate::io::load_parts(std::path::Path::new(f)).unwrap();
            let mut w = parts.into_iter().map(|p| p.1).max_by_key(|m| m.faces.len()).unwrap();
            repair::auto_repair(&mut w);
            let (b, on, v0) = (w.aabb(), Surface::new(&w), stats::compute(&w).volume);
            let d = len(b.size());
            println!("{f}: {:?} mm, {} üçgen", b.size(), w.faces.len());
            // kutunun altı yanından yüzeye en yakın yer
            for (i, dir) in [[1.0, 0.2, 0.3], [-1.0, 0.1, 0.2], [0.1, 0.2, 1.0], [0.3, -1.0, 0.5f32]].into_iter().enumerate() {
                if std::env::var("MEND_CASE").is_ok_and(|c| !c.contains(&i.to_string())) {
                    continue;
                }
                let far = [0, 1, 2].map(|k| b.center()[k] + dir[k] * d);
                let at = on.closest(far);
                let tool = body(shapes::Shape::Sphere, [0.12 * d; 3], at);
                let Ok(m) = boolean::boolean(&w, &tool, Subtract) else { println!("  {i}: kırılamadı"); continue };
                let v1 = stats::compute(&m).volume;
                // yalnız küreyle açılan yüzey: gerçek modelde yuvarlama farkı taşıyan yüzler her yerde olabilir
                let hurt: Vec<u32> = wound(&w, &m).into_iter().filter(|&f| m.tri(f as usize).iter().all(|p| (len(sub(*p, at)) - 0.06 * d).abs() < 0.002 * d)).collect();
                let mut rim = m.clone();
                let cut: std::collections::HashSet<u32> = hurt.iter().copied().collect();
                rim.faces = (0..m.faces.len() as u32).filter(|f| !cut.contains(f)).map(|f| m.faces[f as usize]).collect();
                println!("  {i}: yer {at:?} kopan {:.0} mm³, ağız {:?}", v0 - v1, crate::ops::boundary_loops(&rim.faces).iter().map(|l| l.len()).collect::<Vec<_>>());
                let dump = std::env::var("MEND_OUT");
                if let Ok(d) = &dump {
                    crate::io::save(&m, std::path::Path::new(&format!("{d}/{i}_kirik.stl")), crate::io::Format::Stl, &Default::default()).unwrap();
                }
                for way in [Way::Auto, Way::Mirror, Way::Around] {
                    let t = std::time::Instant::now();
                    let r = mend(&m, &hurt, &way);
                    let secs = t.elapsed().as_secs_f32();
                    match r {
                        Err(e) => println!("  {i} {way:?}: {secs:.1}s RET {e}"),
                        Ok((x, used)) => {
                            let s = stats::compute(&x);
                            if let Ok(d) = &dump {
                                crate::io::save(&x, std::path::Path::new(&format!("{d}/{i}_{used:?}.stl")), crate::io::Format::Stl, &Default::default()).unwrap();
                            }
                            let on_x = Surface::new(&x);
                            // kopan yüzeyin onarılana uzaklığı ve onarılanın özgüne uzaklığı
                            let lost: Vec<f32> = w.vertices.iter().filter(|p| len(sub(**p, at)) < 0.06 * d).map(|p| len(sub(on_x.closest(*p), *p))).collect();
                            let out = x.vertices.iter().map(|p| len(sub(on.closest(*p), *p))).fold(0.0, f32::max);
                            println!("  {i} {way:?} -> {used:?}: {secs:.1}s kapalı {} parça {} kopan hacmin %{:.0}'i geri, sapma ort {:.3} en çok {:.3} dışarı {out:.3} mm", s.watertight, s.shells, 100.0 * (s.volume - v1) / (v0 - v1), lost.iter().sum::<f32>() / lost.len().max(1) as f32, lost.iter().fold(0.0f32, |a, x| a.max(*x)));
                        }
                    }
                }
            }
        }
    }
}
