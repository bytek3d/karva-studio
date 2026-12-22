//! Yazı: harf çizgilerinden (yazı tipi arayüzde okunur) kapalı gövde.

use super::triangulate::{delaunay, point_in_poly, signed_area, triangulate, P2};
use crate::mesh::Mesh;

/// Harf başına kapalı çizgiler (mm)
pub type Glyph = Vec<Vec<[f32; 2]>>;

const MAX_POINTS: usize = 200_000;

/// Harfleri z = 0'dan `height`e yükseltir. En büyük çizgi dış sınırdır; ters yönlü olanlar deliktir.
/// Üst üste binen ya da kendi üstünden geçen harfler tek dış çizgide birleşir.
pub fn extrude(glyphs: &[Glyph], height: f32) -> Result<Mesh, String> {
    if !(0.01..=2000.0).contains(&height) {
        return Err("Ölçüler 0,01 ile 2000 mm arasında olmalı".into());
    }
    let points = || glyphs.iter().flatten().flatten();
    if points().count() > MAX_POINTS || points().flatten().any(|x| !x.is_finite() || x.abs() > 4000.0) {
        return Err("Yazı çok uzun ya da çok büyük".into());
    }
    // bütün harfler aynı yöne çevrilir (yazı tipine göre dış sınır saat yönünde ya da tersine olabilir)
    let mut loops: Vec<Vec<P2>> = Vec::new();
    for g in glyphs {
        let mut own: Vec<Vec<P2>> = g.iter().map(|c| clean(c)).filter(|c| c.len() > 2 && signed_area(c).abs() > 1e-6).collect();
        if own.iter().map(|c| signed_area(c)).max_by(|a, b| a.abs().total_cmp(&b.abs())).is_some_and(|a| a < 0.0) {
            own.iter_mut().for_each(|c| c.reverse());
        }
        loops.extend(own);
    }
    let mut m = Mesh::default();
    let (mut outer, holes): (Vec<_>, Vec<_>) = super::outline::union(&loops).into_iter().partition(|c| signed_area(c) > 0.0);
    outer.sort_by(|a, b| signed_area(b).total_cmp(&signed_area(a)));
    let mut own: Vec<Vec<Vec<P2>>> = vec![Vec::new(); outer.len()];
    for h in holes {
        // içinde bulunduğu en küçük dış sınır (büyükten küçüğe sıralı)
        let within = |o: &[P2]| h.iter().filter(|p| point_in_poly(**p, o)).count() * 2 > h.len();
        if let Some(i) = outer.iter().rposition(|o| within(o)) {
            own[i].push(h);
        }
    }
    for (o, h) in outer.into_iter().zip(own) {
        crate::cancel::check();
        solid(&mut m, o, h, height)?;
    }
    if m.faces.is_empty() {
        return Err("Yazı boş ya da yazı tipinde bu harfler yok".into());
    }
    Ok(m)
}

/// Üst üste gelen ardışık noktaları atar
fn clean(c: &[[f32; 2]]) -> Vec<P2> {
    let near = |a: &P2, b: &P2| (a[0] - b[0]).abs() < 1e-4 && (a[1] - b[1]).abs() < 1e-4;
    let mut out: Vec<P2> = Vec::with_capacity(c.len());
    for p in c {
        let p = p.map(|x| x as f64);
        if out.last().is_none_or(|q| !near(q, &p)) {
            out.push(p);
        }
    }
    while out.len() > 1 && near(&out[0], &out[out.len() - 1]) {
        out.pop();
    }
    out
}

fn solid(m: &mut Mesh, mut outer: Vec<P2>, mut holes: Vec<Vec<P2>>, height: f32) -> Result<(), String> {
    if signed_area(&outer) < 0.0 {
        outer.reverse();
    }
    for h in &mut holes {
        if signed_area(h) > 0.0 {
            h.reverse();
        }
    }
    let mut tris = triangulate(&outer, &holes).ok_or("Harf şekli çözülemedi: başka bir yazı tipi deneyin")?;
    let loops: Vec<Vec<P2>> = std::iter::once(outer).chain(holes).collect();
    let pts = loops.concat();
    delaunay(&pts, &mut tris);
    let (at, n) = (m.vertices.len() as u32, pts.len() as u32);
    for z in [0.0, height] {
        m.vertices.extend(pts.iter().map(|p| [p[0] as f32, p[1] as f32, z]));
    }
    for t in tris {
        let [a, b, c] = t.map(|i| at + i as u32);
        m.faces.push([a, c, b]);
        m.faces.push([a + n, b + n, c + n]);
    }
    let mut from = at;
    for l in &loops {
        let k = l.len() as u32;
        for i in 0..k {
            let (a, b) = (from + i, from + (i + 1) % k);
            m.faces.push([a, b, b + n]);
            m.faces.push([a, b + n, a + n]);
        }
        from += k;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::{boolean, shapes};
    use crate::stats::compute;

    fn square(a: f32, ccw: bool) -> Vec<[f32; 2]> {
        let mut c = vec![[-a, -a], [a, -a], [a, a], [-a, a], [-a, -a]];
        if !ccw {
            c.reverse();
        }
        c
    }

    #[test]
    fn holes_and_islands() {
        // iki yazı tipi düzeni: dış sınır saat yönünde ya da tersine; en içteki kare ada
        for ccw in [true, false] {
            let m = extrude(&[vec![square(1.0, ccw), square(5.0, ccw), square(3.0, !ccw)]], 2.0).unwrap();
            let s = compute(&m);
            assert!(s.watertight && s.flipped_edges == 0);
            assert_eq!(s.shells, 2);
            assert!((s.volume - 2.0 * (100.0 - 36.0 + 4.0)).abs() < 1e-3);
        }
        assert!(extrude(&[], 2.0).is_err());
    }

    #[test]
    fn engrave_and_emboss() {
        let part = |z: f32| {
            let mut m = extrude(&[vec![square(5.0, true), square(3.0, false)]], 2.0).unwrap();
            m.translate([0.0, 0.0, z]);
            m
        };
        let cube = shapes::make(shapes::Shape::Box, [20.0; 3], 4).unwrap();
        for (kind, sign) in [(boolean::Kind::Union, 1.0), (boolean::Kind::Subtract, -1.0)] {
            let s = compute(&boolean::boolean(&cube, &part(19.0), kind).unwrap());
            assert!(s.watertight);
            assert!((s.volume - (8000.0 + sign * 64.0)).abs() < 0.1);
        }
    }
}
