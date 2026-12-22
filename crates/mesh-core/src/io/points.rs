//! Nokta bulutu biçimleri: XYZ/PTS/ASC (sütunlu metin) ve PCD (ascii, binary, binary_compressed).

use super::raw::{text, to_u8, RawMesh};
use crate::mesh::Mesh;

/// Sütunların anlamı satırlardan çıkarılır: x y z [şiddet] [r g b] [nx ny nz]
pub(super) fn read_xyz(data: &[u8]) -> Result<Mesh, String> {
    let src = text(data);
    let mut rows: Vec<f64> = Vec::new();
    let mut cols = 0;
    let mut row = Vec::with_capacity(12);
    for line in src.lines() {
        row.clear();
        let mut ok = true;
        for s in line.split(|c: char| c.is_whitespace() || c == ',' || c == ';').filter(|s| !s.is_empty()) {
            match s.parse::<f64>() {
                Ok(v) => row.push(v),
                Err(_) => {
                    ok = false;
                    break;
                }
            }
        }
        // başlık, yorum ve PTS'nin nokta sayısı satırı atlanır
        if !ok || row.len() < 3 {
            continue;
        }
        if cols == 0 {
            cols = row.len();
        }
        if row.len() == cols {
            rows.extend_from_slice(&row);
        }
    }
    if cols == 0 {
        return Err("Dosyada nokta bulunamadı".into());
    }
    let n = rows.len() / cols;
    let sample = || (0..n).step_by((n / 500).max(1)).map(|i| &rows[i * cols..(i + 1) * cols]);
    let unit = |c: usize| c + 3 <= cols && sample().filter(|r| (r[c..c + 3].iter().map(|x| x * x).sum::<f64>() - 1.0).abs() < 0.05).count() * 10 > sample().count() * 9;
    let bytes = |c: usize| c + 3 <= cols && sample().all(|r| r[c..c + 3].iter().all(|x| (0.0..=255.0).contains(x)));
    let nrm = (3..cols).find(|&c| unit(c));
    // renk normalle çakışmayan ilk üçlü; 4 ya da 7 sütunda dördüncü sütun şiddettir
    let first = if cols == 4 || cols == 7 || cols == 10 { 4 } else { 3 };
    let col = [first, first + 3].into_iter().find(|&c| nrm.is_none_or(|n| c + 3 <= n || c >= n + 3) && bytes(c));
    let small = col.is_some_and(|c| sample().all(|r| r[c..c + 3].iter().all(|x| *x <= 1.0)));
    let mut b = RawMesh::default();
    for r in rows.chunks_exact(cols) {
        let p = [r[0], r[1], r[2]];
        match col {
            Some(c) => b.vertex_colored(p, [to_u8(r[c], small), to_u8(r[c + 1], small), to_u8(r[c + 2], small), 255]),
            None => b.vertex(p),
        }
        if let Some(c) = nrm {
            b.nrm.push([r[c] as f32, r[c + 1] as f32, r[c + 2] as f32]);
        }
    }
    b.finish("XYZ")
}

/// PCD'nin LZF sıkıştırması
fn unlzf(src: &[u8], len: usize) -> Option<Vec<u8>> {
    let mut out: Vec<u8> = Vec::with_capacity(len.min(1 << 30));
    let mut i = 0;
    while i < src.len() {
        let c = src[i] as usize;
        i += 1;
        if c < 32 {
            out.extend_from_slice(src.get(i..i + c + 1)?);
            i += c + 1;
        } else {
            let mut n = c >> 5;
            if n == 7 {
                n += *src.get(i)? as usize;
                i += 1;
            }
            let back = ((c & 31) << 8) + *src.get(i)? as usize + 1;
            i += 1;
            let from = out.len().checked_sub(back)?;
            for k in 0..n + 2 {
                out.push(out[from + k]);
            }
        }
        if out.len() > len {
            return None;
        }
    }
    (out.len() == len).then_some(out)
}

pub(super) fn read_pcd(data: &[u8]) -> Result<Mesh, String> {
    struct Field {
        name: String,
        size: usize,
        kind: u8,
        count: usize,
    }
    let bad = || "PCD dosyası bozuk ya da eksik".to_string();
    let (mut fields, mut points, mut mode) = (Vec::<Field>::new(), 0usize, String::new());
    let mut at = 0;
    while mode.is_empty() {
        let end = at + data.get(at..).and_then(|d| d.iter().position(|&c| c == b'\n')).ok_or_else(bad)?;
        let line = text(&data[at..end]).trim().to_string();
        at = end + 1;
        let mut w = line.split_whitespace();
        let key = w.next().unwrap_or("").to_ascii_uppercase();
        let v: Vec<&str> = w.collect();
        let num = |i: usize| v.get(i).and_then(|s| s.parse::<usize>().ok());
        match key.as_str() {
            "FIELDS" => fields = v.iter().map(|s| Field { name: s.to_ascii_lowercase(), size: 4, kind: b'F', count: 1 }).collect(),
            "SIZE" => fields.iter_mut().enumerate().for_each(|(i, f)| f.size = num(i).unwrap_or(4)),
            "TYPE" => fields.iter_mut().enumerate().for_each(|(i, f)| f.kind = v.get(i).map_or(b'F', |s| s.as_bytes()[0])),
            "COUNT" => fields.iter_mut().enumerate().for_each(|(i, f)| f.count = num(i).unwrap_or(1)),
            "POINTS" => points = num(0).ok_or_else(bad)?,
            "DATA" => mode = v.first().ok_or_else(bad)?.to_ascii_lowercase(),
            _ => {}
        }
    }
    if fields.iter().any(|f| !matches!(f.size, 1 | 2 | 4 | 8) || f.count > 4096) {
        return Err(bad());
    }
    let find = |n: &str| fields.iter().position(|f| f.name == n);
    let want = [find("x"), find("y"), find("z"), find("rgb").or(find("rgba")), find("normal_x"), find("normal_y"), find("normal_z")];
    if want[..3].iter().any(|w| w.is_none()) {
        return Err("PCD dosyasında x/y/z yok".into());
    }
    let read = |b: &[u8], f: &Field| -> f64 {
        let mut a = [0u8; 8];
        a[..f.size].copy_from_slice(&b[..f.size]);
        let u = u64::from_le_bytes(a);
        match (f.kind, f.size) {
            (b'F', 8) => f64::from_bits(u),
            (b'F', _) => f32::from_bits(u as u32) as f64,
            (b'I', 1) => u as i8 as f64,
            (b'I', 2) => u as i16 as f64,
            (b'I', 4) => u as i32 as f64,
            _ => u as f64,
        }
    };
    let mut b = RawMesh::default();
    let mut put = |v: [f64; 7]| {
        if !v[..3].iter().all(|x| x.is_finite()) {
            return;
        }
        let p = [v[0], v[1], v[2]];
        match want[3] {
            // renk tek sayıya paketlidir: gerçel ise bitleri, tam sayı ise değeri
            Some(i) => {
                let c = if fields[i].kind == b'F' { (v[3] as f32).to_bits() } else { v[3] as u32 };
                b.vertex_colored(p, [(c >> 16) as u8, (c >> 8) as u8, c as u8, 255]);
            }
            None => b.vertex(p),
        }
        if want[4..].iter().all(|w| w.is_some()) {
            b.nrm.push([v[4] as f32, v[5] as f32, v[6] as f32]);
        }
    };
    let stride: usize = fields.iter().map(|f| f.size * f.count).sum();
    let mut off = Vec::new();
    fields.iter().fold(0, |s, f| {
        off.push(s);
        s + f.size * f.count
    });
    match mode.as_str() {
        "ascii" => {
            let mut col = Vec::new();
            fields.iter().fold(0, |s, f| {
                col.push(s);
                s + f.count
            });
            for line in text(&data[at..]).lines() {
                let w: Vec<&str> = line.split_whitespace().collect();
                put(want.map(|i| i.and_then(|i| w.get(col[i])?.parse().ok()).unwrap_or(f64::NAN)));
            }
        }
        "binary" => {
            let body = &data[at..];
            if points.checked_mul(stride).is_none_or(|n| n > body.len()) {
                return Err(bad());
            }
            for r in body.chunks_exact(stride).take(points) {
                put(want.map(|i| i.map_or(f64::NAN, |i| read(&r[off[i]..], &fields[i]))));
            }
        }
        "binary_compressed" => {
            let size = |i: usize| data.get(at + i..at + i + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize).ok_or_else(bad);
            let (packed, full) = (size(0)?, size(4)?);
            let body = unlzf(data.get(at + 8..at + 8 + packed).ok_or_else(bad)?, full).ok_or_else(bad)?;
            if points.checked_mul(stride).is_none_or(|n| n > full) {
                return Err(bad());
            }
            // alanlar arka arkaya: önce bütün x'ler, sonra bütün y'ler…
            for k in 0..points {
                put(want.map(|i| i.map_or(f64::NAN, |i| read(&body[off[i] * points + k * fields[i].size * fields[i].count..], &fields[i]))));
            }
        }
        _ => return Err(format!("PCD türü desteklenmiyor: {mode}")),
    }
    b.finish("PCD")
}

#[cfg(test)]
mod tests {
    use crate::io::{load_bytes, Format};

    #[test]
    fn xyz_columns() {
        let row = |extra: &str| (0..20).map(|i| format!("{} {} {}{extra}\n", i, i * 2 % 7, i * i % 11)).collect::<String>();
        let get = |s: String| load_bytes(s.as_bytes(), Some(Format::Xyz)).unwrap();
        let m = get(row(""));
        assert_eq!((m.vertices.len(), m.faces.len(), m.colors.is_some(), m.normals.is_some()), (20, 0, false, false));
        // PTS: sayı satırı + şiddet + renk
        let m = get(format!("20\n{}", row(" -900 10 20 250")));
        assert_eq!((m.vertices.len(), m.colors.unwrap()[3]), (20, [10, 20, 250, 255]));
        let m = get(format!("//X,Y,Z\n{}", row(" 0 0.6 -0.8").replace(' ', ",")));
        assert_eq!((m.colors.is_some(), m.normals.unwrap()[2]), (false, [0.0, 0.6, -0.8]));
        let m = get(row(" 0 0 255 0 0 1"));
        assert_eq!((m.colors.unwrap()[0], m.normals.unwrap()[0]), ([0, 0, 255, 255], [0., 0., 1.]));
    }

    #[test]
    fn pcd_kinds() {
        let n = 16;
        let head = |mode: &str| format!("# .PCD\nVERSION 0.7\nFIELDS x y z rgb\nSIZE 4 4 4 4\nTYPE F F F U\nCOUNT 1 1 1 1\nWIDTH {n}\nHEIGHT 1\nPOINTS {n}\nDATA {mode}\n");
        let p = |i: usize| [i as f32, (i * i % 5) as f32, (i % 3) as f32];
        let rgb = 0x00FF8001u32;
        let mut bin = head("binary").into_bytes();
        let mut asc = head("ascii");
        let mut soa = Vec::new();
        for i in 0..n {
            p(i).iter().for_each(|c| bin.extend(c.to_le_bytes()));
            bin.extend(rgb.to_le_bytes());
            asc += &format!("{} {} {} {rgb}\n", p(i)[0], p(i)[1], p(i)[2]);
        }
        (0..3).for_each(|c| (0..n).for_each(|i| soa.extend(p(i)[c].to_le_bytes())));
        (0..n).for_each(|_| soa.extend(rgb.to_le_bytes()));
        // renk sütunu geri başvuruyla sıkışır: ilk 4 bayt + 60 baytlık kopya
        let cut = soa.len() - 60;
        let mut lz = Vec::new();
        for c in soa[..cut].chunks(32) {
            lz.push(c.len() as u8 - 1);
            lz.extend(c);
        }
        lz.extend([7 << 5, 60 - 2 - 7, 3]);
        let mut comp = head("binary_compressed").into_bytes();
        comp.extend((lz.len() as u32).to_le_bytes());
        comp.extend((soa.len() as u32).to_le_bytes());
        comp.extend(lz);
        for d in [bin, asc.into_bytes(), comp] {
            let m = load_bytes(&d, Some(Format::Pcd)).unwrap();
            assert_eq!(m.vertices, (0..n).map(p).collect::<Vec<_>>());
            assert_eq!(m.colors.unwrap()[n - 1], [255, 128, 1, 255]);
        }
        assert!(load_bytes(&head("binary").into_bytes(), Some(Format::Pcd)).is_err());
    }
}
