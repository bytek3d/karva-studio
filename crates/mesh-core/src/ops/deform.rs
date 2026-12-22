//! Bir eksen boyunca biçim değiştirme: burma, bükme, daraltma. Taban yerinde kalır.

use super::refine::split_where;
use crate::mesh::Mesh;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq)]
#[serde(rename_all = "camelCase")]
pub enum Kind {
    /// `amount`: tepenin tabana göre dönmesi (derece)
    Twist,
    /// `amount`: tepenin eğimi (derece), `dir` yönüne
    Bend,
    /// `amount`: tepenin eni (1 = aynı)
    Taper,
}

/// `dir`: bükme yönü (derece, sonraki eksenden); `axis`: 0 X, 1 Y, 2 Z. Eksenin küçük ucu yerinde kalır.
/// Arayüzdeki önizleme (scene.ts `DEFORM_GLSL`) aynı hesabı yapar.
pub fn deform(m: &mut Mesh, kind: Kind, amount: f32, dir: f32, axis: usize) -> Result<(), String> {
    if axis > 2 {
        return Err("Geçersiz değer".into());
    }
    // eksen Z'ye döndürülür (el yönü değişmez), sonra geri
    let turn = |m: &mut Mesh, a: usize| m.vertices.par_iter_mut().for_each(|v| *v = [v[(a + 1) % 3], v[(a + 2) % 3], v[a]]);
    turn(m, axis);
    let r = upright(m, kind, amount, dir);
    turn(m, [1, 0, 2][axis]);
    r
}

fn upright(m: &mut Mesh, kind: Kind, amount: f32, dir: f32) -> Result<(), String> {
    let ok = match kind {
        Kind::Twist => amount.abs() <= 3600.0,
        Kind::Bend => amount.abs() <= 360.0,
        Kind::Taper => (0.01..=10.0).contains(&amount),
    };
    let b = m.aabb();
    let (z0, h, c) = (b.min[2], b.size()[2], b.center());
    if !ok || !dir.is_finite() || h.is_nan() || h < 1e-3 {
        return Err("Geçersiz değer".into());
    }
    // uzun dik kenarlar bölünür ki eğri düzgün çıksın
    let steps = if kind == Kind::Taper { 24.0 } else { (amount.abs() / 3.0).clamp(12.0, 200.0) };
    // yan yüzler enine de bölünür: yoksa uzun ince üçgenler kırışık görünür
    let max = (h / steps).max(crate::mesh::len(b.size()) / 80.0);
    split_where(
        m,
        6_000_000,
        |m, f, _| {
            let t = m.tri(f);
            if (t[0][2] - t[1][2]).abs().max((t[0][2] - t[2][2]).abs()) < 1e-5 {
                return None;
            }
            let e = [0, 1, 2].map(|k| crate::mesh::len(crate::mesh::sub(t[(k + 1) % 3], t[k])));
            let k = (0..3).fold(0, |b, k| if e[k] > e[b] { k } else { b });
            (e[k] > max).then_some(k)
        },
        |_, _| {},
    )
    .map_err(|_| "Sonuç çok büyük olur")?;
    let (ds, dc) = dir.to_radians().sin_cos();
    let a = amount.to_radians();
    m.vertices.par_iter_mut().for_each(|v| {
        let (x, y, z) = (v[0] - c[0], v[1] - c[1], v[2] - z0);
        let t = z / h;
        let (x, y, z) = match kind {
            Kind::Twist => {
                let (s, k) = (a * t).sin_cos();
                (x * k - y * s, x * s + y * k, z)
            }
            Kind::Taper => {
                let s = 1.0 + (amount - 1.0) * t;
                (x * s, y * s, z)
            }
            Kind::Bend if a.abs() < 1e-4 => (x, y, z),
            Kind::Bend => {
                // orta çizgi yarıçapı h / a olan yaydır, boyu değişmez
                let (along, side) = (x * dc + y * ds, y * dc - x * ds);
                let r = h / a;
                let (s, k) = (a * t).sin_cos();
                let (along, z) = (r - (r - along) * k, (r - along) * s);
                (along * dc - side * ds, along * ds + side * dc, z)
            }
        };
        *v = [x + c[0], y + c[1], z + z0];
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::shapes::{make, Shape};
    use crate::stats::compute;

    #[test]
    fn keeps_solid_and_volume() {
        let bar = make(Shape::Box, [10.0, 10.0, 60.0], 4).unwrap();
        for (kind, amount, volume) in [(Kind::Twist, 90.0, 6000.0), (Kind::Bend, 90.0, 6000.0), (Kind::Taper, 0.5, 6000.0 * 7.0 / 12.0)] {
            let mut m = bar.clone();
            deform(&mut m, kind, amount, 0.0, 2).unwrap();
            let s = compute(&m);
            assert!(s.watertight && s.flipped_edges == 0);
            assert!((s.volume - volume).abs() < volume * 0.02, "{kind:?} {}", s.volume);
        }
        // yatık çubuk da aynı sonucu verir
        for axis in [0, 1] {
            let mut m = bar.clone();
            m.vertices.iter_mut().for_each(|v| *v = if axis == 0 { [v[2], v[0], v[1]] } else { [v[1], v[2], v[0]] });
            deform(&mut m, Kind::Bend, 90.0, 0.0, axis).unwrap();
            let s = compute(&m);
            assert!(s.watertight && (s.volume - 6000.0).abs() < 120.0);
            let b = m.aabb();
            assert!((b.max[(axis + 1) % 3] - 60.0 * 2.0 / std::f32::consts::PI).abs() < 0.5 && b.min[axis].abs() < 0.01 + 5.0, "{b:?}");
        }
        let mut m = bar.clone();
        deform(&mut m, Kind::Bend, 90.0, 0.0, 2).unwrap();
        // tepe +X yönüne yatar
        assert!((m.aabb().max[0] - 60.0 * 2.0 / std::f32::consts::PI).abs() < 0.5);
        assert!(deform(&mut m, Kind::Taper, 0.0, 0.0, 2).is_err());
    }
}
