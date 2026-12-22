//! Taşıma, döndürme, ölçekleme, aynalama ve tablaya yerleştirme. Tabla: z = 0 düzlemi, merkezi (0, 0).

use crate::mesh::{cross, dot, len, normalize, Mesh};

pub type Mat3 = [[f32; 3]; 3];
const I3: Mat3 = [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]];

pub fn mul(a: Mat3, b: Mat3) -> Mat3 {
    let mut r = [[0.0; 3]; 3];
    for i in 0..3 {
        for j in 0..3 {
            r[i][j] = a[i][0] * b[0][j] + a[i][1] * b[1][j] + a[i][2] * b[2][j];
        }
    }
    r
}

fn apply(r: Mat3, v: [f32; 3]) -> [f32; 3] {
    [dot(r[0], v), dot(r[1], v), dot(r[2], v)]
}

pub fn rot_axis(axis: usize, rad: f32) -> Mat3 {
    let (s, c) = rad.sin_cos();
    match axis {
        0 => [[1., 0., 0.], [0., c, -s], [0., s, c]],
        1 => [[c, 0., s], [0., 1., 0.], [-s, 0., c]],
        _ => [[c, -s, 0.], [s, c, 0.], [0., 0., 1.]],
    }
}

/// a yönünü b yönüne çeviren dönme (Rodrigues)
pub fn align(a: [f32; 3], b: [f32; 3]) -> Mat3 {
    let (a, b) = (normalize(a), normalize(b));
    let v = cross(a, b);
    let c = dot(a, b);
    if c < -0.999_999 {
        // zıt: a'ya dik herhangi bir eksen etrafında 180°
        let p = if a[0].abs() < 0.9 { [1., 0., 0.] } else { [0., 1., 0.] };
        let k = normalize(cross(a, p));
        return [
            [2. * k[0] * k[0] - 1., 2. * k[0] * k[1], 2. * k[0] * k[2]],
            [2. * k[1] * k[0], 2. * k[1] * k[1] - 1., 2. * k[1] * k[2]],
            [2. * k[2] * k[0], 2. * k[2] * k[1], 2. * k[2] * k[2] - 1.],
        ];
    }
    let k = 1.0 / (1.0 + c);
    let vx: Mat3 = [[0., -v[2], v[1]], [v[2], 0., -v[0]], [-v[1], v[0], 0.]];
    let vx2 = mul(vx, vx);
    let mut r = I3;
    for i in 0..3 {
        for j in 0..3 {
            r[i][j] += vx[i][j] + vx2[i][j] * k;
        }
    }
    r
}

/// Kutu merkezi etrafında doğrusal dönüşüm
pub fn about_center(m: &mut Mesh, r: Mat3) {
    let c = m.aabb().center();
    let rc = apply(r, c);
    m.transform(r, [c[0] - rc[0], c[1] - rc[1], c[2] - rc[2]]);
}

fn on_plate(m: &Mesh) -> bool {
    m.aabb().min[2].abs() < 1e-3
}

pub fn translate(m: &mut Mesh, t: [f32; 3]) {
    m.translate(t);
}

/// X, Y, Z sırasıyla derece cinsinden döndürür; model tabladaysa tablada kalır
pub fn rotate_deg(m: &mut Mesh, deg: [f32; 3]) {
    let keep = on_plate(m);
    let r = mul(rot_axis(2, deg[2].to_radians()), mul(rot_axis(1, deg[1].to_radians()), rot_axis(0, deg[0].to_radians())));
    about_center(m, r);
    if keep {
        drop_to_plate(m);
    }
}

/// Eksen başına ölçek; taban merkezi sabit kalır (tabladaki model tablada kalır)
pub fn scale(m: &mut Mesh, s: [f32; 3]) -> Result<(), String> {
    if s.iter().any(|v| !v.is_finite() || *v <= 0.0) {
        return Err("Ölçek sıfırdan büyük olmalı".into());
    }
    let b = m.aabb();
    let c = b.center();
    let o = [c[0], c[1], b.min[2]];
    m.transform([[s[0], 0., 0.], [0., s[1], 0.], [0., 0., s[2]]], [o[0] * (1. - s[0]), o[1] * (1. - s[1]), o[2] * (1. - s[2])]);
    Ok(())
}

pub fn mirror(m: &mut Mesh, axis: usize) {
    let mut r = I3;
    r[axis.min(2)][axis.min(2)] = -1.0;
    about_center(m, r);
}

pub fn drop_to_plate(m: &mut Mesh) {
    let z = m.aabb().min[2];
    m.translate([0., 0., -z]);
}

/// XY'de tabla merkezine alır (yükseklik değişmez)
pub fn center_on_plate(m: &mut Mesh) {
    let c = m.aabb().center();
    m.translate([-c[0], -c[1], 0.]);
}

/// Ortala ve tablaya indir
pub fn place(m: &mut Mesh) {
    center_on_plate(m);
    drop_to_plate(m);
}

/// `n` yönünü aşağı (-Z) çevirir, XY konumunu koruyup tablaya indirir
pub fn lay_flat_dir(m: &mut Mesh, n: [f32; 3]) {
    if len(n) < 1e-9 {
        return;
    }
    let c0 = m.aabb().center();
    about_center(m, align(n, [0., 0., -1.]));
    let c1 = m.aabb().center();
    m.translate([c0[0] - c1[0], c0[1] - c1[1], 0.]);
    drop_to_plate(m);
}

/// Seçilen yüzün düzlemsel bölgesini tablaya yatırır (bölgenin alan ağırlıklı normali)
pub fn lay_flat_face(m: &mut Mesh, face: usize) -> Result<(), String> {
    if face >= m.faces.len() {
        return Err("Geçersiz yüz".into());
    }
    let n0 = m.face_normal(face);
    // aynı yöne bakan komşu yüzlerin ortalaması: üçgenleme gürültüsünü azaltır
    let adj = crate::topo::neighbors(&m.faces);
    let mut seen = vec![false; m.faces.len()];
    let mut stack = vec![face];
    seen[face] = true;
    let mut acc = [0.0f32; 3];
    while let Some(f) = stack.pop() {
        let [a, b, c] = m.tri(f);
        let w = cross(crate::mesh::sub(b, a), crate::mesh::sub(c, a));
        acc = [acc[0] + w[0], acc[1] + w[1], acc[2] + w[2]];
        for &g in &adj[f] {
            if g != crate::topo::NONE && !seen[g as usize] && dot(m.face_normal(g as usize), n0) > 0.9985 {
                seen[g as usize] = true;
                stack.push(g as usize);
            }
        }
    }
    lay_flat_dir(m, if len(acc) > 1e-12 { acc } else { n0 });
    Ok(())
}

/// Kenar komşusu yüzler
pub fn face_adjacency(m: &Mesh) -> Vec<Vec<u32>> {
    let mut by_edge: std::collections::HashMap<(u32, u32), Vec<u32>> = std::collections::HashMap::with_capacity(m.faces.len() * 2);
    for (i, f) in m.faces.iter().enumerate() {
        for k in 0..3 {
            by_edge.entry(crate::stats::edge_key(f[k], f[(k + 1) % 3])).or_default().push(i as u32);
        }
    }
    let mut adj = vec![Vec::new(); m.faces.len()];
    for fs in by_edge.values() {
        for &a in fs {
            for &b in fs {
                if a != b {
                    adj[a as usize].push(b);
                }
            }
        }
    }
    adj
}

/// En geniş tabla temasını veren yönü bulur ve modeli o yüzeyin üstüne yatırır.
/// Aday yönler: alan ağırlıklı yüz normali kümeleri + 6 eksen. Puan: tabla düzlemine değen yüz alanı.
pub fn auto_orient(m: &mut Mesh) -> f32 {
    use std::collections::HashMap;
    if m.faces.is_empty() {
        return 0.0;
    }
    let mut bins: HashMap<(i32, i32, i32), ([f32; 3], f32)> = HashMap::new();
    for f in 0..m.faces.len() {
        let [a, b, c] = m.tri(f);
        let w = cross(crate::mesh::sub(b, a), crate::mesh::sub(c, a));
        let area = len(w) * 0.5;
        if area <= 0.0 {
            continue;
        }
        let n = normalize(w);
        let key = ((n[0] * 40.0).round() as i32, (n[1] * 40.0).round() as i32, (n[2] * 40.0).round() as i32);
        let e = bins.entry(key).or_insert(([0.0; 3], 0.0));
        e.0 = [e.0[0] + w[0], e.0[1] + w[1], e.0[2] + w[2]];
        e.1 += area;
    }
    let mut cand: Vec<([f32; 3], f32)> = bins.into_values().collect();
    // alan eşitse yöne göre: aynı model her seferinde aynı yöne yatsın
    cand.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal)));
    cand.truncate(48);
    let mut dirs: Vec<[f32; 3]> = cand.iter().map(|c| normalize(c.0)).collect();
    dirs.extend([[0., 0., -1.], [0., 0., 1.], [1., 0., 0.], [-1., 0., 0.], [0., 1., 0.], [0., -1., 0.]]);
    let diag = {
        let s = m.aabb().size();
        len(s)
    };
    let tol = 0.02 + diag * 2e-4;
    use rayon::prelude::*;
    let score = |d: [f32; 3]| {
        // tabla düzlemi: d yönündeki en uç nokta
        let h = m.vertices.iter().map(|v| dot(*v, d)).fold(f32::NEG_INFINITY, f32::max);
        let lo = m.vertices.iter().map(|v| dot(*v, d)).fold(f32::INFINITY, f32::min);
        let mut contact = 0.0;
        for f in 0..m.faces.len() {
            let t = m.tri(f);
            if t.iter().all(|v| dot(*v, d) > h - tol) {
                let w = cross(crate::mesh::sub(t[1], t[0]), crate::mesh::sub(t[2], t[0]));
                if dot(normalize(w), d) > 0.996 {
                    contact += len(w) * 0.5;
                }
            }
        }
        // eşitlikte alçak duruş tercih edilir
        contact - (h - lo) * 1e-4
    };
    let all: Vec<(f32, [f32; 3])> = dirs.into_par_iter().map(|d| (score(d), d)).collect();
    let best = all.into_iter().fold((f32::NEG_INFINITY, [0., 0., -1.]), |b, x| if x.0 > b.0 { x } else { b });
    lay_flat_dir(m, best.1);
    best.0.max(0.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::io::tests::cube;
    use crate::stats::compute;

    fn close(a: [f32; 3], b: [f32; 3]) -> bool {
        (0..3).all(|i| (a[i] - b[i]).abs() < 1e-3)
    }

    #[test]
    fn place_and_rotate() {
        let mut m = cube();
        m.translate([5., 7., 3.]);
        place(&mut m);
        let b = m.aabb();
        assert!(close(b.center(), [0., 0., b.size()[2] / 2.]));
        assert!(b.min[2].abs() < 1e-6);
        let v0 = compute(&m).volume;
        rotate_deg(&mut m, [45., 0., 30.]);
        assert!(m.aabb().min[2].abs() < 1e-4, "tabladaki model tablada kalmalı");
        assert!((compute(&m).volume - v0).abs() < 1e-3);
    }

    #[test]
    fn scale_mirror_keep_volume_sign() {
        let mut m = cube();
        let v0 = compute(&m).volume;
        scale(&mut m, [2., 2., 2.]).unwrap();
        assert!((compute(&m).volume - v0 * 8.).abs() < 1e-3);
        mirror(&mut m, 0);
        let s = compute(&m);
        assert!(s.volume > 0.0 && s.flipped_edges == 0);
        assert!(scale(&mut m, [0., 1., 1.]).is_err());
    }

    #[test]
    fn lay_flat_and_auto_orient() {
        let mut m = cube();
        rotate_deg(&mut m, [30., 20., 0.]);
        // en geniş temas: küpün herhangi bir yüzü tam olarak tabana oturmalı
        let area = auto_orient(&mut m);
        let s = m.aabb().size();
        assert!(area > 0.0);
        assert!(m.aabb().min[2].abs() < 1e-4);
        let side = compute(&m).volume.cbrt() as f32;
        assert!((s[2] - side).abs() < 1e-3, "yükseklik {} kenar {}", s[2], side);
        // bir yüzü seçip yatır
        lay_flat_face(&mut m, 0).unwrap();
        let n = m.face_normal(0);
        assert!(n[2] < -0.999);
    }

    #[test]
    fn align_opposite() {
        let r = align([0., 0., 1.], [0., 0., -1.]);
        assert!(close(apply(r, [0., 0., 1.]), [0., 0., -1.]));
        let r = align([1., 2., 3.], [0., 0., -1.]);
        assert!(close(apply(r, normalize([1., 2., 3.])), [0., 0., -1.]));
    }
}
