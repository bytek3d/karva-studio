//! Yazı ve şekli yüzeye oturtma: parçanın düz x-y yerleşimi yüzey boyunca yürünerek eğriye taşınır, yüksekliği yüzey
//! normali yönünde kalır. Boylar yüzey üstünde korunur (silindire kâğıt sarmak gibi).

use super::refine::{dist2, split_where};
use crate::mesh::Mesh;
use crate::topo::{neighbors, NONE};
use rayon::prelude::*;

type V = [f64; 3];
fn add(a: V, b: V, t: f64) -> V {
    [0, 1, 2].map(|k| a[k] + b[k] * t)
}
fn sub(a: V, b: V) -> V {
    add(a, b, -1.0)
}
fn dot(a: V, b: V) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: V, b: V) -> V {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
fn unit(a: V) -> Option<V> {
    let l = dot(a, a).sqrt();
    (l > 1e-12).then(|| a.map(|x| x / l))
}

/// Yüzeyin parçanın altında kalan bölümü
struct Patch {
    tris: Vec<[V; 3]>,
    nb: Vec<[u32; 3]>,
}

/// Yüzeyde düz yürüyen nokta
#[derive(Clone, Copy)]
struct Walker {
    f: u32,
    p: V,
    /// yürüme yönü ve yüzeyin dışı
    d: V,
    up: V,
    /// geldiği yüz: hemen geri dönülmez
    from: u32,
    /// açık kenardan çıktı: dümdüz sürer
    out: bool,
}

impl Patch {
    fn new(m: &Mesh, c: [f32; 3], r: f32) -> Self {
        let near = |f: &[u32; 3]| {
            let t = f.map(|v| m.vertices[v as usize]);
            (0..3).map(|k| (t[0][k].min(t[1][k]).min(t[2][k]) - c[k]).max(c[k] - t[0][k].max(t[1][k]).max(t[2][k])).max(0.0).powi(2)).sum::<f32>() <= r * r
        };
        let faces: Vec<[u32; 3]> = m.faces.par_iter().copied().filter(near).collect();
        Self { tris: faces.iter().map(|f| f.map(|v| m.vertices[v as usize].map(|x| x as f64))).collect(), nb: neighbors(&faces) }
    }

    fn normal(&self, f: u32) -> Option<V> {
        let t = self.tris[f as usize];
        unit(cross(sub(t[1], t[0]), sub(t[2], t[0])))
    }

    /// `p`ye en yakın, `n` yönüne bakan yüz
    fn start(&self, p: [f32; 3], n: V) -> Option<u32> {
        let d = |f: usize| dist2(p, self.tris[f].map(|v| v.map(|x| x as f32)));
        let best = |least: f64| {
            (0..self.tris.len()).filter(|&f| self.normal(f as u32).is_some_and(|m| dot(m, n) > least)).map(|f| (d(f), f as u32)).min_by(|a, b| a.0.total_cmp(&b.0))
        };
        best(0.5).or_else(|| best(-2.0)).map(|x| x.1)
    }

    fn walk(&self, mut w: Walker, mut left: f64) -> Walker {
        for _ in 0..200_000 {
            if w.out || left <= 0.0 {
                break;
            }
            let t = self.tris[w.f as usize];
            // yürüme yönünde ilk kesilen kenar
            let mut exit: Option<(f64, usize, V, V)> = None;
            for k in 0..3 {
                let g = self.nb[w.f as usize][k];
                if g != NONE && g == w.from {
                    continue;
                }
                let (a, b, c) = (t[k], t[(k + 1) % 3], t[(k + 2) % 3]);
                let Some(e) = unit(sub(b, a)) else { continue };
                let ac = sub(c, a);
                let Some(o) = unit(add([0.0; 3], add(ac, e, -dot(ac, e)), -1.0)) else { continue };
                let v = dot(w.d, o);
                if v <= 1e-9 {
                    continue;
                }
                let s = (-dot(sub(w.p, a), o) / v).max(0.0);
                if exit.as_ref().is_none_or(|x| s < x.0) {
                    exit = Some((s, k, e, o));
                }
            }
            let Some((s, k, e, o)) = exit.filter(|x| x.0 < left) else { break };
            w.p = add(w.p, w.d, s);
            left -= s;
            let g = self.nb[w.f as usize][k];
            if g == NONE {
                w.out = true;
                break;
            }
            // yön komşu yüzün düzlemine açılır
            let n = self.tris[g as usize];
            let (a, far) = (t[k], (0..3).max_by(|&i, &j| {
                let h = |i: usize| {
                    let x = sub(n[i], t[k]);
                    let x = add(x, e, -dot(x, e));
                    dot(x, x)
                };
                h(i).total_cmp(&h(j))
            }).unwrap());
            let x = sub(n[far], a);
            if let Some(i) = unit(add(x, e, -dot(x, e))) {
                let side = if dot(w.up, cross(e, o)) < 0.0 { -1.0 } else { 1.0 };
                w.d = unit(add(e.map(|x| x * dot(w.d, e)), i, dot(w.d, o))).unwrap_or(w.d);
                w.up = cross(e, i).map(|x| x * side);
            }
            w.from = w.f;
            w.f = g;
        }
        w.p = add(w.p, w.d, left.max(0.0));
        w
    }
}

/// Düz yerleşim → yüzey: ızgara noktalarının yüzeydeki yeri ve dış yönü
struct Sheet {
    nx: usize,
    ny: usize,
    lo: [f64; 2],
    step: [f64; 2],
    q: Vec<V>,
    n: Vec<V>,
}

/// Izgara noktalarını komşularının ortasına yaklaştırır; `edge` false ise kenardakiler durur
fn relax(a: &mut Vec<V>, nx: usize, ny: usize, times: usize, edge: bool) {
    for _ in 0..times {
        let s = &*a;
        *a = (0..nx * ny)
            .into_par_iter()
            .map(|k| {
                let (i, j) = (k % nx, k / nx);
                if !edge && (i == 0 || j == 0 || i + 1 == nx || j + 1 == ny) {
                    return s[k];
                }
                let at = |i: usize, j: usize| s[j.min(ny - 1) * nx + i.min(nx - 1)];
                let sum = [at(i.saturating_sub(1), j), at(i + 1, j), at(i, j.saturating_sub(1)), at(i, j + 1)].iter().fold([0.0; 3], |t, x| add(t, *x, 0.125));
                add(sum, s[k], 0.5)
            })
            .collect();
    }
}

impl Sheet {
    fn new(patch: &Patch, start: Walker, lo: [f64; 2], hi: [f64; 2]) -> Self {
        let cell = ((hi[0] - lo[0]).max(hi[1] - lo[1]) / 128.0).max(1e-4);
        let count = |k: usize| (((hi[k] - lo[k]) / cell).ceil() as usize).max(4) + 1;
        let (nx, ny) = (count(0), count(1));
        let step = [(hi[0] - lo[0]) / (nx - 1) as f64, (hi[1] - lo[1]) / (ny - 1) as f64];
        let cols: Vec<Vec<(V, V)>> = (0..nx)
            .into_par_iter()
            .map(|i| {
                crate::cancel::check();
                let go = |w: Walker, t: f64| {
                    let flip = |mut w: Walker, s: f64| {
                        w.d = w.d.map(|x| x * s);
                        w
                    };
                    let s = if t < 0.0 { -1.0 } else { 1.0 };
                    flip(patch.walk(flip(w, s), t.abs()), s)
                };
                let mut w = go(start, lo[0] + step[0] * i as f64);
                w.d = unit(cross(w.up, w.d)).unwrap_or(w.d);
                w.from = NONE;
                let mut col = vec![([0.0; 3], [0.0; 3]); ny];
                // ortadan iki yana, adım adım
                let y = |j: usize| lo[1] + step[1] * j as f64;
                let mid = (0..ny).position(|j| y(j) >= 0.0).unwrap_or(ny);
                let (mut a, mut at) = (w, 0.0);
                for j in mid..ny {
                    a = go(a, y(j) - at);
                    at = y(j);
                    col[j] = (a.p, a.up);
                }
                (a, at) = (w, 0.0);
                for j in (0..mid).rev() {
                    a = go(a, y(j) - at);
                    at = y(j);
                    col[j] = (a.p, a.up);
                }
                col
            })
            .collect();
        let pick = |f: fn(&(V, V)) -> V| (0..nx * ny).map(|k| f(&cols[k % nx][k / nx])).collect();
        Self { nx, ny, lo, step, q: pick(|x| x.0), n: pick(|x| x.1) }
    }

    /// `z` yükseklikleri arasında sayfa kendine katlanıyor mu
    fn folds(&self, z: [f64; 2]) -> bool {
        let least = 0.05 * self.step[0] * self.step[1];
        (0..(self.nx - 1) * (self.ny - 1)).into_par_iter().any(|c| {
            let k = c / (self.nx - 1) * self.nx + c % (self.nx - 1);
            z.iter().any(|&z| {
                let at = |k: usize| add(self.q[k], self.n[k], z);
                let [a, b, c, d] = [k, k + 1, k + self.nx + 1, k + self.nx].map(at);
                let bad = |p: V, q: V, r: V, n: V| dot(cross(sub(q, p), sub(r, p)), n) < least;
                bad(a, b, d, self.n[k]) || bad(c, d, b, self.n[k + self.nx + 1])
            })
        })
    }

    fn at(&self, p: [f32; 3]) -> V {
        let g = |k: usize, n: usize| {
            let u = ((p[k] as f64 - self.lo[k]) / self.step[k]).clamp(0.0, (n - 1) as f64);
            let i = (u as usize).min(n - 2);
            (i, u - i as f64)
        };
        let ((i, a), (j, b)) = (g(0, self.nx), g(1, self.ny));
        let k = j * self.nx + i;
        let mix = |s: &[V]| {
            let w = [(k, (1.0 - a) * (1.0 - b)), (k + 1, a * (1.0 - b)), (k + self.nx, (1.0 - a) * b), (k + self.nx + 1, a * b)];
            w.iter().fold([0.0; 3], |t, &(k, w)| add(t, s[k], w))
        };
        add(mix(&self.q), unit(mix(&self.n)).unwrap_or([0.0, 0.0, 1.0]), p[2] as f64)
    }
}

/// `part`: düz duran parça; (0, 0, 0) noktası `base` yüzeyindeki `point`e gelir. `rot` sütunları: parçanın x, y ve dış yönü
pub fn wrap(part: &mut Mesh, base: &Mesh, point: [f32; 3], rot: [[f32; 3]; 3]) -> Result<(), String> {
    let b = part.aabb();
    let [x, _, n] = [0, 1, 2].map(|c| [0, 1, 2].map(|r| rot[r][c] as f64));
    let reach = b.min[0].abs().max(b.max[0].abs()).hypot(b.min[1].abs().max(b.max[1].abs()));
    let patch = Patch::new(base, point, reach * 1.05 + 0.01);
    let f = patch.start(point, n).ok_or("Parçanın altında yüzey yok")?;
    let up = patch.normal(f).ok_or("Parçanın altında yüzey yok")?;
    let d = unit(add(x, up, -dot(x, up))).ok_or("Geçersiz yer")?;
    let start = Walker { f, p: point.map(|x| x as f64), d, up, from: NONE, out: false };
    let lim = |v: [f32; 3]| [v[0] as f64, v[1] as f64];
    let first = Sheet::new(&patch, start, lim(b.min), lim(b.max));
    let z = [b.min[2] as f64, b.max[2] as f64];
    // keskin köşe ve girintide yönler gerektiği kadar yumuşatılır; parça kendine girmemeli
    let sheet = [(2, 4), (4, 24), (10, 100), (40, 400), (160, 1500)]
        .into_iter()
        .map(|(q, n)| {
            crate::cancel::check();
            let mut s = Sheet { q: first.q.clone(), n: first.n.clone(), ..first };
            relax(&mut s.q, s.nx, s.ny, q, false);
            relax(&mut s.n, s.nx, s.ny, n, true);
            s.n.iter_mut().for_each(|n| *n = unit(*n).unwrap_or(up));
            s
        })
        .find(|s| !s.folds(z))
        .ok_or("Yüzey burada bu parça için çok girintili ya da keskin. Parçayı küçültün, başka yere koyun ya da yüzeye oturtmayı kapatın.")?;
    let size = (b.max[0] - b.min[0]).max(b.max[1] - b.min[1]) as f64;
    let (tol, least) = ((size / 2500.0).clamp(0.002, 0.05), (size / 250.0) as f32);
    split_where(
        part,
        1_500_000,
        |m, f, _| {
            let t = m.tri(f);
            let w = t.map(|p| sheet.at(p));
            let err = |k: usize| {
                let (a, b) = (t[k], t[(k + 1) % 3]);
                if dist(a, b) < least {
                    return 0.0;
                }
                [0.25f32, 0.5, 0.75].iter().map(|&s| {
                    let e = sub(sheet.at([0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * s)), add(w[k], sub(w[(k + 1) % 3], w[k]), s as f64));
                    dot(e, e).sqrt()
                }).fold(0.0, f64::max)
            };
            // en uzun kenardan: ince uzun üçgen oluşmaz
            (0..3).any(|k| err(k) > tol).then(|| {
                let l = [0, 1, 2].map(|k| dist(t[k], t[(k + 1) % 3]));
                (0..3).fold(0, |b, k| if l[k] > l[b] { k } else { b })
            })
        },
        |_, _| {},
    )
    .map_err(|_| "Parça bu yüzey için çok ayrıntılı")?;
    part.vertices.par_iter_mut().for_each(|v| *v = sheet.at(*v).map(|x| x as f32));
    Ok(())
}

fn dist(a: [f32; 3], b: [f32; 3]) -> f32 {
    crate::mesh::len(crate::mesh::sub(a, b))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::shapes::{make, Shape};
    use crate::ops::{boolean, shapes};
    use crate::stats::compute;

    fn plate(size: [f32; 3], sink: f32) -> Mesh {
        let mut m = make(Shape::Box, size, 4).unwrap();
        m.translate([0.0, 0.0, -sink]);
        m
    }
    /// yan yüzde: x çevre boyunca, y yukarı, dışarı -Y
    const FRONT: [[f32; 3]; 3] = [[1., 0., 0.], [0., 0., -1.], [0., 1., 0.]];
    const TOP: [[f32; 3]; 3] = [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]];

    #[test]
    fn follows_a_cylinder() {
        let base = shapes::cylinder(20.0, 20.0, 40.0, 256);
        let mut m = plate([50.0, 10.0, 2.0], 1.0);
        wrap(&mut m, &base, [0.0, -20.0, 20.0], FRONT).unwrap();
        // iç ve dış yüz: yarıçap 19 ve 21; boy çevre boyunca korunur
        let r: Vec<f32> = m.vertices.iter().map(|v| v[0].hypot(v[1])).collect();
        assert!(r.iter().all(|r| (18.97..21.03).contains(r)), "{:?}", r.iter().fold((99f32, 0f32), |a, r| (a.0.min(*r), a.1.max(*r))));
        let s = compute(&m);
        assert!(s.watertight && s.flipped_edges == 0);
        assert!((s.volume - 1000.0).abs() < 5.0, "{}", s.volume);
        let both = compute(&boolean::boolean(&base, &m, boolean::Kind::Union).unwrap());
        assert!(both.watertight && both.shells == 1);
        // eklenen: 20..21 yarıçap arası
        let add = 10.0 * 50.0 / 20.0 * (441.0 - 400.0) / 2.0;
        assert!((both.volume - compute(&base).volume - add).abs() < add * 0.02, "{}", both.volume - compute(&base).volume);
    }

    #[test]
    fn flat_stays_flat_and_corner_bends() {
        let cube = make(Shape::Box, [40.0; 3], 4).unwrap();
        let mut m = plate([10.0, 6.0, 2.0], 1.0);
        wrap(&mut m, &cube, [3.0, 2.0, 40.0], TOP).unwrap();
        assert_eq!(m.faces.len(), 12);
        let b = m.aabb();
        assert!((b.max[2] - 41.0).abs() < 1e-4 && (b.max[0] - 8.0).abs() < 1e-4 && (b.min[1] + 1.0).abs() < 1e-4);
        // kenardan aşağı döner
        let mut m = plate([20.0, 6.0, 2.0], 1.0);
        wrap(&mut m, &cube, [17.0, 0.0, 40.0], TOP).unwrap();
        let b = m.aabb();
        assert!(b.max[0] < 21.5 && b.min[2] < 34.0, "{b:?}");
        let s = compute(&boolean::boolean(&cube, &m, boolean::Kind::Union).unwrap());
        assert!(s.watertight && s.shells == 1 && s.volume > 64000.0 + 80.0, "{s:?}");
    }

    #[test]
    fn sphere_and_noise() {
        let mut ball = make(Shape::Sphere, [40.0, 0.0, 0.0], 128).unwrap();
        // küçük pürüz
        for (i, v) in ball.vertices.iter_mut().enumerate() {
            let k = 1.0 + 0.002 * ((i * 7919 % 101) as f32 / 50.0 - 1.0);
            *v = [v[0] * k, v[1] * k, (v[2] - 20.0) * k];
        }
        let mut m = plate([30.0, 12.0, 2.0], 1.0);
        wrap(&mut m, &ball, [0.0, -20.0, 0.0], FRONT).unwrap();
        assert!(m.vertices.iter().all(|v| (18.7..21.3).contains(&crate::mesh::len(*v))));
        for kind in [boolean::Kind::Union, boolean::Kind::Subtract] {
            assert!(compute(&boolean::boolean(&ball, &m, kind).unwrap()).watertight);
        }
    }
}
