//! Elle şekillendirme: fırça (çek, it, düzle, yumuşat, tut) ve düz yüzeyi it/çek.

use super::refine::refine;
use super::vertex_neighbors;
use crate::mesh::{cross, dot, len, normalize, sub, Mesh};
use crate::stats::edge_key;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

#[derive(Serialize, Debug, Clone, Copy, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub enum Brush {
    /// yüzeyi dışa kabartır
    Raise,
    /// içe çökertir
    Carve,
    /// fırça altını ortalama düzleme çeker
    Flatten,
    Smooth,
    /// ilk noktanın çevresini ilk noktadan son noktaya sürükler
    Grab,
}

const MAX_REFINE_EDGE: f32 = 0.18;

/// Fırça darbesi. `strength` 0..1. Etki fırça kenarına doğru yumuşakça azalır.
pub fn sculpt(m: &mut Mesh, points: &[[f32; 3]], radius: f32, strength: f32, brush: Brush) -> Result<(), String> {
    if points.is_empty() || !(radius > 0.0 && radius.is_finite()) {
        return Err("Geçersiz fırça".into());
    }
    let k = strength.clamp(0.0, 1.0);
    let at = if brush == Brush::Grab { &points[..1] } else { points };
    refine(m, at, radius, MAX_REFINE_EDGE);
    // köşenin darbeye en yakın noktası ve etkisi
    let r2 = radius * radius;
    let weight = |v: [f32; 3]| {
        let d2 = stroke_dist2(at, v, radius);
        let x = 1.0 - d2 / r2;
        if x > 0.0 { x * x } else { 0.0 }
    };
    let w: Vec<(u32, f32)> = m.vertices.iter().enumerate().map(|(i, &v)| (i as u32, weight(v))).filter(|x| x.1 > 0.0).collect();
    if w.is_empty() {
        return Ok(());
    }
    match brush {
        Brush::Raise | Brush::Carve => {
            let n = m.vertex_normals();
            // yön bölge genelinde ortalanır: keskin kenarda yüzeyler ayrışmasın, ince yerler kendini kesmesin
            let step = radius * 0.35 * k * if brush == Brush::Raise { 1.0 } else { -1.0 };
            let own = |i: u32| n[i as usize];
            let dirs: Vec<[f32; 3]> = w
                .iter()
                .map(|&(i, _)| {
                    let v = m.vertices[i as usize];
                    let mut s = own(i);
                    for &(j, wj) in w.iter().step_by((w.len() / 400).max(1)) {
                        let d = sub(m.vertices[j as usize], v);
                        let q = 1.0 - dot(d, d) / (r2 * 0.25);
                        // karşı yüz (ince levha) yönü bozmasın
                        if q > 0.0 && dot(own(i), own(j)) > 0.0 {
                            s = [0, 1, 2].map(|c| s[c] + own(j)[c] * q * wj);
                        }
                    }
                    normalize(s)
                })
                .collect();
            // levhanın arka yüzü sürüklenmesin: yalnız darbeyle aynı yöne bakan köşeler
            let front = facing(m, &n, at, radius);
            for (&(i, wi), d) in w.iter().zip(dirs) {
                if dot(own(i), front) > -0.2 {
                    let v = &mut m.vertices[i as usize];
                    *v = [0, 1, 2].map(|c| v[c] + d[c] * step * wi);
                }
            }
        }
        Brush::Flatten => {
            let n = m.vertex_normals();
            let f = facing(m, &n, at, radius);
            let on: Vec<_> = w.iter().copied().filter(|&(i, _)| dot(n[i as usize], f) > 0.0).collect();
            let sum: f32 = on.iter().map(|x| x.1).sum();
            if sum > 0.0 {
                let mut c = [0.0f32; 3];
                let mut dir = [0.0f32; 3];
                for &(i, wi) in &on {
                    for a in 0..3 {
                        c[a] += m.vertices[i as usize][a] * wi / sum;
                        dir[a] += n[i as usize][a] * wi;
                    }
                }
                let dir = normalize(dir);
                for (i, wi) in on {
                    let v = &mut m.vertices[i as usize];
                    let h = dot(sub(*v, c), dir) * k * wi.sqrt();
                    *v = [0, 1, 2].map(|a| v[a] - dir[a] * h);
                }
            }
        }
        Brush::Smooth => {
            let adj = vertex_neighbors(m);
            for _ in 0..(2.0 + 10.0 * k) as usize {
                let new: Vec<[f32; 3]> = w
                    .iter()
                    .map(|&(i, wi)| {
                        let (v, a) = (m.vertices[i as usize], &adj[i as usize]);
                        let c = a.iter().fold([0.0f32; 3], |s, &j| [0, 1, 2].map(|x| s[x] + m.vertices[j as usize][x] / a.len() as f32));
                        [0, 1, 2].map(|x| v[x] + (c[x] - v[x]) * 0.6 * wi)
                    })
                    .collect();
                for (&(i, _), v) in w.iter().zip(new) {
                    m.vertices[i as usize] = v;
                }
            }
        }
        Brush::Grab => {
            let d = sub(points[points.len() - 1], points[0]);
            for (i, wi) in w {
                let v = &mut m.vertices[i as usize];
                *v = [0, 1, 2].map(|c| v[c] + d[c] * wi);
            }
        }
    }
    Ok(())
}

/// Darbe çizgisine uzaklığın karesi. Fırça modelden çıkıp başka yere dönmüşse (büyük boşluk) araya çizgi çekilmez.
fn stroke_dist2(at: &[[f32; 3]], v: [f32; 3], r: f32) -> f32 {
    let mut best = f32::MAX;
    for (i, &p) in at.iter().enumerate() {
        let d = sub(v, p);
        best = best.min(dot(d, d));
        if let Some(&q) = at.get(i + 1) {
            let e = sub(q, p);
            let l2 = dot(e, e);
            if l2 > 1e-12 && l2 < r * r {
                let u = (dot(d, e) / l2).clamp(0.0, 1.0);
                let c = [0, 1, 2].map(|k| d[k] - e[k] * u);
                best = best.min(dot(c, c));
            }
        }
    }
    best
}

/// Darbe noktalarının üstündeki yüzeyin ortalama yönü
fn facing(m: &Mesh, n: &[[f32; 3]], at: &[[f32; 3]], r: f32) -> [f32; 3] {
    let near = (r * 0.3).powi(2);
    let mut s = [0.0f32; 3];
    for (v, n) in m.vertices.iter().zip(n) {
        if at.iter().any(|&p| dot(sub(*v, p), sub(*v, p)) < near) {
            s = [0, 1, 2].map(|c| s[c] + n[c]);
        }
    }
    normalize(s)
}

/// Tıklanan yüzü içeren düz bölge
fn flat_region(m: &Mesh, face: usize) -> HashSet<usize> {
    let mut by_edge: HashMap<(u32, u32), Vec<usize>> = HashMap::with_capacity(m.faces.len() * 2);
    for (i, f) in m.faces.iter().enumerate() {
        for k in 0..3 {
            by_edge.entry(edge_key(f[k], f[(k + 1) % 3])).or_default().push(i);
        }
    }
    let n = m.face_normal(face);
    let p = m.vertices[m.faces[face][0] as usize];
    let tol = m.aabb().size().iter().fold(0.0f32, |a, &x| a.max(x)) * 1e-4 + 1e-3;
    let mut out = HashSet::from([face]);
    let mut stack = vec![face];
    while let Some(f) = stack.pop() {
        for k in 0..3 {
            for &g in &by_edge[&edge_key(m.faces[f][k], m.faces[f][(k + 1) % 3])] {
                if !out.contains(&g) && m.tri(g).iter().all(|&v| dot(sub(v, p), n).abs() < tol) && dot(m.face_normal(g), n) > 0.99 {
                    out.insert(g);
                    stack.push(g);
                }
            }
        }
    }
    out
}

/// Birden çok düz yüzeyi, her birini kendi normali boyunca iter. `push_pull` yüz sırasını bozmaz: numaralar geçerli kalır
pub fn push_pull_all(m: &mut Mesh, faces: &[usize], dist: f32) -> Result<(), String> {
    let mut done: HashSet<usize> = HashSet::new();
    for &f in faces {
        if f >= m.faces.len() {
            return Err("Geçersiz yüz".into());
        }
        if !done.contains(&f) {
            done.extend(flat_region(m, f));
            push_pull(m, f, dist)?;
        }
    }
    Ok(())
}

/// Düz yüzeyi normali boyunca `dist` mm iter (+ dışa, − içe). Yan yüzler normale paralelse uzar/kısalır,
/// değilse yeni duvar örülür.
pub fn push_pull(m: &mut Mesh, face: usize, dist: f32) -> Result<(), String> {
    if face >= m.faces.len() || !dist.is_finite() {
        return Err("Geçersiz yüz".into());
    }
    if dist.abs() < 1e-4 {
        return Ok(());
    }
    let n = m.face_normal(face);
    if len(n) < 0.5 {
        return Err("Geçersiz yüz".into());
    }
    let reg = flat_region(m, face);
    let shift = |v: [f32; 3]| [0, 1, 2].map(|i| v[i] + n[i] * dist);
    let used: HashSet<u32> = reg.iter().flat_map(|&f| m.faces[f]).collect();
    // komşu yüzlerden biri normale paralel değilse köşe ikiye ayrılır
    let mut split: HashSet<u32> = HashSet::new();
    let mut room = f32::MAX;
    for f in (0..m.faces.len()).filter(|f| !reg.contains(f)) {
        let side = dot(m.face_normal(f), n).abs() < 1e-3;
        for v in m.faces[f] {
            if !used.contains(&v) {
                continue;
            }
            if !side {
                split.insert(v);
            } else if dist < 0.0 {
                // yan yüzün öbür ucuna kadar itilebilir
                for w in m.faces[f] {
                    let h = dot(sub(m.vertices[v as usize], m.vertices[w as usize]), n);
                    if h > 1e-3 {
                        room = room.min(h);
                    }
                }
            }
        }
    }
    if dist < 0.0 && -dist > room - 0.01 {
        return Err(format!("En çok {:.2} mm itilebilir", (room - 0.01).max(0.0)));
    }
    // karşı yüze çarpmasın
    if dist < 0.0 {
        let c = m.tri(face);
        let c = [0, 1, 2].map(|i| (c[0][i] + c[1][i] + c[2][i]) / 3.0);
        for f in (0..m.faces.len()).filter(|f| !reg.contains(f)) {
            if let Some(h) = ray(c, n.map(|x| -x), m.tri(f)) {
                if h > 1e-3 && h < -dist + 0.01 {
                    return Err(format!("En çok {:.2} mm itilebilir", (h - 0.01).max(0.0)));
                }
            }
        }
    }
    let mut twin: HashMap<u32, u32> = HashMap::new();
    for &v in &used {
        let p = shift(m.vertices[v as usize]);
        if split.contains(&v) {
            m.vertices.push(p);
            if let Some(c) = m.colors.as_mut() {
                c.push(c[v as usize]);
            }
            twin.insert(v, (m.vertices.len() - 1) as u32);
        } else {
            m.vertices[v as usize] = p;
        }
    }
    let new = |v: u32| twin.get(&v).copied().unwrap_or(v);
    let edges: HashSet<(u32, u32)> = reg.iter().flat_map(|&f| (0..3).map(move |k| (f, k))).map(|(f, k)| (m.faces[f][k], m.faces[f][(k + 1) % 3])).collect();
    let mut walls = Vec::new();
    for &(a, b) in edges.iter().filter(|&&(a, b)| !edges.contains(&(b, a))) {
        for t in [[a, b, new(b)], [a, new(b), new(a)]] {
            if t[0] != t[1] && t[1] != t[2] && t[0] != t[2] {
                walls.push(t);
            }
        }
    }
    let color = m.face_colors.as_ref().map(|c| c[face]);
    for &f in &reg {
        m.faces[f] = m.faces[f].map(new);
    }
    if let (Some(c), Some(k)) = (m.face_colors.as_mut(), color) {
        c.extend(std::iter::repeat_n(k, walls.len()));
    }
    m.faces.extend(walls);
    m.compact();
    Ok(())
}

/// Işının üçgene uzaklığı
pub(super) fn ray(o: [f32; 3], d: [f32; 3], t: [[f32; 3]; 3]) -> Option<f32> {
    let (e1, e2) = (sub(t[1], t[0]), sub(t[2], t[0]));
    let p = cross(d, e2);
    let det = dot(e1, p);
    if det.abs() < 1e-12 {
        return None;
    }
    let s = sub(o, t[0]);
    let u = dot(s, p) / det;
    let q = cross(s, e1);
    let v = dot(d, q) / det;
    (u >= 0.0 && v >= 0.0 && u + v <= 1.0).then(|| dot(e2, q) / det)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::io::tests::cube;
    use crate::stats::compute;

    fn block() -> Mesh {
        let mut m = cube();
        crate::ops::transform::scale(&mut m, [40., 30., 10.]).unwrap();
        m
    }

    fn top(m: &Mesh) -> usize {
        let z = m.aabb().max[2];
        (0..m.faces.len()).find(|&f| m.tri(f).iter().all(|v| (v[2] - z).abs() < 1e-3)).unwrap()
    }

    #[test]
    fn push_pull_box() {
        for d in [5.0f32, -4.0] {
            let mut m = block();
            let f = top(&m);
            push_pull(&mut m, f, d).unwrap();
            let s = compute(&m);
            // yan yüzler dik: yeni duvar gerekmez
            assert_eq!(s.faces, 12);
            assert!(s.watertight && (s.volume as f32 - 1200.0 * (10.0 + d)).abs() < 0.5, "{s:?}");
        }
        let mut m = block();
        let f = top(&m);
        assert!(push_pull(&mut m, f, -10.0).is_err());
    }

    #[test]
    fn push_pull_many() {
        // üst ve bir yan yüz birlikte; aynı yüzeyden iki yüz bir kez itilir
        let mut m = block();
        let t = top(&m);
        let b = m.aabb();
        let side = (0..m.faces.len()).find(|&f| m.tri(f).iter().all(|v| (v[0] - b.max[0]).abs() < 1e-3)).unwrap();
        let twin = (0..m.faces.len()).rfind(|&f| m.face_normal(f)[2] > 0.9).unwrap();
        assert_ne!(t, twin);
        push_pull_all(&mut m, &[t, side, twin], 2.0).unwrap();
        let s = compute(&m);
        assert!(s.watertight && (s.volume as f32 - 42.0 * 30.0 * 12.0).abs() < 0.5, "{s:?}");
    }

    #[test]
    fn push_pull_makes_walls() {
        // delik tabanı ve eğik yanlı yüz: köşeler ayrılmalı
        let mut m = block();
        let c = m.aabb().center();
        let zt = m.aabb().max[2];
        crate::ops::imprint::drill(&mut m, [c[0], c[1], zt], [0., 0., 1.], 8.0, 4.0, 0).unwrap();
        let v = compute(&m).volume as f32;
        let zf = m.aabb().max[2] - 4.0;
        let floor = (0..m.faces.len()).find(|&f| m.tri(f).iter().all(|v| (v[2] - zf).abs() < 1e-3)).unwrap();
        push_pull(&mut m, floor, 2.0).unwrap();
        let s = compute(&m);
        assert!(s.watertight && s.volume as f32 > v + 95.0, "{s:?}");

        let mut t = cube();
        t.transform([[20., 0., 0.], [0., 20., 0.], [0., 5., 20.]], [0.0; 3]);
        let f = (0..12).max_by(|&a, &b| m_dot(&t, a).total_cmp(&m_dot(&t, b))).unwrap();
        let v = compute(&t).volume as f32;
        push_pull(&mut t, f, 3.0).unwrap();
        let s = compute(&t);
        assert!(s.watertight && s.flipped_edges == 0 && s.volume as f32 > v + 1000.0, "{s:?}");
    }

    fn m_dot(m: &Mesh, f: usize) -> f32 {
        m.face_normal(f)[2]
    }

    #[test]
    fn brushes() {
        let b = block();
        let bb = b.aabb();
        let c = [bb.center()[0], bb.center()[1], bb.max[2]];
        let v0 = compute(&b).volume;
        for (brush, sign) in [(Brush::Raise, 1.0), (Brush::Carve, -1.0), (Brush::Flatten, 0.0), (Brush::Smooth, 0.0), (Brush::Grab, 1.0)] {
            let mut m = b.clone();
            let end = if brush == Brush::Grab { [c[0], c[1], c[2] + 3.0] } else { [c[0] + 4.0, c[1], c[2]] };
            sculpt(&mut m, &[c, end], 6.0, 0.5, brush).unwrap();
            let s = compute(&m);
            assert!(s.watertight && s.flipped_edges == 0, "{brush:?} {s:?}");
            let d = (s.volume - v0) as f64;
            assert!(if sign == 0.0 { d.abs() < 0.5 } else { d * sign > 20.0 }, "{brush:?} {d}");
            assert!((m.aabb().min[2] - bb.min[2]).abs() < 1e-4, "{brush:?}: alt yüz oynamamalı");
        }
        // kabartı yumuşatılınca alçalır
        let mut m = b.clone();
        sculpt(&mut m, &[c], 6.0, 1.0, Brush::Raise).unwrap();
        let h = m.aabb().max[2];
        sculpt(&mut m, &[c], 6.0, 1.0, Brush::Smooth).unwrap();
        assert!(m.aabb().max[2] < h - 0.05);
    }
}
