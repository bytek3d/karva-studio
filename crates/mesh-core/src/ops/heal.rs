//! Bozuk alanı çevresine göre yeniden örme, delik kapatma, bozuk yer bulma ve seçili yüzlerle işlemler.
//!
//! Onarım: alan silinir, sınır döngüsü çevre yüzlerin ortalama düzleminde üçgenlenir, iç noktaların yüksekliği
//! ince plaka denklemiyle (∫(Δh)² en az) bulunur. Çevrenin eğimi de hesaba girdiği için yama kırışıksız sürer.

use super::triangulate::{add_interior_points, basis_from, delaunay, project, signed_area, triangulate, P2};
use crate::mesh::{cross, dot, normalize, sub, Mesh, Rgba, DEFAULT_COLOR};
use crate::stats::edge_key;
use crate::topo::{neighbors, Surface, VertFaces, NONE};
use rayon::prelude::*;
use std::collections::HashMap;

// ---------------------------------------------------------------- en küçük kareler

/// Seyrek satırlar: Σ c·x = 0. İlk `free` bilinmeyen çözülür, sonrakiler sabittir (eşlenik gradyan).
fn solve(rows: &[Vec<(u32, f64)>], x: &mut [f64], free: usize, max_iter: usize) {
    if free == 0 {
        return;
    }
    let apply = |x: &[f64]| -> Vec<f64> { rows.par_iter().with_min_len(512).map(|r| r.iter().map(|&(j, c)| c * x[j as usize]).sum()).collect() };
    let back = |y: &[f64]| {
        let mut g = vec![0.0; free];
        for (r, y) in rows.iter().zip(y) {
            for &(j, c) in r {
                if (j as usize) < free {
                    g[j as usize] += c * y;
                }
            }
        }
        g
    };
    // köşegen ön koşullayıcı
    let mut diag = vec![0.0; free];
    for &(j, c) in rows.iter().flatten() {
        if (j as usize) < free {
            diag[j as usize] += c * c;
        }
    }
    let pre = |r: &[f64]| -> Vec<f64> { r.iter().zip(&diag).map(|(r, d)| if *d > 0.0 { r / d } else { 0.0 }).collect() };
    let ip = |a: &[f64], b: &[f64]| a.iter().zip(b).map(|(a, b)| a * b).sum::<f64>();
    let mut r: Vec<f64> = back(&apply(x)).iter().map(|v| -v).collect();
    let mut z = pre(&r);
    let mut p = vec![0.0; x.len()];
    p[..free].copy_from_slice(&z);
    let mut rz = ip(&r, &z);
    let stop = rz * 1e-16;
    for _ in 0..max_iter {
        if rz <= stop || rz < 1e-28 {
            break;
        }
        let q = apply(&p);
        let a = rz / ip(&q, &q).max(1e-300);
        for i in 0..free {
            x[i] += a * p[i];
        }
        for (r, g) in r.iter_mut().zip(back(&q)) {
            *r -= a * g;
        }
        z = pre(&r);
        let next = ip(&r, &z);
        for i in 0..free {
            p[i] = z[i] + next / rz * p[i];
        }
        rz = next;
    }
}

// ---------------------------------------------------------------- yama

struct Patch {
    /// yeni köşeler
    verts: Vec<[f32; 3]>,
    /// köşe: döngüdeki sıra, sonra yeni köşeler
    faces: Vec<[usize; 3]>,
    lp: Vec<u32>,
}

fn d3(v: [f32; 3]) -> [f64; 3] {
    v.map(|x| x as f64)
}

/// Döngüyü (yeni yüzlerin yönünde) kapatan yama. `ring`: döngüye dokunan, yerinde kalan yüzler. `flat`: gergin zar.
fn plan(m: &Mesh, lp: &[u32], ring: &[u32], flat: bool) -> Option<Patch> {
    let mut n = [0.0f32; 3];
    for &f in ring {
        let [a, b, c] = m.tri(f as usize);
        let k = cross(sub(b, a), sub(c, a));
        n = [n[0] + k[0], n[1] + k[1], n[2] + k[2]];
    }
    let p3: Vec<[f32; 3]> = lp.iter().map(|&i| m.vertices[i as usize]).collect();
    // önce çevrenin düzlemi, olmazsa döngünün kendi düzlemi
    let own = super::triangulate::plane_basis(&p3);
    let (u, v, w) = [basis_from(d3(n)), own].into_iter().find(|(u, v, _)| {
        let p: Vec<P2> = p3.iter().map(|p| project(*p, *u, *v)).collect();
        signed_area(&p) > 0.0 && triangulate(&p, &[]).is_some_and(|t| t.len() == lp.len() - 2)
    })?;
    let mut p2: Vec<P2> = p3.iter().map(|p| project(*p, u, v)).collect();
    let mut tris = triangulate(&p2, &[])?;
    add_interior_points(&mut p2, &mut tris, 6000);
    delaunay(&p2, &mut tris);
    let (nl, inner) = (lp.len(), p2.len() - lp.len());
    let up = |p: [f32; 3]| (0..3).map(|k| p[k] as f64 * w[k]).sum::<f64>();

    // yerel sıra: önce iç noktalar (bilinmeyen), sonra döngü, sonra dış halka
    let local = |i: usize| if i < nl { inner + i } else { i - nl };
    let mut pts: Vec<P2> = p2[nl..].iter().chain(&p2[..nl]).copied().collect();
    let mean = p3.iter().map(|p| up(*p)).sum::<f64>() / nl as f64;
    let mut h: Vec<f64> = vec![mean; inner];
    h.extend(p3.iter().map(|p| up(*p)));
    let mut all: Vec<[usize; 3]> = tris.iter().map(|t| t.map(local)).collect();
    let mut ids: HashMap<u32, usize> = lp.iter().enumerate().map(|(i, &v)| (v, inner + i)).collect();
    let mut folded = 0;
    for &f in ring {
        let t = m.faces[f as usize].map(|i| {
            *ids.entry(i).or_insert_with(|| {
                let p = m.vertices[i as usize];
                pts.push(project(p, u, v));
                h.push(up(p));
                pts.len() - 1
            })
        });
        if signed_area(&t.map(|i| pts[i])) > 0.0 {
            all.push(t);
        } else {
            folded += 1;
        }
    }
    if folded * 3 > ring.len() && !flat {
        return None;
    }

    // kotanjant Laplace satırları
    let rows_n = inner + if flat { 0 } else { nl };
    let mut w8: Vec<HashMap<u32, f64>> = vec![HashMap::new(); rows_n];
    let mut area = vec![0.0f64; rows_n];
    let mut turn = vec![0.0f64; rows_n];
    for t in &all {
        let p = t.map(|i| pts[i]);
        let a2 = 2.0 * signed_area(&p);
        if a2 <= 0.0 {
            continue;
        }
        for k in 0..3 {
            let (i, j, o) = (t[k], t[(k + 1) % 3], t[(k + 2) % 3]);
            let e = |x: usize, y: usize| [pts[y][0] - pts[x][0], pts[y][1] - pts[x][1]];
            // o köşesindeki açı i-j kenarının ağırlığıdır
            let (a, b) = (e(o, i), e(o, j));
            let cot = ((a[0] * b[0] + a[1] * b[1]) / a2).clamp(-5.0, 20.0) * 0.5;
            for (x, y) in [(i, j), (j, i)] {
                if x < rows_n {
                    *w8[x].entry(y as u32).or_default() += cot;
                }
            }
            if i < rows_n {
                let (a, b) = (e(i, j), e(i, o));
                area[i] += a2 / 6.0;
                turn[i] += a2.atan2(a[0] * b[0] + a[1] * b[1]);
            }
        }
    }
    let rows: Vec<Vec<(u32, f64)>> = (0..rows_n)
        // çevresi eksik döngü köşesi (model kenarı, katlanan yüz) denklem vermez
        .filter(|&i| i < inner || (turn[i] - std::f64::consts::TAU).abs() < 0.2)
        .map(|i| {
            let s = 1.0 / area[i].max(1e-12).sqrt();
            let mut r: Vec<(u32, f64)> = w8[i].iter().map(|(&j, &c)| (j, c * s)).collect();
            r.sort_unstable_by_key(|x| x.0);
            let sum: f64 = r.iter().map(|x| x.1).sum();
            r.push((i as u32, -sum));
            r
        })
        .collect();
    solve(&rows, &mut h, inner, inner * 4 + 100);
    let verts = (0..inner).map(|i| [0, 1, 2].map(|k| (pts[i][0] * u[k] + pts[i][1] * v[k] + h[i] * w[k]) as f32)).collect::<Vec<_>>();
    verts.iter().flatten().all(|x| x.is_finite()).then(|| Patch { verts, faces: tris, lp: lp.to_vec() })
}

/// Düzleme açılamayan döngü: kenarı izleyen en küçük yüzey
fn film(m: &Mesh, lp: &[u32], on: &Surface) -> Patch {
    let (verts, faces) = super::cap::cap(&lp.iter().map(|&i| m.vertices[i as usize]).collect::<Vec<_>>(), on);
    Patch { verts, faces, lp: lp.to_vec() }
}

/// Döngüleri (yeni yüzlerin yönünde) kenarı izleyen en küçük yüzeyle kapatır
pub(crate) fn film_over(m: &mut Mesh, lps: &[(Vec<u32>, Rgba)]) {
    let on = Surface::new(m);
    let meter = crate::cancel::Meter::new();
    // uzun kenar kısadan çok daha uzun sürer
    let work = |l: usize| (l.min(2400) as f32).powi(3).max(1.0);
    let whole: f32 = lps.iter().map(|x| work(x.0.len())).sum();
    let mut done = 0.0;
    let made = lps
        .iter()
        // aynı köşeden iki kez geçen döngü orada bölünür
        .flat_map(|(l, c)| loops(&(0..l.len()).map(|i| (l[i], l[(i + 1) % l.len()])).collect::<Vec<_>>()).into_iter().map(move |l| (l, *c)))
        .map(|(l, c)| {
            let from = done;
            done = (done + work(l.len()) / whole).min(1.0);
            (meter.span(from, done, || film(m, &l, &on)), c)
        })
        .collect();
    let (from, old) = (m.faces.len(), m.vertices.len());
    add_patches(m, made);
    clear(m, from, old);
}

/// Kapağın (yüzler `from`dan, köşeler `old`dan sonra) yüzeye giren yerlerini dışarı iter. Yalnız kapağın iç köşeleri oynar.
fn clear(m: &mut Mesh, from: usize, old: usize) {
    let vf = VertFaces::new(m.vertices.len(), &m.faces);
    let start = m.vertices[old..].to_vec();
    let mut bad = super::boolean::crossing_list(m);
    for _ in 0..12 {
        if bad.is_empty() {
            return;
        }
        crate::cancel::check();
        // kesişen yüzlerin çevresinden iki halka
        let mut set: std::collections::BTreeSet<u32> = bad.iter().filter(|&&f| f >= from).flat_map(|&f| m.faces[f]).collect();
        for _ in 0..2 {
            let more: Vec<u32> = set.iter().flat_map(|&v| vf.of(v)).filter(|&&f| f as usize >= from).flat_map(|&f| m.faces[f as usize]).collect();
            set.extend(more);
        }
        let keep = m.vertices.clone();
        for &v in set.iter().filter(|&&v| v as usize >= old) {
            let (mut n, mut e, mut k) = ([0.0f32; 3], 0.0f32, 0.0f32);
            for &f in vf.of(v) {
                let t = m.faces[f as usize].map(|i| keep[i as usize]);
                let x = cross(sub(t[1], t[0]), sub(t[2], t[0]));
                (0..3).for_each(|i| n[i] += x[i]);
                e += crate::mesh::len(sub(t[1], t[0]));
                k += 1.0;
            }
            let (n, by) = (normalize(n), 0.2 * e / k.max(1.0));
            let p = [0, 1, 2].map(|i| keep[v as usize][i] + n[i] * by);
            // birikince kenarda topak olur: en çok bir kenar boyu
            if crate::mesh::len(sub(p, start[v as usize - old])) <= e / k.max(1.0) {
                m.vertices[v as usize] = p;
            }
        }
        let now = super::boolean::crossing_list(m);
        if now.len() >= bad.len() {
            m.vertices = keep;
            return;
        }
        bad = now;
    }
}

/// Yamaları ekler. İki döngü köşesini bağlayan yama kenarı ağda zaten varsa ortasından bölünür:
/// yoksa aynı kenarı dört yüz paylaşır.
fn add_patches(m: &mut Mesh, mut list: Vec<(Patch, Rgba)>) {
    let mut on = vec![false; m.vertices.len()];
    list.iter().flat_map(|(p, _)| &p.lp).for_each(|&v| on[v as usize] = true);
    let used: std::collections::HashSet<(u32, u32)> = m
        .faces
        .par_iter()
        .flat_map_iter(|f| (0..3).map(move |k| (f[k], f[(k + 1) % 3])))
        .filter(|&(a, b)| on[a as usize] && on[b as usize])
        .map(|(a, b)| edge_key(a, b))
        .collect();
    for (p, color) in &mut list {
        let n = p.lp.len();
        let mut mid: HashMap<(usize, usize), usize> = HashMap::new();
        for t in &p.faces {
            for k in 0..3 {
                let (a, b) = (t[k].min(t[(k + 1) % 3]), t[k].max(t[(k + 1) % 3]));
                let side = b - a == 1 || (a == 0 && b == n - 1);
                if b < n && !side && used.contains(&edge_key(p.lp[a], p.lp[b])) && !mid.contains_key(&(a, b)) {
                    let (x, y) = (m.vertices[p.lp[a] as usize], m.vertices[p.lp[b] as usize]);
                    p.verts.push([0, 1, 2].map(|i| (x[i] + y[i]) * 0.5));
                    mid.insert((a, b), n + p.verts.len() - 1);
                }
            }
        }
        // kenar kenar bölünür: bir üçgende birden çok bölünen kenar olabilir
        for ((a, b), x) in mid {
            for i in 0..p.faces.len() {
                let t = p.faces[i];
                if let Some(k) = (0..3).find(|&k| (t[k], t[(k + 1) % 3]) == (a, b) || (t[k], t[(k + 1) % 3]) == (b, a)) {
                    p.faces[i] = [t[k], x, t[(k + 2) % 3]];
                    p.faces.push([x, t[(k + 1) % 3], t[(k + 2) % 3]]);
                }
            }
        }
        add_patch(m, p, *color);
    }
}

fn add_patch(m: &mut Mesh, p: &Patch, color: Rgba) {
    let base = m.vertices.len() as u32;
    let n = p.lp.len();
    if let Some(col) = m.colors.as_mut() {
        for v in &p.verts {
            // uzaklıkla ağırlıklı döngü rengi
            let (mut s, mut acc) = (0.0f32, [0.0f32; 4]);
            for &i in &p.lp {
                let d = sub(m.vertices[i as usize], *v);
                let w = 1.0 / dot(d, d).max(1e-9);
                s += w;
                (0..4).for_each(|k| acc[k] += w * col[i as usize][k] as f32);
            }
            col.push(acc.map(|x| (x / s).round() as u8));
        }
    }
    m.vertices.extend(&p.verts);
    m.faces.extend(p.faces.iter().map(|t| t.map(|i| if i < n { p.lp[i] } else { base + (i - n) as u32 })));
    if let Some(c) = m.face_colors.as_mut() {
        c.resize(m.faces.len(), color);
    }
}

/// Yönlü sınır kenarlarını yalın döngülere ayırır (aynı köşeden iki kez geçen yol orada bölünür)
fn loops(edges: &[(u32, u32)]) -> Vec<Vec<u32>> {
    let mut next: HashMap<u32, Vec<u32>> = HashMap::with_capacity(edges.len());
    for &(a, b) in edges {
        next.entry(a).or_default().push(b);
    }
    let mut out = Vec::new();
    for &(s, _) in edges {
        let (mut path, mut at): (Vec<u32>, HashMap<u32, usize>) = (vec![s], HashMap::from([(s, 0)]));
        while let Some(b) = path.last().and_then(|c| next.get_mut(c)).and_then(|v| v.pop()) {
            if let Some(&i) = at.get(&b) {
                let lp = path.split_off(i + 1);
                lp.iter().for_each(|v| {
                    at.remove(v);
                });
                let lp: Vec<u32> = std::iter::once(b).chain(lp).collect();
                if lp.len() >= 3 {
                    out.push(lp);
                }
            } else {
                at.insert(b, path.len());
                path.push(b);
            }
        }
    }
    out
}

fn mask(m: &Mesh, sel: &[u32]) -> Result<Vec<bool>, String> {
    let mut s = vec![false; m.faces.len()];
    for &f in sel {
        *s.get_mut(f as usize).ok_or("Geçersiz yüz")? = true;
    }
    if sel.is_empty() {
        return Err("Önce bir alan seçin".into());
    }
    Ok(s)
}

/// Seçili yüzlerin sınır kenarları (yüz yönünde) ve öbür yandaki yüz
fn border(m: &Mesh, nb: &[[u32; 3]], s: &[bool], faces: &[u32]) -> Vec<(u32, u32, u32)> {
    let mut out = Vec::new();
    for &f in faces {
        let t = m.faces[f as usize];
        for k in 0..3 {
            let g = nb[f as usize][k];
            if g == NONE || !s[g as usize] {
                out.push((t[k], t[(k + 1) % 3], g));
            }
        }
    }
    out
}

/// Seçimdeki kenar komşusu gruplar
fn groups(nb: &[[u32; 3]], s: &[bool], sel: &[u32]) -> Vec<Vec<u32>> {
    let mut seen: std::collections::HashSet<u32> = Default::default();
    let mut out = Vec::new();
    for &f in sel {
        if !seen.insert(f) {
            continue;
        }
        let mut g = vec![f];
        let mut i = 0;
        while i < g.len() {
            for n in nb[g[i] as usize] {
                if n != NONE && s[n as usize] && seen.insert(n) {
                    g.push(n);
                }
            }
            i += 1;
        }
        out.push(g);
    }
    out
}

/// Seçili alanları siler ve çevresine göre yeniden örer. Dönen: onarılan alan sayısı.
pub fn heal(m: &mut Mesh, sel: &[u32]) -> Result<usize, String> {
    let mut s = mask(m, sel)?;
    let nb = neighbors(&m.faces);
    let vf = VertFaces::new(m.vertices.len(), &m.faces);
    let mut patches = Vec::new();
    let mut soften: Vec<u32> = Vec::new();
    let mut gone = vec![false; m.faces.len()];
    let mut done = 0;
    for mut g in groups(&nb, &s, sel) {
        let mut lps = Vec::new();
        for _ in 0..3 {
            let b = border(m, &nb, &s, &g);
            let outside: HashMap<(u32, u32), u32> = b.iter().map(|&(a, b, g)| ((a, b), g)).collect();
            lps = loops(&b.iter().map(|x| (x.0, x.1)).collect::<Vec<_>>());
            // yalnız delik çevresi olan döngü alanla birlikte kapanır
            lps.retain(|l| (0..l.len()).any(|i| outside.get(&(l[i], l[(i + 1) % l.len()])).is_some_and(|&g| g != NONE)));
            if lps.len() < 2 {
                break;
            }
            // alanın içinde kalan küçük adalar da alana katılır
            lps.sort_by_key(|l| std::cmp::Reverse(l.len()));
            let cap = g.len() * 4 + 200;
            let before = g.len();
            for l in &lps[1..] {
                let Some(&start) = (0..l.len()).filter_map(|i| outside.get(&(l[i], l[(i + 1) % l.len()]))).find(|&&g| g != NONE) else { continue };
                if s[start as usize] {
                    continue;
                }
                let mut isle = vec![start];
                let mut seen: std::collections::HashSet<u32> = isle.iter().copied().collect();
                let mut i = 0;
                while i < isle.len() && isle.len() <= cap {
                    isle.extend(nb[isle[i] as usize].iter().filter(|&&n| n != NONE && !s[n as usize] && seen.insert(n)));
                    i += 1;
                }
                if i == isle.len() {
                    isle.iter().for_each(|&f| s[f as usize] = true);
                    g.extend(isle);
                }
            }
            if g.len() == before {
                break;
            }
        }
        if lps.is_empty() {
            return Err("Seçim parçanın tamamını kaplıyor; çevresinde temiz yüzey kalmıyor".into());
        }
        let mut made = Vec::new();
        for l in &lps {
            let mut ring: Vec<u32> = l.iter().flat_map(|&v| vf.of(v)).copied().filter(|&f| !s[f as usize]).collect();
            ring.sort_unstable();
            ring.dedup();
            made.extend(plan(m, l, &ring, false));
        }
        if made.len() == lps.len() {
            let color = m.face_colors.as_ref().map_or(DEFAULT_COLOR, |c| lps[0].iter().flat_map(|&v| vf.of(v)).find(|&&f| !s[f as usize]).map_or(DEFAULT_COLOR, |&f| c[f as usize]));
            patches.extend(made.into_iter().map(|p| (p, color)));
            g.iter().for_each(|&f| gone[f as usize] = true);
        } else {
            // düzleme açılmıyor (çok kıvrımlı): üçgenler kalır, şekil çevreye göre gevşetilir
            soften.extend(&g);
        }
        done += 1;
    }
    if !soften.is_empty() {
        relax(m, &soften, 1.0)?;
    }
    let mut it = gone.iter();
    m.retain_faces(|_| !*it.next().unwrap());
    add_patches(m, patches);
    m.compact();
    Ok(done)
}

/// Seçimin iç köşelerini çevreye uyan en düzgün yüzeye çeker (3B ince plaka). `strength` 0..1 karışım.
pub fn relax(m: &mut Mesh, sel: &[u32], strength: f32) -> Result<(), String> {
    let s = mask(m, sel)?;
    let vf = VertFaces::new(m.vertices.len(), &m.faces);
    let open = super::boundary_vertices(m);
    let mut verts: Vec<u32> = sel.iter().flat_map(|&f| m.faces[f as usize]).collect();
    verts.sort_unstable();
    verts.dedup();
    let inner = |v: u32| !open[v as usize] && vf.of(v).iter().all(|&f| s[f as usize]);
    let free: Vec<u32> = verts.iter().copied().filter(|&v| inner(v)).collect();
    if free.is_empty() {
        return Err("Alan çok küçük: içinde taşınacak köşe yok".into());
    }
    let mut id: HashMap<u32, u32> = free.iter().enumerate().map(|(i, &v)| (v, i as u32)).collect();
    let mut order = free.clone();
    let mut rows = Vec::with_capacity(verts.len());
    for &v in &verts {
        if open[v as usize] {
            continue;
        }
        let mut ns: Vec<u32> = vf.of(v).iter().flat_map(|&f| m.faces[f as usize]).filter(|&x| x != v).collect();
        ns.sort_unstable();
        ns.dedup();
        let w = 1.0 / ns.len() as f64;
        let mut get = |x: u32| {
            *id.entry(x).or_insert_with(|| {
                order.push(x);
                order.len() as u32 - 1
            })
        };
        let mut r: Vec<(u32, f64)> = ns.iter().map(|&x| (get(x), w)).collect();
        r.push((get(v), -1.0));
        rows.push(r);
    }
    let out: Vec<Vec<f64>> = (0..3)
        .into_par_iter()
        .map(|k| {
            let mut x: Vec<f64> = order.iter().map(|&v| m.vertices[v as usize][k] as f64).collect();
            solve(&rows, &mut x, free.len(), (free.len() * 2 + 100).min(600));
            x
        })
        .collect();
    let t = strength.clamp(0.0, 1.0);
    for (i, &v) in free.iter().enumerate() {
        for k in 0..3 {
            let p = &mut m.vertices[v as usize][k];
            *p += (out[k][i] as f32 - *p) * t;
        }
    }
    Ok(())
}

/// `p` noktasına en yakın deliği kapatır. `flat`: gergin (düz) kapak, değilse çevrenin eğimi sürer.
pub fn close_hole(m: &mut Mesh, p: [f32; 3], flat: bool) -> Result<(), String> {
    let nb = neighbors(&m.faces);
    let edges: Vec<(u32, u32)> = m
        .faces
        .iter()
        .zip(&nb)
        // yeni yüzler sınırın tersinde dolaşır
        .flat_map(|(f, n)| (0..3).filter(|&k| n[k] == NONE).map(|k| (f[(k + 1) % 3], f[k])))
        .collect();
    let d = |v: u32| {
        let q = sub(m.vertices[v as usize], p);
        dot(q, q)
    };
    let near = |l: &Vec<u32>| l.iter().map(|&v| d(v)).fold(f32::MAX, f32::min);
    let lp = loops(&edges).into_iter().min_by(|a, b| near(a).total_cmp(&near(b))).ok_or("Modelde açık delik yok")?;
    fill(m, vec![lp], flat);
    Ok(())
}

/// Verilen çizgileri düz kapakla kapatır; çizgi yeni yüzlerin yönünde dolaşır
pub(crate) fn close_loops(m: &mut Mesh, loops: Vec<Vec<u32>>) {
    fill(m, loops, true);
}

fn fill(m: &mut Mesh, lps: Vec<Vec<u32>>, flat: bool) {
    let vf = VertFaces::new(m.vertices.len(), &m.faces);
    let made: Vec<(Patch, Rgba)> = lps
        .iter()
        .map(|l| {
            let mut ring: Vec<u32> = l.iter().flat_map(|&v| vf.of(v)).copied().collect();
            ring.sort_unstable();
            ring.dedup();
            let c = m.face_colors.as_ref().and_then(|c| ring.first().map(|&f| c[f as usize])).unwrap_or(DEFAULT_COLOR);
            (plan(m, l, &ring, flat).or_else(|| plan(m, l, &ring, true)).unwrap_or_else(|| film(m, l, &Surface::new(m))), c)
        })
        .collect();
    add_patches(m, made);
}

// ---------------------------------------------------------------- bozuk yer bulma

/// Düzgün yüzeyin ortasındaki sivri/çökük küçük yerler. Her biri çevresinden iki halka fazlasıyla döner.
/// Ölçüt: komşusuyla `angle` dereceden keskin kırılan küçük bir öbek, ama onu saran halka neredeyse düz.
/// Köşe ve kenarlarda halka da kırık olduğu için gerçek ayrıntılar elenir.
pub fn find_defects(m: &Mesh, angle: f32) -> Vec<Vec<u32>> {
    let n: Vec<[f32; 3]> = (0..m.faces.len()).into_par_iter().map(|f| m.face_normal(f)).collect();
    let nb = neighbors(&m.faces);
    let limit = angle.clamp(5.0, 170.0).to_radians().cos();
    let sharp: Vec<bool> = (0..m.faces.len()).into_par_iter().map(|f| nb[f].iter().any(|&g| g != NONE && dot(n[f], n[g as usize]) < limit)).collect();
    if !sharp.contains(&true) {
        return Vec::new();
    }
    let vf = VertFaces::new(m.vertices.len(), &m.faces);
    let size = m.aabb().size();
    let max = size.iter().fold(0.0f32, |a, &x| a.max(x)) * 0.15;
    const MAX_FACES: usize = 20_000;
    let mut seen = vec![false; m.faces.len()];
    let mut out: Vec<Vec<u32>> = Vec::new();
    let mut taken = vec![false; m.faces.len()];
    for start in 0..m.faces.len() {
        if !sharp[start] || seen[start] {
            continue;
        }
        // köşe komşusu keskin yüzler tek öbek
        seen[start] = true;
        let mut g = vec![start as u32];
        let mut i = 0;
        while i < g.len() {
            for v in m.faces[g[i] as usize] {
                for &f in vf.of(v) {
                    if sharp[f as usize] && !std::mem::replace(&mut seen[f as usize], true) {
                        g.push(f);
                    }
                }
            }
            i += 1;
        }
        if g.len() > MAX_FACES {
            continue;
        }
        let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
        for p in g.iter().flat_map(|&f| m.tri(f as usize)) {
            for k in 0..3 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
        if (0..3).any(|k| hi[k] - lo[k] > max) {
            continue;
        }
        let mut set: std::collections::HashSet<u32> = g.iter().copied().collect();
        let mut ring = Vec::new();
        for _ in 0..3 {
            let from = if ring.is_empty() { &g } else { &ring };
            let next: Vec<u32> = from.iter().flat_map(|&f| m.faces[f as usize]).flat_map(|v| vf.of(v)).copied().filter(|&f| set.insert(f)).collect();
            if next.is_empty() {
                break;
            }
            g.extend(&ring);
            ring = next;
        }
        // ring: üçüncü halka; g: öbek + iki halka
        let mean = normalize(ring.iter().fold([0.0f32; 3], |a, &f| {
            let k = n[f as usize];
            [a[0] + k[0], a[1] + k[1], a[2] + k[2]]
        }));
        let calm = ring.iter().filter(|&&f| dot(n[f as usize], mean) > 0.8).count();
        let open = g.iter().any(|&f| nb[f as usize].contains(&NONE));
        if ring.len() < 6 || open || calm * 100 < ring.len() * 97 || g.iter().any(|&f| taken[f as usize]) {
            continue;
        }
        g.iter().for_each(|&f| taken[f as usize] = true);
        out.push(g);
    }
    out
}

/// Bulunan bütün bozuk yerleri onarır; onarımdan sonra kalan olursa bir kez daha bakar. Dönen: onarılan yer
pub fn heal_all(m: &mut Mesh, angle: f32) -> Result<usize, String> {
    let mut sum = 0;
    let p = crate::cancel::Meter::new();
    for i in 0..2 {
        p.at(0.5 * i as f32);
        let d = find_defects(m, angle);
        if d.is_empty() {
            break;
        }
        p.at(0.5 * i as f32 + 0.2);
        sum += heal(m, &d.concat())?;
    }
    Ok(sum)
}

// ---------------------------------------------------------------- seçimle işlemler

pub fn delete(m: &mut Mesh, sel: &[u32]) -> Result<(), String> {
    let s = mask(m, sel)?;
    if s.iter().all(|x| *x) {
        return Err("Modelin tamamı silinemez".into());
    }
    let mut it = s.iter();
    m.retain_faces(|_| !*it.next().unwrap());
    m.compact();
    Ok(())
}

/// Seçimi ayrı ağ olarak ayırır; `close` ise iki tarafta açılan delikler kapanır
pub fn separate(m: &mut Mesh, sel: &[u32], close: bool) -> Result<Mesh, String> {
    let s = mask(m, sel)?;
    if s.iter().all(|x| *x) {
        return Err("Seçim modelin tamamını kaplıyor".into());
    }
    let nb = neighbors(&m.faces);
    let b: Vec<(u32, u32)> = border(m, &nb, &s, sel).into_iter().filter(|x| x.2 != NONE).map(|x| (x.0, x.1)).collect();
    let mut part = m.clone();
    let mut it = s.iter();
    part.retain_faces(|_| *it.next().unwrap());
    let mut it = s.iter();
    m.retain_faces(|_| !*it.next().unwrap());
    if close {
        fill(m, loops(&b), true);
        fill(&mut part, loops(&b.iter().map(|&(x, y)| (y, x)).collect::<Vec<_>>()), true);
    }
    m.compact();
    part.compact();
    Ok(part)
}

/// Seçimi `d` mm kaldırır (eksi: içeri). `straight`: ortak yönde, değilse her köşe kendi normalinde.
pub fn extrude(m: &mut Mesh, sel: &[u32], d: f32, straight: bool) -> Result<(), String> {
    if !d.is_finite() || d == 0.0 {
        return Err("Mesafe 0 olamaz".into());
    }
    let s = mask(m, sel)?;
    let nb = neighbors(&m.faces);
    let b = border(m, &nb, &s, sel);
    let mut n: HashMap<u32, [f32; 3]> = HashMap::new();
    let mut all = [0.0f32; 3];
    for &f in sel {
        let [p, q, r] = m.tri(f as usize);
        let k = cross(sub(q, p), sub(r, p));
        all = [all[0] + k[0], all[1] + k[1], all[2] + k[2]];
        for v in m.faces[f as usize] {
            let a = n.entry(v).or_default();
            *a = [a[0] + k[0], a[1] + k[1], a[2] + k[2]];
        }
    }
    let all = normalize(all);
    // sınır köşeleri ikiye ayrılır: eskisi yerinde kalır, yenisi seçimle gider
    let mut twin: HashMap<u32, u32> = HashMap::new();
    for &(a, _, _) in &b {
        if let std::collections::hash_map::Entry::Vacant(e) = twin.entry(a) {
            e.insert(m.vertices.len() as u32);
            m.vertices.push(m.vertices[a as usize]);
            if let Some(c) = m.colors.as_mut() {
                c.push(c[a as usize]);
            }
        }
    }
    for (&v, k) in &n {
        let k = if straight { all } else { normalize(*k) };
        let p = &mut m.vertices[*twin.get(&v).unwrap_or(&v) as usize];
        *p = [0, 1, 2].map(|i| p[i] + k[i] * d);
    }
    for &f in sel {
        m.faces[f as usize] = m.faces[f as usize].map(|v| *twin.get(&v).unwrap_or(&v));
    }
    let color = m.face_colors.as_ref().map(|c| c[sel[0] as usize]);
    for (x, y, g) in b {
        if g == NONE {
            continue;
        }
        let (tx, ty) = (twin[&x], twin[&y]);
        m.faces.extend([[x, y, ty], [x, ty, tx]]);
        if let (Some(c), Some(k)) = (m.face_colors.as_mut(), color) {
            c.extend([k, k]);
        }
    }
    m.compact();
    Ok(())
}

/// Seçimin köşelerini ortalama düzlemine oturtur
pub fn flatten(m: &mut Mesh, sel: &[u32]) -> Result<(), String> {
    mask(m, sel)?;
    let (mut n, mut c, mut area) = ([0.0f64; 3], [0.0f64; 3], 0.0f64);
    for &f in sel {
        let t = m.tri(f as usize);
        let k = cross(sub(t[1], t[0]), sub(t[2], t[0]));
        let a = dot(k, k).sqrt() as f64;
        area += a;
        for i in 0..3 {
            n[i] += k[i] as f64;
            c[i] += a * (t[0][i] as f64 + t[1][i] as f64 + t[2][i] as f64) / 3.0;
        }
    }
    let l = n.iter().map(|x| x * x).sum::<f64>().sqrt();
    if l < area * 0.2 {
        return Err("Seçim çok kıvrımlı; düzleştirmek için daha düz bir alan seçin".into());
    }
    let (n, c) = (n.map(|x| x / l), c.map(|x| x / area));
    let mut v: Vec<u32> = sel.iter().flat_map(|&f| m.faces[f as usize]).collect();
    v.sort_unstable();
    v.dedup();
    for i in v {
        let p = &mut m.vertices[i as usize];
        let d: f64 = (0..3).map(|k| (p[k] as f64 - c[k]) * n[k]).sum();
        *p = [0, 1, 2].map(|k| (p[k] as f64 - n[k] * d) as f32);
    }
    Ok(())
}

pub fn paint(m: &mut Mesh, sel: &[u32], c: Rgba) -> Result<(), String> {
    mask(m, sel)?;
    let fc = m.to_face_colors();
    sel.iter().for_each(|&f| fc[f as usize] = c);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::{shapes, smooth};
    use crate::stats::compute;

    fn ball(r: f32, n: usize) -> Mesh {
        let mut m = crate::io::tests::cube();
        for _ in 0..n {
            smooth::subdivide(&mut m, 9_000_000).unwrap();
        }
        for v in &mut m.vertices {
            let q = v.map(|x| x - 0.5);
            let l = dot(q, q).sqrt();
            *v = q.map(|x| x / l * r);
        }
        m
    }

    fn near(m: &Mesh, p: [f32; 3], r: f32) -> Vec<u32> {
        (0..m.faces.len() as u32).filter(|&f| m.tri(f as usize).iter().any(|v| dot(sub(*v, p), sub(*v, p)) < r * r)).collect()
    }

    /// Yüzeye buruşuk bir çökük koyar
    fn spoil(m: &mut Mesh, p: [f32; 3], r: f32) {
        for (i, v) in m.vertices.iter_mut().enumerate() {
            let d = dot(sub(*v, p), sub(*v, p)).sqrt();
            if d < r {
                let k = 1.0 + (if i % 2 == 0 { -0.16 } else { 0.07 }) * (1.0 - d / r);
                *v = v.map(|x| x * k);
            }
        }
    }

    #[test]
    fn heals_dent_like_surroundings() {
        let mut m = ball(20.0, 5);
        let p = m.vertices[m.faces[100][0] as usize];
        spoil(&mut m, p, 2.5);
        let clean = |m: &Mesh| m.vertices.iter().map(|v| (dot(*v, *v).sqrt() - 20.0).abs()).fold(0.0f32, f32::max);
        assert!(clean(&m) > 0.5);
        let sel = near(&m, p, 3.0);
        assert_eq!(heal(&mut m, &sel).unwrap(), 1);
        let s = compute(&m);
        assert!(s.watertight && s.flipped_edges == 0 && s.shells == 1, "{s:?}");
        // küre eğimi sürüyor: düz kapakta sapma ~0,23 mm olurdu
        assert!(clean(&m) < 0.03, "{}", clean(&m));
    }

    #[test]
    fn finds_and_heals_all() {
        let mut m = ball(20.0, 5);
        assert!(find_defects(&m, 30.0).is_empty());
        let at: Vec<[f32; 3]> = [100, 3000, 7000, 11000].iter().map(|&f| m.vertices[m.faces[f][0] as usize]).collect();
        at.iter().for_each(|p| spoil(&mut m, *p, 1.6));
        assert_eq!(find_defects(&m, 30.0).len(), 4);
        assert_eq!(heal_all(&mut m, 30.0).unwrap(), 4);
        let s = compute(&m);
        assert!(s.watertight && s.flipped_edges == 0);
        assert!(m.vertices.iter().all(|v| (dot(*v, *v).sqrt() - 20.0).abs() < 0.05));
        // gerçek köşe ve kenarlar bozuk sayılmaz
        let mut c = crate::io::tests::cube();
        (0..4).for_each(|_| smooth::subdivide(&mut c, 1_000_000).unwrap());
        assert!(find_defects(&c, 30.0).is_empty());
        assert!(find_defects(&shapes::cylinder(10.0, 10.0, 20.0, 64), 30.0).is_empty());
    }

    #[test]
    fn closes_hole_with_curvature() {
        for (flat, tol) in [(false, 0.04), (true, 0.6)] {
            let mut m = ball(20.0, 5);
            let p = m.vertices[m.faces[100][0] as usize];
            let sel = near(&m, p, 3.0);
            delete(&mut m, &sel).unwrap();
            assert!(!compute(&m).watertight);
            close_hole(&mut m, p, flat).unwrap();
            let s = compute(&m);
            assert!(s.watertight && s.flipped_edges == 0);
            let dev = m.vertices.iter().map(|v| (dot(*v, *v).sqrt() - 20.0).abs()).fold(0.0f32, f32::max);
            assert!(dev < tol && (!flat || dev > 0.1), "{flat} {dev}");
            assert!(close_hole(&mut m, p, flat).is_err());
        }
    }

    #[test]
    fn island_and_curved_fallback() {
        // halka biçimli seçimin ortasındaki ada da onarılır
        let mut m = ball(20.0, 5);
        let p = m.vertices[m.faces[100][0] as usize];
        let inner: std::collections::HashSet<u32> = near(&m, p, 1.5).into_iter().collect();
        let sel: Vec<u32> = near(&m, p, 4.0).into_iter().filter(|f| !inner.contains(f)).collect();
        heal(&mut m, &sel).unwrap();
        let s = compute(&m);
        assert!(s.watertight && s.shells == 1);
        // yarımküreden büyük alan düzleme açılmaz ama ağ yine kapalı kalır
        let mut m = ball(20.0, 4);
        let sel: Vec<u32> = (0..m.faces.len() as u32).filter(|&f| m.tri(f as usize)[0][2] > -8.0).collect();
        heal(&mut m, &sel).unwrap();
        assert!(compute(&m).watertight);
        let all: Vec<u32> = (0..m.faces.len() as u32).collect();
        assert!(heal(&mut m, &all).is_err());
    }

    #[test]
    fn selection_ops() {
        let mut c = crate::io::tests::cube();
        crate::ops::transform::scale(&mut c, [10., 10., 10.]).unwrap();
        (0..3).for_each(|_| smooth::subdivide(&mut c, 1_000_000).unwrap());
        let top: Vec<u32> = (0..c.faces.len() as u32).filter(|&f| c.tri(f as usize).iter().all(|v| v[2] > 9.9 && v[0] < 0.6)).collect();
        // üst yüzün yarısını 4 mm çek
        let mut m = c.clone();
        extrude(&mut m, &top, 4.0, true).unwrap();
        let s = compute(&m);
        assert!(s.watertight && s.flipped_edges == 0 && (s.volume - 1200.0).abs() < 0.01, "{s:?}");
        let mut m = c.clone();
        extrude(&mut m, &top, -4.0, false).unwrap();
        assert!((compute(&m).volume - 800.0).abs() < 0.01 && compute(&m).watertight);
        // ayır: iki taraf da kapanır
        let mut m = ball(20.0, 4);
        let sel: Vec<u32> = (0..m.faces.len() as u32).filter(|&f| m.tri(f as usize).iter().all(|v| v[2] > 10.0)).collect();
        let v = compute(&m).volume;
        let p = separate(&mut m, &sel, true).unwrap();
        let (a, b) = (compute(&m), compute(&p));
        assert!(a.watertight && b.watertight && a.flipped_edges + b.flipped_edges == 0, "{a:?} {b:?}");
        // girintili sınır: kapağın köşegeni yüzey kenarıyla çakışabilir
        let mut z = c.clone();
        let zig: Vec<u32> = top.iter().copied().filter(|f| f % 3 != 0).collect();
        if let Ok(q) = separate(&mut z, &zig, true) {
            assert_eq!(compute(&z).non_manifold_edges + compute(&q).non_manifold_edges, 0);
        }
        assert!((a.volume + b.volume - v).abs() < v * 1e-3, "{} {} {v}", a.volume, b.volume);
        // düzleştir
        let mut m = ball(20.0, 4);
        flatten(&mut m, &sel).unwrap();
        let z: Vec<f32> = sel.iter().flat_map(|&f| m.tri(f as usize)).map(|v| v[2]).collect();
        let (lo, hi) = z.iter().fold((f32::MAX, f32::MIN), |s, &z| (s.0.min(z), s.1.max(z)));
        assert!(hi - lo < 0.05, "{lo} {hi}");
        let mut m = c.clone();
        paint(&mut m, &top, [1, 2, 3, 255]).unwrap();
        extrude(&mut m, &top, 1.0, true).unwrap();
        assert_eq!(m.face_colors.unwrap().len(), m.faces.len());
        assert!(delete(&mut c, &[]).is_err() && delete(&mut c, &[999_999]).is_err());
    }

    /// Süre: cargo test --release -p mesh-core big_heal -- --ignored --nocapture
    #[test]
    #[ignore]
    fn big_heal() {
        let mut m = ball(60.0, 9);
        let p = m.vertices[m.faces[100][0] as usize];
        spoil(&mut m, p, 2.0);
        let sel = near(&m, p, 2.5);
        println!("{} üçgen, {} seçili", m.faces.len(), sel.len());
        let t = std::time::Instant::now();
        println!("bul: {} ({:?})", find_defects(&m, 30.0).len(), t.elapsed());
        let t = std::time::Instant::now();
        heal(&mut m, &sel).unwrap();
        println!("onar: {:?}", t.elapsed());
        assert!(compute(&m).watertight);
    }
}
