//! Dişli delik: ISO metrik iç diş. Diş biçimli bir çubuk örülür ve gövdeden çıkarılır.

use super::boolean::{boolean_any, Kind};
use super::cut::{cut_plane, Keep};
use super::shapes::cylinder;
use super::transform::align;
use crate::mesh::{dot, normalize, Mesh};
use serde::{Deserialize, Serialize};
use std::f32::consts::PI;

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Thread {
    /// adım (mm)
    pub pitch: f32,
    /// baskı payı: çapa eklenir (mm)
    #[serde(default)]
    pub gap: f32,
}

/// Dış dişli çubuk, z = 0..len. `r` diş dibi, `core` diş tepesi yarıçapı
fn rod(r: f32, core: f32, pitch: f32, len: f32) -> Result<Mesh, String> {
    let n = ((2.0 * PI * r / 0.45) as usize).clamp(32, 96);
    // bir adımdaki dört sıra: dipte P/8, tepede P/4 düzlük, aralar 60°
    let row = [(0.0, r), (0.125, r), (0.4375, core), (0.6875, core)];
    let turns = (len / pitch).ceil() as usize + 4;
    let rows = turns * 4;
    let mut m = Mesh::default();
    for j in 0..n {
        let t = j as f32 / n as f32;
        let (s, c) = (t * 2.0 * PI).sin_cos();
        for i in 0..rows {
            let (o, q) = row[i % 4];
            m.vertices.push([q * c, q * s, ((i / 4) as f32 + o + t - 2.0) * pitch]);
        }
    }
    let at = |i: usize, j: usize| (j * rows + i) as u32;
    for j in 0..n {
        // son sütun ilkine bir adım yukarıdan bağlanır
        let (k, up) = if j + 1 < n { (j + 1, 0) } else { (0, 4) };
        for i in 0..rows - 1 {
            if i + 1 + up < rows {
                let (a, b, c, d) = (at(i, j), at(i + up, k), at(i + 1 + up, k), at(i + 1, j));
                m.faces.extend([[a, b, c], [a, c, d]]);
            }
        }
    }
    // uçların basamaklı çevresi eksendeki noktaya bağlanır
    let loops = super::boundary_loops(&m.faces);
    if loops.len() != 2 {
        return Err("Diş örülemedi".into());
    }
    for l in loops {
        let z = l.iter().map(|&v| m.vertices[v as usize][2]).sum::<f32>() / l.len() as f32;
        let c = m.vertices.len() as u32;
        m.vertices.push([0.0, 0.0, z]);
        for i in 0..l.len() {
            m.faces.push([l[(i + 1) % l.len()], l[i], c]);
        }
    }
    let m = cut_plane(&m, [0.0, 0.0, 1.0], 0.0, Keep::Above)?;
    cut_plane(&m, [0.0, 0.0, 1.0], len, Keep::Below)
}

/// `p`den `n`in tersine `dia` (M ölçüsü) çaplı dişli delik. `depth` `imprint::drill` ile aynı: 0 boydan boya, < 0 ilk duvar.
/// Dönen: yüzey baştan örüldüyse ızgara adımı
pub fn tap(m: &mut Mesh, p: [f32; 3], n: [f32; 3], dia: f32, depth: f32, t: &Thread) -> Result<Option<f32>, String> {
    let ok = |x: f32, lo: f32, hi: f32| x.is_finite() && x >= lo && x <= hi;
    if !(ok(dia, 1.0, 200.0) && ok(t.pitch, 0.2, dia * 0.4) && ok(t.gap, 0.0, 2.0) && depth.is_finite()) || n.iter().all(|x| x.abs() < 1e-9) {
        return Err("Geçersiz diş ölçüsü".into());
    }
    let n = normalize(n);
    let r = (dia + t.gap) / 2.0;
    let core = r - 0.541_27 * t.pitch;
    if super::centre::bore(m, p, n).is_some_and(|(h, _)| h.radius >= r - 0.005) {
        return Err(super::imprint::EMPTY.into());
    }
    let reach = m.vertices.iter().map(|v| dot([0, 1, 2].map(|k| p[k] - v[k]), n)).fold(0.0, f32::max) + 1.0;
    let deep = if depth > 0.0 {
        depth
    } else if depth < 0.0 {
        // eğik karşı duvarda da deliğin tamamı açılsın
        super::centre::first_wall(m, p, n, r * 0.98).map_or(reach, |d| d + r * 0.5 + 0.2)
    } else {
        reach
    };
    let over = r + 0.5;
    let mut tool = rod(r, core, t.pitch, deep + over)?;
    tool.translate([0.0, 0.0, -deep]);
    // ağız pahı: vida kolay girsin, ilk diş kırılmasın
    let h = r - core + 0.2 * t.pitch;
    let mut lead = cylinder(core, core + h + over, h + over, 48);
    lead.translate([0.0, 0.0, -h]);
    let small = cut_plane(&lead, [0.0, 0.0, 1.0], over * 0.9, Keep::Below)?;
    let r3 = align([0.0, 0.0, 1.0], n);
    let mut first = None;
    let before = m.clone();
    for mut x in [tool, small] {
        x.transform(r3, p);
        let (out, g) = boolean_any(m, &x, Kind::Subtract)?;
        *m = out;
        first = first.or(g);
        if !super::imprint::cuts(&before, m) {
            *m = before;
            return Err(super::imprint::EMPTY.into());
        }
    }
    Ok(first)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::shapes::{make, Shape};
    use crate::stats::compute;

    #[test]
    fn rod_is_closed_and_right_handed() {
        let m = rod(4.0, 4.0 - 0.54127 * 1.25, 1.25, 10.0).unwrap();
        let s = compute(&m);
        assert!(s.watertight && s.shells == 1, "{s:?}");
        let (b, core) = (m.aabb(), 4.0 - 0.54127 * 1.25);
        assert!(b.min[2].abs() < 0.01 && (b.max[2] - 10.0).abs() < 0.01 && (b.max[0] - 4.0).abs() < 0.01, "{b:?}");
        assert!(s.volume > (std::f32::consts::PI * core * core * 10.0) as f64 && s.volume < std::f64::consts::PI * 160.0);
        // sağ diş: tepe (dıştaki nokta) açıyla birlikte yükselir
        let peak = |a: f32| {
            m.vertices.iter().filter(|v| v[0].hypot(v[1]) > 3.99 && (v[1].atan2(v[0]) - a).abs() < 0.03 && v[2] > 4.0).map(|v| v[2]).fold(f32::MAX, f32::min)
        };
        let step = 2.0 * PI / ((2.0 * PI * 4.0 / 0.45) as usize) as f32;
        assert!(peak(step * 4.0) > peak(step), "{} {}", peak(step * 4.0), peak(step));
    }

    #[test]
    fn tap_in_a_hole_that_is_already_there() {
        use crate::ops::{centre::fill, imprint::{drill, drill_any}};
        let mut m = make(Shape::Box, [40.0, 30.0, 12.0], 4).unwrap();
        let (c, up) = (m.aabb().center(), [0.0, 0.0, 1.0]);
        let p = [c[0], c[1], m.aabb().max[2]];
        drill(&mut m, p, up, 8.0, 0.0, 0).unwrap();
        let v = compute(&m).volume;
        let t = |pitch| Thread { pitch, gap: 0.3 };
        // Ø8 deliğe M10, boydan boya ve yalnız ilk duvar
        for depth in [0.0, -1.0] {
            let mut a = m.clone();
            tap(&mut a, p, up, 10.0, depth, &t(1.5)).unwrap();
            let s = compute(&a);
            assert!(s.watertight && s.shells == 1 && v - s.volume > 100.0, "{s:?}");
            let mut a = m.clone();
            drill_any(&mut a, p, up, 11.0, depth, 0).unwrap();
            let s = compute(&a);
            let ring = std::f64::consts::PI * (5.5f64.powi(2) - 16.0) * 12.0;
            assert!(s.watertight && (v - s.volume - ring).abs() < 0.03 * ring, "{} {ring}", v - s.volume);
        }
        // M5 boşa düşer; doldurunca açılır
        assert_eq!(tap(&mut m.clone(), p, up, 5.0, 0.0, &t(0.8)).unwrap_err(), crate::ops::imprint::EMPTY);
        assert_eq!(drill_any(&mut m.clone(), p, up, 5.0, 0.0, 0).unwrap_err(), crate::ops::imprint::EMPTY);
        fill(&mut m, p, up).unwrap();
        tap(&mut m, p, up, 5.0, 0.0, &t(0.8)).unwrap();
        let s = compute(&m);
        assert!(s.watertight && s.volume > v + 300.0, "{s:?}");
    }

    #[test]
    fn tapped_holes_stay_closed() {
        let block = || make(Shape::Box, [40.0, 30.0, 12.0], 4).unwrap();
        let top = |m: &Mesh| [3.0, 2.0, m.aabb().max[2]];
        for (dia, pitch, depth) in [(6.0, 1.0, 0.0), (8.0, 1.25, 8.0), (3.0, 0.5, -1.0), (20.0, 2.5, 0.0)] {
            let mut m = block();
            let p = top(&m);
            let v0 = compute(&m).volume;
            assert_eq!(tap(&mut m, p, [0.0, 0.0, 1.0], dia, depth, &Thread { pitch, gap: 0.3 }).unwrap(), None);
            let s = compute(&m);
            assert!(s.watertight && s.shells == 1, "M{dia}: {s:?}");
            let l = if depth > 0.0 { depth } else { 12.0 } as f64;
            let gone = (v0 - s.volume) / l;
            let (big, small) = ((dia + 0.3) as f64 / 2.0, (dia + 0.3) as f64 / 2.0 - 0.5413 * pitch as f64);
            assert!(gone > std::f64::consts::PI * small * small && gone < std::f64::consts::PI * big * big * 1.03, "M{dia}: {gone}");
        }
        // yan yüzden, eğik modelde
        let mut m = block();
        crate::ops::transform::rotate_deg(&mut m, [20.0, 30.0, 0.0]);
        let f = (0..m.faces.len()).max_by(|&a, &b| m.face_normal(a)[0].total_cmp(&m.face_normal(b)[0])).unwrap();
        let (t, n) = (m.tri(f), m.face_normal(f));
        let c = [0, 1, 2].map(|k| (t[0][k] + t[1][k]) / 2.0 * 0.5 + (t[1][k] + t[2][k]) / 2.0 * 0.5);
        tap(&mut m, c, n, 5.0, 10.0, &Thread { pitch: 0.8, gap: 0.2 }).unwrap();
        assert!(compute(&m).watertight);
        assert!(tap(&mut m, c, n, 5.0, 10.0, &Thread { pitch: 4.0, gap: 0.2 }).is_err());
    }
}
