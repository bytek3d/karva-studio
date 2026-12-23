//! 3B dosya okuma / yazma: STL, OBJ, PLY, OFF, 3MF (STEP ayrı: `crate::step`).
//! Okunan model mm'ye çevrilir, çokgenler yelpaze ile üçgenlenir, köşeler 1 mikronda kaynaklanır.

pub mod quick;
mod obj;
mod off;
mod ply;
mod points;
mod raw;
mod stl;
mod threemf;
mod zip;

pub use zip::{crc32, read_entries, write_entries};

use crate::mesh::Mesh;
use serde::{Deserialize, Serialize};
use std::path::Path;

/// Kaydedilen dosyalardaki imza: program adı ve sürümü (kök Cargo.toml)
const SIGN: &str = concat!("Karva Studio ", env!("CARGO_PKG_VERSION"));

const NO_FACES: &str = "Kaydedilecek yüzey yok. Nokta bulutunu önce Taramadan katı aracıyla gövdeye çevirin.";

/// Okunabilen uzantılar (STEP dahil)
pub const READ_EXTENSIONS: &[&str] = &["stl", "obj", "ply", "off", "3mf", "step", "stp", "xyz", "pts", "asc", "pcd"];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Format {
    Stl,
    Obj,
    Ply,
    Off,
    #[serde(rename = "3mf")]
    ThreeMf,
    Step,
    /// sütunlu metin nokta bulutu
    Xyz,
    Pcd,
}

impl Format {
    pub fn from_path(path: &Path) -> Option<Self> {
        let e = path.extension()?.to_str()?.to_ascii_lowercase();
        Self::from_ext(&e)
    }

    pub fn from_ext(e: &str) -> Option<Self> {
        Some(match e.trim_start_matches('.').to_ascii_lowercase().as_str() {
            "stl" => Self::Stl,
            "obj" => Self::Obj,
            "ply" => Self::Ply,
            "off" => Self::Off,
            "3mf" => Self::ThreeMf,
            "step" | "stp" => Self::Step,
            "xyz" | "pts" | "asc" => Self::Xyz,
            "pcd" => Self::Pcd,
            _ => return None,
        })
    }

    pub fn ext(self) -> &'static str {
        match self {
            Self::Stl => "stl",
            Self::Obj => "obj",
            Self::Ply => "ply",
            Self::Off => "off",
            Self::ThreeMf => "3mf",
            Self::Step => "step",
            Self::Xyz => "xyz",
            Self::Pcd => "pcd",
        }
    }

    /// Bu biçim köşe rengini taşıyabilir mi
    pub fn supports_color(self) -> bool {
        matches!(self, Self::Obj | Self::Ply | Self::Off | Self::ThreeMf)
    }

    /// Yazılabilir mi (STEP ve nokta bulutları yalnız okunur)
    pub fn writable(self) -> bool {
        !matches!(self, Self::Step | Self::Xyz | Self::Pcd)
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SaveOptions {
    /// STL / PLY için metin biçimi
    pub ascii: bool,
    /// renk yazılsın mı (biçim destekliyorsa)
    pub no_colors: bool,
}

pub fn is_step(path: &Path) -> bool {
    Format::from_path(path) == Some(Format::Step)
}

pub fn is_supported(path: &Path) -> bool {
    Format::from_path(path).is_some()
}

/// Dosyayı okur. STEP bu işlevle okunmaz (ayrı işlemde çevrilir), hata döner.
pub fn load(path: &Path) -> Result<Mesh, String> {
    let data = std::fs::read(path).map_err(|e| format!("Dosya açılamadı: {e}"))?;
    load_bytes(&data, Format::from_path(path))
}

/// Dosyadaki modeller: (ad, ağ). 3MF'de tabladaki her nesne ayrı, diğer biçimlerde tek model.
pub fn load_parts(path: &Path) -> Result<Vec<(String, Mesh)>, String> {
    if Format::from_path(path) != Some(Format::ThreeMf) {
        return Ok(vec![(String::new(), load(path)?)]);
    }
    threemf::read_parts(&std::fs::read(path).map_err(|e| format!("Dosya açılamadı: {e}"))?)
}

/// Modelleri 3MF'ye ayrı nesneler olarak yazar
pub fn save_parts(parts: &[(&str, &Mesh)], path: &Path, opt: &SaveOptions) -> Result<(), String> {
    if parts.iter().all(|p| p.1.is_empty()) {
        return Err(NO_FACES.into());
    }
    write_file(path, Format::ThreeMf, &threemf::write(parts, !opt.no_colors)?)
}

/// Bellekteki veriyi okur; biçim verilmez ya da tanınmazsa içerikten tahmin edilir.
pub fn load_bytes(data: &[u8], fmt: Option<Format>) -> Result<Mesh, String> {
    let fmt = fmt.unwrap_or_else(|| sniff(data));
    match fmt {
        Format::Stl => stl::read(data),
        Format::Obj => obj::read(data),
        Format::Ply => ply::read(data),
        Format::Off => off::read(data),
        Format::ThreeMf => threemf::read(data),
        Format::Xyz => points::read_xyz(data),
        Format::Pcd => points::read_pcd(data),
        Format::Step => Err("STEP dosyası bu yolla okunamaz".into()),
    }
}

fn sniff(data: &[u8]) -> Format {
    if data.starts_with(b"ply") {
        Format::Ply
    } else if data.starts_with(b"PK") {
        Format::ThreeMf
    } else if data.starts_with(b"OFF") || data.starts_with(b"COFF") || data.starts_with(b"NOFF") {
        Format::Off
    } else if data.starts_with(b"ISO-10303") {
        Format::Step
    } else {
        Format::Stl
    }
}

/// Ağı istenen biçimde bayt dizisine yazar.
pub fn to_bytes(m: &Mesh, fmt: Format, opt: &SaveOptions) -> Result<Vec<u8>, String> {
    // OBJ, PLY ve OFF yalnız köşe rengi taşır: renk sınırındaki köşeler çoğaltılarak yazılır
    let split;
    let m = if m.face_colors.is_some() && !opt.no_colors && matches!(fmt, Format::Obj | Format::Ply | Format::Off) {
        split = m.split_by_color();
        &split
    } else {
        m
    };
    let colors = if opt.no_colors { None } else { m.colors.as_deref() };
    Ok(match fmt {
        Format::Stl if opt.ascii => stl::write_ascii(m),
        Format::Stl => stl::write_binary(m),
        Format::Obj => obj::write(m, colors),
        Format::Ply => ply::write(m, colors, opt.ascii),
        Format::Off => off::write(m, colors),
        Format::ThreeMf => threemf::write(&[("", m)], !opt.no_colors)?,
        Format::Step | Format::Xyz | Format::Pcd => return Err("Bu biçimde kayıt desteklenmiyor".into()),
    })
}

/// Ağı dosyaya yazar: önce geçici dosyaya, sonra yerine taşır (yarım dosya kalmaz).
pub fn save(m: &Mesh, path: &Path, fmt: Format, opt: &SaveOptions) -> Result<(), String> {
    if m.is_empty() {
        return Err(NO_FACES.into());
    }
    write_file(path, fmt, &to_bytes(m, fmt, opt)?)
}

fn write_file(path: &Path, fmt: Format, bytes: &[u8]) -> Result<(), String> {
    let tmp = path.with_extension(format!("{}.tmp3dc", fmt.ext()));
    std::fs::write(&tmp, bytes).map_err(|e| format!("Dosya yazılamadı: {e}"))?;
    std::fs::rename(&tmp, path).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        format!("Dosya kaydedilemedi: {e}")
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub const CUBE_V: [[f32; 3]; 8] = [[0., 0., 0.], [1., 0., 0.], [1., 1., 0.], [0., 1., 0.], [0., 0., 1.], [1., 0., 1.], [1., 1., 1.], [0., 1., 1.]];
    pub const CUBE_F: [[usize; 4]; 6] = [[0, 3, 2, 1], [4, 5, 6, 7], [0, 1, 5, 4], [1, 2, 6, 5], [2, 3, 7, 6], [3, 0, 4, 7]];

    /// Birim küp, dışa dönük yüzler
    pub fn cube() -> Mesh {
        let mut faces = Vec::new();
        for q in CUBE_F {
            faces.push([q[0] as u32, q[1] as u32, q[2] as u32]);
            faces.push([q[0] as u32, q[2] as u32, q[3] as u32]);
        }
        Mesh::new(CUBE_V.to_vec(), faces)
    }

    fn colored_cube() -> Mesh {
        let mut m = cube();
        m.colors = Some((0..8).map(|i| [i * 30, 255 - i * 30, 7, 255]).collect());
        m
    }

    fn same_shape(a: &Mesh, b: &Mesh) {
        assert_eq!(a.vertices.len(), b.vertices.len());
        assert_eq!(a.faces.len(), b.faces.len());
        let (sa, sb) = (crate::stats::compute(a), crate::stats::compute(b));
        assert!((sa.volume - sb.volume).abs() < 1e-4, "{} {}", sa.volume, sb.volume);
        assert_eq!(sb.flipped_edges, 0);
    }

    /// Program adı biçimin buna ayırdığı yerde durur, ağa dokunmaz
    #[test]
    fn signature_leaves_model_alone() {
        let m = cube();
        let has = |b: &[u8], s: &str| b.windows(s.len()).any(|w| w == s.as_bytes());
        for fmt in [Format::Stl, Format::Obj, Format::Ply, Format::Off] {
            for ascii in [false, true] {
                let b = to_bytes(&m, fmt, &SaveOptions { ascii, ..Default::default() }).unwrap();
                assert!(has(&b, SIGN), "{fmt:?} ascii={ascii}");
                same_shape(&m, &load_bytes(&b, Some(fmt)).unwrap());
            }
        }
        let b = to_bytes(&m, Format::Stl, &SaveOptions::default()).unwrap();
        // 80 bayt başlık + adet + yüz başına 50 bayt; "solid" ile başlayan ikili dosyayı bazı programlar metin sanar
        assert!(b.starts_with(SIGN.as_bytes()) && b.len() == 84 + 50 * m.faces.len());
        assert_eq!(b[80..84], (m.faces.len() as u32).to_le_bytes());
        for (t, f) in b[84..].chunks(50).zip(&m.faces) {
            let want: Vec<u8> = f.iter().flat_map(|&v| m.vertices[v as usize]).flat_map(f32::to_le_bytes).collect();
            assert_eq!(t[12..48], want[..]);
        }
        let t = to_bytes(&m, Format::Stl, &SaveOptions { ascii: true, ..Default::default() }).unwrap();
        assert!(t.starts_with(format!("solid {SIGN}\n").as_bytes()) && t.ends_with(format!("endsolid {SIGN}\n").as_bytes()));
        let z = to_bytes(&m, Format::ThreeMf, &SaveOptions::default()).unwrap();
        let x = zip::read_entries(&z, |n| n.ends_with(".model"), usize::MAX).unwrap().remove(0).1;
        assert!(has(&x, &format!("<metadata name=\"Application\">{SIGN}</metadata>")));
        same_shape(&m, &load_bytes(&z, None).unwrap());
    }

    #[test]
    fn roundtrip_all_formats() {
        let m = colored_cube();
        for fmt in [Format::Stl, Format::Obj, Format::Ply, Format::Off, Format::ThreeMf] {
            for ascii in [false, true] {
                let opt = SaveOptions { ascii, ..Default::default() };
                let bytes = to_bytes(&m, fmt, &opt).unwrap();
                let r = load_bytes(&bytes, Some(fmt)).unwrap_or_else(|e| panic!("{fmt:?} ascii={ascii}: {e}"));
                same_shape(&m, &r);
                // içerikten tahmin de aynı sonucu vermeli (OBJ ve ASCII STL hariç: ikisi de düz metin)
                if !matches!(fmt, Format::Obj) {
                    let s = load_bytes(&bytes, None).unwrap();
                    same_shape(&m, &s);
                }
                if fmt.supports_color() {
                    let c = r.colors.as_ref().unwrap_or_else(|| panic!("{fmt:?} renk kayboldu"));
                    // köşe sırası korunmayabilir: renk kümesi aynı olmalı
                    let mut a: Vec<_> = m.colors.clone().unwrap();
                    let mut b = c.clone();
                    a.sort();
                    b.sort();
                    assert_eq!(a, b, "{fmt:?} renkler");
                }
            }
        }
    }

    #[test]
    fn face_colors_stay_sharp() {
        // her yüzü ayrı renkte küp: hiçbir biçimde renk komşu yüze bulaşmamalı
        let mut m = cube();
        let want: Vec<_> = (0..12u8).map(|i| [i / 2 * 40, 255 - i / 2 * 40, 9, 255]).collect();
        m.face_colors = Some(want.clone());
        for fmt in [Format::Obj, Format::Ply, Format::Off, Format::ThreeMf] {
            let r = load_bytes(&to_bytes(&m, fmt, &SaveOptions::default()).unwrap(), Some(fmt)).unwrap();
            same_shape(&m, &r);
            assert_eq!(r.face_colors.as_ref(), Some(&want), "{fmt:?}");
            assert!(crate::stats::compute(&r).watertight);
        }
    }

    #[test]
    fn reads_polygons_and_units() {
        let mut obj = String::from("# Units = meters\no cube\n");
        for v in CUBE_V {
            obj += &format!("v {} {} {}\n", v[0], v[1], v[2]);
        }
        for f in CUBE_F {
            obj += &format!("f {}//1 {}/2/1 {} {}\n", f[0] + 1, f[1] + 1, f[2] + 1, f[3] + 1);
        }
        let m = load_bytes(obj.as_bytes(), Some(Format::Obj)).unwrap();
        assert_eq!(m.faces.len(), 12);
        assert!((m.aabb().size()[0] - 1000.0).abs() < 1e-3, "metre -> mm");
    }

    #[test]
    fn point_cloud_needs_enough_points() {
        let p = b"ply\nformat ascii 1.0\nelement vertex 2\nproperty float x\nproperty float y\nproperty float z\nend_header\n0 0 0\n1 1 1\n";
        assert!(load_bytes(p, Some(Format::Ply)).is_err());
        let mut m = cube();
        m.faces.clear();
        m.vertices = (0..40).map(|i| [500_000.0 + i as f32, (i % 7) as f32, 0.0]).collect();
        let r = load_bytes(&to_bytes(&m, Format::Ply, &SaveOptions::default()).unwrap(), Some(Format::Ply)).unwrap();
        assert!(r.is_cloud() && r.vertices.len() == 40);
        assert!(r.aabb().center()[0].abs() < 0.01, "uzak koordinat merkeze alınır");
    }

    #[test]
    fn rejects_garbage() {
        assert!(load_bytes(b"", Some(Format::Stl)).is_err());
        assert!(load_bytes(b"PK\x03\x04garbage", Some(Format::ThreeMf)).is_err());
        assert!(load_bytes(&[0u8; 200], Some(Format::Stl)).is_err());
    }
}
