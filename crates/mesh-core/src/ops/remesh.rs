//! Yeniden örme: üçgenleri hedef kenar boyuna yakın, eşit ve düzgün hale getirir (böl, birleştir, çevir, gevşet, izdüşür).
//! Keskin kenarlar korunur, köşeler özgün yüzeye geri oturtulur. Yalnız seçili yüzlerde de çalışır.

use crate::mesh::{cross, dot, len, normalize, sub, Mesh, Rgba};
use crate::topo::{neighbors, Surface, VertFaces, NONE};
use crate::stats::edge_key;
use rayon::prelude::*;
use std::collections::HashSet;

/// En çok üçgen
const MAX_FACES: f64 = 12.0e6;
/// Yüz, özgün yüzeyin yönünden bu kosinüsten çok ayrılmaz (~32°)
const SMOOTH: f32 = 0.85;

struct Work {
    v: Vec<[f32; 3]>,
    f: Vec<[u32; 3]>,
    /// yüz işlenebilir mi, rengi
    on: Vec<bool>,
    col: Option<Vec<Rgba>>,
    /// köşe: 0 serbest, 1 keskin kenarda, 2 sabit (köşe, sınır, seçim dışı)
    pin: Vec<u8>,
    /// köşede özgün yüzeyin yönü: yüzler buna göre katlanmasın. Özgün modelde keskin kenardaysa sıfır
    dir: Vec<[f32; 3]>,
    /// kenar komşuları (`refresh` ile yenilenir)
    nb: Vec<[u32; 3]>,
}

fn normal(t: [[f32; 3]; 3]) -> [f32; 3] {
    cross(sub(t[1], t[0]), sub(t[2], t[0]))
}

/// İki köşenin ortasındaki yön; ikisi de keskinse orası da keskindir
fn between(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    let s = [0, 1, 2].map(|i| a[i] + b[i]);
    if len(s) > 1e-6 { normalize(s) } else { [0.0; 3] }
}

impl Work {
    fn tri(&self, f: usize) -> [[f32; 3]; 3] {
        self.f[f].map(|i| self.v[i as usize])
    }

    fn sharp(&self, f: usize, k: usize, limit: f32) -> bool {
        let g = self.nb[f][k];
        if g == NONE || !self.on[f] || !self.on[g as usize] {
            return true;
        }
        // yüzeyin düz yerinde sonradan oluşan kırışık keskin kenar sayılıp sabitlenmesin
        let flat = [self.f[f][k], self.f[f][(k + 1) % 3]].iter().any(|&v| self.dir[v as usize] != [0.0; 3]);
        let same = self.col.as_ref().is_none_or(|c| c[f] == c[g as usize]);
        // sıfır alanlı yüz kenarı keskin saymaz
        let (a, b) = (normal(self.tri(f)), normal(self.tri(g as usize)));
        let l = len(a) * len(b);
        !same || (!flat && l > 1e-12 && dot(a, b) < limit * l)
    }

    /// Komşuluk ve sabit köşeler
    fn refresh(&mut self, limit: f32) {
        self.nb = neighbors(&self.f);
        let marks: Vec<[bool; 3]> = (0..self.f.len()).into_par_iter().map(|f| [0, 1, 2].map(|k| self.sharp(f, k, limit))).collect();
        // köşe başına keskin kenar sayısı (iç kenar iki yüzden de sayılır)
        let mut cnt = vec![0u8; self.v.len()];
        let mut hard = vec![false; self.v.len()];
        for (f, m) in marks.iter().enumerate() {
            for k in 0..3 {
                if m[k] {
                    let (a, b) = (self.f[f][k] as usize, self.f[f][(k + 1) % 3] as usize);
                    let g = self.nb[f][k];
                    if g == NONE || !self.on[f] || !self.on[g as usize] {
                        (hard[a], hard[b]) = (true, true);
                    } else {
                        cnt[a] = cnt[a].saturating_add(1);
                        cnt[b] = cnt[b].saturating_add(1);
                    }
                }
            }
        }
        self.pin = cnt.into_iter().zip(hard).map(|(c, h)| if h { 2 } else { match c { 0 => 0, 4 => 1, _ => 2 } }).collect();
        // keskin kenar kırılıyorsa o köşe de sabittir
        let mut dirs: std::collections::HashMap<u32, [f32; 3]> = Default::default();
        for (f, m) in marks.iter().enumerate() {
            for k in 0..3 {
                let (a, b) = (self.f[f][k], self.f[f][(k + 1) % 3]);
                if !m[k] || self.nb[f][k] < f as u32 {
                    continue;
                }
                for (x, y) in [(a, b), (b, a)] {
                    if self.pin[x as usize] == 1 {
                        let d = normalize(sub(self.v[y as usize], self.v[x as usize]));
                        if let Some(e) = dirs.insert(x, d) {
                            if dot(e, d) > -0.94 {
                                self.pin[x as usize] = 2;
                            }
                        }
                    }
                }
            }
        }
    }

    /// `n` yönünün, yüzün keskin kenarda olmayan köşelerindeki özgün yöne en kötü uyumu (kosinüs)
    fn fit(&self, f: [u32; 3], n: [f32; 3]) -> f32 {
        let l = len(n).max(1e-20);
        f.iter().map(|&v| v as usize).filter(|&v| self.dir[v] != [0.0; 3]).map(|v| dot(n, self.dir[v]) / l).fold(1.0, f32::min)
    }

    fn l2(&self, a: u32, b: u32) -> f32 {
        let d = sub(self.v[a as usize], self.v[b as usize]);
        dot(d, d)
    }

    /// Uzun kenarları ortadan böler (bağımsız kenarlar, en uzun önce)
    fn split(&mut self, max: f32) -> usize {
        let m2 = max * max;
        // her yüzün en uzun kenarı bölünür: şekil bozulmaz, tur başına yüz en çok bir kez değişir
        let longest = |s: &Self, f: usize| (0..3).max_by(|&a, &b| {
            let e = |k: usize| (s.l2(s.f[f][k], s.f[f][(k + 1) % 3]), s.f[f][k].min(s.f[f][(k + 1) % 3]), s.f[f][k].max(s.f[f][(k + 1) % 3]));
            e(a).partial_cmp(&e(b)).unwrap()
        }).unwrap();
        let far: Vec<u8> = (0..self.f.len()).into_par_iter().map(|f| {
            let k = longest(self, f);
            if self.l2(self.f[f][k], self.f[f][(k + 1) % 3]) > m2 { k as u8 } else { 3 }
        }).collect();
        let mut n = 0;
        for f in 0..far.len() {
            let k = far[f] as usize;
            if k == 3 || !self.on[f] {
                continue;
            }
            let g = self.nb[f][k];
            // seçim sınırı bölünmez: dışarıdaki komşu değişmesin
            if g == NONE || !self.on[g as usize] {
                continue;
            }
            let g = g as usize;
            // bu turda eklenen parça sonraki tura kalır
            if g >= far.len() {
                continue;
            }
            let kk = (0..3).find(|&j| self.nb[g][j] == f as u32 && self.f[g][j] == self.f[f][(k + 1) % 3]);
            let Some(kk) = kk else { continue };
            // komşunun da en uzun kenarı olmalı; değilse komşu önce kendi kenarını böler
            if far[g] as usize != kk || g < f {
                continue;
            }
            let [a, b, c] = [0, 1, 2].map(|x| self.f[f][(k + x) % 3]);
            let d = self.f[g][(kk + 2) % 3];
            let (p, q) = (self.v[a as usize], self.v[b as usize]);
            let x = self.v.len() as u32;
            self.v.push([0, 1, 2].map(|i| (p[i] + q[i]) * 0.5));
            self.dir.push(between(self.dir[a as usize], self.dir[b as usize]));
            // komşuluk yerinde güncellenir: her turda bütün ağı yeniden taramak en yavaş adımdı
            let (h, i) = (self.f.len() as u32, self.f.len() as u32 + 1);
            let (bc, ca) = (self.nb[f][(k + 1) % 3], self.nb[f][(k + 2) % 3]);
            let (ad, db) = (self.nb[g][(kk + 1) % 3], self.nb[g][(kk + 2) % 3]);
            self.f[f] = [a, x, c];
            self.f[g] = [b, x, d];
            self.f.extend([[x, b, c], [x, a, d]]);
            self.nb[f] = [i, h, ca];
            self.nb[g] = [h, i, db];
            self.nb.extend([[g as u32, bc, f as u32], [f as u32, ad, g as u32]]);
            for (q, from, to, new) in [(bc, c, b, h), (ad, d, a, i)] {
                if q != NONE {
                    let q = q as usize;
                    if let Some(j) = (0..3).find(|&j| self.f[q][j] == from && self.f[q][(j + 1) % 3] == to) {
                        self.nb[q][j] = new;
                    }
                }
            }
            self.on.extend([true, true]);
            if let Some(cl) = self.col.as_mut() {
                cl.extend([cl[f], cl[g]]);
            }
            n += 1;
        }
        n
    }

    /// Kısa kenarları tek köşede toplar (kısadan uzuna, komşuluk işlem sırasında güncellenir)
    fn collapse(&mut self, min: f32, max: f32, limit: f32) -> usize {
        let vf = VertFaces::new(self.v.len(), &self.f);
        let mut around: Vec<Vec<u32>> = (0..self.v.len() as u32).into_par_iter().map(|v| vf.of(v).to_vec()).collect();
        let mut sharp: HashSet<(u32, u32)> = (0..self.f.len())
            .into_par_iter()
            .flat_map_iter(|f| (0..3).map(move |k| (f, k)))
            .filter(|&(f, k)| self.pin[self.f[f][k] as usize] == 1 || self.pin[self.f[f][(k + 1) % 3] as usize] == 1)
            .filter(|&(f, k)| self.sharp(f, k, limit))
            .map(|(f, k)| edge_key(self.f[f][k], self.f[f][(k + 1) % 3]))
            .collect();
        let mut edges: Vec<(f32, u32, u32)> = (0..self.f.len())
            .into_par_iter()
            .filter(|&f| self.on[f])
            .flat_map_iter(|f| (0..3).map(move |k| (f, k)))
            .filter_map(|(f, k)| {
                let (a, b) = (self.f[f][k], self.f[f][(k + 1) % 3]);
                let g = self.nb[f][k];
                (g != NONE && g > f as u32 && self.on[g as usize] && self.l2(a, b) < min * min).then(|| (self.l2(a, b), a, b))
            })
            .collect();
        edges.par_sort_unstable_by(|x, y| x.partial_cmp(y).unwrap());
        let mut dead = vec![false; self.f.len()];
        let mut n = 0;
        let (mut ra, mut rb): (Vec<u32>, Vec<u32>) = Default::default();
        for (_, a, b) in edges {
            // kalan: daha sabit olan köşe
            let (keep, gone) = if self.pin[a as usize] >= self.pin[b as usize] { (a, b) } else { (b, a) };
            if around[a as usize].is_empty() || around[b as usize].is_empty() || self.pin[gone as usize] == 2 || self.l2(a, b) >= min * min {
                continue;
            }
            let ring = |v: u32, out: &mut Vec<u32>| {
                out.clear();
                out.extend(around[v as usize].iter().flat_map(|&f| self.f[f as usize]).filter(|&x| x != v));
                out.sort_unstable();
                out.dedup();
            };
            ring(a, &mut ra);
            ring(b, &mut rb);
            // ortak komşu tam iki değilse (ya da kenar artık yoksa) ağ düğümlenir
            if ra.binary_search(&b).is_err() || ra.iter().filter(|v| rb.binary_search(v).is_ok()).count() != 2 || ra.len() + rb.len() < 8 {
                continue;
            }
            // keskin kenardaki köşe yalnız kenar boyunca gider
            if self.pin[gone as usize] == 1 && !sharp.contains(&edge_key(a, b)) {
                continue;
            }
            let p = if self.pin[keep as usize] == 0 {
                let (p, q) = (self.v[a as usize], self.v[b as usize]);
                [0, 1, 2].map(|i| (p[i] + q[i]) * 0.5)
            } else {
                self.v[keep as usize]
            };
            let fits = ra.iter().chain(&rb).all(|&v| {
                let d = sub(self.v[v as usize], p);
                v == a || v == b || dot(d, d) < max * max
            });
            let ok = fits
                && [a, b].iter().all(|&v| {
                    around[v as usize].iter().all(|&f| {
                        let t = self.f[f as usize];
                        if t.contains(&a) && t.contains(&b) {
                            return true;
                        }
                        let old = normal(self.tri(f as usize));
                        let new = normal(t.map(|i| if i == v { p } else { self.v[i as usize] }));
                        dot(old, new) > 0.7 * len(old) * len(new) && len(new) > 1e-12 && {
                            // küçük dönüşler üst üste binip yüzeyi katlamasın
                            let x = self.fit(t, new);
                            x > SMOOTH || x >= self.fit(t, old)
                        }
                    })
                });
            if !ok {
                continue;
            }
            if self.pin[gone as usize] == 1 {
                rb.extend(&ra);
                for &x in &rb {
                    if x != keep && sharp.remove(&edge_key(gone, x)) {
                        sharp.insert(edge_key(keep, x));
                    }
                }
            }
            self.v[keep as usize] = p;
            if self.pin[keep as usize] == 0 {
                self.dir[keep as usize] = between(self.dir[a as usize], self.dir[b as usize]);
            }
            for f in std::mem::take(&mut around[gone as usize]) {
                let t = self.f[f as usize];
                if t.contains(&keep) {
                    dead[f as usize] = true;
                    for x in t {
                        around[x as usize].retain(|&g| g != f);
                    }
                } else {
                    self.f[f as usize] = t.map(|x| if x == gone { keep } else { x });
                    around[keep as usize].push(f);
                }
            }
            n += 1;
        }
        if n > 0 {
            let alive = |i: &mut usize| {
                *i += 1;
                !dead[*i - 1]
            };
            let (mut i, mut j, mut k) = (0, 0, 0);
            self.f.retain(|_| alive(&mut i));
            self.on.retain(|_| alive(&mut j));
            if let Some(c) = self.col.as_mut() {
                c.retain(|_| alive(&mut k));
            }
        }
        n
    }

    /// Köşe başına komşu sayısını 6'ya yaklaştıran kenar çevirmeleri
    fn flip(&mut self, limit: f32) -> usize {
        let mut val = vec![0i32; self.v.len()];
        self.f.iter().flatten().for_each(|&v| val[v as usize] += 1);
        let vf = VertFaces::new(self.v.len(), &self.f);
        let mut busy = vec![false; self.f.len()];
        let mut touched = vec![false; self.v.len()];
        let mut n = 0;
        for f in 0..self.f.len() {
            for k in 0..3 {
                let g = self.nb[f][k];
                if g == NONE || (g as usize) < f || busy[f] || busy[g as usize] || !self.on[f] || self.sharp(f, k, limit) {
                    continue;
                }
                let g = g as usize;
                let [a, b, c] = [0, 1, 2].map(|x| self.f[f][(k + x) % 3]);
                let Some(&d) = self.f[g].iter().find(|&&x| x != a && x != b) else { continue };
                if [a, b, c, d].iter().any(|&v| touched[v as usize]) || c == d {
                    continue;
                }
                let e = |v: u32, x: i32| (val[v as usize] + x - if self.pin[v as usize] > 0 { 5 } else { 6 }).pow(2);
                if e(a, -1) + e(b, -1) + e(c, 1) + e(d, 1) >= e(a, 0) + e(b, 0) + e(c, 0) + e(d, 0) || val[a as usize] < 4 || val[b as usize] < 4 {
                    continue;
                }
                let p = |i: u32| self.v[i as usize];
                let (o1, o2) = (normal([p(a), p(b), p(c)]), normal([p(b), p(a), p(d)]));
                let (n1, n2) = (normal([p(a), p(d), p(c)]), normal([p(d), p(b), p(c)]));
                let m = normalize([0, 1, 2].map(|i| o1[i] + o2[i]));
                // yön korunmalı, ince üçgen çıkmamalı
                let min = 0.15 * len(o1).min(len(o2));
                if dot(n1, m) < 0.8 * len(n1) || dot(n2, m) < 0.8 * len(n2) || len(n1).min(len(n2)) < min {
                    continue;
                }
                let after = self.fit([a, d, c], n1).min(self.fit([d, b, c], n2));
                if after < SMOOTH && after < self.fit([a, b, c], o1).min(self.fit([b, a, d], o2)) {
                    continue;
                }
                if vf.of(c).iter().any(|&x| self.f[x as usize].contains(&d)) {
                    continue;
                }
                self.f[f] = [a, d, c];
                self.f[g] = [d, b, c];
                (busy[f], busy[g]) = (true, true);
                for v in [a, b, c, d] {
                    touched[v as usize] = true;
                }
                val[a as usize] -= 1;
                val[b as usize] -= 1;
                val[c as usize] += 1;
                val[d as usize] += 1;
                n += 1;
            }
        }
        n
    }

    /// Serbest köşeler komşularının ortasına kayar, sonra özgün yüzeye oturur
    fn relax(&mut self, on: &Surface) {
        let vf = VertFaces::new(self.v.len(), &self.f);
        let (mut moved, dirs): (Vec<[f32; 3]>, Vec<[f32; 3]>) = (0..self.v.len() as u32)
            .into_par_iter()
            .map(|v| {
                let (p, own) = (self.v[v as usize], self.dir[v as usize]);
                if self.pin[v as usize] != 0 || vf.of(v).is_empty() {
                    return (p, own);
                }
                let (mut c, mut w, mut n) = ([0.0f32; 3], 0.0f32, [0.0f32; 3]);
                for &f in vf.of(v) {
                    let t = self.tri(f as usize);
                    let k = normal(t);
                    let a = len(k);
                    w += a;
                    for i in 0..3 {
                        c[i] += a * (t[0][i] + t[1][i] + t[2][i]) / 3.0;
                        n[i] += k[i];
                    }
                }
                if w <= 0.0 {
                    return (p, own);
                }
                let (n, d) = (normalize(n), sub(c.map(|x| x / w), p));
                let along = dot(d, n);
                let (q, dir) = on.closest_normal([0, 1, 2].map(|i| p[i] + 0.8 * (d[i] - n[i] * along)));
                // komşu yüzlerden birini ters çevirecekse yerinde kalır
                let bad = vf.of(v).iter().any(|&f| {
                    let new = normal(self.f[f as usize].map(|i| if i == v { q } else { self.v[i as usize] }));
                    dot(new, n) < 0.0
                });
                // ince cidarda karşı yüzeye atlamasın
                if bad || dot(dir, own) < 0.0 { (p, own) } else { (q, dir) }
            })
            .unzip();
        // komşular birlikte kayınca yüz katlanabilir: o yüzlerin köşeleri eski yerine döner
        for _ in 0..4 {
            let back: Vec<u32> = (0..self.f.len())
                .into_par_iter()
                .filter(|&f| self.on[f])
                .flat_map_iter(|f| {
                    let t = self.f[f];
                    let new = normal(t.map(|i| moved[i as usize]));
                    let x = self.fit(t, new);
                    let bad = x < SMOOTH && x < self.fit(t, normal(self.tri(f)));
                    t.into_iter().filter(move |_| bad)
                })
                .filter(|&v| moved[v as usize] != self.v[v as usize])
                .collect();
            if back.is_empty() {
                break;
            }
            for v in back {
                moved[v as usize] = self.v[v as usize];
            }
        }
        for v in 0..moved.len() {
            if moved[v] != self.v[v] && dirs[v] != [0.0; 3] {
                self.dir[v] = dirs[v];
            }
        }
        self.v = moved;
    }
}

/// Ortalama kenar boyu
pub fn mean_edge(m: &Mesh) -> f32 {
    let s: f64 = m.faces.par_iter().map(|f| (0..3).map(|k| len(sub(m.vertices[f[k] as usize], m.vertices[f[(k + 1) % 3] as usize])) as f64).sum::<f64>()).sum();
    (s / (m.faces.len() * 3).max(1) as f64) as f32
}

/// `edge`: hedef kenar (mm). `sel`: yalnız bu yüzler (sınırı yerinde kalır); boşsa hepsi. Köşe renkleri yüz rengine çevrilir.
pub fn remesh(m: &mut Mesh, edge: f32, sel: &[u32]) -> Result<(), String> {
    remesh_tracked(m, edge, sel, 6).map(|_| ())
}

/// `remesh` gibi, `rounds` tur; sonuçta hangi yüzlerin seçili alandan geldiğini de verir
pub(crate) fn remesh_tracked(m: &mut Mesh, edge: f32, sel: &[u32], rounds: usize) -> Result<Vec<bool>, String> {
    if !(edge.is_finite() && edge > 0.0) {
        return Err("Kenar boyu 0'dan büyük olmalı".into());
    }
    if sel.iter().any(|&f| f as usize >= m.faces.len()) {
        return Err("Geçersiz yüz".into());
    }
    let mut on = vec![sel.is_empty(); m.faces.len()];
    sel.iter().for_each(|&f| on[f as usize] = true);
    let area: f64 = (0..m.faces.len()).into_par_iter().filter(|&f| on[f]).map(|f| len(normal(m.tri(f))) as f64 * 0.5).sum();
    // eşkenar üçgen alanı 0,433·L²
    if area / (0.433 * edge as f64 * edge as f64) > MAX_FACES {
        return Err("Bu kenar boyu çok fazla üçgen üretir; büyütün".into());
    }
    let surface = Surface::new(m);
    let col = m.has_colors().then(|| m.to_face_colors().clone());
    let mut dir = vec![[0.0f32; 3]; m.vertices.len()];
    for f in (0..m.faces.len()).filter(|&f| on[f]) {
        let n = normal(m.tri(f));
        for v in m.faces[f] {
            (0..3).for_each(|i| dir[v as usize][i] += n[i]);
        }
    }
    dir.par_iter_mut().for_each(|d| *d = normalize(*d));
    let mut w = Work { v: std::mem::take(&mut m.vertices), f: std::mem::take(&mut m.faces), on, col, pin: Vec::new(), dir: vec![[0.0; 3]; dir.len()], nb: Vec::new() };
    let limit = 0.75; // ~41°
    w.nb = neighbors(&w.f);
    for f in 0..w.f.len() {
        for k in 0..3 {
            let g = w.nb[f][k];
            if w.on[f] && g != NONE && w.on[g as usize] && w.sharp(f, k, limit) {
                dir[w.f[f][k] as usize] = [0.0; 3];
                dir[w.f[f][(k + 1) % 3] as usize] = [0.0; 3];
            }
        }
    }
    w.dir = dir;
    let (max, min) = (edge * 4.0 / 3.0, edge * 0.8);
    let meter = crate::cancel::Meter::new();
    for r in 0..rounds {
        // ilk turda bölünecek kenar çoktur
        meter.at((r as f32 / rounds as f32).sqrt());
        w.refresh(limit);
        for _ in 0..40 {
            crate::cancel::check();
            if w.split(max) == 0 {
                break;
            }
        }
        for _ in 0..3 {
            crate::cancel::check();
            w.refresh(limit);
            if w.collapse(min, max, limit) * 100 < w.f.len() {
                break;
            }
        }
        for _ in 0..2 {
            crate::cancel::check();
            w.refresh(limit);
            w.flip(limit);
        }
        w.refresh(limit);
        w.relax(&surface);
    }
    m.vertices = w.v;
    m.faces = w.f;
    m.face_colors = w.col;
    m.compact();
    Ok(w.on)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::{shapes, smooth, transform};
    use crate::stats::compute;

    fn quality(m: &Mesh) -> (f32, f32) {
        // eşkenara yakınlık ortalaması ve ortalama kenar
        let q: f32 = (0..m.faces.len()).map(|f| {
            let t = m.tri(f);
            let s: f32 = (0..3).map(|k| { let d = sub(t[(k + 1) % 3], t[k]); dot(d, d) }).sum();
            len(normal(t)) * 0.5 * 4.0 * 3f32.sqrt() / s
        }).sum::<f32>() / m.faces.len() as f32;
        (q, mean_edge(m))
    }

    #[test]
    fn box_and_cylinder_keep_shape() {
        for (mut m, edge) in [(shapes::make(shapes::Shape::Box, [20., 30., 10.], 4).unwrap(), 1.5), (shapes::cylinder(10.0, 10.0, 20.0, 96), 1.2)] {
            let a = compute(&m);
            remesh(&mut m, edge, &[]).unwrap();
            let b = compute(&m);
            assert!(b.watertight && b.flipped_edges == 0 && b.shells == 1, "{b:?}");
            assert!((a.volume - b.volume).abs() < a.volume * 2e-3, "{} {}", a.volume, b.volume);
            let (q, e) = quality(&m);
            assert!(q > 0.85 && (e - edge).abs() < edge * 0.25, "kalite {q} kenar {e}");
            for k in 0..3 {
                assert!((a.aabb.size()[k] - b.aabb.size()[k]).abs() < 0.01);
            }
        }
    }

    #[test]
    fn coarser_and_selection_only() {
        let mut m = crate::io::tests::cube();
        transform::scale(&mut m, [20., 20., 20.]).unwrap();
        (0..5).for_each(|_| smooth::subdivide(&mut m, 9_000_000).unwrap());
        let n = m.faces.len();
        let mut c = m.clone();
        remesh(&mut c, 3.0, &[]).unwrap();
        let s = compute(&c);
        assert!(s.watertight && s.flipped_edges == 0 && c.faces.len() < n / 8 && (s.volume - 8000.0).abs() < 1.0, "{} {s:?}", c.faces.len());
        // yalnız üst yüz sıklaşır, gerisi aynı kalır
        let top = m.aabb().max[2] - 1e-3;
        let sel: Vec<u32> = (0..n as u32).filter(|&f| m.tri(f as usize).iter().all(|v| v[2] > top)).collect();
        crate::ops::color::fill(&mut m, [9, 9, 9, 255]);
        remesh(&mut m, 0.3, &sel).unwrap();
        let s = compute(&m);
        assert!(s.watertight && s.flipped_edges == 0 && (s.volume - 8000.0).abs() < 0.5);
        let rest = (0..m.faces.len()).filter(|&f| !m.tri(f).iter().all(|v| v[2] > top)).count();
        assert_eq!(rest, n - sel.len());
        assert!(m.faces.len() > n + sel.len() && m.face_colors.as_ref().unwrap().len() == m.faces.len());
        assert!(remesh(&mut m, 0.0001, &[]).is_err());
    }

    /// Süre: cargo test --release -p mesh-core big_remesh -- --ignored --nocapture
    #[test]
    #[ignore]
    fn big_remesh() {
        let mut m = shapes::make(shapes::Shape::Torus, [80., 25., 0.], 512).unwrap();
        smooth::subdivide(&mut m, 9_000_000).unwrap();
        let (n, t) = (m.faces.len(), std::time::Instant::now());
        remesh(&mut m, 0.25, &[]).unwrap();
        println!("{n} → {} üçgen, {:?}, kalite {:?}", m.faces.len(), t.elapsed(), quality(&m));
        assert!(compute(&m).watertight);
    }
}
