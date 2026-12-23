//! Dışbükey bir izi (daire, altıgen…) Z boyunca yüzeye işler: üçgenler iz kenarlarından bölünür, içi çıkarılıp
//! yerine duvar örülür. Delik delme ve kesit bağlantıları bununla yapılır; ağ kapalı kalır.
//! Buradaki her şey, izin ekseni +Z olacak şekilde çevrilmiş modelde çalışır.

use super::boundary_loops;
use super::refine::{add_on_edge, split_edges};
use super::transform::align;
use super::triangulate::{signed_area, P2};
use crate::mesh::{normalize, Mesh, Rgba, DEFAULT_COLOR};
use crate::stats::edge_key;
use std::collections::HashMap;
use std::f64::consts::{PI, TAU};

pub(crate) type Tri = [[f32; 3]; 3];

pub fn circle(c: P2, r: f64, n: usize) -> Vec<P2> {
    (0..n).map(|i| TAU * i as f64 / n as f64).map(|a| [c[0] + r * a.cos(), c[1] + r * a.sin()]).collect()
}

/// Yarıçapa göre daire kenar sayısı (4'ün katı)
pub fn segments(r: f64) -> usize {
    (((TAU * r / 0.5) as usize).clamp(24, 96)).div_ceil(4) * 4
}

pub(crate) fn xy(v: [f32; 3]) -> P2 {
    [v[0] as f64, v[1] as f64]
}

/// `poly` (dışbükey, CCW) izini `pick` ile seçilen üçgenlere işler; izin içinde kalan yüzlerin dizinleri döner.
pub(crate) fn imprint(m: &mut Mesh, poly: &[P2], pick: impl Fn(&Tri) -> bool) -> Vec<usize> {
    let big = poly.iter().flatten().fold(0.0f64, |a, x| a.max(x.abs()));
    let eps = (big * 1e-6).max(2e-4);
    let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
    for p in poly {
        for i in 0..2 {
            lo[i] = lo[i].min(p[i] - eps);
            hi[i] = hi[i].max(p[i] + eps);
        }
    }
    let near = |t: &Tri| (0..2).all(|i| t.iter().any(|v| v[i] as f64 >= lo[i]) && t.iter().any(|v| v[i] as f64 <= hi[i]));
    let sides: Vec<(P2, P2, f64)> = (0..poly.len())
        .map(|i| {
            let (a, b) = (poly[i], poly[(i + 1) % poly.len()]);
            let l = (b[0] - a[0]).hypot(b[1] - a[1]).max(1e-12);
            (a, [(b[0] - a[0]) / l, (b[1] - a[1]) / l], l)
        })
        .collect();
    // s: çizgiye uzaklık (içeride +), t: çizgi boyunca konum
    let st = |v: [f32; 3], &(a, d, _): &(P2, P2, f64)| {
        let q = [v[0] as f64 - a[0], v[1] as f64 - a[1]];
        (d[0] * q[1] - d[1] * q[0], d[0] * q[0] + d[1] * q[1])
    };
    for side in &sides {
        let mut mid: HashMap<(u32, u32), u32> = HashMap::new();
        for fi in 0..m.faces.len() {
            let t = m.tri(fi);
            if !near(&t) || !pick(&t) {
                continue;
            }
            let q = t.map(|v| st(v, side));
            if !(q.iter().any(|x| x.0 > eps) && q.iter().any(|x| x.0 < -eps)) {
                continue;
            }
            let (mut a, mut b) = (f64::MAX, f64::MIN);
            let mut cross: [Option<f64>; 3] = [None; 3];
            for k in 0..3 {
                let (p, r) = (q[k], q[(k + 1) % 3]);
                let mut at = |x: f64| {
                    a = a.min(x);
                    b = b.max(x);
                };
                if p.0.abs() <= eps {
                    at(p.1);
                }
                if p.0.abs() > eps && r.0.abs() > eps && (p.0 > 0.0) != (r.0 > 0.0) {
                    let u = p.0 / (p.0 - r.0);
                    at(p.1 + (r.1 - p.1) * u);
                    cross[k] = Some(u);
                }
            }
            if b < -eps || a > side.2 + eps {
                continue;
            }
            let f = m.faces[fi];
            for k in 0..3 {
                if let Some(u) = cross[k] {
                    let (a, b) = (f[k], f[(k + 1) % 3]);
                    mid.entry(edge_key(a, b)).or_insert_with(|| add_on_edge(m, a, b, u as f32));
                }
            }
        }
        if !mid.is_empty() {
            split_edges(m, &mid, |_| {});
        }
    }
    (0..m.faces.len())
        .filter(|&fi| {
            let t = m.tri(fi);
            let c = [0, 1, 2].map(|i| (t[0][i] + t[1][i] + t[2][i]) / 3.0);
            near(&t) && pick(&t) && sides.iter().all(|s| st(c, s).0 > 1e-6 && t.iter().all(|v| st(*v, s).0 > -4.0 * eps))
        })
        .collect()
}

/// İz içindeki yüzlerin bağlı parçası: çevresi (CCW) ve merkezdeki yüksekliği
pub(crate) struct Patch {
    pub faces: Vec<usize>,
    pub rim: Vec<u32>,
    pub z: f64,
    pub zmin: f64,
    pub zmax: f64,
    /// yüzü yukarı bakıyor
    pub up: bool,
}

/// Yüzleri bağlı parçalara ayırır; her biri merkezi çevreleyen tek bir disk olmalı (değilse `None`: iz kenara taşıyor)
pub(crate) fn patches(m: &Mesh, inside: &[usize], c: P2) -> Option<Vec<Patch>> {
    let mut by_edge: HashMap<(u32, u32), Vec<usize>> = HashMap::new();
    for &f in inside {
        for k in 0..3 {
            by_edge.entry(edge_key(m.faces[f][k], m.faces[f][(k + 1) % 3])).or_default().push(f);
        }
    }
    let mut seen: std::collections::HashSet<usize> = Default::default();
    let mut out = Vec::new();
    for &f0 in inside {
        if !seen.insert(f0) {
            continue;
        }
        let mut faces = vec![f0];
        let mut i = 0;
        while i < faces.len() {
            let f = m.faces[faces[i]];
            i += 1;
            for k in 0..3 {
                for &g in &by_edge[&edge_key(f[k], f[(k + 1) % 3])] {
                    if seen.insert(g) {
                        faces.push(g);
                    }
                }
            }
        }
        let tris: Vec<[u32; 3]> = faces.iter().map(|&f| m.faces[f]).collect();
        let loops = boundary_loops(&tris);
        let [rim] = loops.as_slice() else { return None };
        let mut rim = rim.clone();
        let pts: Vec<P2> = rim.iter().map(|&v| xy(m.vertices[v as usize])).collect();
        let up = signed_area(&pts) > 0.0;
        if !up {
            rim.reverse();
        }
        // çevre merkezi bir kez, geri dönmeden dolaşmalı
        let a = angles(m, &rim, c, None);
        if (a[rim.len()] - a[0] - TAU).abs() > 1e-3 || a.windows(2).any(|w| w[1] < w[0] - 1e-2) {
            return None;
        }
        // merkezdeki yükseklik: merkezi izdüşümünde içeren üçgen
        let (mut z, mut best) = (0.0, f64::MIN);
        let (mut zmin, mut zmax) = (f64::MAX, f64::MIN);
        for &f in &faces {
            let t = m.tri(f);
            for v in t {
                zmin = zmin.min(v[2] as f64);
                zmax = zmax.max(v[2] as f64);
            }
            let p = t.map(xy);
            let cr = |a: P2, b: P2, q: P2| (b[0] - a[0]) * (q[1] - a[1]) - (b[1] - a[1]) * (q[0] - a[0]);
            let ar = cr(p[0], p[1], p[2]);
            if ar.abs() < 1e-12 {
                continue;
            }
            let w = [cr(p[1], p[2], c) / ar, cr(p[2], p[0], c) / ar, cr(p[0], p[1], c) / ar];
            let least = w.iter().fold(f64::MAX, |a, &x| a.min(x));
            if least > best {
                best = least;
                z = (0..3).map(|i| w[i] * t[i][2] as f64).sum();
            }
        }
        out.push(Patch { faces, rim, z, zmin, zmax, up });
    }
    out.sort_by(|a, b| b.z.total_cmp(&a.z));
    Some(out)
}

/// Döngünün merkez çevresindeki kesintisiz açıları (n + 1 değer); `near` verilirse ilk açı ona en yakın turda başlar
fn angles(m: &Mesh, lp: &[u32], c: P2, near: Option<f64>) -> Vec<f64> {
    let at = |i: usize| {
        let p = xy(m.vertices[lp[i % lp.len()] as usize]);
        (p[1] - c[1]).atan2(p[0] - c[0])
    };
    let wrap = |d: f64| d - TAU * ((d + PI) / TAU).floor();
    let mut out = Vec::with_capacity(lp.len() + 1);
    out.push(near.map_or(at(0), |n| n + wrap(at(0) - n)));
    for i in 0..lp.len() {
        out.push(out[i] + wrap(at(i + 1) - at(i)));
    }
    out
}

/// Yeni yüz örücü: köşe ve yüz renklerini de sürdürür
pub(crate) struct Weave<'a> {
    pub m: &'a mut Mesh,
    pub center: P2,
    /// yüz yönünü ters çevir
    pub rev: bool,
    pub color: Rgba,
}

impl Weave<'_> {
    pub fn ring(&mut self, pts: &[P2], z: f64) -> Vec<u32> {
        pts.iter()
            .map(|p| {
                self.m.vertices.push([p[0] as f32, p[1] as f32, z as f32]);
                if let Some(c) = self.m.colors.as_mut() {
                    c.push(self.color);
                }
                (self.m.vertices.len() - 1) as u32
            })
            .collect()
    }

    pub fn face(&mut self, t: [u32; 3]) {
        if t[0] == t[1] || t[1] == t[2] || t[0] == t[2] {
            return;
        }
        self.m.faces.push(if self.rev { [t[0], t[2], t[1]] } else { t });
        if let Some(c) = self.m.face_colors.as_mut() {
            c.push(self.color);
        }
    }

    /// Merkezi çevreleyen iki CCW döngü arasına duvar örer. `rev` yokken: `b` üstteyse yüzler dışa bakar.
    pub fn wall(&mut self, a: &[u32], b: &[u32]) {
        let aa = angles(self.m, a, self.center, None);
        let start = {
            let bb = angles(self.m, b, self.center, Some(aa[0]));
            let near = |x: f64| (x - aa[0] - TAU * ((x - aa[0]) / TAU).round()).abs();
            (0..b.len()).min_by(|&i, &j| near(bb[i]).total_cmp(&near(bb[j]))).unwrap()
        };
        let b: Vec<u32> = b[start..].iter().chain(&b[..start]).copied().collect();
        let bb = angles(self.m, &b, self.center, Some(aa[0]));
        let (mut i, mut j) = (0, 0);
        while i < a.len() || j < b.len() {
            let (ai, bj) = (a[i % a.len()], b[j % b.len()]);
            if j == b.len() || (i < a.len() && aa[i + 1] <= bb[j + 1]) {
                self.face([ai, a[(i + 1) % a.len()], bj]);
                i += 1;
            } else {
                self.face([ai, b[(j + 1) % b.len()], bj]);
                j += 1;
            }
        }
    }

    /// Döngüyü düz kapakla kapatır (`rev` yokken yukarı bakar)
    pub fn cap(&mut self, a: &[u32]) {
        let n = a.len() as f64;
        let c = a.iter().fold([0.0; 3], |s, &i| {
            let v = self.m.vertices[i as usize];
            [0, 1, 2].map(|k| s[k] + v[k] as f64 / n)
        });
        let o = self.ring(&[[c[0], c[1]]], c[2])[0];
        for k in 0..a.len() {
            self.face([a[k], a[(k + 1) % a.len()], o]);
        }
    }
}

/// Yüzün rengi (yüz ya da köşe renkli modelde)
pub(crate) fn face_color(m: &Mesh, f: usize) -> Rgba {
    match (&m.face_colors, &m.colors) {
        (Some(c), _) => c[f],
        (_, Some(c)) => c[m.faces[f][0] as usize],
        _ => DEFAULT_COLOR,
    }
}

pub(crate) fn remove_faces(m: &mut Mesh, faces: impl Iterator<Item = usize>) {
    let mut del = vec![false; m.faces.len()];
    for f in faces {
        del[f] = true;
    }
    let mut i = 0;
    m.retain_faces(|_| {
        i += 1;
        !del[i - 1]
    });
}

pub(crate) const EMPTY: &str = "Var olan delik bundan geniş, burada delinecek malzeme yok. Önce deliği doldurun ya da çapı büyütün.";

/// Çıkarma modelden bir şey aldı mı
pub(crate) fn cuts(before: &Mesh, after: &Mesh) -> bool {
    let v = |m: &Mesh| crate::stats::compute(m).volume.abs();
    v(before) - v(after) > 1e-6 * v(before) + 1e-4
}

/// `drill` gibi; delik kenara ya da başka deliğe denk gelirse gövde çıkararak deler, kapalı olmayan modeli önce onarır.
/// Dönen sayı: yüzey baştan örüldüyse ızgara adımı (bkz. `boolean_any`)
pub fn drill_any(m: &mut Mesh, p: [f32; 3], n: [f32; 3], dia: f32, depth: f32, sides: usize) -> Result<Option<f32>, String> {
    let closed = |m: &Mesh| crate::stats::compute(m).watertight;
    let mut quick = m.clone();
    let first = match drill(&mut quick, p, n, dia, depth, sides) {
        // çok ince üçgenlerde duvar açık kalabiliyor: o zaman gövde çıkarılır
        Ok(()) if closed(&quick) || !closed(m) => {
            *m = quick;
            return Ok(None);
        }
        Ok(()) => "Delik örülemedi".to_string(),
        Err(e) if !(dia > 0.05 && depth.is_finite()) || n.iter().all(|x| x.abs() < 1e-9) => return Err(e),
        Err(e) => e,
    };
    let mut fixed = m.clone();
    super::repair::auto_repair(&mut fixed);
    let mut quick = fixed.clone();
    if drill(&mut quick, p, n, dia, depth, sides).is_ok() && (closed(&quick) || !closed(&fixed)) {
        *m = quick;
        return Ok(None);
    }
    let n = normalize(n);
    if super::centre::bore(&fixed, p, n).is_some_and(|(r, _)| sides < 3 && 2.0 * r.radius >= dia - 0.01) {
        return Err(EMPTY.into());
    }
    let wide = if sides < 3 { dia / 2.0 } else { dia / 2.0 / (PI / sides as f64).cos() as f32 };
    // var olan deliğin üstünden: ilk duvar deliğin çevresinden ölçülür
    let wall = if depth < 0.0 { super::centre::first_wall(&fixed, p, n, wide * 0.98).ok_or(first.clone())? + 0.2 } else { 0.0 };
    let r = align(n, [0., 0., 1.]);
    let back = [0, 1, 2].map(|i| [r[0][i], r[1][i], r[2][i]]);
    let rad = dia as f64 / 2.0;
    let (rad, sides) = if sides < 3 { (rad, segments(rad)) } else { (rad / (PI / sides as f64).cos(), sides) };
    // eğik yüzeyde deliğin üstü açık kalmasın
    let over = dia * 0.5 + 0.5;
    let down = if depth > 0.0 { depth } else if wall > 0.0 { wall } else { crate::mesh::len(m.aabb().size()) + 1.0 };
    let mut tool = super::shapes::cylinder(rad as f32, rad as f32, down + over, sides);
    tool.translate([0.0, 0.0, -down]);
    tool.transform(back, p);
    let (out, h) = super::boolean::boolean_any(&fixed, &tool, super::boolean::Kind::Subtract).map_err(|_| first)?;
    if !cuts(&fixed, &out) {
        return Err(EMPTY.into());
    }
    let mut out = out;
    if closed(&fixed) && !closed(&out) {
        super::repair::auto_repair(&mut out);
    }
    // delik kenarında kopan kırıntılar
    if crate::stats::compute(&out).shells > crate::stats::compute(&fixed).shells {
        let parts = super::repair::split_solids(&out);
        let mut keep = parts.iter().filter(|x| crate::stats::compute(x).volume.abs() > 0.5);
        if let Some(mut w) = keep.next().cloned() {
            keep.for_each(|x| super::append(&mut w, x));
            out = w;
        }
    }
    *m = out;
    Ok(h)
}

/// `p` noktasından `n` yüzey normalinin tersine `dia` çaplı delik deler. `depth` 0 ise karşı yüze kadar,
/// negatifse yalnız ilk duvardan (içi boş parçada boşluğa açılır).
/// `sides` 0 ise daire, değilse o kadar köşeli düzgün çokgen (çap: içe teğet daire).
pub fn drill(m: &mut Mesh, p: [f32; 3], n: [f32; 3], dia: f32, depth: f32, sides: usize) -> Result<(), String> {
    if !(dia > 0.05 && depth.is_finite()) || n.iter().all(|x| x.abs() < 1e-9) {
        return Err("Geçersiz delik ölçüsü".into());
    }
    let r = align(normalize(n), [0., 0., 1.]);
    let back = [0, 1, 2].map(|i| [r[0][i], r[1][i], r[2][i]]);
    let mut t = m.clone();
    t.transform(r, [0.0; 3]);
    let q = [0, 1, 2].map(|i| (0..3).map(|k| r[i][k] as f64 * p[k] as f64).sum::<f64>());
    let c = [q[0], q[1]];
    let rad = dia as f64 / 2.0;
    let poly = if sides < 3 { circle(c, rad, segments(rad)) } else { circle(c, rad / (PI / sides as f64).cos(), sides) };
    let inside = imprint(&mut t, &poly, |_| true);
    let edge = "Delik parçanın kenarına ya da başka bir deliğe denk geliyor. Çapı küçültün ya da yerini değiştirin.";
    let ps = patches(&t, &inside, c).ok_or(edge)?;
    // tıklanan yüzden başlayıp aşağı in
    let first = (0..ps.len()).filter(|&i| ps[i].up).min_by(|&a, &b| (ps[a].z - q[2]).abs().total_cmp(&(ps[b].z - q[2]).abs())).ok_or(edge)?;
    let floor = if depth > 0.0 { q[2] - depth as f64 } else { f64::MIN };
    let ps = &ps[first..];
    if ps.iter().enumerate().any(|(i, p)| p.up != (i % 2 == 0)) {
        return Err("Model burada kapalı değil. Önce onarın.".into());
    }
    let used = if depth < 0.0 { ps.len().min(2) } else { ps.iter().filter(|p| p.z > floor).count() };
    let blind = depth > 0.0;
    // açık yüzeyde deliğin çıkacağı karşı duvar yok
    if !blind && used % 2 == 1 {
        return Err("Model burada kapalı değil. Önce onarın.".into());
    }
    if blind && (ps[..used].iter().any(|p| p.zmin < floor + 0.02) || ps[used..].iter().any(|p| p.zmax > floor - 0.02)) {
        return Err("Delik tabanı yüzeye değiyor. Derinliği değiştirin.".into());
    }
    let color = face_color(&t, ps[0].faces[0]);
    remove_faces(&mut t, ps[..used].iter().flat_map(|p| p.faces.iter().copied()));
    let mut w = Weave { m: &mut t, center: c, rev: true, color };
    for pair in ps[..used].chunks(2) {
        if let [top, bottom] = pair {
            w.wall(&bottom.rim, &top.rim);
        } else {
            let ring = w.ring(&poly, floor);
            w.wall(&ring, &pair[0].rim);
            w.rev = false;
            w.cap(&ring);
        }
    }
    t.compact();
    t.transform(back, [0.0; 3]);
    *m = t;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::io::tests::cube;
    use crate::stats::compute;

    fn block() -> Mesh {
        let mut m = cube();
        crate::ops::transform::scale(&mut m, [40., 30., 10.]).unwrap();
        m
    }

    #[test]
    fn drill_through_and_blind() {
        for (sides, area) in [(0, None), (6, Some(2.0 * 3f64.sqrt() * 9.0))] {
            let b = block();
            let bb = b.aabb();
            let (c, v) = (bb.center(), compute(&b).volume);
            // köşegen kenarının üstü de dahil farklı yerler, iki yönden
            for (p, n, h) in [
                ([c[0], c[1], bb.max[2]], [0., 0., 1.], 10.0),
                ([c[0] + 7.3, c[1] - 4.1, bb.max[2]], [0., 0., 1.], 10.0),
                ([bb.min[0], c[1], c[2]], [-1., 0., 0.], 40.0),
            ] {
                let seg = segments(3.0) as f64;
                let a = area.unwrap_or(0.5 * seg * 9.0 * (TAU / seg).sin());
                for depth in [0.0f32, 4.0] {
                    let mut m = b.clone();
                    drill(&mut m, p, n, 6.0, depth, sides).unwrap();
                    let s = compute(&m);
                    assert!(s.watertight && s.flipped_edges == 0, "{s:?}");
                    let want = a * if depth > 0.0 { depth as f64 } else { h };
                    assert!((v as f64 - s.volume as f64 - want).abs() < want * 5e-3, "{} {want}", v as f64 - s.volume as f64);
                }
            }
            assert!(drill(&mut b.clone(), [bb.max[0] - 1.0, c[1], bb.max[2]], [0., 0., 1.], 6.0, 0.0, 0).is_err());
        }
    }

    #[test]
    fn drill_curved_and_colored() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../samples/torus_renkli.ply");
        let Ok(mut m) = crate::io::load(std::path::Path::new(path)) else { return };
        let bb = m.aabb();
        let v = compute(&m).volume;
        // torusun yanından, iki et kalınlığını da geçerek
        let c = bb.center();
        drill(&mut m, [bb.max[0], c[1], c[2]], [1., 0., 0.], 4.0, 0.0, 0).unwrap();
        let s = compute(&m);
        assert!(s.watertight && s.flipped_edges == 0, "{s:?}");
        assert!(((v - s.volume) as f64 - PI * 4.0 * 40.0).abs() < 15.0, "{}", v - s.volume);
        assert_eq!(m.colors.as_ref().unwrap().len(), m.vertices.len());
    }

    /// Karşı duvarı eksik modelde delik tabanı sonsuza gitmez
    #[test]
    fn drill_without_a_far_wall() {
        let mut m = crate::ops::shapes::make(crate::ops::shapes::Shape::Box, [20.0; 3], 4).unwrap();
        let keep: Vec<bool> = m.faces.iter().map(|f| f.iter().any(|&v| m.vertices[v as usize][2] > 0.1)).collect();
        let mut k = keep.iter();
        m.faces.retain(|_| *k.next().unwrap());
        for depth in [0.0, -1.0] {
            for n in [[0.0, 0.0, 1.0], [0.2, 0.1, 1.0]] {
                assert!(drill(&mut m.clone(), [0.0, 0.0, 20.0], n, 5.0, depth, 0).is_err());
                let mut w = m.clone();
                if drill_any(&mut w, [0.0, 0.0, 20.0], n, 5.0, depth, 0).is_ok() {
                    let b = w.aabb();
                    assert!((0..3).all(|i| b.min[i] > -10.5 && b.max[i] < 20.5), "{depth} {n:?} {b:?}");
                }
            }
        }
    }

    /// `DRILL_FILE`: gerçek modelde yüzeyin dört bir yanından delme
    #[test]
    #[ignore]
    fn drill_file() {
        let m = crate::io::load(std::path::Path::new(&std::env::var("DRILL_FILE").unwrap())).unwrap();
        let bb = m.aabb();
        let size = crate::mesh::len(bb.size());
        let (mut ok, mut no) = (0, 0);
        for k in 0..40 {
            let f = m.faces[k * m.faces.len() / 40].map(|v| m.vertices[v as usize]);
            let p = [0, 1, 2].map(|i| (f[0][i] + f[1][i] + f[2][i]) / 3.0);
            let n = normalize(crate::mesh::cross(crate::mesh::sub(f[1], f[0]), crate::mesh::sub(f[2], f[0])));
            for depth in [0.0, -1.0] {
                let mut w = m.clone();
                match drill_any(&mut w, p, n, 5.0, depth, 0) {
                    Ok(_) => {
                        assert!(w.vertices.iter().flatten().all(|x| x.is_finite()), "{p:?} {n:?} {depth}");
                        assert!(crate::mesh::len(w.aabb().size()) < size * 1.02, "{p:?} {n:?} {depth}");
                        ok += 1;
                    }
                    Err(_) => no += 1,
                }
            }
        }
        println!("açıldı {ok}, reddedildi {no}");
    }

    #[test]
    fn drill_over_an_edge() {
        let cube = crate::ops::shapes::make(crate::ops::shapes::Shape::Box, [20.0; 3], 4).unwrap();
        for (depth, want) in [(0.0, 8000.0 - 20.0 * PI * 9.0 / 2.0), (5.0, 8000.0 - 5.0 * PI * 9.0 / 2.0)] {
            // merkezi tam kenarda: yarım silindir çıkar
            let mut m = cube.clone();
            assert!(drill(&mut m.clone(), [10.0, 0.0, 20.0], [0.0, 0.0, 1.0], 6.0, depth, 0).is_err());
            drill_any(&mut m, [10.0, 0.0, 20.0], [0.0, 0.0, 1.0], 6.0, depth, 0).unwrap();
            let s = crate::stats::compute(&m);
            assert!(s.watertight && (s.volume as f64 - want).abs() < 3.0, "{} {want}", s.volume);
        }
    }
}
