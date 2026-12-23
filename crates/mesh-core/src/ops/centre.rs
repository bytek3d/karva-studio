//! Merkezler: açık yuvarlağın, dikdörtgenin (delik, cep, yuva ağzı) ve düz yüzün ortası.
//! Yer seçen bütün araçlar aynı listeyi kullanır; liste model başına bir kez çıkarılır.

use super::boundary_loops;
use super::rough;
use super::round::{self, Round};
use super::triangulate::{basis_from, point_in_poly, project, signed_area, P2};
use crate::mesh::{dot, len, normalize, sub, Mesh};
use crate::topo::{neighbors, Surface};
use serde::Serialize;

type P3 = [f32; 3];
const NONE: u32 = u32::MAX;

#[derive(Serialize, Clone, Copy, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub enum Shape {
    Round,
    Rect,
    Other,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Centre {
    pub at: P3,
    /// dışarı bakan yön
    pub normal: P3,
    pub shape: Shape,
    /// en ve boy; yuvarlakta ikisi de çap
    pub size: [f32; 2],
    /// açıklık (delik ağzı); değilse dolu yüzün ortası
    pub open: bool,
    /// açıklığın merkezinden dibe uzaklık; altı boşsa yok
    pub depth: Option<f32>,
    /// açıklıkta duvarın, yüzde yüzün kendisinin bir üçgeni
    pub face: u32,
    pub outline: Vec<P3>,
    /// duvarı pürüzlü delik; `size` içinden geçen en büyük dairedir
    pub rough: bool,
}

/// Çizginin biçimi, ortası ve ölçüsü
fn shape_of(p: &[P2]) -> Option<(Shape, P2, [f64; 2])> {
    let area = signed_area(p);
    if p.len() < 3 || area.abs() < 1e-9 {
        return None;
    }
    // sayılar küçük kalsın diye ilk köşeye göre
    let (mut cx, mut cy) = (0.0, 0.0);
    let q: Vec<P2> = p.iter().map(|a| [a[0] - p[0][0], a[1] - p[0][1]]).collect();
    for i in 0..q.len() {
        let (a, b) = (q[i], q[(i + 1) % q.len()]);
        let k = a[0] * b[1] - a[1] * b[0];
        cx += (a[0] + b[0]) * k;
        cy += (a[1] + b[1]) * k;
    }
    let c = [cx / (6.0 * area) + p[0][0], cy / (6.0 * area) + p[0][1]];
    let far = p.iter().map(|a| (a[0] - c[0]).hypot(a[1] - c[1]));
    let (lo, hi) = far.fold((f64::MAX, 0.0f64), |(l, h), d| (l.min(d), h.max(d)));
    if p.len() >= 8 && lo > 0.92 * hi && area.abs() > 0.89 * std::f64::consts::PI * hi * hi {
        return Some((Shape::Round, c, [2.0 * hi, 2.0 * hi]));
    }
    // uzun kenarlardan birine oturan en küçük kutu
    let edge = |i: usize| {
        let (a, b) = (p[i], p[(i + 1) % p.len()]);
        [b[0] - a[0], b[1] - a[1]]
    };
    let round: f64 = (0..p.len()).map(|i| edge(i)[0].hypot(edge(i)[1])).sum();
    let mut best: Option<(f64, P2, [f64; 2])> = None;
    for i in 0..p.len() {
        let e = edge(i);
        let l = e[0].hypot(e[1]);
        if l < 0.04 * round {
            continue;
        }
        let d = [e[0] / l, e[1] / l];
        let (mut a, mut b) = ([f64::MAX; 2], [f64::MIN; 2]);
        for x in p {
            let y = [x[0] * d[0] + x[1] * d[1], x[1] * d[0] - x[0] * d[1]];
            for k in 0..2 {
                a[k] = a[k].min(y[k]);
                b[k] = b[k].max(y[k]);
            }
        }
        let s = [b[0] - a[0], b[1] - a[1]];
        if best.is_none_or(|x| s[0] * s[1] < x.0) {
            let m = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
            best = Some((s[0] * s[1], [m[0] * d[0] - m[1] * d[1], m[0] * d[1] + m[1] * d[0]], s));
        }
    }
    let (full, mid, size) = best?;
    let off = (mid[0] - c[0]).hypot(mid[1] - c[1]);
    if area.abs() > 0.9 * full && off < 0.02 * size[0].max(size[1]) {
        return Some((Shape::Rect, mid, size));
    }
    // iki ucu yuvarlak kanal gibi simetrik olanın ortası kutununkiyle aynıdır
    let c = if off < 0.02 * size[0].max(size[1]) { mid } else { c };
    point_in_poly(c, p).then_some((Shape::Other, c, size))
}

/// Modeldeki açıklıkların ve düz yüzlerin merkezleri; en çok `max` tane
pub fn centres(m: &Mesh, max: usize) -> Vec<Centre> {
    let whole = rough::outward(m);
    let m: &Mesh = &whole;
    let nb = neighbors(&m.faces);
    let far = len(m.aabb().size()) * 1e-5 + 0.002;
    let n: Vec<P3> = (0..m.faces.len()).map(|f| m.face_normal(f)).collect();
    // düz bölgeler
    let mut label = vec![NONE; m.faces.len()];
    let mut parts: Vec<Vec<u32>> = Vec::new();
    for s in 0..m.faces.len() {
        if label[s] != NONE || len(n[s]) < 0.5 {
            continue;
        }
        let id = parts.len() as u32;
        let p = m.tri(s)[0];
        label[s] = id;
        let mut list = vec![s as u32];
        let mut i = 0;
        while i < list.len() {
            for &g in &nb[list[i] as usize] {
                let k = g as usize;
                // yozlaşmış üçgenin yönü belli değildir, düzlemdeyse bölgeye girer
                if k < label.len() && label[k] == NONE && (len(n[k]) < 0.5 || dot(n[k], n[s]) > 0.9998) && m.tri(k).iter().all(|&q| dot(sub(q, p), n[s]).abs() < far) {
                    label[k] = id;
                    list.push(g);
                }
            }
            i += 1;
        }
        parts.push(list);
    }
    let area = |l: &[u32]| -> f32 { l.iter().map(|&f| { let t = m.tri(f as usize); len(crate::mesh::cross(sub(t[1], t[0]), sub(t[2], t[0]))) / 2.0 }).sum() };

    let mut out: Vec<Centre> = Vec::new();
    let mut across: std::collections::HashMap<(u32, u32), (u32, u32)> = Default::default();
    for (id, list) in parts.iter().enumerate().filter(|x| x.1.len() > 1) {
        let normal = n[list[0] as usize];
        let (u, v, _) = basis_from(normal.map(f64::from));
        let o = m.tri(list[0] as usize)[0];
        let tris: Vec<[u32; 3]> = list.iter().map(|&f| m.faces[f as usize]).collect();
        across.clear();
        for &f in list {
            for k in 0..3 {
                let g = nb[f as usize][k];
                if (g as usize) >= label.len() || label[g as usize] != id as u32 {
                    let t = m.faces[f as usize];
                    across.insert((t[k], t[(k + 1) % 3]), (g, f));
                }
            }
        }
        let loops: Vec<(Vec<u32>, Vec<P2>)> = boundary_loops(&tris).into_iter().map(|l| {
                let p = l.iter().map(|&i| project(sub(m.vertices[i as usize], o), u, v)).collect();
                (l, p)
            }).collect();
        let Some(outer) = (0..loops.len()).max_by(|&a, &b| signed_area(&loops[a].1).abs().total_cmp(&signed_area(&loops[b].1).abs())) else { continue };
        for (i, (l, p)) in loops.iter().enumerate() {
            let open = i != outer;
            // çizginin öbür yanındaki yüzler
            let side: Vec<(u32, u32)> = (0..l.len()).filter_map(|k| across.get(&(l[k], l[(k + 1) % l.len()])).copied()).collect();
            let Some((shape, c, size)) = shape_of(p) else { continue };
            if size[0].min(size[1]) < 0.3 {
                continue;
            }
            if open {
                // duvar içeri mi iniyor (delik), dışarı mı çıkıyor (üstünde duran parça)
                let rise: f32 = side.iter().filter(|s| (s.0 as usize) < label.len()).map(|s| m.tri(s.0 as usize).iter().map(|&q| dot(sub(q, o), normal)).sum::<f32>()).sum();
                if rise > 0.0 {
                    continue;
                }
            } else {
                // silindirin dar düz şeritleri yüz sayılmaz
                let own = area(list);
                if shape == Shape::Other || side.iter().any(|s| (s.0 as usize) < label.len() && dot(n[s.0 as usize], normal) > 0.8 && label[s.0 as usize] != NONE && area(&parts[label[s.0 as usize] as usize]) > 0.4 * own) {
                    continue;
                }
            }
            let at = [0, 1, 2].map(|k| o[k] + (c[0] * u[k] + c[1] * v[k]) as f32);
            let face = side.first().map_or(list[0], |s| if open && (s.0 as usize) < label.len() { s.0 } else { s.1 });
            out.push(Centre { at, normal, shape, size: size.map(|x| x as f32), open, depth: None, face, outline: l.iter().map(|&i| m.vertices[i as usize]).collect(), rough: false });
        }
    }
    let near = Surface::new(m);
    let down = |at: P3, n: P3| Some(near.enter([0, 1, 2].map(|k| at[k] - n[k] * 0.01), n.map(|x| -x))).filter(|d| d.is_finite());
    for c in out.iter_mut().filter(|c| c.open) {
        c.depth = down(c.at, c.normal);
    }
    // ağzı düz olmayan delikler (boruya yandan açılmış gibi)
    if m.faces.len() < 1_000_000 {
        for r in round::all(m, 200).into_iter().filter(|r| r.hole) {
            for s in [-1.0f32, 1.0] {
                let normal = r.axis.map(|x| x * s);
                let at = [0, 1, 2].map(|k| r.center[k] + normal[k] * r.length / 2.0);
                let shut = near.enter(r.center, normal) < r.length / 2.0 + r.radius * 1.2;
                let known = out.iter().any(|c| {
                    let d = sub(c.at, at);
                    let h = dot(d, normal);
                    c.open && dot(c.normal, normal) > 0.999 && h > -r.radius && h < 1.5 * r.radius && len([0, 1, 2].map(|k| d[k] - normal[k] * h)) < 0.05 * r.radius + 0.05
                });
                if !shut && !known {
                    let (u, v, _) = basis_from(normal.map(f64::from));
                    let outline = (0..48).map(|i| {
                            let (y, x) = (i as f64 * std::f64::consts::TAU / 48.0).sin_cos();
                            [0, 1, 2].map(|k| at[k] + r.radius * (x * u[k] + y * v[k]) as f32)
                        }).collect();
                    out.push(Centre { at, normal, shape: Shape::Round, size: [2.0 * r.radius; 2], open: true, depth: down(at, normal), face: r.faces[0], outline, rough: false });
                }
            }
        }
    }
    // kenarı ve duvarı bozuk delikler (tarama, elle oyulmuş)
    for b in rough::all(m, &near) {
        for (at, normal, wide) in b.mouths() {
            let known = out.iter().any(|c| {
                let d = sub(c.at, at);
                let h = dot(d, normal);
                c.open && dot(c.normal, normal) > 0.9 && h.abs() < 3.0 * wide && len([0, 1, 2].map(|k| d[k] - normal[k] * h)) < 0.5 * c.size[0].max(c.size[1]).max(b.clear)
            });
            if known {
                continue;
            }
            let (u, v, _) = basis_from(normal.map(f64::from));
            let outline = (0..48).map(|i| {
                    let (y, x) = (i as f64 * std::f64::consts::TAU / 48.0).sin_cos();
                    [0, 1, 2].map(|k| at[k] + wide * (x * u[k] + y * v[k]) as f32)
                }).collect();
            out.push(Centre { at, normal, shape: Shape::Round, size: [2.0 * b.clear; 2], open: true, depth: b.depth(), face: b.face, outline, rough: true });
        }
    }
    // çok fazlaysa açıklıklar ve büyükler kalır
    out.sort_by(|a, b| b.open.cmp(&a.open).then((b.size[0] * b.size[1]).total_cmp(&(a.size[0] * a.size[1]))));
    out.truncate(max);
    out
}

/// Ağzının ortası `p`de olan, `n`in tersine inen delik ve dibinin `p`den uzaklığı
pub fn bore(m: &Mesh, p: P3, n: P3) -> Option<(Round, f32)> {
    let n = normalize(n);
    let mut seeds: Vec<(f32, usize)> = (0..m.faces.len()).filter_map(|f| {
            let k = m.face_normal(f);
            let t = m.tri(f);
            let d = [0, 1, 2].map(|i| (t[0][i] + t[1][i] + t[2][i]) / 3.0 - p[i]);
            let h = dot(d, n);
            let out = [0, 1, 2].map(|i| d[i] - n[i] * h);
            let r = len(out);
            // duvar eksene bakar
            (len(k) > 0.5 && dot(k, n).abs() < 0.03 && r > 0.05 && dot(k, out) < -0.95 * r && -h > -r).then_some((-h + r, f))
        }).collect();
    seeds.sort_by(|a, b| a.0.total_cmp(&b.0));
    for (_, f) in seeds.into_iter().take(12) {
        let Some(r) = round::find(m, f) else { continue };
        let d = sub(r.center, p);
        let h = dot(d, n);
        if r.hole && r.full() && dot(r.axis, n).abs() > 0.999 && len([0, 1, 2].map(|i| d[i] - n[i] * h)) < 0.03 * r.radius + 0.03 && -h - r.length / 2.0 < 2.0 * r.radius + 1.0 {
            let end = r.length / 2.0 - h;
            return Some((r, end));
        }
    }
    None
}

/// Ağzının ortası `p`de olan yuvarlak deliği doldurur: duvarı (kör delikte tabanı da) silinir, ağızları düz kapanır
pub fn fill(m: &mut Mesh, p: P3, n: P3) -> Result<(), String> {
    let Some((r, _)) = bore(m, p, n) else { return rough::fill(m, p, n) };
    let nb = neighbors(&m.faces);
    let mut del = vec![false; m.faces.len()];
    r.faces.iter().for_each(|&f| del[f as usize] = true);
    let inside = |f: usize| m.tri(f).iter().all(|&q| {
            let d = sub(q, r.center);
            let h = dot(d, r.axis);
            len([0, 1, 2].map(|i| d[i] - r.axis[i] * h)) < r.radius * 1.03 + 0.01
        });
    // duvara değen ve bütünüyle deliğin içinde kalan yüzey tabandır
    for &f in &r.faces {
        for &s in &nb[f as usize] {
            if (s as usize) >= del.len() || del[s as usize] || !inside(s as usize) {
                continue;
            }
            let mut list = vec![s];
            let mut seen = std::collections::HashSet::from([s]);
            let mut i = 0;
            let mut whole = true;
            while i < list.len() && whole {
                for &g in &nb[list[i] as usize] {
                    if (g as usize) < del.len() && !del[g as usize] && seen.insert(g) {
                        whole &= inside(g as usize);
                        list.push(g);
                    }
                }
                i += 1;
            }
            if whole {
                list.into_iter().for_each(|g| del[g as usize] = true);
            }
        }
    }
    let gone: Vec<[u32; 3]> = (0..m.faces.len()).filter(|&f| del[f]).map(|f| m.faces[f]).collect();
    let rims = boundary_loops(&gone);
    if rims.is_empty() {
        return Err("Bu delik doldurulamadı".into());
    }
    let mut out = m.clone();
    let mut i = 0;
    out.retain_faces(|_| {
        i += 1;
        !del[i - 1]
    });
    // silinen yüzlerin çevresi, kapağın yönüyle aynıdır
    super::heal::close_loops(&mut out, rims);
    out.compact();
    *m = out;
    Ok(())
}

/// `p`den aşağı ilk duvarın bittiği yer; merkez boşluktaysa çevresindeki `r` yarıçaplı halkaya bakılır
pub fn first_wall(m: &Mesh, p: P3, n: P3, r: f32) -> Option<f32> {
    let s = Surface::new(m);
    let back = n.map(|x| -x);
    let look = |q: P3| {
        let q = [0, 1, 2].map(|k| q[k] - n[k] * 0.01);
        let d = s.exit(q, back);
        (d.is_finite() && d < s.enter(q, back)).then_some(d)
    };
    // ağzı çukur delikte halka da boşlukta kalır: hemen alttaki duvara inilir
    let below = |q: P3| {
        let e = s.enter(q, back);
        let q = [0, 1, 2].map(|k| q[k] - n[k] * (e + 0.01));
        (e < 4.0 * r).then(|| e + 0.01 + s.exit(q, back)).filter(|d| d.is_finite())
    };
    let (u, v, _) = basis_from(n.map(f64::from));
    let round: Vec<P3> = (0..16).map(|i| {
            let (y, x) = (i as f64 * std::f64::consts::TAU / 16.0).sin_cos();
            [0, 1, 2].map(|k| p[k] + r * (x * u[k] + y * v[k]) as f32)
        }).collect();
    look(p).or_else(|| round.iter().filter_map(|&q| look(q)).max_by(f32::total_cmp)).or_else(|| round.iter().filter_map(|&q| below(q)).max_by(f32::total_cmp))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::boolean::{boolean, Kind};
    use crate::ops::shapes::{make, Shape as Solid};
    use crate::stats::compute;

    /// 40×30×10 levha (üstü z=10); verilen gövdeler çıkarılır
    fn plate(cuts: &[(Solid, P3, P3)]) -> Mesh {
        let seat = |s, size, at: P3| {
            let mut m = make(s, size, 48).unwrap();
            let (b, c) = (m.aabb(), m.aabb().center());
            m.translate([at[0] - c[0], at[1] - c[1], at[2] - b.min[2]]);
            m
        };
        let mut m = seat(Solid::Box, [40., 30., 10.], [0.; 3]);
        for &(s, size, at) in cuts {
            m = boolean(&m, &seat(s, size, at), Kind::Subtract).unwrap();
        }
        m
    }
    const UP: P3 = [0., 0., 1.];

    #[test]
    fn mouths_of_round_and_square_holes() {
        let m = plate(&[(Solid::Cylinder, [8., 8., 30.], [-10., 3., -5.]), (Solid::Box, [9., 6., 30.], [9., -4., 4.])]);
        let all = centres(&m, 500);
        let find = |shape, at: P3, n: P3, open| all.iter().find(|c| c.shape == shape && c.open == open && len(sub(c.at, at)) < 0.02 && dot(c.normal, n) > 0.999);
        let c = find(Shape::Round, [-10., 3., 10.], UP, true).expect("üst ağız");
        assert!((c.size[0] - 8.0).abs() < 0.05 && c.depth.is_none(), "{c:?}");
        assert!(find(Shape::Round, [-10., 3., 0.], [0., 0., -1.], true).is_some());
        let c = find(Shape::Rect, [9., -4., 10.], UP, true).expect("cep");
        assert!((c.size[0].max(c.size[1]) - 9.0).abs() < 0.01 && (c.depth.unwrap() - 6.0).abs() < 0.03, "{c:?}");
        // cebin dibi ve levhanın kendisi dolu yüzdür
        assert!(find(Shape::Rect, [9., -4., 4.], UP, false).is_some());
        assert!(find(Shape::Rect, [0., 0., 10.], UP, false).is_some());
        assert_eq!(all.iter().filter(|c| c.open).count(), 3, "{all:?}");
    }

    #[test]
    fn a_post_is_not_a_hole_but_its_top_has_a_centre() {
        let mut post = make(Solid::Cylinder, [6., 6., 9.], 48).unwrap();
        let (b, c) = (post.aabb(), post.aabb().center());
        post.translate([5. - c[0], -c[1], 5. - b.min[2]]);
        let m = boolean(&plate(&[]), &post, Kind::Union).unwrap();
        let all = centres(&m, 500);
        assert!(all.iter().all(|c| !c.open), "{all:?}");
        assert!(all.iter().any(|c| c.shape == Shape::Round && len(sub(c.at, [5., 0., 14.])) < 0.02));
        // milin dar şeritleri yüz sayılmaz
        assert!(all.len() < 12, "{}", all.len());
    }

    #[test]
    fn hole_across_a_pipe_wall() {
        let mut m = make(Solid::Cylinder, [30., 30., 40.], 96).unwrap();
        let c = m.aabb().center();
        crate::ops::imprint::drill_any(&mut m, [c[0] + 15.0, c[1], c[2]], [1., 0., 0.], 8.0, 0.0, 0).unwrap();
        let open: Vec<Centre> = centres(&m, 500).into_iter().filter(|c| c.open).collect();
        assert_eq!(open.len(), 2, "{open:?}");
        assert!(open.iter().all(|x| (x.at[1] - c[1]).abs() < 0.05 && x.normal[0].abs() > 0.999), "{open:?}");
    }

    #[test]
    fn filling_restores_the_block() {
        let v = 40.0 * 30.0 * 10.0;
        for deep in [30.0, 6.0] {
            let mut m = plate(&[(Solid::Cylinder, [8., 8., 30.], [-10., 3., 10.0 - deep])]);
            assert!(compute(&m).volume < v - 200.0);
            fill(&mut m, [-10., 3., 10.], UP).unwrap();
            let s = compute(&m);
            assert!(s.watertight && s.flipped_edges == 0 && s.shells == 1 && (s.volume - v).abs() < 0.5, "{deep}: {s:?}");
            assert!(fill(&mut m, [-10., 3., 10.], UP).is_err());
        }
    }
}
