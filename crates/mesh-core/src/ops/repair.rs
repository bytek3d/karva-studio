//! Onarım: köşe kaynağı, bozuk/çift yüz temizliği, yüz yönü tutarlılığı, delik kapama, küçük parça silme.

use super::triangulate::{plane_basis, project, triangulate};
use super::{boundary_loops, transform::face_adjacency};
use crate::mesh::{cross, len, sub, Mesh};
use crate::stats::shell_labels;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

#[derive(Debug, Default, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RepairReport {
    pub welded: usize,
    pub removed_faces: usize,
    pub flipped: usize,
    pub holes: usize,
    /// çözülen düğümlü (ikiden çok yüzlü) kenar
    pub untangled: usize,
    pub shells: usize,
    /// silinen küçük parça
    pub removed_shells: usize,
    /// açık bırakılan dış kenar
    pub left_open: usize,
    /// uçları ince şeritle kapatılan dış kenar
    pub closed_ends: usize,
}

/// Otomatik onarımın adımları; kapalı adım atlanır
#[derive(Serialize, Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RepairOptions {
    /// bu uzaklıktan (mm) yakın köşeler birleşir; 0: birleştirme
    pub weld: f32,
    /// sıfır alanlı ve çift yüzleri sil
    pub clean: bool,
    /// yüz yönlerini düzelt
    pub orient: bool,
    pub holes: bool,
    /// yalnız bu genişliğe (mm) kadar olan delikler; 0: hepsi
    pub max_hole: f32,
    /// en büyük parçanın bu yüzdesinden küçük parçaları sil; 0: silme
    pub small_shells: f32,
    /// var olan yüzlerin yeri değişmez, düğüm çözmek için yüz silinmez
    pub keep_surface: bool,
    /// yüzeyin bittiği dış kenar da (açık tarama) kapatılır; değilse yalnız içindeki delikler
    pub close_rim: bool,
    /// > 0: dış kenarda yalnız uçlar bu kalınlıkla (mm) kapanır, içi boş kalır (`close_rim`in yerine geçer)
    pub rim_wall: f32,
}

impl Default for RepairOptions {
    fn default() -> Self {
        Self { weld: 1e-3, clean: true, orient: true, holes: true, max_hole: 0.0, small_shells: 0.0, keep_surface: false, close_rim: true, rim_wall: 0.0 }
    }
}

/// `tol` mm'den yakın köşeleri birleştirir; birleşen köşe sayısını döner
pub fn weld(m: &mut Mesh, tol: f32) -> usize {
    let tol = tol.max(1e-6);
    let n = m.vertices.len();
    let key = |v: &[f32; 3]| ((v[0] / tol).round() as i64, (v[1] / tol).round() as i64, (v[2] / tol).round() as i64);
    let mut map: HashMap<(i64, i64, i64), u32> = HashMap::with_capacity(n);
    let mut remap = vec![0u32; n];
    let mut verts = Vec::with_capacity(n);
    let mut cols = m.colors.as_ref().map(|_| Vec::with_capacity(n));
    for (i, v) in m.vertices.iter().enumerate() {
        let id = *map.entry(key(v)).or_insert_with(|| {
            verts.push(*v);
            if let (Some(c), Some(src)) = (cols.as_mut(), m.colors.as_ref()) {
                c.push(src[i]);
            }
            (verts.len() - 1) as u32
        });
        remap[i] = id;
    }
    let merged = n - verts.len();
    for f in &mut m.faces {
        for i in f.iter_mut() {
            *i = remap[*i as usize];
        }
    }
    m.vertices = verts;
    m.colors = cols;
    merged
}

/// Alanı sıfır, köşesi tekrarlı ve birebir aynı (çift) yüzleri siler
pub fn remove_degenerate(m: &mut Mesh) -> usize {
    let before = m.faces.len();
    let mut seen = HashSet::with_capacity(before);
    let v = std::mem::take(&mut m.vertices);
    m.retain_faces(|f| {
        if f[0] == f[1] || f[1] == f[2] || f[0] == f[2] {
            return false;
        }
        let (a, b, c) = (v[f[0] as usize], v[f[1] as usize], v[f[2] as usize]);
        if len(cross(sub(b, a), sub(c, a))) < 1e-12 {
            return false;
        }
        let mut k = *f;
        k.sort_unstable();
        seen.insert(k)
    });
    m.vertices = v;
    let removed = before - m.faces.len();
    m.compact();
    removed
}

/// Komşu yüzlerin sarımını tutarlı yapar; kapalı parçalarda normaller dışa bakar. Çevrilen yüz sayısı.
pub fn fix_orientation(m: &mut Mesh) -> usize {
    let nf = m.faces.len();
    let opp = crate::topo::opposites(&m.faces);
    let mut flip = vec![false; nf];
    let mut comp = vec![u32::MAX; nf];
    let mut ncomp = 0u32;
    for s in 0..nf {
        if comp[s] != u32::MAX {
            continue;
        }
        comp[s] = ncomp;
        let mut stack = vec![s];
        while let Some(f) = stack.pop() {
            for h in f * 3..f * 3 + 3 {
                let o = opp[h];
                if o == crate::topo::NONE {
                    continue; // sınır ya da manifold olmayan kenar: yayılma yok
                }
                let g = o as usize / 3;
                if comp[g] != u32::MAX {
                    continue;
                }
                // tutarlı sarımda ortak kenar iki yüzde zıt yönde dolaşılır
                let my_dir = crate::topo::forward(&m.faces, h as u32) ^ flip[f];
                flip[g] = crate::topo::forward(&m.faces, o) == my_dir;
                comp[g] = ncomp;
                stack.push(g);
            }
        }
        ncomp += 1;
    }
    // parça başına işaretli hacim < 0 ise parçanın tamamını çevir
    let mut vol = vec![0.0f64; ncomp as usize];
    for i in 0..nf {
        let v = crate::stats::signed_volume(m.tri(i));
        vol[comp[i] as usize] += if flip[i] { -v } else { v };
    }
    // başka parçanın içinde ve ona göre ters duran kabuk boşluktur: içe bakmalı
    let parent = crate::stats::shell_parents(m, &comp, &vol);
    let mut want = vec![0.0f64; vol.len()];
    let mut order: Vec<usize> = (0..vol.len()).collect();
    order.sort_by(|&a, &b| vol[b].abs().total_cmp(&vol[a].abs()));
    for i in order {
        want[i] = match parent[i].map(|p| p as usize) {
            Some(p) if (vol[p] < 0.0) != (vol[i] < 0.0) => -want[p],
            _ => 1.0,
        };
    }
    let mut count = 0;
    for (i, f) in m.faces.iter_mut().enumerate() {
        let fl = flip[i] ^ ((vol[comp[i] as usize] < 0.0) != (want[comp[i] as usize] < 0.0));
        if fl {
            f.swap(1, 2);
            count += 1;
        }
    }
    count
}

/// Yüzler tutarsızsa ya da kapalı gövde içi dışına dönükse düzeltir; açık yüzeye karışmaz. Yüz sırası değişmez
pub fn face_outward(m: &mut Mesh) {
    let s = crate::stats::compute(m);
    if s.flipped_edges > 0 || (s.watertight && (0..m.faces.len()).map(|f| crate::stats::signed_volume(m.tri(f))).sum::<f64>() < 0.0) {
        fix_orientation(m);
    }
}

/// Bütün yüzlerin yönünü çevirir (içi dışına)
pub fn flip_all(m: &mut Mesh) {
    for f in &mut m.faces {
        f.swap(1, 2);
    }
}

/// En çok `max_edges` kenarlı delikleri kapatır; kapatılan delik sayısı
pub fn fill_holes(m: &mut Mesh, max_edges: usize) -> usize {
    fill_holes_upto(m, max_edges, f32::INFINITY)
}

/// Deliğin sınır kutusunun köşegeni (mm)
fn hole_size(m: &Mesh, lp: &[u32]) -> f32 {
    extent(&lp.iter().map(|&i| m.vertices[i as usize]).collect::<Vec<_>>())
}

pub(crate) fn extent(pts: &[[f32; 3]]) -> f32 {
    let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
    for p in pts {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    len(sub(hi, lo))
}

/// `fill_holes`; `max_size` mm'den geniş delikler açık kalır
pub fn fill_holes_upto(m: &mut Mesh, max_edges: usize, max_size: f32) -> usize {
    fill_loops(m, boundary_loops(&m.faces), max_edges, max_size)
}

/// Açık kenarları deliklere ve dış kenarlara ayırır: genişliği parçasının yarısını geçen kenar delik değil, yüzeyin bittiği yerdir
fn split_rims(m: &Mesh) -> (Vec<Vec<u32>>, Vec<Vec<u32>>) {
    let label = shell_labels(m);
    let mut size: HashMap<u32, ([f32; 3], [f32; 3])> = HashMap::new();
    for f in &m.faces {
        for &v in f {
            let b = size.entry(label[v as usize]).or_insert(([f32::MAX; 3], [f32::MIN; 3]));
            for k in 0..3 {
                b.0[k] = b.0[k].min(m.vertices[v as usize][k]);
                b.1[k] = b.1[k].max(m.vertices[v as usize][k]);
            }
        }
    }
    let all = boundary_loops(&m.faces);
    all.into_iter().partition(|l| {
        let b = size[&label[l[0] as usize]];
        hole_size(m, l) < 0.5 * len(sub(b.1, b.0))
    })
}

/// Yüzeyin içindeki delikleri kapatır, dış kenarlarını açık bırakır. Dönen: kapanan delik, açık kalan kenar
pub fn fill_inner_holes(m: &mut Mesh, max_size: f32) -> (usize, usize) {
    let (holes, rims) = split_rims(m);
    (fill_loops(m, holes, 100_000, max_size), rims.len())
}

fn fill_loops(m: &mut Mesh, loops: Vec<Vec<u32>>, max_edges: usize, max_size: f32) -> usize {
    // kapak, deliğin kenarındaki yüzün rengini alır
    let mut edge_col = HashMap::new();
    if let Some(c) = &m.face_colors {
        for (f, &c) in m.faces.iter().zip(c) {
            for k in 0..3 {
                edge_col.insert((f[k], f[(k + 1) % 3]), c);
            }
        }
    }
    let mut filled = 0;
    let mut curved = Vec::new();
    let meter = crate::cancel::Meter::new();
    let count = loops.len() as f32;
    for (i, lp) in loops.into_iter().enumerate() {
        meter.at(0.1 * i as f32 / count);
        if lp.len() > max_edges.max(3) || (max_size.is_finite() && hole_size(m, &lp) > max_size) {
            continue;
        }
        // kapatan yüzler döngünün tersinde dolaşır
        let rev: Vec<u32> = lp.iter().rev().copied().collect();
        let p3: Vec<[f32; 3]> = rev.iter().map(|&i| m.vertices[i as usize]).collect();
        let (u, v, w) = plane_basis(&p3);
        // eğri kenar düzlemde üçgenlenirse uzun üçgenler boşluğu keser ve yüzeye biner
        let (lo, hi) = p3.iter().map(|p| (0..3).map(|k| p[k] as f64 * w[k]).sum::<f64>()).fold((f64::MAX, f64::MIN), |a, h| (a.0.min(h), a.1.max(h)));
        let flat = hi - lo < 0.01 * extent(&p3) as f64;
        let p2: Vec<_> = p3.iter().map(|p| project(*p, u, v)).collect();
        // izdüşüm Newell normaline göre: çokgen CCW çıkar, üçgenler de CCW (normal = döngü normali)
        match triangulate(&p2, &[]) {
            Some(tris) if flat && tris.len() == rev.len() - 2 => {
                for t in tris {
                    m.faces.push([rev[t[0]], rev[t[1]], rev[t[2]]]);
                }
            }
            // düz olmayan kenar
            _ => {
                curved.push((rev, edge_col.get(&(lp[0], lp[1])).copied().unwrap_or(crate::mesh::DEFAULT_COLOR)));
                filled += 1;
                continue;
            }
        }
        if let Some(c) = m.face_colors.as_mut() {
            c.resize(m.faces.len(), edge_col.get(&(lp[0], lp[1])).copied().unwrap_or(crate::mesh::DEFAULT_COLOR));
        }
        filled += 1;
    }
    if !curved.is_empty() {
        meter.span(0.1, 1.0, || super::heal::film_over(m, &curved));
    }
    filled
}

/// Yüz sayısı en büyük parçanın `percent` yüzdesinden az olan parçaları siler; silinen parça sayısı.
/// `percent >= 100` yalnız en büyük parçayı bırakır.
pub fn remove_small_shells(m: &mut Mesh, percent: f32) -> usize {
    // boşluklar içinde bulundukları parçayla birlikte sayılır, kalır ya da silinir
    let labels = solid_labels(m);
    let mut count: HashMap<u32, usize> = HashMap::new();
    for f in &m.faces {
        *count.entry(labels[f[0] as usize]).or_default() += 1;
    }
    let Some((&big, &max)) = count.iter().max_by_key(|e| *e.1) else { return 0 };
    let keep = |l: u32| if percent >= 100.0 { l == big } else { count[&l] as f32 >= max as f32 * percent / 100.0 };
    let removed = count.keys().filter(|&&l| !keep(l)).count();
    if removed > 0 {
        m.retain_faces(|f| keep(labels[f[0] as usize]));
        m.compact();
    }
    removed
}

/// Köşe başına parça kökü; iç boşluk, içinde bulunduğu parçanın kökünü alır
fn solid_labels(m: &Mesh) -> Vec<u32> {
    let mut labels = shell_labels(m);
    let mut ids: HashMap<u32, u32> = HashMap::new();
    let mut roots = Vec::new();
    let shell: Vec<u32> = m
        .faces
        .iter()
        .map(|f| {
            let l = labels[f[0] as usize];
            *ids.entry(l).or_insert_with(|| {
                roots.push(l);
                roots.len() as u32 - 1
            })
        })
        .collect();
    let mut vol = vec![0.0f64; roots.len()];
    for (i, &s) in shell.iter().enumerate() {
        vol[s as usize] += crate::stats::signed_volume(m.tri(i));
    }
    let parent = crate::stats::shell_parents(m, &shell, &vol);
    let root: HashMap<u32, u32> = (0..roots.len())
        .filter_map(|i| parent[i].filter(|&p| (vol[p as usize] < 0.0) != (vol[i] < 0.0)).map(|p| (roots[i], roots[p as usize])))
        .collect();
    for l in &mut labels {
        if let Some(&r) = root.get(l) {
            *l = r;
        }
    }
    labels
}

/// Baskı için tam onarım: kaynak, temizlik, yön, delik kapama
pub fn auto_repair(m: &mut Mesh) -> RepairReport {
    repair_with(m, &RepairOptions::default())
}

/// Seçilen adımlarla onarım
pub fn repair_with(m: &mut Mesh, o: &RepairOptions) -> RepairReport {
    let p = crate::cancel::Meter::new();
    let mut r = RepairReport::default();
    if o.weld > 0.0 {
        r.welded = weld(m, o.weld);
        p.at(0.06);
    }
    if o.clean {
        r.removed_faces = remove_degenerate(m);
        p.at(0.1);
    }
    if o.orient {
        r.flipped = fix_orientation(m);
        p.at(0.16);
    }
    let mut max = if o.max_hole > 0.0 { o.max_hole } else { f32::INFINITY };
    if o.holes {
        // uzun kenarı kapatmak onarımın çoğudur
        let long = o.close_rim && o.rim_wall <= 0.0 && super::boundary_loops(&m.faces).iter().any(|l| l.len() > 1000);
        p.span(0.16, if long { 0.9 } else { 0.4 }, || {
            if o.close_rim && o.rim_wall <= 0.0 {
                r.holes = fill_holes_upto(m, 100_000, max);
            } else {
                (r.holes, r.left_open) = fill_inner_holes(m, max);
            }
        });
        if r.holes > 0 && o.orient {
            // kapaklar yeni kenar ekler: yön son bir kez denetlenir
            r.flipped += fix_orientation(m);
            p.at(0.44);
        }
    }
    // düğüm çözme de delik kapatır: açık bırakılan dış kenara dokunmasın
    if !o.close_rim || o.rim_wall > 0.0 {
        max = split_rims(m).1.iter().map(|l| hole_size(m, l) * 0.99).fold(max, f32::min);
    }
    if o.clean && o.holes && !o.keep_surface && super::untangle::tangled(m) > 0 {
        r.untangled = super::untangle::tangled(m);
        let end = if o.rim_wall > 0.0 { 0.6 } else { 0.95 };
        r.removed_faces += p.span(0.45, end, || super::untangle::untangle(m, max));
        if o.orient {
            r.flipped += fix_orientation(m);
        }
    }
    if o.small_shells > 0.0 {
        r.removed_shells = remove_small_shells(m, o.small_shells);
    }
    if o.holes && o.rim_wall > 0.0 && r.left_open > 0 {
        // kapatılamazsa kenar açık kalır, rapor da öyle der
        if let Ok(n) = p.span(0.6, 0.98, || super::ends::close_ends(m, o.rim_wall)) {
            r.closed_ends = n;
            r.left_open = 0;
        }
    }
    r.shells = crate::stats::shell_count(m);
    r
}

/// Yüz komşuluğu dışa açık (işlemler arası ortak)
pub fn adjacency(m: &Mesh) -> Vec<Vec<u32>> {
    face_adjacency(m)
}

/// Modeli parçalarına ayırır (iç boşluklar parçasıyla kalır), büyükten küçüğe
pub fn split_solids(m: &Mesh) -> Vec<Mesh> {
    let labels = solid_labels(m);
    let mut ids: HashMap<u32, usize> = HashMap::new();
    let mut faces: Vec<Vec<usize>> = Vec::new();
    for (i, f) in m.faces.iter().enumerate() {
        let k = *ids.entry(labels[f[0] as usize]).or_insert_with(|| {
            faces.push(Vec::new());
            faces.len() - 1
        });
        faces[k].push(i);
    }
    faces.sort_by_key(|f| std::cmp::Reverse(f.len()));
    faces
        .iter()
        .map(|list| {
            // yalnız bu parçanın köşeleri kopyalanır: çok parçalı modelde de hızlı
            let mut map: HashMap<u32, u32> = HashMap::new();
            let mut out = Mesh { colors: m.colors.as_ref().map(|_| Vec::new()), ..Default::default() };
            for &i in list {
                out.faces.push(m.faces[i].map(|v| {
                    *map.entry(v).or_insert_with(|| {
                        out.vertices.push(m.vertices[v as usize]);
                        if let (Some(o), Some(c)) = (&mut out.colors, &m.colors) {
                            o.push(c[v as usize]);
                        }
                        out.vertices.len() as u32 - 1
                    })
                }));
            }
            out.face_colors = m.face_colors.as_ref().map(|c| list.iter().map(|&i| c[i]).collect());
            out
        })
        .collect()
}

/// Yüzeyin `p` noktasına uzaklığının karesi
pub fn surface_dist2(m: &Mesh, p: [f32; 3]) -> f32 {
    use rayon::prelude::*;
    (0..m.faces.len()).into_par_iter().map(|f| super::refine::dist2(p, m.tri(f))).reduce(|| f32::MAX, f32::min)
}

/// `p`ye en yakın, `n` yönüne bakan yüz ve uzaklığının karesi
pub fn nearest_face(m: &Mesh, p: [f32; 3], n: [f32; 3]) -> Option<(usize, f32)> {
    use rayon::prelude::*;
    (0..m.faces.len())
        .into_par_iter()
        .filter(|&f| crate::mesh::dot(m.face_normal(f), n) > 0.9)
        .map(|f| (f, super::refine::dist2(p, m.tri(f))))
        .min_by(|a, b| a.1.total_cmp(&b.1))
}

/// Seçilen yüzün parçasını siler; `keep` ise yalnız onu bırakır. Dönen: silinen yüz sayısı
pub fn split_shell(m: &mut Mesh, face: usize, keep: bool) -> Result<usize, String> {
    let f = *m.faces.get(face).ok_or("Geçersiz yüz")?;
    let labels = solid_labels(m);
    let l = labels[f[0] as usize];
    let n = m.faces.len();
    m.retain_faces(|f| (labels[f[0] as usize] == l) == keep);
    m.compact();
    Ok(n - m.faces.len())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::io::tests::cube;
    use crate::stats::compute;

    #[test]
    fn hole_fill_and_orientation() {
        let mut m = cube();
        let v0 = compute(&m).volume;
        // iki yüzü sil (kare delik), bir yüzü ters çevir, bir yüzü çiftle
        m.faces.remove(0);
        m.faces.remove(0);
        m.faces[3].swap(1, 2);
        let dup = m.faces[4];
        m.faces.push(dup);
        let r = auto_repair(&mut m);
        let s = compute(&m);
        assert_eq!(r.holes, 1);
        assert!(r.flipped >= 1);
        assert_eq!(r.removed_faces, 1);
        assert!(s.watertight, "{s:?}");
        assert_eq!(s.flipped_edges, 0);
        assert!((s.volume - v0).abs() < 1e-3, "{} {}", s.volume, v0);
    }

    #[test]
    fn repair_options_skip_steps() {
        let mut open = cube();
        open.faces.remove(0);
        open.faces.remove(0);
        let off = RepairOptions { weld: 0.0, clean: false, orient: false, holes: false, max_hole: 0.0, small_shells: 0.0, keep_surface: false, close_rim: true, rim_wall: 0.0 };
        let mut m = open.clone();
        let r = repair_with(&mut m, &off);
        assert_eq!((r.holes, r.flipped, r.removed_faces, m.faces.len()), (0, 0, 0, 10));
        // delik sınırdan genişse açık kalır
        let size = hole_size(&open, &boundary_loops(&open.faces)[0]);
        for (max, n) in [(size * 0.9, 0), (size * 1.1, 1)] {
            let mut m = open.clone();
            assert_eq!(repair_with(&mut m, &RepairOptions { max_hole: max, ..Default::default() }).holes, n);
        }
    }

    /// Ağız taraması gibi: at nalı boyunca uzanan, altı açık kemer; kenarı tırtıklı
    fn horseshoe() -> Mesh {
        let (n, k) = (300u32, 24u32);
        let mut m = Mesh::default();
        for i in 0..=n {
            let a = (i as f32 / n as f32 * 250.0 - 35.0).to_radians();
            for j in 0..=k {
                let b = j as f32 / k as f32 * std::f32::consts::PI;
                let jag = if j == 0 || j == k { ((i * 7919) % 13) as f32 / 13.0 * 0.8 } else { 0.0 };
                let r = 25.0 - 6.0 * b.cos();
                m.vertices.push([r * a.cos(), r * a.sin(), 8.0 * b.sin() - jag + 2.0 * (a * 2.0).sin()]);
            }
        }
        for i in 0..n {
            for j in 0..k {
                let (a, b) = (i * (k + 1) + j, (i + 1) * (k + 1) + j);
                m.faces.extend([[a, b, b + 1], [a, b + 1, a + 1]]);
            }
        }
        m
    }

    #[test]
    fn scan_rim_is_not_a_fan() {
        let src = horseshoe();
        let mut m = src.clone();
        let r = auto_repair(&mut m);
        let s = compute(&m);
        assert!(r.holes == 1 && s.watertight && s.flipped_edges == 0, "{s:?}");
        // at nalının ortası boş kalır: hiçbir yüz oradan geçmez
        let center = [0.0, 0.0, 0.0];
        assert!(surface_dist2(&m, center).sqrt() > 15.0, "{}", surface_dist2(&m, center).sqrt());
        // tırtıklı kenarda birkaç küçük üçgen birbirine girebilir
        let bad = crate::ops::boolean::crossing_faces(&m);
        assert!(bad * 100 < m.faces.len(), "{bad}");
        // yarım elips kesit: π/2 · 6 · 8, orta çizgi 25 mm yarıçaplı 250° yay
        let want = std::f64::consts::PI / 2.0 * 48.0 * 25.0 * 250f64.to_radians();
        assert!((s.volume - want).abs() < want * 0.1, "{} {want}", s.volume);
    }

    #[test]
    fn keep_surface_fills_only_holes() {
        let mut open = horseshoe();
        // ortasından delik
        let h = open.faces.len() / 2 + 20;
        open.faces.drain(h..h + 6);
        let mut m = open.clone();
        let r = repair_with(&mut m, &RepairOptions { keep_surface: true, close_rim: false, orient: false, ..Default::default() });
        assert_eq!((r.holes, r.left_open), (1, 1));
        assert!((0..open.faces.len()).all(|f| m.tri(f) == open.tri(f)));
        assert_eq!(boundary_loops(&m.faces).len(), 1);
    }

    /// Kullanıcı taraması: `SCAN_FILE=…/1494dis.stl`; `SCAN_OUT` verilirse sonucu ve görüntüsünü yazar
    #[test]
    #[ignore]
    fn scan_repair() {
        let src = crate::io::load(std::path::Path::new(&std::env::var("SCAN_FILE").unwrap())).unwrap();
        for keep in [false, true] {
            let mut m = src.clone();
            let t = std::time::Instant::now();
            let r = repair_with(&mut m, &RepairOptions { keep_surface: keep, close_rim: !keep, ..Default::default() });
            println!("koru {keep}: {:?} {r:?}\n  {:?}\n  kesişen yüz {}", t.elapsed(), compute(&m), crate::ops::boolean::crossing_faces(&m));
            assert!((0..src.faces.len()).all(|f| m.tri(f) == src.tri(f)), "var olan yüzler değişmemeli");
            if let Ok(d) = std::env::var("SCAN_OUT") {
                for (i, pitch) in [0.6f32, -0.6, -1.3].into_iter().enumerate() {
                    let v = crate::render::View { yaw: 0.6, pitch, ..Default::default() };
                    std::fs::write(format!("{d}/{keep}{i}.png"), crate::render::encode_png(&crate::render::render(&m, 640, &v))).unwrap();
                }
            }
        }
    }

    #[test]
    fn inside_out_is_fixed() {
        let orig = cube();
        let mut m = cube();
        flip_all(&mut m);
        assert!(crate::mesh::dot(m.face_normal(0), orig.face_normal(0)) < -0.99);
        assert_eq!(fix_orientation(&mut m), 12);
        for f in 0..12 {
            assert!(crate::mesh::dot(m.face_normal(f), orig.face_normal(f)) > 0.99);
        }
    }

    #[test]
    fn small_shells_and_weld() {
        let mut m = cube();
        let mut small = cube();
        crate::ops::transform::scale(&mut small, [0.1, 0.1, 0.1]).unwrap();
        small.translate([50., 0., 0.]);
        crate::ops::append(&mut m, &small);
        // birinci küpü de iki kopya köşeye böl (kaynak testi)
        let n = m.vertices.len() as u32;
        m.vertices.push(m.vertices[0]);
        m.faces[0][0] = n;
        assert_eq!(weld(&mut m, 1e-3), 1);
        assert_eq!(remove_small_shells(&mut m, 50.0), 0, "ikisi de 12 yüz");
        assert_eq!(remove_small_shells(&mut m, 100.0), 1);
        assert_eq!(m.faces.len(), 12);
    }

    #[test]
    fn split_shell_removes_or_keeps() {
        let mut two = crate::io::tests::cube();
        let mut b = two.clone();
        b.translate([100.0, 0.0, 0.0]);
        let n = two.faces.len();
        crate::ops::append(&mut two, &b);
        for keep in [true, false] {
            let mut m = two.clone();
            assert_eq!(split_shell(&mut m, 0, keep).unwrap(), n);
            assert_eq!(m.aabb().min[0] < 50.0, keep);
        }
        assert!(split_shell(&mut two, 9999, true).is_err());
    }
}
#[cfg(test)]
#[test]
#[ignore]
/// Kapatılan gerçek tarama her yükseklikte kesilebilmeli: SCAN_FILE=…
fn scan_cuts() {
    let mut m = crate::io::load(std::path::Path::new(&std::env::var("SCAN_FILE").unwrap())).unwrap();
    auto_repair(&mut m);
    println!("kesişen yüz {}", crate::ops::boolean::crossing_faces(&m));
    let b = m.aabb();
    for k in 1..12 {
        let z = b.min[2] + (b.max[2] - b.min[2]) * k as f32 / 12.0;
        let s = crate::stats::compute(&crate::ops::cut::cut(&m, 2, z, crate::ops::cut::Keep::Both).unwrap());
        println!("kesit {z:.1}: açık {} düğüm {} ters {} hacim {:.1}", s.open_edges, s.non_manifold_edges, s.flipped_edges, s.volume);
        assert_eq!(s.open_edges, 0);
    }
}
