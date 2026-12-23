//! Düğüm çözme: ikiden çok yüzün paylaştığı (manifold olmayan) kenarları giderir. Bunlar çoğu kez gövdeye yapışmış,
//! kalınlığı olmayan katlanmış kırıntılardır. Kırıntı atılır, birbirine yalnız kenardan değen yüzeyler ayrılır.

use super::repair;
use super::triangulate::{plane_basis, project, triangulate};
use crate::mesh::{cross, len, sub, Mesh};
use crate::topo::{edge_groups, forward, opposites, NONE};
use std::collections::{HashMap, HashSet};

/// Kırıntı sayılan yama: ortalama kalınlığı (hacim / alan) bundan ince (mm)…
const THIN: f64 = 0.02;
/// …ve alanı bütün yüzeyin bu oranından küçük
const SMALL: f64 = 2e-3;
/// Ayrılan köşenin kendi yüzeyine doğru çekilmesi (mm): dosyaya yazılıp okununca yeniden yapışmasın
const NUDGE: f32 = 0.004;
/// Okurken aynı sayılan köşe uzaklığı (mm)
const WELD: f32 = 1e-3;

type Edges = HashMap<(u32, u32), u32>;

fn key(a: u32, b: u32) -> (u32, u32) {
    if a < b { (a, b) } else { (b, a) }
}

fn edges(m: &Mesh) -> Edges {
    let mut e = Edges::with_capacity(m.faces.len() * 2);
    for f in &m.faces {
        for k in 0..3 {
            *e.entry(key(f[k], f[(k + 1) % 3])).or_default() += 1;
        }
    }
    e
}

/// İkiden çok yüzün paylaştığı kenar sayısı
pub fn tangled(m: &Mesh) -> usize {
    edges(m).values().filter(|&&n| n > 2).count()
}

/// Yalnız iki yüzlü kenarlardan geçerek bağlı yüzler
fn patches(m: &Mesh) -> Vec<Vec<u32>> {
    let opp = opposites(&m.faces);
    let mut seen = vec![false; m.faces.len()];
    let mut out = Vec::new();
    for s in 0..seen.len() {
        if std::mem::replace(&mut seen[s], true) {
            continue;
        }
        let (mut part, mut i) = (vec![s as u32], 0);
        while i < part.len() {
            let f = part[i] as usize;
            i += 1;
            for h in f * 3..f * 3 + 3 {
                if opp[h] != NONE && !std::mem::replace(&mut seen[opp[h] as usize / 3], true) {
                    part.push(opp[h] / 3);
                }
            }
        }
        out.push(part);
    }
    out
}

/// Düğümlü kenara değen küçük ve kalınlıksız yamaları atar
fn drop_scraps(m: &mut Mesh) -> usize {
    let e = edges(m);
    let area = |f: u32| {
        let t = m.tri(f as usize);
        len(cross(sub(t[1], t[0]), sub(t[2], t[0]))) as f64 / 2.0
    };
    let all: f64 = (0..m.faces.len() as u32).map(area).sum();
    let mut kill = vec![false; m.faces.len()];
    let mut n = 0;
    for p in patches(m) {
        let a: f64 = p.iter().map(|&f| area(f)).sum();
        if a > all * SMALL || !p.iter().any(|&f| (0..3).any(|k| { let t = m.faces[f as usize]; e[&key(t[k], t[(k + 1) % 3])] > 2 })) {
            continue;
        }
        // hacim yamanın kendi köşesine göre: açık yamada başlangıç noktasına uzaklık karışmasın
        let o = m.tri(p[0] as usize)[0];
        let v: f64 = p.iter().map(|&f| crate::stats::signed_volume(m.tri(f as usize).map(|q| sub(q, o)))).sum();
        if v.abs() <= a * THIN {
            p.iter().for_each(|&f| kill[f as usize] = true);
            n += p.len();
        }
    }
    drop_faces(m, &kill);
    n
}

fn drop_faces(m: &mut Mesh, kill: &[bool]) {
    if kill.contains(&true) {
        let mut i = 0;
        m.retain_faces(|_| {
            i += 1;
            !kill[i - 1]
        });
        m.compact();
    }
}

/// Yarım kenarların eşi. İkiden çok yüzlü kenarda yüzler açı sırasına dizilir ve arasında katı olan
/// iki komşu yüz eşlenir; yönü uyuşmayan yüz eşsiz kalır.
fn pair(m: &Mesh) -> Vec<u32> {
    let mut opp = vec![NONE; m.faces.len() * 3];
    let mut join = |x: u32, y: u32| {
        opp[x as usize] = y;
        opp[y as usize] = x;
    };
    edge_groups(&m.faces, |g| {
        let fwd = |h: u32| forward(&m.faces, h);
        if let [x, y] = *g {
            if fwd(x.1) != fwd(y.1) {
                join(x.1, y.1);
            }
            return;
        }
        if g.len() < 2 {
            return;
        }
        let (a, b) = ((g[0].0 >> 32) as usize, g[0].0 as u32 as usize);
        let o = m.vertices[a].map(f64::from);
        let d = [0, 1, 2].map(|i| m.vertices[b][i] as f64 - o[i]);
        let cr = |p: [f64; 3], q: [f64; 3]| [p[1] * q[2] - p[2] * q[1], p[2] * q[0] - p[0] * q[2], p[0] * q[1] - p[1] * q[0]];
        let dt = |p: [f64; 3], q: [f64; 3]| p[0] * q[0] + p[1] * q[1] + p[2] * q[2];
        let small = [0, 1, 2].into_iter().min_by(|&i, &j| d[i].abs().total_cmp(&d[j].abs())).unwrap();
        let mut ax = [0.0; 3];
        ax[small] = 1.0;
        let u = cr(d, ax);
        let w = cr(d, u).map(|x| x / dt(d, d).sqrt().max(1e-30));
        let mut l: Vec<(f64, bool, u32)> = g
            .iter()
            .map(|&(_, h)| {
                let c = m.faces[h as usize / 3][(h as usize % 3 + 2) % 3] as usize;
                let r = [0, 1, 2].map(|i| m.vertices[c][i] as f64 - o[i]);
                (dt(r, w).atan2(dt(r, u)), fwd(h), h)
            })
            .collect();
        l.sort_by(|x, y| x.0.total_cmp(&y.0));
        // artan açıda ters yönlü yüzden düz yönlü yüze kadar katıdır
        while let Some(i) = (0..l.len()).find(|&i| l.len() > 1 && !l[i].1 && l[(i + 1) % l.len()].1) {
            let j = (i + 1) % l.len();
            join(l[i].2, l[j].2);
            l.remove(i.max(j));
            l.remove(i.min(j));
        }
    });
    opp
}

fn next(h: u32) -> u32 {
    h / 3 * 3 + (h + 1) % 3
}

fn corner(m: &Mesh, h: u32) -> u32 {
    m.faces[h as usize / 3][h as usize % 3]
}

/// Köşeyi `to` noktasına doğru kıl payı çeker
fn nudge(v: &mut [f32; 3], to: [f32; 3], by: f32) {
    let d = sub(to, *v);
    let l = len(d);
    if l > 1e-9 {
        let t = (by / l).min(0.3);
        *v = [0, 1, 2].map(|c| v[c] + d[c] * t);
    }
}

/// Aynı köşede buluşan ama eş kenarla bağlı olmayan yüz yelpazelerine ayrı köşe verir
fn split_fans(m: &mut Mesh, opp: &[u32], by: f32) {
    let mut root: Vec<u32> = (0..opp.len() as u32).collect();
    fn find(r: &mut [u32], mut i: u32) -> u32 {
        while r[i as usize] != i {
            r[i as usize] = r[r[i as usize] as usize];
            i = r[i as usize];
        }
        i
    }
    for h in 0..opp.len() as u32 {
        let o = opp[h as usize];
        if o != NONE && o > h {
            // eş kenarlar zıt yönde: başı ötekinin sonudur
            for (a, b) in [(h, next(o)), (next(h), o)] {
                let (x, y) = (find(&mut root, a), find(&mut root, b));
                root[x as usize] = y;
            }
        }
    }
    let mut first: Vec<u32> = vec![NONE; m.vertices.len()];
    let mut fresh: HashMap<u32, u32> = HashMap::new();
    let mut pull: HashMap<u32, ([f32; 3], f32)> = HashMap::new();
    let old = m.faces.clone();
    for h in 0..opp.len() as u32 {
        let (f, k) = (h as usize / 3, h as usize % 3);
        let v = old[f][k] as usize;
        let r = find(&mut root, h);
        if first[v] == NONE {
            first[v] = r;
        }
        if first[v] == r {
            continue;
        }
        let id = *fresh.entry(r).or_insert_with(|| {
            m.vertices.push(m.vertices[v]);
            if let Some(c) = m.colors.as_mut() {
                c.push(c[v]);
            }
            m.vertices.len() as u32 - 1
        });
        m.faces[f][k] = id;
        let p = pull.entry(id).or_insert(([0.0; 3], 0.0));
        for j in [1, 2] {
            let q = m.vertices[old[f][(k + j) % 3] as usize];
            p.0 = [0, 1, 2].map(|c| p.0[c] + q[c]);
            p.1 += 1.0;
        }
    }
    for (id, (s, n)) in pull {
        nudge(&mut m.vertices[id as usize], s.map(|x| x / n), by);
    }
}

/// İki ucu da ortak kalan düğümlü kenarda, ilki dışındaki yüz çiftleri ortadan bölünür: kenarları ayrışır
fn split_shared(m: &mut Mesh, opp: &[u32], by: f32) {
    let mut cuts = Vec::new();
    let mut busy = vec![false; m.faces.len()];
    edge_groups(&m.faces, |g| {
        if g.len() < 3 {
            return;
        }
        let mut firsts = g.iter().map(|x| x.1).filter(|&h| opp[h as usize] != NONE && opp[h as usize] > h);
        firsts.next();
        for h in firsts {
            let (f, o) = (h as usize / 3, opp[h as usize] as usize / 3);
            if f != o && !busy[f] && !busy[o] {
                (busy[f], busy[o]) = (true, true);
                cuts.push(h);
            }
        }
    });
    for h in cuts {
        let o = opp[h as usize];
        let (a, b) = (corner(m, h) as usize, corner(m, next(h)) as usize);
        let id = m.vertices.len() as u32;
        let mut p = [0, 1, 2].map(|c| (m.vertices[a][c] + m.vertices[b][c]) / 2.0);
        let (c, d) = (m.vertices[corner(m, next(next(h))) as usize], m.vertices[corner(m, next(next(o))) as usize]);
        nudge(&mut p, [0, 1, 2].map(|i| (c[i] + d[i]) / 2.0), by);
        m.vertices.push(p);
        if let Some(c) = m.colors.as_mut() {
            c.push(c[a]);
        }
        for x in [h, o] {
            let (f, k) = (x as usize / 3, x as usize % 3);
            let mut t = m.faces[f];
            t[k] = id;
            m.faces[f][(k + 1) % 3] = id;
            m.faces.push(t);
            if let Some(c) = m.face_colors.as_mut() {
                c.push(c[f]);
            }
        }
    }
}

/// Eşsiz kenarların halkalarını kapatır; `max` mm'den geniş olan açık kalır
fn cap(m: &mut Mesh, opp: &[u32], max: f32) {
    let e = edges(m);
    let mut seen = vec![false; opp.len()];
    for s in 0..opp.len() as u32 {
        if opp[s as usize] != NONE || seen[s as usize] {
            continue;
        }
        let (mut lp, mut h) = (Vec::new(), s);
        while !std::mem::replace(&mut seen[h as usize], true) {
            lp.push(h);
            // kenarın sonundaki köşede eşlerden dönerek sıradaki açık kenar
            h = next(h);
            while opp[h as usize] != NONE {
                h = next(opp[h as usize]);
            }
        }
        let rev: Vec<u32> = lp.iter().rev().map(|&h| corner(m, h)).collect();
        let p3: Vec<[f32; 3]> = rev.iter().map(|&i| m.vertices[i as usize]).collect();
        if repair::extent(&p3) > max {
            continue;
        }
        let n = rev.len();
        let (u, v, _) = plane_basis(&p3);
        let p2: Vec<_> = p3.iter().map(|p| project(*p, u, v)).collect();
        let distinct = rev.iter().collect::<HashSet<_>>().len() == n;
        let flat = if n < 3 || !distinct { None } else { triangulate(&p2, &[]) };
        // köşegen ağda zaten varsa yeni düğüm doğar: o zaman ortadan yelpaze
        let flat = flat.filter(|t| {
            t.len() == n - 2
                && t.iter().all(|t| (0..3).all(|k| {
                    let (a, b) = (t[k], t[(k + 1) % 3]);
                    (a + 1) % n == b || (b + 1) % n == a || !e.contains_key(&key(rev[a], rev[b]))
                }))
        });
        match flat {
            Some(t) => m.faces.extend(t.iter().map(|t| [rev[t[0]], rev[t[1]], rev[t[2]]])),
            None => {
                let c = p3.iter().fold([0.0f32; 3], |a, p| [0, 1, 2].map(|i| a[i] + p[i] / n as f32));
                m.vertices.push(c);
                if let Some(cols) = m.colors.as_mut() {
                    cols.push(cols[rev[0] as usize]);
                }
                let id = m.vertices.len() as u32 - 1;
                m.faces.extend((0..n).map(|i| [rev[i], rev[(i + 1) % n], id]));
            }
        }
        if let Some(c) = m.face_colors.as_mut() {
            c.resize(m.faces.len(), c[s as usize / 3]);
        }
    }
}

/// Düğümleri çözer ve açılan yerleri kapatır; silinen yüz sayısı. `max_hole` mm'den geniş delikler açık kalır
pub fn untangle(m: &mut Mesh, max_hole: f32) -> usize {
    let mut removed = 0;
    let meter = crate::cancel::Meter::new();
    // kırıntılar iç içe takılıdır: atıldıkça altındakiler görünür
    loop {
        crate::cancel::check();
        let n = drop_scraps(m);
        if n == 0 {
            break;
        }
        removed += n;
    }
    let mut by = NUDGE;
    for round in 1..=30 {
        // çoğu model birkaç turda biter: her tur kalanın üçte birini doldurur
        meter.at(1.0 - 0.8 * 0.67f32.powi(round - 1));
        let opp = pair(m);
        split_fans(m, &opp, by);
        cap(m, &opp, max_hole);
        let opp = pair(m);
        split_shared(m, &opp, by);
        removed += repair::remove_degenerate(m);
        let fine = |m: &Mesh| edges(m).values().all(|&n| n == 2 || (n == 1 && max_hole.is_finite()));
        if !fine(m) {
            continue;
        }
        // dosyaya yazılıp okununca da kapalı kalmalı: köşeler yapışınca bozuluyorsa daha çok ayrılır
        let mut w = m.clone();
        if repair::weld(&mut w, WELD) == 0 {
            break;
        }
        removed += repair::remove_degenerate(&mut w);
        *m = w;
        if fine(m) {
            break;
        }
        by = (by * 1.5).min(0.03);
        if round % 6 == 0 {
            // ayrılmayacak kadar küçük üçgenler: çevresiyle sökülür, yeri düz kapanır
            let e = edges(m);
            let hot: HashSet<u32> = e.iter().filter(|x| *x.1 > 2).flat_map(|x| [x.0 .0, x.0 .1]).collect();
            let near = |t: &[u32; 3]| t.iter().any(|v| hot.contains(v));
            let kill: Vec<bool> = (0..m.faces.len()).map(|f| near(&m.faces[f]) && repair::extent(&m.tri(f)) < 0.2).collect();
            removed += kill.iter().filter(|&&k| k).count();
            drop_faces(m, &kill);
        }
    }
    removed
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::append;
    use crate::{io, stats};

    fn check(m: &Mesh, vol: f64) {
        let b = io::to_bytes(m, io::Format::Stl, &Default::default()).unwrap();
        for x in [m, &io::load_bytes(&b, Some(io::Format::Stl)).unwrap()] {
            let s = stats::compute(x);
            assert!(s.watertight && s.non_manifold_edges == 0 && s.flipped_edges == 0, "{s:?}");
            assert!((s.volume - vol).abs() < vol * 0.01, "{} / {vol}", s.volume);
        }
    }

    /// Bir kenarı ve bir köşesi ortak iki küp ayrı gövde kalır
    #[test]
    fn separates_touching_bodies() {
        let mut m = io::tests::cube();
        let (vol, size) = (stats::compute(&m).volume, m.aabb().size());
        let mut b = m.clone();
        b.translate([size[0], size[1], 0.0]);
        append(&mut m, &b);
        repair::weld(&mut m, 1e-3);
        assert_eq!(tangled(&m), 1);
        let r = repair::auto_repair(&mut m);
        assert_eq!(r.untangled, 1);
        check(&m, vol * 2.0);
    }

    /// Yüzeye yapışık kalınlıksız kırıntı ve yırtık birlikte onarılır
    #[test]
    fn drops_scraps() {
        let mut m = io::tests::cube();
        for _ in 0..3 {
            crate::ops::smooth::subdivide(&mut m, 1_000_000).unwrap();
        }
        let vol = stats::compute(&m).volume;
        let e = m.faces[10];
        let mut p = m.vertices[e[0] as usize];
        p[2] += 0.01;
        m.vertices.push(p);
        let n = m.vertices.len() as u32 - 1;
        m.faces.extend([[e[0], e[1], n], [e[1], e[0], n], [e[1], e[2], n]]);
        m.faces.remove(40);
        assert!(tangled(&m) > 0);
        repair::auto_repair(&mut m);
        check(&m, vol);
    }
}
