//! Bilgisayarın hızını programın kendi işleriyle ölçer (Ayarlar → Bilgisayar). ~1 sn sürer.

use crate::ops::{boolean, decimate, shapes};
use crate::{stats, Mesh};
use std::time::Instant;

fn work(m: &Mesh) -> Result<usize, String> {
    // çok çekirdekli (gövde birleştirme) + tek çekirdekli (sadeleştirme) iş birlikte
    let mut r = boolean::boolean(m, &moved(m), boolean::Kind::Union)?;
    let n = r.faces.len();
    decimate::decimate(&mut r, n / 2);
    std::hint::black_box(stats::compute(&r));
    Ok(m.faces.len() * 2)
}

fn moved(m: &Mesh) -> Mesh {
    let mut b = m.clone();
    for v in &mut b.vertices {
        *v = [v[0] + 7.3, v[1] + 3.1, v[2] + 1.7];
    }
    b
}

/// Bir milyon üçgenlik modelde ağır bir işlemin tahmini süresi (saniye)
pub fn seconds_per_million() -> Result<f32, String> {
    // ilk tur ısınma: iş parçacıkları uyanır, işlemci hızlanır
    work(&shapes::make(shapes::Shape::Torus, [80., 25., 0.], 64)?)?;
    let m = shapes::make(shapes::Shape::Torus, [80., 25., 0.], 360)?;
    let mut best = f32::MAX;
    for _ in 0..2 {
        let t = Instant::now();
        let n = work(&m)?;
        best = best.min(t.elapsed().as_secs_f32() * 1e6 / n as f32);
    }
    Ok(best)
}

#[cfg(test)]
mod tests {
    #[test]
    fn measures() {
        let t = std::time::Instant::now();
        let s = super::seconds_per_million().unwrap();
        println!("{s} sn/milyon, ölçüm {:?}", t.elapsed());
        assert!(s.is_finite() && s > 0.0);
    }
}
