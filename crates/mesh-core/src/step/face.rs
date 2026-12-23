//! STEP yüzünü üçgenler. Sınır noktaları kenarlardan hazır gelir ve değişmez: komşu yüz aynı noktaları kullandığı için
//! dikişte açık kalmaz. Üçgenleme yüzeyin (u, v) düzleminde yapılır, eğri yerde yalnız içeriye nokta eklenir.

use super::Tri;
use crate::ops::triangulate::{delaunay, point_in_poly, signed_area, triangulate, P2};
use std::collections::HashMap;
use truck_meshalgo::prelude::*;
use truck_stepio::r#in::alias::{ElementarySurface, Surface};

/// Yüzde en çok bu kadar iç nokta
const MAX_INNER: usize = 60_000;

/// (u, v) düzleminin döndürülmüş hali: `turn` × 90°. Yön (yüzeyin solda kalması) korunur
#[derive(Clone, Copy)]
struct Frame<'a> {
    s: &'a Surface,
    turn: u8,
    period: [Option<f64>; 2],
    range: [Option<(f64, f64)>; 2],
}

impl Frame<'_> {
    fn raw(&self, q: P2) -> (f64, f64) {
        let mut p = match self.turn {
            0 => q,
            1 => [-q[1], q[0]],
            2 => [-q[0], -q[1]],
            _ => [q[1], -q[0]],
        };
        // kapalı ama kendisi dönemli olmayan yüzeyde aralığın dışı hesaplanamaz
        for k in 0..2 {
            if let (Some(d), Some((lo, hi))) = (self.period[k], self.range[k]) {
                if p[k] < lo || p[k] > hi {
                    p[k] = lo + (p[k] - lo).rem_euclid(d);
                }
            }
        }
        (p[0], p[1])
    }
    fn at(&self, q: P2) -> Point3 {
        let (u, v) = self.raw(q);
        self.s.subs(u, v)
    }
    /// yatay ve dikey yöndeki hız
    fn speed(&self, q: P2) -> [f64; 2] {
        let (u, v) = self.raw(q);
        let (a, b) = (self.s.uder(u, v).magnitude(), self.s.vder(u, v).magnitude());
        if self.turn % 2 == 0 { [a, b] } else { [b, a] }
    }
    fn wrap(&self, k: usize) -> Option<f64> {
        self.period[if self.turn % 2 == 0 { k } else { 1 - k }]
    }
}

#[derive(Clone, Copy)]
struct Pt {
    q: P2,
    p: Point3,
}

/// `loops`: sınır halkaları (son nokta ilkini yinelemez), yüzeyin normaline göre yüz solda kalır. Üçgenler normale göre CCW.
/// Bu yolla örülemeyen yüzde `None`
pub fn face(s: &Surface, loops: &[Vec<Point3>], tol: f64) -> Option<Vec<Tri>> {
    if loops.is_empty() || loops.iter().any(|l| l.len() < 2) {
        return None;
    }
    if matches!(s, Surface::ElementarySurface(e) if matches!(**e, ElementarySurface::Plane(_))) {
        let n = s.normal(0.0, 0.0);
        let a = if n.x.abs() < 0.6 { Vector3::unit_x() } else { Vector3::unit_y() };
        let u = a.cross(n).normalize();
        let v = n.cross(u);
        let o = loops[0][0];
        let rings: Vec<Vec<Pt>> = loops.iter().map(|l| l.iter().map(|&p| Pt { q: [(p - o).dot(u), (p - o).dot(v)], p }).collect()).collect();
        return Some(weave(rings)?.1);
    }
    let mut period = [s.u_period(), s.v_period()];
    let (ru, rv) = span(s);
    let range = [ru, rv];
    if let (Some((u0, u1)), Some((v0, v1))) = (ru, rv) {
        // başı sonuna değen serbest yüzey
        let shut = |a: &dyn Fn(f64) -> (Point3, Point3)| [0.13, 0.5, 0.81].iter().all(|&t| {
            let (p, q) = a(t);
            (p - q).magnitude() < tol * 0.02
        });
        if period[0].is_none() && shut(&|t| (s.subs(u0, v0 + (v1 - v0) * t), s.subs(u1, v0 + (v1 - v0) * t))) {
            period[0] = Some(u1 - u0);
        }
        if period[1].is_none() && shut(&|t| (s.subs(u0 + (u1 - u0) * t, v0), s.subs(u0 + (u1 - u0) * t, v1))) {
            period[1] = Some(v1 - v0);
        }
    }
    let mut f = Frame { s, turn: 0, period, range };
    // halkalar düzleme açılır; son nokta ilkinin yinelenmişidir
    let mut flat: Vec<Vec<Pt>> = loops.iter().map(|l| unroll(&f, l, tol)).collect::<Option<_>>()?;
    let turns = |l: &[Pt]| [0, 1].map(|k| period[k].map_or(0, |d| ((l[l.len() - 1].q[k] - l[0].q[k]) / d).round() as i32));
    let around: Vec<[i32; 2]> = flat.iter().map(|l| turns(l)).collect();
    let mut round: Vec<usize> = (0..flat.len()).filter(|&i| around[i] != [0, 0]).collect();
    if round.iter().any(|&i| around[i][0].abs() + around[i][1].abs() != 1) || round.len() > 2 {
        return None;
    }
    let outer: Vec<Pt> = if round.is_empty() {
        // çevreyi dolanan halka yok: en geniş sola dönen halka dış sınırdır
        flat.iter_mut().for_each(|l| {
            l.pop();
        });
        let area = |l: &[Pt]| signed_area(&l.iter().map(|p| p.q).collect::<Vec<_>>());
        let i = (0..flat.len()).max_by(|&a, &b| area(&flat[a]).total_cmp(&area(&flat[b])))?;
        if area(&flat[i]) <= 0.0 {
            return None;
        }
        flat.swap_remove(i)
    } else {
        // dolanan ilk halka soldan sağa gitsin, yüz üstünde kalsın
        f.turn = match around[round[0]] {
            [1, _] => 0,
            [_, 1] => 1,
            [-1, _] => 2,
            _ => 3,
        };
        let spin = |q: P2| match f.turn {
            0 => q,
            1 => [q[1], -q[0]],
            2 => [-q[0], -q[1]],
            _ => [-q[1], q[0]],
        };
        flat.iter_mut().flatten().for_each(|p| p.q = spin(p.q));
        let w = f.wrap(0)?;
        round.sort_unstable();
        let second = (round.len() == 2).then(|| flat.remove(round[1]));
        let mut a = flat.remove(round[0]);
        for l in &mut flat {
            l.pop();
        }
        match second {
            Some(mut b) => {
                let go = b[b.len() - 1].q[0] - b[0].q[0];
                if (go + w).abs() > w * 0.01 {
                    return None;
                }
                let mean = |l: &[Pt]| l.iter().map(|p| p.q[1]).sum::<f64>() / l.len() as f64;
                if let Some(h) = f.wrap(1) {
                    let d = mean(&b) - mean(&a);
                    let k = (d / h).floor() * h;
                    b.iter_mut().for_each(|p| p.q[1] -= k);
                }
                bridge(&f, &mut a, &mut b, &flat, w)?;
                a.extend(b);
                a
            }
            None => {
                let v = pole(&f, &a, tol)?;
                let top = f.at([a[0].q[0], v]);
                let cap: Vec<Pt> = a.iter().rev().map(|p| Pt { q: [p.q[0], v], p: top }).collect();
                a.extend(cap);
                a
            }
        }
    };
    // delikler dış sınırın içine kaydırılır
    let edge: Vec<P2> = outer.iter().map(|p| p.q).collect();
    for l in &mut flat {
        if round.is_empty() && l.len() > 1 && (l[0].p - l[l.len() - 1].p).magnitude() == 0.0 && l[0].q == l[l.len() - 1].q {
            l.pop();
        }
        let c = l[0].q;
        let step = |k: usize| f.wrap(k).map_or(vec![0.0], |w| [0.0, 1.0, -1.0, 2.0, -2.0].map(|i| i * w).to_vec());
        let (su, sv) = (step(0), step(1));
        let (x, y) = su.iter().flat_map(|&x| sv.iter().map(move |&y| (x, y))).find(|&(x, y)| point_in_poly([c[0] + x, c[1] + y], &edge))?;
        l.iter_mut().for_each(|p| p.q = [p.q[0] + x, p.q[1] + y]);
    }
    let mut rings = vec![outer];
    rings.append(&mut flat);
    // üçgenler (u, v)'de değil yüzeyde düzgün olsun
    let n = rings.iter().map(Vec::len).sum::<usize>() as f64;
    let scale = rings.iter().flatten().map(|p| f.speed(p.q)).fold([0.0; 2], |a, b| [a[0] + b[0] / n, a[1] + b[1] / n]).map(|x| x.max(1e-9));
    rings.iter_mut().flatten().for_each(|p| p.q = [p.q[0] * scale[0], p.q[1] * scale[1]]);
    let (pts, tris) = weave_ids(rings)?;
    refine(pts, tris, |q| f.at([q[0] / scale[0], q[1] / scale[1]]), tol)
}

type Range = Option<(f64, f64)>;

/// Yüzeyin geçerli aralığı; serbest yüzeyde düğüm dizisinin uçlardan taşan kısmı sayılmaz
fn span(s: &Surface) -> (Range, Range) {
    let cut = |k: &[f64], d: usize| (k.len() > 2 * d + 1).then(|| (k[d], k[k.len() - 1 - d]));
    match s {
        Surface::BSplineSurface(b) => (cut(b.uknot_vec(), b.udegree()), cut(b.vknot_vec(), b.vdegree())),
        Surface::NurbsSurface(b) => {
            let b = b.non_rationalized();
            (cut(b.uknot_vec(), b.udegree()), cut(b.vknot_vec(), b.vdegree()))
        }
        _ => s.try_range_tuple(),
    }
}

/// Halkanın (u, v) yolu; ilk nokta sonda yinelenir
fn unroll(f: &Frame, l: &[Point3], tol: f64) -> Option<Vec<Pt>> {
    let s = f.s;
    let mut hint = None;
    let mut grid = Vec::new();
    let free = matches!(s, Surface::BSplineSurface(_) | Surface::NurbsSurface(_));
    let mut found: Vec<(P2, bool, bool)> = Vec::with_capacity(l.len());
    for &p in l {
        let off = |q: &(f64, f64)| if q.0.is_finite() && q.1.is_finite() { (s.subs(q.0, q.1) - p).magnitude() } else { f64::MAX };
        let mut q = s
            .search_parameter(p, hint, 100)
            .or_else(|| s.search_parameter(p, None, 100))
            .or_else(|| s.search_nearest_parameter(p, hint, 100))
            .or_else(|| s.search_nearest_parameter(p, None, 100))
            .filter(|q| !free || off(q) < tol * 0.2);
        if q.is_none() && free {
            q = nearest(f, p, hint, &mut grid);
        }
        let (u, v) = q.filter(|q| off(q) < tol * 4.0)?;
        // kutupta (küre tepesi, koni ucu) açının anlamı yoktur
        let [a, b] = f.speed([u, v]);
        let (nu, nv) = (a < 1e-6 * b, b < 1e-6 * a);
        if !nu && !nv {
            hint = Some((u, v));
        }
        found.push(([u, v], nu, nv));
    }
    let start = found.iter().position(|x| !x.1 && !x.2)?;
    let n = l.len();
    let near = |x: f64, to: f64, k: usize| f.period[k].map_or(x, |d| x + ((to - x) / d).round() * d);
    let mut out = vec![Pt { q: found[start].0, p: l[start] }];
    for i in 1..=n {
        let j = (start + i) % n;
        let (q, nu, nv) = found[j];
        let last = out[out.len() - 1].q;
        if nu || nv {
            let k = nu as usize; // anlamlı eksen
            let mut a = last;
            a[k] = near(q[k], last[k], k);
            out.push(Pt { q: a, p: l[j] });
            if let Some(next) = (1..n).map(|d| found[(j + d) % n]).find(|x| !x.1 && !x.2) {
                let mut b = a;
                b[1 - k] = near(next.0[1 - k], a[1 - k], 1 - k);
                if b != a {
                    out.push(Pt { q: b, p: l[j] });
                }
            }
            continue;
        }
        out.push(Pt { q: [near(q[0], last[0], 0), near(q[1], last[1], 1)], p: l[j] });
    }
    Some(out)
}

/// Yüzeyin `p`ye en yakın yeri: örneklerin en iyilerinden Newton adımlarıyla. truck'ın araması yanlış çukura düşebiliyor
fn nearest(f: &Frame, p: Point3, hint: Option<(f64, f64)>, grid: &mut Vec<(P2, Point3)>) -> Option<(f64, f64)> {
    const N: usize = 40;
    let ([Some((u0, u1)), Some((v0, v1))], s) = (f.range, f.s) else { return None };
    if grid.is_empty() {
        for i in 0..=N {
            for j in 0..=N {
                let q = [u0 + (u1 - u0) * i as f64 / N as f64, v0 + (v1 - v0) * j as f64 / N as f64];
                grid.push((q, s.subs(q[0], q[1])));
            }
        }
    }
    let mut seeds: Vec<(f64, P2)> = grid.iter().map(|g| ((g.1 - p).magnitude(), g.0)).collect();
    seeds.sort_by(|a, b| a.0.total_cmp(&b.0));
    let fold = |x: f64, k: usize, lo: f64, hi: f64| match f.period[k] {
        Some(d) if x < lo || x > hi => lo + (x - lo).rem_euclid(d),
        _ => x.clamp(lo, hi),
    };
    let walk = |mut q: P2| {
        for _ in 0..30 {
            let r = p - s.subs(q[0], q[1]);
            let (a, b) = (s.uder(q[0], q[1]), s.vder(q[0], q[1]));
            let (aa, ab, bb) = (a.dot(a), a.dot(b), b.dot(b));
            let det = aa * bb - ab * ab;
            if det.abs() < 1e-18 * (aa * bb).max(1e-300) {
                break;
            }
            let (x, y) = (a.dot(r), b.dot(r));
            let next = [fold(q[0] + (x * bb - y * ab) / det, 0, u0, u1), fold(q[1] + (y * aa - x * ab) / det, 1, v0, v1)];
            if (next[0] - q[0]).abs() < 1e-12 * (u1 - u0) && (next[1] - q[1]).abs() < 1e-12 * (v1 - v0) {
                break;
            }
            q = next;
        }
        ((s.subs(q[0], q[1]) - p).magnitude(), (q[0], q[1]))
    };
    hint.map(|h| [h.0, h.1]).into_iter().chain(seeds.iter().take(6).map(|x| x.1)).map(walk).min_by(|a, b| a.0.total_cmp(&b.0)).map(|x| x.1)
}

/// Yüzeyi dolanan iki halkayı en kısa yerden birbirine bağlar: `a` ve `b` o noktadan başlayacak biçimde döner
fn bridge(f: &Frame, a: &mut Vec<Pt>, b: &mut Vec<Pt>, holes: &[Vec<Pt>], w: f64) -> Option<()> {
    let [su, sv] = f.speed(a[0].q);
    let (n, m) = (a.len() - 1, b.len() - 1);
    let mut best: Vec<(f64, usize, usize, f64)> = (0..n)
        .filter_map(|i| {
            (0..m)
                .map(|j| {
                    let d = a[i].q[0] - b[j].q[0];
                    let k = (d / w).round() * w;
                    (((d - k) * su).hypot((a[i].q[1] - b[j].q[1]) * sv), i, j, k)
                })
                .min_by(|x, y| x.0.total_cmp(&y.0))
        })
        .collect();
    best.sort_by(|x, y| x.0.total_cmp(&y.0));
    let side = |a: P2, b: P2, c: P2| (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
    let clear = |p: P2, q: P2| {
        holes.iter().all(|h| {
            (0..h.len()).all(|i| {
                [-2.0, -1.0, 0.0, 1.0, 2.0].iter().all(|k| {
                    let at = |p: P2| [p[0] + k * w, p[1]];
                    let (c, d) = (at(h[i].q), at(h[(i + 1) % h.len()].q));
                    side(p, q, c) * side(p, q, d) > 0.0 || side(c, d, p) * side(c, d, q) > 0.0
                })
            })
        })
    };
    let &(_, i, j, k) = best.iter().find(|x| clear(a[x.1].q, [b[x.2].q[0] + x.3, b[x.2].q[1]]))?;
    let turn = |l: &[Pt], from: usize, by: f64| -> Vec<Pt> {
        let n = l.len() - 1;
        (0..=n).map(|t| { let x = l[(from + t) % n]; Pt { q: [x.q[0] + if from + t >= n { by } else { 0.0 }, x.q[1]], p: x.p } }).collect()
    };
    *a = turn(a, i, w);
    *b = turn(b, j, -w);
    // b, a'nın bittiği yerden başlar
    b.iter_mut().for_each(|p| p.q[0] += k + w);
    Some(())
}

/// Halkanın üstünde yüzeyin kapandığı nokta (küre tepesi, koni ucu)
fn pole(f: &Frame, a: &[Pt], tol: f64) -> Option<f64> {
    let top = a.iter().map(|p| p.q[1]).fold(f64::MIN, f64::max);
    let shut = |v: f64| {
        let p = f.at([a[0].q[0], v]);
        a.iter().all(|x| (f.at([x.q[0], v]) - p).magnitude() < tol * 0.02)
    };
    let (k, sign) = match f.turn {
        0 => (1, 1.0),
        1 => (0, -1.0),
        2 => (1, -1.0),
        _ => (0, 1.0),
    };
    let mut tries = Vec::new();
    if let Some((lo, hi)) = f.range[k] {
        tries.extend([lo * sign, hi * sign]);
    }
    // koni: çevre yüksekliğe göre doğrusal küçülür
    let v = a[0].q[1];
    let (x, y) = (f.speed([a[0].q[0], v])[0], f.speed([a[0].q[0], v + 1e-3 / f.speed(a[0].q)[1].max(1e-9)])[0]);
    if (x - y).abs() > 1e-12 {
        tries.push(v + x / (x - y) * 1e-3 / f.speed(a[0].q)[1].max(1e-9));
    }
    tries.into_iter().filter(|&v| v.is_finite() && v > top && shut(v)).min_by(f64::total_cmp)
}

type Net = (Vec<Pt>, Vec<[usize; 3]>);

/// Dış sınır ve delikleri üçgenler; yalnız verilen noktalar kullanılır
fn weave_ids(mut rings: Vec<Vec<Pt>>) -> Option<Net> {
    let area = |l: &Vec<Pt>| signed_area(&l.iter().map(|p| p.q).collect::<Vec<_>>());
    rings.sort_by(|a, b| area(b).abs().total_cmp(&area(a).abs()));
    // alanı olmayan halka (tek çizgi) yüzü bölmez
    let flat = |l: &Vec<Pt>| l.iter().map(|p| p.q).collect::<Vec<P2>>();
    let outer = flat(&rings[0]);
    let holes: Vec<Vec<P2>> = rings[1..].iter().map(flat).collect();
    if outer.len() < 3 || holes.iter().any(|h| h.len() < 3) {
        return None;
    }
    let want = signed_area(&outer).abs() - holes.iter().map(|h| signed_area(h).abs()).sum::<f64>();
    let mut tris = triangulate(&outer, &holes)?;
    let pts = rings.concat();
    let q: Vec<P2> = pts.iter().map(|p| p.q).collect();
    delaunay(&q, &mut tris);
    let turn = |t: &[usize; 3]| ((q[t[1]][0] - q[t[0]][0]) * (q[t[2]][1] - q[t[0]][1]) - (q[t[1]][1] - q[t[0]][1]) * (q[t[2]][0] - q[t[0]][0])) / 2.0;
    let sum: f64 = tris.iter().map(turn).sum();
    let bad: f64 = tris.iter().map(turn).filter(|x| *x < 0.0).sum();
    (want > 0.0 && (sum - want).abs() < want * 1e-4 && -bad < want * 1e-3).then_some((pts, tris))
}

fn weave(rings: Vec<Vec<Pt>>) -> Option<(Vec<Pt>, Vec<Tri>)> {
    let (pts, tris) = weave_ids(rings)?;
    let out = tris.iter().map(|t| t.map(|i| pts[i].p)).collect();
    Some((pts, out))
}

/// Yüzeyden `tol`dan çok ayrılan iç kenarlar ortasından bölünür; sınır kenarlarına dokunulmaz
fn refine(mut pts: Vec<Pt>, mut tris: Vec<[usize; 3]>, at: impl Fn(P2) -> Point3, tol: f64) -> Option<Vec<Tri>> {
    let start = pts.len();
    for _ in 0..40 {
        let mut edges: HashMap<(usize, usize), [usize; 2]> = HashMap::with_capacity(tris.len() * 2);
        for (i, t) in tris.iter().enumerate() {
            for k in 0..3 {
                let (a, b) = (t[k], t[(k + 1) % 3]);
                edges.entry((a.min(b), a.max(b))).and_modify(|e| e[1] = i).or_insert([i, usize::MAX]);
            }
        }
        let mut far: Vec<(f64, (usize, usize), [usize; 2], Pt)> = edges
            .into_iter()
            .filter(|(_, e)| e[1] != usize::MAX)
            .filter_map(|((a, b), e)| {
                let q = [(pts[a].q[0] + pts[b].q[0]) / 2.0, (pts[a].q[1] + pts[b].q[1]) / 2.0];
                let p = at(q);
                let d = (p - (pts[a].p + (pts[b].p - pts[a].p) * 0.5)).magnitude();
                (d.is_finite() && d > tol).then_some((d, (a, b), e, Pt { q, p }))
            })
            .collect();
        if far.is_empty() || pts.len() - start > MAX_INNER {
            break;
        }
        far.sort_by(|x, y| y.0.total_cmp(&x.0).then(x.1.cmp(&y.1)));
        let mut used = vec![false; tris.len()];
        for (_, (a, b), e, p) in far {
            if e.iter().any(|&i| used[i]) {
                continue;
            }
            let c = pts.len();
            pts.push(p);
            for i in e {
                used[i] = true;
                let t = tris[i];
                let k = (0..3).find(|&k| (t[k] == a || t[k] == b) && (t[(k + 1) % 3] == a || t[(k + 1) % 3] == b))?;
                let (x, y, z) = (t[k], t[(k + 1) % 3], t[(k + 2) % 3]);
                tris[i] = [x, c, z];
                tris.push([c, y, z]);
            }
        }
        let q: Vec<P2> = pts.iter().map(|p| p.q).collect();
        delaunay(&q, &mut tris);
    }
    Some(tris.iter().map(|t| t.map(|i| pts[i].p)).collect())
}
