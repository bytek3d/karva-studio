//! Öne, arkaya, yana bakan yüzlerin seçimi.

use crate::mesh::{cross, dot, len, normalize, sub, Mesh};
use crate::topo::{neighbors, Surface, NONE};
use rayon::prelude::*;

/// `dirs` yönlerinden birine `angle` dereceden az sapmayla bakan yüzler. `visible`: o yönden bakınca önü kapalı
/// olanlar (oyuk içi, arkadaki duvar) alınmaz. Pürüzlü yüzeyde tek tük kalan yüzler çevresine uydurulur.
pub fn sides(m: &Mesh, dirs: &[[f32; 3]], angle: f32, visible: bool) -> Vec<u32> {
    // 1° pay: 45°de ön ile sağ birlikte seçilince köşede seçilmemiş yüz kalmasın
    let limit = (angle.clamp(1.0, 89.0) + 1.0).to_radians().cos();
    let nb = neighbors(&m.faces);
    // (alanla ağırlıklı yön, iğne gibi mi). Tarama ve örme modellerdeki iğne üçgenlerin yönü güvenilmez
    let small = len(m.aabb().size()) * 0.05;
    let raw: Vec<([f32; 3], bool)> = (0..m.faces.len())
        .into_par_iter()
        .map(|f| {
            let t = m.tri(f);
            let c = cross(sub(t[1], t[0]), sub(t[2], t[0]));
            let e = (0..3).map(|k| len(sub(t[(k + 1) % 3], t[k]))).fold(0.0, f32::max);
            (c, e < small && len(c) < e * e * 0.3)
        })
        .collect();
    let mut n: Vec<[f32; 3]> = raw.par_iter().map(|r| normalize(r.0)).collect();
    for _ in 0..4 {
        n = (0..n.len())
            .into_par_iter()
            .map(|f| {
                if !raw[f].1 {
                    return n[f];
                }
                // yandaki dik yüzey katılmaz: ağız kenarı gibi ince şeritlerin yönü bozulmasın
                let own = normalize(raw[f].0);
                let s = nb[f].iter().filter(|&&g| g != NONE && dot(own, normalize(raw[g as usize].0)) > 0.5).fold(raw[f].0, |s, &g| {
                    let w = len(raw[g as usize].0);
                    [0, 1, 2].map(|k| s[k] + n[g as usize][k] * w)
                });
                if len(s) > 0.0 { normalize(s) } else { n[f] }
            })
            .collect();
    }
    let smooth = 35f32.to_radians().cos();
    let near = |f: usize| nb[f].map(|g| if g != NONE && dot(n[f], n[g as usize]) > smooth { g as usize } else { f });
    // komşu yoksa yüzün kendisi
    let near: Vec<[usize; 3]> = (0..m.faces.len()).into_par_iter().map(near).collect();
    // yön keskin kenarı aşmadan çevreyle ortalanır: yoksa sınır üçgen üçgen tırtıklı olur
    let mut avg = n.clone();
    for _ in 0..12 {
        crate::cancel::check();
        avg = (0..n.len())
            .into_par_iter()
            .map(|f| normalize(near[f].iter().fold(avg[f], |s, &g| [0, 1, 2].map(|k| s[k] + avg[g][k]))))
            .collect();
    }
    // dar yuvarlatmalarda ortalama komşu yüzeye kaymasın: yüz kendi yönünden en çok 20° ayrılır
    let keep = 20f32.to_radians().cos();
    avg.par_iter_mut().zip(&n).for_each(|(a, n)| {
        if dot(*a, *n) < keep {
            *a = *n;
        }
    });
    // ışın çıktığı yüzeye çarpmasın
    let lift = len(m.aabb().size()) * 1e-3;
    let surface = visible.then(|| Surface::new(m));
    let mut on: Vec<bool> = (0..m.faces.len())
        .into_par_iter()
        .map(|f| {
            let t = m.tri(f);
            // köşegene denk gelmeyen nokta (bkz. topo::thickness)
            let p = [0, 1, 2].map(|k| t[0][k] * 0.36 + t[1][k] * 0.33 + t[2][k] * 0.31);
            dirs.iter().any(|&d| dot(avg[f], d) > limit && surface.as_ref().map_or(true, |s| s.exit([0, 1, 2].map(|k| p[k] + d[k] * lift), d).is_infinite()))
        })
        .collect();
    for _ in 0..6 {
        crate::cancel::check();
        on = (0..on.len())
            .into_par_iter()
            .map(|f| on[f] != (near[f].iter().filter(|&&g| on[g] != on[f]).count() >= 2))
            .collect();
    }
    // önce alandaki delikler dolar, sonra dışarıda kalan benekler silinir
    let small = (len(m.aabb().size()) * 0.03).powi(2);
    for value in [false, true] {
        let mut seen = vec![false; on.len()];
        for f in 0..on.len() {
            if on[f] != value || seen[f] {
                continue;
            }
            seen[f] = true;
            let mut part = vec![f];
            let (mut i, mut area, mut soft, mut hard) = (0, 0.0, 0, 0);
            while i < part.len() {
                let g = part[i];
                i += 1;
                area += len(raw[g].0) / 2.0;
                for k in 0..3 {
                    if nb[g][k] == NONE {
                        hard += 1;
                        continue;
                    }
                    let h = nb[g][k] as usize;
                    if on[h] != value {
                        if near[g][k] == h { soft += 1 } else { hard += 1 }
                    } else if !std::mem::replace(&mut seen[h], true) {
                        part.push(h);
                    }
                }
            }
            // keskin kenarla ayrılan küçük yüzey leke değildir
            if area < small && soft > hard {
                part.iter().for_each(|&g| on[g] = !value);
            }
        }
    }
    (0..on.len() as u32).filter(|&f| on[f as usize]).collect()
}

/// Alanın yuvarlak yüzeyden geçen sınırı (keskin kenardaki sınır sayılmaz)
pub(crate) fn soft_border(m: &Mesh, on: &[bool]) -> Option<Surface> {
    let smooth = 35f32.to_radians().cos();
    let mut lines = Vec::new();
    for (f, nb) in neighbors(&m.faces).iter().enumerate().filter(|x| on[x.0]) {
        for k in 0..3 {
            if nb[k] != NONE && !on[nb[k] as usize] && dot(m.face_normal(f), m.face_normal(nb[k] as usize)) > smooth {
                let t = m.tri(f);
                lines.push([t[k], t[(k + 1) % 3]]);
            }
        }
    }
    (!lines.is_empty()).then(|| Surface::lines(lines.into_iter()))
}

/// Seçilen yüzlerin köşelerinin yumuşak sınıra uzaklığı (mm): önizlemede desen `Pattern.soften` gibi sönsün
pub fn border_distance(m: &Mesh, faces: &[u32]) -> Vec<[f32; 3]> {
    let mut on = vec![false; m.faces.len()];
    faces.iter().for_each(|&f| on[f as usize] = true);
    let Some(b) = soft_border(m, &on) else { return vec![[1e6; 3]; faces.len()] };
    faces.par_iter().map(|&f| m.tri(f as usize).map(|p| len(sub(b.closest(p), p)))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::hollow::hollow;
    use crate::ops::shapes::{make, Shape};

    /// Köşeleri yuvarlak, ağzı açık vazo; `fillet`: ağız kenarı yuvarlatılmış
    fn vase(fillet: bool) -> Mesh {
        // kesit: dış duvar, ağız, iç duvar (merkezden kaçıklık, yükseklik)
        let mut cut = vec![[0.0f32, 0.0f32], [6.0, 20.0], [9.0, 50.0], [9.5, 90.0]];
        if fillet {
            cut.extend((1..=4).map(|i| (i as f32 * 22.5).to_radians()).map(|a| [8.5 + a.cos(), 90.0 + a.sin()]));
            cut.push([7.0, 91.0]);
        }
        cut.extend([[6.5, if fillet { 91.0 } else { 90.0 }], [6.0, 50.0], [3.0, 20.0], [-1.0, 3.0]]);
        let n = 64;
        let ring = |[off, z]: [f32; 2]| {
            (0..n).map(move |i| {
                let a = (i as f32 + 0.5) / n as f32 * std::f32::consts::TAU;
                let (s, c) = a.sin_cos();
                let k = |x: f32| x.signum() * (30.0 * (x.abs() * 1.5).min(1.0) + off * x.abs().max(0.3));
                [k(c), k(s), z]
            })
        };
        let mut soup: Vec<[[f32; 3]; 3]> = Vec::new();
        let rings: Vec<Vec<[f32; 3]>> = cut.iter().map(|&c| ring(c).collect()).collect();
        for w in rings.windows(2) {
            for i in 0..n {
                let j = (i + 1) % n;
                soup.push([w[0][i], w[0][j], w[1][j]]);
                soup.push([w[0][i], w[1][j], w[1][i]]);
            }
        }
        let last = rings.last().unwrap();
        for i in 0..n {
            let j = (i + 1) % n;
            soup.push([[0.0, 0.0, 0.0], rings[0][j], rings[0][i]]);
            soup.push([[0.0, 0.0, 3.0], last[i], last[j]]);
        }
        Mesh::from_triangle_soup(soup.into_iter()).unwrap()
    }

    #[test]
    fn rim_belongs_to_top_not_side() {
        for fillet in [false, true] {
            let m = vase(fillet);
            assert!(crate::stats::compute(&m).watertight);
            for d in [[1.0, 0.0, 0.0], [0.0, -1.0, 0.0]] {
                let s = sides(&m, &[d], 45.0, true);
                let bad = s.iter().filter(|&&f| m.face_normal(f as usize)[2] > 0.75).count();
                assert!(s.len() > 20 && bad == 0, "{fillet} {d:?}: {bad} / {}", s.len());
            }
        }
    }

    #[test]
    fn round_body_is_one_clean_patch() {
        let m = make(Shape::Sphere, [40.0; 3], 96).unwrap();
        let d = [normalize([0.3, -1.0, 0.2])];
        let (a, b) = (sides(&m, &d, 45.0, true), sides(&m, &d, 45.0, false));
        // dışbükey gövdede hiçbir yüzün önü kapalı değildir
        assert_eq!(a, b);
        assert!(a.len() > 100);
    }

    #[test]
    fn picks_one_side_and_skips_hidden() {
        let front = [[0.0, -1.0, 0.0]];
        let cube = make(Shape::Box, [20.0; 3], 4).unwrap();
        let s = sides(&cube, &front, 45.0, true);
        assert_eq!(s.len(), 2);
        assert!(s.iter().all(|&f| cube.face_normal(f as usize)[1] < -0.9));
        assert_eq!(sides(&cube, &[front[0], [0.0, 0.0, 1.0]], 45.0, true).len(), 4);
        // boşluğun arka duvarı da öne bakar ama görünmez
        let mut m = cube.clone();
        hollow(&mut m, 3.0).unwrap();
        let inner = |s: Vec<u32>| s.iter().filter(|&&f| m.tri(f as usize)[0][1] > -9.0).count();
        assert_eq!(inner(sides(&m, &front, 45.0, true)), 0);
        assert!(inner(sides(&m, &front, 45.0, false)) > 0);
    }

    /// Süre ve leke sayısı: `SIDES_FILE=... cargo test -p mesh-core side_report -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn side_report() {
        let m = crate::io::load(std::path::Path::new(&std::env::var("SIDES_FILE").unwrap())).unwrap();
        let t = std::time::Instant::now();
        let dirs = if std::env::var("SIDES_TWO").is_ok() { vec![[0.0, -1.0, 0.0], [1.0, 0.0, 0.0]] } else { vec![[0.0, -1.0, 0.0]] };
        let s = sides(&m, &dirs, 45.0, true);
        let ms = t.elapsed().as_millis();
        let mut on = vec![false; m.faces.len()];
        s.iter().for_each(|&f| on[f as usize] = true);
        let nb = neighbors(&m.faces);
        let mut seen = vec![false; on.len()];
        let mut sizes = Vec::new();
        for f in 0..on.len() {
            let mut stack = vec![f];
            let mut n = 0;
            while let Some(g) = stack.pop() {
                if !std::mem::replace(&mut seen[g], true) {
                    n += 1;
                    stack.extend(nb[g].iter().filter(|&&h| h != NONE && on[h as usize] == on[g]).map(|&h| h as usize));
                }
            }
            if n > 0 {
                sizes.push((n, on[f]));
            }
        }
        sizes.sort_by_key(|x| std::cmp::Reverse(x.0));
        let mut border = 0.0;
        for f in 0..on.len() {
            for k in 0..3 {
                if on[f] && nb[f][k] != NONE && !on[nb[f][k] as usize] {
                    let t = m.tri(f);
                    border += len(sub(t[(k + 1) % 3], t[k]));
                }
            }
        }
        let open = sides(&m, &[[0.0, -1.0, 0.0]], 45.0, false).len();
        println!("sınır {border:.0} mm, görünürlüksüz {open}");
        println!("{} yüz, {ms} ms, seçilen {}, parça {}: {:?}", on.len(), s.len(), sizes.len(), &sizes[..sizes.len().min(25)]);
    }
}
