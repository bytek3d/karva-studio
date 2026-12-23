//! Sadeleştirme: ikinci dereceden hata ölçütü ile kenar çökertme (Garland–Heckbert).
//! Sınırlar ek kısıt düzlemleriyle korunur; yüz dönmesi ve manifold bozan çökertmeler reddedilir.

use crate::mesh::Mesh;
use crate::stats::edge_key;
use std::cmp::Ordering;
use std::collections::{BinaryHeap, HashMap, HashSet};

#[derive(Clone, Copy, Default)]
struct Q([f64; 10]);

impl Q {
    fn plane(n: [f64; 3], d: f64, w: f64) -> Q {
        let [a, b, c] = n;
        Q([a * a * w, a * b * w, a * c * w, a * d * w, b * b * w, b * c * w, b * d * w, c * c * w, c * d * w, d * d * w])
    }
    fn add(&mut self, o: &Q) {
        for i in 0..10 {
            self.0[i] += o.0[i];
        }
    }
    fn eval(&self, p: [f64; 3]) -> f64 {
        let q = &self.0;
        let [x, y, z] = p;
        q[0] * x * x + 2. * q[1] * x * y + 2. * q[2] * x * z + 2. * q[3] * x + q[4] * y * y + 2. * q[5] * y * z + 2. * q[6] * y + q[7] * z * z
            + 2. * q[8] * z
            + q[9]
    }
    fn optimal(&self) -> Option<[f64; 3]> {
        let q = &self.0;
        let a = [[q[0], q[1], q[2]], [q[1], q[4], q[5]], [q[2], q[5], q[7]]];
        let b = [-q[3], -q[6], -q[8]];
        let det = a[0][0] * (a[1][1] * a[2][2] - a[1][2] * a[2][1]) - a[0][1] * (a[1][0] * a[2][2] - a[1][2] * a[2][0])
            + a[0][2] * (a[1][0] * a[2][1] - a[1][1] * a[2][0]);
        let scale = (q[0] + q[4] + q[7]).abs().max(1e-30);
        if det.abs() < 1e-9 * scale * scale * scale {
            return None;
        }
        let inv = 1.0 / det;
        let col = |c: usize| {
            let mut m = a;
            for r in 0..3 {
                m[r][c] = b[r];
            }
            (m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1]) - m[0][1] * (m[1][0] * m[2][2] - m[1][2] * m[2][0])
                + m[0][2] * (m[1][0] * m[2][1] - m[1][1] * m[2][0]))
                * inv
        };
        Some([col(0), col(1), col(2)])
    }
}

#[derive(PartialEq)]
struct Item {
    cost: f64,
    a: u32,
    b: u32,
    va: u32,
    vb: u32,
}
impl Eq for Item {}
impl Ord for Item {
    fn cmp(&self, o: &Self) -> Ordering {
        // küçük maliyet önce; eşitlikte köşe sırası: aynı model her seferinde aynı sadeleşsin
        o.cost.total_cmp(&self.cost).then_with(|| (o.a, o.b).cmp(&(self.a, self.b)))
    }
}
impl PartialOrd for Item {
    fn partial_cmp(&self, o: &Self) -> Option<Ordering> {
        Some(self.cmp(o))
    }
}

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn norm(a: [f64; 3]) -> f64 {
    dot(a, a).sqrt()
}

struct Dec {
    pos: Vec<[f64; 3]>,
    quad: Vec<Q>,
    vfaces: Vec<Vec<u32>>,
    faces: Vec<[u32; 3]>,
    alive: Vec<bool>,
    dead: Vec<bool>,
    ver: Vec<u32>,
    heap: BinaryHeap<Item>,
    /// köşeye düşen düzlemlerin toplam ağırlığı: maliyet / ağırlık = ortalama sapmanın karesi
    weight: Vec<f64>,
}

impl Dec {
    fn cost(&self, a: u32, b: u32) -> (f64, [f64; 3]) {
        let mut q = self.quad[a as usize];
        q.add(&self.quad[b as usize]);
        let (pa, pb) = (self.pos[a as usize], self.pos[b as usize]);
        let mid = [(pa[0] + pb[0]) * 0.5, (pa[1] + pb[1]) * 0.5, (pa[2] + pb[2]) * 0.5];
        let mut best = (f64::INFINITY, mid);
        let mut cands = [pa, pb, mid, mid];
        if let Some(o) = q.optimal() {
            // aşırı uzağa düşen çözümü alma
            let span = norm(sub(pa, pb)) * 2.0 + 1e-9;
            if norm(sub(o, mid)) < span {
                cands[3] = o;
            }
        }
        for c in cands {
            let e = q.eval(c);
            if e < best.0 {
                best = (e, c);
            }
        }
        // düz yüzeyde bütün maliyetler sıfırdır: kısa kenar önce, yoksa tek köşeye binlerce yüz bağlanır
        let e = sub(pa, pb);
        (best.0.max(0.0) + 1e-6 * dot(e, e).powi(2), best.1)
    }

    fn push(&mut self, a: u32, b: u32) {
        let (c, _) = self.cost(a, b);
        self.heap.push(Item { cost: c, a, b, va: self.ver[a as usize], vb: self.ver[b as usize] });
    }

    fn neighbors(&self, v: u32) -> Vec<u32> {
        let mut s = Vec::with_capacity(16);
        for &f in &self.vfaces[v as usize] {
            if self.alive[f as usize] {
                for &x in &self.faces[f as usize] {
                    if x != v {
                        s.push(x);
                    }
                }
            }
        }
        s.sort_unstable();
        s.dedup();
        s
    }

    /// a ← b çökertmesi iğne üçgen doğurur mu
    fn thins(&self, a: u32, b: u32, p: [f64; 3]) -> bool {
        let shape = |t: [[f64; 3]; 3]| {
            let e = (0..3).map(|k| { let d = sub(t[(k + 1) % 3], t[k]); dot(d, d) }).fold(0.0, f64::max);
            norm(cross(sub(t[1], t[0]), sub(t[2], t[0]))) / e.max(1e-30)
        };
        [a, b].iter().any(|&v| {
            self.vfaces[v as usize].iter().any(|&f| {
                let fc = self.faces[f as usize];
                if !self.alive[f as usize] || (fc.contains(&a) && fc.contains(&b)) {
                    return false;
                }
                let t = fc.map(|i| self.pos[i as usize]);
                let new = shape([0, 1, 2].map(|k| if fc[k] == v { p } else { t[k] }));
                new < 0.25 && new < shape(t)
            })
        })
    }

    /// a ← b çökertmesi geçerli mi
    fn valid(&self, a: u32, b: u32, p: [f64; 3]) -> bool {
        let (na, nb) = (self.neighbors(a), self.neighbors(b));
        let shared = na.iter().filter(|x| nb.binary_search(x).is_ok()).count();
        let edge_faces = self.vfaces[a as usize]
            .iter()
            .filter(|&&f| self.alive[f as usize] && self.faces[f as usize].contains(&b))
            .count();
        if edge_faces == 0 || edge_faces > 2 || shared != edge_faces {
            return false;
        }
        for &v in &[a, b] {
            for &f in &self.vfaces[v as usize] {
                let fc = self.faces[f as usize];
                if !self.alive[f as usize] || (fc.contains(&a) && fc.contains(&b)) {
                    continue;
                }
                let t = fc.map(|i| self.pos[i as usize]);
                let n0 = cross(sub(t[1], t[0]), sub(t[2], t[0]));
                let t2 = [0, 1, 2].map(|k| if fc[k] == v { p } else { t[k] });
                let n1 = cross(sub(t2[1], t2[0]), sub(t2[2], t2[0]));
                let (l0, l1) = (norm(n0), norm(n1));
                if l1 < 1e-14 || (l0 > 1e-14 && dot(n0, n1) / (l0 * l1) < 0.3) {
                    return false;
                }
            }
        }
        true
    }
}

/// Yüz sayısını yaklaşık `target` değerine indirir; son yüz sayısını döner
pub fn decimate(m: &mut Mesh, target: usize) -> usize {
    reduce(m, target, &[])
}

/// Yalnız `sel` yüzlerini sadeleştirir, `ratio` kadarı kalır; alanın sınırı ve dışı değişmez
pub fn decimate_region(m: &mut Mesh, sel: &[u32], ratio: f32) -> Result<(), String> {
    let mut on = vec![false; m.faces.len()];
    for &f in sel {
        *on.get_mut(f as usize).ok_or("Geçersiz yüz")? = true;
    }
    let mut locked = vec![false; m.vertices.len()];
    for (t, _) in m.faces.iter().zip(&on).filter(|x| !*x.1) {
        t.iter().for_each(|&v| locked[v as usize] = true);
    }
    let cut = (sel.len() as f32 * (1.0 - ratio.clamp(0.0, 1.0))) as usize;
    reduce(m, m.faces.len().saturating_sub(cut), &locked);
    Ok(())
}

/// `sel` yüzlerinde yüzeyi `tol` mm'den çok oynatmayan bütün fazla üçgenleri atar; alanın sınırı ve dışı değişmez
pub(crate) fn tidy(m: &mut Mesh, sel: &[u32], tol: f32) {
    let mut on = vec![false; m.faces.len()];
    sel.iter().for_each(|&f| on[f as usize] = true);
    let mut locked = vec![false; m.vertices.len()];
    for (t, _) in m.faces.iter().zip(&on).filter(|x| !*x.1) {
        t.iter().for_each(|&v| locked[v as usize] = true);
    }
    reduce_within(m, 4, &locked, tol as f64);
}

/// `locked` köşeler (boşsa hiçbiri) yerinde kalır
fn reduce(m: &mut Mesh, target: usize, locked: &[bool]) -> usize {
    reduce_within(m, target, locked, f64::INFINITY)
}

fn reduce_within(m: &mut Mesh, target: usize, locked: &[bool], tol: f64) -> usize {
    let held = |v: u32| locked.get(v as usize).is_some_and(|x| *x);
    let nv = m.vertices.len();
    if m.faces.len() <= target.max(4) {
        return m.faces.len();
    }
    let meter = crate::cancel::Meter::new();
    let mut d = Dec {
        pos: m.vertices.iter().map(|v| [v[0] as f64, v[1] as f64, v[2] as f64]).collect(),
        quad: vec![Q::default(); nv],
        vfaces: vec![Vec::new(); nv],
        faces: m.faces.clone(),
        alive: vec![true; m.faces.len()],
        dead: vec![false; nv],
        ver: vec![0; nv],
        heap: BinaryHeap::new(),
        weight: vec![0.0; nv],
    };
    // kenarlar sıralı; sınır (tek yüzlü) ve renk sınırı kenarları ayrıca tutulur
    let mut edges: Vec<(u32, u32)> = Vec::with_capacity(m.faces.len() * 3 / 2);
    let mut border: HashSet<(u32, u32)> = HashSet::new();
    crate::topo::edge_groups(&m.faces, |g| {
        let (f, k) = (m.faces[g[0].1 as usize / 3], g[0].1 as usize % 3);
        let e = edge_key(f[k], f[(k + 1) % 3]);
        edges.push(e);
        if g.len() == 1 {
            border.insert(e);
        }
    });
    for (i, f) in d.faces.iter().enumerate() {
        let t = f.map(|k| d.pos[k as usize]);
        let n = cross(sub(t[1], t[0]), sub(t[2], t[0]));
        let l = norm(n);
        if l > 0.0 {
            let n = [n[0] / l, n[1] / l, n[2] / l];
            let q = Q::plane(n, -dot(n, t[0]), l * 0.5);
            for &k in f {
                d.quad[k as usize].add(&q);
                d.weight[k as usize] += l * 0.5;
            }
        }
        for k in 0..3 {
            d.vfaces[f[k] as usize].push(i as u32);
        }
    }
    // renk sınırı da kenar gibi korunur: düz yüzeydeki yazı ve desen sadeleştirmede bozulmasın
    if let Some(c) = &m.face_colors {
        let mut first: HashMap<(u32, u32), crate::mesh::Rgba> = HashMap::with_capacity(edges.len());
        for (f, &c) in m.faces.iter().zip(c) {
            for k in 0..3 {
                let e = edge_key(f[k], f[(k + 1) % 3]);
                if *first.entry(e).or_insert(c) != c {
                    border.insert(e);
                }
            }
        }
    }
    // sınır kenarları: yüze dik kısıt düzlemi
    for f in d.faces.iter().filter(|_| !border.is_empty()) {
        let t = f.map(|k| d.pos[k as usize]);
        let fnrm = cross(sub(t[1], t[0]), sub(t[2], t[0]));
        if norm(fnrm) == 0.0 {
            continue;
        }
        for k in 0..3 {
            let (a, b) = (f[k], f[(k + 1) % 3]);
            if !border.contains(&edge_key(a, b)) {
                continue;
            }
            let e = sub(d.pos[b as usize], d.pos[a as usize]);
            let n = cross(e, fnrm);
            let l = norm(n);
            if l == 0.0 {
                continue;
            }
            let n = [n[0] / l, n[1] / l, n[2] / l];
            let q = Q::plane(n, -dot(n, d.pos[a as usize]), dot(e, e) * 1000.0);
            d.quad[a as usize].add(&q);
            d.quad[b as usize].add(&q);
        }
    }
    edges.sort_unstable();
    meter.at(0.1);
    for (a, b) in edges.into_iter().filter(|e| !held(e.0) && !held(e.1)) {
        d.push(a, b);
    }
    let mut alive = d.faces.len();
    let (first, left) = (alive, alive.saturating_sub(target).max(1) as f32);
    let mut cols = m.colors.clone();
    let mut step = 0u32;
    while alive > target {
        step = step.wrapping_add(1);
        if step % 4096 == 0 {
            meter.at(0.2 + 0.75 * (first - alive) as f32 / left);
        }
        let Some(it) = d.heap.pop() else { break };
        let (a, b) = (it.a, it.b);
        if d.dead[a as usize] || d.dead[b as usize] || d.ver[a as usize] != it.va || d.ver[b as usize] != it.vb {
            continue;
        }
        let (c, p) = d.cost(a, b);
        let w = d.weight[a as usize] + d.weight[b as usize];
        if tol.is_finite() && (c > tol * tol * w || d.thins(a, b, p)) {
            continue;
        }
        if !d.valid(a, b, p) {
            continue;
        }
        // renk: yeni konuma yakın uç
        if let Some(c) = cols.as_mut() {
            if norm(sub(p, d.pos[b as usize])) < norm(sub(p, d.pos[a as usize])) {
                c[a as usize] = c[b as usize];
            }
        }
        d.pos[a as usize] = p;
        let qb = d.quad[b as usize];
        d.quad[a as usize].add(&qb);
        d.weight[a as usize] = w;
        let bf = std::mem::take(&mut d.vfaces[b as usize]);
        for f in bf {
            let fu = f as usize;
            if !d.alive[fu] {
                continue;
            }
            if d.faces[fu].contains(&a) {
                d.alive[fu] = false;
                alive -= 1;
            } else {
                for x in d.faces[fu].iter_mut() {
                    if *x == b {
                        *x = a;
                    }
                }
                d.vfaces[a as usize].push(f);
            }
        }
        d.dead[b as usize] = true;
        d.ver[a as usize] += 1;
        let alive_ref = &d.alive;
        d.vfaces[a as usize].retain(|&f| alive_ref[f as usize]);
        for n in d.neighbors(a).into_iter().filter(|&n| !held(n)) {
            d.push(a, n);
        }
    }
    m.vertices = d.pos.iter().map(|p| [p[0] as f32, p[1] as f32, p[2] as f32]).collect();
    if let Some(c) = m.face_colors.as_mut() {
        let mut it = d.alive.iter();
        c.retain(|_| *it.next().unwrap());
    }
    m.faces = d.faces.iter().zip(&d.alive).filter(|(_, &al)| al).map(|(f, _)| *f).collect();
    m.colors = cols;
    m.compact();
    m.faces.len()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stats::compute;

    /// Düz geniş yüzey: köşeler tek noktada toplanmamalı (eskiden süre karesel büyüyordu)
    #[test]
    fn flat_grid_stays_even() {
        let n = 200u32;
        let v = (0..=n).flat_map(|j| (0..=n).map(move |i| [i as f32, j as f32, 0.0])).collect();
        let id = |i: u32, j: u32| j * (n + 1) + i;
        let f = (0..n).flat_map(|j| (0..n).flat_map(move |i| [[id(i, j), id(i + 1, j), id(i + 1, j + 1)], [id(i, j), id(i + 1, j + 1), id(i, j + 1)]])).collect();
        let mut m = Mesh::new(v, f);
        decimate(&mut m, 20_000);
        let mut deg = vec![0; m.vertices.len()];
        m.faces.iter().flatten().for_each(|&v| deg[v as usize] += 1);
        assert!(*deg.iter().max().unwrap() < 40, "{:?}", deg.iter().max());
        assert!((compute(&m).area - 40_000.0).abs() < 1.0);
    }

    /// UV küre: kapalı, düzgün
    fn sphere(n: usize) -> Mesh {
        let mut v = vec![[0.0f32, 0.0, 10.0]];
        for i in 1..n {
            let th = std::f32::consts::PI * i as f32 / n as f32;
            for j in 0..2 * n {
                let ph = std::f32::consts::PI * j as f32 / n as f32;
                v.push([10.0 * th.sin() * ph.cos(), 10.0 * th.sin() * ph.sin(), 10.0 * th.cos()]);
            }
        }
        v.push([0.0, 0.0, -10.0]);
        let ring = |i: usize, j: usize| (1 + (i - 1) * 2 * n + j % (2 * n)) as u32;
        let last = (v.len() - 1) as u32;
        let mut f = Vec::new();
        for j in 0..2 * n {
            f.push([0, ring(1, j), ring(1, j + 1)]);
            f.push([last, ring(n - 1, j + 1), ring(n - 1, j)]);
        }
        for i in 1..n - 1 {
            for j in 0..2 * n {
                f.push([ring(i, j), ring(i + 1, j), ring(i + 1, j + 1)]);
                f.push([ring(i, j), ring(i + 1, j + 1), ring(i, j + 1)]);
            }
        }
        Mesh::new(v, f)
    }

    #[test]
    fn region_keeps_the_rest() {
        let mut m = sphere(24);
        let sel: Vec<u32> = (0..m.faces.len() as u32).filter(|&f| m.face_normal(f as usize)[2] > 0.3).collect();
        let low = |m: &Mesh| m.vertices.iter().filter(|v| v[2] < 1.0).count();
        let (n, before) = (m.faces.len(), low(&m));
        decimate_region(&mut m, &sel, 0.3).unwrap();
        assert!(m.faces.len() < n - sel.len() / 2);
        assert_eq!(low(&m), before);
        assert!(compute(&m).watertight);
    }

    #[test]
    fn sphere_reduces_and_stays_closed() {
        let mut m = sphere(40);
        let s0 = compute(&m);
        assert!(s0.watertight && s0.volume > 0.0);
        let n = decimate(&mut m, s0.faces / 5);
        let s = compute(&m);
        assert!(n <= s0.faces / 5 + 2, "{n}");
        assert!(s.watertight, "{s:?}");
        assert_eq!(s.flipped_edges, 0);
        assert!((s.volume - s0.volume).abs() / s0.volume < 0.03, "{} {}", s.volume, s0.volume);
    }
}
