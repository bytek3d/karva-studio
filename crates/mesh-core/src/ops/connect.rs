//! Kesilen parçalara bağlantı elemanı: pin, ayrı pin, tırnaklı geçme, vida.
//! Kesme düzlemi +Z'ye bakacak şekilde çevrilmiş modelde çalışır; "alt" parça pini/vida yuvasını,
//! "üst" parça deliği/vida başını taşır (`flip` ile yer değiştirirler).

use super::cut::{cut, side_by_side_up, Keep};
use super::imprint::{circle, face_color, imprint, patches, remove_faces, segments, xy, Patch, Weave};
use super::transform::align;
use super::triangulate::{point_in_poly, P2};
use super::{append, boundary_loops};
use crate::mesh::{cross, len, sub, Mesh, DEFAULT_COLOR};
use serde::{Deserialize, Serialize};
use std::f64::consts::PI;

#[derive(Serialize, Debug, Clone, Copy, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub enum Kind {
    /// alt parçaya bitişik pin, üstte deliği
    Pin,
    /// iki parçada delik, pin ayrı parça
    Dowel,
    /// yarıklı ve tırnaklı pin: takınca oturur
    Snap,
    /// metrik vida: üstte baş yuvası ve geçiş deliği, altta tutucu
    Screw,
}

#[derive(Serialize, Debug, Clone, Copy, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub enum Shape {
    Circle,
    Square,
    Hex,
    Triangle,
    /// uzun yuvarlak uçlu dil (boy = 3 × genişlik)
    Tongue,
}

#[derive(Serialize, Debug, Clone, Copy, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub enum Hold {
    /// vida plastiğe diş açar
    Tap,
    /// ısıyla gömülen pirinç insert
    Insert,
    /// altıgen somun yuvası
    Nut,
}

#[derive(Serialize, Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Connectors {
    pub kind: Kind,
    pub shape: Shape,
    /// mm; vidada anma çapı (M3 = 3)
    pub size: f32,
    /// her parçaya giren boy (mm); vidada alt parçadaki delik derinliği
    pub depth: f32,
    /// her yandaki boşluk (mm)
    pub gap: f32,
    /// derece
    pub angle: f32,
    pub hold: Hold,
    /// vida başının altında kalan et (mm); 0 ise baş yüzeyin hemen altında. Kalın parçada baş yuvası derinleşir.
    pub grip: f32,
    pub flip: bool,
    pub points: Vec<[f32; 3]>,
}

/// Bağlantının dış yüzeye ve diğer bağlantılara en az uzaklığı
const WALL: f64 = 0.4;
/// Vida başının altında kalacak en az et
const HEAD_FLOOR: f64 = 1.2;

/// M ölçüsü, geçiş deliği, baş çapı, baş boyu, plastikte diş çapı, insert deliği, insert boyu, somun anahtar ağzı, somun boyu
const SCREWS: [[f64; 9]; 7] = [
    [2.0, 2.4, 3.8, 2.0, 1.7, 3.2, 4.0, 4.0, 1.6],
    [2.5, 2.9, 4.5, 2.5, 2.1, 3.6, 5.0, 5.0, 2.0],
    [3.0, 3.4, 5.5, 3.0, 2.6, 4.0, 6.0, 5.5, 2.4],
    [4.0, 4.5, 7.0, 4.0, 3.5, 5.6, 8.0, 7.0, 3.2],
    [5.0, 5.5, 8.5, 5.0, 4.4, 6.4, 9.5, 8.0, 4.7],
    [6.0, 6.6, 10.0, 6.0, 5.2, 8.0, 12.7, 10.0, 5.2],
    [8.0, 9.0, 13.0, 8.0, 7.0, 9.7, 12.7, 13.0, 6.8],
];

/// Kesit izinin bir halkası: düzlemden yükseklik (üst parçaya doğru +) ve noktalar
type Rings = Vec<(f64, Vec<P2>)>;

impl Connectors {
    fn check(&self) -> Result<(), String> {
        let ok = |x: f32, lo: f32, hi: f32| x.is_finite() && x >= lo && x <= hi;
        if !(ok(self.size, 0.5, 500.0) && ok(self.depth, 0.5, 500.0) && ok(self.gap, 0.0, 5.0) && ok(self.grip, 0.0, 500.0) && self.angle.is_finite()) {
            return Err("Geçersiz bağlantı ölçüsü".into());
        }
        Ok(())
    }

    fn screw(&self) -> &'static [f64; 9] {
        SCREWS.iter().min_by(|a, b| (a[0] - self.size as f64).abs().total_cmp(&(b[0] - self.size as f64).abs())).unwrap()
    }

    /// Şekil, her yandan `dr` kadar büyütülmüş
    fn outline(&self, c: P2, dr: f64) -> Vec<P2> {
        let r = self.size as f64 / 2.0 + dr;
        let a0 = (self.angle as f64).to_radians();
        let shape = if matches!(self.kind, Kind::Snap | Kind::Screw) { Shape::Circle } else { self.shape };
        let poly = |n: usize, inner: f64, turn: f64| -> Vec<P2> {
            let big = inner / (PI / n as f64).cos();
            (0..n).map(|i| a0 + turn + 2.0 * PI * i as f64 / n as f64).map(|a| [c[0] + big * a.cos(), c[1] + big * a.sin()]).collect()
        };
        match shape {
            Shape::Circle => circle(c, r, segments(self.size as f64 / 2.0)),
            Shape::Square => poly(4, r, PI / 4.0),
            Shape::Hex => poly(6, r, 0.0),
            // boyut üçgenin yüksekliği
            Shape::Triangle => poly(3, self.size as f64 / 3.0 + dr, PI / 2.0),
            Shape::Tongue => {
                let n = segments(self.size as f64 / 2.0) / 2;
                let half = self.size as f64;
                (0..=n)
                    .map(|i| (half, -PI / 2.0 + PI * i as f64 / n as f64))
                    .chain((0..=n).map(|i| (-half, PI / 2.0 + PI * i as f64 / n as f64)))
                    .map(|(x, a)| [x + r * a.cos(), r * a.sin()])
                    .map(|p| [c[0] + p[0] * a0.cos() - p[1] * a0.sin(), c[1] + p[0] * a0.sin() + p[1] * a0.cos()])
                    .collect()
            }
        }
    }

    /// Tırnağın deliğin ağzına göre taşması
    fn barb(&self) -> f64 {
        (self.size as f64 * 0.04).clamp(0.2, 0.5)
    }

    /// Yarıklı pinin iki dilinden biri (CCW) ve merkezi
    fn lobe(&self, c: P2, dr: f64, right: bool) -> (Vec<P2>, P2) {
        let r = self.size as f64 / 2.0 + dr;
        let half = (self.size as f64 * 0.09).max(0.4);
        let a0 = (self.angle as f64).to_radians() + if right { 0.0 } else { PI };
        let lim = (half / r).acos();
        let n = 24;
        let turn = |x: f64, y: f64| [c[0] + x * a0.cos() - y * a0.sin(), c[1] + x * a0.sin() + y * a0.cos()];
        let p = (0..=n).map(|i| -lim + 2.0 * lim * i as f64 / n as f64).map(|a| turn(r * a.cos(), r * a.sin())).collect();
        (p, turn((half + self.size as f64 / 2.0) / 2.0, 0.0))
    }

    /// En dıştaki iz (duvar kalınlığı denetimi ve önizleme)
    fn footprint(&self, c: P2) -> Vec<P2> {
        match self.kind {
            Kind::Screw => {
                let s = self.screw();
                let r = match self.hold {
                    Hold::Tap => s[1] / 2.0,
                    Hold::Insert => s[5] / 2.0,
                    Hold::Nut => (s[7] / 2.0 + self.gap as f64) / (PI / 6.0).cos(),
                };
                circle(c, r.max(s[1] / 2.0), 32)
            }
            Kind::Snap => self.outline(c, 2.0 * self.gap as f64 + self.barb()),
            _ => self.outline(c, self.gap as f64),
        }
    }

    /// Alt ve üst parçada düzlemden uzanan derinlikler
    fn reach(&self) -> (f64, f64) {
        let d = (self.depth + self.gap) as f64;
        match self.kind {
            Kind::Pin | Kind::Snap => (0.2, d),
            Kind::Dowel => (d, d),
            Kind::Screw => (self.screw_depth(), 0.0),
        }
    }

    /// Vida başının oturduğu yer (düzlemden); `top`: üstündeki yüzeyin en alçak yeri
    fn seat(&self, top: f64) -> Option<f64> {
        let s = top - self.screw()[3];
        let s = if self.grip > 0.0 { s.min((self.grip as f64).max(HEAD_FLOOR)) } else { s };
        (s >= HEAD_FLOOR - 1e-6).then_some(s)
    }

    fn screw_depth(&self) -> f64 {
        let s = self.screw();
        match self.hold {
            Hold::Tap => self.depth as f64,
            Hold::Insert => (self.depth as f64).max(s[6] + 0.5),
            Hold::Nut => (self.depth as f64).max(s[8] + 1.0),
        }
    }

    /// Pinin düzlemden `up` yönündeki halkaları (ucu pahlı)
    fn pin_rings(&self, c: P2) -> Rings {
        let d = self.depth as f64;
        let ch = (self.size as f64 * 0.1).min(d * 0.25);
        vec![(0.0, self.outline(c, 0.0)), (d - ch, self.outline(c, 0.0)), (d, self.outline(c, -ch))]
    }
}

/// Kapaktaki izin yerine halkalardan geçen duvar ve son kapak örer. `lower`: alt parça (yüzü yukarı).
fn feature(m: &mut Mesh, z: f64, c: P2, rings: &Rings, lower: bool) -> Option<()> {
    let tol = 2e-3;
    let inside = imprint(m, &rings[0].1, |t| t.iter().all(|v| (v[2] as f64 - z).abs() < tol));
    let [p] = <[Patch; 1]>::try_from(patches(m, &inside, c)?).ok()?;
    let color = face_color(m, p.faces[0]);
    remove_faces(m, p.faces.iter().copied());
    let mut w = Weave { m, center: c, rev: !lower, color };
    let mut last = p.rim;
    for (h, pts) in &rings[1..] {
        let r = w.ring(pts, z + h);
        w.wall(&last, &r);
        last = r;
    }
    w.cap(&last);
    Some(())
}

/// Üst parçada vida deliği: kesitten baş yuvasına, oradan dış yüzeye
fn screw_head(m: &mut Mesh, z: f64, c: P2, k: &Connectors) -> Option<()> {
    let s = k.screw();
    let (r, big) = (s[1] / 2.0, s[2] / 2.0 + (k.gap as f64).max(0.1));
    let head = circle(c, big, segments(big));
    let inside = imprint(m, &head, |t| t.iter().any(|v| v[2] as f64 > z + 2e-3));
    let [top] = <[Patch; 1]>::try_from(patches(m, &inside, c)?).ok()?;
    if !top.up {
        return None;
    }
    let seat = z + k.seat(top.zmin - z)?;
    let color = face_color(m, top.faces[0]);
    remove_faces(m, top.faces.iter().copied());
    let hole = circle(c, r, segments(r));
    let inside = imprint(m, &hole, |t| t.iter().all(|v| (v[2] as f64 - z).abs() < 2e-3));
    let [cap] = <[Patch; 1]>::try_from(patches(m, &inside, c)?).ok()?;
    remove_faces(m, cap.faces.iter().copied());
    let mut w = Weave { m, center: c, rev: true, color };
    let (a, b) = (w.ring(&hole, seat), w.ring(&head, seat));
    w.wall(&cap.rim, &a);
    w.wall(&a, &b);
    w.wall(&b, &top.rim);
    Some(())
}

/// Bağlantıları iki parçaya işler; ayrı pinler (varsa) döner
fn apply(lower: &mut Mesh, upper: &mut Mesh, k: &Connectors, pts: &[P2]) -> Option<Vec<Mesh>> {
    let (zl, zu) = (lower.aabb().max[2] as f64, upper.aabb().min[2] as f64);
    let gap = k.gap as f64;
    let hole = |c: P2, sign: f64| -> Rings {
        let d = (k.depth as f64 + gap) * sign;
        vec![(0.0, k.outline(c, gap)), (d, k.outline(c, gap))]
    };
    let mut pins = Vec::new();
    for &c in pts {
        match k.kind {
            Kind::Pin => {
                feature(lower, zl, c, &k.pin_rings(c), true)?;
                feature(upper, zu, c, &hole(c, 1.0), false)?;
            }
            Kind::Dowel => {
                feature(lower, zl, c, &hole(c, -1.0), true)?;
                feature(upper, zu, c, &hole(c, 1.0), false)?;
                let l = 2.0 * k.depth as f64;
                let ch = (k.size as f64 * 0.1).min(l * 0.12);
                let mut p = Mesh::default();
                let mut w = Weave { m: &mut p, center: [0.0; 2], rev: true, color: DEFAULT_COLOR };
                let rings = [(0.0, -ch), (ch, 0.0), (l - ch, 0.0), (l, -ch)].map(|(h, dr)| w.ring(&k.outline([0.0; 2], dr), h));
                w.cap(&rings[0]);
                w.rev = false;
                for r in rings.windows(2) {
                    w.wall(&r[0], &r[1]);
                }
                w.cap(&rings[3]);
                pins.push(p);
            }
            Kind::Snap => {
                let (d, b) = (k.depth as f64, k.barb());
                // tırnak deliğin ağzından `barb` kadar taşar; delikte karşılığı olan oluğa oturur
                let prof = [(0.0, 0.0), (0.5 * d, 0.0), (0.68 * d, gap + b), (0.76 * d, gap + b), (d, -b)];
                for right in [true, false] {
                    let rings = prof.iter().map(|&(h, dr)| (h, k.lobe(c, dr, right).0)).collect();
                    feature(lower, zl, k.lobe(c, 0.0, right).1, &rings, true)?;
                }
                let prof = [(0.0, gap), (0.48 * d, gap), (0.66 * d, 2.0 * gap + b), (0.8 * d, 2.0 * gap + b), (0.98 * d, gap), (d + gap, gap)];
                feature(upper, zu, c, &prof.iter().map(|&(h, dr)| (h, k.outline(c, dr))).collect(), false)?;
            }
            Kind::Screw => {
                let s = k.screw();
                screw_head(upper, zu, c, k)?;
                let d = -k.screw_depth();
                let round = |r: f64| circle(c, r, segments(r));
                let clear = round(s[1] / 2.0);
                let rings = match k.hold {
                    Hold::Tap => vec![(0.0, round(s[4] / 2.0)), (d, round(s[4] / 2.0))],
                    Hold::Insert => {
                        let r = round(s[5] / 2.0);
                        let bed = -(s[6] + 0.2);
                        vec![(0.0, r.clone()), (bed, r), (bed, clear.clone()), (d.min(bed - 0.2), clear)]
                    }
                    Hold::Nut => {
                        let r = circle(c, (s[7] / 2.0 + gap) / (PI / 6.0).cos(), 6);
                        let bed = -(s[8] + gap);
                        vec![(0.0, r.clone()), (bed, r), (bed, clear.clone()), (d.min(bed - 0.2), clear)]
                    }
                };
                feature(lower, zl, c, &rings, true)?;
            }
        }
    }
    Some(pins)
}

fn seg_dist(a: P2, b: P2, c: P2, d: P2) -> f64 {
    let o = |p: P2, q: P2, r: P2| (q[0] - p[0]) * (r[1] - p[1]) - (q[1] - p[1]) * (r[0] - p[0]);
    if o(a, b, c) * o(a, b, d) < 0.0 && o(c, d, a) * o(c, d, b) < 0.0 {
        return 0.0;
    }
    let pd = |p: P2, a: P2, b: P2| {
        let e = [b[0] - a[0], b[1] - a[1]];
        let u = (((p[0] - a[0]) * e[0] + (p[1] - a[1]) * e[1]) / (e[0] * e[0] + e[1] * e[1]).max(1e-20)).clamp(0.0, 1.0);
        (p[0] - a[0] - e[0] * u).hypot(p[1] - a[1] - e[1] * u)
    };
    pd(a, c, d).min(pd(b, c, d)).min(pd(c, a, b)).min(pd(d, a, b))
}

/// İki çokgen arası uzaklık (iç içeyse 0). Biri tek kenara inmiş (dik üçgen) olabilir.
fn poly_dist(a: &[P2], b: &[P2]) -> f64 {
    if point_in_poly(a[0], b) || point_in_poly(b[0], a) {
        return 0.0;
    }
    let mut d = f64::MAX;
    for i in 0..a.len() {
        for j in 0..b.len() {
            d = d.min(seg_dist(a[i], a[(i + 1) % a.len()], b[j], b[(j + 1) % b.len()]));
        }
    }
    d
}

/// Üçgenin z ∈ [lo, hi] dilimindeki parçasının izdüşümü
fn slab(t: [[f32; 3]; 3], lo: f64, hi: f64) -> Vec<P2> {
    let mut p: Vec<[f64; 3]> = t.iter().map(|v| v.map(|x| x as f64)).collect();
    for (z, s) in [(lo, 1.0), (hi, -1.0)] {
        let mut o = Vec::with_capacity(5);
        for i in 0..p.len() {
            let (a, b) = (p[i], p[(i + 1) % p.len()]);
            let (da, db) = ((a[2] - z) * s, (b[2] - z) * s);
            if da >= 0.0 {
                o.push(a);
            }
            if (da > 0.0 && db < 0.0) || (da < 0.0 && db > 0.0) {
                let u = da / (da - db);
                o.push([0, 1, 2].map(|k| a[k] + (b[k] - a[k]) * u));
            }
        }
        p = o;
    }
    p.into_iter().map(|v| [v[0], v[1]]).collect()
}

/// Bir noktanın bağlantıya uygun olup olmadığını söyler
struct Fit<'a> {
    k: &'a Connectors,
    /// düzlem çevresinde, bağlantının uzandığı dilimdeki dış yüzey parçaları
    walls: Vec<(Vec<P2>, [P2; 2])>,
    /// vida başı için düzlemin üstündeki yüzeyler
    above: Vec<([[f32; 3]; 3], [P2; 2])>,
    cap: Vec<[P2; 3]>,
    rim: Vec<[P2; 2]>,
    z: f64,
}

fn bounds(p: &[P2]) -> [P2; 2] {
    p.iter().fold([[f64::MAX; 2], [f64::MIN; 2]], |[l, h], q| [[l[0].min(q[0]), l[1].min(q[1])], [h[0].max(q[0]), h[1].max(q[1])]])
}

fn apart(a: &[P2; 2], b: &[P2; 2], d: f64) -> bool {
    (0..2).any(|i| a[0][i] > b[1][i] + d || b[0][i] > a[1][i] + d)
}

impl<'a> Fit<'a> {
    fn new(m: &Mesh, lower: &Mesh, k: &'a Connectors) -> Self {
        let z = lower.aabb().max[2];
        let cap_f: Vec<[u32; 3]> = lower.faces.iter().copied().filter(|f| f.iter().all(|&v| (lower.vertices[v as usize][2] - z).abs() < 1e-4)).collect();
        let p = |i: u32| xy(lower.vertices[i as usize]);
        let rim = boundary_loops(&cap_f).iter().flat_map(|l| (0..l.len()).map(|i| [p(l[i]), p(l[(i + 1) % l.len()])]).collect::<Vec<_>>()).collect();
        let z = z as f64;
        let (dn, up) = k.reach();
        let (lo, hi) = (z - dn - WALL, z + if up > 0.0 { up + WALL } else { 0.2 });
        let (mut walls, mut above) = (Vec::new(), Vec::new());
        for f in 0..m.faces.len() {
            let t = m.tri(f);
            let zr = t.iter().fold((f64::MAX, f64::MIN), |a, v| (a.0.min(v[2] as f64), a.1.max(v[2] as f64)));
            if zr.1 >= lo && zr.0 <= hi {
                let q = slab(t, lo, hi);
                if q.len() >= 2 {
                    let b = bounds(&q);
                    walls.push((q, b));
                }
            }
            if k.kind == Kind::Screw && zr.1 > z {
                above.push((t, bounds(&t.map(xy))));
            }
        }
        Fit { k, walls, above, cap: cap_f.iter().map(|f| f.map(p)).collect(), rim, z }
    }

    fn on_cap(&self, c: P2) -> bool {
        self.cap.iter().any(|t| (0..3).all(|i| (t[(i + 1) % 3][0] - t[i][0]) * (c[1] - t[i][1]) - (t[(i + 1) % 3][1] - t[i][1]) * (c[0] - t[i][0]) >= -1e-9))
    }

    fn rim_dist(&self, c: P2) -> f64 {
        self.rim.iter().map(|s| seg_dist(c, c, s[0], s[1])).fold(f64::MAX, f64::min)
    }

    fn ok(&self, c: P2) -> bool {
        self.fits(c).is_some()
    }

    /// Sığıyorsa gereken vida boyu (vida değilse 0)
    fn fits(&self, c: P2) -> Option<f64> {
        let foot = self.k.footprint(c);
        let fb = bounds(&foot);
        if !self.on_cap(c) || self.walls.iter().any(|(q, b)| !apart(b, &fb, WALL) && poly_dist(q, &foot) < WALL) {
            return None;
        }
        if self.k.kind != Kind::Screw {
            return Some(0.0);
        }
        // vida: baş sütununun üstünde yalnız tek ve yukarı bakan bir yüzey olmalı
        let s = self.k.screw();
        let head = circle(c, s[2] / 2.0 + (self.k.gap as f64).max(0.1) + WALL, 32);
        let hb = bounds(&head);
        let mut low = f64::MAX;
        for (t, b) in &self.above {
            if apart(b, &hb, 0.0) {
                continue;
            }
            let q = slab(*t, self.z, f64::MAX);
            if q.len() < 2 || poly_dist(&q, &head) > 0.0 {
                continue;
            }
            let n = cross(sub(t[1], t[0]), sub(t[2], t[0]));
            if n[2] <= 0.05 * len(n) {
                return None;
            }
            low = t.iter().fold(low, |a, v| a.min(v[2] as f64));
        }
        // `low` hiç bulunmadıysa üstte yüzey yok
        let seat = (low < f64::MAX).then(|| self.k.seat(low - self.z))??;
        Some(seat + self.k.screw_depth())
    }

    /// Kesite yayılmış en çok `n` uygun yer ve kesitin en geniş yerindeki yarıçap
    fn auto(&self, n: usize) -> (Vec<P2>, f64) {
        let b = bounds(&self.rim.iter().flatten().copied().collect::<Vec<_>>());
        let size = [b[1][0] - b[0][0], b[1][1] - b[0][1]];
        let step = (size[0].max(size[1]) / 60.0).max(1e-3);
        let mut cand: Vec<(P2, f64)> = Vec::new();
        for i in 0..=(size[0] / step) as usize {
            for j in 0..=(size[1] / step) as usize {
                // ortadan başlayan ızgara: simetrik parçada yerler de simetrik olur
                let off = |k: usize, s: f64| (k as f64 - ((s / step) as usize) as f64 / 2.0) * step + s / 2.0;
                let c = [b[0][0] + off(i, size[0]), b[0][1] + off(j, size[1])];
                if self.on_cap(c) {
                    cand.push((c, self.rim_dist(c)));
                }
            }
        }
        let widest = cand.iter().fold(0.0f64, |a, c| a.max(c.1));
        cand.retain(|c| c.1 >= widest * 0.5);
        let foot = self.k.footprint([0.0; 2]);
        let far = 2.0 * foot.iter().fold(0.0f64, |a, p| a.max(p[0].hypot(p[1]))) + WALL;
        let d = |a: P2, b: P2| (a[0] - b[0]).hypot(a[1] - b[1]);
        let mid = cand.iter().fold([0.0; 2], |s, c| [s[0] + c.0[0] / cand.len() as f64, s[1] + c.0[1] / cand.len() as f64]);
        let mut out: Vec<P2> = Vec::new();
        while out.len() < n {
            let score = |c: &(P2, f64)| match out.len() {
                0 if n == 1 => c.1 - 1e-3 * d(c.0, mid),
                0 => d(c.0, mid),
                _ => out.iter().map(|&o| d(o, c.0)).fold(f64::MAX, f64::min),
            };
            let Some(i) = (0..cand.len()).max_by(|&a, &b| score(&cand[a]).total_cmp(&score(&cand[b]))) else { break };
            if !out.is_empty() && score(&cand[i]) < far {
                break;
            }
            let c = cand.swap_remove(i).0;
            if self.ok(c) {
                out.push(c);
            }
        }
        (out, widest)
    }
}

/// Kesme düzlemini +Z'ye çeviren dönüş, tersi ve yeni konum
struct Frame {
    r: [[f32; 3]; 3],
    back: [[f32; 3]; 3],
    n: [f32; 3],
    d: f32,
}

impl Frame {
    fn new(normal: [f32; 3], offset: f32, flip: bool) -> Result<Self, String> {
        let l = len(normal) * if flip { -1.0 } else { 1.0 };
        if !l.is_finite() || l.abs() < 1e-6 || !offset.is_finite() {
            return Err("Geçersiz kesme düzlemi".into());
        }
        let n = normal.map(|x| x / l);
        let r = align(n, [0., 0., 1.]);
        Ok(Frame { r, back: [0, 1, 2].map(|i| [r[0][i], r[1][i], r[2][i]]), n, d: offset / l })
    }
    fn to(&self, p: [f32; 3]) -> P2 {
        [0, 1].map(|i| (0..3).map(|k| self.r[i][k] as f64 * p[k] as f64).sum())
    }
    fn from(&self, p: P2, z: f64) -> [f32; 3] {
        let q = [p[0], p[1], z];
        [0, 1, 2].map(|i| (0..3).map(|k| self.back[i][k] as f64 * q[k]).sum::<f64>() as f32)
    }
}

/// Kesmeden önceki önizleme
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Plan {
    pub points: Vec<[f32; 3]>,
    /// nokta başına: sığıyor mu
    pub ok: Vec<bool>,
    /// nokta başına düzlem üstündeki iz
    pub outlines: Vec<Vec<[f32; 3]>>,
    /// kesit yüzü (üçgen köşeleri art arda)
    pub section: Vec<[f32; 3]>,
    /// kesitin en geniş yerindeki yarıçap (mm)
    pub widest: f32,
    /// kullanılabilecek en uzun vida (mm); vida değilse 0
    pub screw_length: f32,
}

/// Bağlantı yerlerini denetler; `auto` verilirse yerleri kendisi seçer.
pub fn plan(m: &Mesh, normal: [f32; 3], offset: f32, k: &Connectors, auto: Option<usize>) -> Result<Plan, String> {
    k.check()?;
    let f = Frame::new(normal, offset, k.flip)?;
    let mut t = m.clone();
    t.transform(f.r, [0.0; 3]);
    let lower = cut(&t, 2, f.d, Keep::Below)?;
    let fit = Fit::new(&t, &lower, k);
    let (found, widest) = fit.auto(auto.unwrap_or(0).min(50));
    let pts = if auto.is_some() { found } else { k.points.iter().map(|&p| f.to(p)).collect() };
    let foot: Vec<Vec<P2>> = pts.iter().map(|&c| k.footprint(c)).collect();
    let ok = (0..pts.len()).map(|i| (0..i).all(|j| poly_dist(&foot[i], &foot[j]) >= WALL) && fit.ok(pts[i])).collect();
    Ok(Plan {
        points: pts.iter().map(|&p| f.from(p, fit.z)).collect(),
        ok,
        outlines: foot.iter().map(|l| l.iter().map(|&p| f.from(p, fit.z)).collect()).collect(),
        section: fit.cap.iter().flatten().map(|&p| f.from(p, fit.z)).collect(),
        widest: widest as f32,
        screw_length: pts.iter().filter_map(|&p| fit.fits(p)).fold(f64::MAX, f64::min).clamp(0.0, 1e4) as f32,
    })
}

/// Bağlantılı kesme; parçalar yerinde kalır. Dönen: düzlemin altı, üstü ve ayrı pinler
pub fn cut_parts(m: &Mesh, normal: [f32; 3], offset: f32, k: &Connectors) -> Result<(Mesh, Mesh, Vec<Mesh>), String> {
    k.check()?;
    let f = Frame::new(normal, offset, k.flip)?;
    let mut t = m.clone();
    t.transform(f.r, [0.0; 3]);
    let mut lower = cut(&t, 2, f.d, Keep::Below)?;
    let mut upper = cut(&t, 2, f.d, Keep::Above)?;
    let pts: Vec<P2> = k.points.iter().map(|&p| f.to(p)).collect();
    let foot: Vec<Vec<P2>> = pts.iter().map(|&c| k.footprint(c)).collect();
    let fit = Fit::new(&t, &lower, k);
    let bad = "Bağlantı kesite sığmıyor. Küçültün ya da yerini değiştirin.";
    if (0..pts.len()).any(|i| !fit.ok(pts[i]) || (0..i).any(|j| poly_dist(&foot[i], &foot[j]) < WALL)) {
        return Err(bad.into());
    }
    let pins = apply(&mut lower, &mut upper, k, &pts).ok_or(bad)?;
    for p in [&mut lower, &mut upper] {
        p.compact();
        p.transform(f.back, [0.0; 3]);
    }
    Ok(if k.flip { (upper, lower, pins) } else { (lower, upper, pins) })
}

/// Bağlantılı kesme
pub fn cut_with(m: &Mesh, normal: [f32; 3], offset: f32, keep: Keep, k: &Connectors) -> Result<Mesh, String> {
    let (a, b, pins) = cut_parts(m, normal, offset, k)?;
    let (parts, f) = ((a, b), Frame::new(normal, offset, k.flip)?);
    // pin yukarı baksın: destek istemez
    let pin_up = matches!(k.kind, Kind::Pin | Kind::Snap);
    let mut out = match keep {
        Keep::Below => return Ok(parts.0),
        Keep::Above => return Ok(parts.1),
        Keep::Both => side_by_side_up(parts.0, parts.1, if k.flip { f.n.map(|x| -x) } else { f.n }, (pin_up && !k.flip, pin_up && k.flip)),
    };
    for (i, mut p) in pins.into_iter().enumerate() {
        let (b, s) = (out.aabb(), p.aabb());
        if i == 0 {
            p.translate([b.min[0] - s.min[0], b.min[1] - 5.0 - s.max[1], -s.min[2]]);
        } else {
            // öncekinin yanına
            let prev = out.vertices[out.vertices.len() - p.vertices.len()..].iter().fold((f32::MIN, f32::MIN), |a, v| (a.0.max(v[0]), a.1.max(v[1])));
            p.translate([prev.0 + 3.0 - s.min[0], prev.1 - s.max[1], -s.min[2]]);
        }
        append(&mut out, &p);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::io::tests::cube;
    use crate::stats::compute;

    fn block() -> Mesh {
        let mut m = cube();
        crate::ops::transform::scale(&mut m, [60., 30., 40.]).unwrap();
        m
    }

    fn conn(kind: Kind) -> Connectors {
        Connectors { kind, shape: Shape::Circle, size: 6.0, depth: 6.0, gap: 0.15, angle: 20.0, hold: Hold::Tap, grip: 0.0, flip: false, points: vec![] }
    }

    #[test]
    fn all_kinds_closed() {
        let m = block();
        let v = compute(&m).volume as f64;
        let c = m.aabb().center();
        let dot = |a: [f32; 3], b: [f32; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
        let mut all = Vec::new();
        for shape in [Shape::Circle, Shape::Square, Shape::Hex, Shape::Triangle, Shape::Tongue] {
            for kind in [Kind::Pin, Kind::Dowel] {
                all.push(Connectors { shape, ..conn(kind) });
            }
        }
        all.push(conn(Kind::Snap));
        for hold in [Hold::Tap, Hold::Insert, Hold::Nut] {
            all.push(Connectors { hold, size: 3.0, depth: 9.0, ..conn(Kind::Screw) });
            all.push(Connectors { hold, size: 4.0, depth: 9.0, grip: 5.0, ..conn(Kind::Screw) });
        }
        for k in all {
            for n in [[0., 0., 1.], [1., 0., 0.], [0.2, 0.1, 0.97f32]] {
                for flip in [false, true] {
                    let mut k = Connectors { flip, ..k.clone() };
                    let what = format!("{:?} {:?} {:?} {} {n:?} {flip}", k.kind, k.shape, k.hold, k.grip);
                    let p = plan(&m, n, dot(n, c), &k, Some(2)).unwrap();
                    // eğik düzlemde vida başı kenara taşabilir ama dik düzlemde hepsi sığmalı
                    assert_eq!(p.points.len(), 2, "{what}");
                    assert!(p.ok.iter().all(|x| *x), "{what}");
                    k.points = p.points;
                    let r = cut_with(&m, n, dot(n, c), Keep::Both, &k).unwrap();
                    let s = compute(&r);
                    assert!(s.watertight && s.flipped_edges == 0, "{what} {s:?}");
                    assert_eq!(s.shells, if k.kind == Kind::Dowel { 4 } else { 2 }, "{what}");
                    assert!(r.aabb().min[2].abs() < 1e-2, "{what}");
                    let d = s.volume as f64 - v;
                    // pin eklenir, biraz büyük deliği çıkarılır; vidada yalnız malzeme eksilir
                    let ok = if k.kind == Kind::Screw { (-3500.0..-60.0).contains(&d) } else { (if k.shape == Shape::Tongue { -260.0 } else { -160.0 }..0.0).contains(&d) };
                    assert!(ok, "{what} {d}");
                }
            }
        }
    }

    #[test]
    fn colored_models() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../samples/torus_renkli.ply");
        let Ok(torus) = crate::io::load(std::path::Path::new(path)) else { return };
        let mut faces = block();
        faces.face_colors = Some((0..12).map(|i| [i * 20, 0, 0, 255]).collect());
        for m in [torus, faces] {
            for kind in [Kind::Pin, Kind::Dowel, Kind::Snap, Kind::Screw] {
                let mut k = Connectors { size: 3.0, depth: 5.0, ..conn(kind) };
                let z = m.aabb().center()[2];
                k.points = plan(&m, [0., 0., 1.], z, &k, Some(3)).unwrap().points;
                assert_eq!(k.points.len(), 3, "{kind:?}");
                let r = cut_with(&m, [0., 0., 1.], z, Keep::Both, &k).unwrap();
                let s = compute(&r);
                assert!(s.watertight && s.flipped_edges == 0, "{kind:?} {s:?}");
                assert!(r.colors.as_ref().is_none_or(|c| c.len() == r.vertices.len()));
                assert!(r.face_colors.as_ref().is_none_or(|c| c.len() == r.faces.len()));
                assert!(s.has_colors);
            }
        }
    }

    #[test]
    fn rejects_bad_places() {
        let m = block();
        let b = m.aabb();
        let c = b.center();
        let mut k = conn(Kind::Pin);
        k.points = vec![c, [b.max[0] - 1.0, c[1], c[2]], [c[0] + 3.0, c[1], c[2]], [b.max[0] + 9.0, c[1], c[2]]];
        assert_eq!(plan(&m, [0., 0., 1.], c[2], &k, None).unwrap().ok, [true, false, false, false]);
        assert!(cut_with(&m, [0., 0., 1.], c[2], Keep::Both, &k).is_err());
        // delik karşı yüzden çıkacak
        k.points = vec![c];
        assert_eq!(plan(&m, [0., 0., 1.], b.max[2] - 6.3, &k, None).unwrap().ok, [false]);
        assert_eq!(plan(&m, [0., 0., 1.], b.max[2] - 6.7, &k, None).unwrap().ok, [true]);
        // vida başı için üstte yer yok
        let k = Connectors { size: 3.0, points: vec![c], ..conn(Kind::Screw) };
        assert_eq!(plan(&m, [0., 0., 1.], b.max[2] - 4.0, &k, None).unwrap().ok, [false]);
    }
}
