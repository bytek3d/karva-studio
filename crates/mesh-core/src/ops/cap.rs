//! Düzleme açılamayan açık kenarı kapatma: kenarın biçimini izleyen, alanı en küçük yüzey (sabun zarı gibi).
//! At nalı biçimli taramada ortadan yelpaze değil, iç ve dış kenarı kısa yoldan bağlayan bir taban çıkar.

use super::{heal, remesh};
use crate::mesh::{cross, len, sub, Mesh};
use crate::topo::Surface;
use rayon::prelude::*;

/// Bu kadar köşeye dek bütün üçgenlemeler denenir (~1 sn); uzun kenar önce bu kadar parçaya ayrılır
const EXACT: usize = 2400;

/// `p[at]` çokgeninin toplam alanı en küçük üçgenlemesi
///
/// Tırtıklı kenarda dişin iki dibini bağlayan kısa bağ var olan yüzeyin (`on`) üstüne yatar, kapak duvara katlanır: `near`den
/// kısa böyle bağlardan kaçınılır.
fn least_area(p: &[[f32; 3]], at: &[usize], on: &Surface, near: f32, tell: &dyn Fn(f32), out: &mut Vec<[usize; 3]>) {
    let n = at.len();
    if n < 3 {
        return;
    }
    if n > EXACT {
        let stop = |i: usize| i * n / EXACT;
        for i in 0..EXACT {
            let mut part: Vec<usize> = at[stop(i)..stop(i + 1)].to_vec();
            part.push(at[stop(i + 1) % n]);
            least_area(p, &part, on, near, &|_| (), out);
        }
        let main: Vec<usize> = (0..EXACT).map(|i| at[stop(i)]).collect();
        return least_area(p, &main, on, near, tell, out);
    }
    let cost = |a: usize, b: usize, c: usize| {
        let (a, b, c) = (p[at[a]], p[at[b]], p[at[c]]);
        let (u, v, w) = (sub(b, a), sub(c, a), sub(c, b));
        // küçük çevre payı: aynı düzlemde bütün üçgenlemelerin alanı eşittir, kısa kenarlısı seçilsin
        let e = u.iter().chain(&v).chain(&w).map(|x| x * x).sum::<f32>();
        len(cross(u, v)) * 0.5 + 1e-3 * e
    };
    let lies = |i: usize, j: usize| {
        let (a, b) = (p[at[i]], p[at[j]]);
        let l = len(sub(b, a));
        if l > near || on.is_empty() || (i == 0 && j == n - 1) {
            return 0.0;
        }
        let q = [0, 1, 2].map(|k| (a[k] + b[k]) * 0.5);
        if len(sub(on.closest(q), q)) < 0.1 * l { near * near } else { 0.0 }
    };
    // iki üçgeni de dolu: iç döngü bellekte art arda okur
    let mut best = vec![0.0f32; n * n];
    let mut via = vec![0u32; n * n];
    for d in 2..n {
        crate::cancel::check();
        // `d`. satırın işi (n - d) · d: toplamı üçüncü dereceden büyür
        let x = d as f32 / n as f32;
        tell(x * x * (3.0 - 2.0 * x));
        let row: Vec<(f32, u32)> = (0..n - d)
            .into_par_iter()
            .with_min_len(16)
            .map(|i| {
                let j = i + d;
                let (a, b) = (&best[i * n + i + 1..i * n + j], &best[j * n + i + 1..j * n + j]);
                let (mut low, mut at) = (f32::MAX, i + 1);
                for (k, (x, y)) in a.iter().zip(b).enumerate() {
                    let s = x + y;
                    if s < low {
                        let c = s + cost(i, i + 1 + k, j);
                        if c < low {
                            (low, at) = (c, i + 1 + k);
                        }
                    }
                }
                (low + lies(i, j), at as u32)
            })
            .collect();
        for (i, (c, k)) in row.into_iter().enumerate() {
            let j = i + d;
            (best[i * n + j], best[j * n + i]) = (c, c);
            via[i * n + j] = k;
        }
    }
    let mut stack = vec![(0, n - 1)];
    while let Some((i, j)) = stack.pop() {
        if j - i < 2 {
            continue;
        }
        let k = via[i * n + j] as usize;
        out.push([at[i], at[k], at[j]]);
        stack.extend([(i, k), (k, j)]);
    }
}

/// `seq` çokgenini (köşe tekrar edebilir) yeni köşe eklemeden kapatır. Kendine değen ya da kesişen çizgide de sonuç verir.
pub(crate) fn span(p: &[[f32; 3]], seq: &[usize]) -> Vec<[usize; 3]> {
    let mut out = Vec::with_capacity(seq.len());
    least_area(p, seq, &Surface::lines(std::iter::empty()), 0.0, &|_| (), &mut out);
    // köprünün iki yanındaki sıfır alanlı üçgenler
    out.retain(|t| t[0] != t[1] && t[1] != t[2] && t[0] != t[2]);
    out
}

/// `on` yüzeyinin açık kenarı olan `p` çizgisini kapatan yüzler (çizginin yönünde) ve eklenen iç köşeler. Yüzlerde önce `p`nin sırası, sonra yeni köşeler.
pub(crate) fn cap(p: &[[f32; 3]], on: &Surface) -> (Vec<[f32; 3]>, Vec<[usize; 3]>) {
    let mut tris = Vec::with_capacity(p.len());
    let meter = crate::cancel::Meter::new();
    let step = (0..p.len()).map(|i| len(sub(p[i], p[(i + 1) % p.len()]))).sum::<f32>() / p.len() as f32;
    least_area(p, &(0..p.len()).collect::<Vec<_>>(), on, step * 20.0, &|f| meter.at(f * 0.8), &mut tris);
    let smooth = || -> Option<Mesh> {
        let mut m = Mesh::new(p.to_vec(), tris.iter().map(|t| t.map(|i| i as u32)).collect());
        let area: f32 = (0..m.faces.len()).map(|f| len(cross(sub(m.tri(f)[1], m.tri(f)[0]), sub(m.tri(f)[2], m.tri(f)[0]))) * 0.5).sum();
        // çizginin sıklığına yakın, en çok ~20 bin üçgen
        let edge = (step * 2.0).max((area / (0.433 * 20_000.0)).sqrt());
        for _ in 0..2 {
            remesh::remesh(&mut m, edge, &[]).ok()?;
            let all: Vec<u32> = (0..m.faces.len() as u32).collect();
            heal::relax(&mut m, &all, 1.0).ok()?;
        }
        m.vertices.iter().flatten().all(|x| x.is_finite()).then_some(m)
    };
    if p.len() <= 8 {
        return (Vec::new(), tris);
    }
    smooth().and_then(|m| match_line(p, &m)).unwrap_or((Vec::new(), tris))
}

/// Yeniden örme köşeleri başka sıraya koyar: çizgi köşeleri (yerleri değişmez) konumlarından bulunur
fn match_line(p: &[[f32; 3]], m: &Mesh) -> Option<(Vec<[f32; 3]>, Vec<[usize; 3]>)> {
    let line: std::collections::HashMap<[u32; 3], usize> = p.iter().enumerate().map(|(i, v)| (v.map(f32::to_bits), i)).collect();
    let mut verts = Vec::new();
    let at: Vec<usize> = m
        .vertices
        .iter()
        .map(|v| {
            line.get(&v.map(f32::to_bits)).copied().unwrap_or_else(|| {
                verts.push(*v);
                p.len() + verts.len() - 1
            })
        })
        .collect();
    // aynı yerde iki çizgi köşesi varsa ya da biri kaybolduysa eşleme güvenilmez
    (line.len() == p.len() && m.vertices.len() - verts.len() == p.len()).then(|| (verts, m.faces.iter().map(|f| f.map(|i| at[i as usize])).collect()))
}
