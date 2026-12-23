//! Vida dişi: metrik ve inç (60°), boru (55°), trapez (30°). Diş biçimli çubuk (`rod`) örülür: delikte gövdeden çıkarılır (`tap`, dişi),
//! milde çubuğun dışında kalan malzeme alınır (`shaft`, erkek). `on_round` tıklanan yere göre seçer.

use super::boolean::{boolean, boolean_any, Kind};
use super::cut::{cut_plane, Keep};
use super::shapes::cylinder;
use super::round::{self, Round};
use super::transform::align;
use crate::mesh::{dot, len, normalize, sub, Mesh};
use crate::topo::{neighbors, Surface};
use serde::{Deserialize, Serialize};
use std::f32::consts::PI;

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Thread {
    /// adım (mm)
    pub pitch: f32,
    /// baskı payı (mm): delikte çapa eklenir, milde çaptan düşülür
    #[serde(default)]
    pub gap: f32,
    #[serde(default)]
    pub form: Form,
}

/// Diş kesiti
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub enum Form {
    /// 60°: ISO metrik, UNC, UNF
    #[default]
    Iso,
    /// 55°: boru dişi (G), Whitworth
    Pipe,
    /// 30°: trapez (Tr)
    Trapezoid,
}

impl Form {
    /// Adım başına: diş derinliği, tepe düzlüğü, yarım açının tanjantı
    fn shape(self) -> (f32, f32, f32) {
        match self {
            Form::Iso => (0.541_266, 0.125, 0.577_35),
            // yuvarlak tepe ve dip aynı derinlikte düzlükle karşılanır
            Form::Pipe => (0.640_327, 0.166_667, 0.520_567),
            Form::Trapezoid => (0.5, 0.366_025, 0.267_949),
        }
    }
    pub fn depth(self, pitch: f32) -> f32 {
        self.shape().0 * pitch
    }
    /// Bir adımdaki dört sıra (yükseklik oranı, geniş mi). `grow` (mm): çubuğun yarıçapı bu kadar büyütülmüş (dişi) ya da
    /// küçültülmüş (erkek, eksi); dik yanaklı dişte yanlarda da 60° dişteki kadar boşluk kalsın diye diş incelir
    fn rows(self, pitch: f32, grow: f32) -> [(f32, bool); 4] {
        let (h, top, tan) = self.shape();
        let cos = 1.0 / (1.0 + tan * tan).sqrt();
        let side = h * tan;
        let a = (grow / pitch * (0.5 / cos - tan)).clamp(-0.45 * top, 0.45 * (1.0 - top - 2.0 * side));
        [(-a, true), (top + a, true), (top + side + a, false), (1.0 - side - a, false)]
    }
}

/// Dış dişli çubuk, z = 0..len. `r` geniş, `core` dar yarıçap; `limit` o yükseklikte izin verilen en büyük yarıçap (uç pahı)
fn rod(r: f32, core: f32, pitch: f32, rows: [(f32, bool); 4], len: f32, limit: impl Fn(f32) -> f32) -> Result<Mesh, String> {
    let n = ((2.0 * PI * r / 0.45) as usize).clamp(32, 96);
    let row = rows.map(|(z, wide)| (z, if wide { r } else { core }));
    let turns = (len / pitch).ceil() as usize + 4;
    let rows = turns * 4;
    let mut m = Mesh::default();
    for j in 0..n {
        let t = j as f32 / n as f32;
        let (s, c) = (t * 2.0 * PI).sin_cos();
        for i in 0..rows {
            let (o, q) = row[i % 4];
            let z = ((i / 4) as f32 + o + t - 2.0) * pitch;
            let q = q.min(limit(z));
            m.vertices.push([q * c, q * s, z]);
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
    let core = r - t.form.depth(t.pitch);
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
    let mut tool = rod(r, core, t.pitch, t.form.rows(t.pitch, t.gap / 2.0), deep + over, |_| r)?;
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

const NONE: &str = "Burada diş açılacak tam yuvarlak bir mil ya da delik yok";

/// Tıklanan yerin diş açılabilecek yuvarlağı: silindirin yanı, ya da onun düz ucu (milin tepesi, deliğin ağzı ve tabanı)
pub fn target(m: &Mesh, face: usize, p: [f32; 3]) -> Option<Round> {
    if let Some(r) = round::find_near(m, face, p).filter(Round::full) {
        return Some(r);
    }
    let n = m.faces.get(face).map(|_| m.face_normal(face))?;
    let nb = neighbors(&m.faces);
    let (mut seen, mut flat, mut rim) = (std::collections::HashSet::from([face as u32]), vec![face as u32], Vec::new());
    let mut i = 0;
    while i < flat.len() && flat.len() < 50_000 {
        for &g in &nb[flat[i] as usize] {
            if (g as usize) < nb.len() && seen.insert(g) {
                if dot(m.face_normal(g as usize), n) > 0.9999 { flat.push(g) } else { rim.push(g) }
            }
        }
        i += 1;
    }
    let mut best: Option<Round> = None;
    let mut done = std::collections::HashSet::new();
    for f in rim {
        if done.contains(&f) || dot(m.face_normal(f as usize), n).abs() > 0.05 {
            continue;
        }
        let Some(r) = round::find(m, f as usize) else { continue };
        done.extend(r.faces.iter().copied());
        // nokta yuvarlağın içinde olmalı; iç içe olanlardan en dardaki
        let d = sub(p, r.center);
        let h = dot(d, r.axis);
        let far = len([0, 1, 2].map(|k| d[k] - r.axis[k] * h));
        if r.full() && dot(r.axis, n).abs() > 0.999 && far < r.radius * 1.01 && best.as_ref().is_none_or(|b| r.radius < b.radius) {
            best = Some(r);
        }
    }
    best
}

fn inside(s: &Surface, p: [f32; 3]) -> bool {
    // eksenlere paralel yüzeylere denk gelmesin
    let d = normalize([0.3713, 0.2291, 0.8997]);
    s.exit(p, d) < s.enter(p, d)
}

/// `p`/`normal` ile gösterilen mile dıştan (erkek) ya da deliğe içten (dişi) diş açar. `length` 0: baştan sona;
/// değilse tıklanan yere yakın uçtan o kadar. Dönen: yüzey baştan örüldüyse ızgara adımı
pub fn on_round(m: &mut Mesh, p: [f32; 3], normal: [f32; 3], dia: f32, length: f32, t: &Thread) -> Result<Option<f32>, String> {
    let ok = |x: f32, lo: f32, hi: f32| x.is_finite() && x >= lo && x <= hi;
    if !(ok(dia, 1.0, 200.0) && ok(t.pitch, 0.2, dia * 0.4) && ok(t.gap, 0.0, 2.0) && ok(length, 0.0, 1e5)) {
        return Err("Geçersiz diş ölçüsü".into());
    }
    let (face, _) = super::repair::nearest_face(m, p, normal).ok_or(NONE)?;
    let r = target(m, face, p).ok_or(NONE)?;
    let s = Surface::new(m);
    let (u, v, _) = super::triangulate::basis_from(r.axis.map(f64::from));
    let around = |h: f32, q: f32| (0..12).map(move |i| {
            let (y, x) = (i as f64 * std::f64::consts::TAU / 12.0 + 0.1).sin_cos();
            [0, 1, 2].map(|k| r.center[k] + r.axis[k] * h + q * (x * u[k] + y * v[k]) as f32)
        });
    // uç açık mı: hemen ötesinde malzeme yoksa vida ya da somun oradan girer
    let free = |side: f32| around(side * (r.length / 2.0 + 0.05), r.radius * 0.95).all(|q| !inside(&s, q));
    let near = if dot(sub(p, r.center), r.axis) < 0.0 { -1.0 } else { 1.0 };
    let side = if free(near) || !free(-near) { near } else { -near };
    let (open, through) = (free(side), free(-side));
    let long = if length > 0.0 { length.min(r.length) } else { r.length };
    let whole = long > r.length - 0.01;
    let axis = r.axis.map(|x| x * side);
    let end = [0, 1, 2].map(|k| r.center[k] + axis[k] * r.length / 2.0);
    if r.hole {
        if !open {
            return Err("Deliğin iki ucu da kapalı, diş açılamaz".into());
        }
        return tap(m, end, axis, dia, if whole && through { long + 0.5 } else { long }, t);
    }
    let core = (dia - t.gap) / 2.0 - t.form.depth(t.pitch);
    // içi boş milde diş dibi boşluğa çıkmasın
    let pierced = (0..5).any(|i| around(side * (r.length / 2.0 - long * (i as f32 + 0.5) / 5.0), core.min(r.radius) - 0.2).any(|q| !inside(&s, q)));
    if pierced {
        return Err("Milin duvarı bu dişe ince geliyor. Daha büyük çap ya da daha küçük adım deneyin.".into());
    }
    let wide = r.faces.iter().flat_map(|&f| m.tri(f as usize)).map(|q| {
            let d = sub(q, r.center);
            let h = dot(d, r.axis);
            len([0, 1, 2].map(|k| d[k] - r.axis[k] * h))
        }).fold(0.0, f32::max);
    shaft(m, end, axis, r.radius, wide, (dia - t.gap) / 2.0, t, long, [if open { End::Open } else { End::Wall }, if !whole { End::Middle } else if through { End::Open } else { End::Wall }])
}

/// Dişin bittiği yer: malzemeye dayanır, boşluğa açılır ya da milin ortasındadır
#[derive(Clone, Copy, PartialEq)]
enum End {
    Wall,
    Open,
    Middle,
}

/// Ucu `end`de, dışa bakan yönü `axis` olan `old` yarıçaplı mile (köşeleri en çok `wide`) `r` yarıçaplı dış diş.
/// `ends`: baştaki ve sondaki uç; açık uca pah kırılır
#[allow(clippy::too_many_arguments)]
fn shaft(m: &mut Mesh, end: [f32; 3], axis: [f32; 3], old: f32, wide: f32, r: f32, t: &Thread, long: f32, ends: [End; 2]) -> Result<Option<f32>, String> {
    const OVER: f32 = 0.05;
    let core = r - t.form.depth(t.pitch);
    let open = ends.map(|e| e == End::Open);
    let stand = align([0.0, 0.0, 1.0], axis);
    let mut far = wide;
    let mut ring = None;
    if r > old - 0.005 && r > wide * 0.999 {
        // mil dişten ince: önce kalınlaşır. İçi boş milin deliği dolmasın diye yalnız dışına halka gelir
        far = r + 0.05;
        // uçlar milin ucuyla aynı düzleme gelmesin: kapalı uçta gövdenin içinde, ötekilerde az beride biter
        let past = |e: End| match e {
            End::Wall => 0.1,
            End::Open | End::Middle => -0.05,
        };
        let (lo, hi) = (-long - past(ends[1]), past(ends[0]));
        let mut whole = cylinder(far, far, hi - lo, 74);
        let mut hole = cylinder(old * 0.97, old * 0.97, long + 2.0, 74);
        whole.translate([0.0, 0.0, lo]);
        hole.translate([0.0, 0.0, -long - 1.0]);
        ring = Some(boolean(&whole, &hole, Kind::Subtract)?);
    }
    // dişin dışında kalan: silindir eksi dişli çubuk. Açık uçta çubuk daralır, orası pah olur: somun kolay ağızlar
    let far = far / (PI / 96.0).cos() + 0.02;
    let (lo, hi) = (-long - if open[1] { OVER } else { 0.0 }, if open[0] { OVER } else { 0.0 });
    let limit = |z: f32| {
        let up = if open[0] { long + 1.0 - z } else { r };
        let down = if open[1] { z - 1.0 } else { r };
        (core + up.min(down)).clamp(core - 0.2, r)
    };
    let mut bar = rod(r, core, t.pitch, t.form.rows(t.pitch, -t.gap / 2.0), long + 2.0, limit)?;
    bar.translate([0.0, 0.0, -long - 1.0]);
    let mut round = cylinder(far, far, hi - lo, 96);
    round.translate([0.0, 0.0, lo]);
    let rest = boolean(&round, &bar, Kind::Subtract)?;
    // Mil de çubuk da eksen çevresinde aynıdır: yüzeyler teğet gelip çözülemezse takım biraz döndürülüp yeniden denenir
    let whole = crate::stats::compute(m).watertight;
    let seat = |x: &Mesh, a: f32| {
        let mut x = x.clone();
        x.transform(super::transform::mul(stand, super::transform::rot_axis(2, a)), end);
        x
    };
    for k in 0..8 {
        crate::cancel::check();
        let a = k as f32 * 0.137;
        let out = match &ring {
            Some(x) => boolean(m, &seat(x, a * 1.7), Kind::Union),
            None => Ok(m.clone()),
        };
        if let Ok(out) = out.and_then(|x| boolean(&x, &seat(&rest, a), Kind::Subtract)) {
            if !whole || crate::stats::compute(&out).watertight {
                *m = out;
                return Ok(None);
            }
        }
    }
    let (mut out, mut first) = (m.clone(), None);
    for (x, kind) in ring.iter().map(|x| (x, Kind::Union)).chain([(&rest, Kind::Subtract)]) {
        let (a, g) = boolean_any(&out, &seat(x, 0.0), kind)?;
        out = a;
        first = first.or(g);
    }
    *m = out;
    Ok(first)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::shapes::{make, Shape};
    use crate::stats::compute;

    #[test]
    fn rod_is_closed_and_right_handed() {
        let m = rod(4.0, 4.0 - 0.54127 * 1.25, 1.25, Form::Iso.rows(1.25, 0.0), 10.0, |_| 4.0).unwrap();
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
        let t = |pitch| Thread { pitch, gap: 0.3, form: Form::Iso };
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
            assert_eq!(tap(&mut m, p, [0.0, 0.0, 1.0], dia, depth, &Thread { pitch, gap: 0.3, form: Form::Iso }).unwrap(), None);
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
        tap(&mut m, c, n, 5.0, 10.0, &Thread { pitch: 0.8, gap: 0.2, form: Form::Iso }).unwrap();
        assert!(compute(&m).watertight);
        assert!(tap(&mut m, c, n, 5.0, 10.0, &Thread { pitch: 4.0, gap: 0.2, form: Form::Iso }).is_err());
    }

    /// `m`de z yüksekliğinde eksenden en uzak ve en yakın dış yüzey
    fn radii(m: &Mesh, c: [f32; 2], lo: f32, hi: f32) -> (f32, f32) {
        let s = Surface::new(m);
        (0..400).map(|i| {
                let z = lo + (hi - lo) * (i as f32 + 0.37) / 400.0;
                let (y, x) = (i as f32 * 0.7).sin_cos();
                60.0 - s.enter([c[0] + 60.0 * x, c[1] + 60.0 * y, z], [-x, -y, 0.0])
            }).fold((0.0, f32::MAX), |(a, b), d| (a.max(d), b.min(d)))
    }

    fn seated(shape: Shape, size: [f32; 3], z: f32) -> Mesh {
        let mut m = make(shape, size, 64).unwrap();
        let (b, c) = (m.aabb(), m.aabb().center());
        m.translate([-c[0], -c[1], z - b.min[2]]);
        m
    }

    /// Başı 20×20×6, gövdesi Ø`d` × 30 cıvata; içinde istenirse delik
    fn bolt(d: f32, bore: f32) -> Mesh {
        let m = boolean(&seated(Shape::Box, [20.0, 20.0, 6.0], 0.0), &seated(Shape::Cylinder, [d, d, 30.0], 5.0), Kind::Union).unwrap();
        if bore > 0.0 { boolean(&m, &seated(Shape::Cylinder, [bore, bore, 60.0], -10.0), Kind::Subtract).unwrap() } else { m }
    }

    #[test]
    fn threads_outside_a_shaft() {
        // ölçüsünde, kalın ve ince mil; dolu ve içi boş
        for (d, bore, dia, pitch) in [(10.0, 0.0, 10.0, 1.5), (12.0, 0.0, 10.0, 1.5), (9.0, 0.0, 10.0, 1.5), (16.0, 9.0, 16.0, 2.0), (15.0, 9.0, 16.0, 2.0), (6.0, 0.0, 6.0, 1.0)] {
            let start = bolt(d, bore);
            let mut m = start.clone();
            let p = [d / 2.0, 0.0, 28.0];
            assert_eq!(on_round(&mut m, p, [1.0, 0.0, 0.0], dia, 0.0, &Thread { pitch, gap: 0.3, form: Form::Iso }).unwrap(), None);
            let s = compute(&m);
            assert!(s.watertight && s.shells == 1 && s.degenerate_faces == 0, "Ø{d}/{bore} M{dia}: {s:?}");
            let (hi, lo) = radii(&m, [0.0; 2], 8.0, 32.0);
            let r = (dia - 0.3) / 2.0;
            assert!((hi - r).abs() < 0.03 && (lo - (r - 0.5413 * pitch)).abs() < 0.05, "Ø{d} M{dia}: {hi} {lo}");
            // baş ve boy aynı kalır
            let (a, b) = (start.aabb(), m.aabb());
            assert!((0..3).all(|k| (a.min[k] - b.min[k]).abs() < 0.005 && (a.max[k] - b.max[k]).abs() < 0.005), "{b:?}");
            let head = radii(&m, [0.0; 2], 0.5, 5.9);
            assert!(head.1 > 9.9, "{head:?}");
            // pah: uç diş tepesinden belirgin dar
            assert!(radii(&m, [0.0; 2], 34.95, 34.99).0 < r - 0.27 * pitch);
        }
    }

    #[test]
    fn part_of_a_shaft_from_the_clicked_end() {
        let bar = || seated(Shape::Cylinder, [8.0, 8.0, 40.0], 0.0);
        let t = Thread { pitch: 1.25, gap: 0.2, form: Form::Iso };
        // yandan alt uca yakın, sonra üst yüzün ortasından
        for (p, n, cut, kept) in [([4.0, 0.0, 6.0], [1.0, 0.0, 0.0], [1.0, 11.0], [12.5, 39.0]), ([0.5, 0.2, 40.0], [0.0, 0.0, 1.0], [29.0, 39.0], [1.0, 27.5])] {
            let mut m = bar();
            on_round(&mut m, p, n, 8.0, 12.0, &t).unwrap();
            let s = compute(&m);
            assert!(s.watertight && s.shells == 1, "{s:?}");
            assert!(radii(&m, [0.0; 2], cut[0], cut[1]).1 < 3.3);
            assert!(radii(&m, [0.0; 2], kept[0], kept[1]).1 > 3.98);
        }
        // iki ucu açık milde baştan sona, eğik duruşta
        let mut m = bar();
        crate::ops::transform::rotate_deg(&mut m, [35.0, 20.0, 0.0]);
        let r = crate::ops::round::all(&m, 9)[0].clone();
        on_round(&mut m, r.at, r.normal, 8.0, 0.0, &t).unwrap();
        assert!(compute(&m).watertight);
    }

    /// Bütün ölçüler, değişik köşe sayısı ve duruşta temiz çıkmalı; hiçbiri baştan örülmemeli
    #[test]
    fn many_sizes_stay_exact() {
        use rayon::prelude::*;
        let all: Vec<(usize, (f32, f32), f32)> = [(3.0, 0.5), (5.0, 0.8), (8.0, 1.25), (12.0, 1.75), (15.0, 2.0), (20.0, 2.5), (30.0, 3.5), (42.0, 4.5)]
            .into_iter().flat_map(|x| [-0.4, 0.0, 0.3, 2.0].map(|k| (x, k))).enumerate().map(|(i, (x, k))| (i, x, k)).collect();
        let bad: Vec<String> = all.into_par_iter().filter_map(|(i, (dia, pitch), more)| {
                let d = dia + more;
                let mut m = make(Shape::Cylinder, [d, d, dia * 2.0], [24, 32, 48, 90, 128][i % 5]).unwrap();
                crate::ops::transform::rotate_deg(&mut m, [i as f32 * 13.0, i as f32 * 7.0, i as f32 * 3.0]);
                m.translate([i as f32 * 3.1, 50.0, -7.0]);
                let r = crate::ops::round::all(&m, 9).first()?.clone();
                let g = on_round(&mut m, r.at, r.normal, dia, if i % 3 == 0 { dia } else { 0.0 }, &Thread { pitch, gap: 0.3, form: Form::Iso });
                let s = compute(&m);
                (g != Ok(None) || !s.watertight || s.shells != 1).then(|| format!("Ø{d} M{dia} {g:?} {s:?}"))
            }).collect();
        assert!(bad.is_empty(), "{}", bad.join("\n"));
    }

    /// Cıvata ile somun: aynı ölçü ve payla açılınca birbirine geçer, yarım adım kayınca çakışır
    #[test]
    fn bolt_fits_its_nut() {
        for (dia, pitch, form) in [(10.0, 1.5, Form::Iso), (20.955, 1.814, Form::Pipe), (20.0, 4.0, Form::Trapezoid), (8.0, 2.0, Form::Trapezoid)] {
            let t = Thread { pitch, gap: 0.3, form };
            let mut b = seated(Shape::Cylinder, [dia, dia, 24.0], 0.0);
            on_round(&mut b, [0.0, 0.0, 24.0], [0.0, 0.0, 1.0], dia, 0.0, &t).unwrap();
            let s = compute(&b);
            assert!(s.watertight && s.shells == 1, "{form:?} {s:?}");
            let (hi, lo) = radii(&b, [0.0; 2], 5.0, 19.0);
            let r = dia / 2.0 - 0.15;
            assert!((hi - r).abs() < 0.03 && (lo - r + form.depth(pitch)).abs() < 0.05, "{form:?} {hi} {lo}");
            // deliğin duvarına tıklayınca iç diş açılır
            let core = dia - 2.0 * form.depth(pitch);
            let mut n = boolean(&seated(Shape::Box, [dia + 10.0, dia + 10.0, 9.0], 0.0), &seated(Shape::Cylinder, [core, core, 20.0], -5.0), Kind::Subtract).unwrap();
            let v = compute(&n).volume;
            on_round(&mut n, [core / 2.0, 0.0, 7.0], [-1.0, 0.0, 0.0], dia, 0.0, &t).unwrap();
            let s = compute(&n);
            assert!(s.watertight && s.shells == 1 && s.volume < v - 50.0, "{form:?} {s:?}");
            let hit = |z: f32| {
                let mut x = b.clone();
                x.translate([0.0, 0.0, z - 8.0]);
                boolean(&x, &n, Kind::Intersect).map_or(0.0, |x| compute(&x).volume)
            };
            let all: Vec<f64> = (0..32).map(|i| hit(i as f32 * pitch / 32.0)).collect();
            let (lo, hi) = all.iter().fold((f64::MAX, 0.0f64), |(l, h), &x| (l.min(x), h.max(x)));
            assert!(lo < 0.05 && hi > 20.0, "{form:?} {all:?}");
        }
    }

    #[test]
    fn says_why_it_cannot() {
        let t = Thread { pitch: 1.5, gap: 0.3, form: Form::Iso };
        let mut m = bolt(10.0, 8.6);
        assert!(on_round(&mut m, [5.0, 0.0, 28.0], [1.0, 0.0, 0.0], 10.0, 0.0, &t).unwrap_err().starts_with("Milin duvarı"));
        assert_eq!(on_round(&mut m, [10.0, 0.0, 2.0], [1.0, 0.0, 0.0], 10.0, 0.0, &t).unwrap_err(), NONE);
        assert!(on_round(&mut m, [5.0, 0.0, 28.0], [1.0, 0.0, 0.0], 10.0, 0.0, &Thread { pitch: 9.0, gap: 0.3, form: Form::Iso }).is_err());
    }
}
