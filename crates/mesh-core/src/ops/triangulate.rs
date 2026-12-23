//! Düzlemsel çokgen üçgenleme: kulak kırpma, delikler köprüyle dış sınıra bağlanır.
//! Delik kapama ve kesit kapağı kullanır.

use std::collections::HashMap;

pub type P2 = [f64; 2];

pub fn signed_area(p: &[P2]) -> f64 {
    let n = p.len();
    (0..n).map(|i| {
        let (a, b) = (p[i], p[(i + 1) % n]);
        a[0] * b[1] - b[0] * a[1]
    })
    .sum::<f64>()
        * 0.5
}

fn cross3(a: P2, b: P2, c: P2) -> f64 {
    (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
}

fn in_tri(p: P2, a: P2, b: P2, c: P2) -> bool {
    cross3(a, b, p) >= 0.0 && cross3(b, c, p) >= 0.0 && cross3(c, a, p) >= 0.0
}

pub fn point_in_poly(p: P2, poly: &[P2]) -> bool {
    let mut inside = false;
    let n = poly.len();
    let mut j = n - 1;
    for i in 0..n {
        let (a, b) = (poly[i], poly[j]);
        if (a[1] > p[1]) != (b[1] > p[1]) && p[0] < (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) + a[0] {
            inside = !inside;
        }
        j = i;
    }
    inside
}

fn seg_cross(a: P2, b: P2, c: P2, d: P2) -> bool {
    let (d1, d2) = (cross3(a, b, c), cross3(a, b, d));
    let (d3, d4) = (cross3(c, d, a), cross3(c, d, b));
    ((d1 > 0.0 && d2 < 0.0) || (d1 < 0.0 && d2 > 0.0)) && ((d3 > 0.0 && d4 < 0.0) || (d3 < 0.0 && d4 > 0.0))
}

/// Dış sınır (herhangi yön) + delikler. Dönen üçgenler: girdi noktalarının birleşik dizini
/// (önce dış, sonra delikler sırayla), saat yönü tersine (CCW) sarılı.
pub fn triangulate(outer: &[P2], holes: &[Vec<P2>]) -> Option<Vec<[usize; 3]>> {
    if outer.len() < 3 {
        return None;
    }
    let mut pts: Vec<P2> = outer.to_vec();
    // ring: noktaların dizinleri; dış CCW, delikler CW
    let mut ring: Vec<usize> = (0..outer.len()).collect();
    if signed_area(outer) < 0.0 {
        ring.reverse();
    }
    let mut hole_rings: Vec<Vec<usize>> = Vec::new();
    for h in holes {
        if h.len() < 3 {
            continue;
        }
        let base = pts.len();
        pts.extend_from_slice(h);
        let mut r: Vec<usize> = (base..base + h.len()).collect();
        if signed_area(h) > 0.0 {
            r.reverse();
        }
        hole_rings.push(r);
    }
    // en sağdaki deliği önce bağla
    hole_rings.sort_by(|a, b| {
        let mx = |r: &Vec<usize>| r.iter().map(|&i| pts[i][0]).fold(f64::NEG_INFINITY, f64::max);
        mx(b).total_cmp(&mx(a))
    });
    for hi in 0..hole_rings.len() {
        let h = hole_rings[hi].clone();
        let (mi, _) = h.iter().enumerate().max_by(|a, b| pts[*a.1][0].total_cmp(&pts[*b.1][0]))?;
        let m = pts[h[mi]];
        // görünür en yakın dış köşe
        let mut order: Vec<usize> = (0..ring.len()).collect();
        order.sort_by(|&a, &b| {
            let d = |i: usize| {
                let p = pts[ring[i]];
                let pen = if p[0] >= m[0] { 0.0 } else { 1e12 };
                (p[0] - m[0]).powi(2) + (p[1] - m[1]).powi(2) + pen
            };
            d(a).total_cmp(&d(b))
        });
        let others: Vec<&Vec<usize>> = hole_rings[hi + 1..].iter().collect();
        let visible = |vi: usize| {
            let v = pts[ring[vi]];
            // önceki deliklerin bağlandığı köşe çizgide birden çok kez geçer: `m`yi yalnız biri içeriden görür
            let n = ring.len();
            let (p, q) = (pts[ring[(vi + n - 1) % n]], pts[ring[(vi + 1) % n]]);
            let (left, right) = (cross3(v, q, m) > 0.0, cross3(p, v, m) > 0.0);
            if if cross3(p, v, q) >= 0.0 { !(left && right) } else { !(left || right) } {
                return false;
            }
            // yol üstünde başka köşe olmasın
            let d = [v[0] - m[0], v[1] - m[1]];
            let l2 = d[0] * d[0] + d[1] * d[1];
            let on = |r: &[usize]| {
                r.iter().any(|&k| {
                    let x = [pts[k][0] - m[0], pts[k][1] - m[1]];
                    let t = x[0] * d[0] + x[1] * d[1];
                    pts[k] != v && pts[k] != m && t > 0.0 && t < l2 && (d[0] * x[1] - d[1] * x[0]).abs() <= 1e-9 * l2
                })
            };
            if on(&ring) || on(&h) || others.iter().any(|o| on(o)) {
                return false;
            }
            let edges = |r: &[usize]| {
                (0..r.len()).all(|k| {
                    let (a, b) = (r[k], r[(k + 1) % r.len()]);
                    a == ring[vi] || b == ring[vi] || a == h[mi] || b == h[mi] || !seg_cross(m, v, pts[a], pts[b])
                })
            };
            edges(&ring) && edges(&h) && others.iter().all(|o| edges(o))
        };
        let vi = order.iter().copied().take(4000).find(|&vi| visible(vi)).unwrap_or(order[0]);
        // ring: ... V, M, delik..., M, V, ...
        let mut ins = Vec::with_capacity(h.len() + 2);
        for k in 0..=h.len() {
            ins.push(h[(mi + k) % h.len()]);
        }
        ins.push(ring[vi]);
        ring.splice(vi + 1..vi + 1, ins);
    }
    ear_clip(&pts, ring)
}

fn ear_clip(pts: &[P2], mut ring: Vec<usize>) -> Option<Vec<[usize; 3]>> {
    let mut out = Vec::with_capacity(ring.len());
    let mut guard = 0usize;
    let mut i = 0usize;
    while ring.len() > 3 {
        let n = ring.len();
        let (ia, ib, ic) = (ring[(i + n - 1) % n], ring[i % n], ring[(i + 1) % n]);
        let (a, b, c) = (pts[ia], pts[ib], pts[ic]);
        let convex = cross3(a, b, c) > 1e-14;
        let ear = convex
            && !ring.iter().any(|&k| {
                k != ia && k != ib && k != ic && pts[k] != a && pts[k] != b && pts[k] != c && in_tri(pts[k], a, b, c)
            });
        if ear {
            out.push([ia, ib, ic]);
            ring.remove(i % n);
            guard = 0;
            if i >= ring.len() {
                i = 0;
            }
        } else {
            i = (i + 1) % n;
            guard += 1;
            if guard > n {
                // ilerleme yok: dejenere/kendini kesen çokgen; en az kötü köşeyi kırp
                let k = (0..n)
                    .max_by(|&x, &y| {
                        let s = |j: usize| cross3(pts[ring[(j + n - 1) % n]], pts[ring[j]], pts[ring[(j + 1) % n]]);
                        s(x).total_cmp(&s(y))
                    })
                    .unwrap_or(0);
                if cross3(pts[ring[(k + n - 1) % n]], pts[ring[k]], pts[ring[(k + 1) % n]]) < -1e-9 {
                    return None;
                }
                out.push([ring[(k + n - 1) % n], ring[k], ring[(k + 1) % n]]);
                ring.remove(k);
                guard = 0;
                i = 0;
            }
        }
    }
    if ring.len() == 3 {
        out.push([ring[0], ring[1], ring[2]]);
    }
    Some(out)
}

/// `d`, CCW (a, b, c) üçgeninin çevrel çemberinin içinde mi
fn in_circle(a: P2, b: P2, c: P2, d: P2) -> bool {
    let r = |p: P2| {
        let (x, y) = (p[0] - d[0], p[1] - d[1]);
        (x, y, x * x + y * y)
    };
    let ((ax, ay, a2), (bx, by, b2), (cx, cy, c2)) = (r(a), r(b), r(c));
    let det = ax * (by * c2 - b2 * cy) - ay * (bx * c2 - b2 * cx) + a2 * (bx * cy - by * cx);
    // eşik ölçekten bağımsız: aynı çember üstündeki noktalar sonsuz çevrilmesin
    det > 1e-9 * a2.max(b2).max(c2).powi(2)
}

/// CCW üçgenlemeyi kenar çevirerek Delaunay'a yaklaştırır (uzun ince üçgenler azalır). Sınır kenarları değişmez.
pub fn delaunay(pts: &[P2], tris: &mut [[usize; 3]]) {
    let key = |a: usize, b: usize| (a.min(b), a.max(b));
    let mut edges: HashMap<(usize, usize), Vec<usize>> = HashMap::new();
    for (i, t) in tris.iter().enumerate() {
        for k in 0..3 {
            edges.entry(key(t[k], t[(k + 1) % 3])).or_default().push(i);
        }
    }
    let mut stack: Vec<(usize, usize)> = edges.keys().copied().collect();
    stack.sort_unstable(); // sonuç her çalıştırmada aynı olsun
    let mut budget = tris.len() * 60 + 1000;
    while let Some(e) = stack.pop() {
        if budget == 0 {
            break;
        }
        budget -= 1;
        let Some(&[t0, t1]) = edges.get(&e).map(|v| v.as_slice()) else { continue };
        // t0 = (a, b, c), t1 = (b, a, d)
        let Some(k) = (0..3).find(|&k| key(tris[t0][k], tris[t0][(k + 1) % 3]) == e) else { continue };
        let (a, b, c) = (tris[t0][k], tris[t0][(k + 1) % 3], tris[t0][(k + 2) % 3]);
        let Some(&d) = tris[t1].iter().find(|&&x| x != a && x != b) else { continue };
        if d == c || edges.contains_key(&key(c, d)) {
            continue;
        }
        let (pa, pb, pc, pd) = (pts[a], pts[b], pts[c], pts[d]);
        let eps = 1e-12 * ((pc[0] - pd[0]).powi(2) + (pc[1] - pd[1]).powi(2));
        // yalnız dışbükey dörtgenin köşegeni çevrilebilir
        if cross3(pa, pd, pc) <= eps || cross3(pd, pb, pc) <= eps {
            continue;
        }
        let flat = cross3(pa, pb, pc) <= eps || cross3(pb, pa, pd) <= eps;
        if !flat && !in_circle(pa, pb, pc, pd) {
            continue;
        }
        tris[t0] = [a, d, c];
        tris[t1] = [d, b, c];
        edges.remove(&e);
        edges.insert(key(c, d), vec![t0, t1]);
        for (x, y, from, to) in [(a, d, t1, t0), (b, c, t0, t1)] {
            if let Some(i) = edges.get_mut(&key(x, y)).and_then(|v| v.iter_mut().find(|i| **i == from)) {
                *i = to;
            }
        }
        stack.extend([key(a, d), key(d, b), key(b, c), key(c, a)]);
    }
}

/// Çokgenin içine düzgün aralıklı noktalar ekler; `pts` ve `tris` büyür. Köşe renkleri uzun üçgenlerde
/// çizgi gibi görünmesin diye renkli kesit kapağında, eğim sürsün diye yamada kullanılır. En çok `max` nokta.
/// Ardından `delaunay` çağrılmalı.
pub fn add_interior_points(pts: &mut Vec<P2>, tris: &mut Vec<[usize; 3]>, max: usize) {
    let total: f64 = tris.iter().map(|t| cross3(pts[t[0]], pts[t[1]], pts[t[2]]) * 0.5).sum();
    if total <= 0.0 {
        return;
    }
    // sınır kenarları: yalnız bir üçgende geçenler
    let mut cnt: HashMap<(usize, usize), u32> = HashMap::new();
    for t in tris.iter() {
        for k in 0..3 {
            let (a, b) = (t[k], t[(k + 1) % 3]);
            *cnt.entry((a.min(b), a.max(b))).or_default() += 1;
        }
    }
    let border: Vec<(P2, P2)> = cnt.iter().filter(|(_, &c)| c == 1).map(|(&(a, b), _)| (pts[a], pts[b])).collect();
    let mean = border.iter().map(|(a, b)| (a[0] - b[0]).hypot(a[1] - b[1])).sum::<f64>() / border.len().max(1) as f64;
    let h = mean.max((total / max as f64).sqrt());
    let (mut lo, mut hi) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
    for p in pts.iter() {
        for i in 0..2 {
            lo[i] = lo[i].min(p[i]);
            hi[i] = hi[i].max(p[i]);
        }
    }
    let near_border = |p: P2| {
        border.iter().any(|(a, b)| {
            let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
            let t = (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / (dx * dx + dy * dy).max(1e-300)).clamp(0.0, 1.0);
            (a[0] + t * dx - p[0]).hypot(a[1] + t * dy - p[1]) < h * 0.5
        })
    };
    let (mut y, mut row) = (lo[1] + h * 0.5, 0);
    while y < hi[1] {
        let mut x = lo[0] + if row % 2 == 0 { h * 0.5 } else { h };
        while x < hi[0] {
            let p = [x, y];
            x += h;
            let inside = |t: &[usize; 3]| (0..3).all(|k| cross3(pts[t[k]], pts[t[(k + 1) % 3]], p) > 1e-9 * h * h);
            let Some(i) = tris.iter().position(inside) else { continue };
            if near_border(p) {
                continue;
            }
            let id = pts.len();
            pts.push(p);
            let [a, b, c] = tris[i];
            tris[i] = [a, b, id];
            tris.push([b, c, id]);
            tris.push([c, a, id]);
        }
        y += h * 0.866;
        row += 1;
    }
}

/// 3B döngü için izdüşüm düzlemi: Newell normali ve ona dik (u, v); u × v = n
pub fn plane_basis(p: &[[f32; 3]]) -> ([f64; 3], [f64; 3], [f64; 3]) {
    let mut n = [0.0f64; 3];
    for i in 0..p.len() {
        let (a, b) = (p[i], p[(i + 1) % p.len()]);
        n[0] += (a[1] as f64 - b[1] as f64) * (a[2] as f64 + b[2] as f64);
        n[1] += (a[2] as f64 - b[2] as f64) * (a[0] as f64 + b[0] as f64);
        n[2] += (a[0] as f64 - b[0] as f64) * (a[1] as f64 + b[1] as f64);
    }
    basis_from(n)
}

pub fn basis_from(n: [f64; 3]) -> ([f64; 3], [f64; 3], [f64; 3]) {
    let l = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt().max(1e-30);
    let n = [n[0] / l, n[1] / l, n[2] / l];
    let p = if n[0].abs() < 0.9 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] };
    let cr = |a: [f64; 3], b: [f64; 3]| [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
    let u = cr(p, n);
    let ul = (u[0] * u[0] + u[1] * u[1] + u[2] * u[2]).sqrt();
    let u = [u[0] / ul, u[1] / ul, u[2] / ul];
    let v = cr(n, u);
    (u, v, n)
}

pub fn project(p: [f32; 3], u: [f64; 3], v: [f64; 3]) -> P2 {
    let q = [p[0] as f64, p[1] as f64, p[2] as f64];
    [q[0] * u[0] + q[1] * u[1] + q[2] * u[2], q[0] * v[0] + q[1] * v[1] + q[2] * v[2]]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area(pts: &[P2], tris: &[[usize; 3]]) -> f64 {
        tris.iter().map(|t| cross3(pts[t[0]], pts[t[1]], pts[t[2]]) * 0.5).sum()
    }

    /// Aynı hizadaki ve art arda aynı köşeye bağlanan delikler
    #[test]
    fn many_holes_in_a_row() {
        let ring = |x: f64, y: f64, r: f64, n: usize| -> Vec<P2> { (0..n).map(|i| std::f64::consts::TAU * i as f64 / n as f64).map(|a| [x + r * a.cos(), y + r * a.sin()]).collect() };
        for (nx, ny, n) in [(6, 1, 32), (1, 6, 33), (7, 5, 32), (4, 4, 4), (9, 3, 7)] {
            let outer = vec![[0.0, 0.0], [nx as f64 * 10.0, 0.0], [nx as f64 * 10.0, ny as f64 * 10.0], [0.0, ny as f64 * 10.0]];
            let holes: Vec<Vec<P2>> = (0..nx * ny).map(|i| ring((i % nx) as f64 * 10.0 + 5.0, (i / nx) as f64 * 10.0 + 5.0, 3.0, n)).collect();
            let pts: Vec<P2> = outer.iter().copied().chain(holes.iter().flatten().copied()).collect();
            let t = triangulate(&outer, &holes).unwrap();
            let area: Vec<f64> = t.iter().map(|t| cross3(pts[t[0]], pts[t[1]], pts[t[2]]) / 2.0).collect();
            let want = signed_area(&outer) - holes.iter().map(|h| signed_area(h)).sum::<f64>();
            assert!((area.iter().sum::<f64>() - want).abs() < 1e-6 * want, "{nx}×{ny} {n}");
            assert!(area.iter().all(|a| *a > -1e-9), "{nx}×{ny} {n}");
            assert_eq!(t.len(), pts.len() + 2 * holes.len() - 2);
        }
    }

    #[test]
    fn delaunay_removes_slivers() {
        // çember içinde çember: alan korunmalı, en küçük açı büyümeli
        let ring = |r: f64, n: usize| -> Vec<P2> {
            (0..n).map(|i| i as f64 / n as f64 * std::f64::consts::TAU).map(|a| [r * a.cos(), r * a.sin()]).collect()
        };
        let (o, h) = (ring(10.0, 64), ring(6.0, 40));
        let mut pts = o.clone();
        pts.extend(h.iter().copied());
        let mut t = triangulate(&o, &[h]).unwrap();
        let min_angle = |p: &[P2], t: &[[usize; 3]]| {
            t.iter()
                .flat_map(|t| (0..3).map(|k| (p[t[k]], p[t[(k + 1) % 3]], p[t[(k + 2) % 3]])))
                .map(|(a, b, c)| cross3(a, b, c).atan2((b[0] - a[0]) * (c[0] - a[0]) + (b[1] - a[1]) * (c[1] - a[1])))
                .fold(f64::INFINITY, f64::min)
        };
        let (a0, n0, m0) = (area(&pts, &t), t.len(), min_angle(&pts, &t));
        delaunay(&pts, &mut t);
        assert_eq!(t.len(), n0);
        assert!((area(&pts, &t) - a0).abs() < 1e-9);
        let m1 = min_angle(&pts, &t);
        assert!(m1 > m0 && m1 > 0.1, "{m0} -> {m1}");
        let n = pts.len();
        add_interior_points(&mut pts, &mut t, 1200);
        delaunay(&pts, &mut t);
        assert!(pts.len() > n);
        assert!((area(&pts, &t) - a0).abs() < 1e-9);
        assert!(t.iter().all(|x| cross3(pts[x[0]], pts[x[1]], pts[x[2]]) > 0.0));
    }

    #[test]
    fn concave_and_hole() {
        // L şekli (CW verildi)
        let l: Vec<P2> = vec![[0., 0.], [0., 2.], [1., 2.], [1., 1.], [2., 1.], [2., 0.]];
        let t = triangulate(&l, &[]).unwrap();
        assert_eq!(t.len(), 4);
        assert!((area(&l, &t) - 3.0).abs() < 1e-9);
        // kare içinde kare delik: alan 16 - 4
        let o: Vec<P2> = vec![[0., 0.], [4., 0.], [4., 4.], [0., 4.]];
        let h: Vec<P2> = vec![[1., 1.], [3., 1.], [3., 3.], [1., 3.]];
        let t = triangulate(&o, &[h.clone()]).unwrap();
        let mut all = o.clone();
        all.extend(h);
        assert!((area(&all, &t) - 12.0).abs() < 1e-9, "{}", area(&all, &t));
        assert!(t.iter().all(|x| cross3(all[x[0]], all[x[1]], all[x[2]]) >= -1e-12));
    }
}
