//! Dosyadan okunan ham ağ: köşeler dosya biriminde, yüzler yelpaze ile üçgenlenmiş dosya indeksleri.
//! `finish` birimi mm'ye çevirir, köşeleri 1 mikronda kaynaklar ve bozuk yüzleri atar.

use crate::mesh::{mean_color, Mesh, Rgba, Welder, DEFAULT_COLOR};

/// Nokta bulutunda en çok nokta; fazlası eşit aralıkla seyreltilir
const MAX_POINTS: usize = 12_000_000;

#[derive(Default)]
pub(super) struct RawMesh {
    pub pos: Vec<[f64; 3]>,
    /// köşe renkleri: boşsa renksiz, doluysa `pos` ile aynı uzunlukta
    pub col: Vec<Rgba>,
    pub tris: Vec<[usize; 3]>,
    /// nokta yönleri: `pos` ile aynı uzunluktaysa nokta bulutunda kullanılır
    pub nrm: Vec<[f32; 3]>,
    /// üçgen köşe renkleri: boş ya da `tris` ile aynı uzunlukta (doluysa `col` kullanılmaz)
    pub tri_col: Vec<[Rgba; 3]>,
    /// dosyanın bildirdiği birim (1 birim = kaç mm); None ise boyuttan tahmin edilir
    pub unit: Option<f64>,
}

impl RawMesh {
    pub fn vertex(&mut self, p: [f64; 3]) {
        self.pos.push(p);
    }

    pub fn vertex_colored(&mut self, p: [f64; 3], c: Rgba) {
        if self.col.len() < self.pos.len() {
            self.col.resize(self.pos.len(), crate::mesh::DEFAULT_COLOR);
        }
        self.pos.push(p);
        self.col.push(c);
    }

    pub fn polygon(&mut self, idx: &[usize]) {
        for k in 1..idx.len().saturating_sub(1) {
            self.tris.push([idx[0], idx[k], idx[k + 1]]);
        }
    }

    /// Yüzü olmayan dosya: noktalar olduğu gibi (tekrarlar atılır)
    fn cloud(self, fmt: &str) -> Result<Mesh, String> {
        let all = self.pos.len();
        let ok: Vec<usize> = (0..all).filter(|&i| self.pos[i].iter().all(|c| c.is_finite())).collect();
        if ok.len() < 10 {
            return Err(format!("{fmt} dosyasında yüzey ya da yeterli nokta bulunamadı."));
        }
        let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
        for &i in &ok {
            for c in 0..3 {
                lo[c] = lo[c].min(self.pos[i][c]);
                hi[c] = hi[c].max(self.pos[i][c]);
            }
        }
        let ext = (0..3).map(|c| hi[c] - lo[c]).fold(0.0, f64::max);
        let scale = self.unit.unwrap_or(if ext > 0.0 && ext < 0.5 { 1000.0 } else { 1.0 });
        // harita koordinatları f32'de hassasiyet kaybeder: merkeze alınır
        let far = (0..3).any(|c| lo[c].abs().max(hi[c].abs()) > 1000.0 * ext);
        let o = if far { [0, 1, 2].map(|c| (lo[c] + hi[c]) / 2.0) } else { [0.0; 3] };
        let mut w = Welder::with_capacity(ok.len().min(MAX_POINTS));
        let (mut col, mut nrm) = (Vec::new(), Vec::new());
        for &i in ok.iter().step_by(ok.len().div_ceil(MAX_POINTS)) {
            let n = w.vertices.len();
            w.add([0, 1, 2].map(|c| ((self.pos[i][c] - o[c]) * scale) as f32));
            if w.vertices.len() > n {
                col.extend(self.col.get(i));
                nrm.extend(self.nrm.get(i).map(|n| if n.iter().all(|x| x.is_finite()) { *n } else { [0.0; 3] }));
            }
        }
        let mut m = w.finish(Vec::new());
        m.colors = (col.len() == m.vertices.len()).then_some(col);
        m.normals = (self.nrm.len() == all && nrm.len() == m.vertices.len()).then_some(nrm);
        Ok(m)
    }

    pub fn finish(mut self, fmt: &str) -> Result<Mesh, String> {
        if self.tris.is_empty() && !self.pos.is_empty() {
            return self.cloud(fmt);
        }
        let n = self.pos.len();
        if !self.col.is_empty() {
            self.col.resize(n, crate::mesh::DEFAULT_COLOR);
        }
        let used = |t: &[usize; 3]| t.iter().all(|&i| i < n && self.pos[i].iter().all(|c| c.is_finite()));
        // birim bildirilmemişse: model 0.5 birimden küçükse metre kabul edilir
        let scale = self.unit.unwrap_or_else(|| {
            let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
            for t in self.tris.iter().filter(|t| used(t)) {
                for &i in t {
                    for c in 0..3 {
                        lo[c] = lo[c].min(self.pos[i][c]);
                        hi[c] = hi[c].max(self.pos[i][c]);
                    }
                }
            }
            let ext = (0..3).map(|c| hi[c] - lo[c]).fold(0.0, f64::max);
            if ext > 0.0 && ext < 0.5 { 1000.0 } else { 1.0 }
        });
        let mut w = Welder::with_capacity(n);
        let mut ids = vec![u32::MAX; n];
        let mut faces = Vec::with_capacity(self.tris.len());
        let colored = !self.tri_col.is_empty() || !self.col.is_empty();
        // kaynaklanmış köşenin ilk gelen rengi; farklı renk gelirse `conflict`
        let mut vcol: Vec<Option<Rgba>> = Vec::new();
        let mut fcol: Vec<[Rgba; 3]> = Vec::new();
        let mut conflict = false;
        for (ti, t) in self.tris.iter().enumerate().filter(|(_, t)| used(t)) {
            let mut f = [0u32; 3];
            for k in 0..3 {
                let i = t[k];
                if ids[i] == u32::MAX {
                    let p = self.pos[i];
                    let q = [(p[0] * scale) as f32, (p[1] * scale) as f32, (p[2] * scale) as f32];
                    ids[i] = w.add(q);
                }
                f[k] = ids[i];
            }
            if f[0] != f[1] && f[1] != f[2] && f[0] != f[2] {
                faces.push(f);
                if colored {
                    let c = self.tri_col.get(ti).copied().unwrap_or_else(|| t.map(|i| self.col.get(i).copied().unwrap_or(DEFAULT_COLOR)));
                    vcol.resize(w.vertices.len(), None);
                    for k in 0..3 {
                        conflict |= *vcol[f[k] as usize].get_or_insert(c[k]) != c[k];
                    }
                    fcol.push(c);
                }
            }
        }
        if faces.is_empty() {
            return Err(format!("{fmt} dosyasında geçerli yüzey (üçgen) bulunamadı."));
        }
        let mut m = w.finish(faces);
        if colored {
            // renk sınırı köşede bulaşmasın: düz renkli üçgenlerden oluşan model yüz rengiyle tutulur
            let flat = fcol.iter().filter(|c| c[0] == c[1] && c[1] == c[2]).count();
            if conflict && flat * 2 >= fcol.len() {
                m.face_colors = Some(fcol.into_iter().map(|c| if c[0] == c[1] && c[1] == c[2] { c[0] } else { mean_color(c) }).collect());
            } else {
                vcol.resize(m.vertices.len(), None);
                m.colors = Some(vcol.into_iter().map(|c| c.unwrap_or(DEFAULT_COLOR)).collect());
            }
        }
        Ok(m)
    }
}

pub(super) fn text(data: &[u8]) -> std::borrow::Cow<'_, str> {
    String::from_utf8_lossy(data)
}

/// 0-1 ya da 0-255 aralığındaki renk bileşenini bayta çevirir
pub(super) fn to_u8(v: f64, unit_range: bool) -> u8 {
    let x = if unit_range { v * 255.0 } else { v };
    x.round().clamp(0.0, 255.0) as u8
}
