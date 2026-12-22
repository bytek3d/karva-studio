//! 3MF: zip kabı + XML ağ. Birim <model unit=".."> ile mm'ye çevrilir, build/bileşen dönüşümleri uygulanır.
//! Renk: malzeme uzantısındaki colorgroup ve basematerials (üçgen pid/p1/p2/p3) köşe rengine çevrilir.
//! Bambu Studio / OrcaSlicer / PrusaSlicer: filament renkleri ayar dosyasından, boyama üçgenin `paint_color`
//! (Prusa: `mmu_segmentation`) özniteliğinden okunur; kısmen boyanmış üçgenler fırça sınırından bölünür.

use super::raw::{text, RawMesh};
use super::zip;
use crate::mesh::{Mesh, Rgba};
use std::collections::HashMap;
use std::fmt::Write as _;

/// Etiket içindeki öznitelik değeri
fn xml_attr<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let mut rest = tag;
    while let Some(i) = rest.find(name) {
        let before_ok = i == 0 || rest.as_bytes()[i - 1].is_ascii_whitespace();
        let after = rest[i + name.len()..].trim_start();
        if before_ok && after.starts_with('=') {
            let v = after[1..].trim_start();
            let q = v.chars().next()?;
            if q == '"' || q == '\'' {
                let end = v[1..].find(q)?;
                return Some(&v[1..1 + end]);
            }
        }
        rest = &rest[i + name.len()..];
    }
    None
}

/// "#RRGGBB" ya da "#RRGGBBAA"
fn parse_color(s: &str) -> Option<Rgba> {
    let h = s.trim().strip_prefix('#')?;
    let b = |i: usize| u8::from_str_radix(h.get(i..i + 2)?, 16).ok();
    match h.len() {
        6 => Some([b(0)?, b(2)?, b(4)?, 255]),
        8 => Some([b(0)?, b(2)?, b(4)?, b(6)?]),
        _ => None,
    }
}

type Mat = [f64; 12]; // 3MF sırası: m00 m01 m02 m10 m11 m12 m20 m21 m22 m30 m31 m32
const IDENT: Mat = [1., 0., 0., 0., 1., 0., 0., 0., 1., 0., 0., 0.];

fn parse_mat(s: Option<&str>) -> Mat {
    let v: Vec<f64> = s.unwrap_or("").split_whitespace().filter_map(|x| x.parse().ok()).collect();
    if v.len() == 12 { v.try_into().unwrap() } else { IDENT }
}

/// önce a, sonra b uygulanır (satır vektörü: p * A * B)
fn mat_mul(a: &Mat, b: &Mat) -> Mat {
    let mut r = [0.0; 12];
    for i in 0..4 {
        for j in 0..3 {
            let mut s = if i == 3 { b[9 + j] } else { 0.0 };
            for k in 0..3 {
                s += a[i * 3 + k] * b[k * 3 + j];
            }
            r[i * 3 + j] = s;
        }
    }
    r
}

#[derive(Default)]
struct Obj3mf {
    name: String,
    verts: Vec<[f64; 3]>,
    tris: Vec<[usize; 3]>,
    /// üçgen özelliği: (pid, köşe indeksleri)
    props: Vec<Option<(String, [usize; 3])>>,
    /// nesnenin varsayılan özelliği
    default_prop: Option<(String, usize)>,
    /// boyanmış üçgenler: (üçgen, slicer'ın bölme/renk kodu)
    paint_src: Vec<(usize, String)>,
    /// üçgen başına filament (0 = parçanın kendi filamenti); boş ya da `tris` ile aynı uzunlukta
    paint: Vec<u8>,
    comps: Vec<(String, Mat)>,
}

type Mids = HashMap<(usize, usize), usize>;

impl Obj3mf {
    fn mid(&mut self, mids: &mut Mids, a: usize, b: usize) -> Option<usize> {
        if let Some(&m) = mids.get(&(a.min(b), a.max(b))) {
            return Some(m);
        }
        let (p, q) = (*self.verts.get(a)?, *self.verts.get(b)?);
        self.verts.push([0, 1, 2].map(|i| (p[i] + q[i]) * 0.5));
        mids.insert((a.min(b), a.max(b)), self.verts.len() - 1);
        Some(self.verts.len() - 1)
    }

    /// PrusaSlicer TriangleSelector ağacı. `code` tersten okunan onaltılık haneler: alt 2 bit bölünen kenar
    /// sayısı, üst 2 bit yaprakta filament, dalda özel kenar. Bozuk ya da çok derin kodda None.
    fn paint_tree(&mut self, code: &mut dyn Iterator<Item = u8>, t: [usize; 3], depth: usize, mids: &mut Mids, out: &mut Vec<([usize; 3], u8)>) -> Option<()> {
        let n = code.next()?;
        let split = n & 3;
        if split == 0 {
            let mut state = (n >> 2) as u32;
            if state == 3 {
                loop {
                    let x = code.next()? as u32;
                    state += x;
                    if x != 15 {
                        break;
                    }
                }
            }
            out.push((t, state.min(255) as u8));
            return Some(());
        }
        if depth >= 14 {
            return None;
        }
        let s = (n >> 2) as usize % 3;
        let (a, b, c) = (t[s], t[(s + 1) % 3], t[(s + 2) % 3]);
        let kids = match split {
            1 => {
                let m = self.mid(mids, b, c)?;
                vec![[a, b, m], [m, c, a]]
            }
            2 => {
                let (m, k) = (self.mid(mids, a, b)?, self.mid(mids, c, a)?);
                vec![[a, m, k], [m, b, k], [b, c, k]]
            }
            _ => {
                let (x, y, z) = (self.mid(mids, a, b)?, self.mid(mids, b, c)?, self.mid(mids, c, a)?);
                vec![[a, x, z], [x, b, y], [y, c, z], [x, y, z]]
            }
        };
        // çocuklar sondan başa yazılır
        for k in kids.into_iter().rev() {
            self.paint_tree(code, k, depth + 1, mids, out)?;
        }
        Some(())
    }

    /// Boyama kodlarını çözer. Komşusu bölünmüş üçgenler de aynı noktadan bölünür, ağ kapalı kalır.
    fn apply_paint(&mut self) {
        if self.paint_src.is_empty() {
            return;
        }
        let mut mids = Mids::new();
        let mut leaves: HashMap<usize, Vec<([usize; 3], u8)>> = HashMap::new();
        for (i, code) in std::mem::take(&mut self.paint_src) {
            let t = self.tris[i];
            let mut out = Vec::new();
            let mut it = code.bytes().rev().filter_map(|b| (b as char).to_digit(16).map(|d| d as u8));
            if self.paint_tree(&mut it, t, 0, &mut mids, &mut out).is_none() {
                out = vec![(t, 0)];
            }
            leaves.insert(i, out);
        }
        let (tris, props) = (std::mem::take(&mut self.tris), std::mem::take(&mut self.props));
        for (i, (t, p)) in tris.into_iter().zip(props).enumerate() {
            for (leaf, state) in leaves.remove(&i).unwrap_or_else(|| vec![(t, 0)]) {
                let mut stack = vec![leaf];
                while let Some(t) = stack.pop() {
                    let hang = (0..3).find_map(|k| {
                        let (a, b) = (t[k], t[(k + 1) % 3]);
                        mids.get(&(a.min(b), a.max(b))).map(|&m| (m, a, b, t[(k + 2) % 3]))
                    });
                    if let Some((m, a, b, c)) = hang {
                        stack.extend([[a, m, c], [m, b, c]]);
                        continue;
                    }
                    self.tris.push(t);
                    self.props.push(p.clone());
                    self.paint.push(state);
                }
            }
        }
    }
}

/// Slicer ayarları: filament renkleri ve parçaların filament numaraları
#[derive(Default)]
struct SlicerInfo {
    colors: Vec<Rgba>,
    /// (nesne, parça ya da "") -> filament (1'den başlar)
    extruder: HashMap<(String, String), usize>,
}

fn read_slicer_info(data: &[u8]) -> SlicerInfo {
    let mut info = SlicerInfo::default();
    let base = |n: &str| n.rsplit('/').next().unwrap_or(n).to_ascii_lowercase();
    let wanted = ["project_settings.config", "model_settings.config", "slic3r_pe.config", "slic3r_pe_model.config"];
    let Ok(files) = zip::read_entries(data, |n| wanted.contains(&base(n).as_str()), zip::MAX_UNCOMPRESSED) else { return info };
    for (name, bytes) in &files {
        let s = text(bytes);
        match base(name).as_str() {
            // JSON: "filament_colour": ["#RRGGBB", ...]
            "project_settings.config" => {
                let list = s.split_once("\"filament_colour\"").and_then(|(_, r)| r.split_once('[')).and_then(|(_, r)| r.split_once(']'));
                if let Some((list, _)) = list {
                    info.colors = list.split(',').map(|c| parse_color(c.trim().trim_matches('"')).unwrap_or(crate::mesh::DEFAULT_COLOR)).collect();
                }
            }
            // INI: extruder_colour önceliklidir, boş bırakılmışsa filament rengi
            "slic3r_pe.config" => {
                let get = |key: &str| -> Vec<Option<Rgba>> {
                    s.lines()
                        .find_map(|l| l.trim_start_matches([';', ' ']).strip_prefix(key)?.trim_start().strip_prefix('='))
                        .map(|v| v.split(';').map(|c| parse_color(c.trim().trim_matches('"'))).collect())
                        .unwrap_or_default()
                };
                let (e, f) = (get("extruder_colour"), get("filament_colour"));
                info.colors = (0..e.len().max(f.len()))
                    .map(|i| e.get(i).copied().flatten().or(f.get(i).copied().flatten()).unwrap_or(crate::mesh::DEFAULT_COLOR))
                    .collect();
            }
            _ => {
                let (mut obj, mut part) = (String::new(), String::new());
                for tag in s.split('<').skip(1) {
                    let id = || xml_attr(tag, "id").unwrap_or("").to_string();
                    if tag.starts_with("object ") {
                        (obj, part) = (id(), String::new());
                    } else if tag.starts_with("part ") {
                        part = id();
                    } else if tag.starts_with("/part") {
                        part.clear();
                    } else if tag.starts_with("volume ") {
                        // Prusa parçaları üçgen aralığıyla ayırır; nesne filamenti kullanılır
                        part = "volume".into();
                    } else if tag.starts_with("metadata") && xml_attr(tag, "key") == Some("extruder") {
                        if let Some(n) = xml_attr(tag, "value").and_then(|v| v.parse().ok()).filter(|n| *n > 0) {
                            info.extruder.insert((obj.clone(), part.clone()), n);
                        }
                    }
                }
            }
        }
    }
    info
}

pub(super) fn read(data: &[u8]) -> Result<Mesh, String> {
    parse(data, false)?.remove(0).1.finish("3MF")
}

/// Tabladaki her nesne ayrı model: (ad, ağ). Ad dosyada yoksa boştur.
pub(super) fn read_parts(data: &[u8]) -> Result<Vec<(String, Mesh)>, String> {
    let mut err = None;
    let mut out = Vec::new();
    for (name, raw) in parse(data, true)? {
        match raw.finish("3MF") {
            Ok(m) => out.push((name, m)),
            Err(e) => err = Some(e),
        }
    }
    if out.is_empty() { Err(err.unwrap_or_else(|| "3MF paketinde model yok".into())) } else { Ok(out) }
}

/// `split`: her tabla nesnesi ayrı; değilse hepsi tek ağda (sonuç her zaman en az bir öğe)
fn parse(data: &[u8], split: bool) -> Result<Vec<(String, RawMesh)>, String> {
    let mut models = zip::read_entries(data, |n| n.to_ascii_lowercase().ends_with(".model"), zip::MAX_UNCOMPRESSED).map_err(|e| format!("3MF: {e}"))?;
    if models.is_empty() {
        return Err("3MF paketinde model (.model) bulunamadı".into());
    }
    // kök model önce: birim ve yerleşim ondan okunur. Kimlikler dosya başınadır, anahtar "dosya#kimlik"
    let norm = |n: &str| n.trim_start_matches('/').to_ascii_lowercase();
    models.sort_by_key(|(n, _)| norm(n) != "3d/3dmodel.model");
    let info = read_slicer_info(data);
    let mut objects: HashMap<String, Obj3mf> = HashMap::new();
    let mut groups: HashMap<String, Vec<Rgba>> = HashMap::new();
    let mut items: Vec<(String, Mat)> = Vec::new();
    let mut scale = 1.0f64;
    for (mi, (file, bytes)) in models.iter().enumerate() {
        let xml = text(bytes);
        let file = norm(file);
        let key = |id: &str| format!("{file}#{id}");
        let target = |tag: &str| {
            let id = xml_attr(tag, "objectid").unwrap_or("");
            xml_attr(tag, "p:path").map_or_else(|| key(id), |p| format!("{}#{id}", norm(p)))
        };
        let mut cur: Option<String> = None;
        let mut group: Option<String> = None;
        let mut pos = 0;
        while let Some(o) = xml[pos..].find('<') {
            let s = pos + o;
            let Some(e) = xml[s..].find('>') else { break };
            let tag = &xml[s + 1..s + e];
            pos = s + e + 1;
            if let Some(close) = tag.strip_prefix('/') {
                match close.trim().rsplit(':').next() {
                    Some("object") => cur = None,
                    Some("colorgroup") | Some("basematerials") => group = None,
                    _ => {}
                }
                continue;
            }
            let name = tag.split(|c: char| c.is_whitespace() || c == '/').next().unwrap_or("");
            let local = name.rsplit(':').next().unwrap_or(name);
            let self_closing = tag.trim_end().ends_with('/');
            match local {
                "model" if mi == 0 => {
                    scale = match xml_attr(tag, "unit").unwrap_or("millimeter") {
                        "micron" => 0.001,
                        "centimeter" => 10.0,
                        "inch" => 25.4,
                        "foot" => 304.8,
                        "meter" => 1000.0,
                        _ => 1.0,
                    };
                }
                "colorgroup" | "basematerials" => {
                    let id = key(xml_attr(tag, "id").unwrap_or(""));
                    groups.entry(id.clone()).or_default();
                    group = (!self_closing).then_some(id);
                }
                "color" | "base" => {
                    if let Some(g) = group.as_ref().and_then(|g| groups.get_mut(g)) {
                        let c = xml_attr(tag, if local == "color" { "color" } else { "displaycolor" }).and_then(parse_color);
                        g.push(c.unwrap_or(crate::mesh::DEFAULT_COLOR));
                    }
                }
                "object" => {
                    let id = key(xml_attr(tag, "id").unwrap_or(""));
                    let o = objects.entry(id.clone()).or_default();
                    o.name = unescape(xml_attr(tag, "name").unwrap_or(""));
                    if let Some(pid) = xml_attr(tag, "pid") {
                        let pi = xml_attr(tag, "pindex").and_then(|v| v.parse().ok()).unwrap_or(0);
                        o.default_prop = Some((key(pid), pi));
                    }
                    cur = Some(id);
                }
                "vertex" => {
                    if let Some(o) = cur.as_ref().and_then(|c| objects.get_mut(c)) {
                        let g = |n| xml_attr(tag, n).and_then(|v| v.parse::<f64>().ok());
                        o.verts.push(match (g("x"), g("y"), g("z")) {
                            (Some(x), Some(y), Some(z)) => [x, y, z],
                            _ => [f64::NAN; 3],
                        });
                    }
                }
                "triangle" => {
                    if let Some(o) = cur.as_ref().and_then(|c| objects.get_mut(c)) {
                        let g = |n| xml_attr(tag, n).and_then(|v| v.parse::<usize>().ok());
                        if let (Some(a), Some(b), Some(c)) = (g("v1"), g("v2"), g("v3")) {
                            let paint = xml_attr(tag, "paint_color").or_else(|| xml_attr(tag, "slic3rpe:mmu_segmentation"));
                            if let Some(p) = paint.filter(|p| !p.is_empty()) {
                                o.paint_src.push((o.tris.len(), p.to_string()));
                            }
                            o.tris.push([a, b, c]);
                            let pid = xml_attr(tag, "pid").map(key).or_else(|| o.default_prop.as_ref().map(|d| d.0.clone()));
                            let p1 = g("p1").or_else(|| o.default_prop.as_ref().map(|d| d.1));
                            o.props.push(match (pid, p1) {
                                (Some(pid), Some(p1)) => Some((pid, [p1, g("p2").unwrap_or(p1), g("p3").unwrap_or(p1)])),
                                _ => None,
                            });
                        }
                    }
                }
                "component" => {
                    if let Some(o) = cur.as_ref().and_then(|c| objects.get_mut(c)) {
                        o.comps.push((target(tag), parse_mat(xml_attr(tag, "transform"))));
                    }
                }
                "item" => items.push((target(tag), parse_mat(xml_attr(tag, "transform")))),
                _ => {}
            }
        }
    }
    if items.is_empty() {
        // build bölümü yoksa ağ içeren tüm nesneler olduğu gibi alınır
        items = objects.iter().filter(|(_, o)| !o.tris.is_empty()).map(|(k, _)| (k.clone(), IDENT)).collect();
        items.sort_by(|a, b| a.0.cmp(&b.0));
    }
    // filament rengi bilinmiyorsa boyama gösterilemez: ağ bölünmeden bırakılır
    if !info.colors.is_empty() {
        objects.values_mut().for_each(Obj3mf::apply_paint);
    }
    let colored = !info.colors.is_empty() || objects.values().any(|o| o.props.iter().any(|p| p.as_ref().is_some_and(|(pid, _)| groups.get(pid).is_some_and(|g| !g.is_empty()))));

    struct Ctx<'a> {
        objects: &'a HashMap<String, Obj3mf>,
        groups: &'a HashMap<String, Vec<Rgba>>,
        info: &'a SlicerInfo,
        colored: bool,
    }
    /// `top`: tabladaki nesnenin kimliği, `ext`: üstten gelen filament
    fn emit(id: &str, m: &Mat, cx: &Ctx, raw: &mut RawMesh, depth: usize, top: &str, ext: usize) {
        let Some(o) = cx.objects.get(id) else { return };
        if depth > 16 {
            return;
        }
        let base = raw.pos.len();
        for v in &o.verts {
            let p = [
                v[0] * m[0] + v[1] * m[3] + v[2] * m[6] + m[9],
                v[0] * m[1] + v[1] * m[4] + v[2] * m[7] + m[10],
                v[0] * m[2] + v[1] * m[5] + v[2] * m[8] + m[11],
            ];
            raw.vertex(p);
        }
        // aynalı dönüşümde yüz yönü ters çevrilir
        let det = m[0] * (m[4] * m[8] - m[5] * m[7]) - m[1] * (m[3] * m[8] - m[5] * m[6]) + m[2] * (m[3] * m[7] - m[4] * m[6]);
        let filament = |n: usize| cx.info.colors.get(n.max(1) - 1).copied();
        for (i, t) in o.tris.iter().enumerate() {
            if cx.colored {
                let painted = o.paint.get(i).filter(|&&n| n > 0).and_then(|&n| filament(n as usize));
                let prop = o.props[i].as_ref().and_then(|(pid, pi)| {
                    let g = cx.groups.get(pid)?;
                    Some([*g.get(pi[0])?, *g.get(pi[1])?, *g.get(pi[2])?])
                });
                let c = painted.map(|c| [c; 3]).or(prop).unwrap_or([filament(ext).unwrap_or(crate::mesh::DEFAULT_COLOR); 3]);
                raw.tri_col.push(if det < 0.0 { [c[0], c[2], c[1]] } else { c });
            }
            raw.tris.push(if det < 0.0 { [base + t[0], base + t[2], base + t[1]] } else { [base + t[0], base + t[1], base + t[2]] });
        }
        for (cid, cm) in &o.comps {
            let part = cid.rsplit('#').next().unwrap_or("").to_string();
            let e = cx.info.extruder.get(&(top.to_string(), part)).copied().unwrap_or(ext);
            emit(cid, &mat_mul(cm, m), cx, raw, depth + 1, top, e);
        }
    }
    let cx = Ctx { objects: &objects, groups: &groups, info: &info, colored };
    let mut out = vec![(String::new(), RawMesh { unit: Some(scale), ..Default::default() })];
    for (k, (id, m)) in items.iter().enumerate() {
        let name = objects.get(id).map(|o| o.name.clone()).unwrap_or_default();
        if split && k > 0 {
            out.push((name, RawMesh { unit: Some(scale), ..Default::default() }));
        } else if k == 0 {
            out[0].0 = name;
        }
        let raw = &mut out.last_mut().unwrap().1;
        let top = id.rsplit('#').next().unwrap_or("");
        let ext = info.extruder.get(&(top.to_string(), String::new())).copied().unwrap_or(1);
        emit(id, m, &cx, raw, 0, top, ext);
    }
    Ok(out)
}

const CONTENT_TYPES: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="model" ContentType="application/vnd.ms-package.3dmanufacturing-3dmodel+xml"/></Types>"#;
const RELS: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Target="/3D/3dmodel.model" Id="rel0" Type="http://schemas.microsoft.com/3dmanufacturing/2013/01/3dmodel"/></Relationships>"#;

fn unescape(s: &str) -> String {
    s.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&amp;", "&")
}

fn escape(s: &str) -> String {
    let s: String = s.chars().filter(|c| !c.is_control()).collect();
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// Her model ayrı nesne olarak yazılır; slicer'da ayrı ayrı seçilebilir
pub(super) fn write(parts: &[(&str, &Mesh)], with_colors: bool) -> Result<Vec<u8>, String> {
    let mut x = String::with_capacity(parts.iter().map(|(_, m)| m.vertices.len() * 60 + m.faces.len() * 70).sum::<usize>() + 1024);
    x.push_str(r#"<?xml version="1.0" encoding="UTF-8"?>
<model unit="millimeter" xml:lang="en-US" xmlns="http://schemas.microsoft.com/3dmanufacturing/core/2015/02" xmlns:m="http://schemas.microsoft.com/3dmanufacturing/material/2015/02">
<metadata name="Application">"#);
    x.push_str(super::SIGN);
    x.push_str("</metadata>\n<resources>\n");
    for (k, (name, m)) in parts.iter().enumerate() {
        write_object(&mut x, name, m, with_colors, k * 2 + 1);
    }
    x.push_str("</resources>\n<build>");
    for k in 0..parts.len() {
        let _ = write!(x, "<item objectid=\"{}\"/>", k * 2 + 1);
    }
    x.push_str("</build>\n</model>\n");
    zip::write_entries(&[("[Content_Types].xml", CONTENT_TYPES.as_bytes()), ("_rels/.rels", RELS.as_bytes()), ("3D/3dmodel.model", x.as_bytes())])
}

/// Nesne `id`, renk grubu `id + 1`
fn write_object(x: &mut String, name: &str, m: &Mesh, with_colors: bool, id: usize) {
    let face_colors = m.face_colors.as_ref().filter(|_| with_colors);
    let colors = m.colors.as_ref().filter(|_| with_colors);
    let pid = id + 1;
    // renkler: farklı renkler tek colorgroup'ta, üçgen köşeleri bu listeye işaret eder
    let mut cidx: Vec<usize> = Vec::new();
    if let Some(c) = face_colors.or(colors) {
        let mut uniq: HashMap<Rgba, usize> = HashMap::new();
        let mut list = Vec::new();
        for col in c.iter() {
            let n = uniq.len();
            let i = *uniq.entry(*col).or_insert_with(|| {
                list.push(*col);
                n
            });
            cidx.push(i);
        }
        let _ = writeln!(x, "<m:colorgroup id=\"{pid}\">");
        for c in &list {
            let _ = writeln!(x, "<m:color color=\"#{:02X}{:02X}{:02X}{:02X}\"/>", c[0], c[1], c[2], c[3]);
        }
        x.push_str("</m:colorgroup>\n");
    }
    let name = if name.is_empty() { String::new() } else { format!(" name=\"{}\"", escape(name)) };
    let _ = writeln!(x, "<object id=\"{id}\" type=\"model\"{name}><mesh><vertices>");
    for v in &m.vertices {
        let _ = writeln!(x, "<vertex x=\"{}\" y=\"{}\" z=\"{}\"/>", v[0], v[1], v[2]);
    }
    x.push_str("</vertices><triangles>\n");
    for (i, f) in m.faces.iter().enumerate() {
        let _ = write!(x, "<triangle v1=\"{}\" v2=\"{}\" v3=\"{}\"", f[0], f[1], f[2]);
        if face_colors.is_some() {
            let _ = write!(x, " pid=\"{pid}\" p1=\"{}\"", cidx[i]);
        } else if colors.is_some() {
            let _ = write!(x, " pid=\"{pid}\" p1=\"{}\" p2=\"{}\" p3=\"{}\"", cidx[f[0] as usize], cidx[f[1] as usize], cidx[f[2] as usize]);
        }
        x.push_str("/>\n");
    }
    x.push_str("</triangles></mesh></object>\n");
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stats::compute;

    /// Bambu düzeni: kök model bileşenle ayrı dosyaya bağlı, renkler ayar dosyalarında
    fn bambu(paint: &str) -> Mesh {
        let c = crate::io::tests::cube();
        let mut obj = String::from("<model><resources><object id=\"1\"><mesh><vertices>");
        for v in &c.vertices {
            let _ = write!(obj, "<vertex x=\"{}\" y=\"{}\" z=\"{}\"/>", v[0], v[1], v[2]);
        }
        obj += "</vertices><triangles>";
        for (i, f) in c.faces.iter().enumerate() {
            let p = if i == 2 { format!(" paint_color=\"{paint}\"") } else { String::new() };
            let _ = write!(obj, "<triangle v1=\"{}\" v2=\"{}\" v3=\"{}\"{p}/>", f[0], f[1], f[2]);
        }
        obj += "</triangles></mesh></object></resources></model>";
        let root = r#"<model unit="millimeter"><resources><object id="1"><components><component p:path="/3D/Objects/a.model" objectid="1"/></components></object></resources><build><item objectid="1"/></build></model>"#;
        let zip = zip::write_entries(&[
            ("3D/Objects/a.model", obj.as_bytes()),
            ("3D/3dmodel.model", root.as_bytes()),
            ("Metadata/project_settings.config", br##"{"filament_colour": ["#FF0000", "#00FF00", "#0000FF", "#112233"]}"##),
            ("Metadata/model_settings.config", br#"<config><object id="1"><metadata key="extruder" value="1"/><part id="1"><metadata key="extruder" value="3"/></part></object></config>"#),
        ])
        .unwrap();
        read(&zip).unwrap()
    }

    fn count(m: &Mesh, c: Rgba) -> usize {
        m.face_colors.as_ref().unwrap().iter().filter(|x| **x == c).count()
    }

    #[test]
    fn bambu_filament_and_paint() {
        // parça 3. filament (mavi), tek üçgen 2. filamentle (yeşil) boyalı
        let m = bambu("8");
        assert_eq!(m.faces.len(), 12);
        assert_eq!((count(&m, [0, 255, 0, 255]), count(&m, [0, 0, 255, 255])), (1, 11));
        // "1C": 4. filament
        assert_eq!(count(&bambu("1C"), [0x11, 0x22, 0x33, 255]), 1);
    }

    #[test]
    fn bambu_partial_paint_keeps_mesh_closed() {
        // üçgen dörde bölünmüş (3): üç çocuk 2. filament, son okunan 1. filament
        let m = bambu("48883");
        let s = compute(&m);
        assert!(s.watertight && s.flipped_edges == 0, "{s:?}");
        assert!((s.volume - 1.0).abs() < 1e-6 && (s.area - 6.0).abs() < 1e-6);
        assert_eq!((count(&m, [0, 255, 0, 255]), count(&m, [255, 0, 0, 255])), (3, 1));
        // bozuk kod modeli bozmaz (tek renk kalır, ağ kapalıdır)
        assert!(compute(&bambu("3")).watertight);
    }
}
