//! Düzlemdeki kapalı çizgilerin birleşimi: üst üste binen ve kendi üstünden geçen çizgilerden tek, temiz dış hat.
//! El yazısı tiplerinde harfler birbirine geçer; böyle bir çizgi yükseltilince gövde kendi içinden geçer.

use super::triangulate::{signed_area, P2};
use std::collections::{HashMap, HashSet};

/// mm başına ızgara adımı: kesişimler tam sayıya yuvarlanır, yön sınamaları kesindir
const GRID: f64 = 1e5;

type I2 = [i64; 2];

fn orient(a: I2, b: I2, c: I2) -> i128 {
    (b[0] - a[0]) as i128 * (c[1] - a[1]) as i128 - (b[1] - a[1]) as i128 * (c[0] - a[0]) as i128
}

/// `p`, a-b parçasının (uçları dışında) üstünde ya da bir ızgara adımı yakınında mı
fn on(p: I2, a: I2, b: I2) -> bool {
    if p == a || p == b {
        return false;
    }
    let d = [b[0] - a[0], b[1] - a[1]].map(|x| x as i128);
    let t = (p[0] - a[0]) as i128 * d[0] + (p[1] - a[1]) as i128 * d[1];
    let l2 = d[0] * d[0] + d[1] * d[1];
    let o = orient(a, b, p);
    t > 0 && t < l2 && o * o <= l2
}

/// Birbirini kesen parçaları kesişim noktalarından böler; bölünen yoksa false
fn split(edges: &mut Vec<(I2, I2)>) -> bool {
    let mut order: Vec<usize> = (0..edges.len()).collect();
    order.sort_unstable_by_key(|&i| edges[i].0[0].min(edges[i].1[0]));
    let mut cuts: Vec<Vec<I2>> = vec![Vec::new(); edges.len()];
    for (x, &i) in order.iter().enumerate() {
        let (a, b) = edges[i];
        let (right, low, high) = (a[0].max(b[0]) + 1, a[1].min(b[1]) - 1, a[1].max(b[1]) + 1);
        for &j in &order[x + 1..] {
            let (c, d) = edges[j];
            if c[0].min(d[0]) > right {
                break;
            }
            if c[1].min(d[1]) > high || c[1].max(d[1]) < low {
                continue;
            }
            let mut touch = false;
            for (p, u, v, k) in [(c, a, b, i), (d, a, b, i), (a, c, d, j), (b, c, d, j)] {
                if on(p, u, v) {
                    cuts[k].push(p);
                    touch = true;
                }
            }
            if touch {
                continue;
            }
            let (s, t) = (orient(a, b, c), orient(a, b, d));
            let (q, r) = (orient(c, d, a), orient(c, d, b));
            if s.signum() * t.signum() < 0 && q.signum() * r.signum() < 0 {
                let w = q as f64 / (q - r) as f64;
                let p = [0, 1].map(|k| a[k] + ((b[k] - a[k]) as f64 * w).round() as i64);
                for (k, (u, v)) in [(i, (a, b)), (j, (c, d))] {
                    if p != u && p != v {
                        cuts[k].push(p);
                    }
                }
            }
        }
    }
    let mut any = false;
    for i in 0..cuts.len() {
        if cuts[i].is_empty() {
            continue;
        }
        any = true;
        let (a, b) = edges[i];
        let along = |p: &I2| (p[0] - a[0]) as i128 * (b[0] - a[0]) as i128 + (p[1] - a[1]) as i128 * (b[1] - a[1]) as i128;
        cuts[i].sort_unstable_by_key(along);
        let mut from = a;
        for &p in cuts[i].iter().chain([&b]) {
            if p != from {
                if from == a {
                    edges[i] = (a, p);
                } else {
                    edges.push((from, p));
                }
                from = p;
            }
        }
    }
    any
}

/// Kapalı çizgilerin birleşimi. Dış sınırlar saat yönünün tersine, delikler saat yönünde olmalı; sonuç da öyledir.
pub fn union(loops: &[Vec<P2>]) -> Vec<Vec<P2>> {
    let mut edges: Vec<(I2, I2)> = Vec::new();
    for l in loops {
        let p: Vec<I2> = l.iter().map(|p| p.map(|x| (x * GRID).round() as i64)).collect();
        edges.extend((0..p.len()).map(|i| (p[i], p[(i + 1) % p.len()])).filter(|(a, b)| a != b));
    }
    for _ in 0..30 {
        crate::cancel::check();
        if !split(&mut edges) {
            break;
        }
    }
    // üst üste gelen parçalar tek parça: `w` = küçükten büyüğe gidenler − ters gidenler
    let mut net: HashMap<(I2, I2), i32> = HashMap::with_capacity(edges.len());
    for (a, b) in edges {
        *net.entry((a.min(b), a.max(b))).or_default() += if a < b { 1 } else { -1 };
    }
    let mut net: Vec<(I2, I2, i32)> = net.into_iter().filter(|x| x.1 != 0).map(|((a, b), w)| (a, b, w)).collect();
    net.sort_unstable();
    // yatay ışın sorgusu için y şeritleri
    let (lo, hi) = net.iter().fold((i64::MAX, i64::MIN), |s, e| (s.0.min(e.0[1]).min(e.1[1]), s.1.max(e.0[1]).max(e.1[1])));
    let rows = net.len().clamp(1, 4096) as i64;
    let row = |y: i64| if hi > lo { ((y - lo) as i128 * rows as i128 / ((hi - lo) as i128 + 1)) as usize } else { 0 };
    let mut strips: Vec<Vec<u32>> = vec![Vec::new(); rows as usize];
    for (i, (a, b, _)) in net.iter().enumerate() {
        for r in row(a[1].min(b[1]))..=row(a[1].max(b[1])) {
            strips[r].push(i as u32);
        }
    }
    let mut next: HashMap<I2, Vec<I2>> = HashMap::new();
    for (i, &(a, b, w)) in net.iter().enumerate() {
        // parçanın ortası (iki kat ölçekte) ve oradan +x'e giden ışının kestikleri
        let mid = [a[0] + b[0], a[1] + b[1]];
        let mut right = 0;
        for &j in &strips[row(mid[1].div_euclid(2))] {
            let (c, d, v) = net[j as usize];
            let (c, d) = (c.map(|x| x * 2), d.map(|x| x * 2));
            if j as usize == i || (c[1] <= mid[1]) == (d[1] <= mid[1]) {
                continue;
            }
            let up = c[1] < d[1];
            // ışın, noktanın sağından geçen parçayı keser
            if (orient(c, d, mid) > 0) == up {
                right += if up { v } else { -v };
            }
        }
        // solun sağa göre farkı `w`; +x yanı yukarı giden parçada sağ, aşağı gidende soldur
        let (l, r) = if b[1] > a[1] { (right + w, right) } else { (right, right - w) };
        match (l > 0, r > 0) {
            (true, false) => next.entry(a).or_default().push(b),
            (false, true) => next.entry(b).or_default().push(a),
            _ => {}
        }
    }
    let mut starts: Vec<I2> = next.keys().copied().collect();
    starts.sort_unstable();
    let mut out = Vec::new();
    for s in starts {
        while let Some(first) = next.get_mut(&s).and_then(|v| v.pop()) {
            let (mut path, mut from, mut at) = (vec![s], s, first);
            while at != s {
                path.push(at);
                let Some(ways) = next.get_mut(&at).filter(|v| !v.is_empty()) else { break };
                // köşede buluşan bölgeler ayrı kalsın: en soldaki yola dönülür
                let d = [at[0] - from[0], at[1] - from[1]];
                let turn = |p: &I2| {
                    let e = [p[0] - at[0], p[1] - at[1]].map(|x| x as f64);
                    let d = d.map(|x| x as f64);
                    (d[0] * e[1] - d[1] * e[0]).atan2(d[0] * e[0] + d[1] * e[1])
                };
                let k = (0..ways.len()).max_by(|&i, &j| turn(&ways[i]).total_cmp(&turn(&ways[j]))).unwrap();
                from = at;
                at = ways.swap_remove(k);
            }
            if at != s {
                continue;
            }
            // çizgi aynı noktadan iki kez geçiyorsa orada halkalara ayrılır
            for l in simple(path) {
                let l: Vec<P2> = l.into_iter().map(|p| p.map(|x| x as f64 / GRID)).collect();
                if l.len() > 2 && signed_area(&l).abs() > 1e-4 {
                    out.push(l);
                }
            }
        }
    }
    out
}

fn simple(path: Vec<I2>) -> Vec<Vec<I2>> {
    let (mut out, mut cur, mut seen) = (Vec::new(), Vec::<I2>::new(), HashSet::new());
    for p in path {
        if !seen.insert(p) {
            let i = cur.iter().position(|&q| q == p).unwrap();
            let ring = cur.split_off(i);
            ring[1..].iter().for_each(|q| {
                seen.remove(q);
            });
            out.push(ring);
        }
        cur.push(p);
    }
    out.push(cur);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(x: f64, y: f64, w: f64, h: f64) -> Vec<P2> {
        vec![[x, y], [x + w, y], [x + w, y + h], [x, y + h]]
    }
    fn area(l: &[Vec<P2>]) -> f64 {
        l.iter().map(|c| signed_area(c)).sum()
    }

    #[test]
    fn overlaps_holes_and_shared_edges() {
        // artı işareti
        let u = union(&[rect(-3.0, -1.0, 6.0, 2.0), rect(-1.0, -3.0, 2.0, 6.0)]);
        assert_eq!(u.len(), 1);
        assert!((area(&u) - 20.0).abs() < 1e-6 && u[0].len() == 12);
        // delikli kare; deliği yarıya kadar başka bir dikdörtgen örter
        let hole: Vec<P2> = rect(2.0, 2.0, 6.0, 6.0).into_iter().rev().collect();
        let u = union(&[rect(0.0, 0.0, 10.0, 10.0), hole, rect(1.0, 1.0, 4.0, 8.0)]);
        assert_eq!(u.len(), 2);
        assert!((area(&u) - (100.0 - 18.0)).abs() < 1e-6);
        // ortak kenarlı ve birebir aynı kareler
        let u = union(&[rect(0.0, 0.0, 2.0, 2.0), rect(2.0, 0.0, 2.0, 2.0), rect(0.0, 0.0, 2.0, 2.0)]);
        assert_eq!(u.len(), 1);
        assert!((area(&u) - 8.0).abs() < 1e-6);
        // yalnız köşeden değen iki kare ayrı kalır
        let u = union(&[rect(0.0, 0.0, 2.0, 2.0), rect(2.0, 2.0, 2.0, 2.0)]);
        assert_eq!(u.len(), 2);
    }

    #[test]
    fn line_crossing_itself() {
        // kendi üstünden iki kez dönen çember: içi dolu tek halka
        let n = 90;
        let c: Vec<P2> = (0..n).map(|i| { let a = i as f64 / n as f64 * 2.0 * std::f64::consts::TAU; let r = 5.0 + 0.8 * (a * 1.5).sin(); [r * a.cos(), r * a.sin()] }).collect();
        let u = union(&[c]);
        assert_eq!(u.iter().filter(|l| signed_area(l) > 0.0).count(), 1);
        assert!(area(&u) > 70.0 && area(&u) < 110.0, "{}", area(&u));
        for l in &u {
            for i in 0..l.len() {
                for j in i + 2..l.len() {
                    if i == 0 && j + 1 == l.len() {
                        continue;
                    }
                    let q = |k: usize| l[k % l.len()].map(|x| (x * GRID).round() as i64);
                    let (a, b, c, d) = (q(i), q(i + 1), q(j), q(j + 1));
                    assert!(orient(a, b, c).signum() * orient(a, b, d).signum() >= 0 || orient(c, d, a).signum() * orient(c, d, b).signum() >= 0);
                }
            }
        }
    }
}
