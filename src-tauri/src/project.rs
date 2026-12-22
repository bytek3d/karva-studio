//! `.3bc` proje dosyası: özgün modeller, bütün katmanlar (kapalı olanlar da) ve arayüzün araç ayarları.
//! Zip paketi: `project.json` + her model için `mesh/N.bin`. Aynı modeli paylaşan yerler dosyada tek kopyadır.

use crate::layers::{Layer, SavedLayer};
use crate::objects::Object;
use mesh_core::io::{self, Format};
use mesh_core::Mesh;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

pub const EXT: &str = "3bc";
/// Bu sürümün yazdığı düzen; daha yenisi okunmaz
const VERSION: u32 = 1;
const MAX_SIZE: usize = 8 * 1024 * 1024 * 1024;

pub fn is_project(path: &Path) -> bool {
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case(EXT))
}

/// Projedeki model: adı ve `mesh/N.bin` numarası
#[derive(Serialize, Deserialize)]
pub struct Ref {
    name: String,
    mesh: usize,
}

#[derive(Serialize, Deserialize)]
struct Manifest {
    app: String,
    version: u32,
    app_version: String,
    /// modelin geldiği dosyanın biçimi
    format: Option<Format>,
    base: Vec<Ref>,
    layers: Vec<SavedLayer>,
    /// bütün katmanlardan sonraki tabla: açılışta yeniden hesap gerekmez
    objects: Vec<Ref>,
    /// arayüzün katman ayarları (araç panelleri); çekirdek içine bakmaz
    #[serde(default)]
    ui: serde_json::Value,
}

pub struct Project {
    pub format: Option<Format>,
    pub base: Vec<Object>,
    pub layers: Vec<Layer>,
    pub objects: Vec<Object>,
    pub ui: serde_json::Value,
}

/// Modelleri numaralar; aynı ağ ikinci kez yazılmaz
#[derive(Default)]
pub struct Pool {
    meshes: Vec<Arc<Mesh>>,
    seen: HashMap<*const Mesh, usize>,
}

impl Pool {
    pub fn put(&mut self, o: &Object) -> Ref {
        let mesh = *self.seen.entry(Arc::as_ptr(&o.mesh)).or_insert_with(|| {
            self.meshes.push(o.mesh.clone());
            self.meshes.len() - 1
        });
        Ref { name: o.name.clone(), mesh }
    }
}

/// Dosyadan okunan modeller
pub struct Loaded(Vec<Object>);

impl Loaded {
    pub fn get(&self, r: &Ref) -> Result<Object, String> {
        let o = self.0.get(r.mesh).ok_or("Proje dosyası bozuk: model eksik")?;
        Ok(Object { name: r.name.clone(), ..o.clone() })
    }
}

/// Başlık (köşe, yüz, renk türü, nokta normali var mı) ve ham diziler: ölçü ve renk kayıpsızdır
fn pack(m: &Mesh) -> Vec<u8> {
    let colors = m.face_colors.as_ref().or(m.colors.as_ref());
    let kind = if m.face_colors.is_some() { 2u32 } else { m.colors.is_some() as u32 };
    let mut b = Vec::with_capacity(16 + m.vertices.len() * 12 + m.faces.len() * 12 + colors.map_or(0, |c| c.len() * 4));
    for x in [m.vertices.len() as u32, m.faces.len() as u32, kind, m.normals.is_some() as u32] {
        b.extend_from_slice(&x.to_le_bytes());
    }
    b.extend(m.vertices.iter().flatten().flat_map(|c| c.to_le_bytes()));
    b.extend(m.faces.iter().flatten().flat_map(|i| i.to_le_bytes()));
    b.extend(colors.into_iter().flatten().flatten());
    b.extend(m.normals.iter().flatten().flatten().flat_map(|c| c.to_le_bytes()));
    b
}

fn unpack(b: &[u8]) -> Option<Mesh> {
    let words = |r: std::ops::Range<usize>| Some(b.get(r)?.chunks_exact(4).map(|c| [c[0], c[1], c[2], c[3]]));
    let head: Vec<usize> = words(0..16)?.map(|c| u32::from_le_bytes(c) as usize).collect();
    let (nv, nf, kind) = (head[0], head[1], head[2]);
    let (v, f) = (16 + nv * 12, 16 + nv * 12 + nf * 12);
    let colors = [0, nv, nf].get(kind).copied()?;
    let n = f + colors * 4;
    if head[3] > 1 || b.len() != n + head[3] * nv * 12 {
        return None;
    }
    let xs: Vec<f32> = words(16..v)?.map(f32::from_le_bytes).collect();
    let is: Vec<u32> = words(v..f)?.map(u32::from_le_bytes).collect();
    if is.iter().any(|&i| i as usize >= nv) || xs.iter().any(|x| !x.is_finite()) {
        return None;
    }
    let c: Option<Vec<[u8; 4]>> = (kind > 0).then(|| words(f..n).unwrap().collect());
    let ns: Vec<f32> = words(n..b.len())?.map(f32::from_le_bytes).collect();
    let (colors, face_colors) = if kind == 2 { (None, c) } else { (c, None) };
    Some(Mesh {
        vertices: xs.chunks_exact(3).map(|c| [c[0], c[1], c[2]]).collect(),
        faces: is.chunks_exact(3).map(|c| [c[0], c[1], c[2]]).collect(),
        colors,
        face_colors,
        normals: (head[3] == 1).then(|| ns.chunks_exact(3).map(|c| [c[0], c[1], c[2]]).collect()),
    })
}

pub fn save(path: &Path, p: &Project) -> Result<(), String> {
    let mut pool = Pool::default();
    let m = Manifest {
        app: "Karva Studio".into(),
        version: VERSION,
        app_version: env!("CARGO_PKG_VERSION").into(),
        format: p.format,
        base: p.base.iter().map(|o| pool.put(o)).collect(),
        layers: p.layers.iter().map(|l| l.save(&mut pool)).collect(),
        objects: p.objects.iter().map(|o| pool.put(o)).collect(),
        ui: p.ui.clone(),
    };
    let json = serde_json::to_vec(&m).map_err(|e| format!("Proje yazılamadı: {e}"))?;
    let meshes: Vec<(String, Vec<u8>)> = pool.meshes.iter().enumerate().map(|(i, m)| (format!("mesh/{i}.bin"), pack(m))).collect();
    let mut list: Vec<(&str, &[u8])> = vec![("project.json", &json)];
    list.extend(meshes.iter().map(|(n, b)| (n.as_str(), b.as_slice())));
    let bytes = io::write_entries(&list)?;
    // önce geçici dosya: yarım kalan kayıt eski projeyi bozmasın
    let tmp = path.with_extension("3bc.tmp3dc");
    std::fs::write(&tmp, bytes).map_err(|e| format!("Dosya yazılamadı: {e}"))?;
    std::fs::rename(&tmp, path).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        format!("Dosya kaydedilemedi: {e}")
    })
}

pub fn load(path: &Path) -> Result<Project, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("Dosya açılamadı: {e}"))?;
    let bad = |e: String| format!("Proje dosyası okunamadı: {e}");
    let entries = io::read_entries(&bytes, |_| true, MAX_SIZE).map_err(bad)?;
    let json = entries.iter().find(|e| e.0 == "project.json").ok_or("Bu bir Karva Studio projesi değil")?;
    #[derive(Deserialize)]
    struct Head {
        version: u32,
    }
    let head: Head = serde_json::from_slice(&json.1).map_err(|e| bad(e.to_string()))?;
    if head.version > VERSION {
        return Err("Bu proje Karva Studio'nun daha yeni bir sürümüyle kaydedilmiş. Programı güncelleyin.".into());
    }
    let m: Manifest = serde_json::from_slice(&json.1).map_err(|e| bad(e.to_string()))?;
    let mut meshes = HashMap::new();
    for (n, b) in &entries {
        if let Some(i) = n.strip_prefix("mesh/").and_then(|n| n.strip_suffix(".bin")).and_then(|n| n.parse::<usize>().ok()) {
            mesh_core::cancel::check();
            meshes.insert(i, unpack(b).ok_or("Proje dosyası bozuk: model okunamadı")?);
        }
    }
    let mut all = Vec::with_capacity(meshes.len());
    for i in 0..meshes.len() {
        all.push(Object::new(String::new(), meshes.remove(&i).ok_or("Proje dosyası bozuk: model eksik")?));
    }
    let all = Loaded(all);
    let get = |l: &[Ref]| l.iter().map(|r| all.get(r)).collect::<Result<Vec<_>, _>>();
    let (base, objects) = (get(&m.base)?, get(&m.objects)?);
    let mut layers = m.layers.into_iter().map(|l| Layer::load(l, &all)).collect::<Result<Vec<_>, _>>()?;
    if let Some(l) = layers.last_mut() {
        l.cache = Some(objects.clone());
    }
    Ok(Project { format: m.format, base, layers, objects, ui: m.ui })
}
