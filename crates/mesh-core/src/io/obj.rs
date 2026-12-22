//! OBJ: köşe rengi yaygın uzantıyla ("v x y z r g b", 0-1 aralığı) okunur ve yazılır.

use super::raw::{text, to_u8, RawMesh};
use crate::mesh::{Mesh, Rgba};
use std::fmt::Write as _;

pub(super) fn read(data: &[u8]) -> Result<Mesh, String> {
    let mut b = RawMesh::default();
    let src = text(data);
    let mut poly = Vec::with_capacity(8);
    for line in src.lines() {
        let mut it = line.split_whitespace();
        match it.next() {
            Some(c) if c.starts_with('#') && b.unit.is_none() => b.unit = unit_from_comment(line),
            Some("v") => {
                let c: Vec<f64> = it.take(7).filter_map(|s| s.parse().ok()).collect();
                let p = if c.len() >= 3 { [c[0], c[1], c[2]] } else { [f64::NAN; 3] };
                if c.len() >= 6 {
                    // bileşenlerden biri 1'den büyükse 0-255 aralığı kabul edilir
                    let unit = c[3..6].iter().all(|&x| x <= 1.0);
                    b.vertex_colored(p, [to_u8(c[3], unit), to_u8(c[4], unit), to_u8(c[5], unit), 255]);
                } else {
                    b.vertex(p);
                }
            }
            // nokta bulutunda köşelerle aynı sırada yazılır
            Some("vn") => {
                let c: Vec<f32> = it.take(3).filter_map(|s| s.parse().ok()).collect();
                b.nrm.push(if c.len() == 3 { [c[0], c[1], c[2]] } else { [0.0; 3] });
            }
            Some("f") => {
                poly.clear();
                let n = b.pos.len() as i64;
                for tok in it {
                    // "i", "i/t", "i//n", "i/t/n"; negatif indeks sondan sayılır
                    let Ok(i) = tok.split('/').next().unwrap_or("").parse::<i64>() else { continue };
                    let k = if i < 0 { n + i } else { i - 1 };
                    if k >= 0 && k < n {
                        poly.push(k as usize);
                    }
                }
                b.polygon(&poly);
            }
            _ => {}
        }
    }
    b.finish("OBJ")
}

/// Yorum satırındaki birim: "units = meters", "unit: mm", "inches" ...
fn unit_from_comment(line: &str) -> Option<f64> {
    let l = line.to_ascii_lowercase();
    let after = &l[l.find("unit")?..];
    [("millimet", 1.0), ("mm", 1.0), ("centimet", 10.0), ("cm", 10.0), ("micron", 0.001), ("inch", 25.4), ("meter", 1000.0), ("metre", 1000.0)]
        .iter()
        .find(|(k, _)| after.contains(k))
        .map(|&(_, v)| v)
}

pub(super) fn write(m: &Mesh, colors: Option<&[Rgba]>) -> Vec<u8> {
    let mut s = String::with_capacity(m.vertices.len() * 40 + m.faces.len() * 24);
    let _ = writeln!(s, "# {}\n# Units = millimeters", super::SIGN);
    for (i, v) in m.vertices.iter().enumerate() {
        match colors.and_then(|c| c.get(i)) {
            Some(c) => {
                let _ = writeln!(s, "v {} {} {} {:.4} {:.4} {:.4}", v[0], v[1], v[2], c[0] as f32 / 255.0, c[1] as f32 / 255.0, c[2] as f32 / 255.0);
            }
            None => {
                let _ = writeln!(s, "v {} {} {}", v[0], v[1], v[2]);
            }
        }
    }
    for f in &m.faces {
        let _ = writeln!(s, "f {} {} {}", f[0] + 1, f[1] + 1, f[2] + 1);
    }
    s.into_bytes()
}
