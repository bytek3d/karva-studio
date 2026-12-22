//! Uzun işlemi durdurma. İş `run` içinde koşar; işlemler ara noktalarda `check` çağırır, durdurulduysa yığın geri
//! sarılır ve `run` `None` döner. Durum iş parçacığına bağlıdır: rayon içindeki `check` etkisizdir, döngünün dışına koy.

use std::cell::RefCell;
use std::panic::{catch_unwind, resume_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicU8, Ordering::SeqCst};
use std::sync::Arc;

const RUNNING: u8 = 0;
const DONE: u8 = 1;
const CANCELLED: u8 = 2;

#[derive(Clone, Default)]
pub struct Job(Arc<AtomicU8>);

struct Stopped;

thread_local! {
    static CURRENT: RefCell<Option<Job>> = const { RefCell::new(None) };
}

impl Job {
    /// Durdurur; sonuç çoktan yerleştiyse `false`
    pub fn cancel(&self) -> bool {
        self.0.compare_exchange(RUNNING, CANCELLED, SeqCst, SeqCst).is_ok()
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
    let old = CURRENT.replace(Some(job.clone()));
    let r = catch_unwind(AssertUnwindSafe(f));
    CURRENT.set(old);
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
    fn stops_inside_op() {
        let j = Job::default();
        j.cancel();
        let mut m = crate::io::tests::cube();
        assert!(run(&j, || crate::ops::smooth::smooth(&mut m, 5, 0.5)).is_none());
    }
}
