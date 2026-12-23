//! İçini boşaltma: yüzeye uzaklık ızgarasından `t` mm içerideki eş yüzey çıkarılır ve ters yönlü iç kabuk olarak eklenir.
//! Uzaklıktan hesaplandığı için duvar hiçbir yerde kendini kesmez; ince yerler dolu kalır.

use super::refine::dist2;
use super::{append, decimate::decimate};
use crate::mesh::{cross, dot, sub, Mesh};
use rayon::prelude::*;
use std::collections::HashMap;

/// En çok ızgara noktası (bellek ve süre)
const MAX_CELLS: f64 = 4.0e6;

pub(super) struct Grid {
    pub n: [usize; 3],
    pub o: [f32; 3],
    pub h: f32,
}

impl Grid {
    fn at(&self, i: usize, j: usize, k: usize) -> usize {
        (k * self.n[1] + j) * self.n[0] + i
    }
    pub fn pos(&self, i: usize, j: usize, k: usize) -> [f32; 3] {
        [self.o[0] + i as f32 * self.h, self.o[1] + j as f32 * self.h, self.o[2] + k as f32 * self.h]
    }
    /// Eksendeki dünya aralığının ızgara dizinleri
    fn span(&self, a: usize, lo: f32, hi: f32) -> std::ops::Range<usize> {
        let f = |x: f32| (x - self.o[a]) / self.h;
        let s = f(lo).ceil().max(0.0) as usize;
        let e = (f(hi).floor() + 1.0).clamp(0.0, self.n[a] as f32) as usize;
        s.min(e)..e
    }
}

/// Izgara noktası içeride mi (sarım sayısı > 0; iç içe ve üst üste binen kabuklar da doğru sayılır)
pub(super) fn inside(m: &Mesh, g: &Grid) -> Vec<bool> {
    let mut w = vec![0i16; g.n[0] * g.n[1] * g.n[2]];
    let layer = g.n[0] * g.n[1];
    let s = Slabs::new(m, g, 1.0);
    w.par_chunks_mut(layer * s.tall).enumerate().for_each(|(slab, w)| {
        let from = slab * s.tall;
        for f in s.faces(slab) {
            let t = m.tri(f).map(|v| v.map(|x| x as f64));
            let ar = (t[1][0] - t[0][0]) * (t[2][1] - t[0][1]) - (t[1][1] - t[0][1]) * (t[2][0] - t[0][0]);
            if ar == 0.0 {
                continue;
            }
            let r = |a: usize| {
                let (lo, hi) = t.iter().fold((f64::MAX, f64::MIN), |s, v| (s.0.min(v[a]), s.1.max(v[a])));
                g.span(a, lo as f32, hi as f32)
            };
            let (ri, rj) = (r(0), r(1));
            // ortak kenar iki üçgende de aynı sırayla hesaplanır: nokta ya birine ya öbürüne düşer
            let edge = |a: [f64; 3], b: [f64; 3], x: f64, y: f64| {
                let (p, q, s) = if (a[0], a[1]) < (b[0], b[1]) { (a, b, 1.0) } else { (b, a, -1.0) };
                let v = (q[0] - p[0]) * (y - p[1]) - (q[1] - p[1]) * (x - p[0]);
                if v == 0.0 { s } else { v * s }
            };
            for j in rj {
                for i in ri.clone() {
                    let p = g.pos(i, j, 0);
                    let (x, y) = (p[0] as f64, p[1] as f64);
                    let e = [edge(t[1], t[2], x, y), edge(t[2], t[0], x, y), edge(t[0], t[1], x, y)];
                    if !(e.iter().all(|v| *v > 0.0) || e.iter().all(|v| *v < 0.0)) {
                        continue;
                    }
                    let s = e[0] + e[1] + e[2];
                    let z = (e[0] * t[0][2] + e[1] * t[1][2] + e[2] * t[2][2]) / s;
                    let k = ((z - g.o[2] as f64) / g.h as f64).ceil().max(0.0) as usize;
                    if k >= from && k < from + w.len() / layer {
                        // aşağı bakan yüzden girilir, yukarı bakandan çıkılır
                        w[g.at(i, j, k - from)] += if ar > 0.0 { -1 } else { 1 };
                    }
                }
            }
        }
    });
    for c in layer..w.len() {
        w[c] += w[c - layer];
    }
    w.into_iter().map(|x| x > 0).collect()
}

/// Izgaranın yatay dilimleri: her çekirdek kendi dilimine değen yüzleri işler, sonuç tek çekirdektekiyle aynıdır
struct Slabs {
    /// dilimdeki katman sayısı
    tall: usize,
    /// yüzün değdiği ilk ve son dilim
    at: Vec<[u16; 2]>,
}

impl Slabs {
    /// `pad`: yüzün etkilediği komşu katmanlar
    fn new(m: &Mesh, g: &Grid, pad: f32) -> Self {
        let tall = g.n[2].div_ceil(rayon::current_num_threads() * 4).max(1);
        let slab = |k: f32| (k.clamp(0.0, (g.n[2] - 1) as f32) as usize / tall) as u16;
        let at = (0..m.faces.len())
            .into_par_iter()
            .map(|f| {
                let (lo, hi) = m.tri(f).iter().fold((f32::MAX, f32::MIN), |s, v| (s.0.min(v[2]), s.1.max(v[2])));
                [slab((lo - g.o[2]) / g.h - pad), slab((hi - g.o[2]) / g.h + pad)]
            })
            .collect();
        Self { tall, at }
    }

    fn faces(&self, slab: usize) -> impl Iterator<Item = usize> + '_ {
        self.at.iter().enumerate().filter(move |(_, s)| s[0] as usize <= slab && slab <= s[1] as usize).map(|x| x.0)
    }
}

/// Yüzeye uzaklık, `far` değerine kadar (ötesi `far`)
fn distance(m: &Mesh, g: &Grid, far: f32) -> Vec<f32> {
    nearest(m, g, far).0
}

/// `distance` ve en yakın yüz (`far`dan uzaksa `u32::MAX`)
pub(super) fn nearest(m: &Mesh, g: &Grid, far: f32) -> (Vec<f32>, Vec<u32>) {
    let len = g.n[0] * g.n[1] * g.n[2];
    let mut d = vec![far * far; len];
    let mut src = vec![u32::MAX; len];
    // yüzeye yakın noktalar: üçgenin baskın ekseni boyunca ince bir şerit
    let band = g.h * 1.8;
    let layer = g.n[0] * g.n[1];
    let s = Slabs::new(m, g, 3.0);
    d.par_chunks_mut(layer * s.tall).zip(src.par_chunks_mut(layer * s.tall)).enumerate().for_each(|(slab, (d, src))| {
        let own = slab * s.tall..slab * s.tall + d.len() / layer;
        // yalnız bu dilimin katmanları
        let cut = |axis: usize, r: std::ops::Range<usize>| if axis == 2 { r.start.max(own.start)..r.end.min(own.end) } else { r };
        for f in s.faces(slab) {
            let t = m.tri(f);
            let n = cross(sub(t[1], t[0]), sub(t[2], t[0]));
            let c = (0..3).fold(0, |b, i| if n[i].abs() > n[b].abs() { i } else { b });
            if n[c] == 0.0 {
                continue;
            }
            let (a, b) = ((c + 1) % 3, (c + 2) % 3);
            let lim = |x: usize| t.iter().fold((f32::MAX, f32::MIN), |s, v| (s.0.min(v[x]), s.1.max(v[x])));
            let (la, lb, lc) = (lim(a), lim(b), lim(c));
            let reach = band * (dot(n, n).sqrt() / n[c].abs());
            for ia in cut(a, g.span(a, la.0 - band, la.1 + band)) {
                for ib in cut(b, g.span(b, lb.0 - band, lb.1 + band)) {
                    let (pa, pb) = (g.o[a] + ia as f32 * g.h, g.o[b] + ib as f32 * g.h);
                    let z = t[0][c] - (n[a] * (pa - t[0][a]) + n[b] * (pb - t[0][b])) / n[c];
                    for ic in cut(c, g.span(c, (z - reach).max(lc.0 - band), (z + reach).min(lc.1 + band))) {
                        let mut q = [0; 3];
                        (q[a], q[b], q[c]) = (ia, ib, ic);
                        let x = g.at(q[0], q[1], q[2] - own.start);
                        let v = dist2(g.pos(q[0], q[1], q[2]), t);
                        if v < d[x] {
                            (d[x], src[x]) = (v, f as u32);
                        }
                    }
                }
            }
        }
    });
    // en yakın üçgen komşudan komşuya taşınır (8 yönde süpürme)
    for round in 0..2 {
        for dir in 0..8 {
            let flip = [dir & 1 != 0, dir & 2 != 0, dir & 4 != 0];
            let ix = |a: usize, v: usize| if flip[a] { g.n[a] - 1 - v } else { v };
            let step = [1isize, g.n[0] as isize, (g.n[0] * g.n[1]) as isize];
            let mut changed = false;
            for k in 0..g.n[2] {
                for j in 0..g.n[1] {
                    for i in 0..g.n[0] {
                        let q = [ix(0, i), ix(1, j), ix(2, k)];
                        let x = g.at(q[0], q[1], q[2]);
                        for (a, v) in [i, j, k].into_iter().enumerate() {
                            if v == 0 {
                                continue;
                            }
                            let y = (x as isize + if flip[a] { step[a] } else { -step[a] }) as usize;
                            let s = src[y];
                            if s == u32::MAX || s == src[x] {
                                continue;
                            }
                            // yalnız banda girebilecek ve kısalabilecek olanlar
                            let near = d[y].sqrt() - g.h;
                            if near > 0.0 && near * near >= d[x] {
                                continue;
                            }
                            let v = dist2(g.pos(q[0], q[1], q[2]), m.tri(s as usize));
                            if v < d[x] {
                                (d[x], src[x]) = (v, s);
                                changed = true;
                            }
                        }
                    }
                }
            }
            if round > 0 && !changed {
                break;
            }
        }
    }
    (d.into_iter().map(f32::sqrt).collect(), src)
}

/// `f > 0` bölgesinin sınırı (yürüyen dörtyüzlüler: her zaman kapalı). Yüzler bölgenin içine bakar.
pub(super) fn isosurface(g: &Grid, f: &[f32]) -> Mesh {
    // küpün ortak köşegenli 6 dörtyüzlüsü; komşu küplerle yüz köşegenleri uyuşur
    const PERM: [[usize; 3]; 6] = [[0, 1, 2], [0, 2, 1], [1, 0, 2], [1, 2, 0], [2, 0, 1], [2, 1, 0]];
    let mut m = Mesh::default();
    let mut ids: HashMap<(u32, u32), u32> = HashMap::new();
    let step = [1usize, g.n[0], g.n[0] * g.n[1]];
    for k in 0..g.n[2] - 1 {
        for j in 0..g.n[1] - 1 {
            for i in 0..g.n[0] - 1 {
                let base = g.at(i, j, k);
                let first = f[base] > 0.0;
                if (1..8).all(|c| (f[base + (c & 1) * step[0] + (c >> 1 & 1) * step[1] + (c >> 2) * step[2]] > 0.0) == first) {
                    continue;
                }
                for p in PERM {
                    let mut q = [[i, j, k]; 4];
                    for s in 0..3 {
                        q[s + 1] = q[s];
                        q[s + 1][p[s]] += 1;
                    }
                    // dörtyüzlünün yönü permütasyonun işareti
                    let even = matches!(p, [0, 1, 2] | [1, 2, 0] | [2, 0, 1]);
                    let c = q.map(|v| g.at(v[0], v[1], v[2]));
                    let (mut pos, mut neg): (Vec<usize>, Vec<usize>) = (0..4).partition(|&x| f[c[x]] > 0.0);
                    if pos.is_empty() || neg.is_empty() {
                        continue;
                    }
                    let mut cut = |a: usize, b: usize| {
                        let (a, b) = (a.min(b), a.max(b));
                        *ids.entry((c[a] as u32, c[b] as u32)).or_insert_with(|| {
                            let (u, v) = (f[c[a]], f[c[b]]);
                            let t = u / (u - v);
                            let (pa, pb) = (g.pos(q[a][0], q[a][1], q[a][2]), g.pos(q[b][0], q[b][1], q[b][2]));
                            m.vertices.push([0, 1, 2].map(|x| pa[x] + (pb[x] - pa[x]) * t));
                            (m.vertices.len() - 1) as u32
                        })
                    };
                    // sıralamanın (pos, neg) işareti
                    let odd = |o: &[usize]| (0..4).flat_map(|a| (a + 1..4).map(move |b| (a, b))).filter(|&(a, b)| o[a] > o[b]).count() % 2 == 1;
                    let mut tris = Vec::with_capacity(2);
                    let mut flip = !even;
                    match (pos.len(), neg.len()) {
                        (1, _) | (_, 1) => {
                            // tek köşe: ondan diğerlerine giden kenarlar
                            let single_pos = pos.len() == 1;
                            let (a, r) = if single_pos { (pos[0], &neg) } else { (neg[0], &pos) };
                            flip ^= odd(&[a, r[0], r[1], r[2]]) ^ single_pos;
                            tris.push([cut(a, r[0]), cut(a, r[1]), cut(a, r[2])]);
                        }
                        _ => {
                            pos.sort_unstable();
                            neg.sort_unstable();
                            let (a, b, x, y) = (pos[0], pos[1], neg[0], neg[1]);
                            flip ^= odd(&[a, b, x, y]) ^ true;
                            let v = [cut(a, x), cut(a, y), cut(b, y), cut(b, x)];
                            tris.push([v[0], v[1], v[2]]);
                            tris.push([v[0], v[2], v[3]]);
                        }
                    }
                    for t in tris {
                        m.faces.push(if flip { [t[0], t[2], t[1]] } else { t });
                    }
                }
            }
        }
    }
    m
}

/// `wall` mm et kalınlığı bırakarak içini boşaltır. Dönen: boşluk sayısı.
pub fn hollow(m: &mut Mesh, wall: f32) -> Result<usize, String> {
    if !(wall.is_finite() && wall >= 0.2) {
        return Err("Duvar en az 0,2 mm olmalı".into());
    }
    let p = crate::cancel::Meter::new();
    let open = crate::stats::compute(m);
    if !open.watertight {
        // uzun açık kenarı kapatmak bütün işin çoğudur
        p.span(0.02, if open.open_edges > 1000 { 0.7 } else { 0.3 }, || super::repair::auto_repair(m));
    }
    if !crate::stats::compute(m).watertight {
        return Err("Model kapalı değil. Önce onarın.".into());
    }
    let bb = m.aabb();
    let size = bb.size();
    // duvar başına en az 3 nokta, yeterince ayrıntı, bellek sınırı
    let vol = size.iter().map(|&s| s as f64 + 2.0 * wall as f64).product::<f64>();
    let big = size.iter().fold(0.0f32, |a, &x| a.max(x));
    let h = (wall / 3.0).min(big / 80.0).max((vol / MAX_CELLS).cbrt() as f32);
    let n = size.map(|s| (s / h) as usize + 4);
    // ızgara köşeleri modelin düz yüzleriyle ve köşeleriyle çakışmasın
    let o = [0, 1, 2].map(|i| bb.min[i] - h * [1.371, 1.293, 1.417][i]);
    let g = Grid { n, o, h };
    let far = wall + 2.5 * h;
    let ins = inside(m, &g);
    p.at(0.35);
    let mut f = distance(m, &g, far);
    for (d, i) in f.iter_mut().zip(ins) {
        *d = if i { *d - wall } else { -wall };
        // tam eş yüzey üstündeki nokta sıfır alanlı üçgen üretir
        if d.abs() < h * 1e-3 {
            *d = -h * 1e-3;
        }
    }
    p.at(0.5);
    let mut c = isosurface(&g, &f);
    p.at(0.6);
    if c.faces.is_empty() {
        return Err("Duvar bu model için çok kalın: içeride boşluk kalmıyor".into());
    }
    let n = crate::stats::shell_count(&c);
    // düz yerlerdeki gereksiz üçgenler azalır
    let target = c.faces.len() / 4;
    let full = c.clone();
    p.span(0.65, 0.95, || decimate(&mut c, target));
    let s = crate::stats::compute(&c);
    if !s.watertight || s.flipped_edges > 0 {
        c = full;
    }
    append(m, &c);
    Ok(n)
}

/// Modeli uzaklık ızgarasından baştan örer: iç içe geçen, kendini kesen, delikli yüzeyler tek kapalı gövde olur.
/// `detail`: ızgara adımı (mm; bellek sınırında büyür), `offset`: yüzeyi bu kadar dışa (eksi: içe) taşır.
/// Keskin kenarlar en çok bir adım kadar yuvarlanır. Renk korunmaz.
pub fn solidify(m: &mut Mesh, detail: f32, offset: f32) -> Result<(), String> {
    if !(detail.is_finite() && detail > 0.0 && offset.is_finite() && offset.abs() <= 20.0) {
        return Err("Geçersiz ölçü".into());
    }
    let mut src = m.clone();
    let p = crate::cancel::Meter::new();
    p.span(0.0, 0.35, || super::repair::auto_repair(&mut src));
    super::repair::fill_holes(&mut src, 100_000);
    if src.faces.is_empty() {
        return Err("Model boş".into());
    }
    let bb = src.aabb();
    let pad = offset.max(0.0);
    let size = bb.size().map(|s| s + 2.0 * pad);
    let vol = size.iter().map(|&s| s as f64).product::<f64>();
    let h = detail.max((vol / MAX_CELLS).cbrt() as f32);
    let n = size.map(|s| (s / h) as usize + 6);
    if n.iter().map(|&x| x as f64).product::<f64>() > MAX_CELLS * 4.0 {
        return Err("Model bu işlem için çok ince uzun; ayrıntıyı büyütün".into());
    }
    let o = [0, 1, 2].map(|i| bb.min[i] - pad - h * [2.371, 2.293, 2.417][i]);
    let g = Grid { n, o, h };
    let far = offset.abs() + 2.5 * h;
    p.at(0.4);
    let ins = inside(&src, &g);
    p.at(0.48);
    let mut f = distance(&src, &g, far);
    for (d, i) in f.iter_mut().zip(ins) {
        *d = if i { *d } else { -*d } + offset;
        if d.abs() < h * 1e-3 {
            *d = -h * 1e-3;
        }
    }
    p.at(0.75);
    let mut c = isosurface(&g, &f);
    p.at(0.9);
    if c.faces.is_empty() {
        return Err("Bu ölçüyle geriye gövde kalmıyor".into());
    }
    // eş yüzey bölgenin içine bakar
    c.faces.iter_mut().for_each(|t| t.swap(1, 2));
    // ızgaradan ince yerlerde kalan kırıntılar
    super::repair::remove_small_shells(&mut c, 0.2);
    *m = c;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::io::tests::cube;
    use crate::stats::compute;

    fn block() -> Mesh {
        let mut m = cube();
        crate::ops::transform::scale(&mut m, [40., 30., 20.]).unwrap();
        m
    }

    #[test]
    fn solidify_overlap_hole_and_offset() {
        // iç içe iki kutu, birinde delik
        let mut m = block();
        let mut b = block();
        b.translate([15.0, 0.0, 10.0]);
        b.faces.pop();
        append(&mut m, &b);
        assert!(!compute(&m).watertight);
        let src = m.clone();
        solidify(&mut m, 0.5, 0.0).unwrap();
        let s = compute(&m);
        let want = 24000.0 * 2.0 - 25.0 * 30.0 * 10.0;
        assert!(s.watertight && s.flipped_edges == 0 && s.shells == 1, "{s:?}");
        assert!((s.volume as f64 - want).abs() < want * 0.01, "{} {want}", s.volume);
        let mut big = src.clone();
        solidify(&mut big, 0.5, 1.0).unwrap();
        assert!((big.aabb().size()[1] - 32.0).abs() < 0.05, "{:?}", big.aabb().size());
        assert!(solidify(&mut src.clone(), 0.5, -15.0).is_err());
    }

    #[test]
    fn hollow_box() {
        let mut m = block();
        let v = compute(&m).volume as f64;
        assert_eq!(hollow(&mut m, 2.0).unwrap(), 1);
        let s = compute(&m);
        assert!(s.watertight && s.flipped_edges == 0, "{s:?}");
        let cavity = v - s.volume as f64;
        let want = 36.0 * 26.0 * 16.0;
        assert!((cavity - want).abs() < want * 0.01, "{cavity} {want}");
        // duvar hiçbir yerde ölçüden belirgin ince olmamalı
        let bb = m.aabb();
        for v in &m.vertices[8..] {
            for i in 0..3 {
                assert!(v[i] - bb.min[i] > 1.9 && bb.max[i] - v[i] > 1.9, "{v:?}");
            }
        }
        // onarım boşluğu doldurmamalı, küçük parça temizliği silmemeli
        let before = compute(&m).volume;
        super::super::repair::auto_repair(&mut m);
        assert!((compute(&m).volume - before).abs() < 1.0);
        super::super::repair::remove_small_shells(&mut m, 100.0);
        assert!((compute(&m).volume - before).abs() < 1.0);
        // boşaltma deliği: yalnız ilk duvardan geçer
        let c = m.aabb().center();
        super::super::imprint::drill(&mut m, [c[0], c[1], bb.min[2]], [0., 0., -1.], 4.0, -1.0, 0).unwrap();
        let s = compute(&m);
        assert!(s.watertight && s.flipped_edges == 0 && s.shells == 1, "{s:?}");
        assert!(hollow(&mut block(), 11.0).is_err());
    }

    #[test]
    fn hollow_torus() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../samples/torus_renkli.ply");
        let Ok(mut m) = crate::io::load(std::path::Path::new(path)) else { return };
        let v = compute(&m).volume as f64;
        hollow(&mut m, 2.0).unwrap();
        let s = compute(&m);
        assert!(s.watertight && s.flipped_edges == 0, "{s:?}");
        // boru yarıçapı 10 → 8
        let r = 1.0 - s.volume as f64 / v;
        assert!((r - 0.64).abs() < 0.01, "{r}");
        assert_eq!(m.colors.unwrap().len(), m.vertices.len());
    }
}
