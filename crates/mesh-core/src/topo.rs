//! Hızlı komşuluk tabloları (sıralama ile, paralel; milyonlarca üçgende HashMap'ten çok daha hızlı) ve en yakın yüzey araması.

use crate::mesh::Mesh;
use rayon::prelude::*;

pub const NONE: u32 = u32::MAX;

/// Aynı kenarı paylaşan yarım kenarlar (yüz · 3 + k) öbek öbek, kenar sırasıyla `each`e verilir
pub fn edge_groups(faces: &[[u32; 3]], mut each: impl FnMut(&[(u64, u32)])) {
    let mut e: Vec<(u64, u32)> = faces
        .par_iter()
        .enumerate()
        .flat_map_iter(|(f, t)| {
            (0..3).map(move |k| {
                let (a, b) = (t[k], t[(k + 1) % 3]);
                (((a.min(b) as u64) << 32) | a.max(b) as u64, (f * 3 + k) as u32)
            })
        })
        .collect();
    e.par_sort_unstable();
    e.chunk_by(|x, y| x.0 == y.0).for_each(&mut each);
}

/// Yarım kenar küçük numaralı köşeden büyüğe mi gidiyor
pub fn forward(faces: &[[u32; 3]], h: u32) -> bool {
    let (f, k) = (faces[h as usize / 3], h as usize % 3);
    f[k] < f[(k + 1) % 3]
}

/// Her yarım kenarın karşısı; kenarı tam iki yüz paylaşmıyorsa `NONE`
pub fn opposites(faces: &[[u32; 3]]) -> Vec<u32> {
    let mut o = vec![NONE; faces.len() * 3];
    edge_groups(faces, |g| {
        if let [x, y] = g {
            o[x.1 as usize] = y.1;
            o[y.1 as usize] = x.1;
        }
    });
    o
}

/// nb[f][k]: f yüzünün k. kenarının (köşe k → k+1) öbür yanındaki yüz; sınırda ya da üçlü kenarda `NONE`
pub fn neighbors(faces: &[[u32; 3]]) -> Vec<[u32; 3]> {
    let mut nb = vec![[NONE; 3]; faces.len()];
    edge_groups(faces, |g| {
        if let [(_, x), (_, y)] = *g {
            nb[x as usize / 3][x as usize % 3] = y / 3;
            nb[y as usize / 3][y as usize % 3] = x / 3;
        }
    });
    nb
}

/// Köşe → yüzler (sıkıştırılmış satır)
pub struct VertFaces {
    off: Vec<u32>,
    list: Vec<u32>,
}

impl VertFaces {
    pub fn new(vertices: usize, faces: &[[u32; 3]]) -> Self {
        let mut off = vec![0u32; vertices + 1];
        for v in faces.iter().flatten() {
            off[*v as usize + 1] += 1;
        }
        for i in 0..vertices {
            off[i + 1] += off[i];
        }
        let mut at = off.clone();
        let mut list = vec![0u32; faces.len() * 3];
        for (f, t) in faces.iter().enumerate() {
            for &v in t {
                list[at[v as usize] as usize] = f as u32;
                at[v as usize] += 1;
            }
        }
        Self { off, list }
    }

    pub fn of(&self, v: u32) -> &[u32] {
        &self.list[self.off[v as usize] as usize..self.off[v as usize + 1] as usize]
    }
}

/// Yüzeyde en yakın nokta araması için kutu ağacı
pub struct Surface {
    tris: Vec<[[f32; 3]; 3]>,
    nodes: Vec<Node>,
}

/// (en küçük, en büyük, baş, son, sağ çocuk; 0 = yaprak). Sol çocuk hemen arkadadır.
type Node = ([f32; 3], [f32; 3], u32, u32, u32);

impl Surface {
    pub fn new(m: &Mesh) -> Self {
        Self::of((0..m.faces.len()).into_par_iter().map(|f| m.tri(f)).collect())
    }

    pub fn is_empty(&self) -> bool {
        self.tris.is_empty()
    }

    /// Çizgi parçalarına uzaklık için (iki ucu aynı üçgenler)
    pub fn lines(l: impl Iterator<Item = [[f32; 3]; 2]>) -> Self {
        Self::of(l.map(|[a, b]| [a, b, b]).collect())
    }

    pub(crate) fn of(tris: Vec<[[f32; 3]; 3]>) -> Self {
        let mut tris = tris;
        let nodes = Self::build(&mut tris, 0);
        Self { tris, nodes }
    }

    /// `tris`in ağacı; `a`: dilimin bütün içindeki yeri. Düğüm numaraları dilime göredir
    fn build(tris: &mut [[[f32; 3]; 3]], a: usize) -> Vec<Node> {
        let mut out = Vec::with_capacity(tris.len() / 4 + 1);
        Self::grow(tris, a, &mut out);
        out
    }

    fn grow(tris: &mut [[[f32; 3]; 3]], a: usize, out: &mut Vec<Node>) {
        let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
        for p in tris.iter().flatten() {
            for k in 0..3 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
        let me = out.len();
        let n = tris.len();
        out.push((lo, hi, a as u32, (a + n) as u32, 0));
        if n <= 8 {
            return;
        }
        let k = (0..3).max_by(|&x, &y| (hi[x] - lo[x]).total_cmp(&(hi[y] - lo[y]))).unwrap();
        let mid = (2 * a + n) / 2 - a;
        tris.select_nth_unstable_by(mid, |p, q| (p[0][k] + p[1][k] + p[2][k]).total_cmp(&(q[0][k] + q[1][k] + q[2][k])));
        let (l, r) = tris.split_at_mut(mid);
        if n < 50_000 {
            Self::grow(l, a, out);
            out[me].4 = out.len() as u32;
            return Self::grow(r, a + mid, out);
        }
        // iki yarı ayrı çekirdeklerde; sonuç tek çekirdektekiyle aynıdır
        let (l, r) = rayon::join(|| Self::build(l, a), || Self::build(r, a + mid));
        for (part, right) in [(l, false), (r, true)] {
            let base = out.len() as u32;
            if right {
                out[me].4 = base;
            }
            out.extend(part.into_iter().map(|mut x| {
                x.4 += if x.4 > 0 { base } else { 0 };
                x
            }));
        }
    }

    /// `p`den `dir` yönüne giden ışının gövdeden çıktığı yere uzaklığı (yalnız ışınla aynı yöne bakan yüzler); yoksa sonsuz
    pub fn exit(&self, p: [f32; 3], dir: [f32; 3]) -> f32 {
        self.shoot(p, dir, 1.0).0
    }

    /// `p`den `dir` yönüne giden ışının gövdeye girdiği ilk yere uzaklık; yoksa sonsuz
    pub fn enter(&self, p: [f32; 3], dir: [f32; 3]) -> f32 {
        self.shoot(p, dir, -1.0).0
    }

    /// `p`den içeri (`-n`) ya da dışarı (`n`) bakınca karşıda duran yüzeye uzaklık. Eğik yüzey (kama ucu, köşe) karşı sayılmaz: sonsuz
    pub fn facing(&self, p: [f32; 3], n: [f32; 3], outward: bool) -> f32 {
        use crate::mesh::{cross, dot, len, sub};
        let (d, f) = self.shoot(p, if outward { n } else { n.map(|x| -x) }, if outward { -1.0 } else { 1.0 });
        let Some(t) = self.tris.get(f) else { return f32::INFINITY };
        let h = cross(sub(t[1], t[0]), sub(t[2], t[0]));
        if dot(h, n) < -0.7 * len(h) { d } else { f32::INFINITY }
    }

    /// Işının `max` içinde değdiği ilk yüz, hangi yöne bakarsa baksın: uzaklık, yüzün yönü, yüzün önünden mi değdi
    pub fn look(&self, p: [f32; 3], dir: [f32; 3], max: f32) -> Option<(f32, [f32; 3], bool)> {
        use crate::mesh::{cross, normalize, sub};
        let (a, b) = (self.reach(p, dir, -1.0, max), self.reach(p, dir, 1.0, max));
        let front = a.0 <= b.0;
        let (d, f) = if front { a } else { b };
        let t = self.tris.get(f)?;
        Some((d, normalize(cross(sub(t[1], t[0]), sub(t[2], t[0]))), front))
    }

    /// `side` 1: gövdeden çıkılan, -1: gövdeye girilen ilk yüz
    fn shoot(&self, p: [f32; 3], dir: [f32; 3], side: f32) -> (f32, usize) {
        self.reach(p, dir, side, f32::INFINITY)
    }
    fn reach(&self, p: [f32; 3], dir: [f32; 3], side: f32, max: f32) -> (f32, usize) {
        use crate::mesh::{cross, dot, sub};
        let (mut best, mut at) = (max, usize::MAX);
        if self.tris.is_empty() {
            return (best, at);
        }
        let inv = dir.map(|x| 1.0 / x);
        let enter = |n: usize| {
            let (mut lo, mut hi) = (0.0f32, f32::INFINITY);
            for k in 0..3 {
                let (a, b) = ((self.nodes[n].0[k] - p[k]) * inv[k], (self.nodes[n].1[k] - p[k]) * inv[k]);
                // düzlemin üstünde 0 · ∞ = NaN: min/max NaN'ı atlar
                lo = lo.max(a.min(b));
                hi = hi.min(a.max(b));
            }
            if lo <= hi * 1.0001 + 1e-5 { lo } else { f32::INFINITY }
        };
        let mut stack = vec![(0usize, enter(0))];
        while let Some((n, d)) = stack.pop() {
            if d >= best {
                continue;
            }
            let (_, _, a, b, right) = self.nodes[n];
            if right == 0 {
                for (i, t) in self.tris[a as usize..b as usize].iter().enumerate() {
                    let (e1, e2) = (sub(t[1], t[0]), sub(t[2], t[0]));
                    let h = cross(dir, e2);
                    let det = dot(e1, h);
                    // det < 0: yüz ışınla aynı yöne bakar (çıkış)
                    if det * side >= -1e-12 {
                        continue;
                    }
                    let s = sub(p, t[0]);
                    let q = cross(s, e1);
                    let (u, v, w) = (dot(s, h) / det, dot(dir, q) / det, dot(e2, q) / det);
                    if u >= -1e-5 && v >= -1e-5 && u + v <= 1.0 + 1e-5 && w > 0.0 && w < best {
                        (best, at) = (w, a as usize + i);
                    }
                }
            } else {
                let (l, r) = ((n + 1, enter(n + 1)), (right as usize, enter(right as usize)));
                stack.extend(if l.1 < r.1 { [r, l] } else { [l, r] });
            }
        }
        (best, at)
    }

    pub fn closest(&self, p: [f32; 3]) -> [f32; 3] {
        self.nearest(p).0
    }

    /// En yakın nokta ve üstünde durduğu yüzün yönü (birim; yüz yozsa sıfır)
    pub fn closest_normal(&self, p: [f32; 3]) -> ([f32; 3], [f32; 3]) {
        use crate::mesh::{cross, len, sub};
        let (at, f) = self.nearest(p);
        let n = self.tris.get(f).map_or([0.0; 3], |t| cross(sub(t[1], t[0]), sub(t[2], t[0])));
        let l = len(n);
        let n = if l > 1e-9 { n.map(|x| x / l) } else { [0.0; 3] };
        (at, n)
    }

    fn nearest(&self, p: [f32; 3]) -> ([f32; 3], usize) {
        let far = |n: usize| (0..3).map(|k| (self.nodes[n].0[k] - p[k]).max(p[k] - self.nodes[n].1[k]).max(0.0).powi(2)).sum::<f32>();
        let (mut best, mut at, mut hit) = (f32::MAX, p, usize::MAX);
        let mut stack = vec![(0usize, if self.tris.is_empty() { f32::MAX } else { far(0) })];
        while let Some((n, d)) = stack.pop() {
            if d >= best {
                continue;
            }
            let (_, _, a, b, right) = self.nodes[n];
            if right == 0 {
                for (i, t) in self.tris[a as usize..b as usize].iter().enumerate() {
                    let q = closest_on(p, *t);
                    let d = (0..3).map(|k| (q[k] - p[k]).powi(2)).sum::<f32>();
                    if d < best {
                        (best, at, hit) = (d, q, a as usize + i);
                    }
                }
            } else {
                let (l, r) = ((n + 1, far(n + 1)), (right as usize, far(right as usize)));
                stack.extend(if l.1 < r.1 { [r, l] } else { [l, r] });
            }
        }
        (at, hit)
    }
}

/// Her yüzün altındaki et kalınlığı (mm): yüzün ortasından içeri doğru; karşısı eğikse sonsuz
pub fn thickness(m: &Mesh) -> Vec<f32> {
    let s = Surface::new(m);
    (0..m.faces.len())
        .into_par_iter()
        .map(|f| {
            let (t, n) = (m.tri(f), m.face_normal(f));
            // köşegene denk gelmeyen nokta: ışın karşı yüzün kenarından kaçmasın
            s.facing([0, 1, 2].map(|k| t[0][k] * 0.36 + t[1][k] * 0.33 + t[2][k] * 0.31), n, false)
        })
        .collect()
}

/// `thickness` gibi, ama düğümlü ya da açık ağda ölçüm onarılmış kopyada yapılır: yapışık kırıntılar ve ters yüzler yanıltmaz
pub fn sound_thickness(m: &Mesh) -> Vec<f32> {
    if m.faces.is_empty() || crate::stats::compute(m).watertight {
        return thickness(m);
    }
    let mut r = m.clone();
    crate::ops::repair::auto_repair(&mut r);
    let s = Surface::new(&r);
    (0..m.faces.len())
        .into_par_iter()
        .map(|f| {
            let t = m.tri(f);
            let (p, n) = s.closest_normal([0, 1, 2].map(|k| t[0][k] * 0.36 + t[1][k] * 0.33 + t[2][k] * 0.31));
            if n == [0.0; 3] { f32::INFINITY } else { s.facing(p, n, false) }
        })
        .collect()
}

/// Üçgendeki en yakın nokta (Ericson)
pub(crate) fn closest_on(p: [f32; 3], [a, b, c]: [[f32; 3]; 3]) -> [f32; 3] {
    use crate::mesh::{dot, sub};
    let mix = |u: [f32; 3], v: [f32; 3], t: f32| [0, 1, 2].map(|k| u[k] + (v[k] - u[k]) * t);
    let (ab, ac, ap) = (sub(b, a), sub(c, a), sub(p, a));
    let (d1, d2) = (dot(ab, ap), dot(ac, ap));
    if d1 <= 0.0 && d2 <= 0.0 {
        return a;
    }
    let bp = sub(p, b);
    let (d3, d4) = (dot(ab, bp), dot(ac, bp));
    if d3 >= 0.0 && d4 <= d3 {
        return b;
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        return mix(a, b, d1 / (d1 - d3).max(1e-30));
    }
    let cp = sub(p, c);
    let (d5, d6) = (dot(ab, cp), dot(ac, cp));
    if d6 >= 0.0 && d5 <= d6 {
        return c;
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        return mix(a, c, d2 / (d2 - d6).max(1e-30));
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && d4 - d3 >= 0.0 && d5 - d6 >= 0.0 {
        return mix(b, c, (d4 - d3) / ((d4 - d3) + (d5 - d6)).max(1e-30));
    }
    let s = 1.0 / (va + vb + vc);
    let (v, w) = (vb * s, vc * s);
    [0, 1, 2].map(|k| a[k] + ab[k] * v + ac[k] * w)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wall_thickness() {
        let m = crate::ops::shapes::make(crate::ops::shapes::Shape::Box, [30.0, 20.0, 2.0], 4).unwrap();
        for (f, t) in thickness(&m).into_iter().enumerate() {
            let n = m.face_normal(f);
            let want = if n[2].abs() > 0.5 { 2.0 } else if n[0].abs() > 0.5 { 30.0 } else { 20.0 };
            assert!((t - want).abs() < 1e-3, "{f}: {t}");
        }
    }

    #[test]
    fn neighbors_and_closest() {
        let m = crate::io::tests::cube();
        let nb = neighbors(&m.faces);
        for (f, n) in nb.iter().enumerate() {
            for k in 0..3 {
                assert!(n[k] != NONE && nb[n[k] as usize].contains(&(f as u32)));
            }
        }
        let vf = VertFaces::new(m.vertices.len(), &m.faces);
        assert_eq!((0..8).map(|v| vf.of(v).len()).sum::<usize>(), 36);
        let s = Surface::new(&m);
        let q = s.closest([0.3, 0.4, 5.0]);
        assert!((q[0] - 0.3).abs() < 1e-6 && (q[1] - 0.4).abs() < 1e-6 && q[2] == 1.0);
        assert_eq!(s.closest([2.0, 2.0, 2.0]), [1.0, 1.0, 1.0]);
    }
}
