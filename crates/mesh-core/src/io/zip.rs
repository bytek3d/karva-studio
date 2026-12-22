//! En küçük zip okuyucu/yazıcı (3MF kabı için). Deflate miniz_oxide ile; ZIP64 okunur.

use rayon::prelude::*;

const MAX_ENTRIES: usize = 16_384;
/// zip bombası koruması
pub(super) const MAX_UNCOMPRESSED: usize = 1024 * 1024 * 1024;

/// `want(ad)` doğru dönen girdileri açar; açılan toplam boyut en çok `max`.
pub fn read_entries(data: &[u8], want: impl Fn(&str) -> bool, max: usize) -> Result<Vec<(String, Vec<u8>)>, String> {
    let u16le = |p: usize| -> Result<usize, String> {
        let s = data.get(p..p.checked_add(2).ok_or("zip konum taşması")?).ok_or("zip verisi kısa")?;
        Ok(u16::from_le_bytes([s[0], s[1]]) as usize)
    };
    let u32le = |p: usize| -> Result<usize, String> {
        let s = data.get(p..p.checked_add(4).ok_or("zip konum taşması")?).ok_or("zip verisi kısa")?;
        Ok(u32::from_le_bytes([s[0], s[1], s[2], s[3]]) as usize)
    };
    let u64le = |p: usize| -> Result<usize, String> {
        let s = data.get(p..p.checked_add(8).ok_or("zip konum taşması")?).ok_or("zip verisi kısa")?;
        let v = u64::from_le_bytes([s[0], s[1], s[2], s[3], s[4], s[5], s[6], s[7]]);
        usize::try_from(v).map_err(|_| "ZIP64 boyutu taşması".to_string())
    };
    // merkez dizin sonu kaydı (sondan geriye, en fazla 64 KB yorum)
    let min = data.len().saturating_sub(22 + 65535);
    let eocd = (min..data.len().saturating_sub(21))
        .rev()
        .find(|&p| data.get(p..p + 4) == Some(&[0x50, 0x4b, 0x05, 0x06]))
        .ok_or("Dosya geçerli bir zip paketi değil")?;
    let mut count = u16le(eocd + 10)?;
    let mut p = u32le(eocd + 16)?;
    if (count == 0xFFFF || p == 0xFFFF_FFFF) && eocd >= 20 && data.get(eocd - 20..eocd - 16) == Some(&[0x50, 0x4b, 0x06, 0x07]) {
        let rec = u64le(eocd - 20 + 8)?;
        if rec.checked_add(56).is_some_and(|e| e <= data.len()) && data.get(rec..rec + 4) == Some(&[0x50, 0x4b, 0x06, 0x06]) {
            count = u64le(rec + 32)?;
            p = u64le(rec + 48)?;
        }
    }
    if count > MAX_ENTRIES {
        return Err("zip paketi çok fazla girdi içeriyor".into());
    }
    let mut out = Vec::new();
    let mut total: usize = 0;
    for _ in 0..count {
        let hdr_end = p.checked_add(46).ok_or("zip dizini taşması")?;
        if hdr_end > data.len() || data.get(p..p + 4) != Some(&[0x50, 0x4b, 0x01, 0x02]) {
            return Err("zip dizini bozuk".into());
        }
        let method = u16le(p + 10)?;
        let mut csize = u32le(p + 20)?;
        let mut usize_ = u32le(p + 24)?;
        let (nl, xl, cl) = (u16le(p + 28)?, u16le(p + 30)?, u16le(p + 32)?);
        let mut local = u32le(p + 42)?;
        let name_end = hdr_end.checked_add(nl).ok_or("zip dosya adı taşması")?;
        let name = String::from_utf8_lossy(data.get(hdr_end..name_end).ok_or("zip dizini kesik")?).to_string();
        // ZIP64 ek alanı (0x0001): yalnız 0xFFFFFFFF olan alanlar sırayla
        let mut x = name_end;
        let xend = x.checked_add(xl).ok_or("zip ek alan taşması")?.min(data.len());
        while x.checked_add(4).is_some_and(|e| e <= xend) {
            let (id, len) = (u16le(x)?, u16le(x + 2)?);
            let field_end = x.checked_add(4 + len).ok_or("ZIP64 taşması")?;
            if field_end > xend {
                break;
            }
            if id == 1 {
                let mut q = x + 4;
                for f in [&mut usize_, &mut csize, &mut local] {
                    if *f == 0xFFFF_FFFF && q.checked_add(8).is_some_and(|e| e <= field_end) {
                        *f = u64le(q)?;
                        q += 8;
                    }
                }
            }
            x = field_end;
        }
        p = name_end.checked_add(xl).and_then(|v| v.checked_add(cl)).ok_or("zip dizin adımı taşması")?;
        if !want(&name) {
            continue;
        }
        let lh = local.checked_add(30).ok_or("zip yerel başlık taşması")?;
        if lh > data.len() {
            return Err("zip girdisi bozuk".into());
        }
        let start = lh.checked_add(u16le(local + 26)?).and_then(|v| v.checked_add(u16le(local + 28).ok()?)).ok_or("zip veri başlangıcı taşması")?;
        let raw = data.get(start..start.checked_add(csize).ok_or("zip veri sonu taşması")?).ok_or("zip girdisi kısa")?;
        let remaining = max.saturating_sub(total);
        let bytes = match method {
            0 if raw.len() <= remaining => raw.to_vec(),
            8 => {
                let limit = usize_.max(1).saturating_mul(2).saturating_add(1024).min(remaining);
                miniz_oxide::inflate::decompress_to_vec_with_limit(raw, limit).map_err(|e| format!("zip açılamadı (deflate): {e:?}"))?
            }
            0 => return Err("Açılan veri boyutu üst sınırı aşıldı".into()),
            m => return Err(format!("zip sıkıştırma yöntemi desteklenmiyor: {m}")),
        };
        total = total.saturating_add(bytes.len());
        out.push((name, bytes));
    }
    Ok(out)
}

pub fn crc32(data: &[u8]) -> u32 {
    static TABLE: std::sync::OnceLock<[u32; 256]> = std::sync::OnceLock::new();
    let t = TABLE.get_or_init(|| {
        let mut t = [0u32; 256];
        for (i, e) in t.iter_mut().enumerate() {
            let mut c = i as u32;
            for _ in 0..8 {
                c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
            }
            *e = c;
        }
        t
    });
    let mut c = !0u32;
    for &b in data {
        c = t[((c ^ b as u32) & 0xFF) as usize] ^ (c >> 8);
    }
    !c
}

/// Girdileri deflate ile sıkıştırıp zip paketi kurar (4 GB altı).
pub fn write_entries(entries: &[(&str, &[u8])]) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let mut central = Vec::new();
    let packed: Vec<Vec<u8>> = entries.par_iter().map(|(_, d)| miniz_oxide::deflate::compress_to_vec(d, 6)).collect();
    for ((name, data), comp) in entries.iter().zip(&packed) {
        if out.len() + comp.len() > u32::MAX as usize - 1 || data.len() > u32::MAX as usize - 1 {
            return Err("Model bu dosya türü için çok büyük (4 GB)".into());
        }
        let crc = crc32(data);
        let off = out.len() as u32;
        let n = name.as_bytes();
        let common = |v: &mut Vec<u8>| {
            v.extend_from_slice(&20u16.to_le_bytes()); // gereken sürüm
            v.extend_from_slice(&0u16.to_le_bytes()); // bayrak
            v.extend_from_slice(&8u16.to_le_bytes()); // deflate
            v.extend_from_slice(&0u16.to_le_bytes()); // saat
            v.extend_from_slice(&0x21u16.to_le_bytes()); // tarih 1980-01-01
            v.extend_from_slice(&crc.to_le_bytes());
            v.extend_from_slice(&(comp.len() as u32).to_le_bytes());
            v.extend_from_slice(&(data.len() as u32).to_le_bytes());
            v.extend_from_slice(&(n.len() as u16).to_le_bytes());
            v.extend_from_slice(&0u16.to_le_bytes()); // ek alan
        };
        out.extend_from_slice(&[0x50, 0x4b, 0x03, 0x04]);
        common(&mut out);
        out.extend_from_slice(n);
        out.extend_from_slice(comp);

        central.extend_from_slice(&[0x50, 0x4b, 0x01, 0x02]);
        central.extend_from_slice(&20u16.to_le_bytes()); // oluşturan sürüm
        common(&mut central);
        central.extend_from_slice(&0u16.to_le_bytes()); // yorum
        central.extend_from_slice(&0u16.to_le_bytes()); // disk
        central.extend_from_slice(&0u16.to_le_bytes()); // iç öznitelik
        central.extend_from_slice(&0u32.to_le_bytes()); // dış öznitelik
        central.extend_from_slice(&off.to_le_bytes());
        central.extend_from_slice(n);
    }
    let cd_off = out.len() as u32;
    out.extend_from_slice(&central);
    out.extend_from_slice(&[0x50, 0x4b, 0x05, 0x06, 0, 0, 0, 0]);
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    out.extend_from_slice(&(central.len() as u32).to_le_bytes());
    out.extend_from_slice(&cd_off.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    Ok(out)
}

#[cfg(test)]
mod tests {
    #[test]
    fn crc_known() {
        assert_eq!(super::crc32(b"123456789"), 0xCBF4_3926);
    }

    #[test]
    fn zip_roundtrip() {
        let z = super::write_entries(&[("a.txt", b"merhaba"), ("b/c.model", &[7u8; 5000])]).unwrap();
        let e = super::read_entries(&z, |_| true, 1 << 20).unwrap();
        assert_eq!(e.len(), 2);
        assert_eq!(e[0].1, b"merhaba");
        assert_eq!(e[1].1, vec![7u8; 5000]);
    }
}
