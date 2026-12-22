//! Yazı aracı için kurulu yazı tipleri. Yalnız listelenen dosyalar okunur; çizgileri arayüz çözer.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

struct Font {
    name: String,
    path: PathBuf,
    /// dosyadaki yazı tipi tablosunun yeri (.ttc birden çok yazı tipi taşır)
    offset: u32,
}

fn folders() -> Vec<PathBuf> {
    let env = |k: &str| std::env::var_os(k).map(PathBuf::from);
    let mut out = Vec::new();
    if cfg!(windows) {
        out.extend(env("WINDIR").map(|p| p.join("Fonts")));
        out.extend(env("LOCALAPPDATA").map(|p| p.join("Microsoft/Windows/Fonts")));
    } else if cfg!(target_os = "macos") {
        out.extend(["/System/Library/Fonts", "/Library/Fonts"].map(PathBuf::from));
        out.extend(env("HOME").map(|p| p.join("Library/Fonts")));
    } else {
        out.extend(["/usr/share/fonts", "/usr/local/share/fonts"].map(PathBuf::from));
        out.extend(env("HOME").into_iter().flat_map(|p| [p.join(".local/share/fonts"), p.join(".fonts")]));
    }
    out
}

fn u16_at(b: &[u8], i: usize) -> Option<usize> {
    Some(u16::from_be_bytes(b.get(i..i + 2)?.try_into().ok()?) as usize)
}

fn u32_at(b: &[u8], i: usize) -> Option<usize> {
    Some(u32::from_be_bytes(b.get(i..i + 4)?.try_into().ok()?) as usize)
}

fn read_at(f: &mut File, at: usize, len: usize) -> Option<Vec<u8>> {
    f.seek(SeekFrom::Start(at as u64)).ok()?;
    let mut b = Vec::new();
    f.take(len as u64).read_to_end(&mut b).ok()?;
    (b.len() == len).then_some(b)
}

/// Dosyadaki yazı tiplerinin tablo yerleri
fn faces(head: &[u8]) -> Vec<usize> {
    match head.get(..4) {
        Some(b"ttcf") => (0..u32_at(head, 8).unwrap_or(0).min(64)).filter_map(|i| u32_at(head, 12 + i * 4)).collect(),
        Some([0, 1, 0, 0] | b"OTTO" | b"true") => vec![0],
        _ => Vec::new(),
    }
}

/// `name` tablosundan tam ad ("Arial Bold"); İngilizce kayıt önceliklidir
fn full_name(t: &[u8]) -> Option<String> {
    let (count, text) = (u16_at(t, 2)?, u16_at(t, 4)?);
    let mut best: Option<(u8, String)> = None;
    for i in 0..count {
        let r = 6 + i * 12;
        if u16_at(t, r + 6)? != 4 {
            continue;
        }
        let (platform, lang) = (u16_at(t, r)?, u16_at(t, r + 4)?);
        let Some(raw) = u16_at(t, r + 8).zip(u16_at(t, r + 10)).and_then(|(len, at)| t.get(text + at..text + at + len)) else { continue };
        let (rank, s) = match platform {
            0 | 3 => {
                let units: Vec<u16> = raw.chunks_exact(2).map(|c| u16::from_be_bytes([c[0], c[1]])).collect();
                (if lang == 0x409 { 3 } else { 1 }, String::from_utf16_lossy(&units))
            }
            1 if raw.is_ascii() => (2, String::from_utf8_lossy(raw).into_owned()),
            _ => continue,
        };
        if !s.trim().is_empty() && best.as_ref().is_none_or(|b| rank > b.0) {
            best = Some((rank, s.trim().to_string()));
        }
    }
    best.map(|b| b.1)
}

fn scan(path: &Path, out: &mut Vec<Font>) -> Option<()> {
    let mut f = File::open(path).ok()?;
    let mut head = Vec::new();
    (&mut f).take(12 + 64 * 4).read_to_end(&mut head).ok()?;
    for at in faces(&head) {
        let name = (|| {
            let n = u16_at(&read_at(&mut f, at, 12)?, 4)?;
            let dir = read_at(&mut f, at + 12, n * 16)?;
            let has = |tag: &[u8]| dir.chunks_exact(16).any(|r| &r[..4] == tag);
            // yalnız resimli (emoji) yazı tipinde çizgi yoktur
            if !has(b"glyf") && !has(b"CFF ") {
                return None;
            }
            let r = dir.chunks_exact(16).find(|r| &r[..4] == b"name")?;
            full_name(&read_at(&mut f, u32_at(r, 8)?, u32_at(r, 12)?.min(1 << 20))?)
        })();
        if let Some(name) = name.filter(|n| !n.starts_with('.')) {
            out.push(Font { name, path: path.to_path_buf(), offset: at as u32 });
        }
    }
    Some(())
}

fn walk(dir: &Path, depth: usize, out: &mut Vec<Font>) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = e.path();
        if p.is_dir() {
            if depth > 0 {
                walk(&p, depth - 1, out);
            }
        } else if p.extension().and_then(|x| x.to_str()).is_some_and(|x| ["ttf", "otf", "ttc", "otc"].contains(&x.to_ascii_lowercase().as_str())) {
            scan(&p, out);
        }
    }
}

fn fonts() -> &'static [Font] {
    static LIST: OnceLock<Vec<Font>> = OnceLock::new();
    LIST.get_or_init(|| {
        let mut out = Vec::new();
        for d in folders() {
            walk(&d, 5, &mut out);
        }
        out.sort_by_cached_key(|f| f.name.to_lowercase());
        out.dedup_by(|a, b| a.name == b.name);
        out
    })
}

/// Kurulu yazı tiplerinin adları, alfabetik
pub fn list() -> Vec<String> {
    fonts().iter().map(|f| f.name.clone()).collect()
}

/// Yazı tipi dosyası; koleksiyondan (.ttc) yalnız istenen yazı tipi çıkarılır
pub fn read(name: &str) -> Result<Vec<u8>, String> {
    let f = fonts().iter().find(|f| f.name == name).ok_or("Yazı tipi bulunamadı")?;
    let data = std::fs::read(&f.path).map_err(|e| format!("Yazı tipi okunamadı: {e}"))?;
    if f.offset == 0 {
        return Ok(data);
    }
    extract(&data, f.offset as usize).ok_or_else(|| "Yazı tipi okunamadı".into())
}

fn extract(data: &[u8], at: usize) -> Option<Vec<u8>> {
    let n = u16_at(data, at + 4)?;
    let mut out = data.get(at..at + 12 + n * 16)?.to_vec();
    for i in 0..n {
        let r = 12 + i * 16;
        let (from, len) = (u32_at(&out, r + 8)?, u32_at(&out, r + 12)?);
        let to = (out.len() as u32).to_be_bytes();
        out[r + 8..r + 12].copy_from_slice(&to);
        out.extend_from_slice(data.get(from..from.checked_add(len)?)?);
        out.resize(out.len().next_multiple_of(4), 0);
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn collection_face_becomes_a_file() {
        // başlık (16) + tablo listesi (12 + 16) + 5 baytlık tablo
        let mut d = b"ttcf\0\x01\0\0\0\0\0\x01\0\0\0\x10".to_vec();
        assert_eq!(faces(&d), [16]);
        d.extend([0, 1, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0]);
        d.extend(b"name\0\0\0\0\0\0\0\x2c\0\0\0\x05hello");
        let f = extract(&d, 16).unwrap();
        assert_eq!(u32_at(&f, 20), Some(28));
        assert_eq!(&f[28..33], b"hello");
        assert_eq!(f.len() % 4, 0);
        assert!(extract(&d[..46], 16).is_none());
    }

    #[test]
    fn reads_english_full_name() {
        let mut t = vec![0, 0, 0, 1, 0, 18, 0, 3, 0, 1, 4, 9, 0, 4, 0, 4, 0, 0];
        t.extend([0, b'A', 0, b'b']);
        assert_eq!(full_name(&t).as_deref(), Some("Ab"));
        assert_eq!(full_name(&[0, 0, 0, 9, 0, 0]), None);
    }
}
