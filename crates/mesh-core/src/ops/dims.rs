//! Tek bir ölçüyü değiştirme: iki yüzey arası (duvar, cep, yuva, yükseklik) ya da delik/mil ekseninin uzaklığı.
//! Yalnız seçilen yer kayar: düz yüzeyin yan duvarları uzar, deliğin çevresindeki düz yüz yeniden örülür.
//! Yüzey kaydırılamıyorsa aynı ölçü gövde ekleyip çıkararak verilir (`boolean`).

use super::boolean::{boolean_any, Kind};
use super::boundary_loops;
use super::round::{self, crosses, Round};
use super::triangulate::{basis_from, delaunay, point_in_poly, project, signed_area, triangulate, P2};
use crate::mesh::{cross, dot, len, sub, Mesh};
use crate::topo::neighbors;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

type P3 = [f32; 3];

/// Yüzeyde seçilen yer
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
pub struct Place {
    pub point: P3,
    pub normal: P3,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub enum Moving {
    First,
    Second,
    Both,
}

#[derive(Clone, Copy, Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub enum GapKind {
    /// arası dolu: et kalınlığı, yükseklik
    Solid,
    /// arası boş: yuva, cep
    Empty,
    /// aynı yöne bakan iki yüzey
    Step,
    /// ölçü bir deliğin ya da milin ekseninden
    Axis,
}

#[derive(Clone, Copy, Debug, Serialize)]
pub struct Gap {
    pub distance: f32,
    /// ölçü çizgisinin uçları
    pub from: P3,
    pub to: P3,
    pub kind: GapKind,
}

/// Tıklanan yer ve oradan ölçülebilecek karşı yüzeyler
#[derive(Clone, Debug, Serialize)]
pub struct Picked {
    #[serde(flatten)]
    pub place: Place,
    pub round: Option<Round>,
    pub across: Vec<Place>,
}

const NOT_FOUND: &str = "Burada ölçülebilecek düz ya da yuvarlak bir yüzey yok";
const PARTIAL: &str = "Çevresi tam olmayan yuvarlak yerden ölçü değiştirilemez";
const NOT_PARALLEL: &str = "Bu iki yer birbirine paralel değil, aradaki ölçü değiştirilemez";
const SAME: &str = "Bu iki yer aynı hizada, aralarında ölçü yok";
const STUCK: &str = "Bu ölçü burada verilemiyor. Biraz farklı bir değer deneyin.";
const HOLE_STUCK: &str = "Buraya taşınamıyor: kenara ya da başka bir yere değiyor";
const HOLE_CURVED: &str = "Bu yuvarlak yerin çevresi düz değil, yeri değiştirilemiyor";

fn add(a: P3, b: P3, k: f32) -> P3 {
    [0, 1, 2].map(|i| a[i] + b[i] * k)
}

enum Spot {
    Flat { n: P3, p: P3, face: usize },
    Round(Round),
}

/// Eksene yuvarlama payı kadar yakın yön tam o eksen olsun
fn snapped(n: P3) -> P3 {
    match (0..3).find(|&k| n[k].abs() > 1.0 - 1e-6) {
        Some(k) => [0, 1, 2].map(|i| if i == k { n[k].signum() } else { 0.0 }),
        None => n,
    }
}

fn spot(m: &Mesh, at: Place) -> Result<Spot, String> {
    let (face, _) = super::repair::nearest_face(m, at.point, at.normal).ok_or(NOT_FOUND)?;
    match round::find(m, face) {
        Some(r) if r.full() => Ok(Spot::Round(r)),
        Some(_) => Err(PARTIAL.into()),
        None => {
            let n = m.face_normal(face);
            if len(n) < 0.5 {
                return Err(NOT_FOUND.into());
            }
            Ok(Spot::Flat { n: snapped(n), p: m.tri(face)[0], face })
        }
    }
}

/// Tıklanan yüz: yuvarlaksa bilgisi, düzse tam karşısındaki paralel yüzeyler (önce dolu, sonra boş taraf)
pub fn pick(m: &Mesh, face: usize, point: P3) -> Option<Picked> {
    use rayon::prelude::*;
    if face >= m.faces.len() {
        return None;
    }
    let round = round::find_near(m, face, point);
    if let Some(r) = round.as_ref().filter(|r| r.full()) {
        return Some(Picked { place: Place { point: r.at, normal: r.normal }, round, across: Vec::new() });
    }
    // köşeye yapışan nokta yüzün içine çekilir
    let t = m.tri(face);
    let c = [0, 1, 2].map(|k| (t[0][k] + t[1][k] + t[2][k]) / 3.0);
    let point = [0, 1, 2].map(|k| point[k] + (c[k] - point[k]) * 0.001);
    let n = m.face_normal(face);
    let across = [-1.0f32, 1.0]
        .iter()
        .filter_map(|&s| {
            let d = n.map(|x| x * s);
            let (h, g) = (0..m.faces.len()).into_par_iter().filter(|&f| f != face).filter_map(|f| super::sculpt::ray(point, d, m.tri(f)).filter(|h| *h > 1e-3).map(|h| (h, f))).min_by(|a, b| a.0.total_cmp(&b.0))?;
            let k = m.face_normal(g);
            // yalnız bize dönük (boşlukta) ya da sırtı dönük (dolu gövdede) düz yüz
            (dot(k, n) < -0.9998).then(|| Place { point: add(point, d, h), normal: k })
        })
        .collect();
    Some(Picked { place: Place { point, normal: n }, round, across })
}

fn between(a: &Spot, b: &Spot, from: P3) -> Result<(Gap, P3), String> {
    let gap = |d: P3, from: P3, dist: f32, kind| {
        if dist.abs() < 1e-3 {
            return Err(SAME.to_string());
        }
        let dir = d.map(|x| x * dist.signum());
        Ok((Gap { distance: dist.abs(), from, to: add(from, dir, dist.abs()), kind }, dir))
    };
    match (a, b) {
        (Spot::Flat { n, p, .. }, Spot::Flat { n: k, p: q, .. }) => {
            if dot(*n, *k).abs() < 0.9998 {
                return Err(NOT_PARALLEL.into());
            }
            let d = dot(sub(*q, *p), *n);
            let kind = if dot(*n, *k) > 0.0 { GapKind::Step } else if d < 0.0 { GapKind::Solid } else { GapKind::Empty };
            gap(*n, from, d, kind)
        }
        (Spot::Round(r), Spot::Flat { n, p, .. }) => {
            if dot(r.axis, *n).abs() > 0.02 {
                return Err(NOT_PARALLEL.into());
            }
            gap(*n, r.center, dot(sub(*p, r.center), *n), GapKind::Axis)
        }
        (Spot::Flat { n, p, .. }, Spot::Round(r)) => {
            if dot(r.axis, *n).abs() > 0.02 {
                return Err(NOT_PARALLEL.into());
            }
            let d = dot(sub(r.center, *p), *n);
            gap(*n, add(r.center, *n, -d), d, GapKind::Axis)
        }
        (Spot::Round(r), Spot::Round(s)) => {
            if dot(r.axis, s.axis).abs() < 0.9998 {
                return Err(NOT_PARALLEL.into());
            }
            let d = sub(s.center, r.center);
            let d = add(d, r.axis, -dot(d, r.axis));
            let l = len(d);
            gap(snapped(d.map(|x| x / l.max(1e-9))), r.center, l, GapKind::Axis)
        }
    }
}

/// İki yer arasındaki ölçü
pub fn measure(m: &Mesh, a: Place, b: Place) -> Result<Gap, String> {
    between(&spot(m, a)?, &spot(m, b)?, a.point).map(|x| x.0)
}

/// İki yer arasını `distance` mm yapar. Dönen: yüzey baştan örüldüyse ızgara adımı (bkz. `boolean_any`)
pub fn set_distance(m: &mut Mesh, a: Place, b: Place, distance: f32, moving: Moving) -> Result<Option<f32>, String> {
    if !(distance.is_finite() && distance >= 0.01 && distance < 1e5) {
        return Err("Geçersiz ölçü".into());
    }
    let (sa, sb) = (spot(m, a)?, spot(m, b)?);
    let (gap, dir) = between(&sa, &sb, a.point)?;
    let d = distance - gap.distance;
    if d.abs() < 1e-4 {
        return Err("Ölçü zaten bu değerde".into());
    }
    let mut o = m.clone();
    let rebuilt = match moving {
        Moving::First => shift(&mut o, &sa, dir.map(|x| -x * d))?,
        Moving::Second => shift(&mut o, &sb, dir.map(|x| x * d))?,
        Moving::Both => {
            let r = shift(&mut o, &sa, dir.map(|x| -x * d / 2.0))?;
            crate::cancel::check();
            // ilk taşıma yüz sırasını değiştirmiş olabilir
            let sb = spot(&o, b)?;
            let s = shift(&mut o, &sb, dir.map(|x| x * d / 2.0))?;
            match (r, s) {
                (Some(r), Some(s)) => Some(r.max(s)),
                (r, s) => r.or(s),
            }
        }
    };
    *m = o;
    Ok(rebuilt)
}

fn shift(m: &mut Mesh, s: &Spot, by: P3) -> Result<Option<f32>, String> {
    match s {
        Spot::Flat { n, face, .. } => shift_flat(m, *face, *n, dot(by, *n)),
        Spot::Round(r) => shift_round(m, r, by).map(|_| None),
    }
}

/// Yüzün bulunduğu düz bölge
fn flat(m: &Mesh, nb: &[[u32; 3]], face: usize) -> Vec<u32> {
    let (n, p) = (m.face_normal(face), m.tri(face)[0]);
    let tol = m.aabb().size().iter().fold(0.0f32, |a, &x| a.max(x)) * 1e-5 + 1e-3;
    let mut seen = HashSet::from([face as u32]);
    let mut out = vec![face as u32];
    let mut i = 0;
    while i < out.len() {
        for &g in &nb[out[i] as usize] {
            let Some(t) = m.faces.get(g as usize) else { continue };
            // iğne üçgenin yönü güvenilmezdir, düzlemde olması yeter
            let k = m.face_normal(g as usize);
            let thin = { let t = m.tri(g as usize); len(cross(sub(t[1], t[0]), sub(t[2], t[0]))) < 1e-6 };
            if !seen.contains(&g) && (thin || dot(k, n) > 0.9998) && t.iter().all(|&v| dot(sub(m.vertices[v as usize], p), n).abs() < tol) {
                seen.insert(g);
                out.push(g);
            }
        }
        i += 1;
    }
    out
}

/// Düz yüzeyi normali boyunca `d` kaydırır
fn shift_flat(m: &mut Mesh, face: usize, n: P3, d: f32) -> Result<Option<f32>, String> {
    let nb = neighbors(&m.faces);
    let region = flat(m, &nb, face);
    if let Some(o) = slide(m, &nb, &region, n, d) {
        *m = o;
        return Ok(None);
    }
    crate::cancel::check();
    // yan yüzler dik değil ya da arada başka bir yer var: aradaki gövde eklenir ya da çıkarılır
    let tool = prism(m, &region, face, n, d);
    let kind = if d > 0.0 { Kind::Union } else { Kind::Subtract };
    let closed = |m: &Mesh| {
        let s = crate::stats::compute(m);
        s.open_edges + s.non_manifold_edges == 0
    };
    let was = closed(m);
    let (u, v, _) = basis_from(n.map(f64::from));
    // yeni duvar var olanla aynı hizaya gelince iki gövde tek kenardan değebilir: kıl payı kaydırıp yeniden denenir
    let mut last = Err(String::new());
    for (x, y) in [(0.0, 0.0), (0.004, 0.0027), (-0.0031, 0.0043), (0.0023, -0.0047), (-0.0051, -0.0019)] {
        crate::cancel::check();
        let mut t = tool.clone();
        t.translate([0, 1, 2].map(|k| (u[k] * x + v[k] * y) as f32));
        last = boolean_any(m, &t, kind);
        match &last {
            Ok((o, h)) if h.is_none() && (!was || closed(o)) => break,
            _ => {}
        }
    }
    let (mut o, h) = last?;
    if was && !closed(&o) {
        super::repair::auto_repair(&mut o);
        if !closed(&o) {
            return Err(STUCK.into());
        }
    }
    *m = o;
    Ok(h)
}

/// Yüzeyi yuvarlatılmış kenarıyla birlikte kaydırır; yan duvarlar uzar. Yan duvarlar dik değilse `None`
fn slide(m: &Mesh, nb: &[[u32; 3]], region: &[u32], n: P3, d: f32) -> Option<Mesh> {
    let upright = |f: usize| dot(m.face_normal(f), n).abs() < 2e-3;
    let mut set: HashSet<u32> = region.iter().copied().collect();
    let mut list = region.to_vec();
    let mut i = 0;
    while i < list.len() {
        let f = list[i] as usize;
        i += 1;
        for &g in &nb[f] {
            if g as usize >= m.faces.len() {
                return None;
            }
            if set.contains(&g) || upright(g as usize) {
                continue;
            }
            // yumuşak geçiş (yuvarlatma, pah) yüzeye aittir; keskin kenarın ötesi değildir
            if dot(m.face_normal(f), m.face_normal(g as usize)) < 0.64 {
                return None;
            }
            set.insert(g);
            list.push(g);
        }
    }
    let verts: HashSet<u32> = list.iter().flat_map(|&f| m.faces[f as usize]).collect();
    let around: Vec<u32> = (0..m.faces.len() as u32).filter(|f| !set.contains(f) && m.faces[*f as usize].iter().any(|v| verts.contains(v))).collect();
    if !around.iter().all(|&f| upright(f as usize)) {
        return None;
    }
    moved(m, nb, &verts, &around, n.map(|x| x * d))
}

/// `verts` kayar, onlara değen düz yüzler (`around`) gerekirse yeniden örülür. Yüzeyler çakışırsa `None`
fn moved(m: &Mesh, nb: &[[u32; 3]], verts: &HashSet<u32>, around: &[u32], by: P3) -> Option<Mesh> {
    let mut o = m.clone();
    o.normals = None;
    for &v in verts {
        o.vertices[v as usize] = add(o.vertices[v as usize], by, 1.0);
    }
    let bent = |f: u32| {
        let t = o.tri(f as usize);
        let c = cross(sub(t[1], t[0]), sub(t[2], t[0]));
        dot(c, m.face_normal(f as usize)) < 1e-7
    };
    if around.iter().any(|&f| bent(f)) {
        let mut done: HashSet<u32> = HashSet::new();
        let mut gone: HashSet<u32> = HashSet::new();
        let mut fresh: Vec<([u32; 3], u32)> = Vec::new();
        for &f in around {
            if done.contains(&f) {
                continue;
            }
            // yönü belirsiz iğneden başlama
            let t = m.tri(f as usize);
            if len(cross(sub(t[1], t[0]), sub(t[2], t[0]))) < 1e-6 && around.len() > 1 {
                continue;
            }
            let part = flat(m, nb, f as usize);
            done.extend(&part);
            if part.iter().any(|&f| bent(f)) {
                fresh.extend(retile(m, &o, &part)?);
                gone.extend(&part);
            }
        }
        if around.iter().any(|f| !done.contains(f)) {
            return None;
        }
        let old = std::mem::take(&mut o.faces);
        let colors = o.face_colors.take();
        let mut kept = Vec::new();
        for (f, t) in old.into_iter().enumerate().filter(|(f, _)| !gone.contains(&(*f as u32))) {
            o.faces.push(t);
            kept.push(f as u32);
        }
        for (t, f) in fresh {
            o.faces.push(t);
            kept.push(f);
        }
        o.face_colors = colors.map(|c| kept.iter().map(|&f| c[f as usize]).collect());
    }
    if clashes(m, &o, verts) {
        return None;
    }
    o.compact();
    Some(o)
}

/// Düz bölgeyi sınırının yeni yerine göre baştan üçgenler; her üçgenle rengini aldığı eski yüz döner
fn retile(m: &Mesh, o: &Mesh, part: &[u32]) -> Option<Vec<([u32; 3], u32)>> {
    let big = *part.iter().max_by(|a, b| {
        let area = |f: u32| { let t = m.tri(f as usize); len(cross(sub(t[1], t[0]), sub(t[2], t[0]))) };
        area(**a).total_cmp(&area(**b))
    })?;
    let (u, v, _) = basis_from(m.face_normal(big as usize).map(f64::from));
    let tris: Vec<[u32; 3]> = part.iter().map(|&f| m.faces[f as usize]).collect();
    let mut loops = boundary_loops(&tris);
    let flat2 = |l: &[u32]| -> Vec<P2> { l.iter().map(|&i| project(o.vertices[i as usize], u, v)).collect() };
    let area = |l: &Vec<u32>| signed_area(&flat2(l));
    loops.sort_by(|a, b| area(b).total_cmp(&area(a)));
    let pts: Vec<Vec<P2>> = loops.iter().map(|l| flat2(l)).collect();
    // dış sınır saat yönünün tersine, delikler saat yönünde: başka türlüsü ters dönmüş demektir
    let (outer, holes) = pts.split_first()?;
    let total: f64 = pts.iter().map(|p| signed_area(p)).sum();
    if signed_area(outer) <= 0.0 || total <= 1e-9 || holes.iter().any(|h| signed_area(h) >= 0.0 || !point_in_poly(h[0], outer)) || tangled(&pts) {
        return None;
    }
    for (i, h) in holes.iter().enumerate() {
        if holes.iter().enumerate().any(|(j, k)| i != j && point_in_poly(h[0], k)) {
            return None;
        }
    }
    let mut t = triangulate(outer, holes)?;
    let all: Vec<P2> = pts.concat();
    delaunay(&all, &mut t);
    let ids: Vec<u32> = loops.concat();
    let turn = |t: &[usize; 3]| (all[t[1]][0] - all[t[0]][0]) * (all[t[2]][1] - all[t[0]][1]) - (all[t[1]][1] - all[t[0]][1]) * (all[t[2]][0] - all[t[0]][0]);
    if t.iter().any(|t| turn(t) < 0.0) || (t.iter().map(turn).sum::<f64>() / 2.0 - total).abs() > total * 1e-5 + 1e-6 {
        return None;
    }
    let same = m.face_colors.as_ref().is_none_or(|c| part.iter().all(|&f| c[f as usize] == c[big as usize]));
    let was: Vec<Vec<P2>> = if same { Vec::new() } else { part.iter().map(|&f| m.tri(f as usize).map(|p| project(p, u, v)).to_vec()).collect() };
    Some(
        t.iter()
            .map(|t| {
                let c = [0, 1].map(|k| (all[t[0]][k] + all[t[1]][k] + all[t[2]][k]) / 3.0);
                let from = was.iter().position(|p| point_in_poly(c, p)).map_or(big, |i| part[i]);
                (t.map(|i| ids[i]), from)
            })
            .collect(),
    )
}

/// Çizgilerden herhangi ikisi kesişiyor mu
fn tangled(loops: &[Vec<P2>]) -> bool {
    use rayon::prelude::*;
    let segs: Vec<(P2, P2)> = loops.iter().flat_map(|l| (0..l.len()).map(move |i| (l[i], l[(i + 1) % l.len()]))).collect();
    let side = |a: P2, b: P2, c: P2| (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
    (0..segs.len()).into_par_iter().any(|i| {
        let (a, b) = segs[i];
        segs[i + 1..].iter().any(|&(c, d)| {
            if (0..2).any(|k| a[k].max(b[k]) < c[k].min(d[k]) || c[k].max(d[k]) < a[k].min(b[k])) {
                return false;
            }
            side(a, b, c) * side(a, b, d) < 0.0 && side(c, d, a) * side(c, d, b) < 0.0
        })
    })
}

/// Kayan yer başka bir yüzeyden geçiyor mu (önceden geçmiyorsa)
fn clashes(old: &Mesh, new: &Mesh, verts: &HashSet<u32>) -> bool {
    let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
    for &v in verts {
        for p in [old.vertices[v as usize], new.vertices[v as usize]] {
            for k in 0..3 {
                lo[k] = lo[k].min(p[k] - 0.1);
                hi[k] = hi[k].max(p[k] + 0.1);
            }
        }
    }
    let near = |m: &Mesh| {
        let faces = m.faces.iter().copied().filter(|f| (0..3).all(|k| {
            let p = f.map(|i| m.vertices[i as usize][k]);
            p.iter().any(|x| *x <= hi[k]) && p.iter().any(|x| *x >= lo[k])
        }));
        let mut s = Mesh::new(m.vertices.clone(), faces.collect());
        s.compact();
        s
    };
    crosses(&near(new)) && !crosses(&near(old))
}

/// Bölgenin `d` boyunca süpürdüğü gövde
fn prism(m: &Mesh, region: &[u32], face: usize, n: P3, d: f32) -> Mesh {
    let mut ids: HashMap<u32, u32> = HashMap::new();
    let mut base: Vec<P3> = Vec::new();
    let tris: Vec<[u32; 3]> = region
        .iter()
        .map(|&f| {
            m.faces[f as usize].map(|v| {
                *ids.entry(v).or_insert_with(|| {
                    base.push(m.vertices[v as usize]);
                    base.len() as u32 - 1
                })
            })
        })
        .collect();
    let k = base.len() as u32;
    // çıkarırken yüzeyin dışına azıcık taşar: üstte zar kalmasın
    let (low, high) = if d > 0.0 { (0.0, d) } else { (d, 0.01) };
    let mut verts: Vec<P3> = base.iter().map(|p| add(*p, n, low)).collect();
    verts.extend(base.iter().map(|p| add(*p, n, high)));
    let mut faces: Vec<[u32; 3]> = tris.iter().map(|t| [t[0], t[2], t[1]]).collect();
    faces.extend(tris.iter().map(|t| t.map(|v| v + k)));
    let edges: HashSet<(u32, u32)> = tris.iter().flat_map(|t| [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])]).collect();
    let mut rim: Vec<_> = edges.iter().copied().filter(|&(a, b)| !edges.contains(&(b, a))).collect();
    rim.sort_unstable();
    for (a, b) in rim {
        faces.push([a, b, b + k]);
        faces.push([a, b + k, a + k]);
    }
    let count = faces.len();
    let mut t = Mesh::new(verts, faces);
    if m.colors.is_some() || m.face_colors.is_some() {
        t.face_colors = Some(vec![super::imprint::face_color(m, face); count]);
    }
    t
}

/// Deliği ya da mili eksenine dik kaydırır: havşası, tabanı ve ucu birlikte gelir, çevresindeki düz yüz yeniden örülür
fn shift_round(m: &mut Mesh, r: &Round, by: P3) -> Result<(), String> {
    let nb = neighbors(&m.faces);
    let across = |p: P3| {
        let d = sub(p, r.center);
        add(d, r.axis, -dot(d, r.axis))
    };
    // merkezi eksende olan halka
    let coaxial = |l: &[u32]| {
        let (lo, hi) = l.iter().map(|&i| len(across(m.vertices[i as usize]))).fold((f32::MAX, 0.0f32), |a, x| (a.0.min(x), a.1.max(x)));
        hi - lo < 0.02 * hi + 0.01
    };
    let grow = |rings: bool| -> Result<(HashSet<u32>, HashSet<u32>), String> {
        let mut set: HashSet<u32> = r.faces.iter().copied().collect();
        let mut list = r.faces.clone();
        let mut host: HashSet<u32> = HashSet::new();
        let mut i = 0;
        while i < list.len() {
            let f = list[i] as usize;
            i += 1;
            for &g in &nb[f] {
                if g as usize >= m.faces.len() {
                    return Err(HOLE_CURVED.into());
                }
                if set.contains(&g) || host.contains(&g) {
                    continue;
                }
                let n = m.face_normal(g as usize);
                if dot(n, r.axis).abs() > 0.9998 {
                    let part = flat(m, &nb, g as usize);
                    let loops = boundary_loops(&part.iter().map(|&f| m.faces[f as usize]).collect::<Vec<_>>());
                    // yüzeyin bütün sınırları eksenin çevresindeyse (taban, basamak) yuvarlak yere aittir
                    if (loops.len() == 1 || rings) && loops.iter().all(|l| coaxial(l)) {
                        list.extend(part.iter().filter(|f| set.insert(**f)));
                    } else {
                        host.extend(part);
                    }
                    continue;
                }
                let t = m.tri(g as usize);
                let c = across([0, 1, 2].map(|k| (t[0][k] + t[1][k] + t[2][k]) / 3.0));
                let thin = len(cross(sub(t[1], t[0]), sub(t[2], t[0]))) < 1e-6;
                let l = len(c);
                if !thin && (l < 1e-6 || dot(cross(r.axis, c), n).abs() > 0.15 * l) {
                    return Err(HOLE_CURVED.into());
                }
                set.insert(g);
                list.push(g);
            }
        }
        Ok((set, host))
    };
    let mut found = grow(true);
    // hiç çevre kalmadıysa parçanın kendisi eş eksenlidir (halka, rondela): yalnız delik kayar
    if found.as_ref().map_or(true, |x| x.1.is_empty()) {
        found = grow(false);
    }
    let (set, _) = found?;
    let verts: HashSet<u32> = set.iter().flat_map(|&f| m.faces[f as usize]).collect();
    let around: Vec<u32> = (0..m.faces.len() as u32).filter(|f| !set.contains(f) && m.faces[*f as usize].iter().any(|v| verts.contains(v))).collect();
    if around.iter().any(|&f| dot(m.face_normal(f as usize), r.axis).abs() < 0.9998 && len(m.face_normal(f as usize)) > 0.5) {
        return Err(HOLE_CURVED.into());
    }
    *m = moved(m, &nb, &verts, &around, by).ok_or(HOLE_STUCK)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::boolean::boolean;
    use crate::ops::imprint::drill;
    use crate::ops::shapes::{cylinder, make, Shape};
    use crate::stats::compute;

    fn block(s: P3, at: P3) -> Mesh {
        let mut m = make(Shape::Box, s, 4).unwrap();
        m.translate(at);
        m
    }
    fn near(m: &Mesh, p: P3) -> usize {
        (0..m.faces.len()).min_by(|&a, &b| crate::ops::refine::dist2(p, m.tri(a)).total_cmp(&crate::ops::refine::dist2(p, m.tri(b)))).unwrap()
    }
    /// (yarıçap, yükseklik) profilinden dönel gövde
    fn lathe(p: &[(f32, f32)], n: u32) -> Mesh {
        let verts = p.iter().flat_map(|&(r, z)| (0..n).map(move |i| { let a = i as f32 / n as f32 * std::f32::consts::TAU; [r * a.cos(), r * a.sin(), z] })).collect();
        let k = (p.len() as u32 - 1) * n;
        let mut f: Vec<[u32; 3]> = (1..n - 1).flat_map(|i| [[0, i + 1, i], [k, k + i, k + i + 1]]).collect();
        for r in 0..p.len() as u32 - 1 {
            for i in 0..n {
                let (a, b) = (r * n + i, r * n + (i + 1) % n);
                f.extend([[a, b, b + n], [a, b + n, a + n]]);
            }
        }
        Mesh::new(verts, f)
    }
    fn at(point: P3, normal: P3) -> Place {
        Place { point, normal }
    }
    #[track_caller]
    fn sound(m: &Mesh, volume: f64) {
        let s = compute(m);
        assert!(s.watertight && s.flipped_edges == 0 && s.non_manifold_edges == 0, "{s:?}");
        assert!(!crosses(m));
        assert!((s.volume as f64 - volume).abs() < volume * 2e-4 + 0.05, "{} ≠ {volume}", s.volume);
    }
    /// 60×40×20 kutu; ortasında 20 geniş, 10 derin, boydan boya yuva; solda Ø6 delik
    fn part() -> Mesh {
        let mut m = boolean(&block([60., 40., 20.], [0.; 3]), &block([20., 50., 20.], [0., 0., 10.]), Kind::Subtract).unwrap();
        drill(&mut m, [-20., 0., 20.], [0., 0., 1.], 6.0, 0.0, 0).unwrap();
        m
    }
    const X: P3 = [1., 0., 0.];
    const NX: P3 = [-1., 0., 0.];
    const UP: P3 = [0., 0., 1.];
    const DOWN: P3 = [0., 0., -1.];

    #[test]
    fn finds_the_opposite_side() {
        let m = part();
        let p = pick(&m, near(&m, [-10., 5., 15.]), [-10., 5., 15.]).unwrap();
        let d: Vec<_> = p.across.iter().map(|b| measure(&m, p.place, *b).unwrap()).collect();
        assert_eq!(d.len(), 2);
        // arkası delik değil dış duvar: 20 mm dolu, önü 20 mm boş
        assert!(d[0].kind == GapKind::Solid && (d[0].distance - 20.0).abs() < 0.01, "{d:?}");
        assert!(d[1].kind == GapKind::Empty && (d[1].distance - 20.0).abs() < 0.01, "{d:?}");
        assert!(pick(&m, near(&m, [-17., 0., 8.]), [-17., 0., 8.]).unwrap().round.is_some_and(|r| r.hole));
        assert!(measure(&m, at([-30., 0., 5.], NX), at([20., 0., 20.], UP)).is_err());
        assert!(measure(&m, at([-28., 0., 20.], UP), at([20., 0., 20.], UP)).is_err(), "aynı düzlem");
    }

    #[test]
    fn changes_one_distance_only() {
        let m = part();
        let v = compute(&m).volume as f64;
        let (l, r) = (at([-10., 5., 15.], X), at([10., 5., 15.], NX));
        for (w, moving) in [(26.0f32, Moving::Second), (12.0, Moving::Second), (5.0, Moving::First), (24.0, Moving::Both)] {
            let mut o = m.clone();
            assert_eq!(set_distance(&mut o, l, r, w, moving).unwrap(), None);
            sound(&o, v - (w as f64 - 20.0) * 400.0);
            assert!(len(sub(o.aabb().size(), [60., 40., 20.])) < 1e-3, "dış ölçü aynı kalır");
            let h = round::find(&o, near(&o, [-17., 0., 8.])).unwrap();
            assert!((h.center[0] + 20.0).abs() < 1e-3 && (h.radius - 3.0).abs() < 1e-3);
        }
        // yuva tabanının altındaki et: 10 → 4; derinlik 10 → 16 aynı şey
        for b in [at([0., 0., 0.], DOWN), at([20., 0., 20.], UP)] {
            let floor = at([0., 0., 10.], UP);
            let mut o = m.clone();
            let d = measure(&o, b, floor).unwrap().distance;
            set_distance(&mut o, b, floor, if b.normal == DOWN { d - 6.0 } else { d + 6.0 }, Moving::Second).unwrap();
            sound(&o, v - 6.0 * 20.0 * 40.0);
        }
        // yalnız sağ kol uzar
        let mut o = m.clone();
        set_distance(&mut o, at([20., 0., 0.], DOWN), at([20., 0., 20.], UP), 31.0, Moving::Second).unwrap();
        sound(&o, v + 11.0 * 20.0 * 40.0);
    }

    #[test]
    fn passes_over_other_features() {
        // yuva sola büyüyüp deliğin içine girer: gövde çıkarılarak yapılır
        let m = part();
        let mut o = m.clone();
        set_distance(&mut o, at([-10., 5., 15.], X), at([10., 5., 15.], NX), 31.0, Moving::First).unwrap();
        let s = compute(&o);
        assert!(s.watertight && s.volume < compute(&m).volume - 3500.0, "{s:?}");
        assert!(len(sub(o.aabb().size(), [60., 40., 20.])) < 1e-3);
    }

    #[test]
    fn rounded_edge_comes_along() {
        // üst kenarı pahlı/yuvarlatılmış silindirik düğme ile eğik yanlı takoz
        let mut knob = lathe(&[(10.0, 0.0), (10.0, 10.0), (9.7, 11.0), (9.0, 11.7), (8.0, 12.0)], 64);
        assert!(!crosses(&knob), "girdi");
        let v = compute(&knob).volume as f64;
        let area = 0.5 * 64.0 * 100.0 * (std::f64::consts::TAU / 64.0).sin();
        set_distance(&mut knob, at([0., 0., 0.], DOWN), at([0., 0., 12.], UP), 17.0, Moving::Second).unwrap();
        sound(&knob, v + 5.0 * area);
        assert!((knob.aabb().size()[2] - 17.0).abs() < 1e-3);
        // yanlar eğik: yüzeyin süpürdüğü yer eklenir ya da çıkarılır
        let wedge = cylinder(10.0, 4.0, 10.0, 64);
        for (h, grows) in [(13.0f32, true), (7.0, false)] {
            let mut o = wedge.clone();
            set_distance(&mut o, at([0., 0., 0.], DOWN), at([0., 0., 10.], UP), h, Moving::Second).unwrap();
            let s = compute(&o);
            assert!(s.watertight && (s.volume > compute(&wedge).volume) == grows, "{s:?}");
        }
    }

    #[test]
    fn moves_a_hole() {
        let mut m = part();
        crate::ops::color::fill(&mut m, [9, 8, 7, 255]);
        let wall = near(&m, [-17., 0., 8.]);
        crate::ops::color::fill_region(&mut m, &[wall], 40.0, [200, 0, 0, 255]).unwrap();
        let v = compute(&m).volume as f64;
        let hole = Place { point: [-17., 0., 8.], normal: NX };
        let edge = at([-30., 0., 5.], NX);
        assert!((measure(&m, edge, hole).unwrap().distance - 10.0).abs() < 1e-3);
        for d in [4.0f32, 7.5, 13.0, 16.5] {
            let mut o = m.clone();
            set_distance(&mut o, edge, hole, d, Moving::Second).unwrap();
            sound(&o, v);
            let r = round::find(&o, near(&o, [-30. + d + 3., 0., 8.])).unwrap();
            assert!((r.center[0] - (d - 30.0)).abs() < 1e-3 && (r.radius - 3.0).abs() < 1e-3);
            assert_eq!(o.face_colors.as_ref().unwrap().len(), o.faces.len());
        }
        // kenara ya da yuvaya taşamaz, model olduğu gibi kalır
        for d in [2.0f32, 18.5, 30.0] {
            let mut o = m.clone();
            assert!(set_distance(&mut o, edge, hole, d, Moving::Second).is_err(), "{d}");
            assert_eq!(o.vertices, m.vertices);
        }
        // iki delik arası; havşalı olan havşasıyla gelir
        drill(&mut m, [20., 0., 20.], [0., 0., 1.], 10.0, 4.0, 0).unwrap();
        drill(&mut m, [20., 0., 16.], [0., 0., 1.], 5.0, 0.0, 0).unwrap();
        let v = compute(&m).volume as f64;
        let other = Place { point: [22.5, 0., 8.], normal: NX };
        let g = measure(&m, hole, other).unwrap();
        assert!((g.distance - 40.0).abs() < 1e-3, "{g:?} {:?}", round::find(&m, near(&m, other.point)));
        set_distance(&mut m, hole, other, 37.0, Moving::Second).unwrap();
        sound(&m, v);
        let r = round::find(&m, near(&m, [22., 0., 18.])).unwrap();
        assert!((r.radius - 5.0).abs() < 1e-3 && (r.center[0] - 17.0).abs() < 1e-3, "{r:?}");
        // düz yüzde duran mil; ortası delik rondela
        let mut boss = cylinder(5.0, 5.0, 8.0, 48);
        boss.translate([0., 0., 9.5]);
        let mut p = boolean(&block([60., 40., 10.], [0.; 3]), &boss, Kind::Union).unwrap();
        let v = compute(&p).volume as f64;
        set_distance(&mut p, at([-30., 0., 5.], NX), at([5., 0., 14.], X), 42.0, Moving::Second).unwrap();
        sound(&p, v);
        let mut w = cylinder(20.0, 20.0, 5.0, 64);
        drill(&mut w, [0., 0., 5.], [0., 0., 1.], 8.0, 0.0, 0).unwrap();
        assert!(measure(&w, at([4., 0., 2.], NX), at([20., 0., 2.], X)).is_err(), "aynı eksen");
    }

    /// Gerçek model: rastgele yüzlerde ölçü değiştirir. `DIM_FILE=<tam yol> cargo test --profile fast-release -p mesh-core --lib dim_file -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn dim_file() {
        let m = crate::io::load(std::path::Path::new(&std::env::var("DIM_FILE").unwrap())).unwrap();
        let closed = compute(&m).watertight;
        println!("{} yüz, kapalı {closed}", m.faces.len());
        let start = std::time::Instant::now();
        let (mut ok, mut bad, mut err) = (0, 0, 0);
        for f in (0..m.faces.len()).step_by((m.faces.len() / 60).max(1)) {
            if start.elapsed().as_secs() > 45 {
                break;
            }
            let t = m.tri(f);
            let c = [0, 1, 2].map(|k| (t[0][k] + t[1][k] + t[2][k]) / 3.0);
            let Some(p) = pick(&m, f, c) else { continue };
            for b in &p.across {
                let Ok(g) = measure(&m, p.place, *b) else { continue };
                for k in [0.8f32, 1.25] {
                    let t = std::time::Instant::now();
                    let mut o = m.clone();
                    match set_distance(&mut o, p.place, *b, g.distance * k, Moving::First) {
                        Ok(h) => {
                            let s = compute(&o);
                            let good = s.watertight || !closed;
                            println!("{:?} {:.2} → {:.2}: {} {h:?} hacim {:+.1} {:?}", g.kind, g.distance, g.distance * k, if good { "tamam".into() } else { format!("BOZUK {s:?}") }, s.volume - compute(&m).volume, t.elapsed());
                            if good { ok += 1 } else { bad += 1 }
                        }
                        Err(e) => {
                            println!("{:?} {:.2} → {:.2}: {e}", g.kind, g.distance, g.distance * k);
                            err += 1;
                        }
                    }
                }
            }
        }
        println!("tamam {ok}, bozuk {bad}, olmadı {err}");
    }
}
