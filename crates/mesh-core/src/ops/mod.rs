//! Ağ düzenleme işlemleri. Her işlem `&mut Mesh` alır, renkleri korur.

pub mod centre;
pub mod arrange;
pub mod boolean;
pub(crate) mod cap;
pub mod ends;
pub mod mend;
pub mod plate;
pub mod clay;
pub mod color;
pub mod connect;
pub mod cut;
pub mod decimate;
pub mod deform;
pub mod dims;
pub mod heal;
pub mod hollow;
pub mod imprint;
pub mod orient;
pub mod outline;
pub mod pattern;
pub mod refine;
pub mod join;
pub mod remesh;
pub mod repair;
pub mod rests;
pub mod scan;
pub mod rough;
pub mod round;
pub mod sculpt;
pub mod shapes;
pub mod sides;
pub mod smooth;
pub mod support;
pub mod text;
pub mod thread;
pub mod thicken;
pub mod transform;
pub mod untangle;
pub mod triangulate;
pub mod wrap;

use crate::mesh::Mesh;

/// Komşu köşe listesi (tekrarsız)
pub fn vertex_neighbors(m: &Mesh) -> Vec<Vec<u32>> {
    let mut adj: Vec<Vec<u32>> = vec![Vec::new(); m.vertices.len()];
    for f in &m.faces {
        for k in 0..3 {
            let (a, b) = (f[k], f[(k + 1) % 3]);
            adj[a as usize].push(b);
            adj[b as usize].push(a);
        }
    }
    for n in &mut adj {
        n.sort_unstable();
        n.dedup();
    }
    adj
}

/// Sınır kenarı üzerindeki köşeler (kenarı tek yüz kullanıyor)
pub fn boundary_vertices(m: &Mesh) -> Vec<bool> {
    let mut b = vec![false; m.vertices.len()];
    crate::topo::edge_groups(&m.faces, |g| {
        if let [(e, _)] = *g {
            b[(e >> 32) as usize] = true;
            b[(e & 0xffff_ffff) as usize] = true;
        }
    });
    b
}

/// İki ağı birleştirir (renk yoksa varsayılan renkle doldurulur)
pub fn append(dst: &mut Mesh, src: &Mesh) {
    let off = dst.vertices.len() as u32;
    if dst.face_colors.is_some() || src.face_colors.is_some() {
        let mut s = src.clone();
        let c = std::mem::take(s.to_face_colors());
        dst.to_face_colors().extend(c);
    } else if dst.colors.is_some() || src.colors.is_some() {
        let d = crate::mesh::DEFAULT_COLOR;
        let mut c = dst.colors.take().unwrap_or_else(|| vec![d; dst.vertices.len()]);
        c.extend(src.colors.clone().unwrap_or_else(|| vec![d; src.vertices.len()]));
        dst.colors = Some(c);
    }
    if dst.normals.is_some() || src.normals.is_some() {
        let mut n = dst.normals.take().unwrap_or_else(|| vec![[0.0; 3]; dst.vertices.len()]);
        n.extend(src.normals.clone().unwrap_or_else(|| vec![[0.0; 3]; src.vertices.len()]));
        dst.normals = Some(n);
    }
    dst.vertices.extend_from_slice(&src.vertices);
    dst.faces.extend(src.faces.iter().map(|f| [f[0] + off, f[1] + off, f[2] + off]));
}

/// Sınır döngüleri: her döngü, yüzlerdeki yönüyle (a→b) ardışık köşeler.
/// Deliği kapatan yüzler döngünün ters yönünde dolaşmalıdır.
pub fn boundary_loops(faces: &[[u32; 3]]) -> Vec<Vec<u32>> {
    use std::collections::HashMap;
    let mut count: HashMap<(u32, u32), u32> = HashMap::with_capacity(faces.len() * 2);
    for f in faces {
        for k in 0..3 {
            *count.entry(crate::stats::edge_key(f[k], f[(k + 1) % 3])).or_insert(0) += 1;
        }
    }
    let mut next: HashMap<u32, Vec<u32>> = HashMap::new();
    for f in faces {
        for k in 0..3 {
            let (a, b) = (f[k], f[(k + 1) % 3]);
            if count[&crate::stats::edge_key(a, b)] == 1 {
                next.entry(a).or_default().push(b);
            }
        }
    }
    let mut loops = Vec::new();
    // sıra her koşuda aynı olsun
    let mut starts: Vec<u32> = next.keys().copied().collect();
    starts.sort_unstable();
    for s in starts {
        while next.get(&s).is_some_and(|v| !v.is_empty()) {
            let mut lp = vec![s];
            let mut cur = s;
            let mut ok = false;
            for _ in 0..faces.len() * 3 + 3 {
                let Some(b) = next.get_mut(&cur).and_then(|v| v.pop()) else { break };
                if b == s {
                    ok = true;
                    break;
                }
                lp.push(b);
                cur = b;
            }
            if ok && lp.len() >= 3 {
                loops.push(lp);
            }
        }
    }
    loops
}
