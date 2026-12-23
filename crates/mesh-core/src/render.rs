//! Yazılım çizici: GPU olmadan modelin küçük resmini çizer (Gezgin küçük resmi, fareyle önizleme, Linux thumbnailer).
//! Dik izdüşüm, z-tamponu, 2x süper örnekleme. Çıktı düz (ön çarpımsız) RGBA, satırlar yukarıdan aşağı.

use crate::mesh::{cross, dot, normalize, sub, Mesh};

#[derive(Debug, Clone, Copy)]
pub struct View {
    /// Z ekseni etrafında dönüş (radyan)
    pub yaw: f32,
    /// yukarıdan bakış açısı (radyan, + yukarıdan)
    pub pitch: f32,
    /// 1 = model kareye sığar
    pub zoom: f32,
    /// ekran kesrinde kaydırma (-1..1)
    pub pan: [f32; 2],
}

impl Default for View {
    /// Uygulamadaki "3D" bakışıyla aynı: önden-sağdan, yukarıdan
    fn default() -> Self {
        Self { yaw: 0.69, pitch: 0.52, zoom: 1.0, pan: [0.0, 0.0] }
    }
}

pub struct Image {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// Renksiz modelin rengi (uygulamadaki ile aynı)
const BASE: [f32; 3] = [0.71, 0.73, 0.75];

/// Modeli `size`x`size` kareye çizer; zemin saydam.
pub fn render(m: &Mesh, size: u32, view: &View) -> Image {
    let ss = if size <= 512 { 2 } else { 1 };
    let n = (size * ss) as usize;
    let mut color = vec![[0f32; 4]; n * n];
    let mut depth = vec![f32::INFINITY; n * n];
    if !m.vertices.is_empty() && n > 0 {
        raster(m, n, view, &mut color, &mut depth);
    }
    // süper örnekten indir
    let s = size as usize;
    let k = ss as usize;
    let mut rgba = vec![0u8; s * s * 4];
    for y in 0..s {
        for x in 0..s {
            let mut acc = [0f32; 4];
            for dy in 0..k {
                for dx in 0..k {
                    let c = color[(y * k + dy) * n + x * k + dx];
                    // ön çarpımlı topla
                    acc[0] += c[0] * c[3];
                    acc[1] += c[1] * c[3];
                    acc[2] += c[2] * c[3];
                    acc[3] += c[3];
                }
            }
            let a = acc[3] / (k * k) as f32;
            let o = (y * s + x) * 4;
            if a > 0.0 {
                for i in 0..3 {
                    rgba[o + i] = (acc[i] / acc[3] * 255.0).round().clamp(0.0, 255.0) as u8;
                }
            }
            rgba[o + 3] = (a * 255.0).round() as u8;
        }
    }
    Image { width: size, height: size, rgba }
}

fn raster(m: &Mesh, n: usize, view: &View, color: &mut [[f32; 4]], depth: &mut [f32]) {
    // kamera tabanı: Z yukarı; ileri = bakış yönü (kameradan modele)
    let (cy, sy) = (view.yaw.cos(), view.yaw.sin());
    let (cp, sp) = (view.pitch.cos(), view.pitch.sin());
    // kameranın bulunduğu yön (modelden kameraya)
    let eye = [sy * cp, -cy * cp, sp];
    let right = normalize(cross([0.0, 0.0, 1.0], eye));
    let right = if right == [0.0, 0.0, 1.0] { [1.0, 0.0, 0.0] } else { right };
    let up = cross(eye, right);

    let bb = m.aabb();
    let c = bb.center();
    // sığdırma: köşelerin izdüşüm genişliği
    let mut ext = 1e-6f32;
    for v in &m.vertices {
        let d = sub(*v, c);
        ext = ext.max(dot(d, right).abs()).max(dot(d, up).abs());
    }
    let scale = (n as f32 * 0.5 * 0.92 / ext) * view.zoom.max(0.01);
    let half = n as f32 * 0.5;
    let px = |p: [f32; 3]| -> [f32; 3] {
        let d = sub(p, c);
        [
            half + dot(d, right) * scale + view.pan[0] * half,
            half - dot(d, up) * scale - view.pan[1] * half,
            -dot(d, eye), // büyük = uzak
        ]
    };
    let sp: Vec<[f32; 3]> = m.vertices.iter().map(|&v| px(v)).collect();
    // ışıklar kameraya bağlı: sol üst ana ışık + karşıdan dolgu
    let key = normalize([
        eye[0] * 0.8 + right[0] * -0.35 + up[0] * 0.55,
        eye[1] * 0.8 + right[1] * -0.35 + up[1] * 0.55,
        eye[2] * 0.8 + right[2] * -0.35 + up[2] * 0.55,
    ]);
    if m.faces.is_empty() {
        // nokta bulutu: her nokta küçük kare; yönü bilinmiyorsa derinliğe göre koyulaşır
        let r = (n as f32 / (m.vertices.len() as f32).sqrt() * 0.7).clamp(0.5, n as f32 / 60.0);
        for (i, q) in sp.iter().enumerate() {
            let lum = match m.normals.as_ref().map(|x| x[i]).filter(|x| *x != [0.0; 3]) {
                Some(x) => shade_point(x, eye, key),
                None => 0.75 - 0.35 * (q[2] / ext).clamp(-1.0, 1.0),
            };
            let c = m.colors.as_ref().map_or(BASE, |c| [0, 1, 2].map(|k| c[i][k] as f32 / 255.0));
            let span = |x: f32| ((x - r).round().max(0.0) as usize)..((x + r).round().clamp(0.0, n as f32) as usize);
            for y in span(q[1]) {
                for x in span(q[0]) {
                    let o = y * n + x;
                    if q[2] < depth[o] {
                        depth[o] = q[2];
                        color[o] = [lin_to_srgb(srgb_to_lin_f(c[0]) * lum), lin_to_srgb(srgb_to_lin_f(c[1]) * lum), lin_to_srgb(srgb_to_lin_f(c[2]) * lum), 1.0];
                    }
                }
            }
        }
        return;
    }
    let colors = m.colors.as_deref();
    let face_colors = m.face_colors.as_deref();
    // yumuşak gölgeleme: köşe normali yüz normalinden 30°'den az sapıyorsa köşe normali (keskin kenar korunur)
    let vn = m.vertex_normals();
    const CREASE: f32 = 0.866;
    let shade = |n: [f32; 3]| -> (f32, f32) {
        let n = if dot(n, eye) < 0.0 { [-n[0], -n[1], -n[2]] } else { n };
        let diff = dot(n, key).max(0.0);
        let fill = dot(n, eye).max(0.0);
        let h = normalize([key[0] + eye[0], key[1] + eye[1], key[2] + eye[2]]);
        let spec = dot(n, h).max(0.0).powi(32) * 0.22;
        (0.20 + diff * 0.62 + fill * 0.28, spec)
    };

    for (fi, f) in m.faces.iter().enumerate() {
        let [a, b, cc] = [sp[f[0] as usize], sp[f[1] as usize], sp[f[2] as usize]];
        let area = (b[0] - a[0]) * (cc[1] - a[1]) - (b[1] - a[1]) * (cc[0] - a[0]);
        if area.abs() < 1e-9 {
            continue;
        }
        let fnrm = m.face_normal(fi);
        let corner = |i: u32| {
            let v = vn[i as usize];
            shade(if dot(v, fnrm) > CREASE { v } else { fnrm })
        };
        let (l0, l1, l2) = (corner(f[0]), corner(f[1]), corner(f[2]));
        let base = |i: u32| -> [f32; 3] {
            match face_colors.map(|c| &c[fi]).or_else(|| colors.and_then(|c| c.get(i as usize))) {
                // siyah malzemede de yüzler ayırt edilsin: taban aydınlık
                Some(c) => [0, 1, 2].map(|k| 0.03 + 0.97 * srgb_to_lin(c[k])),
                None => [srgb_to_lin_f(BASE[0]), srgb_to_lin_f(BASE[1]), srgb_to_lin_f(BASE[2])],
            }
        };
        let (c0, c1, c2) = (base(f[0]), base(f[1]), base(f[2]));

        let minx = a[0].min(b[0]).min(cc[0]).floor().max(0.0) as i32;
        let maxx = a[0].max(b[0]).max(cc[0]).ceil().min(n as f32 - 1.0) as i32;
        let miny = a[1].min(b[1]).min(cc[1]).floor().max(0.0) as i32;
        let maxy = a[1].max(b[1]).max(cc[1]).ceil().min(n as f32 - 1.0) as i32;
        if minx > maxx || miny > maxy {
            continue;
        }
        let inv = 1.0 / area;
        for y in miny..=maxy {
            let fy = y as f32 + 0.5;
            for x in minx..=maxx {
                let fx = x as f32 + 0.5;
                let w0 = ((b[0] - fx) * (cc[1] - fy) - (b[1] - fy) * (cc[0] - fx)) * inv;
                let w1 = ((cc[0] - fx) * (a[1] - fy) - (cc[1] - fy) * (a[0] - fx)) * inv;
                let w2 = 1.0 - w0 - w1;
                if w0 < -1e-5 || w1 < -1e-5 || w2 < -1e-5 {
                    continue;
                }
                let z = w0 * a[2] + w1 * b[2] + w2 * cc[2];
                let i = y as usize * n + x as usize;
                if z >= depth[i] {
                    continue;
                }
                depth[i] = z;
                let mut out = [0f32; 4];
                let lum = w0 * l0.0 + w1 * l1.0 + w2 * l2.0;
                let spec = w0 * l0.1 + w1 * l1.1 + w2 * l2.1;
                for k in 0..3 {
                    let lin = (w0 * c0[k] + w1 * c1[k] + w2 * c2[k]) * lum + spec;
                    out[k] = lin_to_srgb(lin);
                }
                out[3] = 1.0;
                color[i] = out;
            }
        }
    }
}

fn shade_point(n: [f32; 3], eye: [f32; 3], key: [f32; 3]) -> f32 {
    let n = if dot(n, eye) < 0.0 { n.map(|x| -x) } else { n };
    0.20 + dot(n, key).max(0.0) * 0.62 + dot(n, eye).max(0.0) * 0.28
}

#[inline]
fn srgb_to_lin(c: u8) -> f32 {
    srgb_to_lin_f(c as f32 / 255.0)
}

#[inline]
fn srgb_to_lin_f(c: f32) -> f32 {
    c.powf(2.2)
}

#[inline]
fn lin_to_srgb(c: f32) -> f32 {
    c.clamp(0.0, 1.0).powf(1.0 / 2.2)
}

/// En küçük PNG kodlayıcı (RGBA 8 bit, deflate miniz_oxide ile)
pub fn encode_png(img: &Image) -> Vec<u8> {
    fn chunk(out: &mut Vec<u8>, ty: &[u8; 4], data: &[u8]) {
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        let start = out.len();
        out.extend_from_slice(ty);
        out.extend_from_slice(data);
        let crc = crate::io::crc32(&out[start..]);
        out.extend_from_slice(&crc.to_be_bytes());
    }
    let (w, h) = (img.width as usize, img.height as usize);
    let mut raw = Vec::with_capacity((w * 4 + 1) * h);
    for y in 0..h {
        raw.push(0); // süzgeç yok
        raw.extend_from_slice(&img.rgba[y * w * 4..(y + 1) * w * 4]);
    }
    let z = miniz_oxide::deflate::compress_to_vec_zlib(&raw, 6);
    let mut out = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&img.width.to_be_bytes());
    ihdr.extend_from_slice(&img.height.to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
    chunk(&mut out, b"IHDR", &ihdr);
    chunk(&mut out, b"IDAT", &z);
    chunk(&mut out, b"IEND", &[]);
    out
}

/// 8 bit RGBA, geçmesiz PNG: (en, boy, RGBA). Uygulamanın kendi görselleri için
pub fn decode_png(d: &[u8]) -> Option<(usize, usize, Vec<u8>)> {
    let int = |at: usize| Some(u32::from_be_bytes(d.get(at..at + 4)?.try_into().ok()?) as usize);
    if d.get(24..29)? != [8, 6, 0, 0, 0] {
        return None;
    }
    let (w, h) = (int(16)?, int(20)?);
    let (mut at, mut z) = (8, Vec::new());
    while let Some(n) = int(at) {
        if d.get(at + 4..at + 8)? == b"IDAT" {
            z.extend_from_slice(d.get(at + 8..at + 8 + n)?);
        }
        at += n + 12;
    }
    let raw = miniz_oxide::inflate::decompress_to_vec_zlib(&z).ok()?;
    let row = w * 4;
    if raw.len() != (row + 1) * h {
        return None;
    }
    let mut out = vec![0u8; row * h];
    for y in 0..h {
        let line = &raw[y * (row + 1)..(y + 1) * (row + 1)];
        for x in 0..row {
            let a = if x >= 4 { out[y * row + x - 4] } else { 0 } as i32;
            let b = if y > 0 { out[(y - 1) * row + x] } else { 0 } as i32;
            let c = if x >= 4 && y > 0 { out[(y - 1) * row + x - 4] } else { 0 } as i32;
            let add = match line[0] {
                0 => 0,
                1 => a,
                2 => b,
                3 => (a + b) / 2,
                4 => {
                    let (p, q, r) = ((b - c).abs(), (a - c).abs(), (a + b - 2 * c).abs());
                    if p <= q && p <= r { a } else if q <= r { b } else { c }
                }
                _ => return None,
            };
            out[y * row + x] = line[x + 1].wrapping_add(add as u8);
        }
    }
    Some((w, h, out))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn png_reads_back() {
        // toplamlar başka bir okuyucuyla alındı
        for (d, sum) in [(&include_bytes!("../../../assets/bytek-dark.png")[..], 15301882u64), (include_bytes!("../../../assets/bytek-light.png"), 8015611)] {
            let (w, h, p) = decode_png(d).unwrap();
            assert_eq!((w, h, p.len()), (435, 112, 435 * 112 * 4));
            assert_eq!(p.iter().map(|&x| x as u64).sum::<u64>(), sum);
        }
        assert!(decode_png(b"bozuk").is_none());
    }
    use crate::io::tests::cube;

    #[test]
    fn renders_cube() {
        let img = render(&cube(), 64, &View::default());
        assert_eq!(img.rgba.len(), 64 * 64 * 4);
        let opaque = img.rgba.chunks(4).filter(|p| p[3] == 255).count();
        // küp karenin önemli bir kısmını kaplamalı, köşeler saydam kalmalı
        assert!(opaque > 64 * 64 / 4, "{opaque}");
        assert_eq!(img.rgba[3], 0);
        // üç görünür yüz farklı aydınlıkta olmalı
        let mut tones: Vec<u8> = img.rgba.chunks(4).filter(|p| p[3] == 255).map(|p| p[0] / 8).collect();
        tones.sort();
        tones.dedup();
        assert!(tones.len() >= 3);
    }

    #[test]
    fn empty_mesh_is_transparent() {
        let img = render(&Mesh::default(), 16, &View::default());
        assert!(img.rgba.chunks(4).all(|p| p[3] == 0));
    }

    #[test]
    fn png_header() {
        let p = encode_png(&render(&cube(), 32, &View::default()));
        assert_eq!(&p[..8], &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]);
        assert_eq!(&p[p.len() - 8..p.len() - 4], b"IEND");
    }
}

/// Gözle denetim: `cargo test -p mesh-core png_dump -- --ignored` → hedef klasörüne PNG yazar
#[cfg(test)]
#[test]
#[ignore]
fn png_dump() {
    let dir = std::env::var("DUMP_DIR").unwrap_or_else(|_| std::env::temp_dir().to_string_lossy().into());
    for f in std::env::var("DUMP_FILES").unwrap_or_default().split(';').filter(|s| !s.is_empty()) {
        let m = crate::io::load(std::path::Path::new(f)).unwrap();
        // DUMP_VIEW="yaw,pitch,zoom,panx,pany,boy" ile yakından bakılır
        let v: Vec<f32> = std::env::var("DUMP_VIEW").unwrap_or_default().split(',').filter_map(|x| x.parse().ok()).collect();
        let (view, size) = if let [yaw, pitch, zoom, x, y, size] = v[..] { (View { yaw, pitch, zoom, pan: [x, y] }, size as u32) } else { (View::default(), 256) };
        let png = encode_png(&render(&m, size, &view));
        let out = std::path::Path::new(&dir).join(format!("{}.png", std::path::Path::new(f).file_stem().unwrap().to_string_lossy()));
        std::fs::write(&out, png).unwrap();
        println!("{}", out.display());
    }
}
