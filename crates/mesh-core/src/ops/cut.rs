//! Eksene dik düzlemle kesme. Kesit kapatılır (delikli kesitler dahil), iki parça ayrı ya da yan yana döner.

use super::triangulate::{add_interior_points, basis_from, delaunay, point_in_poly, project, signed_area, triangulate, P2};
use super::{append, boundary_loops, transform};
use crate::mesh::{len, Mesh};
use crate::stats::edge_key;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Serialize, Debug, Clone, Copy, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub enum Keep {
    Below,
    Above,
    /// iki parça: üst parça kesit yüzü aşağı gelecek şekilde çevrilip yanına konur
    Both,
}

/// `axis` (0 X, 1 Y, 2 Z) ekseninde `pos` mm konumundan keser
pub fn cut(m: &Mesh, axis: usize, pos: f32, keep: Keep) -> Result<Mesh, String> {
    let axis = axis.min(2);
    let nv0 = m.vertices.len() as u32;
    // düzlem bir köşeden geçerse aynı noktada çift kesişim oluşur: düzlemi köşelerden biraz uzaklaştır
    let bb = m.aabb();
    let eps = (bb.size().iter().fold(0.0f32, |a, &x| a.max(x)) * 1e-5).max(1e-4);
    let mut pos = pos;
    for _ in 0..8 {
        if !m.vertices.iter().any(|v| (v[axis] - pos).abs() < eps) {
            break;
        }
        pos += eps * 1.7;
    }
    // düzlemdeki köşe "üstte" sayılır: her üçgen ya bölünür ya bir tarafta kalır
    let below: Vec<bool> = m.vertices.iter().map(|v| v[axis] - pos < 0.0).collect();
    let mut verts = m.vertices.clone();
    let mut cols = m.colors.clone();
    let mut inter: HashMap<(u32, u32), u32> = HashMap::new();
    let mut lo: Vec<[u32; 3]> = Vec::new();
    let mut hi: Vec<[u32; 3]> = Vec::new();
    let mut ip = |a: u32, b: u32, verts: &mut Vec<[f32; 3]>, cols: &mut Option<Vec<[u8; 4]>>| -> u32 {
        *inter.entry(edge_key(a, b)).or_insert_with(|| {
            let (p, q) = (m.vertices[a as usize], m.vertices[b as usize]);
            let t = ((pos - p[axis]) / (q[axis] - p[axis])).clamp(0.0, 1.0);
            let mut x = [p[0] + (q[0] - p[0]) * t, p[1] + (q[1] - p[1]) * t, p[2] + (q[2] - p[2]) * t];
            x[axis] = pos;
            verts.push(x);
            if let Some(c) = cols.as_mut() {
                let (ca, cb) = (c[a as usize], c[b as usize]);
                c.push([0, 1, 2, 3].map(|i| (ca[i] as f32 + (cb[i] as f32 - ca[i] as f32) * t).round() as u8));
            }
            (verts.len() - 1) as u32
        })
    };
    // yüz rengi: her parçanın yüzlerinin geldiği yüz; kapak en uzun kesit kenarının rengini alır
    let (mut lo_src, mut hi_src): (Vec<usize>, Vec<usize>) = Default::default();
    let mut rim: HashMap<crate::mesh::Rgba, f32> = HashMap::new();
    for (fi, f) in m.faces.iter().enumerate() {
        let b = f.map(|i| below[i as usize]);
        let nb = b.iter().filter(|&&x| x).count();
        if nb == 3 {
            lo.push(*f);
            lo_src.push(fi);
            continue;
        }
        if nb == 0 {
            hi.push(*f);
            hi_src.push(fi);
            continue;
        }
        // tek kalan köşe önde olacak şekilde döndür (sarım korunur)
        let lone_below = nb == 1;
        let k = (0..3).find(|&k| b[k] == lone_below).unwrap();
        let (l, x, y) = (f[k], f[(k + 1) % 3], f[(k + 2) % 3]);
        let p = ip(l, x, &mut verts, &mut cols);
        let q = ip(l, y, &mut verts, &mut cols);
        let (lone, rest) = if lone_below { (&mut lo, &mut hi) } else { (&mut hi, &mut lo) };
        lone.push([l, p, q]);
        rest.push([p, x, y]);
        rest.push([p, y, q]);
        let (n_lo, n_hi) = if lone_below { (1, 2) } else { (2, 1) };
        lo_src.extend(std::iter::repeat_n(fi, n_lo));
        hi_src.extend(std::iter::repeat_n(fi, n_hi));
        if let Some(c) = &m.face_colors {
            *rim.entry(c[fi]).or_default() += len(crate::mesh::sub(verts[p as usize], verts[q as usize]));
        }
    }
    if lo.is_empty() || hi.is_empty() {
        return Err("Kesme düzlemi modeli kesmiyor".into());
    }
    // kapak: alt parçanın yalnız kesit köşelerinden oluşan sınır döngüleri
    let mut n = [0.0f64; 3];
    n[axis] = 1.0;
    let (u, v, _) = basis_from(n);
    let loops: Vec<Vec<u32>> = boundary_loops(&lo)
        .into_iter()
        .filter(|l| l.iter().all(|&i| i >= nv0))
        .map(|l| l.into_iter().rev().collect())
        .collect();
    let polys: Vec<Vec<P2>> = loops.iter().map(|l| l.iter().map(|&i| project(verts[i as usize], u, v)).collect()).collect();
    // iç içelik: çift derinlik dış sınır, tek derinlik delik (en yakın kapsayanın)
    let contains = |a: usize, b: usize| a != b && point_in_poly(polys[b][0], &polys[a]);
    let depth: Vec<usize> = (0..polys.len()).map(|i| (0..polys.len()).filter(|&j| contains(j, i)).count()).collect();
    let mut caps: Vec<[u32; 3]> = Vec::new();
    for o in (0..polys.len()).filter(|&i| depth[i] % 2 == 0) {
        let holes: Vec<usize> = (0..polys.len()).filter(|&h| depth[h] == depth[o] + 1 && contains(o, h)).collect();
        let mut ids: Vec<u32> = loops[o].clone();
        let mut outer = polys[o].clone();
        // içi dışına dönmüş gövdede kapak da duvarla aynı yöne bakar
        let back = signed_area(&outer) < 0.0;
        if back {
            outer.reverse();
            ids.reverse();
        }
        let mut hp = Vec::new();
        for &h in &holes {
            let mut p = polys[h].clone();
            let mut hi_ids = loops[h].clone();
            if signed_area(&p) > 0.0 {
                p.reverse();
                hi_ids.reverse();
            }
            ids.extend(hi_ids);
            hp.push(p);
        }
        let whole = outer.len() + hp.iter().map(|h| h.len() + 2).sum::<usize>() - 2;
        let found = triangulate(&outer, &hp).filter(|t| t.len() == whole);
        let clean = found.is_some();
        let mut tris = found.unwrap_or_else(|| {
            // kendini kesen taramada kesit çizgisi de kendine değer: köprülerle tek çizgi yapılıp öyle kapatılır
            let at: Vec<[f32; 3]> = ids.iter().map(|&i| verts[i as usize]).collect();
            super::cap::span(&at, &bridge(&at, outer.len(), &hp.iter().map(Vec::len).collect::<Vec<_>>()))
        });
        let mut pts = outer;
        pts.extend(hp.into_iter().flatten());
        // çok renkli kesit: içe noktalar eklenir, renkler kapağa çizgi çizgi değil yumuşak yayılır
        let mixed = clean && cols.as_ref().is_some_and(|c| ids.iter().any(|&i| c[i as usize] != c[ids[0] as usize]));
        let border = pts.len();
        if mixed {
            add_interior_points(&mut pts, &mut tris, 1200);
        }
        if clean {
            delaunay(&pts, &mut tris);
        }
        for q in &pts[border..] {
            let mut x = [0, 1, 2].map(|i| (u[i] * q[0] + v[i] * q[1]) as f32);
            x[axis] = pos;
            if let Some(c) = cols.as_mut() {
                // sınır renklerinin uzaklıkla ağırlıklı ortalaması
                let (mut acc, mut sum) = ([0.0f64; 4], 0.0);
                for (p, &id) in pts[..border].iter().zip(&ids) {
                    let w = 1.0 / ((p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2)).max(1e-12);
                    sum += w;
                    for (a, &k) in acc.iter_mut().zip(&c[id as usize]) {
                        *a += w * k as f64;
                    }
                }
                c.push(acc.map(|a| (a / sum).round() as u8));
            }
            ids.push(verts.len() as u32);
            verts.push(x);
        }
        caps.extend(tris.into_iter().map(|t| if back { [ids[t[0]], ids[t[2]], ids[t[1]]] } else { [ids[t[0]], ids[t[1]], ids[t[2]]] }));
    }
    let cap_color = rim.into_iter().max_by(|a, b| a.1.total_cmp(&b.1).then(a.0.cmp(&b.0))).map_or(crate::mesh::DEFAULT_COLOR, |x| x.0);
    let make = |faces: Vec<[u32; 3]>, src: &[usize]| {
        let face_colors = m.face_colors.as_ref().map(|c| {
            let mut v: Vec<_> = src.iter().map(|&i| c[i]).collect();
            v.resize(faces.len(), cap_color);
            v
        });
        let mut p = Mesh { vertices: verts.clone(), faces, colors: cols.clone(), face_colors, normals: None };
        p.compact();
        p
    };
    let mut lower_f = lo;
    lower_f.extend(caps.iter().copied());
    let mut upper_f = hi;
    upper_f.extend(caps.iter().map(|t| [t[0], t[2], t[1]]));
    Ok(match keep {
        Keep::Below => make(lower_f, &lo_src),
        Keep::Above => make(upper_f, &hi_src),
        Keep::Both => side_by_side(make(lower_f, &lo_src), make(upper_f, &hi_src), n.map(|x| x as f32)),
    })
}

/// Dış çizgiyi (ilk `outer` nokta) ve ardındaki delikleri en yakın köşelerinden bağlayıp tek çizgi yapar
fn bridge(p: &[[f32; 3]], outer: usize, holes: &[usize]) -> Vec<usize> {
    let d = |a: usize, b: usize| {
        let x = crate::mesh::sub(p[a], p[b]);
        crate::mesh::dot(x, x)
    };
    let mut seq: Vec<usize> = (0..outer).collect();
    let mut from = outer;
    let mut left: Vec<std::ops::Range<usize>> = holes.iter().map(|&n| (from..from + n, from += n).0).collect();
    while !left.is_empty() {
        let (_, s, h, k) = left
            .iter()
            .enumerate()
            .flat_map(|(k, r)| r.clone().map(move |h| (k, h)))
            .map(|(k, h)| {
                let s = (0..seq.len()).min_by(|&a, &b| d(seq[a], h).total_cmp(&d(seq[b], h))).unwrap();
                (d(seq[s], h), s, h, k)
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .unwrap();
        let r = left.swap_remove(k);
        let ring: Vec<usize> = (h..r.end).chain(r.start..=h).chain([seq[s]]).collect();
        seq.splice(s + 1..s + 1, ring);
    }
    seq
}

fn side_by_side(a: Mesh, b: Mesh, n: [f32; 3]) -> Mesh {
    side_by_side_up(a, b, n, (false, false))
}

/// Alt (`a`) ve üst (`b`) parçayı kesit yüzleri tablaya gelecek şekilde yan yana koyar; `n` alttan üste bakar.
/// `up`: o parçanın kesit yüzü yukarı baksın (üstünde pin var). Yukarı bakan kesit zaten düzgünse çevrilmez.
pub(crate) fn side_by_side_up(mut a: Mesh, mut b: Mesh, n: [f32; 3], up: (bool, bool)) -> Mesh {
    for (m, s, up) in [(&mut a, n, up.0), (&mut b, n.map(|x| -x), up.1)] {
        if s[2] > 0.999 {
            transform::drop_to_plate(m);
        } else {
            transform::lay_flat_dir(m, if up { s.map(|x| -x) } else { s });
        }
    }
    let (ba, bb) = (a.aabb(), b.aabb());
    let gap = 5.0 + 0.05 * ba.size()[0].max(bb.size()[0]);
    b.translate([ba.max[0] + gap - bb.min[0], ba.center()[1] - bb.center()[1], 0.0]);
    append(&mut a, &b);
    a
}

/// Eğik düzlemle keser: düzlem `normal · p = offset`, "üst" normalin baktığı taraf.
/// Model normal Z'ye gelecek şekilde çevrilir, kesilir, geri çevrilir.
pub fn cut_plane(m: &Mesh, normal: [f32; 3], offset: f32, keep: Keep) -> Result<Mesh, String> {
    let l = len(normal);
    if !l.is_finite() || l < 1e-6 || !offset.is_finite() {
        return Err("Geçersiz kesme düzlemi".into());
    }
    let (n, offset) = (normal.map(|x| x / l), offset / l);
    if let Some(axis) = (0..3).find(|&i| n[i] > 0.999_999) {
        return cut(m, axis, offset, keep);
    }
    let r = transform::align(n, [0., 0., 1.]);
    let back = [0, 1, 2].map(|i| [r[0][i], r[1][i], r[2][i]]);
    let mut t = m.clone();
    t.transform(r, [0.0; 3]);
    let part = |k: Keep| {
        cut(&t, 2, offset, k).map(|mut p| {
            p.transform(back, [0.0; 3]);
            p
        })
    };
    match keep {
        Keep::Both => Ok(side_by_side(part(Keep::Below)?, part(Keep::Above)?, n)),
        k => part(k),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::io::tests::cube;
    use crate::stats::compute;

    #[test]
    fn cube_cut_closed() {
        let m = cube();
        let b = m.aabb();
        let z = b.min[2] + b.size()[2] * 0.3;
        let v = compute(&m).volume;
        let lo = cut(&m, 2, z, Keep::Below).unwrap();
        let hi = cut(&m, 2, z, Keep::Above).unwrap();
        let (sl, sh) = (compute(&lo), compute(&hi));
        assert!(sl.watertight && sh.watertight, "{sl:?} {sh:?}");
        assert!((sl.volume + sh.volume - v).abs() < 1e-3);
        assert!((sl.volume - v * 0.3).abs() < 1e-3);
        let both = cut(&m, 2, z, Keep::Both).unwrap();
        let s = compute(&both);
        assert_eq!(s.shells, 2);
        assert!(both.aabb().min[2].abs() < 1e-4);
        assert!(cut(&m, 2, b.max[2] + 1.0, Keep::Below).is_err());
    }

    #[test]
    fn tilted_plane() {
        let m = cube();
        let (v, c) = (compute(&m).volume, m.aabb().center());
        let n = [0.3f32, -0.5, 0.8];
        let d = n[0] * c[0] + n[1] * c[1] + n[2] * c[2];
        // merkezden geçen düzlem küpü iki eşit parçaya böler
        for k in [Keep::Below, Keep::Above] {
            let s = compute(&cut_plane(&m, n, d, k).unwrap());
            assert!(s.watertight, "{s:?}");
            assert!((s.volume - v * 0.5).abs() < v * 1e-3, "{} {}", s.volume, v);
        }
        let lo = cut_plane(&m, n, d, Keep::Below).unwrap();
        assert!(lo.vertices.iter().all(|p| n[0] * p[0] + n[1] * p[1] + n[2] * p[2] - d < 1e-3));
        let both = cut_plane(&m, n, d, Keep::Both).unwrap();
        let s = compute(&both);
        assert_eq!(s.shells, 2);
        assert!(s.watertight && both.aabb().min[2].abs() < 1e-3);
        assert!(cut_plane(&m, [0.0; 3], 0.0, Keep::Both).is_err());
    }

    #[test]
    fn ring_section_has_hole() {
        // küpten küp çıkarılmış kalın çerçeve yerine: iki iç içe küp (dış + ters çevrilmiş iç)
        let mut m = cube();
        crate::ops::transform::scale(&mut m, [3., 3., 1.]).unwrap();
        let mut inner = cube();
        let c0 = m.aabb().center();
        let c1 = inner.aabb().center();
        inner.translate([c0[0] - c1[0], c0[1] - c1[1], 0.0]);
        crate::ops::transform::scale(&mut inner, [1.0, 1.0, 1.2]).unwrap();
        let c2 = inner.aabb().center();
        inner.translate([0.0, 0.0, c0[2] - c2[2]]);
        crate::ops::repair::flip_all(&mut inner);
        append(&mut m, &inner);
        let v = compute(&m).volume;
        let z = m.aabb().center()[2];
        let lo = cut(&m, 2, z, Keep::Below).unwrap();
        let s = compute(&lo);
        assert!(s.watertight, "{s:?}");
        assert!((s.volume - v * 0.5).abs() < 1e-2, "{} {}", s.volume, v);
    }

    #[test]
    fn plane_through_vertices() {
        // torus: tam ortadaki kesit köşe halkasından geçer
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../samples/torus_renkli.ply");
        let Ok(m) = crate::io::load(std::path::Path::new(path)) else { return };
        let z = m.aabb().center()[2];
        for keep in [Keep::Below, Keep::Above, Keep::Both] {
            let r = cut(&m, 2, z, keep).unwrap();
            assert!(compute(&r).watertight, "{keep:?}");
            assert_eq!(r.colors.as_ref().map(|c| c.len()), m.colors.as_ref().map(|_| r.vertices.len()));
        }
        let x = cut(&m, 0, m.aabb().center()[0], Keep::Both).unwrap();
        assert!(compute(&x).watertight);
    }

    /// Gerçek taramada iç içe geçen yüzeyin kesiti kendine değer: kulak kesme çözemez, yine de kapanmalı
    #[test]
    fn crossing_section_still_closes() {
        // sekiz biçimli (kendini kesen) çizgiden dik prizma
        let ring = [[0.0, 0.0], [10.0, 10.0], [10.0, 0.0], [0.0, 10.0]];
        let mut v: Vec<[f32; 3]> = Vec::new();
        for z in [0.0, 10.0] {
            v.extend(ring.iter().map(|p| [p[0], p[1], z]));
        }
        let mut f = vec![[0, 2, 1], [0, 3, 2], [4, 5, 6], [4, 6, 7]];
        for i in 0..4u32 {
            let j = (i + 1) % 4;
            f.extend([[i, j, j + 4], [i, j + 4, i + 4]]);
        }
        let m = Mesh::new(v, f);
        for keep in [Keep::Above, Keep::Below, Keep::Both] {
            let s = crate::stats::compute(&cut(&m, 2, 5.0, keep).unwrap());
            assert_eq!((s.open_edges, s.non_manifold_edges, s.flipped_edges), (0, 0, 0));
        }
    }

    #[test]
    fn bridge_joins_every_hole() {
        let p: Vec<[f32; 3]> = [[0., 0.], [9., 0.], [9., 9.], [0., 9.], [2., 2.], [2., 3.], [3., 2.], [6., 6.], [6., 7.], [7., 6.]].iter().map(|q: &[f32; 2]| [q[0], q[1], 0.0]).collect();
        let t = crate::ops::cap::span(&p, &bridge(&p, 4, &[3, 3]));
        let area: f32 = t.iter().map(|t| len(crate::mesh::cross(crate::mesh::sub(p[t[1]], p[t[0]]), crate::mesh::sub(p[t[2]], p[t[0]]))) * 0.5).sum();
        assert!((area - 80.0).abs() < 1e-3, "{area}");
    }
}
