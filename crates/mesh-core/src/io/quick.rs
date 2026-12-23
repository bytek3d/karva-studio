//! Büyük ikili STL'nin kaba görünümü: dosya parça parça okunur, köşeler ızgara hücrelerine toplanır. Tam model
//! okunurken ekranda dursun diye; düzenlemede, ölçüde ve kayıtta kullanılmaz.

use crate::mesh::Mesh;
use rayon::prelude::*;
use std::collections::{HashMap, HashSet};
use std::io::Read;

/// Bundan az üçgende tam model zaten hızlı açılır
pub const LEAST: usize = 2_000_000;
/// En uzun kenardaki hücre sayısı
const CELLS: f32 = 320.0;
const CHUNK: usize = 200_000;

/// Büyük ikili STL değilse `None`. Tabladaki yerine oturtulmuş döner
pub fn look(path: &std::path::Path) -> Option<Mesh> {
    look_from(path, LEAST)
}

fn look_from(path: &std::path::Path, least: usize) -> Option<Mesh> {
    if !path.extension()?.eq_ignore_ascii_case("stl") {
        return None;
    }
    let size = std::fs::metadata(path).ok()?.len();
    let mut f = std::fs::File::open(path).ok()?;
    let mut head = [0u8; 84];
    f.read_exact(&mut head).ok()?;
    let n = u32::from_le_bytes(head[80..].try_into().unwrap()) as usize;
    if n < least || size != 84 + 50 * n as u64 {
        return None;
    }
    let tri = |b: &[u8]| -> [[f32; 3]; 3] { [0, 1, 2].map(|v| [0, 1, 2].map(|k| f32::from_le_bytes(b[12 + v * 12 + k * 4..16 + v * 12 + k * 4].try_into().unwrap()))) };
    // ızgara boyu için kutu seyrek örnekten; dışarı taşan köşe de hücresini bulur
    let mut buf = Vec::new();
    let mut faces: HashSet<[[i32; 3]; 3]> = HashSet::new();
    // hücredeki köşelerin toplamı: ortalaması alınır, yüzey basamaklı görünmez
    let mut spots: HashMap<[i32; 3], ([f32; 3], f32)> = HashMap::new();
    let mut cell = 0.0f32;
    let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
    let mut left = n;
    if n > CHUNK {
        use std::io::{Seek, SeekFrom};
        let mut one = [0u8; 50 * 64];
        for i in 0..200usize {
            f.seek(SeekFrom::Start(84 + 50 * ((n - 64) / 200 * i) as u64)).ok()?;
            f.read_exact(&mut one).ok()?;
            for v in one.chunks_exact(50).flat_map(tri) {
                (0..3).for_each(|k| (lo[k], hi[k]) = (lo[k].min(v[k]), hi[k].max(v[k])));
            }
        }
        f.seek(SeekFrom::Start(84)).ok()?;
        cell = (0..3).map(|k| hi[k] - lo[k]).fold(0.0, f32::max) / CELLS;
    }
    while left > 0 {
        let k = left.min(CHUNK * 8);
        left -= k;
        buf.resize(k * 50, 0);
        f.read_exact(&mut buf).ok()?;
        if cell <= 0.0 {
            cell = buf.par_chunks_exact(50).flat_map_iter(tri).flatten().map(f32::abs).filter(|x| x.is_finite()).reduce(|| 0.0, f32::max).max(1e-6) / CELLS;
        }
        let parts: Vec<_> = buf
            .par_chunks(CHUNK * 50)
            .map(|b| {
                let mut set = HashSet::new();
                let mut near: HashMap<[i32; 3], ([f32; 3], f32)> = HashMap::new();
                let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
                for t in b.chunks_exact(50).map(tri) {
                    if !t.iter().flatten().all(|x| x.is_finite()) {
                        continue;
                    }
                    for v in t {
                        (0..3).for_each(|k| (lo[k], hi[k]) = (lo[k].min(v[k]), hi[k].max(v[k])));
                    }
                    let c = t.map(|v| v.map(|x| (x / cell).round() as i32));
                    if c[0] != c[1] && c[1] != c[2] && c[0] != c[2] {
                        for (c, v) in c.iter().zip(t) {
                            let e = near.entry(*c).or_default();
                            // hücre ortasına göre toplanır: büyük koordinatta duyarlık kaybolmasın
                            (0..3).for_each(|k| e.0[k] += v[k] - c[k] as f32 * cell);
                            e.1 += 1.0;
                        }
                        // aynı üçgen hangi köşesinden başlarsa başlasın bir kez
                        let s = (0..3).min_by_key(|&i| c[i]).unwrap();
                        set.insert([c[s], c[(s + 1) % 3], c[(s + 2) % 3]]);
                    }
                }
                (set, near, lo, hi)
            })
            .collect();
        for (s, near, a, b) in parts {
            faces.extend(s);
            for (c, (p, n)) in near {
                let e = spots.entry(c).or_default();
                (0..3).for_each(|k| e.0[k] += p[k]);
                e.1 += n;
            }
            (0..3).for_each(|k| (lo[k], hi[k]) = (lo[k].min(a[k]), hi[k].max(b[k])));
        }
    }
    let mut ids: HashMap<[i32; 3], u32> = HashMap::new();
    let mut m = Mesh::default();
    let mut list: Vec<_> = faces.into_iter().collect();
    list.par_sort_unstable();
    // `io` ile aynı birim kuralı: 0,5'ten küçük model metredir
    let unit = if (0..3).map(|k| hi[k] - lo[k]).fold(0.0, f32::max) < 0.5 { 1000.0 } else { 1.0 };
    let mid = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0, lo[2]];
    for t in list {
        m.faces.push(t.map(|c| {
            *ids.entry(c).or_insert_with(|| {
                let (p, n) = spots[&c];
                m.vertices.push([0, 1, 2].map(|k| ((c[k] as f32 * cell + p[k] / n).clamp(lo[k], hi[k]) - mid[k]) * unit));
                m.vertices.len() as u32 - 1
            })
        }));
    }
    (!m.faces.is_empty()).then_some(m)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::shapes::{make, Shape};

    #[test]
    fn rough_look_keeps_place_and_size() {
        let mut m = make(Shape::Sphere, [50.0, 50.0, 50.0], 400).unwrap();
        m.translate([70.0, -20.0, 12.0]);
        let p = std::env::temp_dir().join(format!("karva_quick_{}.stl", std::process::id()));
        crate::io::save(&m, &p, crate::io::Format::Stl, &Default::default()).unwrap();
        let q = look_from(&p, 1000).unwrap();
        assert!(look(&p).is_none(), "küçük dosyada gerek yok");
        std::fs::remove_file(&p).unwrap();
        let (a, b) = (m.aabb(), q.aabb());
        assert!(b.min[2].abs() < 1e-3 && b.center()[0].abs() < 0.1);
        assert!((0..3).all(|k| (a.size()[k] - b.size()[k]).abs() < 0.4));
        assert!(q.faces.len() < m.faces.len());
        let v = crate::stats::compute(&q).volume / crate::stats::compute(&m).volume;
        assert!((0.97..1.03).contains(&v), "{v}");
    }

    /// `QUICK=dosya.stl cargo test ... quick_time -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn quick_time() {
        let p = std::env::var("QUICK").unwrap();
        let t = std::time::Instant::now();
        let m = look(p.as_ref()).unwrap();
        println!("kaba: {} yüz, {:.2} sn", m.faces.len(), t.elapsed().as_secs_f32());
        let t = std::time::Instant::now();
        let m = crate::io::load(p.as_ref()).unwrap();
        println!("tam: {} yüz, {:.2} sn", m.faces.len(), t.elapsed().as_secs_f32());
        crate::stats::compute(&m);
        println!("ölçülerle {:.2} sn", t.elapsed().as_secs_f32());
    }
}
