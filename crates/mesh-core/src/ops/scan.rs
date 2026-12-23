//! Nokta bulutundan katı gövde. Noktaların yüzey yönü komşularından bulunur ve tutarlı hale getirilir; sonra
//! içerisi +½, dışarısı −½ olan alan ızgarada kabadan inceye çözülür (perdelenmiş Poisson) ve sıfır yüzeyi örülür.
//! Sonuç her zaman kapalıdır: taranmamış yerler çevresine uygun biçimde kapanır.

use super::hollow::{isosurface, Grid};
use crate::cancel::check;
use crate::mesh::{dot, len, normalize, sub, Mesh, Rgba, DEFAULT_COLOR};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};

/// En çok ızgara noktası (bellek ve süre)
const MAX_NODES: f64 = 1.6e7;
/// Yön ve yoğunluk için komşu sayısı
const K: usize = 12;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Kind {
    /// her yanı taranmış
    Closed,
    /// altı taranmamış: taban düz kapanır
    Flat,
    /// yalnız üstten taranmış (kabartma, arazi): düz tabana kadar doldurulur
    Relief,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Options {
    pub kind: Kind,
    /// ızgara adımı (mm); 0: nokta sıklığına göre
    #[serde(default)]
    pub detail: f32,
    /// tarama gürültüsünü yumuşatma, 0–5
    #[serde(default)]
    pub smooth: u32,
    /// yalnız kalmış noktaları ve küçük kümeleri at
    #[serde(default)]
    pub clean: bool,
    /// kabartmanın altında bırakılan kalınlık (mm)
    #[serde(default)]
    pub base: f32,
}

#[derive(Clone, Copy)]
struct Item {
    p: [f32; 3],
    /// dışa bakan yön; sıfır: bilinmiyor
    n: [f32; 3],
    c: Rgba,
}

/// Dengeli k-boyutlu ağaç: öğeler ağaç sırasında durur (aralığın ortası düğümdür)
struct Tree {
    it: Vec<Item>,
    axis: Vec<u8>,
}

impl Tree {
    fn new(mut it: Vec<Item>) -> Self {
        fn build(it: &mut [Item], ax: &mut [u8]) {
            if it.len() < 2 {
                return;
            }
            let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
            for x in it.iter() {
                for k in 0..3 {
                    lo[k] = lo[k].min(x.p[k]);
                    hi[k] = hi[k].max(x.p[k]);
                }
            }
            let a = (0..3).fold(0, |b, k| if hi[k] - lo[k] > hi[b] - lo[b] { k } else { b });
            let m = it.len() / 2;
            it.select_nth_unstable_by(m, |x, y| x.p[a].total_cmp(&y.p[a]));
            ax[m] = a as u8;
            let ((l, r), (al, ar)) = (it.split_at_mut(m), ax.split_at_mut(m));
            if l.len() > 20_000 {
                rayon::join(|| build(l, al), || build(&mut r[1..], &mut ar[1..]));
            } else {
                build(l, al);
                build(&mut r[1..], &mut ar[1..]);
            }
        }
        let mut axis = vec![0; it.len()];
        build(&mut it, &mut axis);
        Self { it, axis }
    }

    /// En yakın `k` öğe (uzaklık², sıra), yakından uzağa; noktanın kendisi de sayılır
    fn near(&self, p: [f32; 3], k: usize, out: &mut Vec<(f32, u32)>) {
        out.clear();
        self.visit(p, k, 0, self.it.len(), out);
    }

    fn visit(&self, p: [f32; 3], k: usize, lo: usize, hi: usize, out: &mut Vec<(f32, u32)>) {
        if lo >= hi {
            return;
        }
        let m = lo + (hi - lo) / 2;
        let q = self.it[m].p;
        let d = sub(p, q);
        let d2 = dot(d, d);
        if out.len() < k || d2 < out[k - 1].0 {
            let at = out.partition_point(|x| x.0 <= d2);
            if out.len() == k {
                out.pop();
            }
            out.insert(at, (d2, m as u32));
        }
        let s = d[self.axis[m] as usize];
        let (first, second) = if s < 0.0 { ((lo, m), (m + 1, hi)) } else { ((m + 1, hi), (lo, m)) };
        self.visit(p, k, first.0, first.1, out);
        if out.len() < k || s * s < out[out.len() - 1].0 {
            self.visit(p, k, second.0, second.1, out);
        }
    }

    /// Her öğenin `K` komşusu ve en uzağının uzaklığı
    fn table(&self) -> (Vec<[u32; K]>, Vec<f32>) {
        self.it
            .par_iter()
            .enumerate()
            .map_init(Vec::new, |buf, (i, x)| {
                self.near(x.p, K + 1, buf);
                let mut nb = [i as u32; K];
                let mut far = 0.0f32;
                for (s, o) in nb.iter_mut().zip(buf.iter().filter(|o| o.1 != i as u32)) {
                    *s = o.1;
                    far = o.0;
                }
                (nb, far.sqrt())
            })
            .unzip()
    }
}

fn bounds(it: &[Item]) -> ([f32; 3], [f32; 3]) {
    it.par_iter()
        .fold(
            || ([f32::MAX; 3], [f32::MIN; 3]),
            |(mut lo, mut hi), x| {
                for k in 0..3 {
                    lo[k] = lo[k].min(x.p[k]);
                    hi[k] = hi[k].max(x.p[k]);
                }
                (lo, hi)
            },
        )
        .reduce(|| ([f32::MAX; 3], [f32::MIN; 3]), |a, b| ([0, 1, 2].map(|k| a.0[k].min(b.0[k])), [0, 1, 2].map(|k| a.1[k].max(b.1[k]))))
}

/// Aynı küçük küpe düşen noktalar tek nokta olur: yoğunluk eşitlenir, gürültü azalır
fn thin(it: Vec<Item>, cell: f32) -> Vec<Item> {
    let (lo, _) = bounds(&it);
    let mut key: Vec<(u64, u32)> = it
        .par_iter()
        .enumerate()
        .map(|(i, x)| {
            let q = [0, 1, 2].map(|k| (((x.p[k] - lo[k]) / cell) as u64).min((1 << 21) - 1));
            (q[0] | q[1] << 21 | q[2] << 42, i as u32)
        })
        .collect();
    key.par_sort_unstable();
    key.chunk_by(|a, b| a.0 == b.0)
        .map(|g| {
            let (mut p, mut n, mut c) = ([0f64; 3], [0f32; 3], [0u32; 4]);
            for &(_, i) in g {
                let x = &it[i as usize];
                for k in 0..3 {
                    p[k] += x.p[k] as f64;
                    n[k] += x.n[k];
                }
                (0..4).for_each(|k| c[k] += x.c[k] as u32);
            }
            let s = g.len();
            Item { p: p.map(|v| (v / s as f64) as f32), n: unit(n), c: c.map(|v| (v / s as u32) as u8) }
        })
        .collect()
}

/// Birim vektör; sıfırsa sıfır kalır
fn unit(n: [f32; 3]) -> [f32; 3] {
    let l = len(n);
    if l > 1e-12 { n.map(|x| x / l) } else { [0.0; 3] }
}

fn median(v: &[f32]) -> f32 {
    let mut s: Vec<f32> = v.iter().step_by((v.len() / 200_000).max(1)).copied().collect();
    let m = s.len() / 2;
    *s.select_nth_unstable_by(m, f32::total_cmp).1
}

/// Komşuların ağırlık merkezi ve en az yayıldıkları yön (Jacobi özvektörü)
fn plane(it: &[Item], i: usize, nb: &[u32; K]) -> ([f32; 3], [f32; 3]) {
    let all = || std::iter::once(i as u32).chain(nb.iter().copied()).map(|j| it[j as usize].p.map(|x| x as f64));
    let mut c = [0f64; 3];
    all().for_each(|p| (0..3).for_each(|k| c[k] += p[k] / (K + 1) as f64));
    let mut a = [[0f64; 3]; 3];
    all().for_each(|p| {
        let d = [0, 1, 2].map(|k| p[k] - c[k]);
        (0..3).for_each(|r| (0..3).for_each(|s| a[r][s] += d[r] * d[s]));
    });
    let mut v = [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.0f64]];
    for _ in 0..8 {
        for (p, q) in [(0, 1), (0, 2), (1, 2)] {
            if a[p][q].abs() <= 1e-14 * (a[p][p] + a[q][q]) {
                continue;
            }
            let th = (a[q][q] - a[p][p]) / (2.0 * a[p][q]);
            let t = if th < 0.0 { -1.0 } else { 1.0 } / (th.abs() + (th * th + 1.0).sqrt());
            let cs = 1.0 / (t * t + 1.0).sqrt();
            let sn = t * cs;
            for k in 0..3 {
                (a[k][p], a[k][q]) = (cs * a[k][p] - sn * a[k][q], sn * a[k][p] + cs * a[k][q]);
            }
            for k in 0..3 {
                (a[p][k], a[q][k]) = (cs * a[p][k] - sn * a[q][k], sn * a[p][k] + cs * a[q][k]);
                (v[k][p], v[k][q]) = (cs * v[k][p] - sn * v[k][q], sn * v[k][p] + cs * v[k][q]);
            }
        }
    }
    let m = (0..3).fold(0, |b, k| if a[k][k] < a[b][b] { k } else { b });
    (c.map(|x| x as f32), normalize([v[0][m] as f32, v[1][m] as f32, v[2][m] as f32]))
}

/// Birleşim-bul; her öğe köküne göre ters mi (`flip`) bilgisini taşır
struct Groups {
    up: Vec<u32>,
    flip: Vec<bool>,
}

impl Groups {
    fn new(n: usize) -> Self {
        Self { up: (0..n as u32).collect(), flip: vec![false; n] }
    }
    fn root(&mut self, i: u32) -> (u32, bool) {
        let (mut r, mut f) = (i, false);
        while self.up[r as usize] != r {
            f ^= self.flip[r as usize];
            r = self.up[r as usize];
        }
        // yol kısaltma
        let (mut x, mut fx) = (i, f);
        while self.up[x as usize] != r && x != r {
            let (nx, nf) = (self.up[x as usize], fx ^ self.flip[x as usize]);
            (self.up[x as usize], self.flip[x as usize]) = (r, fx);
            (x, fx) = (nx, nf);
        }
        (r, f)
    }
    /// `opposite`: ikisi birbirine ters olmalı
    fn join(&mut self, a: u32, b: u32, opposite: bool) {
        let ((ra, fa), (rb, fb)) = (self.root(a), self.root(b));
        if ra != rb {
            (self.up[ra as usize], self.flip[ra as usize]) = (rb, fa ^ fb ^ opposite);
        }
    }
}

/// Uzakta tek başına kalan noktalar ve küçük kümeler atılır
fn clean(it: Vec<Item>, h: f32) -> Vec<Item> {
    let t = Tree::new(it);
    let (nb, far) = t.table();
    check();
    let lim = median(&far) * 4.0;
    let mut g = Groups::new(t.it.len());
    for (i, l) in nb.iter().enumerate() {
        for &j in l {
            if far[i] < lim && far[j as usize] < lim && len(sub(t.it[i].p, t.it[j as usize].p)) < lim.max(3.0 * h) {
                g.join(i as u32, j, false);
            }
        }
    }
    let root: Vec<u32> = (0..t.it.len() as u32).map(|i| g.root(i).0).collect();
    let mut size = vec![0usize; root.len()];
    root.iter().for_each(|&r| size[r as usize] += 1);
    let min = size.iter().max().copied().unwrap_or(0) / 100;
    let keep: Vec<Item> = t.it.iter().zip(&root).filter(|(_, r)| size[**r as usize] > min.max(1)).map(|(x, _)| *x).collect();
    if keep.len() > K { keep } else { t.it }
}

/// Yönleri dışa çevirir. Dosyadaki normaller tutarlıysa onlar, değilse komşudan komşuya en az dönen yol kullanılır.
fn orient(it: &mut [Item], nb: &[[u32; K]], axis: Vec<[f32; 3]>, h: f32, flat: bool) {
    let n = it.len();
    let mut agree = (0usize, 0usize);
    for i in 0..n {
        let f = |j: usize| if dot(axis[j], it[j].n) < 0.0 { axis[j].map(|x| -x) } else { axis[j] };
        if it[i].n != [0.0; 3] {
            agree.0 += (dot(f(i), f(nb[i][0] as usize)) > 0.0) as usize;
        }
        agree.1 += 1;
    }
    let trusted = agree.0 * 10 > agree.1 * 9;
    let mut g = Groups::new(n);
    if trusted {
        it.iter_mut().zip(&axis).for_each(|(x, a)| x.n = if dot(*a, x.n) < 0.0 { a.map(|v| -v) } else { *a });
    } else {
        it.iter_mut().zip(&axis).for_each(|(x, a)| x.n = *a);
        let mut e: Vec<(u32, u32, u32)> = nb
            .par_iter()
            .enumerate()
            .flat_map_iter(|(i, l)| {
                let axis = &axis;
                l.iter().map(move |&j| (((1.0 - dot(axis[i], axis[j as usize]).abs()).max(0.0) * 1e6) as u32, i as u32, j))
            })
            .collect();
        e.par_sort_unstable();
        check();
        for (_, a, b) in e {
            g.join(a, b, dot(axis[a as usize], axis[b as usize]) < 0.0);
        }
    }
    let label: Vec<(u32, bool)> = (0..n as u32).map(|i| if trusted { (0, false) } else { g.root(i) }).collect();
    it.par_iter_mut().zip(&label).for_each(|(x, l)| {
        if l.1 {
            x.n = x.n.map(|v| -v);
        }
    });
    // küme küme: dışarıyı gören yan dıştır
    let (lo, hi) = bounds(it);
    let cell = 2.0 * h;
    let dim = [0, 1, 2].map(|k| ((hi[k] - lo[k]) / cell) as usize + 1);
    let mut full = vec![false; dim[0] * dim[1] * dim[2]];
    let at = |p: [f32; 3]| -> Option<usize> {
        let q = [0, 1, 2].map(|k| ((p[k] - lo[k]) / cell).floor());
        (0..3).all(|k| q[k] >= 0.0 && (q[k] as usize) < dim[k]).then(|| (q[2] as usize * dim[1] + q[1] as usize) * dim[0] + q[0] as usize)
    };
    it.iter().filter_map(|x| at(x.p)).for_each(|i| full[i] = true);
    let free = |p: [f32; 3], d: [f32; 3]| {
        let mut s = 2.5 * cell;
        loop {
            let q = [0, 1, 2].map(|k| p[k] + d[k] * s);
            match at(q) {
                Some(i) if full[i] => return false,
                Some(_) => s += 0.7 * cell,
                // düz tabanda aşağısı kapalı sayılır
                None => return !(flat && q[2] < lo[2]),
            }
        }
    };
    let mut order: Vec<u32> = (0..n as u32).collect();
    order.par_sort_unstable_by_key(|&i| (label[i as usize].0, i));
    let turn: Vec<&[u32]> = order
        .chunk_by(|a, b| label[*a as usize].0 == label[*b as usize].0)
        .par_bridge()
        .filter(|g| {
            let some = || g.iter().step_by((g.len() / 3000).max(1)).map(|&i| &it[i as usize]);
            let vote: i64 = some().map(|x| free(x.p, x.n) as i64 - free(x.p, x.n.map(|v| -v)) as i64).sum();
            if vote.unsigned_abs() as usize * 20 > some().count() {
                return vote < 0;
            }
            // iki yan da açık: en uçtaki noktalar dışa bakmalı
            let mut s = 0.0;
            for d in 0..27i32 {
                let d = normalize([(d % 3 - 1) as f32, (d / 3 % 3 - 1) as f32, (d / 9 - 1) as f32]);
                if let Some(x) = some().max_by(|a, b| dot(a.p, d).total_cmp(&dot(b.p, d))) {
                    s += dot(x.n, d);
                }
            }
            s < 0.0
        })
        .collect();
    for g in turn {
        g.iter().for_each(|&i| it[i as usize].n = it[i as usize].n.map(|v| -v));
    }
}

/// Alttaki açıklığın içini aşağı bakan noktalarla doldurur; dönen: noktaların kapladığı alan
fn cap(it: &mut Vec<Item>, area: &mut Vec<f32>, h: f32, gap: f32) {
    let (lo, hi) = bounds(it);
    let band = lo[2] + (4.0 * h).max((hi[2] - lo[2]) * 0.04);
    let cell = (2.0 * h).max(1.5 * gap);
    let n = [0, 1].map(|k| ((hi[k] - lo[k]) / cell) as usize + 5);
    let at = |x: f32, k: usize| ((x - lo[k]) / cell) as usize + 2;
    let mut wall = vec![false; n[0] * n[1]];
    for x in it.iter().filter(|x| x.p[2] < band) {
        let (i, j) = (at(x.p[0], 0), at(x.p[1], 1));
        for (a, b) in [(i, j), (i + 1, j), (i - 1, j), (i, j + 1), (i, j - 1)] {
            wall[b * n[0] + a] = true;
        }
    }
    let mut out = wall.clone();
    let mut todo = vec![0usize];
    out[0] = true;
    while let Some(c) = todo.pop() {
        let (i, j) = (c % n[0], c / n[0]);
        for (ok, d) in [(i > 0, c.wrapping_sub(1)), (i + 1 < n[0], c + 1), (j > 0, c.wrapping_sub(n[0])), (j + 1 < n[1], c + n[0])] {
            if ok && !out[d] {
                out[d] = true;
                todo.push(d);
            }
        }
    }
    let k = (cell / h).ceil() as usize;
    let step = cell / k as f32;
    for c in (0..out.len()).filter(|&c| !out[c]) {
        let o = [lo[0] + (c % n[0]) as f32 * cell - 2.0 * cell, lo[1] + (c / n[0]) as f32 * cell - 2.0 * cell];
        for s in 0..k * k {
            it.push(Item { p: [o[0] + ((s % k) as f32 + 0.5) * step, o[1] + ((s / k) as f32 + 0.5) * step, lo[2]], n: [0., 0., -1.], c: DEFAULT_COLOR });
            area.push(step * step);
        }
    }
}

/// Alanın bir çözünürlüğü: komşu düğümler (boyutlar, adım)
fn spread(n: [usize; 3], u: [f32; 3], mut each: impl FnMut(usize, f32, [f32; 3])) {
    let b = u.map(f32::floor);
    if (0..3).any(|k| b[k] < 0.0 || b[k] as usize + 1 >= n[k]) {
        return;
    }
    let t = [0, 1, 2].map(|k| u[k] - b[k]);
    for c in 0..8usize {
        let o = [c & 1, c >> 1 & 1, c >> 2];
        let w = (0..3).map(|k| if o[k] == 1 { t[k] } else { 1.0 - t[k] }).product::<f32>();
        let q = [0, 1, 2].map(|k| b[k] as usize + o[k]);
        each((q[2] * n[1] + q[1]) * n[0] + q[0], w, [0, 1, 2].map(|k| o[k] as f32 - t[k]));
    }
}

/// İçeride +, dışarıda −; adım cinsinden yüzey yakınında yaklaşık uzaklık
fn solve(it: &[Item], area: &[f32], g: &Grid) -> Vec<f32> {
    const OUT: f32 = -0.5;
    // yüzey çevresindeki eğim; hücre boyunca doğrusal kalmalı, yoksa yüzeyde ızgara izi çıkar
    const SLOPE: f32 = 0.3;
    /// yüzeye bağlama gücü
    const PIN: f32 = 1000.0;
    let mut top = 0;
    while top < 8 && g.n.iter().all(|&x| (x - 1) >> (top + 1) >= 5) {
        top += 1;
    }
    let mut prev: Option<([usize; 3], Vec<f32>)> = None;
    for l in (0..=top).rev() {
        check();
        let h = g.h * (1 << l) as f32;
        let n = g.n.map(|x| (x - 1).div_ceil(1 << l) + 1);
        let size = n[0] * n[1] * n[2];
        // sağ taraf (yönlerin ıraksaması) ile perde: yüzeydeki düğüm noktanın düzlemine uzaklığını alır
        let (mut rhs, mut pin) = (vec![0f32; size], vec![0f32; size]);
        let step = [1, n[0], n[0] * n[1]];
        for (x, a) in it.iter().zip(area) {
            let u = [0, 1, 2].map(|k| (x.p[k] - g.o[k]) / h);
            let a = a / (h * h);
            for k in 0..3 {
                let mut e = u;
                e[k] -= 0.5;
                let f = -x.n[k] * a;
                spread(n, e, |i, w, _| {
                    rhs[i] -= w * f;
                    if i + step[k] < size {
                        rhs[i + step[k]] += w * f;
                    }
                });
            }
            spread(n, u, |i, w, d| {
                let w = PIN * a.min(4.0) * w;
                pin[i] += w;
                rhs[i] += w * -dot(d, x.n) * SLOPE;
            });
        }
        check();
        let mut f = match &prev {
            None => vec![OUT; size],
            Some((m, c)) => {
                let mut f = vec![0f32; size];
                f.par_chunks_mut(step[2]).enumerate().for_each(|(k, s)| {
                    for j in 0..n[1] {
                        for i in 0..n[0] {
                            let mut v = 0.0;
                            for q in 0..8 {
                                let r = [(i + (q & 1)) / 2, (j + (q >> 1 & 1)) / 2, (k + (q >> 2)) / 2];
                                v += c[(r[2].min(m[2] - 1) * m[1] + r[1].min(m[1] - 1)) * m[0] + r[0].min(m[0] - 1)];
                            }
                            s[j * n[0] + i] = v / 8.0;
                        }
                    }
                });
                f
            }
        };
        let sweeps = if l == top { 150 } else { 14 };
        let row = n[0];
        for round in 0..sweeps {
            check();
            let over = if round + 3 > sweeps { 1.0 } else { 1.4 };
            // tek ve çift katmanlar sırayla: komşusu değişmeyen katmanlar aynı anda çözülür
            for odd in 0..2 {
                let (mut act, mut still): (Vec<_>, Vec<_>) = (Vec::new(), Vec::new());
                for (k, s) in f.chunks_mut(step[2]).enumerate() {
                    if k % 2 == odd { act.push((k, s)) } else { still.push(&*s) }
                }
                act.into_par_iter().for_each(|(k, s)| {
                    // `still` içinde k-1 ve k+1
                    let below = if odd == 1 { Some(k / 2) } else { (k / 2).checked_sub(1) }.and_then(|i| still.get(i));
                    let above = still.get(if odd == 1 { k / 2 + 1 } else { k / 2 });
                    let base = k * step[2];
                    for j in 0..n[1] {
                        for i in 0..row {
                            let c = j * row + i;
                            let v = if i > 0 { s[c - 1] } else { OUT }
                                + if i + 1 < row { s[c + 1] } else { OUT }
                                + if j > 0 { s[c - row] } else { OUT }
                                + if j + 1 < n[1] { s[c + row] } else { OUT }
                                + below.map_or(OUT, |b| b[c])
                                + above.map_or(OUT, |b| b[c]);
                            let new = (v + rhs[base + c]) / (6.0 + pin[base + c]);
                            s[c] += (new - s[c]) * over;
                        }
                    }
                });
            }
        }
        prev = Some((n, f));
    }
    prev.unwrap().1
}

/// Üstten bakınca yükseklik haritası, düz tabana kadar dolu
fn relief(it: &[Item], h: f32, gap: f32, base: f32, smooth: u32) -> Result<Mesh, String> {
    let (lo, hi) = bounds(it);
    let n = [0, 1].map(|k| ((hi[k] - lo[k]) / h).ceil() as usize + 9);
    let (nx, cells) = (n[0], n[0] * n[1]);
    let at = |p: [f32; 3]| [0, 1].map(|k| ((p[k] - lo[k]) / h).round() as usize + 4);
    let mut top = vec![f32::MIN; cells];
    for x in it {
        let q = at(x.p);
        let c = q[1] * nx + q[0];
        top[c] = top[c].max(x.p[2]);
    }
    let mut sum = vec![(0f32, 0f32); cells];
    for x in it {
        let q = at(x.p);
        let c = q[1] * nx + q[0];
        // altta kalan katmanlar (sarkan yerler) sayılmaz
        if x.p[2] > top[c] - 3.0 * h {
            sum[c] = (sum[c].0 + x.p[2], sum[c].1 + 1.0);
        }
    }
    let known: Vec<bool> = sum.iter().map(|s| s.1 > 0.0).collect();
    // seyrek noktaların arası kapanır (genişlet, daralt); çevresi dolu boşluklar da
    let around = |m: &[bool], want: bool| -> Vec<bool> {
        (0..cells)
            .into_par_iter()
            .map(|c| {
                let (i, j) = (c % nx, c / nx);
                m[c] == want || (i > 0 && m[c - 1] == want) || (i + 1 < nx && m[c + 1] == want) || (j > 0 && m[c - nx] == want) || (j + 1 < n[1] && m[c + nx] == want)
            })
            .map(|x| x == want)
            .collect()
    };
    let r = ((gap / h).ceil() as usize + 1).min(3);
    let mut mask = known.clone();
    (0..r).for_each(|_| mask = around(&mask, true));
    let mut out = mask.clone();
    let mut todo = vec![0usize];
    out[0] = true;
    while let Some(c) = todo.pop() {
        let (i, j) = (c % nx, c / nx);
        for (ok, d) in [(i > 0, c.wrapping_sub(1)), (i + 1 < nx, c + 1), (j > 0, c.wrapping_sub(nx)), (j + 1 < n[1], c + nx)] {
            if ok && !out[d] {
                out[d] = true;
                todo.push(d);
            }
        }
    }
    (0..cells).for_each(|c| mask[c] |= !out[c]);
    (0..r).for_each(|_| mask = around(&mask, false));
    // bilinmeyen yükseklikler: önce en yakından, sonra çevresine uyarak
    let mut z: Vec<f32> = sum.iter().map(|s| if s.1 > 0.0 { s.0 / s.1 } else { 0.0 }).collect();
    let mut seen = known.clone();
    let mut front: Vec<usize> = (0..cells).filter(|&c| known[c]).collect();
    while !front.is_empty() {
        let mut next = Vec::new();
        for c in front {
            let (i, j) = (c % nx, c / nx);
            for (ok, d) in [(i > 0, c.wrapping_sub(1)), (i + 1 < nx, c + 1), (j > 0, c.wrapping_sub(nx)), (j + 1 < n[1], c + nx)] {
                if ok && !seen[d] {
                    seen[d] = true;
                    z[d] = z[c];
                    next.push(d);
                }
            }
        }
        front = next;
    }
    let mut blend = |rounds: usize, all: bool| {
        for _ in 0..rounds {
            check();
            let old = &z;
            z = (0..cells)
                .into_par_iter()
                .map(|c| {
                    let (i, j) = (c % nx, c / nx);
                    if (known[c] && !all) || i == 0 || j == 0 || i + 1 == nx || j + 1 == n[1] {
                        return old[c];
                    }
                    let m = (old[c - 1] + old[c + 1] + old[c - nx] + old[c + nx]) / 4.0;
                    if all { (old[c] + m) / 2.0 } else { m }
                })
                .collect();
        }
    };
    blend(300, false);
    blend(smooth as usize * 2, true);
    // kenar basamaklı kalmasın
    let mut edge: Vec<f32> = mask.iter().map(|&m| m as u8 as f32).collect();
    for _ in 0..12 {
        edge = (0..cells)
            .into_par_iter()
            .map(|c| {
                let (i, j) = (c % nx, c / nx);
                if i == 0 || j == 0 || i + 1 == nx || j + 1 == n[1] {
                    return 0.0;
                }
                (edge[c] * 4.0 + edge[c - 1] + edge[c + 1] + edge[c - nx] + edge[c + nx]) / 8.0
            })
            .collect();
    }
    let floor = (0..cells).filter(|&c| mask[c]).map(|c| z[c]).fold(f32::MAX, f32::min) - base;
    let ceil = (0..cells).filter(|&c| mask[c]).map(|c| z[c]).fold(f32::MIN, f32::max);
    if floor >= ceil {
        return Err("Taramada yeterli yüzey yok".into());
    }
    let nz = ((ceil - floor) / h).ceil() as usize + 6;
    let g = Grid { n: [n[0], n[1], nz], o: [lo[0] - 4.0 * h, lo[1] - 4.0 * h, floor - 2.37 * h], h };
    let mut f = vec![0f32; cells * nz];
    f.par_chunks_mut(cells).enumerate().for_each(|(k, s)| {
        let y = g.o[2] + k as f32 * h;
        for c in 0..cells {
            s[c] = ((z[c] - y) / h).min((y - floor) / h).min((edge[c] - 0.5) * 3.0);
        }
    });
    Ok(shell(&g, f))
}

/// Alanın sıfır yüzeyi, yüzler dışa bakar
fn shell(g: &Grid, mut f: Vec<f32>) -> Mesh {
    check();
    f.par_iter_mut().filter(|d| d.abs() < 0.01).for_each(|d| *d = -0.01);
    let mut m = isosurface(g, &f);
    m.faces.iter_mut().for_each(|t| t.swap(1, 2));
    check();
    m
}

/// İç boşluklar (tarama içeriyi göremez) ve kırıntı kabuklar atılır
fn main_shells(m: &mut Mesh) {
    let label = crate::stats::shell_labels(m);
    let mut vol = std::collections::HashMap::<u32, f64>::new();
    for (i, f) in m.faces.iter().enumerate() {
        *vol.entry(label[f[0] as usize]).or_default() += crate::stats::signed_volume(m.tri(i));
    }
    let min = vol.values().fold(0.0f64, |a, &v| a.max(v)) * 0.002;
    m.retain_faces(|f| vol[&label[f[0] as usize]] > min);
    m.compact();
}

/// Üçgeni olmayan taramayı tek kapalı gövdeye çevirir. Noktalar renkliyse renkler taşınır.
pub fn reconstruct(m: &mut Mesh, o: &Options) -> Result<(), String> {
    if !m.faces.is_empty() {
        return Err("Bu modelin zaten yüzeyi var. Baştan katıla aracını kullanın.".into());
    }
    if !(o.detail.is_finite() && o.detail >= 0.0 && o.base.is_finite() && (0.0..=1000.0).contains(&o.base)) {
        return Err("Geçersiz ölçü".into());
    }
    let p = crate::cancel::Meter::new();
    let colored = m.colors.is_some();
    let mut it: Vec<Item> = (0..m.vertices.len())
        .map(|i| Item {
            p: m.vertices[i],
            n: m.normals.as_ref().map_or([0.0; 3], |n| unit(n[i])),
            c: m.colors.as_ref().map_or(DEFAULT_COLOR, |c| c[i]),
        })
        .collect();
    if it.len() < 50 {
        return Err("Yüzey çıkarmak için çok az nokta var".into());
    }
    // ızgara adımı: istenen, noktalardan ince olmayan, belleğe sığan
    let limit = |it: &[Item]| {
        let (lo, hi) = bounds(it);
        let s = [0, 1, 2].map(|k| (hi[k] - lo[k]) as f64);
        let big = s.iter().fold(0.0f64, |a, &x| a.max(x));
        (s.iter().map(|x| x * 1.1 + big * 0.02).product::<f64>() / MAX_NODES).cbrt() as f32
    };
    let mut least = limit(&it);
    if !(least > 0.0) {
        return Err("Noktalar bir hacim oluşturmuyor".into());
    }
    it = thin(it, least.max(o.detail) * 0.5);
    p.at(0.05);
    if it.len() <= K {
        return Err("Ayrıntı bu tarama için çok büyük".into());
    }
    let gap = |it: &Vec<Item>| {
        let t = Tree::new(it.clone());
        let mut buf = Vec::new();
        let d: Vec<f32> = (0..t.it.len())
            .step_by((t.it.len() / 20_000).max(1))
            .map(|i| {
                t.near(t.it[i].p, 5, &mut buf);
                buf.last().map_or(0.0, |x| x.0.sqrt())
            })
            .collect();
        median(&d)
    };
    let mut space = gap(&it);
    if o.clean {
        it = clean(it, space.max(least));
        p.at(0.12);
        // uzaktaki noktalar gidince ızgara küçülebilir
        least = limit(&it);
        space = gap(&it);
    }
    let h = if o.detail > 0.0 { o.detail.max(space * 0.7) } else { space * 1.2 }.max(least);
    if h * 0.5 > space * 1.2 {
        it = thin(it, h * 0.5);
        space = gap(&it);
    }
    p.at(0.14);
    if it.len() <= K {
        return Err("Ayrıntı bu tarama için çok büyük".into());
    }
    let mut tree = Tree::new(it);
    let mut out = if o.kind == Kind::Relief {
        relief(&tree.it, h, space, o.base, o.smooth)?
    } else {
        let (nb, far) = tree.table();
        p.at(0.2);
        let mut fit: Vec<([f32; 3], [f32; 3])> = (0..nb.len()).into_par_iter().map(|i| plane(&tree.it, i, &nb[i])).collect();
        for _ in 0..o.smooth.min(5) {
            check();
            tree.it.par_iter_mut().zip(&fit).for_each(|(x, (c, n))| {
                let d = dot(sub(x.p, *c), *n);
                x.p = [0, 1, 2].map(|k| x.p[k] - n[k] * d);
            });
            fit = (0..nb.len()).into_par_iter().map(|i| plane(&tree.it, i, &nb[i])).collect();
        }
        p.at(0.26);
        orient(&mut tree.it, &nb, fit.into_iter().map(|x| x.1).collect(), h, o.kind == Kind::Flat);
        p.at(0.33);
        let mut area: Vec<f32> = far.iter().map(|r| std::f32::consts::PI * r * r / K as f32).collect();
        let mut it = tree.it.clone();
        let (lo, hi) = bounds(&it);
        if o.kind == Kind::Flat {
            cap(&mut it, &mut area, h, space);
        }
        let pad = 4.0 * h + (0..3).map(|k| hi[k] - lo[k]).fold(0.0, f32::max) * 0.03;
        let n = [0, 1, 2].map(|k| ((hi[k] - lo[k] + 2.0 * pad) / h) as usize + 2);
        if n.iter().map(|&x| x as f64).product::<f64>() > MAX_NODES * 4.0 {
            return Err("Tarama bu işlem için çok ince uzun; ayrıntıyı büyütün".into());
        }
        let g = Grid { n, o: [0, 1, 2].map(|k| lo[k] - pad - h * [0.371, 0.293, 0.417][k]), h };
        let mut f = solve(&it, &area, &g);
        p.at(0.55);
        if o.kind == Kind::Flat {
            f.par_chunks_mut(n[0] * n[1]).enumerate().for_each(|(k, s)| {
                let d = (g.o[2] + k as f32 * h - lo[2]) / h;
                s.iter_mut().for_each(|x| *x = x.min(d));
            });
        }
        shell(&g, f)
    };
    main_shells(&mut out);
    if out.faces.is_empty() {
        return Err("Bu noktalardan kapalı bir yüzey çıkarılamadı".into());
    }
    // ızgaranın kalan izi; belirgin kenarlar yerinde kalır
    super::smooth::smooth_keep(&mut out, 3, 0.5, Some(45.0));
    p.at(0.65);
    // ızgara düz yerlerde gereğinden çok üçgen üretir
    let mut less = out.clone();
    p.span(0.65, 0.97, || super::decimate::decimate(&mut less, out.faces.len() / 3));
    let s = crate::stats::compute(&less);
    if s.watertight && s.flipped_edges == 0 {
        out = less;
    }
    if colored {
        out.colors = Some(
            out.vertices
                .par_iter()
                .map_init(Vec::new, |buf, v| {
                    tree.near(*v, 1, buf);
                    tree.it[buf[0].1 as usize].c
                })
                .collect(),
        );
    }
    *m = out;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh::cross;
    use crate::stats::compute;

    /// Tekrarlanabilir rastgele sayı, 0–1
    fn rnd(s: &mut u64) -> f32 {
        *s = s.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (*s >> 40) as f32 / (1u64 << 24) as f32
    }

    fn opt(kind: Kind) -> Options {
        Options { kind, detail: 0.0, smooth: 1, clean: true, base: 2.0 }
    }

    /// Ağın yüzeyine alanla orantılı rastgele nokta serper
    fn sample(m: &Mesh, n: usize, noise: f32, keep: impl Fn([f32; 3], [f32; 3]) -> bool) -> Mesh {
        let area: Vec<f32> = (0..m.faces.len()).map(|f| { let t = m.tri(f); len(cross(sub(t[1], t[0]), sub(t[2], t[0]))) }).collect();
        let total: f32 = area.iter().sum();
        let mut s = 7;
        let mut p = Vec::new();
        for (f, a) in area.iter().enumerate() {
            let t = m.tri(f);
            let nrm = m.face_normal(f);
            let want = a / total * n as f32;
            for _ in 0..want as usize + (rnd(&mut s) < want.fract()) as usize {
                let (mut u, mut v) = (rnd(&mut s), rnd(&mut s));
                if u + v > 1.0 {
                    (u, v) = (1.0 - u, 1.0 - v);
                }
                let e = (rnd(&mut s) - 0.5) * 2.0 * noise;
                let q = [0, 1, 2].map(|k| t[0][k] + (t[1][k] - t[0][k]) * u + (t[2][k] - t[0][k]) * v + nrm[k] * e);
                if keep(q, nrm) {
                    p.push(q);
                }
            }
        }
        Mesh::new(p, vec![])
    }

    fn torus() -> Mesh {
        let (a, b) = (96u32, 48u32);
        let mut v = Vec::new();
        for i in 0..a {
            for j in 0..b {
                let (s, t) = (i as f32 / a as f32 * std::f32::consts::TAU, j as f32 / b as f32 * std::f32::consts::TAU);
                let r = 30.0 + 10.0 * t.cos();
                v.push([r * s.cos(), r * s.sin(), 10.0 * t.sin()]);
            }
        }
        let id = |i: u32, j: u32| (i % a) * b + j % b;
        let f = (0..a).flat_map(|i| (0..b).flat_map(move |j| [[id(i, j), id(i + 1, j), id(i + 1, j + 1)], [id(i, j), id(i + 1, j + 1), id(i, j + 1)]])).collect();
        Mesh::new(v, f)
    }

    fn solid(m: &Mesh, vol: f64, tol: f64) {
        let s = compute(m);
        assert!(s.watertight && s.flipped_edges == 0 && s.shells == 1, "{s:?}");
        assert!((s.volume - vol).abs() < vol * tol, "{} {vol}", s.volume);
        // hacim mutlak değerdir: yüzler gerçekten dışa bakmalı
        assert!((0..m.faces.len()).map(|f| crate::stats::signed_volume(m.tri(f))).sum::<f64>() > 0.0);
    }

    #[test]
    fn torus_with_noise_and_strays() {
        let t = torus();
        let vol = compute(&t).volume;
        let mut c = sample(&t, 40_000, 0.15, |_, _| true);
        let mut s = 3;
        // uzakta tek tek noktalar ve küçük bir küme
        (0..60).for_each(|_| c.vertices.push([0; 3].map(|_| rnd(&mut s) * 300.0 - 150.0)));
        (0..80).for_each(|_| c.vertices.push([90.0 + rnd(&mut s), rnd(&mut s), rnd(&mut s)]));
        c.colors = Some(c.vertices.iter().map(|p| if p[0] > 0.0 { [255, 0, 0, 255] } else { [0, 0, 255, 255] }).collect());
        reconstruct(&mut c, &opt(Kind::Closed)).unwrap();
        solid(&c, vol, 0.02);
        for (p, k) in c.vertices.iter().zip(c.colors.as_ref().unwrap()) {
            let d = (((p[0].hypot(p[1]) - 30.0).powi(2) + p[2] * p[2]).sqrt() - 10.0).abs();
            assert!(d < 0.6, "{d} {p:?}");
            assert!(p[0].abs() < 2.0 || (k[0] == 255) == (p[0] > 0.0));
        }
    }

    #[test]
    fn hole_in_scan_is_closed_and_file_normals_are_fixed() {
        let t = torus();
        let vol = compute(&t).volume;
        // üstte 12 mm'lik taranmamış bölge
        let mut c = sample(&t, 30_000, 0.0, |p, _| (p[0] - 30.0).hypot(p[1]) > 6.0 || p[2] < 0.0);
        // normaller tutarlı ama içe bakıyor
        c.normals = Some(c.vertices.iter().map(|p| { let r = p[0].hypot(p[1]); normalize([p[0] * (30.0 / r - 1.0), p[1] * (30.0 / r - 1.0), -p[2]]) }).collect());
        reconstruct(&mut c, &opt(Kind::Closed)).unwrap();
        solid(&c, vol, 0.03);
        assert!(c.normals.is_none());
    }

    #[test]
    fn box_without_bottom() {
        let mut b = crate::io::tests::cube();
        crate::ops::transform::scale(&mut b, [40., 30., 25.]).unwrap();
        let mut c = sample(&b, 40_000, 0.0, |_, n| n[2] > -0.5);
        reconstruct(&mut c, &opt(Kind::Flat)).unwrap();
        solid(&c, 30_000.0, 0.02);
        let (s, a) = (c.aabb().size(), c.aabb());
        assert!((s[0] - 40.0).abs() < 1.0 && (s[2] - 25.0).abs() < 0.6, "{s:?}");
        // taban düz
        let low = c.vertices.iter().filter(|v| v[2] < a.min[2] + 0.02).count();
        assert!(low > 50, "{low}");
    }

    #[test]
    fn relief_to_base() {
        let mut s = 5;
        let p = (0..30_000).map(|_| (rnd(&mut s) * 60.0, rnd(&mut s) * 40.0)).filter(|(x, y)| (x - 20.0).hypot(y - 20.0) > 3.0);
        let mut c = Mesh::new(p.map(|(x, y)| [x, y, 5.0 + 3.0 * (x / 8.0).sin()]).collect(), vec![]);
        reconstruct(&mut c, &opt(Kind::Relief)).unwrap();
        // ortalama yükseklik: tabandan (2 mm altta) dalganın ortasına
        let mean = 3.0 * 8.0 / 60.0 * (1.0 - (60.0f64 / 8.0).cos());
        solid(&c, 60.0 * 40.0 * (5.0 + mean), 0.04);
    }

    #[test]
    fn rejects_bad_input() {
        assert!(reconstruct(&mut torus(), &opt(Kind::Closed)).is_err());
        assert!(reconstruct(&mut Mesh::new(vec![[0.0; 3]; 100], vec![]), &opt(Kind::Closed)).is_err());
        assert!(reconstruct(&mut Mesh::new(vec![[1., 2., 3.]; 5], vec![]), &opt(Kind::Flat)).is_err());
    }

    /// Yüzeyde ızgara izi kalmamalı: yön hatası küçük
    #[test]
    fn surface_is_smooth() {
        let t = torus();
        for noise in [0.0, 0.1] {
            let mut c = sample(&t, 150_000, noise, |_, _| true);
            reconstruct(&mut c, &opt(Kind::Closed)).unwrap();
            let (mut e, mut a, mut w) = (0.0, 0.0, 0.0);
            for f in 0..c.faces.len() {
                let t = c.tri(f);
                let ar = len(cross(sub(t[1], t[0]), sub(t[2], t[0])));
                let p = [0, 1, 2].map(|k| (t[0][k] + t[1][k] + t[2][k]) / 3.0);
                let r = p[0].hypot(p[1]);
                let n = normalize([p[0] * (1.0 - 30.0 / r), p[1] * (1.0 - 30.0 / r), p[2]]);
                a += dot(n, c.face_normal(f)).clamp(-1.0, 1.0).acos().to_degrees().powi(2) * ar;
                e += (((r - 30.0).powi(2) + p[2] * p[2]).sqrt() - 9.99).powi(2) * ar;
                w += ar;
            }
            let (e, a) = ((e / w).sqrt(), (a / w).sqrt());
            assert!(e < 0.04 && a < 6.0, "gürültü {noise}: konum {e} mm, yön {a} derece");
        }
    }

    /// Süre: cargo test --release -p mesh-core big_scan -- --ignored --nocapture
    #[test]
    #[ignore]
    fn big_scan() {
        let c = sample(&torus(), 3_000_000, 0.02, |_, _| true);
        for kind in [Kind::Closed, Kind::Flat, Kind::Relief] {
            let mut c = c.clone();
            let t = std::time::Instant::now();
            reconstruct(&mut c, &opt(kind)).unwrap();
            println!("{kind:?}: {} üçgen, {:.1} sn", c.faces.len(), t.elapsed().as_secs_f32());
        }
    }
}
