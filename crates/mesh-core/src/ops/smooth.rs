//! Yüzey: Taubin yumuşatma (hacmi korur), keskinleştirme (ayrıntı vurgulama), alt bölümleme.

use super::{boundary_vertices, vertex_neighbors};
use crate::mesh::{dot, Mesh};
use rayon::prelude::*;
use std::collections::HashMap;

fn laplace(m: &mut Mesh, adj: &[Vec<u32>], fixed: &[bool], lambda: f32) {
    let src = m.vertices.clone();
    m.vertices.par_iter_mut().enumerate().for_each(|(i, v)| {
        if fixed[i] || adj[i].is_empty() {
            return;
        }
        let n = adj[i].len() as f32;
        let mut c = [0.0f32; 3];
        for &j in &adj[i] {
            let p = src[j as usize];
            c = [c[0] + p[0], c[1] + p[1], c[2] + p[2]];
        }
        for k in 0..3 {
            v[k] += lambda * (c[k] / n - v[k]);
        }
    });
}

/// `strength` 0..0,7, `iterations` geçiş. Sınır köşeleri sabit kalır.
pub fn smooth(m: &mut Mesh, iterations: u32, strength: f32) {
    smooth_keep(m, iterations, strength, None)
}

/// `smooth`; `keep` verilirse iki yüzü arasındaki açı bu dereceyi geçen kenarlar yerinde kalır
pub fn smooth_keep(m: &mut Mesh, iterations: u32, strength: f32, keep: Option<f32>) {
    let adj = vertex_neighbors(m);
    let mut fixed = boundary_vertices(m);
    if let Some(a) = keep {
        let limit = a.clamp(1.0, 179.0).to_radians().cos();
        for (f, nb) in crate::topo::neighbors(&m.faces).iter().enumerate() {
            for k in 0..3 {
                if nb[k] != crate::topo::NONE && dot(m.face_normal(f), m.face_normal(nb[k] as usize)) < limit {
                    fixed[m.faces[f][k] as usize] = true;
                    fixed[m.faces[f][(k + 1) % 3] as usize] = true;
                }
            }
        }
    }
    // 0,7 üstünde Taubin geçişi kararsızdır: az komşulu köşelerde yüzey dikenlenir
    let lambda = strength.clamp(0.01, 0.7);
    // Taubin: λ ile büzül, μ ile geri şiş (kpb = 0.1)
    let mu = 1.0 / (0.1 - 1.0 / lambda);
    let meter = crate::cancel::Meter::new();
    let rounds = iterations.clamp(1, 200);
    for i in 0..rounds {
        meter.at(0.4 + 0.6 * i as f32 / rounds as f32);
        laplace(m, &adj, &fixed, lambda);
        laplace(m, &adj, &fixed, mu);
    }
}

/// Ayrıntıyı vurgular: v + amount·(v − yumuşak(v)). `amount` 0..3
pub fn sharpen(m: &mut Mesh, amount: f32) {
    let adj = vertex_neighbors(m);
    let fixed = boundary_vertices(m);
    let orig = m.vertices.clone();
    let mut soft = m.clone();
    laplace(&mut soft, &adj, &fixed, 0.6);
    laplace(&mut soft, &adj, &fixed, 0.6);
    let a = amount.clamp(0.0, 3.0);
    for (i, v) in m.vertices.iter_mut().enumerate() {
        if fixed[i] {
            continue;
        }
        for k in 0..3 {
            v[k] = orig[i][k] + a * (orig[i][k] - soft.vertices[i][k]);
        }
    }
}

/// `sharpen`, yalnız `sel` yüzlerinde; alanın kenarında etki söner, dışı değişmez
pub fn sharpen_region(m: &mut Mesh, sel: &[u32], amount: f32) -> Result<(), String> {
    let on = selected(m, sel)?;
    let (mut inner, mut all) = (vec![0u32; m.vertices.len()], vec![0u32; m.vertices.len()]);
    for (f, on) in m.faces.iter().zip(&on) {
        for &v in f {
            inner[v as usize] += *on as u32;
            all[v as usize] += 1;
        }
    }
    // köşenin payı: tümüyle içerideki komşuların oranı (alan kenarı 0, bir içi ~yarım, ortası 1)
    let full: Vec<bool> = inner.iter().zip(&all).map(|(a, b)| a == b).collect();
    let adj = vertex_neighbors(m);
    let mut sharp = m.clone();
    sharpen(&mut sharp, amount);
    for v in (0..m.vertices.len()).filter(|&v| full[v]) {
        let near = &adj[v];
        let w = near.iter().filter(|&&u| full[u as usize]).count() as f32 / near.len().max(1) as f32;
        for k in 0..3 {
            m.vertices[v][k] += w * (sharp.vertices[v][k] - m.vertices[v][k]);
        }
    }
    Ok(())
}

fn selected(m: &Mesh, sel: &[u32]) -> Result<Vec<bool>, String> {
    if sel.is_empty() {
        return Err("Önce bir alan seçin".into());
    }
    let mut on = vec![false; m.faces.len()];
    for &f in sel {
        *on.get_mut(f as usize).ok_or("Geçersiz yüz")? = true;
    }
    Ok(on)
}

/// `subdivide`, yalnız `sel` yüzlerinde; sınırdaki komşular da bölünür ki ağ kapalı kalsın
pub fn subdivide_region(m: &mut Mesh, sel: &[u32], max_faces: usize) -> Result<(), String> {
    selected(m, sel)?;
    if m.faces.len() + sel.len() * 6 > max_faces {
        return Err(format!("Sonuç çok büyük olur ({} üçgen)", m.faces.len() + sel.len() * 3));
    }
    let mut mid: HashMap<(u32, u32), u32> = HashMap::with_capacity(sel.len() * 2);
    for &f in sel {
        let t = m.faces[f as usize];
        for k in 0..3 {
            let (a, b) = (t[k], t[(k + 1) % 3]);
            mid.entry(crate::stats::edge_key(a, b)).or_insert_with(|| super::refine::add_on_edge(m, a, b, 0.5));
        }
    }
    super::refine::split_edges(m, &mid, |_| {});
    Ok(())
}

/// Her üçgeni dörde böler (kenar ortası). Yüz sınırı aşılırsa hata.
pub fn subdivide(m: &mut Mesh, max_faces: usize) -> Result<(), String> {
    if m.faces.len() * 4 > max_faces {
        return Err(format!("Sonuç çok büyük olur ({} üçgen)", m.faces.len() * 4));
    }
    let mut mid: HashMap<(u32, u32), u32> = HashMap::with_capacity(m.faces.len() * 2);
    let mut faces = Vec::with_capacity(m.faces.len() * 4);
    let old = std::mem::take(&mut m.faces);
    for f in old {
        let mut e = [0u32; 3];
        for k in 0..3 {
            let (a, b) = (f[k], f[(k + 1) % 3]);
            e[k] = *mid.entry(crate::stats::edge_key(a, b)).or_insert_with(|| {
                let (p, q) = (m.vertices[a as usize], m.vertices[b as usize]);
                m.vertices.push([(p[0] + q[0]) * 0.5, (p[1] + q[1]) * 0.5, (p[2] + q[2]) * 0.5]);
                if let Some(c) = m.colors.as_mut() {
                    let (x, y) = (c[a as usize], c[b as usize]);
                    c.push([0, 1, 2, 3].map(|i| ((x[i] as u16 + y[i] as u16) / 2) as u8));
                }
                (m.vertices.len() - 1) as u32
            });
        }
        faces.push([f[0], e[0], e[2]]);
        faces.push([f[1], e[1], e[0]]);
        faces.push([f[2], e[2], e[1]]);
        faces.push(e);
    }
    m.faces = faces;
    if let Some(c) = m.face_colors.as_mut() {
        *c = c.iter().flat_map(|c| [*c; 4]).collect();
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::io::tests::cube;
    use crate::stats::compute;

    #[test]
    fn regions_leave_the_rest_alone() {
        let mut m = cube();
        for _ in 0..3 {
            subdivide(&mut m, 100_000).unwrap();
        }
        // dalgalı üst yüz
        let hi = m.aabb().max[2];
        let top: Vec<u32> = (0..m.faces.len() as u32).filter(|&f| m.tri(f as usize).iter().all(|p| p[2] == hi)).collect();
        for (i, v) in m.vertices.iter_mut().enumerate() {
            if v[2] == hi {
                v[2] += (i % 3) as f32 * 0.05;
            }
        }
        let (was, s0) = (m.clone(), compute(&m));
        sharpen_region(&mut m, &top, 1.0).unwrap();
        let moved: Vec<usize> = (0..m.vertices.len()).filter(|&i| m.vertices[i] != was.vertices[i]).collect();
        assert!(!moved.is_empty() && moved.iter().all(|&i| was.vertices[i][2] >= hi));
        assert!(compute(&m).watertight);
        let mut m = was.clone();
        subdivide_region(&mut m, &top, 100_000).unwrap();
        let s = compute(&m);
        assert!(s.watertight && s.flipped_edges == 0 && (s.volume - s0.volume).abs() < 1e-3);
        assert!(m.faces.len() > was.faces.len() + top.len() * 3 && m.faces.len() < was.faces.len() + top.len() * 4);
        assert!(subdivide_region(&mut m, &[], 100_000).is_err() && sharpen_region(&mut m, &[u32::MAX], 1.0).is_err());
    }

    #[test]
    fn subdivide_then_smooth() {
        let mut m = cube();
        let v0 = compute(&m).volume;
        subdivide(&mut m, 1000).unwrap();
        subdivide(&mut m, 1000).unwrap();
        assert_eq!(m.faces.len(), 192);
        let s = compute(&m);
        assert!(s.watertight && (s.volume - v0).abs() < 1e-3);
        smooth(&mut m, 5, 0.5);
        let s2 = compute(&m);
        // köşeler yuvarlanır, hacim Taubin sayesinde fazla değişmez
        assert!(s2.volume < v0 * 1.05 && s2.volume > v0 * 0.7, "{} {}", s2.volume, v0);
        sharpen(&mut m, 1.0);
        assert!(compute(&m).watertight);
        assert!(subdivide(&mut m, 100).is_err());
    }
}
