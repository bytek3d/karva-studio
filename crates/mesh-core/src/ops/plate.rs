//! Büyük modeli yazıcı tablasına sığan parçalara ayırma. Kesitler ızgara düzenindedir; her kesit izin verilen aralıkta
//! çevresi en kısa (dikişi en az görünen) yere kayar ve istenirse geçme bağlantı alır.

use super::connect::{self, Connectors, Kind};
use super::{append, cut, repair};
use crate::mesh::Mesh;
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Plate {
    /// kullanılabilir en, boy, yükseklik (mm; kenar payı düşülmüş)
    pub size: [f32; 3],
    /// yoksa düz kesilir; yerleri (`points`) burada seçilir
    #[serde(default)]
    pub connectors: Option<Connectors>,
    /// her kesit yüzüne en çok kaç bağlantı
    #[serde(default)]
    pub count: usize,
    /// kullanıcının seçtiği kesim yerleri (eksen başına, küçükten büyüğe); yoksa burada seçilir
    #[serde(default)]
    pub planes: Option<[Vec<f32>; 3]>,
}

/// Bölmenin planı: arayüz kesim yerlerini bununla gösterir
#[derive(Serialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Layout {
    pub planes: [Vec<f32>; 3],
    /// iki kesim arasında kalabilecek en uzun parça
    pub room: [f32; 3],
    /// parçalar tablaya çeyrek dönük konur
    pub turn: bool,
}

#[derive(Serialize, Debug, Clone, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    /// eksen başına bölme
    pub grid: [usize; 3],
    pub parts: usize,
    pub joints: usize,
    /// bağlantı sığmadığı için düz kesilen yüz
    pub bare: usize,
}

const MAX_PARTS: usize = 200;
const AXES: [[f32; 3]; 3] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];

fn pieces(len: f32, room: f32, pin: f32) -> usize {
    if len <= room + 1e-3 {
        1
    } else {
        ((len - 1e-3) / (room - pin)).ceil() as usize
    }
}

pub fn layout(m: &Mesh, o: &Plate) -> Result<Layout, String> {
    if o.size.iter().any(|x| !(10.0..=5000.0).contains(x)) {
        return Err("Tabla ölçüleri 10 ile 5000 mm arasında olmalı".into());
    }
    let conn = o.connectors.as_ref().filter(|_| o.count > 0);
    if conn.is_some_and(|k| k.kind == Kind::Screw) {
        return Err("Tablaya bölmede vida kullanılamaz; pin seçin".into());
    }
    // bitişik pin parçadan dışarı taşar, tablada ona da yer kalmalı
    let pin = conn.filter(|k| k.kind != Kind::Dowel).map_or(0.0, |k| k.depth + 1.0);
    if o.size.iter().any(|x| x - pin < 5.0) {
        return Err("Pinler tablaya göre çok uzun".into());
    }
    let (bb, len) = (m.aabb(), m.aabb().size());
    let grid = |s: [f32; 3]| [0, 1, 2].map(|k| pieces(len[k], s[k], pin));
    let turned = [o.size[1], o.size[0], o.size[2]];
    let total = |g: [usize; 3]| g.iter().fold(1usize, |a, &x| a.saturating_mul(x));
    // tabla kare değilse parçalar çeyrek dönük de basılabilir
    let turn = total(grid(turned)) < total(grid(o.size));
    let room = if turn { turned } else { o.size };
    let n = grid(room);
    if total(n) == 1 && !turn {
        return Err("Model bu tablaya zaten sığıyor".into());
    }
    if total(n) > MAX_PARTS {
        return Err("Model 200'den çok parçaya bölünür. Tabla ölçüsünü büyütün.".into());
    }
    let net = [0, 1, 2].map(|k| if n[k] > 1 { room[k] - pin } else { room[k] });
    if let Some(own) = &o.planes {
        for k in 0..3 {
            let stops: Vec<f32> = [bb.min[k]].into_iter().chain(own[k].iter().copied()).chain([bb.max[k]]).collect();
            // `!(..)`: sayı olmayan değer de geri çevrilsin
            if stops.windows(2).any(|w| !(w[1] - w[0] > 0.1 && w[1] - w[0] <= net[k] + 0.01)) {
                return Err("Kesim yerleri bu tablaya uymuyor. Kesimleri sıfırlayın.".into());
            }
        }
        if own.iter().map(|p| p.len() + 1).product::<usize>() > MAX_PARTS {
            return Err("Model 200'den çok parçaya bölünür. Tabla ölçüsünü büyütün.".into());
        }
        return Ok(Layout { planes: own.clone(), room: net, turn });
    }
    Ok(Layout { planes: [0, 1, 2].map(|k| places(m, k, n[k], [bb.min[k], bb.max[k]], net[k], conn)), room: net, turn })
}

/// Dönen: parçalar (ayrı pinler en sonda tek ağda) ve özet
pub fn split(m: &Mesh, o: &Plate) -> Result<(Vec<Mesh>, Report), String> {
    let Layout { planes, turn, .. } = layout(m, o)?;
    let conn = o.connectors.as_ref().filter(|_| o.count > 0);
    let n = [0, 1, 2].map(|k| planes[k].len() + 1);
    let mut bodies = vec![m.clone()];
    let mut dowels: Vec<Mesh> = Vec::new();
    let mut r = Report { grid: n, ..Default::default() };
    let p = crate::cancel::Meter::new();
    let (all_cuts, mut cuts) = (planes.iter().map(Vec::len).sum::<usize>().max(1) as f32, 0.0);
    for axis in 0..3 {
        for &at in &planes[axis] {
            let mut next = Vec::new();
            let many = bodies.len() as f32;
            for (i, b) in bodies.into_iter().enumerate() {
                p.at(0.1 + 0.85 * (cuts + i as f32 / many) / all_cuts);
                let bb = b.aabb();
                if at <= bb.min[axis] + 1e-3 || at >= bb.max[axis] - 1e-3 {
                    next.push(b);
                    continue;
                }
                let mut done = None;
                if let Some(k) = conn {
                    let (points, faces, all) = joints(&b, axis, at, k, o.count, &planes);
                    if !points.is_empty() {
                        let count = points.len();
                        let k = Connectors { points, flip: false, ..k.clone() };
                        if let Ok(x) = connect::cut_parts(&b, AXES[axis], at, &k) {
                            r.joints += count;
                            r.bare += faces;
                            done = Some(x);
                        }
                    }
                    r.bare += if done.is_none() { all } else { 0 };
                }
                let (lo, hi, pins) = match done {
                    Some(x) => x,
                    None => (cut::cut(&b, axis, at, cut::Keep::Below)?, cut::cut(&b, axis, at, cut::Keep::Above)?, Vec::new()),
                };
                dowels.extend(pins);
                next.extend([lo, hi].into_iter().filter(|x| !x.faces.is_empty()));
            }
            bodies = next;
            cuts += 1.0;
        }
    }
    // kesit, modelin ayrı kollarından geçtiyse her kol ayrı parçadır
    let mut out: Vec<Mesh> = bodies.iter().flat_map(repair::split_solids).collect();
    if out.len() > 2 * MAX_PARTS {
        return Err("Model çok fazla parçaya ayrıldı. Tabla ölçüsünü büyütün.".into());
    }
    if turn {
        for p in &mut out {
            p.transform([[0.0, -1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]], [0.0; 3]);
        }
    }
    r.parts = out.len();
    if !dowels.is_empty() {
        out.push(rows(dowels, o.size[0]));
    }
    Ok((out, r))
}

/// Eksene dik düzlemin yüzeyi kestiği çizginin boyu
fn seam(m: &Mesh, axis: usize, at: f32) -> f32 {
    let mut sum = 0.0;
    for f in 0..m.faces.len() {
        let t = m.tri(f);
        let up = t.map(|p| p[axis] > at);
        if up[0] == up[1] && up[1] == up[2] {
            continue;
        }
        let mut e = [[0.0f32; 3]; 2];
        let mut k = 0;
        for i in 0..3 {
            let (a, b) = (t[i], t[(i + 1) % 3]);
            if up[i] != up[(i + 1) % 3] && k < 2 {
                let s = (at - a[axis]) / (b[axis] - a[axis]);
                e[k] = [0, 1, 2].map(|j| a[j] + (b[j] - a[j]) * s);
                k += 1;
            }
        }
        sum += crate::mesh::len(crate::mesh::sub(e[0], e[1]));
    }
    sum
}

/// Bir eksendeki kesit yerleri: eşit bölmenin çevresinde, dikişi en kısa ve bağlantı alan yer
fn places(m: &Mesh, axis: usize, n: usize, [min, max]: [f32; 2], room: f32, conn: Option<&Connectors>) -> Vec<f32> {
    let mut out = Vec::new();
    let mut from = min;
    for i in 1..n {
        let left = (n - i) as f32;
        let part = (max - from) / (left + 1.0);
        let mid = from + part;
        let lo = (max - left * room).max(mid - 0.2 * part);
        let hi = (from + room).min(mid + 0.2 * part);
        const STEPS: usize = 16;
        let mut tries: Vec<(f32, f32)> = (0..=STEPS)
            .map(|k| lo + (hi - lo).max(0.0) * k as f32 / STEPS as f32)
            .map(|at| (seam(m, axis, at) * (1.0 + 0.3 * (at - mid).abs() / part), at))
            .collect();
        tries.sort_by(|a, b| a.0.total_cmp(&b.0));
        crate::cancel::check();
        let holds = |at: f32, k: &Connectors| connect::plan(m, AXES[axis], at, k, Some(2)).is_ok_and(|p| p.ok.iter().any(|x| *x));
        // komşu adaylar birbirine benzer: aralıklı dördü denenir
        let best = match conn {
            Some(k) => tries.iter().step_by(4).find(|t| holds(t.1, k)).unwrap_or(&tries[0]).1,
            None => tries[0].1,
        };
        out.push(best);
        from = best;
    }
    out
}

/// Kesitteki bağlantı yerleri, hiç bağlantı alamayan bölme ve malzeme olan bölme sayısı. Sonraki eksenlerin kesitine denk gelen yer
/// kullanılmaz, yoksa pin ikiye bölünür.
fn joints(b: &Mesh, axis: usize, at: f32, k: &Connectors, count: usize, planes: &[Vec<f32>; 3]) -> (Vec<[f32; 3]>, usize, usize) {
    let Ok(p) = connect::plan(b, AXES[axis], at, k, Some(50)) else { return (Vec::new(), 0, 1) };
    let long = if k.shape == connect::Shape::Tongue { 3.0 } else { 1.5 };
    let clear = k.size * long / 2.0 + k.gap + 1.5;
    let cell = |q: [f32; 3]| [0, 1, 2].map(|a| if a > axis { planes[a].iter().filter(|c| q[a] > **c).count() } else { 0 });
    let mut cells: std::collections::BTreeMap<[usize; 3], Vec<[f32; 3]>> = Default::default();
    for (q, _) in p.points.iter().zip(&p.ok).filter(|x| *x.1) {
        if (axis + 1..3).all(|a| planes[a].iter().all(|c| (q[a] - c).abs() > clear)) {
            cells.entry(cell(*q)).or_default().push(*q);
        }
    }
    // boş bölmeye bağlantı gerekmez
    let solid: std::collections::BTreeSet<[usize; 3]> = p.section.chunks_exact(3).map(|t| cell([0, 1, 2].map(|k| (t[0][k] + t[1][k] + t[2][k]) / 3.0))).collect();
    let bare = solid.iter().filter(|c| !cells.contains_key(*c)).count();
    let far = |a: [f32; 3], b: [f32; 3]| crate::mesh::len(crate::mesh::sub(a, b));
    let mut out = Vec::new();
    for mut list in cells.into_values() {
        let mid = [0, 1, 2].map(|i| list.iter().map(|q| q[i]).sum::<f32>() / list.len() as f32);
        let mut took: Vec<[f32; 3]> = Vec::new();
        while took.len() < count && !list.is_empty() {
            let score = |q: [f32; 3]| match took.len() {
                0 if count == 1 => -far(q, mid),
                0 => far(q, mid),
                _ => took.iter().map(|t| far(*t, q)).fold(f32::MAX, f32::min),
            };
            let i = (0..list.len()).max_by(|&a, &b| score(list[a]).total_cmp(&score(list[b]))).unwrap();
            let q = list.swap_remove(i);
            took.push(q);
        }
        out.extend(took);
    }
    (out, bare, solid.len())
}

/// Ayrı pinleri tablada sıralar
fn rows(pins: Vec<Mesh>, width: f32) -> Mesh {
    let mut out = Mesh::default();
    let (mut x, mut y, mut row) = (0.0f32, 0.0f32, 0.0f32);
    for mut p in pins {
        let b = p.aabb();
        let s = b.size();
        if x > 0.0 && x + s[0] > width.min(120.0) {
            (x, y, row) = (0.0, y + row + 3.0, 0.0);
        }
        p.translate([x - b.min[0], y - b.min[1], -b.min[2]]);
        append(&mut out, &p);
        x += s[0] + 3.0;
        row = row.max(s[1]);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::{boolean, shapes};
    use crate::stats;

    fn conn(kind: Kind) -> Connectors {
        Connectors { kind, shape: connect::Shape::Circle, size: 5.0, depth: 5.0, gap: 0.15, angle: 0.0, hold: connect::Hold::Tap, grip: 0.0, flip: false, points: vec![] }
    }

    fn slab(size: [f32; 3]) -> Mesh {
        shapes::make(shapes::Shape::Box, size, 4).unwrap()
    }

    fn check(parts: &[Mesh], size: [f32; 3]) -> f64 {
        parts
            .iter()
            .map(|p| {
                let s = stats::compute(p);
                assert!(s.watertight, "{s:?}");
                let b = p.aabb().size();
                assert!((0..3).all(|k| b[k] <= size[k] + 0.01), "{b:?}");
                s.volume
            })
            .sum()
    }

    #[test]
    fn big_block_fits_after_split() {
        let m = slab([400.0, 300.0, 30.0]);
        let size = [180.0, 180.0, 180.0];
        for kind in [None, Some(Kind::Pin), Some(Kind::Dowel), Some(Kind::Snap)] {
            let (parts, r) = split(&m, &Plate { size, connectors: kind.map(conn), count: 2, planes: None }).unwrap();
            println!("{kind:?} {r:?}");
            assert_eq!((r.grid, r.parts, r.bare), ([3, 2, 1], 6, 0));
            let v = check(&parts, size);
            if kind.is_none() {
                assert!((v - 3.6e6).abs() < 10.0);
            } else {
                // 2 x kesiti × 2 bölme + 3 parçada y kesiti, ikişer bağlantı
                assert_eq!(r.joints, 14);
                assert!((v - 3.6e6).abs() < 6e3, "{v}");
            }
            assert_eq!(parts.len(), 6 + (kind == Some(Kind::Dowel)) as usize);
        }
    }

    #[test]
    fn seam_moves_to_the_neck() {
        // ortadan biraz kaçık ince boyun
        let mut m = slab([300.0, 80.0, 40.0]);
        let c = m.aabb().center();
        for s in [1.0, -1.0] {
            let mut t = slab([20.0, 60.0, 60.0]);
            let d = t.aabb().center();
            t.translate([c[0] + 15.0 - d[0], c[1] + s * 45.0 - d[1], c[2] - d[2]]);
            m = boolean::boolean(&m, &t, boolean::Kind::Subtract).unwrap();
        }
        let (parts, r) = split(&m, &Plate { size: [200.0; 3], connectors: Some(conn(Kind::Pin)), count: 2, planes: None }).unwrap();
        check(&parts, [200.0; 3]);
        let x = parts[1].aabb().size()[0];
        assert!(r.joints == 2 && x > 124.0 && x < 146.0, "{r:?} {x}");
    }

    #[test]
    fn own_planes_are_used_and_checked() {
        let m = slab([400.0, 100.0, 30.0]);
        let x0 = m.aabb().min[0];
        let mut o = Plate { size: [256.0; 3], connectors: Some(conn(Kind::Pin)), count: 2, planes: None };
        let l = layout(&m, &o).unwrap();
        assert_eq!((l.planes[0].len(), l.planes[1].len(), l.room[0]), (1, 0, 250.0));
        o.planes = Some([vec![x0 + 160.0], vec![], vec![]]);
        let (parts, r) = split(&m, &o).unwrap();
        check(&parts, o.size);
        assert_eq!((r.parts, r.joints), (2, 2));
        assert!((parts[1].aabb().size()[0] - 240.0).abs() < 0.1);
        for bad in [140.0, 260.0, f32::NAN] {
            o.planes = Some([vec![x0 + bad], vec![], vec![]]);
            assert!(split(&m, &o).is_err());
        }
    }

    #[test]
    fn turned_plate_and_refusals() {
        let m = slab([200.0, 240.0, 10.0]);
        let size = [250.0, 210.0, 220.0];
        let (parts, r) = split(&m, &Plate { size, connectors: None, count: 0, planes: None }).unwrap();
        assert_eq!((parts.len(), r.parts), (1, 1));
        check(&parts, size);
        assert!(split(&m, &Plate { size: [256.0; 3], connectors: None, count: 0, planes: None }).is_err());
        assert!(split(&m, &Plate { size: [10.0; 3], connectors: None, count: 0, planes: None }).is_err());
        assert!(split(&m, &Plate { size: [f32::NAN; 3], connectors: None, count: 0, planes: None }).is_err());
    }

    /// Gerçek modeller: `PLATE_FILES="a.stl;b.3mf" cargo test --profile fast-release -p mesh-core --lib plate_files -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn plate_files() {
        for f in std::env::var("PLATE_FILES").unwrap().split(';') {
            // çok nesneli dosyada en büyüğü
            let parts = crate::io::load_parts(std::path::Path::new(f)).unwrap();
            let mut m = parts.into_iter().map(|p| p.1).max_by_key(|m| m.faces.len()).unwrap();
            repair::auto_repair(&mut m);
            let k = 420.0 / m.aabb().size().into_iter().fold(0.0, f32::max);
            crate::ops::transform::scale(&mut m, [k; 3]).unwrap();
            let s0 = stats::compute(&m);
            println!("{f}: {:?} mm, {} üçgen, kapalı {}, {} parça", m.aabb().size().map(|x| x as i32), m.faces.len(), s0.watertight, s0.shells);
            for kind in [None, Some(Kind::Pin), Some(Kind::Dowel), Some(Kind::Snap)] {
                let t = std::time::Instant::now();
                let (parts, r) = match split(&m, &Plate { size: [250.0, 250.0, 256.0], connectors: kind.map(conn), count: 2, planes: None }) {
                    Ok(x) => x,
                    Err(e) => { println!("  {kind:?}: HATA {e}"); continue }
                };
                let secs = t.elapsed().as_secs_f32();
                let st: Vec<_> = parts.iter().map(stats::compute).collect();
                let open = st.iter().filter(|s| !s.watertight).count();
                let big = parts.iter().filter(|p| { let b = p.aabb().size(); b[0] > 250.01 || b[1] > 250.01 || b[2] > 256.01 }).count();
                let v: f64 = st.iter().map(|s| s.volume).sum();
                let small = st.iter().filter(|s| s.volume < 1e-4 * s0.volume).count();
                // parçalar yerinde duruyor: üst üste binen hacim olmamalı
                let mut clash = 0.0;
                for i in 0..r.parts.min(8) {
                    for j in 0..i {
                        let (a, b) = (parts[i].aabb(), parts[j].aabb());
                        if (0..3).all(|k| a.min[k] < b.max[k] && b.min[k] < a.max[k]) {
                            if let Ok(x) = boolean::boolean(&parts[i], &parts[j], boolean::Kind::Intersect) {
                                let s = stats::compute(&x);
                                clash += s.volume;
                                if s.volume > 0.1 {
                                    println!("    {i}-{j}: {:?} ortalama kalınlık {:.4} mm", x.aabb().size(), 2.0 * s.volume / s.area);
                                }
                            }
                        }
                    }
                }
                println!("  {kind:?}: {r:?} {secs:.1}s açık {open} sığmayan {big} kırıntı {small} hacim {:.4} çakışma {clash:.2} mm³", v / s0.volume);
            }
        }
    }
}
