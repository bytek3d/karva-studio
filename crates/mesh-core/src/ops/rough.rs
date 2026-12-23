//! Pürüzlü delikler: ağzı keskin olmayan, duvarı tam yuvarlak durmayan açıklıklar (tarama, elle oyulmuş, bozuk delinmiş).
//! Boşluktaki bir noktadan çevreye bakılır: eksen, çevresi kapalı en dar kesitin yönüdür; uzun delikte kesitlerin ortasından geçer.

use super::triangulate::basis_from;
use crate::mesh::{dot, len, normalize, sub, Mesh};
use crate::topo::Surface;
use rayon::prelude::*;

type P3 = [f32; 3];
/// kesitte bakılan yön sayısı
const RAYS: usize = 32;
/// kesitin kapalı sayılması için duvara değmesi gereken yön
const SHUT: usize = 30;
/// bir deliğe en çok bu kadar noktadan bakılır
const TRIES: usize = 12;

#[derive(Clone, Debug)]
pub struct Bore {
    /// alt ve üst uç; `axis` alttan üste
    ends: [P3; 2],
    /// uç açıksa ağzın yarıçapı
    open: [Option<f32>; 2],
    axis: P3,
    /// çevresi bütünüyle kapalı bölüm (eksende, alt uçtan)
    shut: [f32; 2],
    /// eksenden duvara en yakın ve en uzak yer
    pub clear: f32,
    far: f32,
    /// boğazın yuvarlaklığı: en yakın duvar / ortalama
    even: f32,
    /// boğazın ortalama yarıçapı
    base: f32,
    neck: P3,
    pub face: u32,
}

fn along(p: P3, a: P3, t: f32) -> P3 {
    [0, 1, 2].map(|k| p[k] + a[k] * t)
}

impl Bore {
    /// Aynı deliğe bakanlardan yuvarlak ve dar olan daha doğrudur
    fn rank(&self) -> f32 {
        self.even.min(0.85) / self.base.sqrt()
    }
    fn long(&self) -> f32 {
        len(sub(self.ends[1], self.ends[0]))
    }
    /// Açık ağızlar: orta, dışarı bakan yön, yarıçap
    pub fn mouths(&self) -> impl Iterator<Item = (P3, P3, f32)> + '_ {
        (0..2).filter_map(|i| self.open[i].map(|r| (self.ends[i], self.axis.map(|x| if i == 1 { x } else { -x }), r)))
    }
    /// Kör deliğin derinliği
    pub fn depth(&self) -> Option<f32> {
        self.open.contains(&None).then(|| self.long())
    }
}

struct Ring {
    /// duvara uzaklıklar; değmeyen yön sonsuz
    d: [f32; RAYS],
    /// alanın ortası (kapalıysa)
    mid: P3,
    mean: f32,
}

fn ring(s: &Surface, q: P3, axis: P3, max: f32) -> Ring {
    let (u, v, _) = basis_from(axis.map(f64::from));
    let dir = |i: usize| (i as f64 * std::f64::consts::TAU / RAYS as f64).sin_cos();
    let none = Ring { d: [f32::INFINITY; RAYS], mid: q, mean: f32::INFINITY };
    let mut front = 0;
    let mut hits = 0;
    let mut d = none.d;
    // önce seyrek yönlere bakılır: açık yer çabuk elenir
    for (n, i) in (0..RAYS).step_by(4).chain((0..RAYS).filter(|i| i % 4 != 0)).enumerate() {
        let (b, a) = dir(i);
        if let Some((h, _, f)) = s.look(q, [0, 1, 2].map(|k| (a * u[k] + b * v[k]) as f32), max) {
            d[i] = h;
            hits += 1;
            front += f as usize;
        }
        if n == RAYS / 4 - 1 && hits < 2 {
            return none;
        }
    }
    // gövdenin içinden bakılıyorsa delik değildir
    if front * 4 < hits * 3 {
        return none;
    }
    let mut l = d;
    l.sort_by(f32::total_cmp);
    let mean = l[RAYS / 2];
    if !mean.is_finite() {
        return Ring { d, ..none };
    }
    let (mut c, mut w) = ([0.0f64; 2], 0.0);
    let wall = |i: usize| f64::from(d[i % RAYS].min(2.5 * mean));
    for i in 0..RAYS {
        let ((b, a), (y, x)) = (dir(i), dir(i + 1));
        let (p, q) = (wall(i), wall(i + 1));
        let k = p * q * (a * y - b * x);
        c = [c[0] + (a * p + x * q) * k / 3.0, c[1] + (b * p + y * q) * k / 3.0];
        w += k;
    }
    let mid = if w > 0.0 { [0, 1, 2].map(|k| q[k] + ((c[0] * u[k] + c[1] * v[k]) / w) as f32) } else { q };
    Ring { d, mid, mean }
}

impl Ring {
    fn hits(&self, r: f32) -> usize {
        self.d.iter().filter(|&&x| x <= r).count()
    }
    fn shut(&self) -> bool {
        self.mean.is_finite() && self.hits(2.5 * self.mean) >= SHUT
    }
}

/// `q` çevresindeki en dar kapalı kesit: ortası ve yönü
fn throat(s: &Surface, q: P3, max: f32, slide: bool) -> Option<(P3, P3)> {
    let size = |r: &Ring| if r.shut() { r.d.iter().map(|x| x.min(2.5 * r.mean)).sum::<f32>() } else { f32::INFINITY };
    let mut best = (f32::INFINITY, q, [0.0; 3]);
    let test = |q: P3, a: P3, best: &mut (f32, P3, P3)| {
        let r = ring(s, q, a, max);
        let k = size(&r);
        if k < best.0 {
            *best = (k, r.mid, a);
        }
    };
    for i in 0..26 {
        let z = (i as f32 + 0.5) / 26.0;
        let (y, x) = (i as f32 * 2.399_963).sin_cos();
        let r = (1.0 - z * z).sqrt();
        test(q, [r * x, r * y, z], &mut best);
    }
    if best.0.is_infinite() {
        return None;
    }
    // yönü, ortayı ve eksendeki yeri azalan adımlarla düzelt
    let mut turn = 0.3f32;
    while turn > 0.01 {
        let (was, q, a) = best;
        let (u, v, _) = basis_from(a.map(f64::from));
        let (u, v) = (u.map(|x| x as f32), v.map(|x| x as f32));
        for (x, y) in [(1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)] {
            test(q, normalize([0, 1, 2].map(|k| a[k] + turn * (x * u[k] + y * v[k]))), &mut best);
        }
        for t in [-1.0f32, 1.0].into_iter().filter(|_| slide) {
            test(along(q, a, t * turn * was / RAYS as f32), a, &mut best);
        }
        if best.0 > 0.998 * was {
            turn *= 0.5;
        }
    }
    Some((best.1, best.2))
}

/// Boşluktaki `q` noktasının içinde durduğu delik
fn bore(s: &Surface, q: P3, wide: f32) -> Option<Bore> {
    let a = look(s, q, wide, true)?;
    if a.even > 0.7 {
        return Some(a);
    }
    // dibinde kalıntı olan delikte en dar yer yanıltır: bulunduğu yükseklikteki kesit denenir
    let b = look(s, q, wide, false).filter(|b| b.even > a.even).unwrap_or(a);
    (b.even > 0.5).then_some(b)
}

fn look(s: &Surface, q: P3, wide: f32, slide: bool) -> Option<Bore> {
    let (q, axis) = throat(s, q, 2.0 * wide, slide)?;
    measure(s, q, axis, wide)
}

/// Boğazı `q`de, yönü `axis` olan deliğin uçları ve duvarı
fn measure(s: &Surface, mut q: P3, mut axis: P3, wide: f32) -> Option<Bore> {
    let mut found = None;
    // ikinci turda eksen kesitlerin ortasından geçirilir
    for turn in 0..2 {
        let r = ring(s, q, axis, 2.0 * wide);
        if !r.shut() || r.mean < 0.4 {
            return None;
        }
        let base = r.mean;
        let even = r.d.iter().copied().fold(f32::MAX, f32::min) / (r.d.iter().map(|x| x.min(2.5 * base)).sum::<f32>() / RAYS as f32);
        let reach = 2.5 * base;
        let step = base / 6.0;
        let mut mids = vec![(0.0f32, r.mid)];
        let mut span = [0.0f32; 2];
        let mut end = [0.0f32; 2];
        let mut full = [0.0f32; 2];
        let mut open = [None; 2];
        for (side, sign) in [(0, -1.0f32), (1, 1.0)] {
            let (mut closed, mut whole) = (true, true);
            let mut lip = base;
            for i in 1..600 {
                let t = i as f32 * step;
                let p = along(q, axis, sign * t);
                // dip
                if s.look(along(q, axis, sign * (t - step)), axis.map(|x| x * sign), step).is_some() {
                    break;
                }
                let r = ring(s, p, axis, reach);
                let near = r.hits(reach);
                closed &= near >= SHUT && r.mean < 1.6 * base && r.mean > 0.4 * base;
                whole &= near == RAYS && r.d.iter().all(|&x| x < 1.8 * base);
                if whole {
                    full[side] = t;
                }
                if closed {
                    span[side] = t;
                    mids.push((sign * t, r.mid));
                } else if near < RAYS / 4 {
                    // hemen üstünde başka yüzey varsa açık ağız değildir
                    let free = s.look(p, axis.map(|x| x * sign), 1.5 * base).is_none();
                    open[side] = free.then_some(lip);
                    break;
                }
                let l: Vec<f32> = r.d.iter().copied().filter(|x| x.is_finite()).collect();
                lip = (l.iter().sum::<f32>() / l.len().max(1) as f32).max(base);
                end[side] = t;
            }
        }
        let deep = span[0] + span[1];
        if open == [None; 2] || deep < 0.25 * base {
            return None;
        }
        if turn == 0 {
            let k = 1.0 / mids.len() as f32;
            let mid = mids.iter().fold([0.0; 3], |a, x| along(a, x.1, k));
            // kısa delikte kesitler yön göstermeye yetmez
            let t0 = mids.iter().map(|x| x.0).sum::<f32>() * k;
            if deep > 2.0 * base {
                let slope = mids.iter().fold([0.0; 3], |a, x| along(a, sub(x.1, mid), x.0 - t0));
                let n = normalize(slope);
                if dot(n, axis) > 0.9 {
                    axis = n;
                }
            }
            // boğazın yüksekliğinde kal
            q = if deep > 2.0 * base { along(mid, axis, -t0) } else { (0..3).fold(mids[0].1, |q, _| ring(s, q, axis, reach).mid) };
            continue;
        }
        let ends = [along(q, axis, -end[0]), along(q, axis, end[1])];
        let (mut clear, mut far) = (f32::MAX, 0.0f32);
        let mut t = -full[0];
        while t <= full[1] + 1e-4 {
            for x in ring(s, along(q, axis, t), axis, reach).d.into_iter().filter(|x| x.is_finite()) {
                clear = clear.min(x);
                far = far.max(x);
            }
            t += step;
        }
        // yarık, köşe arası ya da eğri kanal delik sayılmaz
        if clear < 0.35 * base {
            return None;
        }
        // geniş kabın içi de delik değildir
        if open.contains(&None) && far > 2.0 * clear {
            return None;
        }
        found = Some(Bore { ends, open, axis, shut: [end[0] - full[0], end[0] + full[1]], clear, far, even, base, neck: q, face: 0 });
    }
    found
}

/// Yüzleri dışa bakan hali: içi dışına kaydedilmiş dosyada boşluk gövde sanılmasın. Yüz sırası aynıdır
pub fn outward(m: &Mesh) -> std::borrow::Cow<'_, Mesh> {
    let volume = |m: &Mesh| (0..m.faces.len()).map(|f| crate::stats::signed_volume(m.tri(f))).sum::<f64>();
    if volume(m) >= 0.0 && crate::stats::compute(m).flipped_edges == 0 {
        return std::borrow::Cow::Borrowed(m);
    }
    let mut w = m.clone();
    super::repair::face_outward(&mut w);
    if volume(&w) < 0.0 {
        super::repair::flip_all(&mut w);
    }
    std::borrow::Cow::Owned(w)
}

/// Modeldeki pürüzlü (ve temiz) deliklerin hepsi
pub fn all(m: &Mesh, s: &Surface) -> Vec<Bore> {
    if m.faces.is_empty() || m.faces.len() > 1_000_000 {
        return Vec::new();
    }
    let limit = 0.5 * len(m.aabb().size());
    let stride = m.faces.len().div_ceil(20_000);
    // duvardan karşı duvara: aradaki orta nokta deliğin içindedir. Eğik duvardan yana da bakılır
    let seeds: Vec<(usize, P3, f32)> = (0..m.faces.len()).into_par_iter().step_by(stride).flat_map_iter(|f| {
            let n = m.face_normal(f);
            let t = m.tri(f);
            let c = [0, 1, 2].map(|k| (t[0][k] + t[1][k] + t[2][k]) / 3.0 + n[k] * 0.01);
            let (u, v, _) = basis_from(if len(n) > 0.5 { n } else { [0.0, 0.0, 1.0] }.map(f64::from));
            [(0.0, 0.0), (1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)].into_iter().filter_map(move |(x, y)| {
                let dir = normalize([0, 1, 2].map(|k| n[k] + (x * u[k] + y * v[k]) as f32));
                let (d, _, front) = if len(n) > 0.5 { s.look(c, dir, limit)? } else { return None };
                (front && d > 0.6).then(|| (f, along(c, dir, d / 2.0), d))
            })
        }).collect();
    let mut seen = std::collections::HashSet::new();
    let mut seeds: Vec<_> = seeds.into_iter().filter(|(_, q, d)| {
            let e = d.log2().floor();
            let cell = e.exp2() / 2.0;
            seen.insert((e as i32, q.map(|x| (x / cell).floor() as i32)))
        }).collect();
    seeds.sort_by(|a, b| a.2.total_cmp(&b.2).then(a.0.cmp(&b.0)));
    let inside = |o: &Bore, p: P3| {
        let h = dot(sub(p, o.ends[0]), o.axis);
        len(sub(p, along(o.ends[0], o.axis, h))) < o.far && h > -o.far && h < o.long() + o.far
    };
    // aynı deliğe birkaç noktadan bakılır, en yuvarlak görünen kalır
    let mut out: Vec<(Bore, usize, P3)> = Vec::new();
    for part in seeds.chunks(256) {
        let l: Vec<Bore> = part.par_iter().filter(|x| !out.iter().any(|(o, n, _)| *n >= TRIES && inside(o, x.1))).filter_map(|(f, q, d)| bore(s, *q, *d).map(|b| Bore { face: *f as u32, ..b })).collect();
        for b in l {
            let mid = |b: &Bore| along(b.ends[0], b.axis, (b.shut[0] + b.shut[1]) / 2.0);
            match out.iter_mut().find(|(o, ..)| inside(o, mid(&b)) || inside(&b, mid(o))) {
                Some((o, n, sum)) => {
                    *n += 1;
                    let turn = if dot(*sum, b.axis) < 0.0 { -1.0 } else { 1.0 };
                    // eğri görünen bakışlar yönü az etkiler
                    *sum = along(*sum, b.axis, turn * b.rank().powi(4));
                    if b.rank() > o.rank() {
                        *o = b;
                    }
                }
                None => {
                    let sum = b.axis.map(|x| x * b.rank().powi(4));
                    out.push((b, 1, sum));
                }
            }
        }
        crate::cancel::check();
        if out.len() >= 500 {
            break;
        }
    }
    // pürüzlü duvarda tek bakışın yönü oynar: hepsinin ortalaması alınır
    let mut l: Vec<Bore> = out.into_iter().map(|(b, _, sum)| {
            let better = measure(s, b.neck, normalize(sum), 2.0 * b.base).filter(|x| x.even > 0.8 * b.even);
            better.map_or(b.clone(), |x| Bore { face: b.face, ..x })
        }).collect();
    l.sort_by(|a, b| b.rank().total_cmp(&a.rank()));
    let mut out: Vec<Bore> = Vec::new();
    for b in l {
        let mid = |b: &Bore| along(b.ends[0], b.axis, (b.shut[0] + b.shut[1]) / 2.0);
        if !out.iter().any(|o| inside(o, mid(&b)) || inside(&b, mid(o))) {
            out.push(b);
        }
    }
    out
}

/// Ağzının ortası `p`de olan pürüzlü deliği doldurur: çevresi kapalı bölümüne tıpa kaynatılır
pub fn fill(m: &mut Mesh, p: P3, n: P3) -> Result<(), String> {
    const NONE: &str = "Burada doldurulacak yuvarlak bir delik yok";
    let n = normalize(n);
    let whole = outward(m);
    let s = Surface::new(&whole);
    let b = all(&whole, &s).into_iter().find(|b| b.mouths().any(|(at, d, _)| dot(d, n) > 0.9 && len(sub(at, p)) < 0.3 * b.clear + 0.2)).ok_or(NONE)?;
    // tıpa her yönde duvarın hemen içine girer: ince duvarın dışına taşmasın
    let steps = (((b.shut[1] - b.shut[0]) / (b.clear / 4.0)).ceil() as usize).clamp(1, 80);
    let (u, v, _) = basis_from(b.axis.map(f64::from));
    let (mut p, mut f) = (Vec::new(), Vec::new());
    for i in 0..=steps {
        let c = along(b.ends[0], b.axis, b.shut[0] + (b.shut[1] - b.shut[0]) * i as f32 / steps as f32);
        let d = ring(&s, c, b.axis, 4.0 * b.far).d;
        for (k, x) in d.into_iter().enumerate() {
            let (y, z) = (k as f64 * std::f64::consts::TAU / RAYS as f64).sin_cos();
            let x = f64::from(if x.is_finite() { x.min(b.far) * 1.02 + 0.1 } else { b.clear });
            p.push([0, 1, 2].map(|j| c[j] + (x * (z * u[j] + y * v[j])) as f32));
        }
    }
    let n = RAYS as u32;
    for i in 0..steps as u32 {
        for k in 0..n {
            let (a, b) = (i * n + k, i * n + (k + 1) % n);
            f.extend([[a, b, b + n], [a, b + n, a + n]]);
        }
    }
    for (i, turn) in [(0, true), (steps, false)] {
        let mid = p.len() as u32;
        p.push(along(b.ends[0], b.axis, b.shut[0] + (b.shut[1] - b.shut[0]) * i as f32 / steps as f32));
        for k in 0..n {
            let (x, y) = (i as u32 * n + k, i as u32 * n + (k + 1) % n);
            f.push(if turn { [mid, y, x] } else { [mid, x, y] });
        }
    }
    let plug = outward(&Mesh::new(p, f)).into_owned();
    *m = super::boolean::boolean_any(&whole, &plug, super::boolean::Kind::Union)?.0;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::boolean::{boolean, Kind};
    use crate::ops::centre::centres;
    use crate::ops::shapes::{make, Shape};
    use crate::stats::compute;

    /// Eğri gövdeye (yatık silindir) `dir` yönünde açılmış, duvarı ±%18 dalgalı, ağzı genişleyen delik
    fn torn(r: f32, dir: P3) -> (Mesh, P3) {
        let mut body = make(Shape::Cylinder, [30.0, 22.0, 40.0], 96).unwrap();
        let c = body.aabb().center();
        body.translate(c.map(|x| -x));
        const N: usize = 40;
        let mut tool = {
            let (mut v, mut f) = (Vec::new(), Vec::new());
            for i in 0..=30 {
                let z = -20.0 + i as f32 * 40.0 / 30.0;
                for k in 0..N {
                    let a = k as f32 * std::f32::consts::TAU / N as f32;
                    let bump = 1.0 + 0.1 * (3.0 * a + z * 0.8).sin() + 0.08 * (7.0 * a - z * 1.7).cos();
                    let lip = (z.abs() - 9.0).max(0.0) * 0.35;
                    v.push([(r * bump + lip) * a.cos(), (r * bump + lip) * a.sin(), z]);
                }
            }
            for i in 0..30u32 {
                for k in 0..N as u32 {
                    let (a, b) = (i * N as u32 + k, i * N as u32 + (k + 1) % N as u32);
                    let (c, d) = (a + N as u32, b + N as u32);
                    f.extend([[a, b, d], [a, d, c]]);
                }
            }
            for k in 1..N as u32 - 1 {
                f.push([0, k + 1, k]);
                let t = 30 * N as u32;
                f.push([t, t + k, t + k + 1]);
            }
            Mesh::new(v, f)
        };
        tool.transform(crate::ops::transform::align([0.0, 0.0, 1.0], dir), [0.0; 3]);
        (boolean(&body, &tool, Kind::Subtract).unwrap(), normalize(dir))
    }

    #[test]
    fn finds_and_redrills_a_torn_hole() {
        for (r, dir) in [(2.5, [1.0, 0.0, 0.0]), (3.0, [0.2, 1.0, 0.15]), (2.0, [0.9, 0.3, 0.2])] {
            let (m, dir) = torn(r, dir);
            let open: Vec<_> = centres(&m, 500).into_iter().filter(|c| c.open).collect();
            assert_eq!(open.len(), 2, "{r} {dir:?} {:?}", open.iter().map(|c| (c.at, c.normal, c.size)).collect::<Vec<_>>());
            for c in &open {
                let h = dot(c.at, dir);
                let off = len(along(c.at, dir, -h));
                assert!(c.rough && off < 0.15 * r && dot(c.normal, dir).abs() > 0.995 && h.abs() > 9.0 && c.depth.is_none(), "{r} {dir:?} kayma {off} {c:?}");
                assert!(c.size[0] > 1.5 * r && c.size[0] < 2.1 * r, "{c:?}");
            }
            // doldurup düzgün delmek: duvar tam yuvarlak olur
            let mut w = m.clone();
            crate::ops::centre::fill(&mut w, open[0].at, open[0].normal).unwrap();
            let s = compute(&w);
            assert!(s.watertight && s.shells == 1 && s.volume > compute(&m).volume + 100.0, "{s:?}");
            crate::ops::imprint::drill_any(&mut w, open[0].at, open[0].normal, 2.0 * r, 0.0, 0).unwrap();
            let s = compute(&w);
            assert!(s.watertight && s.shells == 1, "{s:?}");
            let near = Surface::new(&w);
            for h in [-6.0f32, -2.0, 0.5, 3.0, 6.0] {
                let c = along(open[0].at, open[0].normal, h - dot(open[0].at, open[0].normal));
                let l = ring(&near, c, open[0].normal, 20.0).d;
                assert!(l.iter().all(|x| (x - r).abs() < 0.03), "{r} {h} {l:?}");
            }
        }
    }

    #[test]
    fn solid_things_have_no_holes() {
        for (s, size) in [(Shape::Cylinder, [10.0, 10.0, 30.0]), (Shape::Box, [20.0; 3]), (Shape::Sphere, [20.0; 3])] {
            let m = make(s, size, 48).unwrap();
            assert!(all(&m, &Surface::new(&m)).is_empty());
        }
    }

    /// `ROUGH_FILE`: gerçek modelde bulunan delikler
    #[test]
    #[ignore]
    fn rough_file() {
        for p in std::env::var("ROUGH_FILE").unwrap().split(';') {
            let mut m = crate::io::load(std::path::Path::new(p)).unwrap();
            if std::env::var("ROUGH_SEAT").is_ok() {
                // programdaki duruş: tablanın ortasında
                let (b, c) = (m.aabb(), m.aabb().center());
                m.translate([-c[0], -c[1], -b.min[2]]);
            }
            let t = std::time::Instant::now();
            let w = outward(&m);
            let s = Surface::new(&w);
            let l = all(&w, &s);
            println!("{} yüz, {:?}, kutu {:?}", m.faces.len(), t.elapsed(), m.aabb());
            for b in l {
                println!("  boğaz {:.2?} yuvarlaklık {:.2} çap {:.2} (en çok {:.2}) boy {:.1} eksen {:.2?} ağızlar {:.1?}", b.neck, b.even, 2.0 * b.clear, 2.0 * b.far, b.long(), b.axis, b.mouths().map(|x| (x.0, x.2)).collect::<Vec<_>>());
            }
            for c in centres(&m, 3000).into_iter().filter(|c| c.rough) {
                for (full, dia, depth) in [(true, 5.0f32, 0.0), (false, c.size[0] + 1.5, -1.0)] {
                    let t = std::time::Instant::now();
                    let mut w = m.clone();
                    let r = if full { crate::ops::centre::fill(&mut w, c.at, c.normal) } else { Ok(()) }.and_then(|_| crate::ops::imprint::drill_any(&mut w, c.at, c.normal, dia, depth, 0));
                    let st = compute(&w);
                    let near = Surface::new(&w);
                    let mid = along(c.at, c.normal, -3.0);
                    let l = ring(&near, mid, c.normal, 30.0).d;
                    let (lo, hi) = l.iter().fold((f32::MAX, 0.0f32), |(a, b), &x| (a.min(x), b.max(x)));
                    println!("    {:.1?} doldur {full} Ø{dia:.1} derinlik {depth}: {r:?} kapalı {} gövde {} hacim {:.0} duvar {lo:.2}–{hi:.2} {:?}", c.at, st.watertight, st.shells, st.volume, t.elapsed());
                }
            }
            println!("  merkez listesi: {:?}", centres(&m, 3000).iter().filter(|c| c.open).map(|c| (c.at, c.size[0], c.rough)).collect::<Vec<_>>());
        }
    }
}
