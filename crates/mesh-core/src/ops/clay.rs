//! Hamur: modelin tutulan yeri geniş ve yumuşak geçişle çekilir, uzatılıp bükülür, şişirilir ya da burulur.
//! Arayüzdeki önizleme (`src/lib/clay.ts`) aynı hesabı yapar; birini değiştirirken öbürünü de değiştir.

use super::refine::{dist2, split_where};
use crate::mesh::{cross, dot, len, sub, Mesh};
use crate::topo::neighbors;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq)]
#[serde(rename_all = "camelCase")]
pub enum Kind {
    /// `center` çevresi `drag` kadar sürüklenir
    Pull,
    /// `center`den `axis` boyunca `radius` uzunluğundaki bölge uzar ve bükülür, ötesi bütün olarak taşınır
    Bend,
    /// aynı bölge eksen çevresinde `amount` radyan burulur
    Twist,
    /// `center`den uzaklaşır (+) ya da yaklaşır (-)
    Inflate,
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy)]
pub struct Grip {
    pub kind: Kind,
    /// yüzeyde tutulan nokta
    pub at: [f32; 3],
    pub center: [f32; 3],
    pub axis: [f32; 3],
    pub radius: f32,
    #[serde(default)]
    pub drag: [f32; 3],
    #[serde(default)]
    pub amount: f32,
    /// yalnız tutulan yüzeye bağlı kısım
    pub linked: bool,
}

fn add(a: [f32; 3], b: [f32; 3], k: f32) -> [f32; 3] {
    [0, 1, 2].map(|i| a[i] + b[i] * k)
}

impl Grip {
    fn round(&self) -> bool {
        matches!(self.kind, Kind::Pull | Kind::Inflate)
    }

    fn along(&self, p: [f32; 3]) -> f32 {
        dot(sub(p, self.center), self.axis) / self.radius
    }

    fn touches(&self, t: [[f32; 3]; 3]) -> bool {
        if self.round() {
            dist2(self.center, t) < self.radius * self.radius
        } else {
            t.iter().any(|&p| self.along(p) > 0.0)
        }
    }

    fn warp(&self, p: [f32; 3]) -> [f32; 3] {
        let (l, u) = (self.radius, self.axis);
        let d = sub(p, self.center);
        if self.round() {
            let x = 1.0 - dot(d, d) / (l * l);
            if x <= 0.0 {
                return p;
            }
            return if self.kind == Kind::Pull { add(p, self.drag, x * x) } else { add(p, d, self.amount * x * x) };
        }
        let t = dot(d, u) / l;
        if t <= 0.0 {
            return p;
        }
        let s = t.min(1.0);
        let q = add(d, u, -t * l);
        if self.kind == Kind::Twist {
            let (sin, cos) = (self.amount * s * s * (3.0 - 2.0 * s)).sin_cos();
            let c = cross(u, q);
            return [0, 1, 2].map(|i| p[i] + q[i] * (cos - 1.0) + c[i] * sin);
        }
        // orta çizgi bir ucu sabit çubuk gibi eğilir; kesitler ona dik kalır, o yüzden incelmez
        let a = dot(self.drag, u).max(-0.6 * l);
        let e = add(self.drag, u, -dot(self.drag, u));
        let tan = add(u.map(|x| x * (l + a * 6.0 * s * (1.0 - s))), e, s * (3.0 - 1.5 * s));
        let k = len(tan);
        let tan = tan.map(|x| x / k);
        let mid = add(add(self.center, u, l * s + a * s * s * (3.0 - 2.0 * s)), e, s * s * (3.0 - s) / 2.0);
        let mid = add(mid, tan, l * (t - s));
        let (w, c) = (cross(u, tan), dot(u, tan));
        let (wq, wd) = (cross(w, q), dot(w, q) / (1.0 + c));
        [0, 1, 2].map(|i| mid[i] + q[i] * c + wq[i] + w[i] * wd)
    }
}

pub fn clay(m: &mut Mesh, g: &Grip) -> Result<(), String> {
    let all = [g.at, g.center, g.axis, g.drag, [g.radius, g.amount, 0.0]];
    if all.iter().flatten().any(|x| !x.is_finite()) || g.radius < 1e-4 || (len(g.axis) - 1.0).abs() > 1e-2 || g.amount.abs() > 100.0 || m.faces.is_empty() {
        return Err("Geçersiz değer".into());
    }
    let src = &*m;
    let mut part: Vec<bool> = (0..m.faces.len()).into_par_iter().map(|f| g.touches(src.tri(f))).collect();
    if g.linked {
        // tutulan yüzden komşudan komşuya: bölgeye giren başka parçalar yerinde kalır
        let seed = (0..m.faces.len()).into_par_iter().map(|f| (dist2(g.at, src.tri(f)), f)).min_by(|a, b| a.0.total_cmp(&b.0)).unwrap().1;
        let nb = neighbors(&m.faces);
        let mut seen = vec![false; m.faces.len()];
        let mut stack = vec![seed];
        seen[seed] = true;
        while let Some(f) = stack.pop() {
            for &o in &nb[f] {
                if o != u32::MAX && part[o as usize] && !seen[o as usize] {
                    seen[o as usize] = true;
                    stack.push(o as usize);
                }
            }
        }
        part = seen;
    }
    // büyük üçgenler bölünür ki kıvrım düzgün çıksın; bütün olarak taşınan uca dokunulmaz
    let edge = g.radius / 14.0 / (1.0 + len(g.drag) / g.radius).min(3.0);
    let origin = split_where(
        m,
        m.faces.len() + 1_500_000,
        |m, f, from| {
            let t = m.tri(f);
            if !part[from] || !g.touches(t) || (!g.round() && t.iter().all(|&p| g.along(p) > 1.0)) {
                return None;
            }
            let e = [0, 1, 2].map(|k| len(sub(t[(k + 1) % 3], t[k])));
            let k = (0..3).fold(0, |b, k| if e[k] > e[b] { k } else { b });
            (e[k] > edge).then_some(k)
        },
        |_, _| {},
    )
    .map_err(|_| "Sonuç çok büyük olur; etki alanını büyütün")?;
    let mut on = vec![false; m.vertices.len()];
    for (f, &o) in m.faces.iter().zip(&origin) {
        if part[o as usize] {
            f.iter().for_each(|&v| on[v as usize] = true);
        }
    }
    m.vertices.par_iter_mut().zip(on).for_each(|(v, on)| {
        if on {
            *v = g.warp(*v);
        }
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::append;
    use crate::ops::shapes::{make, Shape};
    use crate::stats::compute;

    fn grip(kind: Kind) -> Grip {
        Grip { kind, at: [0.0, 0.0, 60.0], center: [0.0, 0.0, 20.0], axis: [0.0, 0.0, 1.0], radius: 40.0, drag: [0.0; 3], amount: 0.0, linked: true }
    }

    #[test]
    fn stays_closed_and_keeps_volume() {
        let mut bar = make(Shape::Box, [10.0, 10.0, 60.0], 4).unwrap();
        let (b, c) = (bar.aabb(), bar.aabb().center());
        bar.vertices.iter_mut().for_each(|v| *v = [v[0] - c[0], v[1] - c[1], v[2] - b.min[2]]);
        // yandaki ayrı çubuk yerinde kalmalı
        let mut two = bar.clone();
        let mut other = bar.clone();
        other.translate([30.0, 0.0, 0.0]);
        append(&mut two, &other);
        let bend = Grip { drag: [30.0, 0.0, 0.0], ..grip(Kind::Bend) };
        let long = Grip { drag: [0.0, 0.0, 25.0], ..grip(Kind::Bend) };
        let twist = Grip { amount: 2.0, ..grip(Kind::Twist) };
        let fat = Grip { amount: 0.8, center: [0.0, 0.0, 40.0], radius: 18.0, ..grip(Kind::Inflate) };
        let pull = Grip { drag: [0.0, 0.0, 10.0], center: [0.0, 0.0, 60.0], radius: 20.0, ..grip(Kind::Pull) };
        for g in [bend, long, twist, fat, pull] {
            let mut m = two.clone();
            clay(&mut m, &g).unwrap();
            let s = compute(&m);
            assert!(s.watertight && s.flipped_edges == 0 && s.shells == 2, "{g:?}");
            assert!(m.vertices.iter().filter(|v| v[0] > 24.9 && v[2] > 59.9).count() >= 4, "{g:?}");
            match g.kind {
                Kind::Twist => assert!((s.volume - 12000.0).abs() < 120.0, "{}", s.volume),
                Kind::Bend if g.drag[0] > 0.0 => assert!(s.volume > 12000.0 && s.volume < 14500.0, "{}", s.volume),
                Kind::Bend => assert!((s.volume - 14500.0).abs() < 50.0, "{}", s.volume),
                _ => assert!(s.volume > 12100.0, "{}", s.volume),
            }
        }
        let mut m = two.clone();
        clay(&mut m, &Grip { linked: false, ..long }).unwrap();
        assert!((compute(&m).volume - 17000.0).abs() < 100.0);
        assert!(clay(&mut m, &Grip { radius: 0.0, ..long }).is_err());
    }
}
