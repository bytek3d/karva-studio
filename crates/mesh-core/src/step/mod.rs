//! STEP (.step/.stp) okuyucu: B-rep katıları truck ile üçgenlere çevrilir, program bundan sonra yalnız üçgen ağla çalışır.
//! truck bozuk dosyada panikleyebilir (yayın derlemesinde panik programı kapatır); bu yüzden çeviri ayrı bir işlemde
//! koşar: `--step-convert girdi çıktı.stl` (işlemi uygulama başlatır). Gezgin önizlemesi de aynı komutu kullanır.
use crate::mesh::Mesh;
use doc::Doc;

mod doc;
use nalgebra::Point3 as P3;
use std::collections::{HashMap, HashSet};
use std::path::Path;
use truck_meshalgo::prelude::*;
use truck_stepio::r#in::{alias::{ElementarySurface, Surface}, Table};

pub const CONVERT_ARG: &str = "--step-convert";
const NO_SOLID: &str = "STEP dosyasında katı ya da yüzey modeli bulunamadı";

pub struct StepMesh {
    /// mm biriminde üçgenler
    pub tris: Vec<[[f32; 3]; 3]>,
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

pub fn parse_step(data: &[u8]) -> Result<StepMesh, String> {
    let src = String::from_utf8_lossy(data);
    let src = src.trim_start_matches('\u{FEFF}').trim_start();
    let ex = ruststep::parser::parse(src).map_err(|_| "STEP dosyası okunamadı (biçim hatalı ya da dosya eksik)".to_string())?;
    let doc = Doc::parse(src);
    let unit = doc.unit_mm();
    let mut tris = Vec::new();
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
                    let whole = |s: &Surface| matches!(s, Surface::ElementarySurface(e) if matches!(**e, ElementarySurface::Sphere(_) | ElementarySurface::ToroidalSurface(_)));
                    // kenarsız yüz yalnız tam küre / simitte anlamlıdır
                    c.faces.retain(|f| if f.boundaries.is_empty() { whole(&f.surface) } else { f.boundaries.iter().all(|w| !w.is_empty()) });
                    // desteklenmeyen yüzey türleri sessizce atlanıyor: dosyadaki sayıyla karşılaştır
                    bad += doc.refs(id).len().saturating_sub(c.faces.len());
                    shells.push((id, c));
                }
                Err(_) => bad += doc.refs(id).len().max(1),
            }
        }
    }
    if shells.is_empty() {
        return Err(NO_SOLID.into());
    }
    let (mut lo, mut hi) = ([f64::MAX; 3], [f64::MIN; 3]);
    for p in shells.iter().flat_map(|s| &s.1.vertices) {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    let diam = (0..3).map(|k| (hi[k] - lo[k]).max(0.0).powi(2)).sum::<f64>().sqrt() * unit;
    let tol = (diam * 3e-4).clamp(0.005, 0.05) / unit;
    for (id, c) in &shells {
        let p = c.robust_triangulation(tol);
        let mut all: Vec<Tri> = Vec::new();
        for (f, src) in p.faces.iter().zip(&c.faces) {
            let mut t: Vec<Tri> = match &f.surface {
                Some(m) => m.faces().triangle_iter().map(|t| [0, 1, 2].map(|k| m.positions()[t[k].pos])).collect(),
                None => Vec::new(),
            };
            if t.is_empty() || (is_round(&src.surface) && deviation(&src.surface, &t) > tol * 4.0) {
                let loops: Vec<Vec<Point3>> = f
                    .boundaries
                    .iter()
                    .map(|w| {
                        let mut l: Vec<Point3> = Vec::new();
                        for e in w {
                            let Some(edge) = p.edges.get(e.index) else { continue };
                            let mut pts = edge.curve.0.clone();
                            if !e.orientation {
                                pts.reverse();
                            }
                            pts.pop();
                            l.append(&mut pts);
                        }
                        l
                    })
                    .collect();
                match Some(&src.surface).filter(|s| is_ruled_round(s)).and_then(|s| band(s, &loops)) {
                    Some(b) => t = b,
                    None => bad += 1,
                }
            }
            if !f.orientation {
                t.iter_mut().for_each(|t| t.swap(1, 2));
            }
            all.append(&mut t);
        }
        all.retain(|t| t.iter().all(|p| (0..3).all(|k| p[k].is_finite())));
        weld(&mut all, p.edges.iter().flat_map(|e| e.curve.0.iter().copied()), 2e-3 / unit);
        solid.insert(*id, all);
    }
    let ids: HashSet<u64> = solid.keys().copied().collect();
    for (id, m) in doc.instances(&ids) {
        let mirror = m.determinant() < 0.0;
        for t in &solid[&id] {
            let t = if mirror { [t[0], t[2], t[1]] } else { *t };
            tris.push(t.map(|p| {
                let q = m.transform_point(&P3::new(p.x, p.y, p.z)) * unit;
                [q.x as f32, q.y as f32, q.z as f32]
            }));
        }
    }
    tris.retain(|t| t.iter().flatten().all(|c| c.is_finite()));
    if tris.is_empty() {
        return Err(NO_SOLID.into());
    }
    Ok(StepMesh { tris, bad_faces: bad })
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
        .and_then(|m| write_stl(&m.tris, output).map(|_| m.bad_faces));
    let (code, msg) = match r {
        Ok(n) => (0, n.to_string()),
        Err(e) => (1, e),
    };
    let _ = std::io::stdout().write_all(msg.as_bytes());
    let _ = std::io::stdout().flush();
    code
}

fn write_stl(tris: &[[[f32; 3]; 3]], output: &Path) -> Result<(), String> {
    let mut b = Vec::with_capacity(84 + tris.len() * 50);
    b.resize(80, b' ');
    b.extend_from_slice(&(tris.len() as u32).to_le_bytes());
    for t in tris {
        b.extend_from_slice(&[0u8; 12]);
        t.iter().flatten().for_each(|c| b.extend_from_slice(&c.to_le_bytes()));
        b.extend_from_slice(&[0u8; 2]);
    }
    std::fs::write(output, b).map_err(|e| format!("Geçici STL yazılamadı: {e}"))
}

/// Çevirici çıktısını ağa dönüştürür. İkinci değer: tam çevrilemeyen yüz sayısı.
pub fn step_to_mesh(m: StepMesh) -> Result<(Mesh, usize), String> {
    let mesh = Mesh::from_triangle_soup(m.tris.iter().copied())?;
    Ok((mesh, m.bad_faces))
}

#[cfg(test)]
mod tests {
    use super::*;
    use nalgebra::Vector3 as V3;

    fn open_edges(m: &Mesh) -> usize {
        let mut e: HashMap<(u32, u32), i32> = HashMap::new();
        for f in &m.faces {
            for k in 0..3 {
                let (a, b) = (f[k], f[(k + 1) % 3]);
                *e.entry((a.min(b), a.max(b))).or_default() += 1;
            }
        }
        e.values().filter(|&&n| n != 2).count()
    }

    #[test]
    fn step_rejects_garbage() {
        assert!(parse_step(b"ISO-10303-21; bozuk").is_err());
        assert!(parse_step(b"ISO-10303-21;\nHEADER;\nFILE_DESCRIPTION((''),'2;1');\nFILE_NAME('','',(''),(''),'','','');\nFILE_SCHEMA(('AP214'));\nENDSEC;\nDATA;\n#1=CARTESIAN_POINT('',(0.,0.,0.));\nENDSEC;\nEND-ISO-10303-21;\n").is_err());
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
            match parse_step(&std::fs::read(f).unwrap()).and_then(step_to_mesh) {
                Ok((m, w)) => {
                    let v = |i: u32| V3::from(m.vertices[i as usize].map(|c| c as f64));
                    let vol: f64 = m.faces.iter().map(|f| v(f[0]).cross(&v(f[1])).dot(&v(f[2])) / 6.0).sum();
                    let mut e: HashMap<(u32, u32), i32> = HashMap::new();
                    m.faces.iter().for_each(|f| (0..3).for_each(|k| *e.entry((f[k].min(f[(k + 1) % 3]), f[k].max(f[(k + 1) % 3]))).or_default() += 1));
                    let mut h = std::collections::BTreeMap::new();
                    e.values().for_each(|n| *h.entry(n).or_insert(0) += 1);
                    println!("kenar sayilari {h:?}");
                    println!("STEP {k} ucgen {} acik kenar {} hacim {vol:.1} uyari {w:?} {} ms", m.faces.len(), open_edges(&m), t.elapsed().as_millis());
                    if let Ok(o) = std::env::var("STEP_OUT") {
                        crate::io::save(&m, &Path::new(&o).join(format!("c{k}.stl")), crate::io::Format::Stl, &Default::default()).unwrap();
                    }
                }
                Err(e) => println!("STEP {k} HATA {e}"),
            }
        }
    }
}
