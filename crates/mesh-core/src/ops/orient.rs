//! Amaca göre baskı duruşu: modelin devrilmeden oturabildiği duruşlar ölçülür, amaca en uygunu seçilir.

use super::{rests, transform};
use crate::mesh::{cross, dot, len, normalize, sub, Mesh};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Goal {
    /// hepsinin ortalaması
    Balanced,
    /// tablaya en geniş oturan
    Base,
    /// en az destek isteyen
    Support,
    /// katmanlar en az yerinden ayrılacak duruş
    Strength,
    /// eğimli yüzeylerde katman izi en az
    Surface,
    /// en alçak: en az katman
    Height,
}

pub const GOALS: [Goal; 6] = [Goal::Balanced, Goal::Support, Goal::Strength, Goal::Surface, Goal::Base, Goal::Height];

/// Bir duruşun ölçüleri
#[derive(Serialize, Debug, Clone, Copy)]
#[serde(rename_all = "camelCase")]
pub struct Pose {
    /// tablaya dönecek yön
    pub dir: [f32; 3],
    /// tablaya değen alan (mm²)
    pub base: f32,
    pub height: f32,
    /// destek isteyen alan (mm²)
    pub support: f32,
    /// en zayıf katmanın dayanımı; en iyi duruş 1
    pub strength: f32,
    /// katman izi görünecek alan (mm², eğime göre ağırlıklı)
    pub rough: f32,
    /// destek hacminin yaklaşığı (mm³)
    #[serde(skip)]
    under: f32,
}

const SLICES: usize = 64;

/// yön, alan, yüz numarası
type Face = ([f32; 3], f32, usize);

/// Büyük modelde duruşlar bu kadar yüzle ölçülür
const SAMPLE: usize = 400_000;

/// Yüzler; `step` > 1 ise her `step` yüzden biri, alanı toplamı tutacak kadar büyütülmüş
fn list(m: &Mesh, step: usize) -> Vec<Face> {
    let one = |f: usize| {
        let t = m.tri(f);
        let w = cross(sub(t[1], t[0]), sub(t[2], t[0]));
        let l = len(w);
        (l > 0.0).then(|| (w.map(|x| x / l), l * 0.5, f))
    };
    if step == 1 {
        return (0..m.faces.len()).into_par_iter().filter_map(one).collect();
    }
    // sıra düzenli örülmüş ağda hep aynı yana bakan yüzlere denk gelmesin
    let pick = |i: usize| i * step + (i.wrapping_mul(0x9e37_79b9) >> 7) % step;
    let mut l: Vec<Face> = (0..m.faces.len() / step).into_par_iter().filter_map(|i| one(pick(i))).collect();
    let area = |f: usize| one(f).map_or(0.0, |x| x.1 as f64);
    let all: f64 = (0..m.faces.len()).into_par_iter().map(area).sum();
    let k = (all / l.iter().map(|x| x.1 as f64).sum::<f64>().max(1e-12)) as f32;
    l.iter_mut().for_each(|x| x.1 *= k);
    l
}

fn slack(m: &Mesh) -> f32 {
    0.02 + len(m.aabb().size()) * 2e-4
}

/// `ends`: dışbükey kabuğun köşelerini içeren noktalar
fn measure(m: &Mesh, faces: &[Face], ends: &[[f32; 3]], d: [f32; 3], tol: f32) -> Pose {
    let (lo, hi) = ends.iter().map(|v| -dot(*v, d)).fold((f32::MAX, f32::MIN), |s, x| (s.0.min(x), s.1.max(x)));
    let height = (hi - lo).max(1e-6);
    let bin = |z: f32| (((z - lo) / height * SLICES as f32) as usize).min(SLICES - 1);
    let mut flux = [0f64; SLICES];
    let (mut base, mut support, mut under, mut rough) = (0f32, 0f32, 0f32, 0f32);
    for &(n, area, f) in faces {
        // c > 0: yüz aşağı bakar
        let c = dot(n, d);
        let z = m.tri(f).map(|v| -dot(v, d));
        let (a, b) = (z[0].min(z[1]).min(z[2]), z[0].max(z[1]).max(z[2]));
        if c > 0.996 && b < lo + tol {
            base += area;
        } else {
            if c > 0.766 {
                support += area * c;
                under += area * c * ((a + b) * 0.5 - lo);
            }
            if c.abs() < 0.985 {
                rough += area * c.abs();
            }
        }
        // kesit alanı: bir yükseklikten yukarıdaki yüzlerin net izdüşümü
        let (i, j) = (bin(a), bin(b));
        let part = (-c * area) as f64 / (j - i + 1) as f64;
        flux[i..=j].iter_mut().for_each(|x| *x += part);
    }
    // üstten alta toplanınca her yükseklikte kesit alanı çıkar
    let mut at = [0f64; SLICES];
    let mut sum = 0.0;
    for k in (0..SLICES).rev() {
        at[k] = (sum + flux[k] * 0.5).max(0.0);
        sum += flux[k];
    }
    let total: f64 = at.iter().sum::<f64>().max(1e-9);
    let step = height as f64 / SLICES as f64;
    let (mut below, mut worst) = (0.0, 0f64);
    for (k, &a) in at.iter().enumerate() {
        below += a;
        // sivri uçlara yük binmez
        let end = below.min(total - below) / total;
        if end < 0.02 {
            continue;
        }
        let lever = (k.min(SLICES - 1 - k) as f64 + 0.5) * step;
        worst = worst.max(lever / a.max(1e-3).powf(1.5));
    }
    Pose { dir: d, base, height, support, strength: worst as f32, rough, under }
}

/// Modelin oturabileceği duruşlar ve ölçüleri
pub fn poses(m: &Mesh) -> Vec<Pose> {
    let faces = list(m, (m.faces.len() / SAMPLE).max(1));
    if faces.is_empty() {
        return Vec::new();
    }
    let meter = crate::cancel::Meter::new();
    meter.at(0.05);
    let mut dirs: Vec<[f32; 3]> = rests::rests(m).into_iter().map(|r| normalize(r.dir)).collect();
    if dirs.is_empty() {
        dirs = vec![[0., 0., -1.], [0., 0., 1.], [1., 0., 0.], [-1., 0., 0.], [0., 1., 0.], [0., -1., 0.]];
    }
    let (tol, ends) = (slack(m), rests::outer(m));
    let ticks = meter.ticks(0.4, 1.0, dirs.len());
    let one = |d| {
        let p = measure(m, &faces, &ends, d, tol);
        ticks.tick();
        p
    };
    let mut all: Vec<Pose> = dirs.into_par_iter().map(one).collect();
    let least = all.iter().map(|p| p.strength).fold(f32::MAX, f32::min).max(1e-12);
    for p in &mut all {
        p.strength = if p.strength > 0.0 { (least / p.strength).sqrt().min(1.0) } else { 1.0 };
    }
    all
}

/// Amaca en uygun duruş (`all` boş olmamalı)
pub fn best(all: &[Pose], goal: Goal) -> Pose {
    // birkaç noktaya basan duruş, geniş oturanı varken yalnız amacı açıkça gerektiriyorsa seçilir
    let need = (all.iter().map(|p| p.base).fold(0.0, f32::max) * 0.05).min(50.0);
    let firm: Vec<Pose> = all.iter().filter(|p| p.base >= need).copied().collect();
    let all = if matches!(goal, Goal::Strength | Goal::Surface | Goal::Height) { all } else { &firm[..] };
    let span = |f: fn(&Pose) -> f32| {
        let (lo, hi) = all.iter().map(f).fold((f32::MAX, f32::MIN), |s, x| (s.0.min(x), s.1.max(x)));
        move |p: &Pose| if hi - lo > 1e-6 * hi.abs() { (f(p) - lo) / (hi - lo) } else { 0.0 }
    };
    let (base, height, under, weak, rough) = (span(|p| -p.base), span(|p| p.height), span(|p| p.under + p.support), span(|p| -p.strength), span(|p| p.rough));
    // eşit çıkarsa genel olarak iyi olan
    let mix = |p: &Pose| 0.35 * under(p) + 0.2 * weak(p) + 0.2 * base(p) + 0.15 * rough(p) + 0.1 * height(p);
    let score = |p: &Pose| match goal {
        Goal::Balanced => mix(p),
        Goal::Base => base(p) + 0.02 * mix(p),
        Goal::Support => under(p) + 0.05 * mix(p),
        Goal::Strength => weak(p) + 0.05 * mix(p),
        // desteğin değdiği yer de iz bırakır
        Goal::Surface => rough(p) + 0.4 * under(p) + 0.02 * mix(p),
        Goal::Height => height(p) + 0.02 * mix(p),
    };
    *all.iter().min_by(|a, b| score(a).total_cmp(&score(b))).unwrap()
}

/// Her amacın duruşu
pub fn plan(m: &Mesh) -> Vec<(Goal, Pose)> {
    let all = poses(m);
    if all.is_empty() {
        return Vec::new();
    }
    let mut out: Vec<(Goal, Pose)> = GOALS.iter().map(|&g| (g, best(&all, g))).collect();
    if m.faces.len() / SAMPLE > 1 {
        // seçilen duruşların gösterilen ölçüleri bütün yüzlerle
        let (faces, ends) = (list(m, 1), rests::outer(m));
        out.par_iter_mut().for_each(|x| x.1 = Pose { strength: x.1.strength, ..measure(m, &faces, &ends, x.1.dir, slack(m)) });
    }
    out
}

pub fn orient(m: &mut Mesh, goal: Goal) {
    let all = poses(m);
    if !all.is_empty() {
        transform::lay_flat_dir(m, best(&all, goal).dir);
    }
}

/// `plan`ın bulduğu duruşa çevirir; `orient` ile aynı sonuç, baştan hesaplamadan
pub fn turn(m: &mut Mesh, plan: &[(Goal, Pose)], goal: Goal) {
    if let Some((_, p)) = plan.iter().find(|x| x.0 == goal) {
        transform::lay_flat_dir(m, p.dir);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::shapes::{make, Shape};

    fn up(m: &Mesh, g: Goal) -> [f32; 3] {
        let mut x = m.clone();
        orient(&mut x, g);
        assert!(x.aabb().min[2].abs() < 1e-3);
        x.aabb().size()
    }

    #[test]
    fn goals_pick_sensible_poses() {
        // ince uzun çubuk: sağlam ve alçak duruş yatık
        let mut rod = make(Shape::Box, [6.0, 5.0, 80.0], 4).unwrap();
        transform::rotate_deg(&mut rod, [10.0, 25.0, 0.0]);
        for g in [Goal::Strength, Goal::Height, Goal::Base, Goal::Balanced] {
            assert!(up(&rod, g)[2] < 7.0, "{g:?}");
        }
        assert!((up(&rod, Goal::Height)[2] - 5.0).abs() < 0.01);
        // T biçimi: sapı yukarıda durunca destek istemez
        let mut t = make(Shape::Box, [40.0, 20.0, 5.0], 4).unwrap();
        t.translate([0.0, 0.0, 30.0]);
        let stem = make(Shape::Box, [10.0, 20.0, 31.0], 4).unwrap();
        let t = crate::ops::boolean::boolean(&t, &stem, crate::ops::boolean::Kind::Union).unwrap();
        let all = poses(&t);
        assert!(best(&all, Goal::Support).support < 1.0);
        // sapın üstünde (ters) dururken iki yandan taşar
        let bad = all.iter().find(|p| dot(p.dir, [0.0, 0.0, -1.0]) > 0.99).unwrap();
        assert!((bad.support - 600.0).abs() < 5.0, "{}", bad.support);
        // silindir: dik durunca yan yüzde katman izi yok
        let c = make(Shape::Cylinder, [20.0, 20.0, 40.0], 64).unwrap();
        assert!((up(&c, Goal::Surface)[2] - 40.0).abs() < 0.1);
        assert_eq!(plan(&c).len(), GOALS.len());
    }

    /// Örnekle ölçülen duruş, bütün yüzlerle ölçülene yakın
    #[test]
    fn sampled_faces_measure_the_same() {
        let mut m = make(Shape::Sphere, [60.0, 60.0, 80.0], 300).unwrap();
        transform::rotate_deg(&mut m, [13.0, 27.0, 8.0]);
        let ends = rests::outer(&m);
        for d in [[0.0, 0.0, -1.0], [1.0, 0.0, 0.0], [0.0, 0.6, 0.8]] {
            let (a, b) = (measure(&m, &list(&m, 1), &ends, d, 0.05), measure(&m, &list(&m, 7), &ends, d, 0.05));
            assert_eq!(a.height, b.height);
            for (x, y) in [(a.support, b.support), (a.rough, b.rough), (a.under, b.under)] {
                assert!((x - y).abs() < 0.03 * x, "{x} {y}");
            }
        }
    }

    /// Çok yuvarlak ve ince bölünmüş şekiller de saniyeler içinde bitmeli
    #[test]
    #[ignore]
    fn orient_round() {
        for (shape, sides) in [(Shape::Sphere, 200), (Shape::Sphere, 600), (Shape::Cylinder, 600)] {
            let mut m = make(shape, [60.0, 60.0, 80.0], sides).unwrap();
            transform::rotate_deg(&mut m, [13.0, 27.0, 8.0]);
            let t = std::time::Instant::now();
            let r = rests::rests(&m).len();
            let hull = t.elapsed().as_secs_f32();
            plan(&m);
            println!("{shape:?} {}: {r} duruş, kabuk {hull:.2}, hepsi {:.2} sn", m.faces.len(), t.elapsed().as_secs_f32() - hull);
        }
    }

    /// `ORIENT_FILES=a;b cargo test --release -p mesh-core orient_files -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn orient_files() {
        for f in std::env::var("ORIENT_FILES").unwrap().split(';') {
            let m = crate::io::load(std::path::Path::new(f)).unwrap();
            let t = std::time::Instant::now();
            let n = rests::outer(&m).len();
            println!("  kabuk adayı {n}, {:.2} sn", t.elapsed().as_secs_f32());
            rests::rests(&m);
            println!("  kabuk {:.2} sn", t.elapsed().as_secs_f32());
            let t = std::time::Instant::now();
            let p = plan(&m);
            println!("{f}: {} yüz, {:.2} sn", m.faces.len(), t.elapsed().as_secs_f32());
            for (g, p) in p {
                println!("  {g:?}: taban {:.0} mm², boy {:.1}, destek {:.0} mm², sağlamlık {:.2}, iz {:.0}", p.base, p.height, p.support, p.strength, p.rough);
            }
        }
    }
}
