//! Renk: tümünü boya, rengi kaldır, fırça, parça boyama. Renk köşe başınadır; keskin sınırlı modelde (3MF) yüz başına.

use super::refine::refine;
use crate::mesh::{cross, dot, len, sub, Mesh, Rgba, DEFAULT_COLOR};
use rayon::prelude::*;

/// En çok yüzde görülen renk; renksizse `None`
pub fn common(m: &Mesh) -> Option<Rgba> {
    if !m.has_colors() {
        return None;
    }
    let mut count = std::collections::HashMap::<Rgba, usize>::new();
    m.clone().to_face_colors().iter().for_each(|&c| *count.entry(c).or_default() += 1);
    count.into_iter().max_by_key(|x| x.1).map(|x| x.0)
}

pub fn fill(m: &mut Mesh, c: Rgba) {
    m.colors = Some(vec![c; m.vertices.len()]);
    m.face_colors = None;
}

pub fn clear(m: &mut Mesh) {
    m.colors = None;
    m.face_colors = None;
}

fn colors(m: &mut Mesh) -> &mut Vec<Rgba> {
    let n = m.vertices.len();
    m.colors.get_or_insert_with(|| vec![DEFAULT_COLOR; n])
}

/// Fırça darbesi: `points` çevresindeki `radius` mm içindeki köşeler boyanır. Boyanan köşe sayısı.
pub fn paint(m: &mut Mesh, points: &[[f32; 3]], radius: f32, c: Rgba) -> usize {
    let r = radius.max(1e-3);
    refine(m, points, r, 0.3);
    if m.face_colors.is_some() {
        return paint_faces(m, points, r, c);
    }
    let (lo, hi) = bounds(points, r);
    let hit: Vec<bool> = m
        .vertices
        .par_iter()
        .map(|v| {
            (0..3).all(|k| v[k] >= lo[k] && v[k] <= hi[k])
                && points.iter().any(|&p| {
                    let d = sub(*v, p);
                    dot(d, d) <= r * r
                })
        })
        .collect();
    let cols = colors(m);
    let mut n = 0;
    for (i, h) in hit.into_iter().enumerate() {
        if h {
            cols[i] = c;
            n += 1;
        }
    }
    n
}

/// Darbenin `r` kadar genişletilmiş kutusu
fn bounds(points: &[[f32; 3]], r: f32) -> ([f32; 3], [f32; 3]) {
    let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
    for p in points {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k] - r);
            hi[k] = hi[k].max(p[k] + r);
        }
    }
    (lo, hi)
}

/// Yüz renkli modelde: merkezi fırçanın içinde kalan ya da fırça noktasının üstünde olduğu yüzler boyanır.
fn paint_faces(m: &mut Mesh, points: &[[f32; 3]], r: f32, c: Rgba) -> usize {
    let (lo, hi) = bounds(points, r + 0.02);
    let hit = |t: [[f32; 3]; 3]| {
        if (0..3).any(|k| t.iter().all(|v| v[k] < lo[k]) || t.iter().all(|v| v[k] > hi[k])) {
            return false;
        }
        let g = [0, 1, 2].map(|i| (t[0][i] + t[1][i] + t[2][i]) / 3.0);
        let n = cross(sub(t[1], t[0]), sub(t[2], t[0]));
        let l = len(n);
        points.iter().any(|&p| {
            let d = sub(g, p);
            dot(d, d) <= r * r
                || l > 0.0
                    && (dot(sub(p, t[0]), n) / l).abs() < 1e-2
                    && (0..3).all(|k| dot(cross(sub(t[(k + 1) % 3], t[k]), sub(p, t[k])), n) >= -1e-4 * l * l)
        })
    };
    let sel: Vec<usize> = (0..m.faces.len()).into_par_iter().filter(|&f| hit(m.tri(f))).collect();
    let fc = m.to_face_colors();
    for &f in &sel {
        fc[f] = c;
    }
    sel.len()
}

/// `seeds` yüzlerinin alanları: komşu yüzle arasındaki açı `angle` dereceyi geçen kenarlarda durur.
/// Arayüzdeki vurguyla (scene.ts `regionOf`) aynı kural.
pub fn region(m: &Mesh, seeds: &[usize], angle: f32) -> Vec<bool> {
    let adj = crate::topo::neighbors(&m.faces);
    let limit = angle.clamp(0.1, 180.0).to_radians().cos();
    let n: Vec<[f32; 3]> = (0..m.faces.len()).map(|f| m.face_normal(f)).collect();
    let mut hit = vec![false; m.faces.len()];
    let mut stack: Vec<usize> = seeds.iter().copied().filter(|&s| s < hit.len()).collect();
    for &s in &stack {
        hit[s] = true;
    }
    while let Some(f) = stack.pop() {
        for &g in &adj[f] {
            if g == crate::topo::NONE {
                continue;
            }
            let g = g as usize;
            if !hit[g] && dot(n[f], n[g]) >= limit {
                hit[g] = true;
                stack.push(g);
            }
        }
    }
    hit
}

/// Sınırları kenarlarla belli alanları boyar. Renk yüz başına yazılır, komşu alana taşmaz.
pub fn fill_region(m: &mut Mesh, seeds: &[usize], angle: f32, c: Rgba) -> Result<usize, String> {
    if seeds.is_empty() || seeds.iter().any(|&s| s >= m.faces.len()) {
        return Err("Geçersiz alan".into());
    }
    let hit = region(m, seeds, angle);
    let mut n = 0;
    for (x, _) in m.to_face_colors().iter_mut().zip(&hit).filter(|x| *x.1) {
        *x = c;
        n += 1;
    }
    Ok(n)
}

/// Fırça, yalnız ilk noktanın bulunduğu alanın içinde boyar
pub fn paint_within(m: &mut Mesh, points: &[[f32; 3]], radius: f32, angle: f32, c: Rgba) -> usize {
    let Some(&p) = points.first() else { return 0 };
    let r = radius.max(1e-3);
    refine(m, points, r, 0.3);
    let d = |f: usize| super::refine::dist2(p, m.tri(f));
    let Some(seed) = (0..m.faces.len()).min_by(|&a, &b| d(a).total_cmp(&d(b))) else { return 0 };
    let area = region(m, &[seed], angle);
    let old = m.to_face_colors().clone();
    let n = paint_faces(m, points, r, c);
    for ((x, o), _) in m.to_face_colors().iter_mut().zip(old).zip(&area).filter(|x| !*x.1) {
        *x = o;
    }
    n
}

/// Seçilen yüzün bağlı olduğu parçanın tamamını boyar
pub fn fill_shell(m: &mut Mesh, face: usize, c: Rgba) -> Result<(), String> {
    let f = *m.faces.get(face).ok_or("Geçersiz yüz")?;
    let labels = crate::stats::shell_labels(m);
    let l = labels[f[0] as usize];
    if let Some(fc) = m.face_colors.as_mut() {
        for (f, x) in m.faces.iter().zip(fc) {
            if labels[f[0] as usize] == l {
                *x = c;
            }
        }
        return Ok(());
    }
    let cols = colors(m);
    for (i, &x) in labels.iter().enumerate() {
        if x == l {
            cols[i] = c;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::io::tests::cube;

    #[test]
    fn region_stops_at_edges() {
        let red = [255, 0, 0, 255];
        let mut m = cube();
        crate::ops::smooth::subdivide(&mut m, 10_000).unwrap();
        let up = |m: &Mesh, f: usize| m.face_normal(f)[2] > 0.9;
        let seed = (0..m.faces.len()).find(|&f| up(&m, f)).unwrap();
        // küpte yalnız tıklanan yüz; açı 90°'yi geçerse hepsi
        assert_eq!(fill_region(&mut m.clone(), &[seed], 91.0, red).unwrap(), 48);
        assert_eq!(fill_region(&mut m, &[seed], 30.0, red).unwrap(), 8);
        let painted = |m: &Mesh, f: usize| m.face_colors.as_ref().unwrap()[f] == red;
        assert!((0..m.faces.len()).all(|f| painted(&m, f) == up(&m, f)));
        // sınırlı fırça kenardan taşmaz
        let mut m = cube();
        assert!(paint_within(&mut m, &[[0.95, 0.5, 1.0]], 0.3, 30.0, red) > 0);
        assert!((0..m.faces.len()).any(|f| painted(&m, f)));
        assert!((0..m.faces.len()).all(|f| !painted(&m, f) || up(&m, f)));
        assert!(fill_region(&mut m, &[], 30.0, red).is_err());
    }

    #[test]
    fn face_colors_survive_edits() {
        use crate::ops::{cut, decimate, repair, smooth};
        let (red, blue) = ([255, 0, 0, 255], [0, 0, 255, 255]);
        let mut m = cube();
        m.face_colors = Some((0..12).map(|i| if i < 2 { red } else { blue }).collect());
        smooth::subdivide(&mut m, 10_000).unwrap();
        smooth::subdivide(&mut m, 10_000).unwrap();
        // alt yüz (z = 0) kırmızı, gerisi mavi kalmalı
        let check = |m: &Mesh, what: &str| {
            let fc = m.face_colors.as_ref().unwrap();
            assert_eq!(fc.len(), m.faces.len(), "{what}");
            for (i, c) in fc.iter().enumerate() {
                let down = m.tri(i).iter().all(|v| v[2].abs() < 1e-4);
                assert_eq!(*c, if down { red } else { blue }, "{what}");
            }
        };
        check(&m, "subdivide");
        check(&cut::cut(&m, 2, 0.4, cut::Keep::Below).unwrap(), "cut");
        let mut d = m.clone();
        decimate::decimate(&mut d, 40);
        check(&d, "decimate");
        let mut h = m.clone();
        let last = *h.faces.last().unwrap();
        h.retain_faces(|f| *f != last);
        assert_eq!(repair::auto_repair(&mut h).holes, 1);
        check(&h, "repair");
        assert!(paint(&mut m, &[[0.5, 0.5, 1.0]], 0.2, red) > 0);
        assert!(m.face_colors.as_ref().unwrap().iter().filter(|c| **c == red).count() > 32);
        fill_shell(&mut m, 0, blue).unwrap();
        assert!(m.face_colors.as_ref().unwrap().iter().all(|c| *c == blue));
    }

    #[test]
    fn brush_refines_large_faces() {
        let red = [255, 0, 0, 255];
        for by_face in [false, true] {
            let mut m = cube();
            if by_face {
                m.face_colors = Some(vec![[0, 0, 255, 255]; 12]);
            }
            let before = crate::stats::compute(&m);
            assert!(paint(&mut m, &[[0.5, 0.5, 1.0], [0.55, 0.5, 1.0]], 0.2, red) > 0);
            let s = crate::stats::compute(&m);
            assert!(s.watertight && s.flipped_edges == 0 && s.degenerate_faces == 0);
            assert!((s.volume - before.volume).abs() < 1e-4 && (s.area - before.area).abs() < 1e-3);
            assert!(m.faces.len() < 3000, "{}", m.faces.len());
            // boyalı alan daire kadar olmalı ve yalnız üst yüzde kalmalı
            let mut area = 0.0;
            for (i, f) in m.faces.iter().enumerate() {
                let on = match (&m.face_colors, &m.colors) {
                    (Some(c), _) => c[i] == red,
                    (_, Some(c)) => f.iter().all(|&v| c[v as usize] == red),
                    _ => false,
                };
                if on {
                    let t = m.tri(i);
                    assert!(t.iter().all(|v| (v[2] - 1.0).abs() < 1e-5));
                    area += len(cross(sub(t[1], t[0]), sub(t[2], t[0]))) / 2.0;
                }
            }
            assert!((0.09..0.18).contains(&area), "{area}");
        }
    }

    #[test]
    fn brush_and_shell() {
        let mut m = cube();
        let v0 = m.vertices[0];
        assert!(paint(&mut m, &[v0], 0.01, [255, 0, 0, 255]) >= 1);
        let c = m.colors.as_ref().unwrap();
        assert_eq!(c[0], [255, 0, 0, 255]);
        assert_eq!(c[1], DEFAULT_COLOR);
        fill_shell(&mut m, 3, [0, 0, 255, 255]).unwrap();
        assert!(m.colors.as_ref().unwrap().iter().all(|c| *c == [0, 0, 255, 255]));
        clear(&mut m);
        assert!(m.colors.is_none());
    }
}
