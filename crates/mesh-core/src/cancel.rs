//! Uzun işlemi durdurma. İş `run` içinde koşar; işlemler ara noktalarda `check` çağırır, durdurulduysa yığın geri
//! sarılır ve `run` `None` döner. Durum iş parçacığına bağlıdır: rayon içindeki `check` etkisizdir, döngünün dışına koy.

use std::cell::{Cell, RefCell};
use std::panic::{catch_unwind, resume_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicU32, AtomicU8, AtomicUsize, Ordering::{Relaxed, SeqCst}};
use std::sync::Arc;

const RUNNING: u8 = 0;
const DONE: u8 = 1;
const CANCELLED: u8 = 2;

#[derive(Clone, Default)]
pub struct Job(Arc<AtomicU8>, /** ilerleme, on binde */ Arc<AtomicU32>);

struct Stopped;

thread_local! {
    static CURRENT: RefCell<Option<Job>> = const { RefCell::new(None) };
    /// Sahipsiz ilerleme aralığı; ilk `Meter` alır
    static RANGE: Cell<Option<(f32, f32)>> = const { Cell::new(None) };
}

impl Job {
    /// Durdurur; sonuç çoktan yerleştiyse `false`
    pub fn cancel(&self) -> bool {
        self.0.compare_exchange(RUNNING, CANCELLED, SeqCst, SeqCst).is_ok()
    }

    /// 0..1; iş hiç bildirmediyse 0
    pub fn progress(&self) -> f32 {
        self.1.load(Relaxed) as f32 / 1e4
    }

    /// Geri gitmez: yeniden denenen aşama çubuğu geri çekmesin
    fn report(&self, f: f32) {
        self.1.fetch_max((f.clamp(0.0, 1.0) * 1e4) as u32, Relaxed);
    }

    pub fn cancelled(&self) -> bool {
        self.0.load(SeqCst) == CANCELLED
    }

    pub fn running(&self) -> bool {
        self.0.load(SeqCst) == RUNNING
    }

    /// Bitti sayar; durdurulmuşsa `false`
    pub fn finish(&self) -> bool {
        self.0.compare_exchange(RUNNING, DONE, SeqCst, SeqCst) != Err(CANCELLED)
    }
}

/// `f`'yi durdurulabilir koşar; durdurulduysa `None`. Başka panikler olduğu gibi sürer.
pub fn run<T>(job: &Job, f: impl FnOnce() -> T) -> Option<T> {
    let old = (CURRENT.replace(Some(job.clone())), RANGE.replace(Some((0.0, 1.0))));
    let r = catch_unwind(AssertUnwindSafe(f));
    CURRENT.set(old.0);
    RANGE.set(old.1);
    match r {
        Ok(v) => Some(v),
        Err(e) if e.is::<Stopped>() => None,
        Err(e) => resume_unwind(e),
    }
}

pub fn is_cancelled() -> bool {
    CURRENT.with_borrow(|j| j.as_ref().is_some_and(Job::cancelled))
}

/// Durdurulduysa işten çıkar. `resume_unwind` panik kancasını çalıştırmaz: çökme günlüğüne yazılmaz.
pub fn check() {
    if is_cancelled() {
        resume_unwind(Box::new(Stopped));
    }
}

/// Sonuç yerleştirilmeden hemen önce çağrılır: bundan sonra iş durdurulamaz, durdurulduysa hiçbir şey değişmez
pub fn commit() {
    let ok = CURRENT.with_borrow(|j| j.as_ref().is_none_or(Job::finish));
    if !ok {
        resume_unwind(Box::new(Stopped));
    }
}

/// İşlemin ilerlemesi. İlk açan aralığın sahibidir; onun çağırdığı işlemlerin `Meter`ı etkisizdir, yoksa alt adım
/// bitince çubuk sona atlardı. Alt işleme pay vermek için `span`.
pub struct Meter(Option<(f32, f32)>);

impl Meter {
    #[allow(clippy::new_without_default)]
    pub fn new() -> Self {
        Self(RANGE.take())
    }

    /// İşin `f` kadarı (0..1) bitti; durdurulduysa çıkar
    pub fn at(&self, f: f32) {
        check();
        self.send(f);
    }

    fn send(&self, f: f32) {
        if let Some((a, b)) = self.0 {
            CURRENT.with_borrow(|j| j.iter().for_each(|j| j.report(a + (b - a) * f.clamp(0.0, 1.0))));
        }
    }

    /// `f`, işin `from..to` kısmıdır ve kendi ilerlemesini bildirebilir
    pub fn span<T>(&self, from: f32, to: f32, f: impl FnOnce() -> T) -> T {
        self.at(from);
        let Some((a, b)) = self.0 else { return f() };
        RANGE.set(Some((a + (b - a) * from, a + (b - a) * to)));
        let r = f();
        RANGE.set(None);
        self.send(to);
        r
    }

    /// Rayon döngüsünde sayılan `total` adım, işin `from..to` kısmı
    pub fn ticks(&self, from: f32, to: f32, total: usize) -> Ticks {
        let job = self.0.and_then(|_| CURRENT.with_borrow(Clone::clone));
        let (a, b) = self.0.unwrap_or_default();
        Ticks { job, from: a + (b - a) * from, to: a + (b - a) * to, total: total.max(1), done: AtomicUsize::new(0) }
    }
}

impl Drop for Meter {
    fn drop(&mut self) {
        if self.0.is_some() {
            RANGE.set(self.0);
        }
    }
}

pub struct Ticks {
    job: Option<Job>,
    from: f32,
    to: f32,
    total: usize,
    done: AtomicUsize,
}

impl Ticks {
    pub fn tick(&self) {
        if let Some(j) = &self.job {
            let n = self.done.fetch_add(1, Relaxed) + 1;
            j.report(self.from + (self.to - self.from) * n as f32 / self.total as f32);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stops_before_commit_only() {
        let j = Job::default();
        assert_eq!(run(&j, || { check(); commit(); 5 }), Some(5));
        assert!(!j.cancel() && !j.cancelled(), "yerleşen iş durdurulamaz");
        let j = Job::default();
        let mut placed = false;
        let r = run(&j, || {
            assert!(j.cancel());
            commit();
            placed = true;
        });
        assert!(r.is_none() && !placed);
        check(); // iş dışında etkisiz
    }

    #[test]
    fn progress_belongs_to_the_outer_op() {
        let j = Job::default();
        run(&j, || {
            let m = Meter::new();
            m.at(0.2);
            // iç işlem kendi ilerlemesini dışarı sızdırmaz
            Meter::new().at(1.0);
            assert_eq!(j.progress(), 0.2);
            m.span(0.4, 0.8, || {
                let inner = Meter::new();
                inner.at(0.5);
                assert_eq!(j.progress(), 0.6);
                let t = inner.ticks(0.5, 1.0, 2);
                t.tick();
                assert!((j.progress() - 0.7).abs() < 1e-3);
            });
            assert_eq!(j.progress(), 0.8);
            m.at(0.1);
            assert_eq!(j.progress(), 0.8, "geri gitmez");
        });
        Meter::new().at(0.5); // iş dışında etkisiz
    }

    #[test]
    fn stops_inside_op() {
        let j = Job::default();
        j.cancel();
        let mut m = crate::io::tests::cube();
        assert!(run(&j, || crate::ops::smooth::smooth(&mut m, 5, 0.5)).is_none());
    }
}
