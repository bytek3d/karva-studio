//! STEP (.step/.stp) okuyucu: B-rep katıları truck ile üçgenlere çevrilir, program bundan sonra yalnız üçgen ağla çalışır.
//! truck bozuk dosyada panikleyebilir (yayın derlemesinde panik programı kapatır); bu yüzden çeviri ayrı bir işlemde
//! koşar: `--step-convert girdi çıktı.stl` (işlemi uygulama başlatır). Gezgin önizlemesi de aynı komutu kullanır.
use crate::mesh::Mesh;
use doc::Doc;

mod doc;
mod face;
use nalgebra::Point3 as P3;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;
use rayon::prelude::*;
use truck_meshalgo::prelude::*;
use truck_stepio::r#in::{alias::{Curve3D, ElementarySurface, Surface}, Table};

pub const CONVERT_ARG: &str = "--step-convert";
const NO_SOLID: &str = "STEP dosyasında katı ya da yüzey modeli bulunamadı";

pub struct StepMesh {
    /// mm biriminde, her gövde ayrı
    pub bodies: Vec<Mesh>,
    /// çevrilemeyen ya da yüzeyinden sapan yüz sayısı
    pub bad_faces: usize,
}

// ------------------------------------------------------------------ üçgenleme
type Tri = [Point3; 3];

/// Silindir / koni yüzü mü (doğrularla örülebilen dönel yüzey)
fn is_ruled_round(s: &Surface) -> bool {
    matches!(s, Surface::ElementarySurface(e) if matches!(**e, ElementarySurface::CylindricalSurface(_) | ElementarySurface::ConicalSurface(_)))
}

/// Eğri temel yüzey (silindir, koni, küre, simit): sapma ölçülür
fn is_round(s: &Surface) -> bool {
    matches!(s, Surface::ElementarySurface(e) if !matches!(**e, ElementarySurface::Plane(_)))
}

/// Kendi başına kapanan yüzey (küre, simit)
fn is_whole(s: &Surface) -> bool {
    matches!(s, Surface::ElementarySurface(e) if matches!(**e, ElementarySurface::Sphere(_) | ElementarySurface::ToroidalSurface(_)))
}

/// Üçgen kenarlarının ortası yüzeyden en çok ne kadar uzak
fn deviation(s: &Surface, tris: &[Tri]) -> f64 {
    let mut w = 0f64;
    for t in tris {
        for (a, b) in [(0, 1), (1, 2), (2, 0)] {
            let h = t[a] + (t[b] - t[a]) * 0.5;
            if let Some((u, v)) = s.search_nearest_parameter(h, None, 100) {
                w = w.max((s.subs(u, v) - h).magnitude());
            }
        }
    }
    w
}

/// Silindir / koni duvarı iki tam çevrim arasında kalıyorsa (dikişsiz delik) duvar iki çevrim arasına örülür.
/// truck bu yüzlerde kimi zaman delik ağzını yelpaze gibi kapatıyor.
fn band(s: &Surface, loops: &[Vec<Point3>]) -> Option<Vec<Tri>> {
    use std::f64::consts::TAU;
    let [a, b] = loops else { return None };
    let on_u = s.u_period().is_some();
    // çevrimi açıya göre artan sıraya koy: (açı, nokta), ilk nokta sonda bir tur ötede tekrar
    let unroll = |l: &[Point3]| -> Option<Vec<(f64, Point3)>> {
        let ang = |p: Point3| s.search_parameter(p, None, 100).or_else(|| s.search_nearest_parameter(p, None, 100)).map(|(u, v)| if on_u { u } else { v });
        let mut v: Vec<(f64, Point3)> = Vec::with_capacity(l.len() + 1);
        for &p in l.iter().chain(l.first()) {
            let mut t = ang(p)?;
            if let Some(&(q, _)) = v.last() {
                t += ((q - t) / TAU).round() * TAU;
            }
            v.push((t, p));
        }
        let turn = v.last()?.0 - v[0].0;
        if (turn.abs() - TAU).abs() > 1e-3 {
            return None;
        }
        if turn < 0.0 {
            v.reverse();
        }
        v.windows(2).all(|w| w[1].0 >= w[0].0 - 1e-6).then_some(v)
    };
    let (a, b) = (unroll(a)?, unroll(b)?);
    // b, a'nın başlangıç açısından başlasın
    let n = b.len() - 1;
    let k = (0..n).min_by(|&i, &j| {
        let d = |i: usize| ((b[i].0 - a[0].0 + TAU / 2.0).rem_euclid(TAU) - TAU / 2.0).abs();
        d(i).total_cmp(&d(j))
    })?;
    let off = ((a[0].0 - b[k].0) / TAU).round() * TAU;
    let b: Vec<(f64, Point3)> = (0..=n).map(|i| (b[(k + i) % n].0 + off + if k + i >= n { TAU } else { 0.0 }, b[(k + i) % n].1)).collect();
    let (mut i, mut j, mut out) = (0, 0, Vec::with_capacity(a.len() + b.len()));
    while i + 1 < a.len() || j + 1 < b.len() {
        let step_a = j + 1 >= b.len() || (i + 1 < a.len() && a[i + 1].0 <= b[j + 1].0);
        let t = if step_a { [a[i].1, a[i + 1].1, b[j].1] } else { [a[i].1, b[j + 1].1, b[j].1] };
        if step_a { i += 1 } else { j += 1 }
        out.push(t);
    }
    // yön: yüzeyin kendi normaliyle aynı
    let mut side = 0.0;
    for t in &out {
        let c = t[0] + ((t[1] - t[0]) + (t[2] - t[0])) / 3.0;
        if let Some((u, v)) = s.search_nearest_parameter(c, None, 100) {
            side += (t[1] - t[0]).cross(t[2] - t[0]).dot(s.normal(u, v));
        }
    }
    if side < 0.0 {
        out.iter_mut().for_each(|t| t.swap(1, 2));
    }
    Some(out)
}

/// Komşu yüzlerin ortak kenarı mikron farkıyla ayrı çıkıyor: köşeler `r` içindeki ilk noktaya (önce kenar noktaları) oturtulur.
fn weld(tris: &mut Vec<Tri>, edge_pts: impl Iterator<Item = Point3>, r: f64) {
    let mut grid: HashMap<[i64; 3], Vec<Point3>> = HashMap::new();
    let mut snap = |p: Point3| -> Point3 {
        let c = [0, 1, 2].map(|k| (p[k] / r).floor() as i64);
        let mut best: Option<(f64, Point3)> = None;
        for n in 0..27i64 {
            let key = [c[0] + n % 3 - 1, c[1] + n / 3 % 3 - 1, c[2] + n / 9 - 1];
            for q in grid.get(&key).into_iter().flatten() {
                let d = (*q - p).magnitude();
                if d <= r && best.map_or(true, |b| d < b.0) {
                    best = Some((d, *q));
                }
            }
        }
        match best {
            Some((_, q)) => q,
            None => {
                grid.entry(c).or_default().push(p);
                p
            }
        }
    };
    edge_pts.for_each(|p| {
        snap(p);
    });
    tris.iter_mut().flatten().for_each(|p| *p = snap(*p));
    tris.retain(|t| t[0] != t[1] && t[1] != t[2] && t[0] != t[2]);
}

/// Kenarın `p`den `q`ya noktaları. Serbest eğrinin düğüm dizisi uçlardan taşabilir (kapalı eğri) ve eğri kenardan uzun
/// olabilir: truck ikisini de olduğu gibi çizer, burada geçerli aralığa ve uçlara kırpılır.
fn polyline(c: &Curve3D, p: Point3, q: Point3, tol: f64) -> Vec<Point3> {
    let knots = match c {
        Curve3D::BSplineCurve(b) => Some((b.knot_vec(), b.degree(), b.control_points().len())),
        Curve3D::NurbsCurve(b) => Some((b.non_rationalized().knot_vec(), b.non_rationalized().degree(), b.non_rationalized().control_points().len())),
        _ => None,
    };
    let piece = |a: f64, b: f64| PolylineCurve::from_curve(c, (a, b), tol).0;
    let Some((k, d, n)) = knots.filter(|(k, d, n)| k.len() > *n && *n > *d) else {
        let (a, b) = c.range_tuple();
        return piece(a, b);
    };
    let (lo, hi) = (k[d], k[n]);
    let near = |a: Point3, b: Point3| (a - b).magnitude() < tol * 0.2;
    let (start, end) = (c.subs(lo), c.subs(hi));
    if near(start, p) && near(end, q) {
        return piece(lo, hi);
    }
    // en yakın nokta: önce örnekle, sonra altın oranla daralt
    let find = |x: Point3| {
        let m = (n * 8).max(64);
        let at = |i: usize| lo + (hi - lo) * i as f64 / m as f64;
        let i = (0..=m).min_by(|&a, &b| (c.subs(at(a)) - x).magnitude().total_cmp(&(c.subs(at(b)) - x).magnitude())).unwrap_or(0);
        let (mut a, mut b) = (at(i.saturating_sub(1)), at((i + 1).min(m)));
        for _ in 0..60 {
            let (u, v) = (a + (b - a) * 0.382, a + (b - a) * 0.618);
            if (c.subs(u) - x).magnitude() < (c.subs(v) - x).magnitude() { b = v } else { a = u }
        }
        (a + b) / 2.0
    };
    let shut = near(start, end);
    let (a, b) = (find(p), if near(p, q) { f64::NAN } else { find(q) });
    let eps = (hi - lo) * 1e-6;
    if b > a + eps {
        return piece(a, b);
    }
    if !shut {
        return piece(lo, hi);
    }
    // kapalı eğride başlangıcın üstünden geçilir
    let b = if b.is_nan() { a } else { b };
    let mut l = if hi - a > eps { piece(a, hi) } else { Vec::new() };
    if b - lo > eps {
        l.pop();
        l.extend(piece(lo, b));
    }
    l
}

/// Yüzün bir sınır halkası; son nokta ilkini yinelemez
fn ring(edges: &[Vec<Point3>], w: impl Iterator<Item = (usize, bool)>) -> Vec<Point3> {
    let mut l: Vec<Point3> = Vec::new();
    for e in w {
        let Some(edge) = edges.get(e.0) else { continue };
        let mut pts = edge.clone();
        if !e.1 {
            pts.reverse();
        }
        pts.pop();
        l.append(&mut pts);
    }
    l.dedup();
    l
}

/// truck'ın ördüğü yüz; yüzeyden sapıyorsa duvar olarak yeniden örülür, o da olmazsa ikinci değer `false`
fn by_truck(src: &Surface, made: Option<&PolygonMesh>, loops: &[Vec<Point3>], tol: f64) -> (Vec<Tri>, bool) {
    let t: Vec<Tri> = made.map_or(Vec::new(), |m| m.faces().triangle_iter().map(|t| [0, 1, 2].map(|k| m.positions()[t[k].pos])).collect());
    if !t.is_empty() && (!is_round(src) || deviation(src, &t) <= tol * 4.0) {
        return (t, true);
    }
    match Some(src).filter(|s| is_ruled_round(s)).and_then(|s| band(s, loops)) {
        Some(b) => (b, true),
        None => (t, false),
    }
}

pub fn parse_step(data: &[u8]) -> Result<StepMesh, String> {
    let src = String::from_utf8_lossy(data);
    let src = src.trim_start_matches('\u{FEFF}').trim_start();
    // hesap mm'de yapılır
    let raw = Doc::parse(src);
    let own = raw.unit_mm();
    let src = &doc::tidy(src, own);
    let ex = ruststep::parser::parse(src).map_err(|_| "STEP dosyası okunamadı (biçim hatalı ya da dosya eksik)".to_string())?;
    let doc = Doc::parse(src);
    let mut groups: BTreeMap<(usize, usize), (bool, Vec<Mesh>)> = BTreeMap::new();
    let mut bad = 0usize;
    let mut solid: HashMap<u64, Vec<Tri>> = HashMap::new();
    let mut tables = Vec::new();
    for d in &ex.data {
        tables.push(Table::from_data_section(d));
    }
    let mut shells = Vec::new();
    for t in &tables {
        for (&id, sh) in &t.shell {
            match t.to_compressed_shell(sh) {
                Ok(mut c) => {
                    // kenarı okunamayan yüz truck'ı çökertiyor: yalnız o yüz atılsın, dosya açılsın
                    // kenarsız yüz yalnız tam küre / simitte anlamlıdır
                    c.faces.retain(|f| if f.boundaries.is_empty() { is_whole(&f.surface) } else { f.boundaries.iter().all(|w| !w.is_empty()) });
                    // desteklenmeyen yüzey türleri sessizce atlanıyor: dosyadaki sayıyla karşılaştır
                    bad += doc.refs(id).len().saturating_sub(c.faces.len());
                    shells.push((id, c));
                }
                Err(_) => bad += doc.refs(id).len().max(1),
            }
        }
    }
    let meshes = raw.meshes();
    if shells.is_empty() && meshes.is_empty() {
        return Err(NO_SOLID.into());
    }
    let (mut lo, mut hi) = ([f64::MAX; 3], [f64::MIN; 3]);
    for p in shells.iter().flat_map(|s| &s.1.vertices) {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    let diam = (0..3).map(|k| (hi[k] - lo[k]).max(0.0).powi(2)).sum::<f64>().sqrt();
    let tol = (diam * 3e-4).clamp(0.005, 0.05);
    for (id, c) in &shells {
        // ortak kenarın noktaları bir kez hesaplanır: iki yüz de aynılarını kullanır, dikiş açılmaz
        let edges: Vec<Vec<Point3>> = c
            .edges
            .par_iter()
            .map(|e| {
                let line = |tol: f64| polyline(&e.curve, c.vertices[e.vertices.0], c.vertices[e.vertices.1], tol);
                let mut l = line(tol);
                let long: f64 = l.windows(2).map(|w| (w[1] - w[0]).magnitude()).sum();
                // küçük delik de yuvarlak kalsın
                if l.len() > 2 && long * 8e-4 < tol {
                    l = line((long * 8e-4).max(tol * 0.05));
                }
                let n = l.len();
                if n > 1 {
                    l[0] = c.vertices[e.vertices.0];
                    l[n - 1] = c.vertices[e.vertices.1];
                }
                l
            })
            .collect();
        let made: Vec<Option<Vec<Tri>>> = c
            .faces
            .par_iter()
            .map(|f| {
                let loops: Vec<Vec<Point3>> = f.boundaries.iter().map(|w| ring(&edges, w.iter().map(|e| (e.index, e.orientation)))).collect();
                let long = f.boundaries.iter().flatten().filter_map(|e| edges.get(e.index)).filter(|l| l.len() > 2).map(|l| l.windows(2).map(|w| (w[1] - w[0]).magnitude()).sum::<f64>()).fold(0.0, f64::max);
                let fine = if long > 0.0 { (long * 8e-4).clamp(tol * 0.05, tol) } else { tol };
                face::face(&f.surface, &loops, fine * 2.5)
            })
            .collect();
        // örülemeyen yüzler truck'a kalır
        let left: Vec<usize> = (0..made.len()).filter(|&i| made[i].is_none()).collect();
        let mut all: Vec<Tri> = Vec::new();
        for (f, t) in c.faces.iter().zip(made) {
            all.extend(t.into_iter().flatten().map(|t| if f.orientation { t } else { [t[0], t[2], t[1]] }));
        }
        if !left.is_empty() {
            let mut rest = c.clone();
            rest.faces = left.iter().map(|&i| c.faces[i].clone()).collect();
            // truck, yarıçapı paydan küçük küre ve simitte durur
            let small = rest.faces.iter().filter(|f| is_whole(&f.surface)).map(|f| {
                let mid = |r: Option<(f64, f64)>| r.map_or(0.0, |r| (r.0 + r.1) / 2.0);
                let (u, v) = f.surface.try_range_tuple();
                let (u, v) = (mid(u), mid(v));
                f.surface.uder(u, v).magnitude().min(f.surface.vder(u, v).magnitude())
            });
            let tol = small.fold(tol, |t, r| t.min(r * 0.1)).max(1e-5);
            let p = rest.robust_triangulation(tol);
            let edges: Vec<Vec<Point3>> = p.edges.iter().map(|e| e.curve.0.clone()).collect();
            for (f, src) in p.faces.iter().zip(&rest.faces) {
                let loops: Vec<Vec<Point3>> = f.boundaries.iter().map(|w| ring(&edges, w.iter().map(|e| (e.index, e.orientation)))).collect();
                let (t, ok) = by_truck(&src.surface, f.surface.as_ref(), &loops, tol);
                bad += !ok as usize;
                all.extend(t.into_iter().map(|t| if f.orientation { t } else { [t[0], t[2], t[1]] }));
            }
        }
        all.retain(|t| t.iter().all(|p| (0..3).all(|k| p[k].is_finite())));
        weld(&mut all, edges.iter().flatten().copied(), 2e-3);
        solid.insert(*id, all);
    }
    let ids: HashSet<u64> = solid.keys().copied().collect();
    let owner = doc.solid_of(&ids);
    let mut order: Vec<u64> = Vec::new();
    let mut seen: HashMap<u64, usize> = HashMap::new();
    for (id, m) in doc.instances(&ids) {
        let mirror = m.determinant() < 0.0;
        let tris = solid[&id].iter().map(|t| if mirror { [t[0], t[2], t[1]] } else { *t }).map(|t| {
            t.map(|p| {
                let q = m.transform_point(&P3::new(p.x, p.y, p.z));
                [q.x as f32, q.y as f32, q.z as f32]
            })
        });
        let Ok(mesh) = Mesh::from_triangle_soup(tris.filter(|t| t.iter().flatten().all(|c| c.is_finite()))) else { continue };
        let (solid, closed) = owner[&id];
        // aynı parçanın her yerleşimi ayrı gövdedir
        let nth = *seen.entry(id).and_modify(|n| *n += 1).or_insert(0);
        let place = order.iter().position(|&x| x == solid).unwrap_or_else(|| {
            order.push(solid);
            order.len() - 1
        });
        groups.entry((place, nth)).or_insert((closed, Vec::new())).1.push(mesh);
    }
    let mut bodies: Vec<Mesh> = groups.into_values().collect::<Vec<_>>().into_par_iter().map(|(closed, shells)| whole(shells, closed)).collect();
    bodies.extend(meshes.into_iter().filter_map(|t| Mesh::from_triangle_soup(t.into_iter().map(|t| t.map(|p| p.map(|x| (x * own) as f32)))).ok()));
    bodies.retain(|m| !m.faces.is_empty());
    if bodies.is_empty() {
        return Err(NO_SOLID.into());
    }
    Ok(StepMesh { bodies, bad_faces: bad })
}

/// Bir katının kabukları tek gövde olur: dış kabuk dışa, boşluklar içe bakar. Katıda kalan küçük açıklar kapatılır
fn whole(mut shells: Vec<Mesh>, closed: bool) -> Mesh {
    let volume = |m: &Mesh| (0..m.faces.len()).map(|f| crate::stats::signed_volume(m.tri(f))).sum::<f64>();
    if closed {
        for m in &mut shells {
            let s = crate::stats::compute(m);
            if s.open_edges + s.non_manifold_edges > 0 {
                let mut fixed = m.clone();
                crate::ops::repair::auto_repair(&mut fixed);
                if fixed.faces.len() * 2 > m.faces.len() {
                    *m = fixed;
                }
            }
        }
        shells.sort_by(|a, b| volume(b).abs().total_cmp(&volume(a).abs()));
        for (i, m) in shells.iter_mut().enumerate() {
            if (volume(m) < 0.0) != (i > 0) {
                m.faces.iter_mut().for_each(|f| f.swap(1, 2));
            }
        }
    }
    let mut out = Mesh::default();
    for m in shells {
        let k = out.vertices.len() as u32;
        out.vertices.extend(m.vertices);
        out.faces.extend(m.faces.iter().map(|f| f.map(|i| i + k)));
    }
    out
}

// ------------------------------------------------------------------ ayrı işlem
/// `--step-convert girdi çıktı.stl`: sonuç koddadır (0 tamam, 1 hata); ayrıntı standart çıktıya yazılır.
pub fn run_convert(input: &Path, output: &Path) -> i32 {
    #[cfg(windows)]
    {
        #[link(name = "kernel32")]
        extern "system" {
            fn SetErrorMode(m: u32) -> u32;
        }
        unsafe { SetErrorMode(0x0001 | 0x0002) }; // çökerse Windows hata penceresi çıkmasın
    }
    use std::io::Write;
    let r = std::fs::read(input)
        .map_err(|e| format!("Dosya açılamadı: {e}"))
        .and_then(|d| parse_step(&d))
        .and_then(|m| write_stl(&m.bodies, output).map(|_| m.bad_faces));
    let (code, msg) = match r {
        Ok(n) => (0, n.to_string()),
        Err(e) => (1, e),
    };
    let _ = std::io::stdout().write_all(msg.as_bytes());
    let _ = std::io::stdout().flush();
    code
}

/// Gövdenin sırası üçgenin sonundaki boş iki bayta yazılır: Gezgin önizlemesi dosyayı olağan STL gibi okur, uygulama ayırır
fn write_stl(bodies: &[Mesh], output: &Path) -> Result<(), String> {
    let count: usize = bodies.iter().map(|m| m.faces.len()).sum();
    let mut b = Vec::with_capacity(84 + count * 50);
    b.resize(80, b' ');
    b.extend_from_slice(&(count as u32).to_le_bytes());
    for (i, m) in bodies.iter().enumerate() {
        for f in 0..m.faces.len() {
            b.extend_from_slice(&[0u8; 12]);
            m.tri(f).iter().flatten().for_each(|c| b.extend_from_slice(&c.to_le_bytes()));
            b.extend_from_slice(&(i.min(MAX_BODIES - 1) as u16).to_le_bytes());
        }
    }
    std::fs::write(output, b).map_err(|e| format!("Geçici STL yazılamadı: {e}"))
}

/// Bundan çok gövdede kalanlar tek modelde toplanır (vidalarıyla gelen montajda liste taşmasın)
const MAX_BODIES: usize = 200;

/// `run_convert` çıktısını gövdelerine ayırarak okur
pub fn read_bodies(path: &Path) -> Result<Vec<Mesh>, String> {
    let b = std::fs::read(path).map_err(|e| format!("Dosya açılamadı: {e}"))?;
    let mut out: Vec<Vec<[[f32; 3]; 3]>> = vec![Vec::new(); MAX_BODIES];
    for t in b[b.len().min(84)..].chunks_exact(50) {
        let x = |i: usize| f32::from_le_bytes([t[i], t[i + 1], t[i + 2], t[i + 3]]);
        let body = u16::from_le_bytes([t[48], t[49]]) as usize;
        out[body.min(MAX_BODIES - 1)].push([0, 1, 2].map(|v| [0, 1, 2].map(|k| x(12 + v * 12 + k * 4))));
    }
    out.into_iter().filter(|t| !t.is_empty()).map(|t| Mesh::from_triangle_soup(t.into_iter())).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn step_rejects_garbage() {
        assert!(parse_step(b"ISO-10303-21; bozuk").is_err());
        assert!(parse_step(b"ISO-10303-21;\nHEADER;\nFILE_DESCRIPTION((''),'2;1');\nFILE_NAME('','',(''),(''),'','','');\nFILE_SCHEMA(('AP214'));\nENDSEC;\nDATA;\n#1=CARTESIAN_POINT('',(0.,0.,0.));\nENDSEC;\nEND-ISO-10303-21;\n").is_err());
    }

    /// Metreyle yazılmış 40×30×10 mm levha: ortasında dikişsiz Ø10 delik, üstünde ona değen ikinci gövde
    fn plate() -> String {
        let mut l: Vec<String> = Vec::new();
        let mut add = |s: String| {
            l.push(format!("#{}={s};", l.len() + 1));
            l.len()
        };
        let mut shells = Vec::new();
        for (z0, z1, hole) in [(0.0, 0.01, true), (0.01, 0.02, false)] {
            let mut pt = |p: [f64; 3]| add(format!("CARTESIAN_POINT('',({:?},{:?},{:?}))", p[0], p[1], p[2]));
            let xy = [[0.0, 0.0], [0.04, 0.0], [0.04, 0.03], [0.0, 0.03]];
            let p: Vec<usize> = [z0, z1].iter().flat_map(|&z| xy.map(|c| [c[0], c[1], z])).map(&mut pt).collect();
            let (c0, c1, h0, h1) = (pt([0.02, 0.015, z0]), pt([0.02, 0.015, z1]), pt([0.025, 0.015, z0]), pt([0.025, 0.015, z1]));
            let mut dir = |d: [f64; 3]| add(format!("DIRECTION('',({:?},{:?},{:?}))", d[0], d[1], d[2]));
            let (x, z) = (dir([1.0, 0.0, 0.0]), dir([0.0, 0.0, 1.0]));
            let out = [dir([0.0, -1.0, 0.0]), dir([1.0, 0.0, 0.0]), dir([0.0, 1.0, 0.0]), dir([-1.0, 0.0, 0.0])];
            let down = dir([0.0, 0.0, -1.0]);
            let v: Vec<usize> = p.iter().map(|p| add(format!("VERTEX_POINT('',#{p})"))).collect();
            let mut edge = |a: usize, b: usize| {
                let w = add(format!("VECTOR('',#{x},1.)"));
                let c = add(format!("LINE('',#{},#{w})", p[a]));
                add(format!("EDGE_CURVE('',#{},#{},#{c},.T.)", v[a], v[b]))
            };
            let low: Vec<usize> = (0..4).map(|i| edge(i, (i + 1) % 4)).collect();
            let top: Vec<usize> = (0..4).map(|i| edge(i + 4, (i + 1) % 4 + 4)).collect();
            let up: Vec<usize> = (0..4).map(|i| edge(i, i + 4)).collect();
            let mut circle = |c: usize, h: usize| {
                let a = add(format!("AXIS2_PLACEMENT_3D('',#{c},#{z},#{x})"));
                let k = add(format!("CIRCLE('',#{a},0.005)"));
                let q = add(format!("VERTEX_POINT('',#{h})"));
                add(format!("EDGE_CURVE('',#{q},#{q},#{k},.T.)"))
            };
            let rims = [circle(c0, h0), circle(c1, h1)];
            let mut face = |loops: &[Vec<(usize, bool)>], surface: String, same: bool| {
                let b: Vec<String> = loops
                    .iter()
                    .map(|l| {
                        let e: Vec<String> = l.iter().map(|(e, s)| format!("#{}", add(format!("ORIENTED_EDGE('',*,*,#{e},.{}.)", if *s { 'T' } else { 'F' })))).collect();
                        let l = add(format!("EDGE_LOOP('',({}))", e.join(",")));
                        format!("#{}", add(format!("FACE_BOUND('',#{l},.T.)")))
                    })
                    .collect();
                let s = add(surface);
                add(format!("ADVANCED_FACE('',({}),#{s},.{}.)", b.join(","), if same { 'T' } else { 'F' }))
            };
            let mut faces = Vec::new();
            let flat = |loops: Vec<Vec<(usize, bool)>>, at: usize, n: usize, r: usize| {
                // düzlemin ekseni önce yazılmalı
                let a = format!("AXIS2_PLACEMENT_3D('',#{at},#{n},#{r})");
                (loops, a)
            };
            let mut plans = Vec::new();
            for i in 0..4 {
                let j = (i + 1) % 4;
                plans.push(flat(vec![vec![(low[i], true), (up[j], true), (top[i], false), (up[i], false)]], p[i], out[i], z));
            }
            let ring = |e: usize, s: bool| if hole { vec![vec![(e, s)]] } else { Vec::new() };
            let mut a = vec![vec![(low[3], false), (low[2], false), (low[1], false), (low[0], false)]];
            a.extend(ring(rims[0], true));
            plans.push(flat(a, p[0], down, x));
            let mut b = vec![top.iter().map(|&e| (e, true)).collect::<Vec<_>>()];
            b.extend(ring(rims[1], false));
            plans.push(flat(b, p[4], z, x));
            for (loops, axis) in plans {
                // tek satırda iki yazım: eksen, sonra düzlem
                let n = face(&loops, format!("PLANE('',#9{axis_at:05})", axis_at = faces.len() + if hole { 0 } else { 50 }), true);
                faces.push((n, axis));
            }
            let mut all: Vec<usize> = faces.iter().map(|f| f.0).collect();
            if hole {
                all.push(face(&[vec![(rims[0], false)], vec![(rims[1], true)]], format!("CYLINDRICAL_SURFACE('',#9{:05},0.005)", 40), false));
            }
            shells.push((all, faces.into_iter().map(|f| f.1).collect::<Vec<_>>(), (c0, z, x)));
        }
        let mut solids = Vec::new();
        for (all, _, _) in &shells {
            let s = add(format!("CLOSED_SHELL('',({}))", all.iter().map(|f| format!("#{f}")).collect::<Vec<_>>().join(",")));
            solids.push(add(format!("MANIFOLD_SOLID_BREP('',#{s})")));
        }
        let unit = add("(LENGTH_UNIT()NAMED_UNIT(*)SI_UNIT($,.METRE.))".into());
        let ctx = add(format!("(GEOMETRIC_REPRESENTATION_CONTEXT(3)GLOBAL_UNIT_ASSIGNED_CONTEXT((#{unit}))REPRESENTATION_CONTEXT('',''))"));
        add(format!("ADVANCED_BREP_SHAPE_REPRESENTATION('',(#{},#{}),#{ctx})", solids[0], solids[1]));
        for (k, (_, axes, (c, z, x))) in shells.iter().enumerate() {
            l.extend(axes.iter().enumerate().map(|(i, a)| format!("#9{:05}={a};", i + k * 50)));
            if k == 0 {
                l.push(format!("#9{:05}=AXIS2_PLACEMENT_3D('',#{c},#{z},#{x});", 40));
            }
        }
        format!("ISO-10303-21;\nHEADER;\nFILE_DESCRIPTION(('ı'),'2;1');\nENDSEC;\nDATA;\n{}\nENDSEC;\nEND-ISO-10303-21;\n", l.join("\n"))
    }

    #[test]
    fn solids_in_metres_come_closed_and_apart() {
        let r = parse_step(plate().as_bytes()).unwrap();
        assert_eq!((r.bad_faces, r.bodies.len()), (0, 2));
        let tmp = std::env::temp_dir().join(format!("karva_test_{}.stl", std::process::id()));
        write_stl(&r.bodies, &tmp).unwrap();
        let b = read_bodies(&tmp).unwrap();
        std::fs::remove_file(&tmp).unwrap();
        for (m, want) in b.iter().zip([12000.0 - 250.0 * std::f64::consts::PI, 12000.0]) {
            let s = crate::stats::compute(m);
            assert!(s.watertight && s.flipped_edges == 0, "{s:?}");
            assert!((s.volume as f64 - want).abs() < 12.0, "{} {want}", s.volume);
        }
        // delik düzenlenebilir: tanınır ve çapı değişir
        let mut m = b[0].clone();
        let (f, _) = crate::ops::repair::nearest_face(&m, [25.0, 15.0, 5.0], [-1.0, 0.0, 0.0]).unwrap();
        let r = crate::ops::round::find_near(&m, f, [25.0, 15.0, 5.0]).unwrap();
        assert!(r.hole && r.full() && (r.radius - 5.0).abs() < 0.01, "{r:?}");
        crate::ops::round::resize(&mut m, r.at, r.normal, 14.0).unwrap();
        assert!(crate::stats::compute(&m).watertight);
    }

    /// STEP_DIR içindeki bütün dosyalar: açık kenar, hacim, süre; STL'leri STEP_OUT'a yazar
    #[test]
    #[ignore]
    fn diag_step() {
        let dir = std::env::var("STEP_DIR").unwrap();
        let mut fs: Vec<_> = std::fs::read_dir(dir).unwrap().flatten().map(|e| e.path()).filter(|p| crate::io::is_step(p)).collect();
        fs.sort();
        for (k, f) in fs.iter().enumerate() {
            let t = std::time::Instant::now();
            match parse_step(&std::fs::read(f).unwrap()) {
                Ok(r) => {
                    // uygulamadaki yol: geçici STL'den geri okunur
                    let tmp = std::env::temp_dir().join(format!("karva_diag_{}.stl", std::process::id()));
                    write_stl(&r.bodies, &tmp).unwrap();
                    let bodies = read_bodies(&tmp).unwrap();
                    std::fs::remove_file(&tmp).unwrap();
                    let all: Vec<_> = bodies.iter().map(crate::stats::compute).collect();
                    let sum = |f: fn(&crate::stats::MeshStats) -> f64| all.iter().map(f).sum::<f64>();
                    println!(
                        "STEP {k} {:?} govde {} bozuk {} ucgen {} acik kenar {} dugum {} hacim {:.1} uyari {} {} ms",
                        f.file_name().unwrap(), bodies.len(), all.iter().filter(|s| !s.watertight || s.volume <= 0.0).count(), sum(|s| s.faces as f64), sum(|s| s.open_edges as f64), sum(|s| s.non_manifold_edges as f64), sum(|s| s.volume as f64), r.bad_faces, t.elapsed().as_millis()
                    );
                    if let Ok(o) = std::env::var("STEP_OUT") {
                        let n = f.file_stem().unwrap().to_string_lossy().into_owned();
                        write_stl(&r.bodies, &Path::new(&o).join(format!("{n}.stl"))).unwrap();
                    }
                }
                Err(e) => println!("STEP {k} HATA {e}"),
            }
        }
    }
}
