//! Üçgen ağ: köşeler, yüzler ve isteğe bağlı köşe renkleri.
//! Birim mm'dir. Komşuluk ve normaller ihtiyaç duyulduğunda hesaplanır, ağ içinde saklanmaz.

use rayon::prelude::*;
use serde::Serialize;
use std::collections::HashMap;

/// RGBA, 0-255
pub type Rgba = [u8; 4];

#[derive(Debug, Clone, Default)]
pub struct Mesh {
    pub vertices: Vec<[f32; 3]>,
    pub faces: Vec<[u32; 3]>,
    /// köşe başına renk; `None` ise model renksizdir
    pub colors: Option<Vec<Rgba>>,
    /// yüz başına renk (3MF'deki keskin renk sınırları). Doluysa `colors` boştur.
    pub face_colors: Option<Vec<Rgba>>,
    /// nokta bulutunda dosyadan gelen yönler (sıfır: bilinmiyor); yüzü olan ağda kullanılmaz
    pub normals: Option<Vec<[f32; 3]>>,
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Aabb {
    pub min: [f32; 3],
    pub max: [f32; 3],
}

impl Aabb {
    pub fn size(&self) -> [f32; 3] {
        [self.max[0] - self.min[0], self.max[1] - self.min[1], self.max[2] - self.min[2]]
    }
    pub fn center(&self) -> [f32; 3] {
        [(self.min[0] + self.max[0]) * 0.5, (self.min[1] + self.max[1]) * 0.5, (self.min[2] + self.max[2]) * 0.5]
    }
}

/// Köşe kaynaklama: aynı noktaya düşen köşeler (1 mikron ızgarada) tek köşe olur.
pub struct Welder {
    map: HashMap<(i64, i64, i64), u32>,
    pub vertices: Vec<[f32; 3]>,
}

impl Welder {
    pub fn with_capacity(n: usize) -> Self {
        Self { map: HashMap::with_capacity(n), vertices: Vec::with_capacity(n) }
    }

    #[inline]
    pub fn add(&mut self, p: [f32; 3]) -> u32 {
        let key = ((p[0] as f64 * 1000.0).round() as i64, (p[1] as f64 * 1000.0).round() as i64, (p[2] as f64 * 1000.0).round() as i64);
        if let Some(&i) = self.map.get(&key) {
            return i;
        }
        let i = self.vertices.len() as u32;
        self.vertices.push(p);
        self.map.insert(key, i);
        i
    }

    pub fn finish(self, faces: Vec<[u32; 3]>) -> Mesh {
        Mesh::new(self.vertices, faces)
    }
}

/// Renksiz köşeye verilen renk (açık gri)
pub const DEFAULT_COLOR: Rgba = [200, 200, 200, 255];

/// Üç köşe renginin ortalaması
pub fn mean_color(c: [Rgba; 3]) -> Rgba {
    [0, 1, 2, 3].map(|i| ((c[0][i] as u16 + c[1][i] as u16 + c[2][i] as u16) / 3) as u8)
}

impl Mesh {
    pub fn new(vertices: Vec<[f32; 3]>, faces: Vec<[u32; 3]>) -> Self {
        Self { vertices, faces, colors: None, face_colors: None, normals: None }
    }

    pub fn has_colors(&self) -> bool {
        self.colors.is_some() || self.face_colors.is_some()
    }

    /// Koşulu sağlamayan yüzleri siler; yüz renkleri birlikte süzülür (köşeler için `compact` çağrılmalı)
    pub fn retain_faces(&mut self, mut keep: impl FnMut(&[u32; 3]) -> bool) {
        let k: Vec<bool> = self.faces.iter().map(&mut keep).collect();
        let mut it = k.iter();
        self.faces.retain(|_| *it.next().unwrap());
        if let Some(c) = self.face_colors.as_mut() {
            let mut it = k.iter();
            c.retain(|_| *it.next().unwrap());
        }
    }

    /// Renkleri yüz başına çevirir (renksiz model varsayılan renk alır)
    pub fn to_face_colors(&mut self) -> &mut Vec<Rgba> {
        let v = self.colors.take();
        let faces = &self.faces;
        self.face_colors.get_or_insert_with(|| match v {
            Some(v) => faces.iter().map(|f| mean_color(f.map(|i| v[i as usize]))).collect(),
            None => vec![DEFAULT_COLOR; faces.len()],
        })
    }

    /// Yüz renklerini köşe rengine çevirir: renk sınırındaki köşeler çoğaltılır (yalnız köşe rengi taşıyan biçimler için)
    pub fn split_by_color(&self) -> Mesh {
        let Some(fc) = &self.face_colors else { return self.clone() };
        let mut map: HashMap<(u32, Rgba), u32> = HashMap::with_capacity(self.vertices.len());
        let mut out = Mesh { faces: Vec::with_capacity(self.faces.len()), ..Default::default() };
        let mut cols = Vec::with_capacity(self.vertices.len());
        for (f, &c) in self.faces.iter().zip(fc) {
            let g = f.map(|i| {
                *map.entry((i, c)).or_insert_with(|| {
                    out.vertices.push(self.vertices[i as usize]);
                    cols.push(c);
                    cols.len() as u32 - 1
                })
            });
            out.faces.push(g);
        }
        out.colors = Some(cols);
        out
    }

    /// Bağımsız üçgenlerden (STL gibi) kaynaklanmış ağ kurar; yozlaşmış üçgenler atılır.
    pub fn from_triangle_soup(tris: impl Iterator<Item = [[f32; 3]; 3]>) -> Result<Self, String> {
        let (lo, _) = tris.size_hint();
        let mut w = Welder::with_capacity((lo / 2).max(1024));
        let mut faces = Vec::with_capacity(lo);
        for t in tris {
            if !t.iter().flatten().all(|c| c.is_finite()) {
                continue;
            }
            let f = [w.add(t[0]), w.add(t[1]), w.add(t[2])];
            if f[0] != f[1] && f[1] != f[2] && f[0] != f[2] {
                faces.push(f);
            }
        }
        if faces.is_empty() {
            return Err("Dosyada geçerli üçgen bulunamadı".into());
        }
        Ok(w.finish(faces))
    }

    /// Yalnız noktalardan oluşan tarama: yüz isteyen işlemler uygulanamaz
    pub fn is_cloud(&self) -> bool {
        self.faces.is_empty() && !self.vertices.is_empty()
    }

    pub fn is_empty(&self) -> bool {
        self.faces.is_empty()
    }

    pub fn aabb(&self) -> Aabb {
        let mut min = [f32::INFINITY; 3];
        let mut max = [f32::NEG_INFINITY; 3];
        for v in &self.vertices {
            for i in 0..3 {
                min[i] = min[i].min(v[i]);
                max[i] = max[i].max(v[i]);
            }
        }
        if self.vertices.is_empty() {
            return Aabb { min: [0.0; 3], max: [0.0; 3] };
        }
        Aabb { min, max }
    }

    #[inline]
    pub fn tri(&self, f: usize) -> [[f32; 3]; 3] {
        let [a, b, c] = self.faces[f];
        [self.vertices[a as usize], self.vertices[b as usize], self.vertices[c as usize]]
    }

    /// Yüz normali (birim), alanı sıfır yüzde [0,0,1]
    pub fn face_normal(&self, f: usize) -> [f32; 3] {
        let [a, b, c] = self.tri(f);
        normalize(cross(sub(b, a), sub(c, a)))
    }

    /// Alan ağırlıklı köşe normalleri
    pub fn vertex_normals(&self) -> Vec<[f32; 3]> {
        let mut acc = vec![[0.0f32; 3]; self.vertices.len()];
        for f in 0..self.faces.len() {
            let [a, b, c] = self.tri(f);
            let n = cross(sub(b, a), sub(c, a));
            for &i in &self.faces[f] {
                let v = &mut acc[i as usize];
                v[0] += n[0];
                v[1] += n[1];
                v[2] += n[2];
            }
        }
        acc.par_iter_mut().for_each(|n| *n = normalize(*n));
        acc
    }

    /// Bütün köşelere aynı dönüşüm: p' = R p + t (R satır düzeninde 3x3)
    pub fn transform(&mut self, r: [[f32; 3]; 3], t: [f32; 3]) {
        let det = r[0][0] * (r[1][1] * r[2][2] - r[1][2] * r[2][1]) - r[0][1] * (r[1][0] * r[2][2] - r[1][2] * r[2][0])
            + r[0][2] * (r[1][0] * r[2][1] - r[1][1] * r[2][0]);
        self.vertices.par_iter_mut().for_each(|p| {
            let q = *p;
            for i in 0..3 {
                p[i] = r[i][0] * q[0] + r[i][1] * q[1] + r[i][2] * q[2] + t[i];
            }
        });
        if let Some(n) = self.normals.as_mut() {
            n.par_iter_mut().for_each(|n| *n = [0, 1, 2].map(|i| r[i][0] * n[0] + r[i][1] * n[1] + r[i][2] * n[2]));
        }
        // aynalama yüz yönünü ters çevirir: içi dışa dönmesin
        if det < 0.0 {
            self.faces.par_iter_mut().for_each(|f| f.swap(1, 2));
        }
    }

    pub fn translate(&mut self, t: [f32; 3]) {
        self.transform([[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]], t);
    }

    /// Kullanılmayan köşeleri atar, indeksleri sıkıştırır.
    pub fn compact(&mut self) {
        let mut map = vec![u32::MAX; self.vertices.len()];
        let mut verts = Vec::with_capacity(self.vertices.len());
        let mut cols = self.colors.as_ref().map(|_| Vec::with_capacity(self.vertices.len()));
        for f in self.faces.iter_mut() {
            for i in f.iter_mut() {
                let k = *i as usize;
                if map[k] == u32::MAX {
                    map[k] = verts.len() as u32;
                    verts.push(self.vertices[k]);
                    if let (Some(c), Some(src)) = (cols.as_mut(), self.colors.as_ref()) {
                        c.push(src[k]);
                    }
                }
                *i = map[k];
            }
        }
        self.vertices = verts;
        self.colors = cols;
    }
}

// ------------------------------------------------------------------ vektör yardımcıları

#[inline]
pub fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

#[inline]
pub fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

#[inline]
pub fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

#[inline]
pub fn len(v: [f32; 3]) -> f32 {
    dot(v, v).sqrt()
}

#[inline]
pub fn normalize(v: [f32; 3]) -> [f32; 3] {
    let l = len(v);
    if l > 1e-12 {
        [v[0] / l, v[1] / l, v[2] / l]
    } else {
        [0.0, 0.0, 1.0]
    }
}
