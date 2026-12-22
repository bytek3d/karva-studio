//! OFF / COFF: renkli köşe (r g b [a]) okunur ve yazılır.

use super::raw::{text, to_u8, RawMesh};
use crate::mesh::{Mesh, Rgba};
use std::fmt::Write as _;

const MAX_ELEMS: usize = 50_000_000;
const MAX_POLY: usize = 4096;

pub(super) fn read(data: &[u8]) -> Result<Mesh, String> {
    let src = text(data);
    // yorumlar atılır; COFF'ta köşe satırındaki sayı adedi değişebildiği için satır satır okunur
    let mut lines = src.lines().map(|l| l.split('#').next().unwrap_or("").trim()).filter(|l| !l.is_empty());
    let first = lines.next().ok_or("OFF dosyası boş")?;
    let mut head_toks = first.split_whitespace();
    let head = head_toks.next().unwrap_or("");
    if !head.ends_with("OFF") {
        return Err("OFF başlığı bulunamadı".into());
    }
    let colored = head.contains('C');
    let normals = head.contains('N');
    // sayılar başlıkla aynı satırda olabilir
    let rest: Vec<&str> = head_toks.collect();
    let counts_line: Vec<f64> = if rest.len() >= 2 {
        rest.iter().filter_map(|s| s.parse().ok()).collect()
    } else {
        lines.next().ok_or("OFF köşe/yüz sayısı okunamadı")?.split_whitespace().filter_map(|s| s.parse().ok()).collect()
    };
    if counts_line.len() < 2 || counts_line[..2].iter().any(|x| !x.is_finite() || *x < 0.0) {
        return Err("OFF başlığında geçersiz köşe/yüz sayısı".into());
    }
    let (nv, nf) = (counts_line[0] as usize, counts_line[1] as usize);
    if nv > MAX_ELEMS || nf > MAX_ELEMS {
        return Err("OFF dosyası izin verilen boyutu aşıyor".into());
    }
    let mut b = RawMesh::default();
    for _ in 0..nv {
        let l = lines.next().ok_or("OFF köşe verisi eksik")?;
        let c: Vec<f64> = l.split_whitespace().filter_map(|s| s.parse().ok()).collect();
        if c.len() < 3 {
            return Err("OFF köşe verisi eksik".into());
        }
        let p = [c[0], c[1], c[2]];
        let k = if normals { 6 } else { 3 };
        if colored && c.len() >= k + 3 {
            let col = &c[k..];
            let unit = col.iter().take(3).all(|&x| x <= 1.0) && col.iter().take(3).any(|&x| x.fract() != 0.0);
            let a = col.get(3).map_or(255, |&a| to_u8(a, unit));
            b.vertex_colored(p, [to_u8(col[0], unit), to_u8(col[1], unit), to_u8(col[2], unit), a]);
        } else {
            b.vertex(p);
        }
    }
    let mut poly = Vec::new();
    for _ in 0..nf {
        let Some(l) = lines.next() else { break };
        let mut it = l.split_whitespace().filter_map(|s| s.parse::<f64>().ok());
        let Some(k) = it.next() else { continue };
        if !k.is_finite() || k < 0.0 {
            return Err("OFF yüz tanımı geçersiz".into());
        }
        poly.clear();
        poly.extend(it.take((k as usize).min(MAX_POLY)).filter(|i| i.is_finite() && *i >= 0.0).map(|i| i as usize));
        b.polygon(&poly);
    }
    b.finish("OFF")
}

pub(super) fn write(m: &Mesh, colors: Option<&[Rgba]>) -> Vec<u8> {
    let mut s = String::with_capacity(m.vertices.len() * 40 + m.faces.len() * 24);
    s.push_str(if colors.is_some() { "COFF\n" } else { "OFF\n" });
    let _ = writeln!(s, "# {}\n{} {} 0", super::SIGN, m.vertices.len(), m.faces.len());
    for (i, v) in m.vertices.iter().enumerate() {
        match colors.and_then(|c| c.get(i)) {
            Some(c) => {
                let _ = writeln!(s, "{} {} {} {} {} {} {}", v[0], v[1], v[2], c[0], c[1], c[2], c[3]);
            }
            None => {
                let _ = writeln!(s, "{} {} {}", v[0], v[1], v[2]);
            }
        }
    }
    for f in &m.faces {
        let _ = writeln!(s, "3 {} {} {}", f[0], f[1], f[2]);
    }
    s.into_bytes()
}
