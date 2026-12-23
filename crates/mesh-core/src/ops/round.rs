//! Yuvarlak yer: delik, mil, yuvarlatılmış kenar. Tıklanan yüzden silindiri tanır (`find`, `find_near`) ve
//! modelin geri kalanına dokunmadan çapını değiştirir (`resize`).

use super::boundary_loops;
use super::imprint::{circle, face_color, imprint, patches, remove_faces, segments, Patch, Weave};
use super::transform::align;
use crate::mesh::Mesh;
use crate::topo::neighbors;
use serde::Serialize;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::f64::consts::{PI, TAU};

type V = [f64; 3];

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Round {
    /// eksenin orta noktası
    pub center: [f32; 3],
    pub axis: [f32; 3],
    pub radius: f32,
    /// eksen boyunca uzunluk
    pub length: f32,
    /// delik (malzeme dışarıda); değilse mil
    pub hole: bool,
    /// çevrenin ne kadarı var (derece)
    pub arc: f32,
    /// yüzeyde bir nokta ve yönü: `resize` bununla bulur
    pub at: [f32; 3],
    pub normal: [f32; 3],
    #[serde(skip)]
    pub faces: Vec<u32>,
}

impl Round {
    pub fn full(&self) -> bool {
        self.arc >= 359.0
    }
}

fn v(a: [f32; 3]) -> V {
    a.map(f64::from)
}
fn sub(a: V, b: V) -> V {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn dot(a: V, b: V) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: V, b: V) -> V {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
fn len(a: V) -> f64 {
    dot(a, a).sqrt()
}
fn unit(a: V) -> V {
    let l = len(a).max(1e-300);
    a.map(|x| x / l)
}
/// Birim normal ve iki kat alan
fn plane(m: &Mesh, f: usize) -> (V, f64) {
    let t = m.tri(f).map(v);
    let n = cross(sub(t[1], t[0]), sub(t[2], t[0]));
    (unit(n), len(n))
}

#[derive(Clone, Copy)]
struct Cyl {
    c: V,
    axis: V,
    r: f64,
}

impl Cyl {
    fn frame(&self) -> (V, V) {
        let p = if self.axis[0].abs() < 0.7 { [1., 0., 0.] } else { [0., 1., 0.] };
        let u = unit(cross(self.axis, p));
        (u, cross(self.axis, u))
    }
    /// eksene dik bileşen
    fn radial(&self, p: V) -> V {
        let d = sub(p, self.c);
        let h = dot(d, self.axis);
        [0, 1, 2].map(|k| d[k] - self.axis[k] * h)
    }
}

/// Bu açıdan (derece) keskin kenar yuvarlak yüzeyin parçası sayılmaz
const BEND: f64 = 41.0;

/// Üç noktadan geçen çember
fn circum(a: [f64; 2], b: [f64; 2], c: [f64; 2]) -> Option<([f64; 2], f64)> {
    let (p, q) = ([b[0] - a[0], b[1] - a[1]], [c[0] - a[0], c[1] - a[1]]);
    let d = 2.0 * (p[0] * q[1] - p[1] * q[0]);
    let (pp, qq) = (p[0] * p[0] + p[1] * p[1], q[0] * q[0] + q[1] * q[1]);
    if d.abs() < 1e-9 * (pp + qq) {
        return None;
    }
    let o = [(q[1] * pp - p[1] * qq) / d, (p[0] * qq - q[0] * pp) / d];
    Some(([o[0] + a[0], o[1] + a[1]], o[0].hypot(o[1])))
}

/// En küçük kareler çemberi
fn fit(p: &[[f64; 2]]) -> Option<([f64; 2], f64)> {
    let n = p.len() as f64;
    let c = p.iter().fold([0.0; 2], |s, q| [s[0] + q[0] / n, s[1] + q[1] / n]);
    let (mut uu, mut uv, mut vv, mut uz, mut vz, mut zz) = (0.0, 0.0, 0.0, 0.0, 0.0, 0.0);
    for q in p {
        let (x, y) = (q[0] - c[0], q[1] - c[1]);
        let z = x * x + y * y;
        uu += x * x;
        uv += x * y;
        vv += y * y;
        uz += x * z;
        vz += y * z;
        zz += z;
    }
    let d = uu * vv - uv * uv;
    if d <= 1e-9 * (uu + vv).powi(2) {
        return None;
    }
    let (a, b) = ((uz * vv - vz * uv) / d / 2.0, (vz * uu - uz * uv) / d / 2.0);
    Some(([a + c[0], b + c[1]], (a * a + b * b + zz / n).sqrt()))
}

/// Simetrik 3×3 matrisin özdeğerleri (küçükten büyüğe) ve vektörleri (Jacobi)
pub(crate) fn eigen(mut a: [[f64; 3]; 3]) -> [(f64, V); 3] {
    let mut q = [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.0f64]];
    for _ in 0..12 {
        for (i, j) in [(0, 1), (0, 2), (1, 2)] {
            if a[i][j].abs() < 1e-300 {
                continue;
            }
            let t = 0.5 * (2.0 * a[i][j]).atan2(a[i][i] - a[j][j]);
            let (s, c) = t.sin_cos();
            for k in 0..3 {
                let (x, y) = (a[k][i], a[k][j]);
                (a[k][i], a[k][j]) = (c * x + s * y, c * y - s * x);
            }
            for k in 0..3 {
                let (x, y) = (a[i][k], a[j][k]);
                (a[i][k], a[j][k]) = (c * x + s * y, c * y - s * x);
            }
            for r in &mut q {
                let (x, y) = (r[i], r[j]);
                (r[i], r[j]) = (c * x + s * y, c * y - s * x);
            }
        }
    }
    let mut o = [0, 1, 2].map(|k| (a[k][k], [q[0][k], q[1][k], q[2][k]]));
    o.sort_by(|x, y| x.0.total_cmp(&y.0));
    o
}

/// 5 bilinmeyenli denklem (sağ taraf son sütunda)
fn solve(mut a: [[f64; 6]; 5]) -> Option<[f64; 5]> {
    for i in 0..5 {
        let p = (i..5).max_by(|&x, &y| a[x][i].abs().total_cmp(&a[y][i].abs()))?;
        a.swap(i, p);
        if a[i][i].abs() < 1e-300 {
            return None;
        }
        for r in 0..5 {
            if r != i {
                let k = a[r][i] / a[i][i];
                let from = a[i];
                a[r].iter_mut().zip(from).for_each(|(x, y)| *x -= k * y);
            }
        }
    }
    Some([0, 1, 2, 3, 4].map(|i| a[i][5] / a[i][i]))
}

/// Eksen X, Y ya da Z'ye yuvarlama payı kadar yakınsa tam o eksen: düz yüzler düz kalsın
fn snapped(a: V) -> V {
    match (0..3).find(|&k| a[k].abs() > 1.0 - 1e-10) {
        Some(k) => [0, 1, 2].map(|i| if i == k { a[k].signum() } else { 0.0 }),
        None => a,
    }
}

struct Finder<'a> {
    m: &'a Mesh,
    nb: Vec<[u32; 3]>,
}

impl Finder<'_> {
    /// `seed`den komşuluklarla yayılır; `ok(yüz, normal, önceki normal)`
    fn flood(&self, seed: usize, max: usize, ok: impl Fn(usize, V, V) -> bool) -> Vec<u32> {
        let mut seen: HashSet<u32> = HashSet::from([seed as u32]);
        let mut out = vec![seed as u32];
        let mut i = 0;
        while i < out.len() && out.len() < max {
            let f = out[i] as usize;
            i += 1;
            let n = plane(self.m, f).0;
            for &g in &self.nb[f] {
                if (g as usize) < self.nb.len() && !seen.contains(&g) && ok(g as usize, plane(self.m, g as usize).0, n) {
                    seen.insert(g);
                    out.push(g);
                }
            }
        }
        out
    }

    /// Silindirin yüzleri: köşeleri çembere, yönleri eksene uyan komşular
    fn wall(&self, seed: usize, c: &Cyl, tol: f64, lean: f64) -> Vec<u32> {
        let side = |f: usize, n: V| {
            let t = self.m.tri(f).map(v);
            let g = [0, 1, 2].map(|k| (t[0][k] + t[1][k] + t[2][k]) / 3.0);
            dot(n, unit(c.radial(g)))
        };
        let out = side(seed, plane(self.m, seed).0).signum();
        let fits = |f: usize, n: V| {
            let thin = plane(self.m, f).1 < 1e-9 * c.r * c.r;
            self.m.tri(f).iter().all(|&p| (len(c.radial(v(p))) - c.r).abs() <= tol) && (thin || (dot(n, c.axis).abs() <= lean && side(f, n) * out > 0.7))
        };
        if !fits(seed, plane(self.m, seed).0) {
            return Vec::new();
        }
        self.flood(seed, usize::MAX, |g, n, _| fits(g, n))
    }

    /// Yalnız yönün değiştiği köşeler: kirişin ortasındakiler çapı küçültür
    fn corners(&self, wall: &[u32]) -> Vec<u32> {
        let mut first: HashMap<u32, (V, bool)> = HashMap::new();
        for &f in wall {
            let (n, a) = plane(self.m, f as usize);
            // iğne üçgenin yönü yuvarlamayla sapar, sahte köşe gösterir
            let t = self.m.tri(f as usize).map(v);
            let long = (0..3).map(|k| len(sub(t[k], t[(k + 1) % 3]))).fold(0.0, f64::max);
            if a < 5e-4 * long {
                continue;
            }
            for &p in &self.m.faces[f as usize] {
                let e = first.entry(p).or_insert((n, false));
                e.1 |= dot(e.0, n) < 0.99995;
            }
        }
        let mut ids: Vec<u32> = first.iter().filter(|x| x.1 .1).map(|x| *x.0).collect();
        if ids.len() < 6 {
            ids = first.keys().copied().collect();
        }
        ids.sort_unstable();
        ids
    }

    /// Yüzlerin köşelerine çember oturtur
    fn refit(&self, wall: &[u32], axis: V, near: V) -> Option<Cyl> {
        let base = Cyl { c: near, axis, r: 1.0 };
        let (u, w) = base.frame();
        let ids = self.corners(wall);
        let pts: Vec<[f64; 2]> = ids.iter().map(|&i| sub(v(self.m.vertices[i as usize]), near)).map(|d| [dot(d, u), dot(d, w)]).collect();
        let (c, r) = fit(&pts)?;
        Some(Cyl { c: [0, 1, 2].map(|k| near[k] + u[k] * c[0] + w[k] * c[1]), axis, r })
    }

    /// Yönü yuvarlama hatasına kalacak kadar ince üçgen
    fn needle(&self, f: usize) -> bool {
        let t = self.m.tri(f).map(v);
        let long = (0..3).map(|k| len(sub(t[k], t[(k + 1) % 3]))).fold(0.0, f64::max);
        plane(self.m, f).1 < 1e-3 * long
    }

    /// Yüzün bulunduğu düz şerit
    fn flat(&self, f: usize) -> Vec<u32> {
        let (n0, p0) = (plane(self.m, f).0, v(self.m.tri(f)[0]));
        // iğne üçgenin yönü yuvarlamayla sapar: düzlemdeyse şeridin parçasıdır
        self.flood(f, 4000, move |g, n, _| {
            let d = dot(n, n0);
            d > 0.99999 || (d > 0.5 && {
                let t = self.m.tri(g).map(v);
                let pay = if self.needle(g) { 1e-3 } else if d > 0.9 { 5e-5 } else { 0.0 };
                t.iter().all(|p| dot(sub(*p, p0), n0).abs() < pay)
            })
        })
    }

    /// Komşu iki düz şeritten tam silindir
    fn sharp(&self, seed: usize) -> Vec<Cyl> {
        let n0 = plane(self.m, seed).0;
        let strip = self.flat(seed);
        let inside: HashSet<u32> = strip.iter().copied().collect();
        let mut out: Vec<Cyl> = Vec::new();
        let mut tried: Vec<V> = Vec::new();
        for &f in &strip {
            for &g in &self.nb[f as usize] {
                if g as usize >= self.nb.len() || inside.contains(&g) || tried.len() >= 8 {
                    continue;
                }
                let (n1, a) = plane(self.m, g as usize);
                if a < 1e-12 || dot(n0, n1) < BEND.to_radians().cos() || tried.iter().any(|t| dot(*t, n1) > 0.99999) {
                    continue;
                }
                tried.push(n1);
                let axis = snapped(unit(cross(n0, n1)));
                let o = v(self.m.tri(seed)[0]);
                let (u, w) = Cyl { c: o, axis, r: 1.0 }.frame();
                // şeridin eksene dik kesiti bir doğru parçasıdır; uçları çemberin üstündedir
                let ends = |faces: &[u32], n: V| {
                    let along = cross(axis, n);
                    let (mut lo, mut hi) = ((f64::MAX, [0.0; 2]), (f64::MIN, [0.0; 2]));
                    for &f in faces {
                        for p in self.m.tri(f as usize) {
                            let d = sub(v(p), o);
                            let (x, q) = (dot(d, along), [dot(d, u), dot(d, w)]);
                            if x < lo.0 {
                                lo = (x, q);
                            }
                            if x > hi.0 {
                                hi = (x, q);
                            }
                        }
                    }
                    [lo.1, hi.1]
                };
                let [a, b] = ends(&strip, n0);
                let [c, d] = ends(&self.flat(g as usize), n1);
                let gap = |p: [f64; 2]| (p[0] - a[0]).hypot(p[1] - a[1]).min((p[0] - b[0]).hypot(p[1] - b[1]));
                let far = if gap(c) > gap(d) { c } else { d };
                if let Some((c, r)) = circum(a, b, far) {
                    out.push(Cyl { c: [0, 1, 2].map(|k| o[k] + u[k] * c[0] + w[k] * c[1]), axis, r });
                }
            }
        }
        out
    }

    /// Çevrenin dolu kısmı (derece)
    fn arc(&self, wall: &[u32], c: &Cyl) -> f64 {
        const N: usize = 180;
        let (u, w) = c.frame();
        let mut on = [false; N];
        for &f in wall {
            let a = self.m.tri(f as usize).map(|p| c.radial(v(p))).map(|d| dot(d, w).atan2(dot(d, u)));
            let near = |x: f64| x - TAU * ((x - a[0]) / TAU).round();
            let (b, d) = (near(a[1]), near(a[2]));
            let (lo, hi) = (a[0].min(b).min(d), a[0].max(b).max(d));
            let k = N as f64 / TAU;
            let mut i = (lo * k).floor() as i64;
            while (i as f64) < hi * k {
                on[i.rem_euclid(N as i64) as usize] = true;
                i += 1;
            }
        }
        on.iter().filter(|x| **x).count() as f64 * 360.0 / N as f64
    }

    fn report(&self, seed: usize, wall: Vec<u32>, c: Cyl) -> Round {
        let (mut lo, mut hi) = (f64::MAX, f64::MIN);
        for &f in &wall {
            for p in self.m.tri(f as usize) {
                let h = dot(sub(v(p), c.c), c.axis);
                lo = lo.min(h);
                hi = hi.max(h);
            }
        }
        // `at` ince üçgene denk gelmesin
        let f = if plane(self.m, seed).1 > 1e-9 { seed } else { wall.iter().copied().max_by(|a, b| plane(self.m, *a as usize).1.total_cmp(&plane(self.m, *b as usize).1)).unwrap_or(seed as u32) as usize };
        let t = self.m.tri(f).map(v);
        let at = [0, 1, 2].map(|k| (t[0][k] + t[1][k] + t[2][k]) / 3.0);
        let n = plane(self.m, f).0;
        let f32s = |a: V| a.map(|x| x as f32);
        Round {
            center: f32s([0, 1, 2].map(|k| c.c[k] + c.axis[k] * (lo + hi) / 2.0)),
            axis: f32s(c.axis),
            radius: c.r as f32,
            length: (hi - lo) as f32,
            hole: dot(n, c.radial(at)) < 0.0,
            arc: self.arc(&wall, &c) as f32,
            at: f32s(at),
            normal: f32s(n),
            faces: wall,
        }
    }

    /// Farklı yöne bakan şerit sayısı (en çok `max`)
    fn strips(&self, wall: &[u32], max: usize) -> usize {
        let mut seen: Vec<V> = Vec::new();
        for &f in wall {
            let (n, a) = plane(self.m, f as usize);
            if a > 1e-12 && !seen.iter().any(|x| dot(*x, n) > 0.9999) {
                seen.push(n);
                if seen.len() >= max {
                    break;
                }
            }
        }
        seen.len()
    }

    /// Köşelere silindir oturtur: orta, eksen ve yarıçap birlikte (Gauss-Newton)
    fn polish(&self, ids: &[u32], mut c: Cyl) -> Option<Cyl> {
        let pts: Vec<V> = ids.iter().map(|&i| v(self.m.vertices[i as usize])).collect();
        let n = pts.len() as f64;
        let start = c.r;
        // orta, noktaların ortasına kaydırılır: eğim ile yer birbirine karışmasın
        let mid = pts.iter().fold([0.0; 3], |s, p| [0, 1, 2].map(|k| s[k] + p[k] / n));
        let h = dot(sub(mid, c.c), c.axis);
        c.c = [0, 1, 2].map(|k| c.c[k] + c.axis[k] * h);
        for _ in 0..12 {
            let (u, w) = c.frame();
            let mut a = [[0.0f64; 6]; 5];
            for p in &pts {
                let q = c.radial(*p);
                let l = len(q);
                if l < 1e-9 {
                    continue;
                }
                let (eu, ew) = (dot(q, u) / l, dot(q, w) / l);
                let h = dot(sub(*p, c.c), c.axis) / c.r;
                let row = [-eu, -ew, -h * eu, -h * ew, -1.0, c.r - l];
                for i in 0..5 {
                    for j in 0..6 {
                        a[i][j] += row[i] * row[j];
                    }
                }
            }
            for (i, r) in a.iter_mut().enumerate() {
                r[i] += 1e-9 * n;
            }
            let x = solve(a)?;
            let turn = [x[2] / c.r, x[3] / c.r].map(|t| t.clamp(-0.2, 0.2));
            c.c = [0, 1, 2].map(|k| c.c[k] + u[k] * x[0] + w[k] * x[1]);
            c.axis = unit([0, 1, 2].map(|k| c.axis[k] + u[k] * turn[0] + w[k] * turn[1]));
            c.r += x[4];
            if !(c.r > start * 0.2 && c.r < start * 5.0) {
                return None;
            }
            if x.iter().all(|x| x.abs() < 1e-9 * c.r) {
                break;
            }
        }
        c.axis = snapped(c.axis);
        Some(c)
    }

    /// Silindirin düz şeritleri: iki yanı çembere `pay` kadar uyanlar. Kirişin ortasında fazladan köşe olabilir,
    /// o köşe çemberin içinde kalır; bu yüzden tek üçgene değil şeridin bütününe bakılır
    fn chords(&self, seed: usize, c: &Cyl, pay: f64) -> Vec<u32> {
        let off = |p: u32| len(c.radial(v(self.m.vertices[p as usize]))) - c.r;
        let known: RefCell<HashMap<u32, bool>> = RefCell::new(HashMap::new());
        let fits = |g: usize| {
            if let Some(&k) = known.borrow().get(&(g as u32)) {
                return k;
            }
            // iğne üçgenin yönüne güvenilmez: köşeleri uyuyorsa ve ucu kapatan yüzeyde yatmıyorsa duvardandır
            let t = self.m.tri(g).map(v);
            let h = t.map(|p| dot(sub(p, c.c), c.axis));
            let long = (0..3).map(|k| len(sub(t[k], t[(k + 1) % 3]))).fold(0.0, f64::max);
            let (n, a) = plane(self.m, g);
            let tall = h.iter().copied().fold(f64::MIN, f64::max) - h.iter().copied().fold(f64::MAX, f64::min) > 0.3 * long;
            if g != seed && (a < 1e-9 * c.r * c.r || (self.needle(g) && tall)) {
                return self.m.faces[g].iter().all(|&p| off(p) <= pay && off(p) >= -tolerance(c.r));
            }
            let patch = self.flat(g);
            let along = cross(c.axis, n);
            let mut ends = [(f64::MAX, 0.0), (f64::MIN, 0.0)];
            let mut ok = dot(n, c.axis).abs() <= 0.03;
            for &p in patch.iter().flat_map(|&f| &self.m.faces[f as usize]) {
                let (x, d) = (dot(v(self.m.vertices[p as usize]), along), off(p));
                ok &= d <= pay && d >= -tolerance(c.r);
                if x < ends[0].0 {
                    ends[0] = (x, d);
                }
                if x > ends[1].0 {
                    ends[1] = (x, d);
                }
            }
            // kirişe konan köşe hem çapraz üçgende hem şerit ucunda olabilir: içeri doğru biraz daha pay
            ok &= ends.iter().all(|e| e.1 >= -pay.max(0.0025 * c.r));
            known.borrow_mut().extend(patch.iter().map(|&f| (f, ok)));
            ok
        };
        if fits(seed) { self.flood(seed, usize::MAX, |g, _, _| fits(g)) } else { Vec::new() }
    }

    /// Köşeleri tam çemberde duran silindir: CAD'den gelen ağda pay dar tutulur, bitişik yuvarlatma ve düzlük karışmaz
    fn exact(&self, seed: usize, from: &[u32], c: Cyl) -> Option<(Cyl, Vec<u32>)> {
        let mut c = self.polish(&self.corners(from), c)?;
        let mut wall = Vec::new();
        for part in [0.02, 0.006, 0.0, 0.0] {
            let pay = (part * c.r).max(0.0008 * c.r).max(0.004);
            wall = self.chords(seed, &c, pay);
            if self.strips(&wall, 4) < 4 {
                return None;
            }
            let mut ids = self.corners(&wall);
            let on: Vec<u32> = ids.iter().copied().filter(|&p| (len(c.radial(v(self.m.vertices[p as usize]))) - c.r).abs() <= pay).collect();
            if on.len() >= 8 {
                ids = on;
            }
            c = self.polish(&ids, c)?;
        }
        Some((c, wall))
    }

    fn find(&self, seed: usize) -> Option<Round> {
        self.precise(seed, &[16, 60, 240]).or_else(|| self.rough(seed))
    }

    fn precise(&self, seed: usize, sizes: &[usize]) -> Option<Round> {
        let mut best: Option<Round> = None;
        let mut keep = |r: Round| {
            if r.arc >= 60.0 && r.radius > 0.05 && r.length > 0.02 && best.as_ref().is_none_or(|b| r.arc * r.length > b.arc * b.length) {
                best = Some(r);
            }
        };
        let sharp = self.sharp(seed);
        for c in &sharp {
            let wall = self.wall(seed, c, tolerance(c.r), 0.03);
            if let Some((c, wall)) = (self.strips(&wall, 4) >= 4).then(|| self.exact(seed, &wall, *c)).flatten() {
                keep(self.report(seed, wall, c));
            }
        }
        // iki ucu farklı bölünmüş silindirde üçgenler çaprazdır, şerit yoktur: eksen yönlerin dağılımından
        for &size in sizes {
            let near = self.flood(seed, size, |_, n, p| dot(n, p) > 0.9);
            let Some(axis) = self.spread(&near).filter(|e| e[1].0 > 1e-3 && e[0].0 < 0.1 * e[1].0).map(|e| e[0].1) else { continue };
            let Some(c) = self.refit(&near, axis, v(self.m.tri(seed)[0])) else { continue };
            if let Some((c, wall)) = self.exact(seed, &near, c) {
                keep(self.report(seed, wall, c));
            }
        }
        best
    }

    /// Yüz yönlerinin alanla ağırlıklı dağılımı: en küçük özdeğerin vektörü eksendir (toplam 1)
    fn spread(&self, faces: &[u32]) -> Option<[(f64, V); 3]> {
        let mut a = [[0.0; 3]; 3];
        let mut sum = 0.0;
        for &f in faces {
            let (n, w) = plane(self.m, f as usize);
            sum += w;
            for (i, row) in a.iter_mut().enumerate() {
                for (j, x) in row.iter_mut().enumerate() {
                    *x += n[i] * n[j] * w;
                }
            }
        }
        (sum > 0.0).then(|| eigen(a.map(|r| r.map(|x| x / sum))))
    }

    /// Yeniden örülmüş ya da taranmış yüzey: yön dağılımından
    fn rough(&self, seed: usize) -> Option<Round> {
        let bend = BEND.to_radians().cos();
        let mut best: Option<Round> = None;
        for size in [60, 300, 1500, 8000] {
            let mut wall = self.flood(seed, size, |_, n, p| dot(n, p) > bend);
            let mut cyl = None;
            for round in 0..5 {
                let Some(e) = self.spread(&wall).filter(|e| e[0].0 <= 0.05 && e[1].0 >= 0.03) else {
                    cyl = None;
                    break;
                };
                let Some(c) = self.refit(&wall, snapped(e[0].1), v(self.m.tri(seed)[0])) else { break };
                wall = self.wall(seed, &c, 0.06 * c.r, if round < 2 { 0.35 } else { 0.25 });
                if wall.len() < 12 {
                    cyl = None;
                    break;
                }
                cyl = Some(c);
            }
            let Some(c) = cyl else { continue };
            let rms = {
                let d: Vec<f64> = wall.iter().flat_map(|&f| self.m.tri(f as usize)).map(|p| (len(c.radial(v(p))) - c.r).powi(2)).collect();
                (d.iter().sum::<f64>() / d.len() as f64).sqrt()
            };
            let r = self.report(seed, wall, c);
            // yüzeyin yönü eksen boyunca dönüyorsa küre gibi fıçı biçimlidir (küre 1, silindir 0)
            let mid = v(r.center);
            let (mut turn, mut span) = (0.0, 1e-300);
            for &f in &r.faces {
                let (n, a) = plane(self.m, f as usize);
                let t = self.m.tri(f as usize).map(v);
                let h = (0..3).map(|k| dot(sub(t[k], mid), c.axis)).sum::<f64>() / 3.0;
                turn += dot(n, c.axis) * h * a;
                span += h * h * a;
            }
            // eksen boyunca kısa kalan kuşak küre ya da halka gibi başka bir biçimdendir
            if rms < 0.025 * c.r && (turn / span * c.r).abs() < 0.5 && r.arc >= 120.0 && r.length > 0.35 * r.radius && best.as_ref().is_none_or(|b| r.faces.len() > b.faces.len()) {
                best = Some(r);
            }
        }
        best
    }
}

fn tolerance(r: f64) -> f64 {
    (0.035 * r).max(0.01)
}

/// `face` yüzünün bulunduğu yuvarlak yer
pub fn find(m: &Mesh, face: usize) -> Option<Round> {
    (face < m.faces.len()).then(|| Finder { m, nb: neighbors(&m.faces) }.find(face)).flatten()
}

/// `find` gibi; nokta kenara ya da köşeye yapıştıysa oraya değen öbür yüzlere de bakar
pub fn find_near(m: &Mesh, face: usize, p: [f32; 3]) -> Option<Round> {
    use rayon::prelude::*;
    if face >= m.faces.len() {
        return None;
    }
    let s = Finder { m, nb: neighbors(&m.faces) };
    s.find(face).or_else(|| {
        let near = crate::mesh::len(m.aabb().size()) * 1e-5;
        let mut touch: Vec<usize> = (0..m.faces.len()).into_par_iter().filter(|&f| f != face && super::refine::dist2(p, m.tri(f)) < near * near).collect();
        touch.truncate(24);
        touch.into_iter().filter_map(|f| s.find(f)).max_by(|a, b| a.arc.total_cmp(&b.arc))
    })
}

/// Modeldeki tam çevreli delik ve miller, asistanın listesi için. En çok `max` tane
pub fn all(m: &Mesh, max: usize) -> Vec<Round> {
    use rayon::prelude::*;
    let s = Finder { m, nb: neighbors(&m.faces) };
    // kavisli yer: komşusuyla arasında az bir açı olan yüz; düzlüklere ve keskin kenarlara bakılmaz
    let curved: Vec<u32> = (0..m.faces.len())
        .into_par_iter()
        .filter(|&f| {
            let (n, a) = plane(m, f);
            a > 1e-9 && s.nb[f].iter().any(|&g| (g as usize) < s.nb.len() && plane(m, g as usize).1 > 1e-9 && (BEND.to_radians().cos()..0.9999).contains(&dot(n, plane(m, g as usize).0)))
        })
        .map(|f| f as u32)
        .collect();
    let mut done = vec![false; m.faces.len()];
    let mut out: Vec<Round> = Vec::new();
    // bir delikte onlarca yüz var: büyük ağda her yüze bakmak gerekmez
    let step = (1 + curved.len() / 5_000).min(16);
    let mut left: Vec<u32> = curved.into_iter().step_by(step).collect();
    while !left.is_empty() && out.len() < max {
        crate::cancel::check();
        // aynı silindirin yüzleri boşuna yeniden aranmasın: her turda az sayıda, birbirinden uzak tohum
        let pick = (left.len() / 64).max(1);
        let seeds: Vec<u32> = left.iter().copied().step_by(pick).collect();
        let found: Vec<Option<Round>> = seeds.par_iter().map(|&f| {
                // yakın çevresi tek eksene dik değilse silindir değildir (heykel gibi yüzeyde boşuna aranmasın)
                let near = s.flood(f as usize, 24, |_, n, p| dot(n, p) > 0.9);
                s.spread(&near).filter(|e| e[0].0 < 0.002 && e[1].0 > 1e-4).and_then(|_| s.precise(f as usize, &[60]))
            }).collect();
        for (f, r) in seeds.into_iter().zip(found) {
            let new = !done[f as usize];
            done[f as usize] = true;
            if let Some(r) = r {
                r.faces.iter().for_each(|&g| done[g as usize] = true);
                if new && r.full() && out.len() < max {
                    out.push(r);
                }
            }
        }
        left.retain(|&f| !done[f as usize]);
    }
    out
}

// ---------------------------------------------------------------- çap değiştirme

/// Duvarın bir ucu
struct End {
    /// yerel eksende: üst +1, alt -1
    dir: f64,
    /// duvar yüzlerindeki yönüyle
    rim: Vec<u32>,
    /// ucu kapatan yüzey bütünüyle içeride kalıyorsa (kör deliğin tabanı, milin tepesi) köşeleri
    lid: Option<Vec<u32>>,
    /// uç malzemenin bittiği yerdir ama yüzeyi içeride kalmaz (borunun halka ucu)
    step: bool,
}

const SMOOTH: &str = "Bu yuvarlak yer çevresine keskin bir kenarla bağlanmıyor, çapı tek başına değiştirilemez";
const NO_ROOM: &str = "Bu çap buraya sığmıyor. Daha yakın bir çap deneyin.";

/// `at`/`normal` ile gösterilen yuvarlak yerin çapını değiştirir; başka yer oynamaz.
/// Dönen: yüzey baştan örüldüyse ızgara adımı (bkz. `boolean_any`)
pub fn resize(m: &mut Mesh, at: [f32; 3], normal: [f32; 3], diameter: f32) -> Result<Option<f32>, String> {
    if !(diameter.is_finite() && diameter > 0.05 && diameter < 1e5) {
        return Err("Geçersiz çap".into());
    }
    let (seed, _) = super::repair::nearest_face(m, at, normal).ok_or("Burada yuvarlak bir yer bulunamadı")?;
    let s = Finder { m, nb: neighbors(&m.faces) };
    let round = s.find(seed).ok_or("Burada yuvarlak bir yer bulunamadı")?;
    if !round.full() {
        return Err("Çevresi tam olmayan yuvarlak yerin çapı değiştirilemez".into());
    }
    crate::cancel::check();
    // yerel düzen: eksen +Z, orta nokta başlangıçta
    let r = align(round.axis, [0., 0., 1.]);
    let c = v(round.center);
    let rot = r.map(v);
    let local = |p: [f32; 3]| rot.map(|row| dot(row, sub(v(p), c)));
    let world = |p: V| [0, 1, 2].map(|k| ((0..3).map(|i| rot[i][k] * p[i]).sum::<f64>() + c[k]) as f32);

    let wall: HashSet<u32> = round.faces.iter().copied().collect();
    let tris: Vec<[u32; 3]> = round.faces.iter().map(|&f| m.faces[f as usize]).collect();
    let mut ends: Vec<End> = Vec::new();
    let mut clean = true;
    for lp in boundary_loops(&tris) {
        let p: Vec<V> = lp.iter().map(|&i| local(m.vertices[i as usize])).collect();
        let turn: f64 = (0..p.len())
            .map(|i| {
                let (a, b) = (p[i], p[(i + 1) % p.len()]);
                (a[0] * b[1] - a[1] * b[0]).atan2(a[0] * b[0] + a[1] * b[1])
            })
            .sum();
        if (turn.abs() - TAU).abs() < 0.1 {
            // yüzler dışa bakarken alt kenar saat yönünün tersine döner
            ends.push(End { dir: if (turn > 0.0) == round.hole { 1.0 } else { -1.0 }, rim: lp, lid: None, step: false });
        } else {
            clean = false; // duvarı yandan delen başka bir açıklık
        }
    }
    ends.sort_by(|a, b| b.dir.total_cmp(&a.dir));
    if ends.len() != 2 || ends[0].dir == ends[1].dir {
        return Err(SMOOTH.into());
    }
    let old = round.radius as f64;
    let new = diameter as f64 / 2.0;
    if (new - old).abs() < 1e-6 {
        return Err("Çap zaten bu ölçüde".into());
    }
    // uçların dışındaki yüzler
    let mut touching: Vec<Vec<u32>> = vec![Vec::new(); 2];
    let of: HashMap<u32, usize> = ends.iter().enumerate().flat_map(|(i, e)| e.rim.iter().map(move |&x| (x, i))).collect();
    for (f, t) in m.faces.iter().enumerate() {
        if let Some(&i) = t.iter().find_map(|x| of.get(x)) {
            if !wall.contains(&(f as u32)) {
                touching[i].push(f as u32);
            }
        }
    }
    for (i, e) in ends.iter_mut().enumerate() {
        // yüzey uçta belirgin dönmüyorsa (küre, yumuşak geçiş) silindirin nerede bittiği belli değildir
        let (mut sharp, mut out, mut area) = (0.0, 0.0, 1e-300);
        for &f in &touching[i] {
            let (n, a) = plane(m, f as usize);
            let d = dot(n, v(round.axis)) * a;
            sharp += d.abs();
            out += d * e.dir;
            area += a;
        }
        sharp /= area;
        e.step = (out > 0.0) != round.hole;
        if sharp < 0.3 {
            return Err(SMOOTH.into());
        }
        let mut seen: HashSet<u32> = touching[i].iter().copied().collect();
        let mut list = touching[i].clone();
        let mut verts: HashSet<u32> = HashSet::new();
        let mut k = 0;
        let inside = loop {
            let Some(&f) = list.get(k) else { break true };
            k += 1;
            let t = m.faces[f as usize];
            if t.iter().any(|x| of.get(x).is_some_and(|&j| j != i) || { let p = local(m.vertices[*x as usize]); p[0].hypot(p[1]) > old * 1.04 + 0.01 }) {
                break false;
            }
            verts.extend(t);
            for &g in &s.nb[f as usize] {
                if g as usize >= s.nb.len() {
                    // açık kenar: yüzey burada bitiyor
                    continue;
                }
                if !wall.contains(&g) && seen.insert(g) {
                    list.push(g);
                }
            }
        };
        if inside && !list.is_empty() {
            let mut l: Vec<u32> = verts.into_iter().collect();
            l.sort_unstable();
            e.lid = Some(l);
        }
    }
    let sides = s.strips(&round.faces, 256);
    drop(s);
    let k = new / old;
    let scaled = |p: [f32; 3]| {
        let q = local(p);
        world([q[0] * k, q[1] * k, q[2]])
    };
    let grows_in = (new > old) == round.hole; // modelin başka yerlerine yaklaşır mı

    // 1) köşeleri kaydır: uçtaki düz yüzler düz kalır, üçgen sayısı değişmez
    let move_verts = |ends: &[&End]| {
        let mut o = m.clone();
        let mut ids: HashSet<u32> = tris.iter().flatten().copied().collect();
        ids.extend(ends.iter().filter_map(|e| e.lid.as_ref()).flatten());
        for i in ids {
            o.vertices[i as usize] = scaled(m.vertices[i as usize]);
        }
        o
    };
    let mut last: Option<Mesh> = None;
    if clean {
        let o = move_verts(&[&ends[0], &ends[1]]);
        let ok = ends.iter().zip(&touching).filter(|(e, _)| e.lid.is_none()).all(|(_, t)| {
            t.iter().all(|&f| {
                let ((a, wa), (b, wb)) = (plane(m, f as usize), plane(&o, f as usize));
                let flat = dot(a, v(round.axis)).abs() > 0.9995 || wa < 1e-9;
                flat && (wa < 1e-9 || (dot(a, b) > 0.99 && wb > 1e-9))
            })
        });
        if ok && !(grows_in || new > old) || ok && !collides(m, &o, &round, new) {
            // çok büyüyen daire köşeli kalmasın; düz yüzde yeniden örülebiliyorsa o yeğlenir
            if k < 1.5 || sides * 2 >= segments(new) {
                *m = o;
                return Ok(None);
            }
            last = Some(o);
        }
        let o = if ends.iter().any(|e| e.step && e.lid.is_none()) { None } else { reweave(m, &round, &ends, &move_verts, rot, c, new, segments(new).max(sides)) };
        if let Some(o) = o {
            if new < old && round.hole || !collides(m, &o, &round, new) {
                *m = o;
                return Ok(None);
            }
        }
        if let Some(o) = last {
            *m = o;
            return Ok(None);
        }
    }
    // 2) halka ekle / çıkar
    let grow = new > old;
    if !grow {
        if !clean {
            return Err("Bu yeri kesen başka bir açıklık var; yalnız büyütülebilir".into());
        }
        // düz olmayan yüzeyin hizası halkayla tutturulamaz
        let flat = |t: &[u32]| t.iter().all(|&f| dot(plane(m, f as usize).0, v(round.axis)).abs() > 0.9995 || plane(m, f as usize).1 < 1e-9);
        if ends.iter().zip(&touching).any(|(e, t)| !e.step && !flat(t)) {
            return Err(NO_ROOM.into());
        }
    }
    let (lo, hi) = (-round.length as f64 / 2.0, round.length as f64 / 2.0);
    let reach = |e: &End| {
        if e.step == grow {
            return 0.0;
        }
        // karşıdaki yüzeye değmeden
        let wide = new.max(old);
        let mut gap = f64::MAX;
        for f in 0..m.faces.len() {
            let t = m.tri(f).map(local);
            let far = |i: usize, s: f64| t.iter().map(|p| p[i] * s).fold(f64::MAX, f64::min);
            if far(0, 1.0) > wide || far(0, -1.0) > wide || far(1, 1.0) > wide || far(1, -1.0) > wide {
                continue;
            }
            let nz = cross(sub(t[1], t[0]), sub(t[2], t[0]))[2] * e.dir;
            let z = far(2, e.dir) - hi;
            if z > 0.005 && nz != 0.0 && (nz < 0.0) == (round.hole == grow) {
                gap = gap.min(z);
            }
        }
        (new - old).abs().min(5.0).max(0.3).min(gap / 2.0)
    };
    let (up, down) = (reach(&ends[0]), reach(&ends[1]));
    // eski duvarın iki yanına azıcık taşar
    let (mut rin, mut rout) = (f64::MAX, 0.0f64);
    for t in &tris {
        let p = t.map(|i| local(m.vertices[i as usize]));
        for k in 0..3 {
            let (a, b) = (p[k], p[(k + 1) % 3]);
            rout = rout.max(a[0].hypot(a[1]));
            rin = rin.min(((a[0] + b[0]) / 2.0).hypot((a[1] + b[1]) / 2.0));
        }
    }
    let n = segments(new.max(old)).max(sides);
    let (inner, outer) = if grow { ((rin - 0.03).max(rin * 0.5), new) } else { (new, rout / (PI / n as f64).cos() + 0.03) };
    let mut tool = ring(inner, outer, lo - down, hi + up, n);
    for p in &mut tool.vertices {
        *p = world(v(*p));
    }
    if m.has_colors() {
        tool.face_colors = Some(vec![face_color(m, round.faces[0] as usize); tool.faces.len()]);
    }
    let kind = if round.hole == grow { super::boolean::Kind::Subtract } else { super::boolean::Kind::Union };
    let (o, h) = super::boolean::boolean_any(m, &tool, kind)?;
    if o.faces.is_empty() {
        return Err(NO_ROOM.into());
    }
    *m = o;
    Ok(h)
}

/// Kalın halka
fn ring(inner: f64, outer: f64, lo: f64, hi: f64, n: usize) -> Mesh {
    let mut verts = Vec::with_capacity(4 * n);
    for (r, z) in [(outer, lo), (outer, hi), (inner, hi), (inner, lo)] {
        verts.extend(circle([0.0, 0.0], r, n).iter().map(|p| [p[0] as f32, p[1] as f32, z as f32]));
    }
    let n = n as u32;
    let mut faces = Vec::with_capacity(8 * n as usize);
    for k in 0..4 {
        let (a, b) = (k * n, (k + 1) % 4 * n);
        for i in 0..n {
            let j = (i + 1) % n;
            faces.push([a + i, a + j, b + j]);
            faces.push([a + i, b + j, b + i]);
        }
    }
    Mesh::new(verts, faces)
}

/// Duvarı söker, açık uçları kapatıp yeni daireyi yüzeye işler, arasına yeni duvar örer
fn reweave(m: &Mesh, round: &Round, ends: &[End], move_verts: &dyn Fn(&[&End]) -> Mesh, rot: [V; 3], c: V, new: f64, n: usize) -> Option<Mesh> {
    let color = face_color(m, round.faces[0] as usize);
    let mut lids: Vec<&End> = ends.iter().filter(|e| e.lid.is_some()).collect();
    lids.truncate(1);
    // kapalı uç yerinde ölçeklenir, açık uçların kenarı eski yerinde kalır
    let mut t = if lids.is_empty() { m.clone() } else { move_verts(&lids) };
    for e in ends.iter().filter(|e| e.lid.is_none()) {
        for &i in &e.rim {
            t.vertices[i as usize] = m.vertices[i as usize];
        }
    }
    let was = t.vertices.clone();
    for p in &mut t.vertices {
        let d = sub(v(*p), c);
        *p = rot.map(|row| dot(row, d) as f32);
    }
    let kept = t.vertices.len();
    let start = t.vertices.clone();
    remove_faces(&mut t, round.faces.iter().map(|&f| f as usize));
    let poly = circle([0.0, 0.0], new, n);
    // kapaklar
    for e in ends.iter().filter(|e| e.lid.is_none()) {
        Weave { m: &mut t, center: [0.0; 2], rev: false, color }.cap(&e.rim);
    }
    let mut rims: Vec<Vec<u32>> = Vec::new();
    for e in ends {
        if e.lid.is_some() {
            let mut rim = e.rim.clone();
            let turn: f64 = (0..rim.len())
                .map(|i| {
                    let (a, b) = (t.vertices[rim[i] as usize], t.vertices[rim[(i + 1) % rim.len()] as usize]);
                    (a[0] * b[1] - a[1] * b[0]) as f64
                })
                .sum();
            if turn < 0.0 {
                rim.reverse();
            }
            rims.push(rim);
            continue;
        }
        let z: Vec<f64> = e.rim.iter().map(|&i| t.vertices[i as usize][2] as f64 * e.dir).collect();
        let (zlo, zhi) = (z.iter().copied().fold(f64::MAX, f64::min), z.iter().copied().fold(f64::MIN, f64::max));
        // ucun çevresindeki yüzey: delikte dışa, milde gövdeye bakar
        let face = if round.hole { e.dir } else { -e.dir };
        let slack = (new - round.radius as f64).abs() * 2.0 + 0.5;
        let half = round.length as f64 * 0.25;
        let pick = |q: &[[f32; 3]; 3]| {
            let nz = (q[1][0] - q[0][0]) as f64 * (q[2][1] - q[0][1]) as f64 - (q[1][1] - q[0][1]) as f64 * (q[2][0] - q[0][0]) as f64;
            let at = q.map(|p| p[2] as f64 * e.dir);
            nz * face > 0.0 && at.iter().any(|&a| a < zhi + slack) && at.iter().any(|&a| a > zlo - slack.min(half))
        };
        let inside = imprint(&mut t, &poly, pick);
        let mid = z.iter().sum::<f64>() / z.len() as f64 * e.dir;
        let ps = patches(&t, &inside, [0.0, 0.0])?;
        let p: Patch = ps.into_iter().filter(|p| p.up == (face > 0.0)).min_by(|a, b| (a.z - mid).abs().total_cmp(&(b.z - mid).abs()))?;
        if (p.z - mid).abs() > slack {
            return None;
        }
        remove_faces(&mut t, p.faces.iter().copied());
        rims.push(p.rim);
    }
    let z = |rim: &[u32], up: bool| rim.iter().map(|&i| t.vertices[i as usize][2]).fold(if up { f32::MAX } else { f32::MIN }, if up { f32::min } else { f32::max });
    if z(&rims[0], true) <= z(&rims[1], false) {
        return None;
    }
    Weave { m: &mut t, center: [0.0; 2], rev: round.hole, color }.wall(&rims[1], &rims[0]);
    // dokunulmayan köşeler yuvarlama payı kadar bile oynamasın
    for (i, p) in t.vertices.iter_mut().enumerate() {
        if i < kept && *p == start[i] {
            *p = was[i];
        } else {
            let q = v(*p);
            *p = [0, 1, 2].map(|k| ((0..3).map(|i| rot[i][k] * q[i]).sum::<f64>() + c[k]) as f32);
        }
    }
    t.compact();
    Some(t)
}

/// Yüzey kendi içinden geçiyor mu. Üçgenler 2 µm içeri çekilerek bakılır: yuvarlama payı kadar değme sayılmaz
pub(super) fn crosses(m: &Mesh) -> bool {
    const D: f64 = 2e-3;
    let mut verts = Vec::new();
    for f in 0..m.faces.len() {
        let t = m.tri(f).map(v);
        let l = [len(sub(t[2], t[1])), len(sub(t[0], t[2])), len(sub(t[1], t[0]))];
        let around = l[0] + l[1] + l[2];
        let r = plane(m, f).1 / around.max(1e-300);
        if r <= 1.5 * D {
            continue;
        }
        let c = [0, 1, 2].map(|k| (t[0][k] * l[0] + t[1][k] * l[1] + t[2][k] * l[2]) / around);
        verts.extend(t.map(|p| [0, 1, 2].map(|k| (c[k] + (p[k] - c[k]) * (1.0 - D / r)) as f32)));
    }
    let n = verts.len() as u32 / 3;
    n > 0 && super::boolean::crosses_itself(&Mesh::new(verts, (0..n).map(|i| [3 * i, 3 * i + 1, 3 * i + 2]).collect()))
}

/// Yeni duvar modelin başka bir yüzeyinden geçiyor mu (önceden geçmiyorsa)
fn collides(old: &Mesh, new: &Mesh, round: &Round, r: f64) -> bool {
    let c = v(round.center);
    let a = v(round.axis);
    let near = |m: &Mesh| {
        let ext: V = [0, 1, 2].map(|k| a[k].abs() * round.length as f64 / 2.0 + r * (1.0 - a[k] * a[k]).max(0.0).sqrt() + 0.1);
        let mut s = m.clone();
        (s.colors, s.face_colors) = (None, None);
        s.retain_faces(|f| (0..3).all(|k| {
            let p = f.map(|i| m.vertices[i as usize][k] as f64 - c[k]);
            p.iter().any(|x| *x <= ext[k]) && p.iter().any(|x| *x >= -ext[k])
        }));
        s.compact();
        s
    };
    crosses(&near(new)) && !crosses(&near(old))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::boolean::{boolean, Kind};
    use crate::ops::imprint::drill;
    use crate::ops::shapes::{cylinder, make, Shape};
    use crate::stats::compute;

    fn plate() -> Mesh {
        make(Shape::Box, [40.0, 30.0, 10.0], 4).unwrap()
    }
    /// n köşeli dairenin alanı
    fn area(r: f64, n: usize) -> f64 {
        0.5 * n as f64 * r * r * (TAU / n as f64).sin()
    }
    fn pick(m: &Mesh, p: [f32; 3]) -> usize {
        (0..m.faces.len()).min_by(|&a, &b| crate::ops::refine::dist2(p, m.tri(a)).total_cmp(&crate::ops::refine::dist2(p, m.tri(b)))).unwrap()
    }
    #[track_caller]
    fn sound(m: &Mesh) {
        let s = compute(m);
        assert!(s.watertight && s.flipped_edges == 0 && s.non_manifold_edges == 0, "{s:?}");
        assert!(!crosses(m));
    }

    #[test]
    fn finds_hole_and_shaft() {
        let mut m = plate();
        drill(&mut m, [5.0, 3.0, 10.0], [0., 0., 1.], 6.0, 0.0, 0).unwrap();
        for x in [2.0, 8.0] {
            let r = find(&m, pick(&m, [x, 3.0, 5.0])).unwrap();
            assert!(r.hole && r.full() && (r.radius - 3.0).abs() < 1e-3 && (r.length - 10.0).abs() < 1e-3, "{r:?}");
            assert!((r.center[0] - 5.0).abs() < 1e-3 && (r.center[1] - 3.0).abs() < 1e-3);
        }
        assert!(find(&m, pick(&m, [-15.0, 0.0, 10.0])).is_none(), "düz yüz yuvarlak değil");
        // deliğin üst kenarındaki köşe
        let top = pick(&m, [-15.0, 0.0, 10.0]);
        assert!(find_near(&m, top, [8.0, 3.0, 10.0]).is_some_and(|r| r.hole));
        let c = cylinder(7.0, 7.0, 20.0, 48);
        let r = find(&c, pick(&c, [7.0, 0.0, 10.0])).unwrap();
        assert!(!r.hole && (r.radius - 7.0).abs() < 1e-3);
        // köşeli gövde ve koni yuvarlak yer sayılmaz
        let hex = cylinder(7.0, 7.0, 20.0, 6);
        assert!((0..hex.faces.len()).all(|f| find(&hex, f).is_none()));
        let cone = cylinder(10.0, 4.0, 10.0, 48);
        assert!((0..cone.faces.len()).all(|f| find(&cone, f).is_none()));
    }

    #[test]
    fn finds_tilted_and_remeshed() {
        let mut m = plate();
        drill(&mut m, [0.0, 0.0, 10.0], [0., 0., 1.], 8.0, 0.0, 0).unwrap();
        crate::ops::remesh::remesh(&mut m, 0.9, &[]).unwrap();
        let p = pick(&m, [4.0, 0.0, 5.0]);
        let r = find(&m, p).unwrap();
        assert!((r.radius - 4.0).abs() < 0.08 && r.full(), "{} {}", r.radius, r.arc);
        crate::ops::transform::rotate_deg(&mut m, [31.0, 17.0, 5.0]);
        let r = find(&m, p).unwrap();
        assert!((r.radius - 4.0).abs() < 0.08 && r.full(), "{} {}", r.radius, r.arc);
    }

    #[test]
    fn slot_and_fillet_are_partial() {
        // iki yarım daireli yarık
        let mut m = plate();
        let mut tool = cylinder(3.0, 3.0, 20.0, 48);
        tool.translate([-6.0, 0.0, -5.0]);
        let mut b = cylinder(3.0, 3.0, 20.0, 48);
        b.translate([6.0, 0.0, -5.0]);
        let mut mid = make(Shape::Box, [12.0, 6.0, 20.0], 4).unwrap();
        mid.translate([0.0, 0.0, -5.0]);
        for t in [tool, b, mid] {
            m = boolean(&m, &t, Kind::Subtract).unwrap();
        }
        let r = find(&m, pick(&m, [9.0, 0.3, 5.0])).unwrap();
        assert!((r.radius - 3.0).abs() < 0.02 && (150.0..215.0).contains(&r.arc), "{} {}", r.radius, r.arc);
        assert!(resize(&mut m, r.at, r.normal, 8.0).is_err());
    }

    #[test]
    fn resizes_only_that_hole() {
        for (depth, h) in [(0.0f32, 10.0f64), (6.0, 6.0)] {
            let mut m = plate();
            drill(&mut m, [8.0, 3.0, 10.0], [0., 0., 1.], 6.0, depth, 0).unwrap();
            drill(&mut m, [-8.0, -3.0, 10.0], [0., 0., 1.], 5.0, 0.0, 0).unwrap();
            let v0 = compute(&m).volume as f64;
            let n = 40; // segments(3.0)
            assert_eq!(segments(3.0), n);
            for d in [2.0f32, 5.0, 6.5, 10.0, 14.0] {
                let mut o = m.clone();
                let r = find(&o, pick(&o, [11.0, 3.0, 8.0])).unwrap();
                resize(&mut o, r.at, r.normal, d).unwrap();
                sound(&o);
                let got = v0 - compute(&o).volume as f64;
                let want = [n, segments(d as f64 / 2.0)].map(|k| (area(d as f64 / 2.0, k) - area(3.0, n)) * h);
                assert!(want.iter().any(|w| (got - w).abs() < 0.3 + w.abs() * 0.01), "Ø{d} {got} {want:?}");
                let r = find(&o, pick(&o, [-5.5, -3.0, 5.0])).unwrap();
                assert!((r.radius - 2.5).abs() < 1e-3, "öbür delik değişmez");
                let r = find(&o, pick(&o, [8.0 + d / 2.0, 3.0, 8.0])).unwrap();
                assert!((r.radius - d / 2.0).abs() < 1e-3 && (r.length as f64 - h).abs() < 1e-3);
            }
        }
    }

    #[test]
    fn hole_in_a_curved_wall() {
        // boru yanından delinmiş
        let mut m = cylinder(15.0, 15.0, 40.0, 96);
        let mut inner = cylinder(12.0, 12.0, 60.0, 96);
        inner.translate([0.0, 0.0, -10.0]);
        m = boolean(&m, &inner, Kind::Subtract).unwrap();
        drill(&mut m, [15.0, 0.0, 20.0], [1., 0., 0.], 6.0, -1.0, 0).unwrap();
        let v0 = compute(&m).volume;
        for (d, smaller) in [(4.0, false), (9.0, true)] {
            let mut o = m.clone();
            let r = find(&o, pick(&o, [13.4, 0.0, 23.0])).unwrap();
            assert!((r.radius - 3.0).abs() < 0.01 && r.hole, "{r:?}");
            resize(&mut o, r.at, r.normal, d).unwrap();
            sound(&o);
            assert_eq!(compute(&o).volume < v0, smaller);
            let r = find(&o, pick(&o, [13.4, 0.0, 20.0 + d / 2.0])).unwrap();
            assert!((r.radius - d / 2.0).abs() < 0.01, "{}", r.radius);
        }
    }

    #[test]
    fn shaft_tube_and_steps() {
        // tabla üstünde mil
        let mut boss = cylinder(5.0, 5.0, 13.0, 48);
        boss.translate([0.0, 0.0, 9.0]);
        let m = boolean(&plate(), &boss, Kind::Union).unwrap();
        for d in [6.0f32, 14.0] {
            let mut o = m.clone();
            let r = find(&o, pick(&o, [5.0, 0.0, 15.0])).unwrap();
            assert!(!r.hole && (r.length - 12.0).abs() < 1e-2, "{r:?}");
            resize(&mut o, r.at, r.normal, d).unwrap();
            sound(&o);
            let want = 12000.0 + PI * (d as f64 / 2.0).powi(2) * 12.0;
            assert!((compute(&o).volume as f64 - want).abs() < want * 0.004, "Ø{d} {} {want}", compute(&o).volume);
        }
        // borunun dış çapı: uçlar halka
        let mut tube = cylinder(10.0, 10.0, 20.0, 64);
        drill(&mut tube, [0.0, 0.0, 20.0], [0., 0., 1.], 8.0, 0.0, 0).unwrap();
        for d in [16.0f32, 30.0] {
            let mut o = tube.clone();
            let r = find(&o, pick(&o, [10.0, 0.0, 10.0])).unwrap();
            resize(&mut o, r.at, r.normal, d).unwrap();
            sound(&o);
            assert!((o.aabb().size()[0] - d).abs() < 0.01);
            let r = find(&o, pick(&o, [4.0, 0.0, 10.0])).unwrap();
            assert!(r.hole && (r.radius - 4.0).abs() < 1e-3);
        }
        // geniş havşalı delik: yalnız alttaki daralır
        let mut step = plate();
        drill(&mut step, [0.0, 0.0, 10.0], [0., 0., 1.], 12.0, 4.0, 0).unwrap();
        drill(&mut step, [0.0, 0.0, 6.0], [0., 0., 1.], 5.0, 0.0, 0).unwrap();
        for d in [3.0f32, 8.0] {
            let mut o = step.clone();
            let r = find(&o, pick(&o, [2.5, 0.0, 3.0])).unwrap();
            assert!((r.length - 6.0).abs() < 1e-3);
            resize(&mut o, r.at, r.normal, d).unwrap();
            sound(&o);
            let r = find(&o, pick(&o, [6.0, 0.0, 8.0])).unwrap();
            assert!((r.radius - 6.0).abs() < 1e-3);
        }
    }

    #[test]
    fn grows_past_its_surroundings_and_keeps_colors() {
        // kenara taşan ve başka deliğe değen büyüme gövde çıkararak olur
        let mut m = plate();
        drill(&mut m, [15.0, 0.0, 10.0], [0., 0., 1.], 6.0, 0.0, 0).unwrap();
        crate::ops::color::fill(&mut m, [9, 8, 7, 255]);
        let r = find(&m, pick(&m, [12.0, 0.0, 5.0])).unwrap();
        let mut o = m.clone();
        resize(&mut o, r.at, r.normal, 14.0).unwrap();
        let s = compute(&o);
        assert!(s.watertight && s.volume < compute(&m).volume - 800.0, "{s:?}");
        let mut o = m.clone();
        resize(&mut o, r.at, r.normal, 3.0).unwrap();
        assert!(o.face_colors.as_ref().map_or(o.colors.as_ref().unwrap().len() == o.vertices.len(), |c| c.len() == o.faces.len()));
        sound(&o);
        // küre: nerede bittiği belli değil
        let b = make(Shape::Sphere, [20.0; 3], 48).unwrap();
        let f = 100;
        assert!(resize(&mut b.clone(), b.tri(f)[0], b.face_normal(f), 30.0).is_err());
    }

    /// Gerçek model: `ROUND_FILE=… cargo test --release -p mesh-core round_file -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn round_file() {
        let Ok(p) = std::env::var("ROUND_FILE") else { return };
        let m = crate::io::load(std::path::Path::new(&p)).unwrap();
        let t = std::time::Instant::now();
        let s = Finder { m: &m, nb: neighbors(&m.faces) };
        println!("{} yüz, komşuluk {:?}", m.faces.len(), t.elapsed());
        let mut done: HashSet<u32> = HashSet::new();
        for f in (0..m.faces.len()).step_by((m.faces.len() / 400).max(1)) {
            if done.contains(&(f as u32)) {
                continue;
            }
            let t = std::time::Instant::now();
            let Some(r) = s.find(f) else { continue };
            done.extend(&r.faces);
            print!("Ø{:.3} boy {:.2} yay {:.0} delik {} {:?}", r.radius * 2.0, r.length, r.arc, r.hole, t.elapsed());
            if r.full() {
                for k in [0.8, 1.2] {
                    let t = std::time::Instant::now();
                    let mut o = m.clone();
                    let e = resize(&mut o, r.at, r.normal, r.radius * 2.0 * k);
                    print!(" | ×{k} {e:?} kapalı {} {:?}", compute(&o).watertight, t.elapsed());
                }
            }
            println!();
        }
    }

    #[test]
    fn neighbouring_curves_do_not_shift_the_diameter() {
        // Ø100 gövde, yanında ona gömülü ve 1 mm taşan Ø12 direk
        let mut m = ring(2.0, 50.0, 0.0, 30.0, 180);
        let mut post = ring(2.0, 6.0, 0.0, 30.0, 48);
        post.translate([45.0, 0.0, 0.0]);
        m = crate::ops::boolean::boolean(&m, &post, crate::ops::boolean::Kind::Union).unwrap();
        let f = (0..m.faces.len()).find(|&f| m.tri(f).iter().all(|p| p[0] < -40.0) && plane(&m, f).0[2].abs() < 0.1).unwrap();
        let r = find(&m, f).unwrap();
        assert!((r.radius - 50.0).abs() < 0.01, "{}", r.radius);
    }

    #[test]
    fn staggered_triangles_are_still_a_cylinder() {
        // STEP'ten gelen gibi: iki ucun bölünmesi farklı, eksen eğik
        let (lo, hi) = (circle([0.0, 0.0], 20.0, 40), circle([0.0, 0.0], 20.0, 57));
        let mut verts: Vec<[f32; 3]> = lo.iter().map(|p| [p[0] as f32, p[1] as f32, 0.0]).collect();
        verts.extend(hi.iter().map(|p| [p[0] as f32, p[1] as f32, 50.0]));
        let (n, k) = (40u32, 57u32);
        let mut faces = Vec::new();
        let (mut i, mut j) = (0, 0);
        while i < n || j < k {
            if j == k || (i < n && (i + 1) * k <= (j + 1) * n) {
                faces.push([i % n, (i + 1) % n, n + j % k]);
                i += 1;
            } else {
                faces.push([i % n, n + (j + 1) % k, n + j % k]);
                j += 1;
            }
        }
        faces.extend((1..n - 1).map(|i| [0, i + 1, i]));
        faces.extend((1..k - 1).map(|i| [n, n + i, n + i + 1]));
        let mut m = Mesh::new(verts, faces);
        sound(&m);
        crate::ops::transform::rotate_deg(&mut m, [25.0, 40.0, 0.0]);
        for f in (0..97).step_by(8) {
            let r = find(&m, f).unwrap();
            assert!(r.full() && !r.hole && (r.radius - 20.0).abs() < 1e-3 && (r.length - 50.0).abs() < 1e-2, "{f}: {r:?}");
        }
    }

    #[test]
    fn lists_every_full_round() {
        let mut m = plate();
        for (x, d) in [(-12.0f32, 4.0f32), (0.0, 6.0), (12.0, 8.0)] {
            drill(&mut m, [x, 0.0, 10.0], [0., 0., 1.], d, 0.0, 0).unwrap();
        }
        let mut d: Vec<f32> = all(&m, 99).iter().map(|r| (r.radius * 200.0).round() / 100.0).collect();
        d.sort_by(f32::total_cmp);
        assert_eq!(d, [4.0, 6.0, 8.0]);
    }

    /// `ROUND_FILE=…`: listenin süresi
    #[test]
    #[ignore]
    fn round_list_file() {
        let Ok(p) = std::env::var("ROUND_FILE") else { return };
        let m = crate::io::load(std::path::Path::new(&p)).unwrap();
        let t = std::time::Instant::now();
        let l = all(&m, 80);
        println!("LISTE {} yüz, {} yuvarlak, {:?}", m.faces.len(), l.len(), t.elapsed());
        l.iter().take(12).for_each(|r| println!("LISTE {} Ø{:.2} boy {:.1}", if r.hole { "delik" } else { "mil" }, r.radius * 2.0, r.length));
    }
}
