//! Yerel bölme: seçilen kenarlara nokta ekler, komşu üçgenleri de böler; ağ kapalı ve şekil aynı kalır.

use crate::mesh::{cross, dot, len, sub, Mesh};
use crate::stats::edge_key;
use rayon::prelude::*;
use std::collections::HashMap;

/// a-b kenarının `t` noktasına köşe ekler (köşe rengi aradeğerlenir)
pub(crate) fn add_on_edge(m: &mut Mesh, a: u32, b: u32, t: f32) -> u32 {
    let (p, q) = (m.vertices[a as usize], m.vertices[b as usize]);
    m.vertices.push([0, 1, 2].map(|i| p[i] + (q[i] - p[i]) * t));
    if let Some(c) = m.colors.as_mut() {
        let (x, y) = (c[a as usize], c[b as usize]);
        c.push([0, 1, 2, 3].map(|i| (x[i] as f32 + (y[i] as f32 - x[i] as f32) * t).round() as u8));
    }
    (m.vertices.len() - 1) as u32
}

/// `mid`: bölünecek kenar → üstündeki yeni köşe. Kenarı paylaşan bütün üçgenler bölünür.
/// `added`: sona eklenen her üçgen için bölünen üçgenin numarası
pub(crate) fn split_edges(m: &mut Mesh, mid: &HashMap<(u32, u32), u32>, mut added: impl FnMut(usize)) {
    // yalnız bölünen kenara değen yüzlere bakılır: büyük modelde her yüz için tabloya bakmak yavaş
    let mut near = vec![false; m.vertices.len()];
    for &(a, b) in mid.keys() {
        near[a as usize] = true;
        near[b as usize] = true;
    }
    for fi in 0..m.faces.len() {
        let f = m.faces[fi];
        if f.iter().filter(|&&v| near[v as usize]).count() < 2 {
            continue;
        }
        let e = [0, 1, 2].map(|k| mid.get(&edge_key(f[k], f[(k + 1) % 3])).copied());
        let mut add = |m: &mut Mesh, t: [u32; 3]| {
            added(fi);
            m.faces.push(t);
            if let Some(c) = m.face_colors.as_mut() {
                c.push(c[fi]);
            }
        };
        match e.iter().flatten().count() {
            0 => {}
            1 => {
                let k = (0..3).find(|&k| e[k].is_some()).unwrap();
                let (x, a, b, c) = (e[k].unwrap(), f[k], f[(k + 1) % 3], f[(k + 2) % 3]);
                m.faces[fi] = [a, x, c];
                add(m, [x, b, c]);
            }
            2 => {
                // bölünmeyen kenar c-a; b iki bölünen kenarın ortak köşesi
                let k = (0..3).find(|&k| e[(k + 2) % 3].is_none()).unwrap();
                let (x, y) = (e[k].unwrap(), e[(k + 1) % 3].unwrap());
                let (a, b, c) = (f[k], f[(k + 1) % 3], f[(k + 2) % 3]);
                m.faces[fi] = [x, b, y];
                add(m, [a, x, y]);
                add(m, [a, y, c]);
            }
            _ => {
                let [x, y, z] = e.map(|v| v.unwrap());
                m.faces[fi] = [x, y, z];
                add(m, [f[0], x, z]);
                add(m, [f[1], y, x]);
                add(m, [f[2], z, y]);
            }
        }
    }
}

/// `want(ağ, yüz, ilk yüz)` bölünecek kenarı (0..3) verdikçe böler. `after`: her turda, bölünen kenarlarla çağrılır.
/// Dönen: her yüzün başlangıçta içinde olduğu yüz. Üçgen sayısı `limit`i aşarsa hata.
pub(crate) fn split_where(
    m: &mut Mesh,
    limit: usize,
    want: impl Fn(&Mesh, usize, usize) -> Option<usize> + Sync,
    mut after: impl FnMut(&Mesh, &HashMap<(u32, u32), u32>),
) -> Result<Vec<u32>, ()> {
    let mut origin: Vec<u32> = (0..m.faces.len() as u32).collect();
    let mut check: Vec<u32> = origin.clone();
    while !check.is_empty() {
        crate::cancel::check();
        let src = &*m;
        let hit: Vec<(u32, usize)> = check.par_iter().filter_map(|&f| want(src, f as usize, origin[f as usize] as usize).map(|k| (f, k))).collect();
        let mut mid: HashMap<(u32, u32), u32> = HashMap::with_capacity(hit.len());
        for (f, k) in hit {
            let t = m.faces[f as usize];
            let (a, b) = (t[k], t[(k + 1) % 3]);
            mid.entry(edge_key(a, b)).or_insert_with(|| add_on_edge(m, a, b, 0.5));
        }
        check.clear();
        let mut last = u32::MAX;
        let mut next = origin.len() as u32;
        split_edges(m, &mid, |fi| {
            if last != fi as u32 {
                last = fi as u32;
                check.push(last);
            }
            check.push(next);
            next += 1;
            origin.push(origin[fi]);
        });
        after(m, &mid);
        if m.faces.len() > limit {
            return Err(());
        }
    }
    Ok(origin)
}

/// Noktanın üçgene uzaklığının karesi
pub(crate) fn dist2(p: [f32; 3], t: [[f32; 3]; 3]) -> f32 {
    let n = cross(sub(t[1], t[0]), sub(t[2], t[0]));
    let l = len(n);
    if l > 0.0 && (0..3).all(|k| dot(cross(sub(t[(k + 1) % 3], t[k]), sub(p, t[k])), n) >= 0.0) {
        return (dot(sub(p, t[0]), n) / l).powi(2);
    }
    (0..3)
        .map(|k| {
            let (e, d) = (sub(t[(k + 1) % 3], t[k]), sub(p, t[k]));
            let u = (dot(d, e) / dot(e, e).max(1e-20)).clamp(0.0, 1.0);
            let q = [0, 1, 2].map(|i| d[i] - e[i] * u);
            dot(q, q)
        })
        .fold(f32::MAX, f32::min)
}

/// Darbenin değdiği büyük üçgenleri kenarı `k * r` altına inene dek küçültür (en uzun kenarı bölerek; ağ kapalı ve şekil aynı kalır).
/// Bu olmadan CAD parçalarının büyük düz yüzlerinde boyanacak köşe bulunmaz.
pub fn refine(m: &mut Mesh, points: &[[f32; 3]], r: f32, k: f32) {
    const MAX_ADDED: usize = 400_000;
    let target = r * k;
    let limit = m.faces.len() + MAX_ADDED;
    let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
    for p in points {
        for i in 0..3 {
            lo[i] = lo[i].min(p[i] - r);
            hi[i] = hi[i].max(p[i] + r);
        }
    }
    for _ in 0..64 {
        let mut mid: HashMap<(u32, u32), u32> = HashMap::new();
        let src = &*m;
        let hit: Vec<(usize, usize)> = (0..m.faces.len())
            .into_par_iter()
            .filter_map(|fi| {
                let t = src.tri(fi);
                if (0..3).any(|i| t.iter().all(|v| v[i] < lo[i]) || t.iter().all(|v| v[i] > hi[i])) {
                    return None;
                }
                let e = [0, 1, 2].map(|k| len(sub(t[(k + 1) % 3], t[k])));
                let k = (0..3).fold(0, |b, k| if e[k] > e[b] { k } else { b });
                (e[k] > target && points.iter().any(|p| dist2(*p, t) <= r * r)).then_some((fi, k))
            })
            .collect();
        for (fi, k) in hit {
            let f = m.faces[fi];
            let (a, b) = (f[k], f[(k + 1) % 3]);
            mid.entry(edge_key(a, b)).or_insert_with(|| add_on_edge(m, a, b, 0.5));
        }
        if mid.is_empty() {
            return;
        }
        split_edges(m, &mid, |_| {});
        if m.faces.len() > limit {
            return;
        }
    }
}
