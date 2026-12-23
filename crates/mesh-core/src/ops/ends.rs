//! Açık yüzeyin (ör. ağız taraması) yalnız uçlarını kapatır: görünen yüzey hiç değişmez, içi boş kalır, kenar boyunca ince
//! bir şerit iki yüzü birleştirir. Önce altı geçici kapatılır, sonra yüzeyden `wall` uzaktaki iç hacim kapağı delerek oyulur.

use super::hollow::{inside, isosurface, nearest, Grid};
use super::{boolean, decimate::decimate, repair};
use crate::mesh::{len, sub, Mesh};
use crate::stats;
use crate::topo::{Surface, VertFaces};
use rayon::prelude::*;
use std::collections::HashSet;

const MAX_CELLS: f64 = 3.0e6;

/// `wall` mm kalınlıkla uçları kapatır. Dönen: kapanan dış kenar. Açık kenarı olmayan modele dokunmaz.
pub fn close_ends(m: &mut Mesh, wall: f32) -> Result<usize, String> {
    if !(wall.is_finite() && (0.2..=20.0).contains(&wall)) {
        return Err("Kalınlık 0,2 ile 20 mm arasında olmalı".into());
    }
    let rims = super::boundary_loops(&m.faces).len();
    if rims == 0 {
        return Ok(0);
    }
    let own = m.faces.len();
    let p = crate::cancel::Meter::new();
    let mut body = m.clone();
    repair::fill_holes(&mut body, 100_000);
    repair::fix_orientation(&mut body);
    let s = stats::compute(&body);
    if !s.watertight {
        return Err("Uçlar kapatılamadı: yüzeyde düğümlü ya da kopuk kenarlar var".into());
    }
    p.at(0.1);
    let skin = Mesh::new(body.vertices.clone(), body.faces[..own].to_vec());
    let bb = body.aabb();
    let size = bb.size().map(|x| x + 2.0 * wall);
    let vol = size.iter().map(|&x| x as f64).product::<f64>();
    let h = (wall / 3.0).max((vol / MAX_CELLS).cbrt() as f32);
    let g = Grid { n: size.map(|x| (x / h) as usize + 6), o: [0, 1, 2].map(|i| bb.min[i] - wall - h * [2.371, 2.293, 2.417][i]), h };
    let far = wall + 2.5 * h;
    let part = |list: Vec<usize>| Mesh::new(body.vertices.clone(), list.into_iter().map(|f| body.faces[f]).collect());
    let lid = part((own..body.faces.len()).collect());
    // tırtıklı kenarda kapak yüzeye değer: oyuk oradan geçerse gövde çözülemez
    let bad = part(boolean::crossing_list(&body));
    p.at(0.15);
    let ((near, under), (ins, rough)) = rayon::join(
        || rayon::join(|| nearest(&skin, &g, far).0, || nearest(&lid, &g, far).0),
        || rayon::join(|| inside(&body, &g), || nearest(&bad, &g, 8.5 * h).0),
    );
    p.at(0.4);
    // yüzeyler arası her yerde kalınlıktan darsa şerit bütün altı kaplar
    let mut done = Ok(body.clone());
    for (i, margin) in [0.4, 0.8, 1.6, 3.2, 6.4].into_iter().enumerate() {
        let Some(c) = cavity(&g, wall, &ins, &near, &under, &rough, margin * h) else { break };
        p.at(0.5 + 0.06 * i as f32);
        let mut c = c;
        if let Some(x) = super::color::common(&body) {
            super::color::fill(&mut c, x);
        }
        done = boolean::boolean(&body, &c, boolean::Kind::Subtract);
        if done.is_ok() {
            break;
        }
    }
    let mut out = done?;
    p.span(0.8, 1.0, || tidy(&mut out, m, wall));
    *m = out;
    Ok(rims)
}

/// Kopuk kırıntıları siler, kenar şeridindeki topakları düzler. `src`in köşeleri yerinde kalır.
fn tidy(m: &mut Mesh, src: &Mesh, wall: f32) {
    let own: HashSet<[u32; 3]> = src.vertices.iter().map(|v| v.map(f32::to_bits)).collect();
    let fixed = |m: &Mesh| -> Vec<bool> { m.vertices.iter().map(|v| own.contains(&v.map(f32::to_bits))).collect() };
    let (label, old) = (stats::shell_labels(m), fixed(m));
    let keep: HashSet<u32> = m.faces.iter().flatten().filter(|&&v| old[v as usize]).map(|&v| label[v as usize]).collect();
    m.retain_faces(|f| keep.contains(&label[f[0] as usize]));
    m.compact();
    let old = fixed(m);
    let rim = Surface::lines(super::boundary_loops(&src.faces).into_iter().flat_map(|l| (0..l.len()).map(move |i| [l[i], l[(i + 1) % l.len()]]).collect::<Vec<_>>()).map(|e| e.map(|v| src.vertices[v as usize])));
    let list: Vec<u32> = (0..m.vertices.len() as u32)
        .into_par_iter()
        .filter(|&v| {
            let p = m.vertices[v as usize];
            !old[v as usize] && len(sub(rim.closest(p), p)) < 1.4 * wall
        })
        .collect();
    let vf = VertFaces::new(m.vertices.len(), &m.faces);
    let was = m.vertices.clone();
    let before = boolean::crossing_list(m).len();
    let p = crate::cancel::Meter::new();
    for i in 0..60 {
        p.at(0.3 + 0.01 * i as f32);
        let next: Vec<[f32; 3]> = list
            .par_iter()
            .map(|&v| {
                let (mut s, mut k) = ([0.0f32; 3], 0.0);
                for &u in vf.of(v).iter().flat_map(|&f| &m.faces[f as usize]).filter(|&&u| u != v) {
                    (0..3).for_each(|i| s[i] += m.vertices[u as usize][i]);
                    k += 1.0;
                }
                let p = m.vertices[v as usize];
                [0, 1, 2].map(|i| 0.4 * p[i] + 0.6 * s[i] / f32::max(k, 1.0))
            })
            .collect();
        for (&v, p) in list.iter().zip(next) {
            m.vertices[v as usize] = p;
        }
    }
    // düzleme bir yeri yüzeye soktuysa o çevre eski yerine döner
    for _ in 0..8 {
        let bad = boolean::crossing_list(m);
        // tırtıklı uçtaki tek tük kesişme topaktan iyidir
        if bad.len() <= before * 2 + 50 {
            break;
        }
        let mut near: HashSet<u32> = bad.iter().flat_map(|&f| m.faces[f]).collect();
        for _ in 0..2 {
            let more: Vec<u32> = near.iter().flat_map(|&v| vf.of(v)).flat_map(|&f| m.faces[f as usize]).collect();
            near.extend(more);
        }
        for v in near {
            m.vertices[v as usize] = was[v as usize];
        }
    }
}

/// İç hacim: yüzeyden en az `wall`, pürüzlü yerden `margin` uzakta; kapaktan dışarı taşar ki kapağı delsin
fn cavity(g: &Grid, wall: f32, ins: &[bool], near: &[f32], under: &[f32], rough: &[f32], margin: f32) -> Option<Mesh> {
    let h = g.h;
    let f: Vec<f32> = (0..near.len())
        .map(|i| {
            let deep = near[i].min(under[i]);
            let d = (near[i] - wall).min(rough[i] - margin).min(if ins[i] { deep } else { -deep } + wall * 0.9);
            if d.abs() < h * 1e-3 { -h * 1e-3 } else { d }
        })
        .collect();
    let mut c = isosurface(g, &f);
    c.faces.iter_mut().for_each(|t| t.swap(1, 2));
    // kapağa ulaşmayan boşluk dışarıdan görünmez, içeride kapalı kalırdı
    let label = stats::shell_labels(&c);
    let mut open = std::collections::HashSet::new();
    for (v, l) in c.vertices.iter().zip(&label) {
        let q = [0, 1, 2].map(|i| ((v[i] - g.o[i]) / h).round() as usize);
        if !ins[(q[2] * g.n[1] + q[1]) * g.n[0] + q[0]] {
            open.insert(*l);
        }
    }
    c.faces.retain(|t| open.contains(&label[t[0] as usize]));
    c.compact();
    if c.faces.is_empty() {
        return None;
    }
    let full = c.clone();
    let target = c.faces.len() / 3;
    decimate(&mut c, target);
    let k = stats::compute(&c);
    if !k.watertight || k.flipped_edges > 0 {
        c = full;
    }
    Some(c)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys(m: &Mesh, n: usize) -> Vec<[[u32; 3]; 3]> {
        (0..n)
            .map(|f| {
                let t = m.tri(f).map(|v| v.map(f32::to_bits));
                let k = (0..3).min_by_key(|&k| t[k]).unwrap();
                [t[k], t[(k + 1) % 3], t[(k + 2) % 3]]
            })
            .collect()
    }

    /// Özgün üçgenlerden kaçı kayboldu
    fn lost(src: &Mesh, out: &Mesh) -> usize {
        let have: std::collections::HashSet<_> = keys(out, out.faces.len()).into_iter().collect();
        keys(src, src.faces.len()).iter().filter(|k| !have.contains(*k)).count()
    }

    #[test]
    fn open_box_becomes_a_cup() {
        let mut m = crate::ops::shapes::make(crate::ops::shapes::Shape::Box, [20.0; 3], 4).unwrap();
        crate::ops::smooth::subdivide(&mut m, 100_000).unwrap();
        crate::ops::smooth::subdivide(&mut m, 100_000).unwrap();
        let top = m.aabb().max[2];
        let v = m.vertices.clone();
        m.retain_faces(|f| !f.iter().all(|&i| v[i as usize][2] > top - 1e-4));
        let src = m.clone();
        assert_eq!(close_ends(&mut m, 2.0), Ok(1));
        let s = stats::compute(&m);
        assert!(s.watertight && s.shells == 1, "{s:?}");
        assert_eq!(lost(&src, &m), 0);
        // 20³ − 16·16·18, köşe yuvarlaklığı payıyla
        assert!((s.volume - 3392.0).abs() < 250.0, "{}", s.volume);
        let again = m.clone();
        assert_eq!(close_ends(&mut m, 2.0), Ok(0));
        assert_eq!(m.faces, again.faces);
    }

    #[test]
    #[ignore]
    fn scan_ends() {
        let src = crate::io::load(std::path::Path::new(&std::env::var("SCAN_FILE").unwrap())).unwrap();
        for wall in [1.0] {
            let mut m = src.clone();
            let t = std::time::Instant::now();
            let r = close_ends(&mut m, wall);
            println!("uçlar {wall}: {:?} {r:?} kaybolan {} kesişen {}\n  {:?}", t.elapsed(), lost(&src, &m), boolean::crossing_faces(&m), stats::compute(&m));
            if let Ok(d) = std::env::var("SCAN_OUT") {
                for (i, pitch) in [0.6f32, 1.3].into_iter().enumerate() {
                    let v = crate::render::View { yaw: 0.6, pitch, ..Default::default() };
                    std::fs::write(format!("{d}/u{wall}{i}.png"), crate::render::encode_png(&crate::render::render(&m, 640, &v))).unwrap();
                }
            }
        }
    }
}
