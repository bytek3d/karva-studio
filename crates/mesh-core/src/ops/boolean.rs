//! İki katının birleşimi, farkı ve kesişimi.
//!
//! 1. Köşeler tam sayı ızgaraya konur; "hangi tarafta" soruları i128 ile yuvarlamasız yanıtlanır.
//! 2. Üst üste binen yüzeyler (aynı hizadaki tabanlar gibi) belirsiz kalmasın diye ikinci katı birkaç mikron
//!    şişirilerek hesaplanır; çıktı köşeleri özgün ölçülerden alınır, yani sonuç şişmez.
//! 3. Kesişim noktası her zaman bir kenar ile bir yüzün noktasıdır ve bu çiftle adlandırılır: iki tarafta da
//!    aynı köşe kullanılır, ağ kapalı kalır.
//! 4. Kesişen yüzler çizgi boyunca bölünür (kısıtlı üçgenleme), parçalar sarım sayısıyla içeride/dışarıda ayrılır.

use super::repair;
use super::triangulate::P2;
use crate::mesh::{Mesh, Rgba, DEFAULT_COLOR};
use crate::stats::{edge_key, signed_volume};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Union,
    Subtract,
    Intersect,
}

type I3 = [i64; 3];
type D3 = [f64; 3];

/// mm başına ızgara adımı
const GRID: f64 = 262_144.0;
/// Bu kadar yakın köşeler sonuçta birleşir (mm)
const SNAP: f64 = 6e-4;
/// Bundan alçak üçgen sıfır alanlı sayılır (mm); büyüğünü çevirmek yüzeyi oynatır
const FLAT: f64 = 3e-5;
const TRIES: u32 = 6;

fn isub(a: I3, b: I3) -> [i128; 3] {
    [0, 1, 2].map(|i| (a[i] - b[i]) as i128)
}
fn icross(a: [i128; 3], b: [i128; 3]) -> [i128; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
fn idot(a: [i128; 3], b: [i128; 3]) -> i128 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn dsub(a: D3, b: D3) -> D3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn dcross(a: D3, b: D3) -> D3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
fn ddot(a: D3, b: D3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn lerp(a: D3, b: D3, t: f64) -> D3 {
    [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * t)
}
fn d3(v: [f32; 3]) -> D3 {
    v.map(|x| x as f64)
}

/// Değer sıfırsa, B'nin sonsuz küçük (ε, ε², ε³) kaydığı varsayılır: işaret `dir`in ilk sıfır olmayan bileşenidir
fn sign(v: i128, dir: [i128; 3], b_moves: i128) -> i128 {
    if v != 0 {
        return v.signum();
    }
    dir.iter().find(|x| **x != 0).map_or(0, |x| x.signum()) * b_moves
}

/// Sınanan katı: ızgara köşeleri, yüzler ve özgün konumlar
struct Side {
    grid: Vec<I3>,
    pos: Vec<D3>,
    faces: Vec<[u32; 3]>,
}

impl Side {
    /// `grow`: köşe normali boyunca kaydırma (mm); `jitter`: yozlaşmayı bozan rastgele kaydırma (mm)
    fn new(m: &Mesh, grow: f64, jitter: f64, seed: u64) -> Self {
        let normals = if grow > 0.0 { m.vertex_normals() } else { vec![[0.0; 3]; m.vertices.len()] };
        let mut s = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
        let mut rnd = || {
            s ^= s << 13;
            s ^= s >> 7;
            s ^= s << 17;
            (s >> 11) as f64 / (1u64 << 53) as f64 * 2.0 - 1.0
        };
        let grid = m
            .vertices
            .iter()
            .zip(&normals)
            .map(|(v, n)| [0, 1, 2].map(|i| ((v[i] as f64 + n[i] as f64 * grow + rnd() * jitter) * GRID).round() as i64))
            .collect();
        Self { grid, pos: m.vertices.iter().map(|v| d3(*v)).collect(), faces: m.faces.clone() }
    }

    fn tri(&self, f: usize) -> [I3; 3] {
        self.faces[f].map(|i| self.grid[i as usize])
    }

    fn bounds(&self, f: usize) -> (I3, I3) {
        let t = self.tri(f);
        ([0, 1, 2].map(|k| t[0][k].min(t[1][k]).min(t[2][k])), [0, 1, 2].map(|k| t[0][k].max(t[1][k]).max(t[2][k])))
    }
}

fn overlap(a: &(I3, I3), b: &(I3, I3)) -> bool {
    (0..3).all(|k| a.0[k] <= b.1[k] && b.0[k] <= a.1[k])
}

/// Yüz kutularının ikili ağacı
struct Tree {
    order: Vec<u32>,
    /// (kutu, aralık başı, sonu, sağ çocuk; 0 = yaprak). Sol çocuk hemen arkadadır.
    nodes: Vec<((I3, I3), u32, u32, u32)>,
}

impl Tree {
    fn new(boxes: &[(I3, I3)]) -> Self {
        let mut t = Self { order: (0..boxes.len() as u32).collect(), nodes: Vec::new() };
        t.build(boxes, 0, boxes.len());
        t
    }

    fn build(&mut self, boxes: &[(I3, I3)], a: usize, b: usize) {
        let mut bb = ([i64::MAX; 3], [i64::MIN; 3]);
        for &i in &self.order[a..b] {
            let x = &boxes[i as usize];
            for k in 0..3 {
                bb.0[k] = bb.0[k].min(x.0[k]);
                bb.1[k] = bb.1[k].max(x.1[k]);
            }
        }
        let me = self.nodes.len();
        self.nodes.push((bb, a as u32, b as u32, 0));
        if b - a <= 6 {
            return;
        }
        let axis = (0..3).max_by_key(|&k| bb.1[k] - bb.0[k]).unwrap();
        let mid = (a + b) / 2;
        self.order[a..b].select_nth_unstable_by_key(mid - a, |&i| boxes[i as usize].0[axis] + boxes[i as usize].1[axis]);
        self.build(boxes, a, mid);
        self.nodes[me].3 = self.nodes.len() as u32;
        self.build(boxes, mid, b);
    }

    fn query(&self, boxes: &[(I3, I3)], q: &(I3, I3), mut hit: impl FnMut(usize)) {
        let mut stack = vec![0usize];
        while let Some(i) = stack.pop() {
            let (bb, a, b, right) = &self.nodes[i];
            if !overlap(bb, q) {
                continue;
            }
            if *right == 0 {
                for &f in &self.order[*a as usize..*b as usize] {
                    if overlap(&boxes[f as usize], q) {
                        hit(f as usize);
                    }
                }
            } else {
                stack.push(i + 1);
                stack.push(*right as usize);
            }
        }
    }
}

/// `e` katısının `f` yüzündeki `k`. kenarı ile `o` katısının `g` yüzünün kesişimi: küçük → büyük köşe yönünde oran
fn edge_hit(e: &Side, f: usize, k: usize, o: &Side, g: usize, edge_is_b: bool) -> Option<f64> {
    let (i, j) = edge_key(e.faces[f][k], e.faces[f][(k + 1) % 3]);
    let (p, q, t) = (e.grid[i as usize], e.grid[j as usize], o.tri(g));
    let m: i128 = if edge_is_b { 1 } else { -1 };
    let n = icross(isub(t[1], t[0]), isub(t[2], t[0]));
    let (dp, dq) = (idot(n, isub(p, t[0])), idot(n, isub(q, t[0])));
    let (sp, sq) = (sign(dp, n, m), sign(dq, n, m));
    if sp == 0 || sp == sq {
        return None;
    }
    let d = isub(q, p);
    let mut first = 0;
    for x in 0..3 {
        let (u, v) = (t[x], t[(x + 1) % 3]);
        let c = icross(d, isub(v, u));
        let s = sign(idot(c, isub(u, p)), c, -m);
        if s == 0 || (first != 0 && s != first) {
            return None;
        }
        first = s;
    }
    let den = dp - dq;
    Some(if den == 0 { 0.5 } else { dp as f64 / den as f64 })
}

/// Bir yüzün üstündeki kesişim: kenarlarındaki noktalar (yerel yönde oran), içindeki noktalar, çizgiler
#[derive(Default)]
struct Cuts {
    edge: [Vec<(f64, u32)>; 3],
    inner: Vec<u32>,
    segs: Vec<(u32, u32)>,
}

// ---------------------------------------------------------------- kısıtlı üçgenleme

const NONE: usize = usize::MAX;
const EPS: f64 = 1e-15;

fn orient(a: P2, b: P2, c: P2) -> f64 {
    (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
}

/// Tek üçgenin bölünmesi. `uv`: birim üçgende konum (yön sınamaları), `xy`: gerçek ölçekte konum (kalite)
struct Cdt {
    uv: Vec<P2>,
    xy: Vec<P2>,
    t: Vec<[usize; 3]>,
    /// n[k]: v[k]→v[k+1] kenarının öbür yanındaki üçgen
    n: Vec<[usize; 3]>,
    of: Vec<usize>,
    fixed: HashSet<(usize, usize)>,
}

fn key(a: usize, b: usize) -> (usize, usize) {
    (a.min(b), a.max(b))
}

impl Cdt {
    fn new(xy: [P2; 3]) -> Self {
        Self { uv: vec![[0., 0.], [1., 0.], [0., 1.]], xy: xy.to_vec(), t: vec![[0, 1, 2]], n: vec![[NONE; 3]], of: vec![0; 3], fixed: HashSet::new() }
    }

    fn o(&self, a: usize, b: usize, c: usize) -> f64 {
        orient(self.uv[a], self.uv[b], self.uv[c])
    }

    fn set(&mut self, i: usize, t: [usize; 3], n: [usize; 3]) {
        self.t[i] = t;
        self.n[i] = n;
        for v in t {
            self.of[v] = i;
        }
    }

    fn relink(&mut self, tri: usize, from: usize, to: usize) {
        if tri != NONE {
            for x in &mut self.n[tri] {
                if *x == from {
                    *x = to;
                }
            }
        }
    }

    fn push(&mut self, uv: P2, xy: P2) -> usize {
        self.uv.push(uv);
        self.xy.push(xy);
        self.of.push(NONE);
        self.uv.len() - 1
    }

    /// a→b kenarını taşıyan (üçgen, kenar); ters yönde de olabilir
    fn find(&self, a: usize, b: usize) -> Option<(usize, usize)> {
        self.fan(a, |s, i, k| {
            let t = s.t[i];
            if t[(k + 1) % 3] == b {
                Some((i, k))
            } else if t[(k + 2) % 3] == b {
                Some((i, (k + 2) % 3))
            } else {
                None
            }
        })
    }

    /// `v` çevresindeki üçgenleri gezer; k: v'nin üçgendeki yeri
    fn fan<R>(&self, v: usize, mut f: impl FnMut(&Self, usize, usize) -> Option<R>) -> Option<R> {
        let start = self.of[v];
        let at = |i: usize| self.t[i].iter().position(|&x| x == v).unwrap();
        let mut i = start;
        loop {
            let k = at(i);
            if let Some(r) = f(self, i, k) {
                return Some(r);
            }
            i = self.n[i][k];
            if i == start {
                return None;
            }
            if i == NONE {
                break;
            }
        }
        i = self.n[start][(at(start) + 2) % 3];
        while i != NONE {
            let k = at(i);
            if let Some(r) = f(self, i, k) {
                return Some(r);
            }
            i = self.n[i][(k + 2) % 3];
        }
        None
    }

    /// `i` üçgeninin `k`. kenarına `p` köşesini koyar
    fn split_edge(&mut self, i: usize, k: usize, p: usize) {
        let [a, b, c] = [0, 1, 2].map(|x| self.t[i][(k + x) % 3]);
        let [_, bc, ca] = [0, 1, 2].map(|x| self.n[i][(k + x) % 3]);
        let o = self.n[i][k];
        let i2 = self.t.len();
        self.t.push([0; 3]);
        self.n.push([NONE; 3]);
        self.relink(bc, i, i2);
        let mut outer = vec![(i2, 1), (i, 2)];
        let (mut left, mut right) = (NONE, NONE);
        if o != NONE {
            let kk = self.t[o].iter().position(|&x| x == b).unwrap();
            let d = self.t[o][(kk + 2) % 3];
            let [_, ad, db] = [0, 1, 2].map(|x| self.n[o][(kk + x) % 3]);
            let o2 = self.t.len();
            self.t.push([0; 3]);
            self.n.push([NONE; 3]);
            self.relink(db, o, o2);
            // o: p a d, o2: b p d
            self.set(o, [p, a, d], [i, ad, o2]);
            self.set(o2, [b, p, d], [i2, o, db]);
            (left, right) = (o, o2);
            outer.extend([(o, 1), (o2, 2)]);
        }
        self.set(i, [a, p, c], [left, i2, ca]);
        self.set(i2, [p, b, c], [right, bc, i]);
        for (t, k) in outer {
            self.legalize(t, k);
        }
    }

    fn split_face(&mut self, i: usize, p: usize) {
        let [a, b, c] = self.t[i];
        let [ab, bc, ca] = self.n[i];
        let (j, k) = (self.t.len(), self.t.len() + 1);
        self.t.extend([[0; 3]; 2]);
        self.n.extend([[NONE; 3]; 2]);
        self.relink(bc, i, j);
        self.relink(ca, i, k);
        self.set(i, [a, b, p], [ab, j, k]);
        self.set(j, [b, c, p], [bc, k, i]);
        self.set(k, [c, a, p], [ca, i, j]);
        for t in [i, j, k] {
            self.legalize(t, 0);
        }
    }

    /// `i`nin `k`. kenarının karşı köşeleriyle dörtgeni: (a, b, c, d, komşu)
    fn quad(&self, i: usize, k: usize) -> Option<(usize, usize, usize, usize, usize)> {
        let o = self.n[i][k];
        if o == NONE {
            return None;
        }
        let [a, b, c] = [0, 1, 2].map(|x| self.t[i][(k + x) % 3]);
        let d = *self.t[o].iter().find(|&&x| x != a && x != b)?;
        Some((a, b, c, d, o))
    }

    fn convex(&self, a: usize, b: usize, c: usize, d: usize) -> bool {
        self.o(a, d, c) > EPS && self.o(d, b, c) > EPS
    }

    /// Köşegeni çevirir: abc + bad → adc + dbc
    fn flip(&mut self, i: usize, k: usize) {
        let (a, b, c, d, o) = self.quad(i, k).unwrap();
        let [_, bc, ca] = [0, 1, 2].map(|x| self.n[i][(k + x) % 3]);
        let kk = self.t[o].iter().position(|&x| x == b).unwrap();
        let [_, ad, db] = [0, 1, 2].map(|x| self.n[o][(kk + x) % 3]);
        self.relink(ad, o, i);
        self.relink(bc, i, o);
        self.set(i, [a, d, c], [ad, o, ca]);
        self.set(o, [d, b, c], [db, bc, i]);
    }

    fn bad(&self, a: usize, b: usize, c: usize, d: usize) -> bool {
        // d, abc çemberinin içinde mi
        let p = [a, b, c].map(|i| [self.xy[i][0] - self.xy[d][0], self.xy[i][1] - self.xy[d][1]]);
        let q = p.map(|x| x[0] * x[0] + x[1] * x[1]);
        let det = p[0][0] * (p[1][1] * q[2] - p[2][1] * q[1]) - p[0][1] * (p[1][0] * q[2] - p[2][0] * q[1]) + q[0] * (p[1][0] * p[2][1] - p[2][0] * p[1][1]);
        det > 1e-9 * q[0].max(q[1]).max(q[2]).powi(2)
    }

    fn legalize(&mut self, i: usize, k: usize) {
        let mut stack = vec![(i, k)];
        let mut left = 200;
        while let Some((i, k)) = stack.pop() {
            let Some((a, b, c, d, o)) = self.quad(i, k) else { continue };
            if left == 0 || self.fixed.contains(&key(a, b)) || !self.bad(a, b, c, d) || !self.convex(a, b, c, d) {
                continue;
            }
            left -= 1;
            self.flip(i, k);
            stack.extend([(i, 0), (o, 0)]);
        }
    }

    /// İç nokta ekler; `near`: aramanın başladığı köşe
    fn insert(&mut self, uv: P2, xy: P2, near: usize) -> Option<usize> {
        let mut i = self.of[near];
        let side = |s: &Self, i: usize| [0, 1, 2].map(|k| orient(s.uv[s.t[i][k]], s.uv[s.t[i][(k + 1) % 3]], uv));
        let mut steps = 0;
        let s = loop {
            let s = side(self, i);
            let k = (0..3).min_by(|&a, &b| s[a].total_cmp(&s[b])).unwrap();
            if s[k] >= 0.0 {
                break s;
            }
            steps += 1;
            if self.n[i][k] == NONE || steps > 4 * self.t.len() + 50 {
                // yürüyüş takıldı: hepsine bak
                i = (0..self.t.len()).find(|&i| side(self, i).iter().all(|&x| x >= 0.0))?;
                break side(self, i);
            }
            i = self.n[i][k];
        };
        let thin = s.iter().filter(|x| **x <= EPS).count();
        let p = self.push(uv, xy);
        match thin {
            0 => self.split_face(i, p),
            1 => {
                let k = s.iter().position(|&x| x <= EPS).unwrap();
                if self.n[i][k] == NONE {
                    return None;
                }
                self.split_edge(i, k, p);
            }
            _ => return None,
        }
        Some(p)
    }

    /// a-b çizgisini kenar yapar
    fn constrain(&mut self, a: usize, b: usize) -> Option<()> {
        if self.find(a, b).is_none() {
            // a'dan çıkan ışının kestiği karşı kenar
            let (mut i, mut p, mut q) = self.fan(a, |s, i, k| {
                let (p, q) = (s.t[i][(k + 1) % 3], s.t[i][(k + 2) % 3]);
                (s.o(a, p, b) > EPS && s.o(a, b, q) > EPS).then_some((i, p, q))
            })?;
            let mut cross = std::collections::VecDeque::new();
            loop {
                cross.push_back((p, q));
                let k = (0..3).find(|&k| key(self.t[i][k], self.t[i][(k + 1) % 3]) == key(p, q))?;
                i = self.n[i][k];
                if i == NONE {
                    return None;
                }
                let r = *self.t[i].iter().find(|&&x| x != p && x != q)?;
                if r == b {
                    break;
                }
                let s = self.o(a, b, r);
                if s.abs() <= EPS {
                    return None;
                }
                if s > 0.0 {
                    q = r;
                } else {
                    p = r;
                }
            }
            let mut left = 50 * cross.len() * cross.len() + 100;
            while let Some((p, q)) = cross.pop_front() {
                left -= 1;
                if left == 0 || self.fixed.contains(&key(p, q)) {
                    return None;
                }
                let (i, k) = self.find(p, q)?;
                let (x, y, c, d, _) = self.quad(i, k)?;
                if !self.convex(x, y, c, d) {
                    cross.push_back((p, q));
                    continue;
                }
                self.flip(i, k);
                let ends = |v| v == a || v == b;
                if !ends(c) && !ends(d) && (self.o(a, b, c) > 0.0) != (self.o(a, b, d) > 0.0) {
                    cross.push_back((c, d));
                }
            }
            self.find(a, b)?;
        }
        self.fixed.insert(key(a, b));
        Some(())
    }

    /// Çizgiler yerleştikten sonra ince uzun üçgenleri azaltır
    fn polish(&mut self) {
        for i in 0..self.t.len() {
            for k in 0..3 {
                self.legalize(i, k);
            }
        }
    }
}

/// `f` yüzünü üstündeki çizgilerden böler; köşeler genel numaralarla döner
fn split_face(corner: [u32; 3], c: &Cuts, at: &[D3]) -> Option<Vec<[u32; 3]>> {
    let v = corner.map(|i| at[i as usize]);
    let (e1, e2) = (dsub(v[1], v[0]), dsub(v[2], v[0]));
    let n = dcross(e1, e2);
    let nn = ddot(n, n);
    let l = ddot(e1, e1).sqrt();
    if nn <= 0.0 || l <= 0.0 {
        return None;
    }
    let y = dcross(n, e1);
    let ny = nn.sqrt() * l;
    let xy = |p: D3| [ddot(dsub(p, v[0]), e1) / l, ddot(dsub(p, v[0]), y) / ny];
    let mut cdt = Cdt::new(v.map(xy));
    let mut ids = corner.to_vec();
    let mut local: HashMap<u32, usize> = HashMap::new();
    for k in 0..3 {
        let mut pts = c.edge[k].clone();
        pts.sort_by(|a, b| a.0.total_cmp(&b.0));
        let (mut prev, mut last) = (k, 0.0);
        for (t, id) in pts {
            if t <= last || t >= 1.0 {
                return None;
            }
            let uv = [[t, 0.0], [1.0 - t, t], [0.0, 1.0 - t]][k];
            let p = cdt.push(uv, xy(at[id as usize]));
            let (i, e) = cdt.find(prev, (k + 1) % 3)?;
            cdt.split_edge(i, e, p);
            ids.push(id);
            local.insert(id, p);
            (prev, last) = (p, t);
        }
    }
    let mut near = 0;
    for &id in &c.inner {
        let d = dsub(at[id as usize], v[0]);
        near = cdt.insert([ddot(dcross(d, e2), n) / nn, ddot(dcross(e1, d), n) / nn], xy(at[id as usize]), near)?;
        ids.push(id);
        local.insert(id, near);
    }
    for (a, b) in &c.segs {
        cdt.constrain(*local.get(a)?, *local.get(b)?)?;
    }
    cdt.polish();
    Some(cdt.t.iter().map(|t| t.map(|i| ids[i])).collect())
}

// ---------------------------------------------------------------- iç / dış

/// `p` çevresindeki sarım sayısı (dışarıda 0, içeride 1)
fn winding(s: &Side, at: &[D3], p: D3) -> f64 {
    let sum: f64 = s
        .faces
        .par_iter()
        .with_min_len(4096)
        .map(|f| {
            let [a, b, c] = f.map(|i| dsub(at[i as usize], p));
            let (la, lb, lc) = (ddot(a, a).sqrt(), ddot(b, b).sqrt(), ddot(c, c).sqrt());
            let num = ddot(a, dcross(b, c));
            let den = la * lb * lc + ddot(a, b) * lc + ddot(b, c) * la + ddot(c, a) * lb;
            2.0 * num.atan2(den)
        })
        .sum();
    sum / (4.0 * std::f64::consts::PI)
}

/// Her üçgen için: öbür katının içinde mi. Çizgilerle ayrılan her parçaya bir kez bakılır.
fn inside(tris: &[[u32; 3]], segs: &HashSet<(u32, u32)>, at: &[D3], other: &Side, other_at: &[D3]) -> Vec<bool> {
    let mut root: Vec<u32> = (0..tris.len() as u32).collect();
    fn top(r: &mut [u32], mut i: u32) -> u32 {
        while r[i as usize] != i {
            r[i as usize] = r[r[i as usize] as usize];
            i = r[i as usize];
        }
        i
    }
    let mut seen: HashMap<(u32, u32), u32> = HashMap::with_capacity(tris.len() * 3 / 2);
    for (i, t) in tris.iter().enumerate() {
        for k in 0..3 {
            let e = edge_key(t[k], t[(k + 1) % 3]);
            if segs.contains(&e) {
                continue;
            }
            let j = *seen.entry(e).or_insert(i as u32);
            let (a, b) = (top(&mut root, i as u32), top(&mut root, j));
            root[a as usize] = b;
        }
    }
    let (mut lo, mut hi) = ([f64::MAX; 3], [f64::MIN; 3]);
    for p in other_at {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    // parça başına en büyük üçgenin ortası sınanır
    let mut best: HashMap<u32, (f64, D3)> = HashMap::new();
    for (i, t) in tris.iter().enumerate() {
        let r = top(&mut root, i as u32);
        let [a, b, c] = t.map(|i| at[i as usize]);
        let n = dcross(dsub(b, a), dsub(c, a));
        let e = best.entry(r).or_insert((-1.0, a));
        if ddot(n, n) > e.0 {
            *e = (ddot(n, n), [0, 1, 2].map(|k| (a[k] + b[k] + c[k]) / 3.0));
        }
    }
    let within: HashMap<u32, bool> =
        best.into_par_iter().map(|(r, (_, p))| (r, (0..3).all(|k| p[k] >= lo[k] && p[k] <= hi[k]) && winding(other, other_at, p) > 0.5)).collect();
    (0..tris.len() as u32).map(|i| within[&top(&mut root, i)]).collect()
}

// ---------------------------------------------------------------- işlem

/// Yüzey kendi içinden geçiyor mu (ortak köşesi olmayan iki yüz kesişiyor)
pub fn crosses_itself(m: &Mesh) -> bool {
    let a = Side::new(m, 0.0, 0.0, 11);
    let bb: Vec<_> = (0..a.faces.len()).into_par_iter().map(|f| a.bounds(f)).collect();
    let tree = Tree::new(&bb);
    (0..a.faces.len()).into_par_iter().any(|f| {
        let mut hit = false;
        tree.query(&bb, &bb[f], |g| {
            hit |= !a.faces[f].iter().any(|v| a.faces[g].contains(v)) && (0..3).any(|k| edge_hit(&a, f, k, &a, g, false).is_some());
        });
        hit
    })
}

/// Başka yüzle kesişen yüzler (ortak köşesi olanlar sayılmaz)
pub(crate) fn crossing_list(m: &Mesh) -> Vec<usize> {
    let a = Side::new(m, 0.0, 0.0, 11);
    let bb: Vec<_> = (0..a.faces.len()).into_par_iter().map(|f| a.bounds(f)).collect();
    let tree = Tree::new(&bb);
    (0..a.faces.len()).into_par_iter().filter(|&f| {
        let mut hit = false;
        tree.query(&bb, &bb[f], |g| {
            hit |= !a.faces[f].iter().any(|v| a.faces[g].contains(v)) && (0..3).any(|k| edge_hit(&a, f, k, &a, g, false).is_some());
        });
        hit
    }).collect()
}

#[cfg(test)]
pub(crate) fn crossing_faces(m: &Mesh) -> usize {
    crossing_list(m).len()
}

fn face_colors(m: &Mesh) -> Vec<Rgba> {
    m.clone().to_face_colors().clone()
}

/// Tek deneme; `None`: bu kaydırmayla yozlaşma çıktı. Dönen bool: iki katı birbirini etkiledi mi.
fn attempt(ma: &Mesh, mb: &Mesh, kind: Kind, n: u32) -> Option<(Mesh, bool)> {
    crate::cancel::check();
    let a = Side::new(ma, 0.0, 5e-4, 2 * n as u64 + 11);
    let b = Side::new(mb, 2e-3 + 1.3e-3 * n as f64, 5e-4, 2 * n as u64 + 12);
    let bb: Vec<_> = (0..b.faces.len()).into_par_iter().map(|f| b.bounds(f)).collect();
    let tree = Tree::new(&bb);
    // kesişen yüz çiftleri; isabet: (kenar b'nin mi, kenar, oran)
    type Hit = (bool, usize, f64);
    let pairs: Vec<(usize, usize, Vec<Hit>)> = (0..a.faces.len())
        .into_par_iter()
        .flat_map_iter(|f| {
            let mut out = Vec::new();
            tree.query(&bb, &a.bounds(f), |g| {
                let mut hits: Vec<Hit> = Vec::new();
                for k in 0..3 {
                    hits.extend(edge_hit(&a, f, k, &b, g, false).map(|t| (false, k, t)));
                    hits.extend(edge_hit(&b, g, k, &a, f, true).map(|t| (true, k, t)));
                }
                if !hits.is_empty() {
                    out.push((f, g, hits));
                }
            });
            out
        })
        .collect();

    let (na, nb) = (a.grid.len(), b.grid.len());
    let to_mm = |g: &I3| g.map(|x| x as f64 / GRID);
    // hesap konumları (kaydırılmış) ve çıktı konumları (özgün)
    let mut at: Vec<D3> = a.grid.iter().chain(&b.grid).map(to_mm).collect();
    let mut out_pos: Vec<D3> = a.pos.iter().chain(&b.pos).copied().collect();
    let mut ids: HashMap<(bool, u32, u32, u32), u32> = HashMap::new();
    let mut cuts: [HashMap<usize, Cuts>; 2] = Default::default();
    let mut segs: HashSet<(u32, u32)> = HashSet::new();
    for (f, g, hits) in &pairs {
        if hits.len() != 2 {
            return None;
        }
        let mut ends = [0u32; 2];
        for (x, &(of_b, k, t)) in hits.iter().enumerate() {
            let (e, ef, o, of) = if of_b { (&b, *g, &a, *f) } else { (&a, *f, &b, *g) };
            let (v0, v1) = (e.faces[ef][k], e.faces[ef][(k + 1) % 3]);
            let (i, j) = edge_key(v0, v1);
            let id = *ids.entry((of_b, i, j, of as u32)).or_insert_with(|| {
                let (p, q) = (to_mm(&e.grid[i as usize]), to_mm(&e.grid[j as usize]));
                let moved = lerp(p, q, t);
                // özgün ölçülerde aynı kenar ile yüzün kesişimi; paralele yakınsa kaydırılmış olan kullanılır
                let (p, q) = (e.pos[i as usize], e.pos[j as usize]);
                let tri = o.faces[of].map(|i| o.pos[i as usize]);
                let n = dcross(dsub(tri[1], tri[0]), dsub(tri[2], tri[0]));
                let (dp, dq) = (ddot(n, dsub(p, tri[0])), ddot(n, dsub(q, tri[0])));
                let t0 = (dp / (dp - dq)).clamp(0.0, 1.0);
                let l = ddot(dsub(q, p), dsub(q, p)).sqrt();
                at.push(moved);
                out_pos.push(if t0.is_finite() && (t0 - t).abs() * l < 0.03 { lerp(p, q, t0) } else { moved });
                at.len() as u32 - 1
            });
            ends[x] = id;
            let own = cuts[of_b as usize].entry(ef).or_default();
            if !own.edge[k].iter().any(|e| e.1 == id) {
                own.edge[k].push((if v0 < v1 { t } else { 1.0 - t }, id));
            }
            let opp = cuts[!of_b as usize].entry(of).or_default();
            if !opp.inner.contains(&id) {
                opp.inner.push(id);
            }
        }
        cuts[0].get_mut(f)?.segs.push((ends[0], ends[1]));
        cuts[1].get_mut(g)?.segs.push((ends[0], ends[1]));
        segs.insert(edge_key(ends[0], ends[1]));
    }

    let split = |s: &Side, off: u32, cuts: &HashMap<usize, Cuts>| -> Option<(Vec<[u32; 3]>, Vec<u32>)> {
        let parts: Option<Vec<Vec<[u32; 3]>>> = (0..s.faces.len())
            .into_par_iter()
            .map(|f| {
                let c = s.faces[f].map(|i| i + off);
                cuts.get(&f).map_or_else(|| Some(vec![c]), |x| split_face(c, x, &at))
            })
            .collect();
        let parts = parts?;
        let from = parts.iter().enumerate().flat_map(|(f, p)| std::iter::repeat_n(f as u32, p.len())).collect();
        Some((parts.concat(), from))
    };
    let (ta, fa) = split(&a, 0, &cuts[0])?;
    let (tb, fb) = split(&b, na as u32, &cuts[1])?;
    let ia = inside(&ta, &segs, &at, &b, &at[na..na + nb]);
    let ib = inside(&tb, &segs, &at, &a, &at[..na]);

    let colored = ma.has_colors() || mb.has_colors();
    let (ca, cb) = if colored { (face_colors(ma), face_colors(mb)) } else { Default::default() };
    let (keep_a, keep_b) = match kind {
        Kind::Union => (false, false),
        Kind::Subtract => (false, true),
        Kind::Intersect => (true, true),
    };
    let mut m = Mesh::new(Vec::new(), Vec::new());
    let mut cols = Vec::new();
    for (tris, from, within, keep, col, flip) in [(&ta, &fa, &ia, keep_a, &ca, false), (&tb, &fb, &ib, keep_b, &cb, kind == Kind::Subtract)] {
        for ((t, &f), &w) in tris.iter().zip(from).zip(within) {
            if w == keep {
                m.faces.push(if flip { [t[0], t[2], t[1]] } else { *t });
                cols.push(col.get(f as usize).copied().unwrap_or(DEFAULT_COLOR));
            }
        }
    }
    let touched = !pairs.is_empty() || ia.contains(&true) || ib.contains(&true);
    if colored {
        m.face_colors = Some(cols);
    }
    tidy(&mut m, &out_pos);
    Some((m, touched))
}

/// Çakışan köşeleri birleştirir, sıfır alanlı üçgenleri kenar çevirerek yok eder
fn tidy(m: &mut Mesh, pos: &[D3]) {
    let mut root: Vec<u32> = (0..pos.len() as u32).collect();
    fn top(r: &[u32], mut i: u32) -> u32 {
        while r[i as usize] != i {
            i = r[i as usize];
        }
        i
    }
    for f in &m.faces {
        for k in 0..3 {
            let (a, b) = (top(&root, f[k]), top(&root, f[(k + 1) % 3]));
            let d = dsub(pos[a as usize], pos[b as usize]);
            if a != b && ddot(d, d) < SNAP * SNAP {
                // küçük numara (özgün köşe) kalır
                root[a.max(b) as usize] = a.min(b);
            }
        }
    }
    for f in &mut m.faces {
        *f = f.map(|i| top(&root, i));
    }
    drop_folded(m);
    let height = |t: [u32; 3]| {
        let p = t.map(|i| pos[i as usize]);
        let l2 = [0, 1, 2].map(|k| ddot(dsub(p[(k + 1) % 3], p[k]), dsub(p[(k + 1) % 3], p[k])));
        let k = (0..3).max_by(|&a, &b| l2[a].total_cmp(&l2[b])).unwrap();
        let n = dcross(dsub(p[1], p[0]), dsub(p[2], p[0]));
        (ddot(n, n).sqrt() / l2[k].sqrt().max(1e-12), k, n)
    };
    for _ in 0..12 {
        crate::cancel::check();
        let thin: Vec<usize> = (0..m.faces.len()).filter(|&f| height(m.faces[f]).0 < FLAT).collect();
        if thin.is_empty() {
            break;
        }
        let mut dir: HashMap<(u32, u32), u32> = HashMap::with_capacity(m.faces.len() * 3);
        for (i, f) in m.faces.iter().enumerate() {
            for k in 0..3 {
                dir.insert((f[k], f[(k + 1) % 3]), i as u32);
            }
        }
        let mut busy: HashSet<u32> = HashSet::new();
        let mut done = 0;
        for f in thin {
            let (h, k, _) = height(m.faces[f]);
            let [a, b, c] = [0, 1, 2].map(|x| m.faces[f][(k + x) % 3]);
            let Some(&g) = dir.get(&(b, a)) else { continue };
            let Some(&d) = m.faces[g as usize].iter().find(|&&x| x != a && x != b) else { continue };
            if d == c || busy.contains(&(f as u32)) || busy.contains(&g) || dir.contains_key(&(c, d)) || dir.contains_key(&(d, c)) {
                continue;
            }
            let (t1, t2) = ([a, d, c], [d, b, c]);
            let (h1, h2, old) = (height(t1), height(t2), height(m.faces[g as usize]));
            // komşu da inceyse yalnız durum iyileşiyorsa çevir
            if h1.0.min(h2.0) <= h.min(old.0) || (old.0 >= FLAT && (ddot(h1.2, old.2) <= 0.0 || ddot(h2.2, old.2) <= 0.0)) {
                continue;
            }
            busy.extend([f as u32, g]);
            m.faces[f] = t1;
            m.faces[g as usize] = t2;
            dir.insert((c, d), f as u32);
            if let Some(col) = &mut m.face_colors {
                col[f] = col[g as usize];
            }
            done += 1;
        }
        if done == 0 {
            break;
        }
    }
    m.vertices = pos.iter().map(|p| p.map(|x| x as f32)).collect();
    m.compact();
}

/// Köşesi tekrarlı yüzleri ve sırt sırta kalan (birbirini götüren) yüz çiftlerini siler
fn drop_folded(m: &mut Mesh) {
    let norm = |f: &[u32; 3]| {
        let k = (0..3).min_by_key(|&k| f[k]).unwrap();
        [f[k], f[(k + 1) % 3], f[(k + 2) % 3]]
    };
    let mut count: HashMap<[u32; 3], usize> = HashMap::with_capacity(m.faces.len());
    for f in &m.faces {
        *count.entry(norm(f)).or_default() += 1;
    }
    let mut used: HashMap<[u32; 3], usize> = HashMap::new();
    m.retain_faces(|f| {
        if f[0] == f[1] || f[1] == f[2] || f[0] == f[2] {
            return false;
        }
        let k = norm(f);
        let Some(&back) = count.get(&[k[0], k[2], k[1]]) else { return true };
        let u = used.entry(k).or_default();
        *u += 1;
        *u > back.min(count[&k])
    });
}

fn combine(a: &Mesh, b: &Mesh, kind: Kind) -> Result<(Mesh, bool), String> {
    (0..TRIES).find_map(|n| attempt(a, b, kind, n)).ok_or_else(|| UNSOLVED.into())
}

/// Kapalı, dışa bakan ağ
fn checked(m: &Mesh) -> Result<Mesh, String> {
    if m.vertices.iter().flatten().any(|x| !x.is_finite() || x.abs() > 4000.0) {
        return Err("Model bu işlem için çok büyük ya da tabladan çok uzak".into());
    }
    let mut edges: HashMap<(u32, u32), i32> = HashMap::with_capacity(m.faces.len() * 3 / 2);
    for f in &m.faces {
        for k in 0..3 {
            let (a, b) = (f[k], f[(k + 1) % 3]);
            *edges.entry(edge_key(a, b)).or_default() += if a < b { 1 } else { -1 };
        }
    }
    if edges.values().any(|&x| x != 0) {
        return Err(OPEN.into());
    }
    let mut m = m.clone();
    if (0..m.faces.len()).map(|f| signed_volume(m.tri(f))).sum::<f64>() < 0.0 {
        repair::flip_all(&mut m);
    }
    Ok(m)
}

/// Modelin kendi içindeki iç içe geçmiş gövdeleri tek kabukta birleştirir. Dönen sayı: kaynaşan gövde
pub fn fuse(m: &Mesh) -> Result<(Mesh, usize), String> {
    let m = checked(m)?;
    let parts = repair::split_solids(&m);
    if parts.len() < 2 {
        return Ok((m, 0));
    }
    if parts.len() > 500 {
        return Err(MANY.into());
    }
    let mut done: Vec<Mesh> = Vec::new();
    let mut joined = 0;
    for mut p in parts {
        let mut i = 0;
        while i < done.len() {
            let (a, b) = (done[i].aabb(), p.aabb());
            if (0..3).all(|k| a.min[k] <= b.max[k] + 0.01 && b.min[k] <= a.max[k] + 0.01) {
                let (u, touched) = combine(&done[i], &p, Kind::Union)?;
                if touched {
                    joined += 1;
                    p = u;
                    done.swap_remove(i);
                    // büyüyen gövde öncekilere de değebilir
                    i = 0;
                    continue;
                }
            }
            i += 1;
        }
        done.push(p);
    }
    let mut out = Mesh { face_colors: done.iter().any(|d| d.face_colors.is_some()).then(Vec::new), ..Default::default() };
    if out.face_colors.is_none() && m.colors.is_some() {
        out.colors = Some(Vec::new());
    }
    for d in &done {
        super::append(&mut out, d);
    }
    Ok((out, joined))
}

/// Her biri kendi içinde temiz iki ağın birleşimi; değmeyen gövdeler yan yana kalır
pub(crate) fn merge(a: &Mesh, b: &Mesh) -> Result<Mesh, String> {
    let (m, touched) = combine(a, b, Kind::Union)?;
    if touched {
        return Ok(m);
    }
    let mut m = a.clone();
    super::append(&mut m, b);
    Ok(m)
}

/// a ∪ b, a − b ya da a ∩ b. Renkler yüz başına korunur.
pub fn boolean(a: &Mesh, b: &Mesh, kind: Kind) -> Result<Mesh, String> {
    let p = crate::cancel::Meter::new();
    let a = fuse(a)?.0;
    p.at(0.3);
    let b = fuse(b)?.0;
    p.at(0.5);
    let (m, touched) = combine(&a, &b, kind)?;
    if !touched {
        return Err("Modeller birbirine değmiyor. Önce üst üste gelecek şekilde taşıyın.".into());
    }
    if m.is_empty() {
        return Err("Geriye katı kalmıyor".into());
    }
    Ok(m)
}

/// Kapalı olmayan ya da kendi içinden geçen model de işlensin: önce onarılır, yetmezse yüzeyi baştan örülür.
/// Dönen sayı: baştan örüldüyse ızgara adımı (mm; keskin kenarlar en çok bu kadar yuvarlanır)
pub fn boolean_any(a: &Mesh, b: &Mesh, kind: Kind) -> Result<(Mesh, Option<f32>), String> {
    // sonraki yollar yalnız öncekiler olmazsa denenir: çubuk her denemede kalanın bir kısmını doldurur
    let p = crate::cancel::Meter::new();
    let first = match p.span(0.0, 0.4, || boolean(a, b, kind)) {
        Err(e) if solvable(&e) => e,
        r => return r.map(|m| (m, None)),
    };
    let (ra, rb) = p.span(0.4, 0.55, || (repaired(a), repaired(b)));
    match p.span(0.55, 0.65, || boolean(&ra, &rb, kind)) {
        Err(e) if solvable(&e) => {}
        r => return r.map(|m| (m, None)),
    }
    // önce eklenen parça örülür: asıl modelin ayrıntısı korunur
    let sb = p.span(0.65, 0.72, || solid(&rb));
    if let Some((sb, h)) = &sb {
        match boolean(&ra, sb, kind) {
            Err(e) if solvable(&e) => {}
            r => return r.map(|m| (m, Some(*h))),
        }
    }
    let Some((sa, h)) = p.span(0.75, 0.9, || solid(&ra)) else { return Err(first) };
    match boolean(&sa, &rb, kind) {
        Err(e) if solvable(&e) => {}
        r => return r.map(|m| (m, Some(h))),
    }
    let Some((sb, hb)) = sb else { return Err(first) };
    boolean(&sa, &sb, kind).map(|m| (m, Some(h.max(hb))))
}

/// `fuse` gibi; çözülemeyen model `boolean_any`deki gibi onarılır ya da baştan örülür
pub fn fuse_any(m: &Mesh) -> Result<(Mesh, usize, Option<f32>), String> {
    let first = match fuse(m) {
        Err(e) if solvable(&e) => e,
        r => return r.map(|(m, n)| (m, n, None)),
    };
    let r = repaired(m);
    match fuse(&r) {
        Err(e) if solvable(&e) => {}
        r => return r.map(|(m, n)| (m, n, None)),
    }
    let (s, h) = solid(&r).ok_or(first)?;
    let n = repair::split_solids(&r).len().saturating_sub(repair::split_solids(&s).len()).max(1);
    Ok((s, n, Some(h)))
}

const UNSOLVED: &str = "Yüzeyler çözülemedi: modellerden biri kendi içinden geçiyor olabilir. Önce Otomatik onar'ı deneyin.";
const OPEN: &str = "Model kapalı değil. Önce Otomatik onar'ı kullanın.";
const MANY: &str = "Çok fazla parça var (500 üstü). Önce küçük parçaları silin.";

fn solvable(e: &str) -> bool {
    [UNSOLVED, OPEN, MANY].contains(&e)
}

fn repaired(m: &Mesh) -> Mesh {
    let mut m = m.clone();
    repair::auto_repair(&mut m);
    m
}

/// Baştan örülmüş kapalı gövde ve ızgara adımı. Renkli modelde en çok kullanılan renk kalır
fn solid(m: &Mesh) -> Option<(Mesh, f32)> {
    let size = m.aabb().size();
    let h = (crate::mesh::len(size) / 500.0).max(0.02);
    let mut s = m.clone();
    super::hollow::solidify(&mut s, h, 0.0).ok()?;
    if let Some(c) = super::color::common(m) {
        super::color::fill(&mut s, c);
    }
    Some((s, h))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::{append, smooth, transform};
    use crate::stats;
    use Kind::*;

    fn cuboid(min: [f32; 3], size: [f32; 3]) -> Mesh {
        let mut m = crate::io::tests::cube();
        let b = m.aabb();
        for v in &mut m.vertices {
            for i in 0..3 {
                v[i] = min[i] + (v[i] - b.min[i]) / (b.max[i] - b.min[i]) * size[i];
            }
        }
        m
    }

    fn ball(c: [f32; 3], r: f32, n: usize) -> Mesh {
        let mut m = cuboid([-1.; 3], [2.; 3]);
        for _ in 0..n {
            smooth::subdivide(&mut m, 5_000_000).unwrap();
        }
        for v in &mut m.vertices {
            let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
            *v = [0, 1, 2].map(|i| c[i] + v[i] / l * r);
        }
        m
    }

    fn vol(m: &Mesh) -> f64 {
        (0..m.faces.len()).map(|f| signed_volume(m.tri(f))).sum()
    }

    #[track_caller]
    fn check(a: &Mesh, b: &Mesh, k: Kind, want: f64, shells: usize) -> Mesh {
        let m = boolean(a, b, k).unwrap();
        let s = stats::compute(&m);
        assert!((vol(&m) - want).abs() < 1e-3 * want.max(1.0), "{k:?}: {} != {want}", vol(&m));
        assert!(s.watertight, "{k:?}: açık");
        assert_eq!((s.flipped_edges, s.shells), (0, shells), "{k:?}");
        m
    }

    #[test]
    fn overlapping_cubes() {
        let (a, b) = (cuboid([0.; 3], [10.; 3]), cuboid([5.; 3], [10.; 3]));
        check(&a, &b, Union, 1875., 1);
        check(&a, &b, Subtract, 875., 1);
        check(&a, &b, Intersect, 125., 1);
        assert!(boolean(&a, &cuboid([50.; 3], [1.; 3]), Subtract).is_err());
        assert!(boolean(&b, &cuboid([0.; 3], [30.; 3]), Subtract).is_err());
    }

    #[test]
    fn flush_faces() {
        let a = cuboid([0.; 3], [10., 10., 10.]);
        // aynı yükseklikte boydan boya geçen kutu: zar kalmaz, iki uç da açılır
        let m = check(&a, &cuboid([3., 3., 0.], [4., 4., 10.]), Subtract, 840., 1);
        assert_eq!(m.vertices.len() as i64 - (m.faces.len() / 2) as i64, 0, "delikli (halka) topoloji");
        // yalnız yüzeyi değen iki kutu tek gövde olur
        let m = check(&a, &cuboid([10., 0., 0.], [10., 10., 10.]), Union, 2000., 1);
        assert!(m.vertices.iter().all(|v| v.iter().all(|x| (x - x.round()).abs() < 2e-3)));
        check(&a, &cuboid([2., 2., 10.], [5., 5., 5.]), Union, 1125., 1);
        // köşeden, kenarları hizalı
        check(&a, &cuboid([5., 5., 5.], [5., 5., 5.]), Subtract, 875., 1);
        check(&a, &cuboid([5., 5., 5.], [5., 5., 5.]), Union, 1000., 1);
        // birebir aynı
        check(&a, &a, Union, 1000., 1);
        check(&a, &a, Intersect, 1000., 1);
        assert!(boolean(&a, &a, Subtract).is_err());
    }

    #[test]
    fn cavity_and_contained() {
        let (a, b) = (cuboid([0.; 3], [10.; 3]), cuboid([3.; 3], [4.; 3]));
        let hollow = check(&a, &b, Subtract, 936., 1);
        check(&a, &b, Union, 1000., 1);
        // boşluktan geçen çubuk boşluğu doldurur, duvarlardan çıkar
        check(&hollow, &cuboid([4., 4., -5.], [2., 2., 20.]), Union, 936. + 16. + 4. * 10., 1);
    }

    #[test]
    fn curved() {
        let (a, b) = (ball([0.; 3], 10., 5), ball([7., 3., 1.], 8., 5));
        let i = vol(&boolean(&a, &b, Intersect).unwrap());
        check(&a, &b, Union, vol(&a) + vol(&b) - i, 1);
        check(&a, &b, Subtract, vol(&a) - i, 1);
        check(&b, &a, Subtract, vol(&b) - i, 1);
    }

    /// Rastgele çevrilmiş kutular: hacim özdeşliği ve kapalılık
    #[test]
    fn random_boxes() {
        let mut s = 7u32;
        let mut r = |k: f32| {
            s = s.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (s >> 8) as f32 / (1 << 24) as f32 * k
        };
        for n in 0..60 {
            let a = cuboid([0.; 3], [10. + r(10.), 10. + r(10.), 10. + r(10.)]);
            let mut b = cuboid([r(8.), r(8.), r(8.)], [4. + r(10.), 4. + r(10.), 4. + r(10.)]);
            // üçte biri eksenlere hizalı, tam sayılı kalır
            if n % 3 == 0 {
                b.vertices.iter_mut().flatten().for_each(|x| *x = x.round());
            } else {
                transform::rotate_deg(&mut b, [r(90.), r(90.), r(90.)]);
            }
            let i = boolean(&a, &b, Intersect).map_or(0.0, |m| vol(&m));
            let closed = |m: &Mesh| stats::compute(m).open_edges == 0;
            // duvara neredeyse paralel kenarlarda birkaç mikron oynama beklenir: yüzey başına ortalama 0,1 mikron sınırı
            let tol = 1e-4 * (stats::compute(&a).area + stats::compute(&b).area);
            let u = boolean(&a, &b, Union).unwrap();
            let d = boolean(&a, &b, Subtract).unwrap();
            assert!(closed(&u) && closed(&d), "{n}");
            assert!((vol(&u) - (vol(&a) + vol(&b) - i)).abs() < tol, "{n}: {} {} {i}", vol(&u), vol(&a) + vol(&b));
            assert!((vol(&d) - (vol(&a) - i)).abs() < tol, "{n}");
        }
    }

    /// Kendi üstünden geçen beş köşeli yıldız: yan duvarları birbirini keser
    fn star() -> Mesh {
        let p: Vec<[f32; 2]> = (0..5).map(|i| { let a = i as f32 * 2.0 * std::f32::consts::TAU / 5.0 + 0.1; [8.0 * a.cos(), 8.0 * a.sin()] }).collect();
        let mut t = Vec::new();
        for i in 0..5 {
            let (a, b) = (p[i], p[(i + 1) % 5]);
            let at = |q: [f32; 2], z: f32| [q[0], q[1], z];
            t.push([at(a, 0.), at(b, 0.), at(b, 4.)]);
            t.push([at(a, 0.), at(b, 4.), at(a, 4.)]);
            t.push([[0., 0., 4.], at(a, 4.), at(b, 4.)]);
            t.push([[0., 0., 0.], at(b, 0.), at(a, 0.)]);
        }
        Mesh::from_triangle_soup(t.into_iter()).unwrap()
    }

    #[test]
    fn solves_what_plain_boolean_cannot() {
        let a = cuboid([-10., -10., -5.], [20., 20., 7.]);
        let b = star();
        assert!(solvable(&boolean(&a, &b, Union).unwrap_err()));
        // pentagramın dolu alanı ~ 1,1226 · r²
        let full = 1.1226 * 64.0;
        for (kind, want) in [(Union, 2800.0 + full * 2.0), (Subtract, 2800.0 - full * 2.0)] {
            let (m, h) = boolean_any(&a, &b, kind).unwrap();
            let s = stats::compute(&m);
            assert!(s.watertight && h.is_some());
            assert!((s.volume - want).abs() < want * 0.02, "{kind:?} {} {want}", s.volume);
        }
        // tek yüzü eksik küp: onarım yeter, baştan örülmez
        let mut open = cuboid([5., 5., 0.], [10., 10., 10.]);
        open.faces.pop();
        let (m, h) = boolean_any(&a, &open, Union).unwrap();
        assert!(stats::compute(&m).watertight && h.is_none());
        // değmeyen modelde neden yine söylenir
        assert!(boolean_any(&a, &cuboid([50.; 3], [5.; 3]), Union).is_err());
    }

    #[test]
    fn fuse_shells_and_colors() {
        let red = [255, 0, 0, 255];
        let mut a = cuboid([0.; 3], [10.; 3]);
        append(&mut a, &cuboid([5.; 3], [10.; 3]));
        append(&mut a, &cuboid([12.; 3], [10.; 3]));
        append(&mut a, &cuboid([40.; 3], [10.; 3]));
        let (m, n) = fuse(&a).unwrap();
        assert_eq!((n, stats::compute(&m).shells), (2, 2));
        assert!((vol(&m) - (3000. - 125. - 27. + 1000.)).abs() < 0.01);
        // oyulan yüzey aracın rengini alır, dış yüzey kendi rengini korur
        let a = cuboid([0.; 3], [10.; 3]);
        let mut b = cuboid([3., 3., 5.], [4., 4., 9.]);
        crate::ops::color::fill(&mut b, red);
        let m = check(&a, &b, Subtract, 920., 1);
        let c = m.face_colors.as_ref().unwrap();
        for f in 0..m.faces.len() {
            let inner = m.tri(f).iter().all(|v| v[0] > 2.9 && v[0] < 7.1 && v[1] > 2.9 && v[1] < 7.1) && m.tri(f).iter().any(|v| v[2] < 9.9);
            assert_eq!(c[f] == red, inner, "{:?}", m.tri(f));
        }
    }

    /// Süre: cargo test --release -p mesh-core big_boolean -- --ignored --nocapture
    #[test]
    #[ignore]
    fn big_boolean() {
        let (a, b) = (ball([0.; 3], 40., 8), ball([31., 7., 3.], 40., 8));
        let t = std::time::Instant::now();
        let m = boolean(&a, &b, Subtract).unwrap();
        let s = stats::compute(&m);
        println!("{} + {} üçgen → {} ({:?}), kapalı {}, bozuk {}", a.faces.len(), b.faces.len(), m.faces.len(), t.elapsed(), s.watertight, s.degenerate_faces);
        assert!(s.watertight);
    }
}
