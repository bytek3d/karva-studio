//! Ağ bilgisi: boyut, alan, hacim, açık/manifold olmayan kenar, parça sayısı.

use crate::mesh::{cross, dot, len, sub, Aabb, Mesh};
use serde::Serialize;
use std::collections::HashMap;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MeshStats {
    pub vertices: usize,
    pub faces: usize,
    pub aabb: Aabb,
    /// mm²
    pub area: f64,
    /// mm³ (kapalı değilse yaklaşık)
    pub volume: f64,
    /// tek yüze ait kenar sayısı (delik sınırı)
    pub open_edges: usize,
    /// ikiden çok yüze ait kenar sayısı
    pub non_manifold_edges: usize,
    /// yönü komşusuyla çelişen kenar sayısı
    pub flipped_edges: usize,
    /// alanı sıfır olan yüz sayısı
    pub degenerate_faces: usize,
    /// birbirine bağlı parça sayısı (kapalı modelde iç boşluklar sayılmaz)
    pub shells: usize,
    pub watertight: bool,
    pub has_colors: bool,
}

/// Kenar anahtarı: küçük indeks önde
#[inline]
pub fn edge_key(a: u32, b: u32) -> (u32, u32) {
    if a < b { (a, b) } else { (b, a) }
}

pub fn compute(m: &Mesh) -> MeshStats {
    let mut area = 0.0f64;
    let mut vol = 0.0f64;
    let mut degenerate = 0;
    for f in 0..m.faces.len() {
        let [a, b, c] = m.tri(f);
        let n = cross(sub(b, a), sub(c, a));
        let a2 = len(n) as f64;
        if a2 < 1e-12 {
            degenerate += 1;
        }
        area += a2 * 0.5;
        vol += dot(a, cross(b, c)) as f64 / 6.0;
    }
    let mut open = 0;
    let mut nonman = 0;
    let mut flipped = 0;
    let dir = |h: u32| crate::topo::forward(&m.faces, h);
    crate::topo::edge_groups(&m.faces, |g| match g {
        [_] => open += 1,
        [x, y] => flipped += (dir(x.1) == dir(y.1)) as usize,
        _ => nonman += 1,
    });
    let watertight = open == 0 && nonman == 0 && !m.faces.is_empty();
    MeshStats {
        vertices: m.vertices.len(),
        faces: m.faces.len(),
        aabb: m.aabb(),
        area,
        volume: vol.abs(),
        open_edges: open,
        non_manifold_edges: nonman,
        flipped_edges: flipped,
        degenerate_faces: degenerate,
        shells: if watertight { solid_count(m) } else { shell_count(m) },
        watertight,
        has_colors: m.has_colors(),
    }
}

/// Boşluk olmayan (dışa bakan) kabuk sayısı; hepsi ters ise tüm kabuklar
fn solid_count(m: &Mesh) -> usize {
    let labels = shell_labels(m);
    let mut vol: HashMap<u32, f64> = HashMap::new();
    for (i, f) in m.faces.iter().enumerate() {
        *vol.entry(labels[f[0] as usize]).or_default() += signed_volume(m.tri(i));
    }
    match vol.values().filter(|v| **v >= 0.0).count() {
        0 => vol.len(),
        n => n,
    }
}

/// Üçgenin başlangıç noktasıyla oluşturduğu dörtyüzlünün işaretli hacmi
pub fn signed_volume(t: [[f32; 3]; 3]) -> f64 {
    let [a, b, c] = t.map(|v| v.map(|x| x as f64));
    (a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0]) + a[2] * (b[0] * c[1] - b[1] * c[0])) / 6.0
}

/// Kabukların iç içeliği: her kabuğun içinde bulunduğu en küçük kabuk. `shell`: yüz başına kabuk no (0..n).
/// `vol`: kabukların işaretli hacmi. Çok parçalı modelde (n > 400) hesaplanmaz.
pub fn shell_parents(m: &Mesh, shell: &[u32], vol: &[f64]) -> Vec<Option<u32>> {
    let n = vol.len();
    let mut out = vec![None; n];
    if !(2..=400).contains(&n) {
        return out;
    }
    // kabuk başına yüzler, kutu ve içeriden bir nokta (ilk yüzün ağırlık merkezi)
    let mut faces: Vec<Vec<usize>> = vec![Vec::new(); n];
    let mut lo = vec![[f32::MAX; 3]; n];
    let mut hi = vec![[f32::MIN; 3]; n];
    for (i, &s) in shell.iter().enumerate() {
        let s = s as usize;
        faces[s].push(i);
        for v in m.tri(i) {
            for k in 0..3 {
                lo[s][k] = lo[s][k].min(v[k]);
                hi[s][k] = hi[s][k].max(v[k]);
            }
        }
    }
    for i in 0..n {
        let t = m.tri(faces[i][0]);
        // köşegen olmayan ağırlık: ışın düzgün ağların kenarlarına denk gelmesin
        let p = [0, 1, 2].map(|k| t[0][k] * 0.417 + t[1][k] * 0.331 + t[2][k] * 0.252);
        for j in 0..n {
            if i == j || vol[j].abs() <= vol[i].abs() || (0..3).any(|k| lo[i][k] < lo[j][k] || hi[i][k] > hi[j][k]) {
                continue;
            }
            let hits = faces[j]
                .iter()
                .filter(|&&f| {
                    let t = m.tri(f).map(|v| v.map(|x| x as f64));
                    let (x, y) = (p[0] as f64, p[1] as f64);
                    let e = |a: [f64; 3], b: [f64; 3]| (b[0] - a[0]) * (y - a[1]) - (b[1] - a[1]) * (x - a[0]);
                    let w = [e(t[1], t[2]), e(t[2], t[0]), e(t[0], t[1])];
                    let s = w[0] + w[1] + w[2];
                    (w.iter().all(|v| *v > 0.0) || w.iter().all(|v| *v < 0.0)) && (w[0] * t[0][2] + w[1] * t[1][2] + w[2] * t[2][2]) / s > p[2] as f64
                })
                .count();
            if hits % 2 == 1 && out[i].is_none_or(|o: u32| vol[j].abs() < vol[o as usize].abs()) {
                out[i] = Some(j as u32);
            }
        }
    }
    out
}

/// Birden çok modelin toplam bilgisi
pub fn combine<'a>(all: impl IntoIterator<Item = &'a MeshStats>) -> Option<MeshStats> {
    let mut it = all.into_iter();
    let mut t = it.next()?.clone();
    for s in it {
        t.vertices += s.vertices;
        t.faces += s.faces;
        for i in 0..3 {
            t.aabb.min[i] = t.aabb.min[i].min(s.aabb.min[i]);
            t.aabb.max[i] = t.aabb.max[i].max(s.aabb.max[i]);
        }
        t.area += s.area;
        t.volume += s.volume;
        t.open_edges += s.open_edges;
        t.non_manifold_edges += s.non_manifold_edges;
        t.flipped_edges += s.flipped_edges;
        t.degenerate_faces += s.degenerate_faces;
        t.shells += s.shells;
        t.watertight &= s.watertight;
        t.has_colors |= s.has_colors;
    }
    Some(t)
}

/// Köşe paylaşan yüzlerin oluşturduğu parça sayısı (birleşim-bul)
pub fn shell_count(m: &Mesh) -> usize {
    let labels = shell_labels(m);
    let mut seen = std::collections::HashSet::new();
    for f in &m.faces {
        seen.insert(labels[f[0] as usize]);
    }
    seen.len()
}

/// Her köşe için parça kökü
pub fn shell_labels(m: &Mesh) -> Vec<u32> {
    let mut p: Vec<u32> = (0..m.vertices.len() as u32).collect();
    fn find(p: &mut [u32], mut x: u32) -> u32 {
        while p[x as usize] != x {
            p[x as usize] = p[p[x as usize] as usize];
            x = p[x as usize];
        }
        x
    }
    for f in &m.faces {
        let r0 = find(&mut p, f[0]);
        for &v in &f[1..] {
            let r = find(&mut p, v);
            if r != r0 {
                p[r as usize] = r0;
            }
        }
    }
    (0..m.vertices.len() as u32).map(|v| find(&mut p, v)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::io::tests::cube;

    #[test]
    fn cube_stats() {
        let s = compute(&cube());
        assert_eq!(s.faces, 12);
        assert_eq!(s.open_edges, 0);
        assert_eq!(s.flipped_edges, 0);
        assert!(s.watertight);
        assert_eq!(s.shells, 1);
        assert!((s.volume - 1.0).abs() < 1e-6);
        assert!((s.area - 6.0).abs() < 1e-6);
    }
}
