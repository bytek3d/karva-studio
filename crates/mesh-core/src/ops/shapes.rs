//! Hazır şekiller (mm). Hepsi kapalı, tabanı z = 0'da, ortası x = y = 0'da.

use crate::mesh::Mesh;
use serde::{Deserialize, Serialize};
use std::f32::consts::{PI, TAU};

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Shape {
    Box,
    Cylinder,
    Cone,
    Sphere,
    Torus,
    Wedge,
}

/// `size`: en, boy, yükseklik; silindir/koni: çap, üst çap, yükseklik; küre: çap; halka: dış çap, kalınlık
pub fn make(shape: Shape, size: [f32; 3], sides: usize) -> Result<Mesh, String> {
    let used: &[usize] = match shape {
        Shape::Sphere => &[0],
        Shape::Torus => &[0, 1],
        Shape::Cylinder => &[0, 2],
        _ => &[0, 1, 2],
    };
    // koninin üst çapı 0 olabilir (sivri uç)
    let least = |i: usize| if shape == Shape::Cone && i == 1 { 0.0 } else { 0.01 };
    if used.iter().any(|&i| !(least(i)..=2000.0).contains(&size[i])) {
        return Err("Ölçüler 0,01 ile 2000 mm arasında olmalı".into());
    }
    let n = sides.clamp(3, 512);
    let [a, b, c] = size;
    Ok(match shape {
        Shape::Box => prism(&[[-a, -b], [a, -b], [a, b], [-a, b]].map(|p| p.map(|x| x / 2.0)), 1.0, c),
        Shape::Wedge => {
            // yandan üçgen: x yönünde yükselen rampa
            let (x, y) = (a / 2.0, b / 2.0);
            let v = vec![[-x, -y, 0.], [x, -y, 0.], [x, y, 0.], [-x, y, 0.], [x, -y, c], [x, y, c]];
            Mesh::new(v, vec![[0, 2, 1], [0, 3, 2], [1, 2, 5], [1, 5, 4], [0, 1, 4], [3, 5, 2], [0, 4, 5], [0, 5, 3]])
        }
        Shape::Cylinder => cylinder(a / 2.0, a / 2.0, c, n),
        Shape::Cone => cylinder(a / 2.0, b / 2.0, c, n),
        Shape::Sphere => sphere(a / 2.0, n.max(8)),
        Shape::Torus => {
            if b * 2.0 >= a {
                return Err("Halka kalınlığı dış çapın yarısından küçük olmalı".into());
            }
            torus((a - b) / 2.0, b / 2.0, n, (n / 2).max(8))
        }
    })
}

/// Dışbükey tabanlı dik gövde; `top` üst yüzün oranı (0: tek tepe)
fn prism(base: &[[f32; 2]], top: f32, h: f32) -> Mesh {
    let n = base.len() as u32;
    let mut v: Vec<[f32; 3]> = base.iter().map(|p| [p[0], p[1], 0.0]).collect();
    let mut f: Vec<[u32; 3]> = (1..n - 1).map(|i| [0, i + 1, i]).collect();
    if top <= 0.0 {
        v.push([0.0, 0.0, h]);
        f.extend((0..n).map(|i| [i, (i + 1) % n, n]));
    } else {
        v.extend(base.iter().map(|p| [p[0] * top, p[1] * top, h]));
        f.extend((1..n - 1).map(|i| [n, n + i, n + i + 1]));
        f.extend((0..n).flat_map(|i| {
            let j = (i + 1) % n;
            [[i, j, n + j], [i, n + j, n + i]]
        }));
    }
    Mesh::new(v, f)
}

pub fn cylinder(r: f32, top: f32, h: f32, n: usize) -> Mesh {
    let base: Vec<[f32; 2]> = (0..n).map(|i| TAU * i as f32 / n as f32).map(|a| [r * a.cos(), r * a.sin()]).collect();
    prism(&base, top / r, h)
}

fn sphere(r: f32, n: usize) -> Mesh {
    let rows = n / 2;
    let mut v = vec![[0.0, 0.0, 0.0]];
    for i in 1..rows {
        let a = PI * i as f32 / rows as f32;
        v.extend((0..n).map(|j| TAU * j as f32 / n as f32).map(|b| [r * a.sin() * b.cos(), r * a.sin() * b.sin(), r - r * a.cos()]));
    }
    v.push([0.0, 0.0, 2.0 * r]);
    let (n, last) = (n as u32, v.len() as u32 - 1);
    let at = |i: u32, j: u32| 1 + (i - 1) * n + j % n;
    let mut f = Vec::new();
    for j in 0..n {
        f.push([0, at(1, j + 1), at(1, j)]);
        f.push([last, at(rows as u32 - 1, j), at(rows as u32 - 1, j + 1)]);
        for i in 1..rows as u32 - 1 {
            f.push([at(i, j), at(i, j + 1), at(i + 1, j + 1)]);
            f.push([at(i, j), at(i + 1, j + 1), at(i + 1, j)]);
        }
    }
    Mesh::new(v, f)
}

fn torus(big: f32, r: f32, n: usize, k: usize) -> Mesh {
    let mut v = Vec::with_capacity(n * k);
    for i in 0..n {
        let a = TAU * i as f32 / n as f32;
        for j in 0..k {
            let b = TAU * j as f32 / k as f32;
            let d = big + r * b.cos();
            v.push([d * a.cos(), d * a.sin(), r + r * b.sin()]);
        }
    }
    let at = |i: usize, j: usize| ((i % n) * k + j % k) as u32;
    let f = (0..n).flat_map(|i| (0..k).flat_map(move |j| [[at(i, j), at(i + 1, j), at(i + 1, j + 1)], [at(i, j), at(i + 1, j + 1), at(i, j + 1)]])).collect();
    Mesh::new(v, f)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stats::{compute, signed_volume};

    #[test]
    fn closed_and_right_volume() {
        let p = std::f64::consts::PI;
        for (s, size, want) in [
            (Shape::Box, [10., 20., 5.], 1000.0),
            (Shape::Wedge, [10., 20., 5.], 500.0),
            (Shape::Cylinder, [10., 0., 20.], p * 500.0),
            (Shape::Cone, [10., 0., 12.], p * 100.0),
            (Shape::Cone, [10., 6., 12.], p * 4.0 * (25.0 + 15.0 + 9.0)),
            (Shape::Sphere, [20., 0., 0.], p * 4000.0 / 3.0),
            (Shape::Torus, [30., 6., 0.], 2.0 * p * p * 12.0 * 9.0),
        ] {
            let m = make(s, size, 256).unwrap();
            let c = compute(&m);
            assert!(c.watertight && c.flipped_edges == 0 && c.degenerate_faces == 0, "{s:?} {c:?}");
            let v: f64 = (0..m.faces.len()).map(|f| signed_volume(m.tri(f))).sum();
            assert!((v - want).abs() < want * 2e-3, "{s:?} {v} {want}");
            assert!(m.aabb().min[2].abs() < 1e-5);
        }
        assert!(make(Shape::Box, [0., 1., 1.], 4).is_err() && make(Shape::Torus, [10., 6., 0.], 32).is_err());
    }
}
