//! Karva Studio geometri çekirdeği (saf Rust).
//! Uygulama ve Gezgin önizleme eklentisi ortak kullanır.

pub mod bench;
pub mod cancel;
pub mod io;
pub mod mesh;
pub mod ops;
pub mod render;
pub mod stats;
pub mod topo;
#[cfg(feature = "step")]
pub mod step;

pub use mesh::{Aabb, Mesh, Rgba};

/// Paralel hesapların iş parçacıkları: `n` adet; `start` her birinde bir kez çağrılır (ör. önceliğini düşürmek için)
pub fn init_threads(n: usize, start: fn()) {
    let _ = rayon::ThreadPoolBuilder::new().num_threads(n).start_handler(move |_| start()).build_global();
}
