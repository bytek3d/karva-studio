//! İnce duvarları kalınlaştırma: yalnız `min`den ince yerler iki yandan yarı yarıya kalınlaşır, kalan yüzey özgün kalır.

use super::hollow::{self, Grid};
use super::{boolean, refine, repair};
use crate::mesh::{cross, dot, len, sub, Mesh};
use crate::topo::{edge_groups, Surface, NONE};
use rayon::prelude::*;
use std::collections::{BinaryHeap, HashMap};

/// Eklenebilecek en çok üçgen
const MAX_ADDED: usize = 1_500_000;
/// En çok ızgara noktası
const MAX_CELLS: f64 = 1.0e7;

fn unit(v: [f32; 3]) -> [f32; 3] {
    let l = len(v);
    if l > 1e-20 { v.map(|x| x / l) } else { [0.0; 3] }
}

fn normal(t: [[f32; 3]; 3]) -> [f32; 3] {
    unit(cross(sub(t[1], t[0]), sub(t[2], t[0])))
}

/// Üçgenin k. köşesine yakın iç nokta; `k` 3: ortası
fn sample(t: [[f32; 3]; 3], k: usize) -> [f32; 3] {
    let w = [0, 1, 2].map(|i| if k == 3 { [0.36, 0.33, 0.31][i] } else if i == k { 0.9 } else { [0.055, 0.045][(i + 3 - k) % 3 - 1] });
    [0, 1, 2].map(|c| t[0][c] * w[0] + t[1][c] * w[1] + t[2][c] * w[2])
}

/// Yüzeyin `min`den ince kısmının oranı (0..1) ve en ince yer (mm)
pub fn thin(m: &Mesh, min: f32) -> (f32, f32) {
    let t = crate::topo::thickness(m);
    let area = |f: usize| {
        let t = m.tri(f);
        len(cross(sub(t[1], t[0]), sub(t[2], t[0]))) as f64
    };
    let all: f64 = (0..t.len()).map(area).sum();
    let bad: f64 = (0..t.len()).filter(|&f| t[f] < min).map(area).sum();
    ((bad / all.max(1e-12)) as f32, t.into_iter().fold(f32::INFINITY, f32::min))
}

/// Köşe düğümleri: aynı köşede ama keskin kenarla (~40°) ayrılan yüzler ayrı düğümdür. Yüz köşesi → düğüm, düğüm → köşe
fn nodes(m: &Mesh, n: &[[f32; 3]]) -> (Vec<u32>, Vec<u32>) {
    let mut root: Vec<u32> = (0..m.faces.len() as u32 * 3).collect();
    fn find(r: &mut [u32], mut i: u32) -> u32 {
        while r[i as usize] != i {
            r[i as usize] = r[r[i as usize] as usize];
            i = r[i as usize];
        }
        i
    }
    let next = |h: u32| h / 3 * 3 + (h + 1) % 3;
    edge_groups(&m.faces, |g| {
        let [x, y] = *g else { return };
        let (h, o) = (x.1, y.1);
        let (a, b) = (n[h as usize / 3], n[o as usize / 3]);
        // yönsüz (yoz) üçgen komşusuna katılır
        if dot(a, b) < 0.77 && len(a) > 0.0 && len(b) > 0.0 {
            return;
        }
        for (p, q) in [(h, next(o)), (next(h), o)] {
            let (p, q) = (find(&mut root, p), find(&mut root, q));
            root[p as usize] = q;
        }
    });
    let mut id = vec![NONE; root.len()];
    let mut at = Vec::new();
    let node = (0..root.len() as u32)
        .map(|h| {
            let r = find(&mut root, h) as usize;
            if id[r] == NONE {
                id[r] = at.len() as u32;
                at.push(m.faces[h as usize / 3][h as usize % 3]);
            }
            id[r]
        })
        .collect();
    (node, at)
}

/// Kırıntı ve gürültüden gelen değerler atılır: aynı yöne bakan yakın çevrede yeterli alanı olmayan ölçüm silinir
fn steady(m: &Mesh, n: &[[f32; 3]], min: f32, need: &mut [[(f32, f32); 3]]) {
    let cell = min / 2.0;
    let key = |f: usize, k: usize| {
        let p = m.vertices[m.faces[f][k] as usize];
        let c = (0..3).fold(0, |b, i| if n[f][i].abs() > n[f][b].abs() { i } else { b });
        ([0, 1, 2].map(|i| (p[i] / cell).floor() as i32), (c * 2 + (n[f][c] < 0.0) as usize) as u8)
    };
    let mut sum: HashMap<([i32; 3], u8), [f32; 3]> = HashMap::new();
    for f in 0..need.len() {
        let t = m.tri(f);
        let a = len(cross(sub(t[1], t[0]), sub(t[2], t[0]))) / 6.0;
        for k in 0..3 {
            let (o, g) = need[f][k];
            let s = sum.entry(key(f, k)).or_default();
            s[0] += if o > 0.0 { a } else { 0.0 };
            s[1] += if g < min { a } else { 0.0 };
            s[2] += a;
        }
    }
    need.par_iter_mut().enumerate().for_each(|(f, q)| {
        for (k, q) in q.iter_mut().enumerate() {
            if q.0 <= 0.0 && q.1 >= min {
                continue;
            }
            let (c, d) = key(f, k);
            let mut s = [0.0; 3];
            for i in 0..27 {
                if let Some(x) = sum.get(&([c[0] + i % 3 - 1, c[1] + i / 3 % 3 - 1, c[2] + i / 9 - 1], d)) {
                    s = [s[0] + x[0], s[1] + x[1], s[2] + x[2]];
                }
            }
            // levhanın köşesinde çevre küçüktür: orada neredeyse hepsi ince olmalı
            let few = |a: f32| a < 0.3 * min * min && (a < 0.06 * min * min || a < 0.7 * s[2]);
            if few(s[0]) {
                q.0 = 0.0;
            }
            if few(s[1]) {
                q.1 = f32::INFINITY;
            }
        }
    });
}

#[derive(Debug, Clone, Copy)]
pub struct Thickened {
    /// ince yüzey oranı (0..1)
    pub before: f32,
    pub after: f32,
    /// model baştan örüldüyse ızgara adımı (mm)
    pub rebuilt: Option<f32>,
}

/// `min` mm'den ince duvarları o kalınlığa getirir: ince yerlere pürüzsüz bir takviye gövdesi örülüp modele kaynatılır,
/// kalın yerlerin yüzeyi hiç değişmez. `soft`: kalın yere geçiş uzun olur. Kama gibi incelen uçlar ve karşı yüzeye
/// değecek yerler zorlanmaz. `sel`: yalnız bu yüzlerdeki duvarlar (karşı yüzleriyle birlikte); boşsa hepsi.
pub fn thicken(m: &mut Mesh, min: f32, soft: bool, sel: &[u32]) -> Result<Thickened, String> {
    if !(min.is_finite() && min > 0.0 && min <= 100.0) {
        return Err("Geçersiz ölçü".into());
    }
    if sel.iter().any(|&f| f as usize >= m.faces.len()) {
        return Err("Geçersiz yüz".into());
    }
    // onarım yüz numaralarını değiştirir: alan yeriyle tutulur
    let area = (!sel.is_empty()).then(|| Surface::of(sel.iter().map(|&f| m.tri(f as usize)).collect()));
    let p = crate::cancel::Meter::new();
    if !crate::stats::compute(m).watertight {
        p.span(0.0, 0.25, || repair::auto_repair(m));
    }
    let first = thin(m, min * 0.95).0;
    let mut rebuilt = None;
    // ince yerlerdeki büyük üçgenler bölünür; bu ağ yalnız ölçüm içindir
    let mut fine = m.clone();
    let s = Surface::new(m);
    let size = m.aabb().size().map(|x| x + min);
    let h = (min / 8.0).max((size.iter().map(|&x| x as f64).product::<f64>() / MAX_CELLS).cbrt() as f32);
    let step = (min * 0.5).max(len(size) / 500.0);
    let limit = m.faces.len() + MAX_ADDED;
    let split = refine::split_where(
        &mut fine,
        limit,
        |m, f, _| {
            let t = m.tri(f);
            let e = [0, 1, 2].map(|k| len(sub(t[(k + 1) % 3], t[k])));
            let k = (0..3).fold(0, |b, k| if e[k] > e[b] { k } else { b });
            let n = normal(t);
            (e[k] > step && (0..4).any(|c| s.facing(sample(t, c), n, false) < min)).then_some(k)
        },
        |_, _| {},
    );
    if split.is_err() {
        return Err("Sonuç çok büyük olur; önce modeli sadeleştirin".into());
    }
    let floor = -1.5 * min;
    let Some((off, rim)) = offsets(&fine, &s, min, if soft { 0.25 } else { 1.0 }, h, floor, area.as_ref()) else {
        return Err(format!("{min} mm'den ince yer yok"));
    };
    p.at(0.4);
    let n = size.map(|x| (x / h) as usize + 6);
    if n.iter().map(|&x| x as f64).product::<f64>() > MAX_CELLS * 4.0 {
        return Err("Model bu işlem için çok ince uzun".into());
    }
    let lo = m.aabb().min;
    let g = Grid { n, o: [0, 1, 2].map(|i| lo[i] - min / 2.0 - h * [2.371, 2.293, 2.417][i]), h };
    let ins = hollow::inside(m, &g);
    p.at(0.45);
    let (mut d, near) = hollow::nearest(&fine, &g, 1.6 * min + 2.5 * h);
    p.at(0.55);
    let whole = d.clone();
    d.par_iter_mut().enumerate().for_each(|(x, d)| {
        let f = near[x] as usize;
        let off = if near[x] == NONE {
            floor
        } else {
            let (i, j, k) = (x % n[0], x / n[0] % n[1], x / n[0] / n[1]);
            let t = fine.tri(f);
            let q = crate::topo::closest_on(g.pos(i, j, k), t);
            // en yakın noktadaki taşma payı köşelerden karışır
            let c = cross(sub(t[1], t[0]), sub(t[2], t[0]));
            let a = dot(c, c).max(1e-20);
            let w = [0, 1, 2].map(|k| (dot(cross(sub(t[(k + 1) % 3], q), sub(t[(k + 2) % 3], q)), c) / a).clamp(0.0, 1.0));
            let sum = (w[0] + w[1] + w[2]).max(1e-6);
            (0..3).map(|k| off[f * 3 + k] * w[k]).sum::<f32>() / sum
        };
        let sd = if ins[x] { *d } else { -*d };
        *d = if off <= floor * 0.98 { -h } else { off + sd };
        if *d > 0.0 && off > 0.0 && !rim.is_empty() {
            // levhanın kenarında takviye yan yüzü geçmesin: en boy değişmez
            let (i, j, k) = (x % n[0], x / n[0] % n[1], x / n[0] / n[1]);
            let p = g.pos(i, j, k);
            let q = crate::topo::closest_on(p, fine.tri(f));
            let side = len(sub(q, rim.closest(q)));
            let v = sub(p, q);
            let beyond = side < 1e-3 && dot(v, normal(fine.tri(f))).abs() < 0.999 * len(v);
            *d = d.min(if beyond { -0.3 * h - len(v) } else { side - 0.3 * h });
        }
        if d.abs() < h * 1e-3 {
            *d = -h * 1e-3;
        }
    });
    let mut b = hollow::isosurface(&g, &d);
    p.at(0.62);
    b.faces.iter_mut().for_each(|t| t.swap(1, 2));
    if b.faces.is_empty() {
        return Err(format!("{min} mm'den ince yer yok"));
    }
    let color = super::color::common(m);
    // kendi içinden geçen (taranmış, bozuk) modelde kaynatma çözülemez: hiç denenmez
    let done = if boolean::crosses_itself(m) {
        None
    } else {
        b = p.span(0.62, 0.8, || lighter(b, 3));
        if let Some(c) = color {
            super::color::fill(&mut b, c);
        }
        boolean::boolean(m, &b, boolean::Kind::Union).ok()
    };
    p.at(0.82);
    match done {
        Some(r) => *m = r,
        None => {
            // bütünü aynı ızgaradan örülür
            for ((d, w), i) in d.iter_mut().zip(whole).zip(ins) {
                *d = d.max(if i { w } else { -w });
                if d.abs() < h * 1e-3 {
                    *d = -h * 1e-3;
                }
            }
            let mut all = hollow::isosurface(&g, &d);
            all.faces.iter_mut().for_each(|t| t.swap(1, 2));
            repair::remove_small_shells(&mut all, 0.2);
            *m = p.span(0.85, 0.96, || lighter(all, 4));
            if let Some(c) = color {
                super::color::fill(m, c);
            }
            rebuilt = Some(h);
        }
    }
    Ok(Thickened { before: first, after: thin(m, min * 0.95).0, rebuilt })
}

/// Düz yerlerdeki gereksiz ızgara üçgenlerini azaltır; ağ bozulursa olduğu gibi kalır
fn lighter(m: Mesh, by: usize) -> Mesh {
    let mut less = m.clone();
    super::decimate::decimate(&mut less, m.faces.len() / by);
    let s = crate::stats::compute(&less);
    if s.watertight && s.flipped_edges == 0 { less } else { m }
}

/// Yüz köşesi başına yüzeyin ne kadar dışa taşınacağı (mm; eksi: takviye yüzeyin altında kalır). İnce yer yoksa `None`.
/// Ayrıca kalınlaşan yüzle yerinde kalan yüz arasındaki dışbükey keskin kenarlar
fn offsets(m: &Mesh, s: &Surface, min: f32, slope: f32, h: f32, floor: f32, area: Option<&Surface>) -> Option<(Vec<f32>, Surface)> {
    let n: Vec<[f32; 3]> = (0..m.faces.len()).into_par_iter().map(|f| normal(m.tri(f))).collect();
    // yüz köşesi başına: eksik, dışarıdaki boşluk
    let mut need: Vec<[(f32, f32); 3]> = (0..m.faces.len())
        .into_par_iter()
        .map(|f| {
            let t = m.tri(f);
            [0, 1, 2].map(|k| {
                if len(n[f]) == 0.0 {
                    return (0.0, f32::INFINITY);
                }
                let p = sample(t, k);
                (((min - s.facing(p, n[f], false)) / 2.0).max(0.0), s.facing(p, n[f], true))
            })
        })
        .collect();
    steady(m, &n, min, &mut need);
    if let Some(a) = area {
        // duvarın seçilen yüzü ya da onun tam karşısı
        let near = |p: [f32; 3]| len(sub(a.closest(p), p)) < min * 0.02;
        need.par_iter_mut().enumerate().filter(|(_, x)| x.iter().any(|y| y.0 > 0.0)).for_each(|(f, x)| {
            let p = sample(m.tri(f), 3);
            let d = s.facing(p, n[f], false);
            if !near(p) && !(d.is_finite() && near([0, 1, 2].map(|k| p[k] - n[f][k] * d))) {
                x.iter_mut().for_each(|y| y.0 = 0.0);
            }
        });
    }
    crate::cancel::check();
    let (node, at) = nodes(m, &n);
    let mut off = vec![0.0f32; at.len()];
    let mut gap = vec![f32::INFINITY; at.len()];
    // aynı köşenin öbür düğümleri (keskin kenarın öteki yüzü)
    let mut same: Vec<Vec<u32>> = vec![Vec::new(); m.vertices.len()];
    at.iter().enumerate().for_each(|(i, &v)| same[v as usize].push(i as u32));
    let mut links: Vec<(u32, u32, f32)> = Vec::with_capacity(node.len() * 2);
    for f in 0..m.faces.len() {
        let t = m.tri(f);
        for k in 0..3 {
            let (i, j) = (node[f * 3 + k], node[f * 3 + (k + 1) % 3]);
            off[i as usize] = off[i as usize].max(need[f][k].0);
            gap[i as usize] = gap[i as usize].min(need[f][k].1);
            let l = len(sub(t[(k + 1) % 3], t[k]));
            links.push((i, j, l));
            links.push((j, i, l));
        }
    }
    if off.iter().all(|&o| o < min * 0.02) {
        return None;
    }
    off.iter_mut().filter(|o| **o <= 0.0).for_each(|o| *o = floor);
    // geçiş: pay, yüzey boyunca `slope` eğimle söner ve yüzeyin altına iner
    links.sort_unstable_by_key(|l| l.0);
    let mut start = vec![0u32; at.len() + 1];
    links.iter().for_each(|l| start[l.0 as usize + 1] += 1);
    (0..at.len()).for_each(|i| start[i + 1] += start[i]);
    // sıralama anahtarı artı sayı olmalı
    let bits = |o: f32| (o - floor).to_bits();
    let mut heap: BinaryHeap<(u32, u32)> = off.iter().enumerate().filter(|x| *x.1 > floor).map(|(i, o)| (bits(*o), i as u32)).collect();
    while let Some((b, i)) = heap.pop() {
        let i = i as usize;
        let o = off[i];
        if b != bits(o) {
            continue;
        }
        let mut give = |j: u32, v: f32| {
            if v > off[j as usize] + 1e-4 * min {
                off[j as usize] = v;
                heap.push((bits(v), j));
            }
        };
        for l in &links[start[i] as usize..start[i + 1] as usize] {
            give(l.1, o - slope * l.2);
        }
        for &j in &same[at[i] as usize] {
            give(j, o.min(-0.3 * h));
        }
    }
    let mut rim = Vec::new();
    edge_groups(&m.faces, |g| {
        let [x, y] = *g else { return };
        let (h, o) = (x.1 as usize, y.1 as usize);
        let (a, b) = (off[node[h] as usize], off[node[o] as usize]);
        if a.max(b) <= 0.0 || a.min(b) > 0.0 || dot(n[h / 3], n[o / 3]) >= 0.77 {
            return;
        }
        let (t, u) = (m.tri(h / 3), m.tri(o / 3));
        if dot(sub(u[(o % 3 + 2) % 3], t[h % 3]), n[h / 3]) < 0.0 {
            rim.push([t[h % 3], t[(h % 3 + 1) % 3]]);
        }
    });
    let off = node.iter().map(|&i| off[i as usize].min(gap[i as usize] * 0.4)).collect();
    Some((off, Surface::lines(rim.into_iter())))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::{boolean, shapes};
    use crate::stats;

    /// 1 mm levha 2 mm olur, eni boyu değişmez
    #[test]
    fn plate_grows_only_in_thickness() {
        let mut m = shapes::make(shapes::Shape::Box, [30.0, 20.0, 1.0], 4).unwrap();
        let r = thicken(&mut m, 2.0, true, &[]).unwrap();
        let (a, b) = (r.before, r.after);
        assert!(r.rebuilt.is_none());
        assert!(a > 0.8 && b < 0.06, "{a} {b}");
        let s = m.aabb().size();
        assert!((s[0] - 30.0).abs() < 0.01 && (s[1] - 20.0).abs() < 0.01 && (s[2] - 2.0).abs() < 0.03, "{s:?}");
        assert!(stats::compute(&m).watertight);
        assert!(thicken(&mut m, 1.5, true, &[]).is_err());
    }

    /// Yalnız fırçalanan yarı kalınlaşır; tek yüzü boyamak iki yüzü de alır
    #[test]
    fn brushed_half_only() {
        let mut m = shapes::make(shapes::Shape::Box, [40.0, 20.0, 1.0], 4).unwrap();
        for _ in 0..4 {
            crate::ops::smooth::subdivide(&mut m, 100_000).unwrap();
        }
        let c = m.aabb().center();
        let sel: Vec<u32> = (0..m.faces.len() as u32).filter(|&f| m.tri(f as usize).iter().all(|p| p[0] <= c[0] + 0.01 && p[2] > c[2] + 0.49)).collect();
        thicken(&mut m, 2.0, false, &sel).unwrap();
        let span = |lo: f32, hi: f32| {
            let z = m.vertices.iter().filter(|p| p[0] - c[0] > lo && p[0] - c[0] < hi).map(|p| p[2]);
            z.clone().fold(f32::MIN, f32::max) - z.fold(f32::MAX, f32::min)
        };
        assert!((span(-18.0, -4.0) - 2.0).abs() < 0.05 && (span(4.0, 18.0) - 1.0).abs() < 0.01, "{} {}", span(-18.0, -4.0), span(4.0, 18.0));
        assert!(stats::compute(&m).watertight);
    }

    /// İnce kanat kalınlaşır, bağlı olduğu kalın gövde yerinde kalır
    #[test]
    fn thick_part_stays() {
        let a = shapes::make(shapes::Shape::Box, [20.0, 20.0, 20.0], 4).unwrap();
        let mut b = shapes::make(shapes::Shape::Box, [30.0, 10.0, 1.0], 4).unwrap();
        let c = a.aabb().center();
        let d = b.aabb().center();
        b.translate([c[0] - d[0] + 20.0, c[1] - d[1], c[2] - d[2]]);
        let mut m = boolean::boolean(&a, &b, boolean::Kind::Union).unwrap();
        let (box0, vol) = (m.aabb().size(), stats::compute(&m).volume);
        let left = thicken(&mut m, 2.0, false, &[]).unwrap().after;
        let s = stats::compute(&m);
        assert!(s.watertight && left < 0.02, "{left} {s:?}");
        let grow = s.volume - vol;
        assert!((grow - 250.0).abs() < 25.0, "{grow}");
        assert!((0..3).all(|i| (m.aabb().size()[i] - box0[i]).abs() < 0.1), "{:?} {box0:?}", m.aabb().size());
    }
}
