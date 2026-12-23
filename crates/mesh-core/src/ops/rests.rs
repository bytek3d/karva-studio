//! Modelin devrilmeden oturabileceği düzlemler: dışbükey kabuğun yüzleri.

use crate::mesh::{cross, dot, len, normalize, sub, Mesh};
use serde::Serialize;
use std::collections::{HashMap, HashSet};

/// Oturma yüzeyi; `outline` köşeleri yuvarlatılmış, içeri çekilmiş çevre
#[derive(Serialize, Debug, Clone)]
pub struct Rest {
    pub outline: Vec<[f32; 3]>,
    /// dışa bakan yön: tablaya bu yön döner
    pub dir: [f32; 3],
    /// modelin bu düzlemdeki bir köşesi
    pub point: [f32; 3],
}

const DEAD: u32 = u32::MAX;

struct Facet {
    v: [u32; 3],
    /// v[k]–v[k+1] kenarının komşusu
    nb: [u32; 3],
    n: [i64; 3],
    out: Vec<u32>,
    dead: bool,
}

/// Dışbükey kabuk. Köşeler tam sayı ızgaraya oturtulur, yön sınaması kesindir; hepsi bir düzlemdeyse boş
fn hull(p: &[[i64; 3]]) -> Vec<([u32; 3], [u32; 3])> {
    let d = |a: [i64; 3], b: [i64; 3]| [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    let x = |a: [i64; 3], b: [i64; 3]| [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
    let dt = |a: [i64; 3], b: [i64; 3]| (0..3).map(|k| a[k] as i128 * b[k] as i128).sum::<i128>();
    let ids = 0..p.len();
    let Some(a) = ids.clone().min_by_key(|&i| p[i]) else { return Vec::new() };
    let far = |f: &dyn Fn(usize) -> i128| ids.clone().max_by_key(|&i| f(i)).filter(|&i| f(i) > 0);
    let Some(b) = far(&|i| dt(d(p[i], p[a]), d(p[i], p[a]))) else { return Vec::new() };
    let Some(c) = far(&|i| (0..3).map(|k| (x(d(p[b], p[a]), d(p[i], p[a]))[k] as i128).abs()).sum()) else { return Vec::new() };
    let n = x(d(p[b], p[a]), d(p[c], p[a]));
    let Some(e) = far(&|i| dt(n, d(p[i], p[a])).abs()) else { return Vec::new() };
    let (a, mut b, mut c, e) = (a as u32, b as u32, c as u32, e as u32);
    if dt(n, d(p[e as usize], p[a as usize])) > 0 {
        std::mem::swap(&mut b, &mut c);
    }
    let facet = |v: [u32; 3], nb: [u32; 3]| {
        let q = v.map(|i| p[i as usize]);
        Facet { v, nb, n: x(d(q[1], q[0]), d(q[2], q[0])), out: Vec::new(), dead: false }
    };
    let above = |f: &Facet, i: u32| dt(f.n, d(p[i as usize], p[f.v[0] as usize]));
    // e, abc'nin arkasında
    let mut fs = vec![facet([a, b, c], [1, 2, 3]), facet([b, a, e], [0, 3, 2]), facet([c, b, e], [0, 1, 3]), facet([a, c, e], [0, 2, 1])];
    for i in 0..p.len() as u32 {
        if let Some(f) = fs.iter_mut().find(|f| above(f, i) > 0) {
            f.out.push(i);
        }
    }
    let mut todo: Vec<u32> = (0..4).collect();
    let mut seen: Vec<u32> = vec![DEAD; 4];
    let mut turn = 0;
    while let Some(s) = todo.pop() {
        if fs[s as usize].dead || fs[s as usize].out.is_empty() {
            continue;
        }
        crate::cancel::check();
        let top = *fs[s as usize].out.iter().max_by_key(|&&i| above(&fs[s as usize], i)).unwrap();
        turn += 1;
        // tepeden görünen yüzler ve onların çevresi
        let (mut front, mut stack, mut rim) = (vec![s], vec![s], Vec::new());
        seen[s as usize] = turn;
        while let Some(f) = stack.pop() {
            for k in 0..3 {
                let g = fs[f as usize].nb[k];
                if seen[g as usize] == turn {
                    continue;
                }
                if above(&fs[g as usize], top) > 0 {
                    seen[g as usize] = turn;
                    front.push(g);
                    stack.push(g);
                } else {
                    rim.push((fs[f as usize].v[k], fs[f as usize].v[(k + 1) % 3], g));
                }
            }
        }
        let base = fs.len() as u32;
        let start: HashMap<u32, u32> = rim.iter().enumerate().map(|(i, r)| (r.0, base + i as u32)).collect();
        let end: HashMap<u32, u32> = rim.iter().enumerate().map(|(i, r)| (r.1, base + i as u32)).collect();
        for (i, &(u, w, g)) in rim.iter().enumerate() {
            let id = base + i as u32;
            fs.push(facet([u, w, top], [g, start[&w], end[&u]]));
            seen.push(DEAD);
            let o = &mut fs[g as usize];
            let k = (0..3).find(|&k| o.v[k] == w && o.v[(k + 1) % 3] == u).unwrap();
            o.nb[k] = id;
            todo.push(id);
        }
        for f in front {
            fs[f as usize].dead = true;
            for i in std::mem::take(&mut fs[f as usize].out) {
                if let Some(g) = (base as usize..fs.len()).find(|&g| above(&fs[g], i) > 0) {
                    fs[g].out.push(i);
                }
            }
        }
    }
    // ölüleri at, komşuları yeniden numarala
    let mut to = vec![DEAD; fs.len()];
    let mut n = 0;
    for (i, f) in fs.iter().enumerate() {
        if !f.dead {
            to[i] = n;
            n += 1;
        }
    }
    fs.iter().filter(|f| !f.dead).map(|f| (f.v, f.nb.map(|g| to[g as usize]))).collect()
}

/// Düzlemdeki noktaların dışbükey çevresi (saat yönünün tersine)
fn hull2(mut p: Vec<[f32; 2]>) -> Vec<[f32; 2]> {
    p.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    p.dedup();
    let turn = |a: [f32; 2], b: [f32; 2], c: [f32; 2]| (b[0] - a[0]) as f64 * (c[1] - a[1]) as f64 - (b[1] - a[1]) as f64 * (c[0] - a[0]) as f64;
    let half = |it: &mut dyn Iterator<Item = [f32; 2]>| {
        let mut h: Vec<[f32; 2]> = Vec::new();
        for q in it {
            while h.len() > 1 && turn(h[h.len() - 2], h[h.len() - 1], q) <= 0.0 {
                h.pop();
            }
            h.push(q);
        }
        h.pop();
        h
    };
    let mut out = half(&mut p.iter().copied());
    out.extend(half(&mut p.iter().rev().copied()));
    out
}

/// Kabuğun köşesi olabilecek noktalar. Büyük modelde her yönün en uç noktalarından kurulan
/// kabuğun içinde kalanlar atılır; kesin kabuk kalanlardan kurulur
pub(super) fn outer(m: &Mesh) -> Vec<[f32; 3]> {
    use rayon::prelude::*;
    if m.vertices.len() < 100_000 {
        return m.vertices.clone();
    }
    let bb = m.aabb();
    let (c, size) = (bb.center(), len(bb.size()));
    let golden = std::f32::consts::PI * (3.0 - 5f32.sqrt());
    const DIRS: usize = 256;
    let dirs: Vec<[f32; 3]> = (0..DIRS)
        .map(|i| {
            let z = 1.0 - (2 * i + 1) as f32 / DIRS as f32;
            let r = (1.0 - z * z).sqrt();
            [r * (i as f32 * golden).cos(), r * (i as f32 * golden).sin(), z]
        })
        .collect();
    // sık örülü modelde kabuk için her köşe gerekmez: her yönün en uç noktaları ile seyrek bir örnek yeter
    let step = (m.vertices.len() / 250_000).max(1);
    let far = |d: &[f32; 3]| m.vertices.iter().map(|v| dot(*v, *d)).enumerate().fold((0, f32::MIN), |s, x| if x.1 > s.1 { x } else { s }).0;
    let mut left: Vec<[f32; 3]> = m.vertices.iter().step_by(step).copied().collect();
    if step > 1 {
        left.extend(dirs.par_iter().map(|d| m.vertices[far(d)]).collect::<Vec<_>>());
    }
    let mut dirs = dirs;
    // her tur kabuk yüzlerinin yönünde daha uzağa bakar: kaba kabuk gerçeğine yaklaşır
    for _ in 0..3 {
        let was = left.len();
        let Some((next, normals)) = shave(&left, &dirs, c, bb.min, size) else { break };
        (left, dirs) = (next, normals);
        if left.len() < 20_000 || left.len() * 10 > was * 9 {
            break;
        }
    }
    left
}

/// Noktaların `dirs` yönlerindeki uçlarından kurulan kabuğun dışında ya da üstünde kalanlar ve kabuğun yüz yönleri
fn shave(all: &[[f32; 3]], dirs: &[[f32; 3]], c: [f32; 3], min: [f32; 3], size: f32) -> Option<(Vec<[f32; 3]>, Vec<[f32; 3]>)> {
    use rayon::prelude::*;
    let k = (1u64 << 20) as f64 / size as f64;
    let far = |d: &[f32; 3]| all.iter().map(|v| dot(sub(*v, c), *d)).enumerate().fold((0, f32::MIN), |s, x| if x.1 > s.1 { x } else { s }).0;
    let ends: Vec<[f32; 3]> = dirs.par_iter().map(|d| all[far(d)]).collect();
    let q: Vec<[i64; 3]> = ends.iter().map(|v| [0, 1, 2].map(|i| ((v[i] - min[i]) as f64 * k).round() as i64)).collect::<HashSet<_>>().into_iter().collect();
    // sık örülmüş düz tabanın ortasındaki noktalar da atılsın diye yalnız düzlemi aşanlar kalır (uçların kendisi eklenir)
    let slack = -size * 3e-6;
    let planes: Vec<([f32; 3], f32)> = hull(&q)
        .iter()
        .map(|(v, _)| {
            // ince uzun yüzde f32 yönü sapar, düzlem gövdenin içinden geçerdi: tam sayılarla
            let t = v.map(|i| q[i as usize]);
            let (a, b) = ([0, 1, 2].map(|i| (t[1][i] - t[0][i]) as f64), [0, 1, 2].map(|i| (t[2][i] - t[0][i]) as f64));
            let n = [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
            let l = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
            let n = n.map(|x| x / l);
            (n.map(|x| x as f32), ((0..3).map(|i| n[i] * t[0][i] as f64).sum::<f64>() / k) as f32 - slack)
        })
        .collect();
    if planes.len() < 4 {
        return None;
    }
    let mut kept: Vec<[f32; 3]> = all.par_iter().filter(|v| planes.iter().any(|(n, d)| dot(*n, sub(**v, min)) > *d)).copied().collect();
    kept.extend(&ends);
    Some((kept, planes.into_iter().map(|x| x.0).collect()))
}

/// Oturma yüzeyleri, en genişten başlayarak. Çok dar ve çok küçükler atlanır
pub fn rests(m: &Mesh) -> Vec<Rest> {
    let bb = m.aabb();
    let size = len(bb.size());
    if m.vertices.is_empty() || !(size > 0.0) {
        return Vec::new();
    }
    let k = (1u64 << 20) as f64 / size as f64;
    let near = outer(m);
    let mut seen = HashSet::with_capacity(near.len());
    let mut from = Vec::new();
    let mut p = Vec::new();
    for v in &near {
        let q = [0, 1, 2].map(|i| ((v[i] - bb.min[i]) as f64 * k).round() as i64);
        if seen.insert(q) {
            from.push(*v);
            p.push(q);
        }
    }
    let h = hull(&p);
    let big: Vec<([f32; 3], f32)> = h
        .iter()
        .map(|(v, _)| {
            let t = v.map(|i| from[i as usize]);
            let n = cross(sub(t[1], t[0]), sub(t[2], t[0]));
            (normalize(n), len(n) * 0.5)
        })
        .collect();
    let total: f32 = big.iter().map(|x| x.1).sum();
    let mut order: Vec<usize> = (0..h.len()).collect();
    order.sort_by(|&a, &b| big[b].1.total_cmp(&big[a].1));
    let mut used = vec![false; h.len()];
    let mut out: Vec<(f32, bool, Rest)> = Vec::new();
    for s in order {
        if std::mem::replace(&mut used[s], true) || big[s].1 < total * 1e-5 {
            continue;
        }
        // tarama pürüzü: en büyük yüzle 1° içinde kalan komşular aynı yüzey sayılır
        let n = big[s].0;
        let (mut all, mut stack, mut area) = (vec![s], vec![s], big[s].1);
        while let Some(f) = stack.pop() {
            for g in h[f].1 {
                let g = g as usize;
                if !used[g] && dot(big[g].0, n) > 0.99985 {
                    used[g] = true;
                    area += big[g].1;
                    all.push(g);
                    stack.push(g);
                }
            }
        }
        if area < total * 0.002 {
            continue;
        }
        let o = from[h[s].0[0] as usize];
        let u = normalize(cross(n, if n[0].abs() < 0.8 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] }));
        let w = cross(n, u);
        let mut ring = hull2(all.iter().flat_map(|&f| h[f].0).map(|i| sub(from[i as usize], o)).map(|q| [dot(q, u), dot(q, w)]).collect());
        if ring.len() < 3 {
            continue;
        }
        let long = ring.iter().flat_map(|a| ring.iter().map(move |b| (a[0] - b[0]).hypot(a[1] - b[1]))).fold(0.0, f32::max);
        if area / long < size * 0.006 {
            continue;
        }
        // köşeleri yuvarla, komşu yüzeye değmesin diye biraz içeri çek
        for _ in 0..4 {
            if ring.len() > 80 {
                break;
            }
            ring = (0..ring.len())
                .flat_map(|i| {
                    let (a, b) = (ring[i], ring[(i + 1) % ring.len()]);
                    [0.25, 0.75].map(|t| [0, 1].map(|k| a[k] + (b[k] - a[k]) * t))
                })
                .collect();
        }
        let c = [0, 1].map(|k| ring.iter().map(|q| q[k]).sum::<f32>() / ring.len() as f32);
        let outline = ring.iter().map(|q| [0, 1].map(|k| c[k] + (q[k] - c[k]) * 0.92)).map(|q| [0, 1, 2].map(|k| o[k] + u[k] * q[0] + w[k] * q[1])).collect();
        out.push((area, area / long < size * 0.025, Rest { outline, dir: n, point: o }));
    }
    out.sort_by(|a, b| b.0.total_cmp(&a.0));
    // kavisli yerin ince şeritleri: duruşu gösterilene çok yakınsa (12°) kalabalık etmesin
    let mut kept: Vec<Rest> = Vec::new();
    for (_, narrow, r) in out {
        if !narrow || kept.iter().all(|k| dot(k.dir, r.dir) < 0.978) {
            kept.push(r);
        }
    }
    kept.truncate(120);
    kept
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::shapes::{make, Shape};
    use crate::ops::transform::{lay_flat_dir, rotate_deg};

    #[test]
    fn box_has_six_rests() {
        let mut m = make(Shape::Box, [30.0, 20.0, 10.0], 4).unwrap();
        rotate_deg(&mut m, [20.0, 35.0, 50.0]);
        let r = rests(&m);
        assert_eq!(r.len(), 6);
        // en geniş yüzeye yatınca yükseklik 10 mm
        lay_flat_dir(&mut m, r[0].dir);
        assert!((m.aabb().size()[2] - 10.0).abs() < 1e-3 && m.aabb().min[2].abs() < 1e-4);
    }

    #[test]
    fn hull_holds_every_vertex() {
        for (shape, sides) in [(Shape::Sphere, 48), (Shape::Torus, 40), (Shape::Cylinder, 64), (Shape::Cone, 33)] {
            let m = make(shape, [40.0, 12.0, 30.0], sides).unwrap();
            let p: Vec<[i64; 3]> = m.vertices.iter().map(|v| v.map(|x| (x * 5000.0).round() as i64)).collect();
            let h = hull(&p);
            assert!(!h.is_empty());
            for (v, nb) in &h {
                let q = v.map(|i| p[i as usize].map(|x| x as f64));
                let n = {
                    let (a, b) = ([0, 1, 2].map(|k| q[1][k] - q[0][k]), [0, 1, 2].map(|k| q[2][k] - q[0][k]));
                    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
                };
                let l = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
                assert!(p.iter().all(|x| (0..3).map(|k| n[k] * (x[k] as f64 - q[0][k])).sum::<f64>() <= l * 0.01));
                assert!(nb.iter().all(|&g| h[g as usize].1.iter().filter(|&&x| h[x as usize].0 == *v).count() == 1));
            }
        }
        // ince bölünmüş silindir yan yatabilir ama her şeridi ayrı gösterilmez
        let n = rests(&make(Shape::Cylinder, [20.0, 20.0, 30.0], 128).unwrap()).len();
        assert!((10..40).contains(&n), "{n}");
        // küre her yerinden değer: tek tek küçük yüzler gösterilmez
        assert!(rests(&make(Shape::Cylinder, [20.0, 20.0, 30.0], 32).unwrap()).len() >= 34);
    }

    /// İç noktaları önceden atmak sonucu değiştirmez
    #[test]
    fn outer_keeps_the_same_rests() {
        let mut m = make(Shape::Cylinder, [40.0, 30.0, 20.0], 48).unwrap();
        m.translate([7.0, -3.0, 11.0]);
        let was: Vec<_> = rests(&m).iter().map(|r| (r.dir, r.point)).collect();
        let c = m.aabb().center();
        let ring = m.vertices.clone();
        for i in 1..=(120_000 / ring.len()) {
            let t = 1.0 - i as f32 / 1e5 - 1e-4;
            m.vertices.extend(ring.iter().map(|v| [0, 1, 2].map(|k| c[k] + (v[k] - c[k]) * t)));
        }
        let kept = outer(&m).len();
        assert!(m.vertices.len() > 100_000 && kept < m.vertices.len() / 2, "{kept}");
        // eşit genişlikteki yüzlerin sırası değişebilir
        let now: Vec<_> = rests(&m).iter().map(|r| (r.dir, r.point)).collect();
        assert_eq!(now.len(), was.len());
        assert!(was.iter().all(|(d, p)| now.iter().any(|(e, q)| dot(*d, *e) > 0.99999 && dot(sub(*q, *p), *d).abs() < 0.01)));
    }

    #[test]
    fn flat_sheet_is_empty() {
        let m = Mesh { vertices: vec![[0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]], faces: vec![[0, 1, 2]], ..Default::default() };
        assert!(rests(&m).is_empty());
    }
}
