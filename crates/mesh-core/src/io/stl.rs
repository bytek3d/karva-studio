//! STL: ikili ve ASCII. Renk taşımaz.

use crate::mesh::{cross, normalize, sub, Mesh};
use std::fmt::Write as _;

pub(super) fn read(data: &[u8]) -> Result<Mesh, String> {
    if data.len() >= 84 {
        let n = u32::from_le_bytes([data[80], data[81], data[82], data[83]]) as u64;
        if n > 0 && 84 + n * 50 == data.len() as u64 {
            return read_binary(&data[84..], n as usize);
        }
    }
    let head = &data[..data.len().min(512)];
    if String::from_utf8_lossy(head).trim_start().starts_with("solid") {
        return read_ascii(data);
    }
    // boyu tutmayan ikili dosya (sonunda fazladan bayt): sayılabildiği kadar üçgen okunur
    if data.len() >= 84 + 50 {
        let n = u32::from_le_bytes([data[80], data[81], data[82], data[83]]) as usize;
        let fit = (data.len() - 84) / 50;
        if n > 0 && n <= fit {
            return read_binary(&data[84..], n);
        }
    }
    Err("STL dosyası okunamadı (ikili ya da ASCII STL değil)".into())
}

fn read_binary(body: &[u8], n: usize) -> Result<Mesh, String> {
    let f = |c: &[u8], o: usize| f32::from_le_bytes([c[o], c[o + 1], c[o + 2], c[o + 3]]);
    let tris = body.chunks_exact(50).take(n).map(|c| {
        let v = |k: usize| {
            let o = 12 + k * 12;
            [f(c, o), f(c, o + 4), f(c, o + 8)]
        };
        [v(0), v(1), v(2)]
    });
    Mesh::from_triangle_soup(tris).map_err(|_| "STL dosyasında geçerli üçgen bulunamadı".into())
}

fn read_ascii(data: &[u8]) -> Result<Mesh, String> {
    let src = String::from_utf8_lossy(data);
    let mut tris = Vec::new();
    let mut cur: Vec<[f32; 3]> = Vec::with_capacity(3);
    for line in src.lines() {
        let t = line.trim();
        if t.starts_with("outer loop") || t.starts_with("endfacet") {
            cur.clear();
        } else if let Some(rest) = t.strip_prefix("vertex") {
            let c: Vec<f32> = rest.split_whitespace().take(3).filter_map(|s| s.parse().ok()).collect();
            if c.len() == 3 {
                cur.push([c[0], c[1], c[2]]);
                if cur.len() == 3 {
                    tris.push([cur[0], cur[1], cur[2]]);
                    cur.clear();
                }
            }
        }
    }
    Mesh::from_triangle_soup(tris.into_iter()).map_err(|_| "ASCII STL dosyasında geçerli üçgen bulunamadı".into())
}

/// 80 baytlık başlık: yazdırılabilir ASCII, "solid" ile başlamaz (bazı programlar ASCII sanar)
fn header() -> [u8; 80] {
    let mut h = [b' '; 80];
    let tag = concat!("Karva Studio ", env!("CARGO_PKG_VERSION"), " binary STL").as_bytes();
    h[..tag.len()].copy_from_slice(tag);
    h
}

pub(super) fn write_binary(m: &Mesh) -> Vec<u8> {
    let mut b = Vec::with_capacity(84 + m.faces.len() * 50);
    b.extend_from_slice(&header());
    b.extend_from_slice(&(m.faces.len() as u32).to_le_bytes());
    for f in 0..m.faces.len() {
        let t = m.tri(f);
        let n = normalize(cross(sub(t[1], t[0]), sub(t[2], t[0])));
        for v in std::iter::once(n).chain(t) {
            for c in v {
                b.extend_from_slice(&c.to_le_bytes());
            }
        }
        b.extend_from_slice(&[0, 0]);
    }
    b
}

pub(super) fn write_ascii(m: &Mesh) -> Vec<u8> {
    let mut s = String::with_capacity(m.faces.len() * 260);
    let _ = writeln!(s, "solid {}", super::SIGN);
    for f in 0..m.faces.len() {
        let t = m.tri(f);
        let n = normalize(cross(sub(t[1], t[0]), sub(t[2], t[0])));
        let _ = writeln!(s, "  facet normal {:e} {:e} {:e}\n    outer loop", n[0], n[1], n[2]);
        for v in t {
            let _ = writeln!(s, "      vertex {:e} {:e} {:e}", v[0], v[1], v[2]);
        }
        s.push_str("    endloop\n  endfacet\n");
    }
    let _ = writeln!(s, "endsolid {}", super::SIGN);
    s.into_bytes()
}
