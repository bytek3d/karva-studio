//! PLY: ASCII, ikili küçük/büyük uçlu. Köşe rengi (red/green/blue/alpha) okunur ve yazılır.

use super::raw::{text, to_u8, RawMesh};
use crate::mesh::{Mesh, Rgba};
use std::fmt::Write as _;

#[derive(Clone, Copy, PartialEq)]
enum Scalar {
    I8,
    U8,
    I16,
    U16,
    I32,
    U32,
    F32,
    F64,
}

impl Scalar {
    fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "char" | "int8" => Scalar::I8,
            "uchar" | "uint8" => Scalar::U8,
            "short" | "int16" => Scalar::I16,
            "ushort" | "uint16" => Scalar::U16,
            "int" | "int32" => Scalar::I32,
            "uint" | "uint32" => Scalar::U32,
            "float" | "float32" => Scalar::F32,
            "double" | "float64" => Scalar::F64,
            _ => return None,
        })
    }
    fn size(self) -> usize {
        match self {
            Scalar::I8 | Scalar::U8 => 1,
            Scalar::I16 | Scalar::U16 => 2,
            Scalar::I32 | Scalar::U32 | Scalar::F32 => 4,
            Scalar::F64 => 8,
        }
    }
    fn is_float(self) -> bool {
        matches!(self, Scalar::F32 | Scalar::F64)
    }
    fn read(self, b: &[u8], le: bool) -> f64 {
        macro_rules! rd {
            ($t:ty, $n:expr) => {{
                let mut a = [0u8; $n];
                a.copy_from_slice(&b[..$n]);
                (if le { <$t>::from_le_bytes(a) } else { <$t>::from_be_bytes(a) }) as f64
            }};
        }
        match self {
            Scalar::I8 => b[0] as i8 as f64,
            Scalar::U8 => b[0] as f64,
            Scalar::I16 => rd!(i16, 2),
            Scalar::U16 => rd!(u16, 2),
            Scalar::I32 => rd!(i32, 4),
            Scalar::U32 => rd!(u32, 4),
            Scalar::F32 => rd!(f32, 4),
            Scalar::F64 => rd!(f64, 8),
        }
    }
}

struct Prop {
    name: String,
    ty: Scalar,
    /// liste özelliği ise eleman sayısının tipi
    list_count: Option<Scalar>,
}

struct Element {
    name: String,
    count: usize,
    props: Vec<Prop>,
}

enum Cursor<'a> {
    Ascii(std::str::SplitAsciiWhitespace<'a>),
    Bin { data: &'a [u8], pos: usize, le: bool },
}

impl Cursor<'_> {
    fn next(&mut self, ty: Scalar) -> Result<f64, String> {
        match self {
            Cursor::Ascii(it) => it.next().and_then(|s| s.parse::<f64>().ok()).ok_or_else(|| "PLY verisi eksik veya bozuk".to_string()),
            Cursor::Bin { data, pos, le } => {
                let n = ty.size();
                if *pos + n > data.len() {
                    return Err("PLY verisi beklenenden kısa".into());
                }
                let v = ty.read(&data[*pos..], *le);
                *pos += n;
                Ok(v)
            }
        }
    }
}

pub(super) fn read(data: &[u8]) -> Result<Mesh, String> {
    let marker = b"end_header";
    let hpos = data.windows(marker.len()).position(|w| w == marker).ok_or("PLY başlığı (end_header) bulunamadı")?;
    let mut body = hpos + marker.len();
    while body < data.len() && (data[body] == b'\r' || data[body] == b' ') {
        body += 1;
    }
    if body < data.len() && data[body] == b'\n' {
        body += 1;
    }
    let header = text(&data[..hpos]);
    let mut format = "";
    let mut elems: Vec<Element> = Vec::new();
    for line in header.lines() {
        let w: Vec<&str> = line.split_whitespace().collect();
        match w.as_slice() {
            ["format", f, ..] => format = f,
            ["element", name, count] => elems.push(Element {
                name: name.to_string(),
                count: count.parse().map_err(|_| "PLY eleman sayısı okunamadı")?,
                props: Vec::new(),
            }),
            ["property", "list", ct, ty, name] => {
                let e = elems.last_mut().ok_or("PLY özelliği elemandan önce geldi")?;
                e.props.push(Prop {
                    name: name.to_string(),
                    ty: Scalar::parse(ty).ok_or("PLY liste tipi tanınmadı")?,
                    list_count: Some(Scalar::parse(ct).ok_or("PLY liste sayı tipi tanınmadı")?),
                });
            }
            ["property", ty, name] => {
                let e = elems.last_mut().ok_or("PLY özelliği elemandan önce geldi")?;
                e.props.push(Prop { name: name.to_string(), ty: Scalar::parse(ty).ok_or("PLY özellik tipi tanınmadı")?, list_count: None });
            }
            _ => {}
        }
    }
    let ascii_body;
    let mut cur = match format {
        "ascii" => {
            ascii_body = text(&data[body..]).into_owned();
            Cursor::Ascii(ascii_body.split_ascii_whitespace())
        }
        "binary_little_endian" => Cursor::Bin { data, pos: body, le: true },
        "binary_big_endian" => Cursor::Bin { data, pos: body, le: false },
        _ => return Err(format!("PLY biçimi desteklenmiyor: {format}")),
    };

    let mut b = RawMesh::default();
    let mut poly: Vec<usize> = Vec::new();
    for e in &elems {
        let is_v = e.name == "vertex";
        let is_f = e.name == "face";
        let find = |names: &[&str]| e.props.iter().position(|p| p.list_count.is_none() && names.contains(&p.name.as_str()));
        let xyz = [find(&["x"]), find(&["y"]), find(&["z"])];
        let rgba = [find(&["red", "r", "diffuse_red"]), find(&["green", "g", "diffuse_green"]), find(&["blue", "b", "diffuse_blue"]), find(&["alpha", "a"])];
        let nxyz = [find(&["nx", "normal_x"]), find(&["ny", "normal_y"]), find(&["nz", "normal_z"])];
        let has_normal = is_v && nxyz.iter().all(|x| x.is_some());
        let has_color = is_v && rgba[..3].iter().all(|x| x.is_some());
        let fi = e.props.iter().position(|p| p.list_count.is_some() && (p.name == "vertex_indices" || p.name == "vertex_index"));
        if is_v && xyz.iter().any(|x| x.is_none()) {
            return Err("PLY köşelerinde x/y/z bulunamadı".into());
        }
        for _ in 0..e.count {
            let mut p = [0.0f64; 3];
            let mut c = [0.0f64, 0.0, 0.0, 255.0];
            let mut nv = [0.0f32; 3];
            let mut cfloat = false;
            poly.clear();
            for (pi, prop) in e.props.iter().enumerate() {
                if let Some(ct) = prop.list_count {
                    let n_f = cur.next(ct)?;
                    if !n_f.is_finite() || !(0.0..=4096.0).contains(&n_f) {
                        return Err("PLY liste uzunluğu geçersiz".into());
                    }
                    for _ in 0..n_f as usize {
                        let v = cur.next(prop.ty)?;
                        if is_f && Some(pi) == fi && v.is_finite() && v >= 0.0 {
                            poly.push(v as usize);
                        }
                    }
                } else {
                    let v = cur.next(prop.ty)?;
                    if is_v {
                        for k in 0..3 {
                            if xyz[k] == Some(pi) {
                                p[k] = v;
                            }
                            if nxyz[k] == Some(pi) {
                                nv[k] = v as f32;
                            }
                        }
                        for k in 0..4 {
                            if rgba[k] == Some(pi) {
                                c[k] = v;
                                cfloat |= prop.ty.is_float();
                            }
                        }
                    }
                }
            }
            if is_v {
                if has_normal {
                    b.nrm.push(nv);
                }
                if has_color {
                    if cfloat && rgba[3].is_none() {
                        c[3] = 1.0;
                    }
                    b.vertex_colored(p, [to_u8(c[0], cfloat), to_u8(c[1], cfloat), to_u8(c[2], cfloat), to_u8(c[3], cfloat)]);
                } else {
                    b.vertex(p);
                }
            } else if is_f {
                b.polygon(&poly);
            }
        }
    }
    b.finish("PLY")
}

pub(super) fn write(m: &Mesh, colors: Option<&[Rgba]>, ascii: bool) -> Vec<u8> {
    let mut h = String::new();
    let _ = write!(
        h,
        "ply\nformat {} 1.0\ncomment {}\ncomment units mm\nelement vertex {}\nproperty float x\nproperty float y\nproperty float z\n",
        if ascii { "ascii" } else { "binary_little_endian" },
        super::SIGN,
        m.vertices.len()
    );
    if colors.is_some() {
        h.push_str("property uchar red\nproperty uchar green\nproperty uchar blue\nproperty uchar alpha\n");
    }
    let _ = write!(h, "element face {}\nproperty list uchar uint vertex_indices\nend_header\n", m.faces.len());
    if ascii {
        for (i, v) in m.vertices.iter().enumerate() {
            let _ = write!(h, "{} {} {}", v[0], v[1], v[2]);
            if let Some(c) = colors.and_then(|c| c.get(i)) {
                let _ = write!(h, " {} {} {} {}", c[0], c[1], c[2], c[3]);
            }
            h.push('\n');
        }
        for f in &m.faces {
            let _ = writeln!(h, "3 {} {} {}", f[0], f[1], f[2]);
        }
        return h.into_bytes();
    }
    let stride = 12 + if colors.is_some() { 4 } else { 0 };
    let mut b = h.into_bytes();
    b.reserve(m.vertices.len() * stride + m.faces.len() * 13);
    for (i, v) in m.vertices.iter().enumerate() {
        for c in v {
            b.extend_from_slice(&c.to_le_bytes());
        }
        if let Some(c) = colors {
            b.extend_from_slice(&c.get(i).copied().unwrap_or(crate::mesh::DEFAULT_COLOR));
        }
    }
    for f in &m.faces {
        b.push(3);
        for i in f {
            b.extend_from_slice(&i.to_le_bytes());
        }
    }
    b
}
