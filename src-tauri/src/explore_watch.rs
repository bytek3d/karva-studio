//! Keşfet'in canlı izlemesi: klasör değişikliklerini işletim sistemi haber verir, boştayken iş yapılmaz.
//! Windows'ta sabit sürücüler (`ReadDirectoryChangesW`). USB sürücü izlenmez: açık tutulan klasör "güvenle kaldır"ı engeller;
//! ağ sürücüsünde bildirim güvenilir değildir. Onlar ve öteki sistemler yedek taramayla güncellenir.

use std::path::PathBuf;

pub enum Msg {
    /// değişen model ya da klasör
    Path(PathBuf),
    /// bildirim taştı ya da izleme koptu: yeniden taramak gerekir
    Missed,
}

#[cfg(windows)]
pub use win::{start, watchable, Watch};

#[cfg(windows)]
mod win {
    use super::Msg;
    use std::path::{Path, PathBuf};
    use std::sync::mpsc::{channel, Sender};
    use std::sync::{Arc, Mutex};
    use windows::core::HSTRING;
    use windows::Win32::Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0};
    use windows::Win32::Storage::FileSystem::{
        CreateFileW, GetDriveTypeW, ReadDirectoryChangesW, FILE_ACTION_MODIFIED, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OVERLAPPED, FILE_LIST_DIRECTORY, FILE_NOTIFY_CHANGE_DIR_NAME, FILE_NOTIFY_CHANGE_FILE_NAME,
        FILE_NOTIFY_CHANGE_LAST_WRITE, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
    };
    use windows::Win32::System::Ioctl::{PropertyStandardQuery, StorageDeviceProperty, IOCTL_STORAGE_QUERY_PROPERTY, STORAGE_DEVICE_DESCRIPTOR, STORAGE_PROPERTY_QUERY};
    use windows::Win32::System::Threading::{CreateEventW, SetEvent, WaitForMultipleObjects, INFINITE};
    use windows::Win32::System::IO::{CancelIo, DeviceIoControl, GetOverlappedResult, OVERLAPPED};

    struct Owned(HANDLE);
    // çekirdek tutamağı iş parçacıkları arasında kullanılabilir
    unsafe impl Send for Owned {}
    unsafe impl Sync for Owned {}
    impl Drop for Owned {
        fn drop(&mut self) {
            unsafe {
                let _ = CloseHandle(self.0);
            }
        }
    }

    /// Bırakılınca izleme durur
    pub struct Watch {
        stop: Arc<Owned>,
        roots: Arc<Mutex<Vec<PathBuf>>>,
    }
    impl Watch {
        /// şu an izlenen yerler
        pub fn roots(&self) -> Vec<String> {
            self.roots.lock().unwrap_or_else(|e| e.into_inner()).iter().map(|p| p.to_string_lossy().into_owned()).collect()
        }
    }
    impl Drop for Watch {
        fn drop(&mut self) {
            unsafe {
                let _ = SetEvent(self.stop.0);
            }
        }
    }

    /// Sabit ve sökülmeyen bir sürücüde mi
    pub fn watchable(p: &Path) -> bool {
        let s = p.to_string_lossy();
        let b = s.as_bytes();
        if b.len() < 2 || b[1] != b':' || !b[0].is_ascii_alphabetic() {
            return false;
        }
        const FIXED: u32 = 3;
        let drive = b[0] as char;
        if unsafe { GetDriveTypeW(&HSTRING::from(format!("{drive}:\\"))) } != FIXED {
            return false;
        }
        // dış USB diskler de "sabit" görünür: bağlantı türüne bakılır
        unsafe {
            let Ok(h) = CreateFileW(&HSTRING::from(format!("\\\\.\\{drive}:")), 0, FILE_SHARE_READ | FILE_SHARE_WRITE, None, OPEN_EXISTING, Default::default(), None) else { return true };
            let h = Owned(h);
            let q = STORAGE_PROPERTY_QUERY { PropertyId: StorageDeviceProperty, QueryType: PropertyStandardQuery, ..Default::default() };
            let mut out = [0u64; 128];
            let mut n = 0u32;
            let ok = DeviceIoControl(h.0, IOCTL_STORAGE_QUERY_PROPERTY, Some(&q as *const _ as _), size_of_val(&q) as u32, Some(out.as_mut_ptr() as _), size_of_val(&out) as u32, Some(&mut n), None).is_ok();
            if !ok || (n as usize) < size_of::<STORAGE_DEVICE_DESCRIPTOR>() {
                return true;
            }
            // 1394, USB, SD, MMC
            ![4, 7, 12, 13].contains(&(*(out.as_ptr() as *const STORAGE_DEVICE_DESCRIPTOR)).BusType.0)
        }
    }

    /// Verilen yerleri izler; `wanted(kök, göreli yol, yalnız içerik değişti)` gereksiz bildirimleri eler
    pub fn start(list: Vec<PathBuf>, tx: Sender<Msg>, wanted: impl Fn(&Path, &str, bool) -> bool + Send + Sync + 'static) -> Option<Watch> {
        let stop = Arc::new(Owned(unsafe { CreateEventW(None, true, false, None) }.ok()?));
        let roots = Arc::new(Mutex::new(list.clone()));
        let wanted = Arc::new(wanted);
        let (ready, wait) = channel();
        for root in list {
            let (stop, roots, wanted, tx, ready) = (stop.clone(), roots.clone(), wanted.clone(), tx.clone(), ready.clone());
            std::thread::spawn(move || {
                let lost = run(&root, &stop, &tx, &*wanted, ready).is_none();
                roots.lock().unwrap_or_else(|e| e.into_inner()).retain(|r| *r != root);
                if lost {
                    let _ = tx.send(Msg::Missed);
                }
            });
        }
        drop(ready);
        // hepsi dinlemeye başlayınca dönülür: ardından gelen tarama ile arada boşluk kalmaz
        while wait.recv().is_ok() {}
        Some(Watch { stop, roots })
    }

    /// `Some`: istenerek durdu, `None`: açılamadı ya da koptu
    fn run(root: &Path, stop: &Owned, tx: &Sender<Msg>, wanted: &dyn Fn(&Path, &str, bool) -> bool, ready: Sender<()>) -> Option<()> {
        let mut ready = Some(ready);
        unsafe {
            let share = FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE;
            let dir = Owned(CreateFileW(&HSTRING::from(root.as_os_str()), FILE_LIST_DIRECTORY.0, share, None, OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OVERLAPPED, None).ok()?);
            let event = Owned(CreateEventW(None, false, false, None).ok()?);
            let mut buf = vec![0u32; 64 * 1024];
            let bytes = (buf.len() * 4) as u32;
            loop {
                let mut io = OVERLAPPED { hEvent: event.0, ..Default::default() };
                let what = FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_DIR_NAME | FILE_NOTIFY_CHANGE_LAST_WRITE;
                ReadDirectoryChangesW(dir.0, buf.as_mut_ptr() as _, bytes, true, what, None, Some(&mut io), None).ok()?;
                ready.take();
                let mut n = 0u32;
                if WaitForMultipleObjects(&[event.0, stop.0], false, INFINITE) != WAIT_OBJECT_0 {
                    // çekirdek tampona yazmayı bırakmadan tampon bırakılmaz
                    let _ = CancelIo(dir.0);
                    let _ = GetOverlappedResult(dir.0, &io, &mut n, true);
                    return Some(());
                }
                GetOverlappedResult(dir.0, &io, &mut n, false).ok()?;
                if n == 0 {
                    tx.send(Msg::Missed).ok();
                    continue;
                }
                let words = &buf[..(n as usize).div_ceil(4)];
                let mut at = 0;
                // kayıt: sonraki kaydın uzaklığı, ne olduğu, adın bayt boyu, ad (UTF-16)
                while at + 3 <= words.len() {
                    let (next, action, len) = (words[at] as usize / 4, words[at + 1], words[at + 2] as usize / 2);
                    let name: Vec<u16> = words[at + 3..].iter().flat_map(|w| [*w as u16, (*w >> 16) as u16]).take(len).collect();
                    let name = String::from_utf16_lossy(&name);
                    if wanted(root, &name, action == FILE_ACTION_MODIFIED.0) {
                        tx.send(Msg::Path(root.join(&name))).ok();
                    }
                    if next == 0 {
                        break;
                    }
                    at += next;
                }
            }
        }
    }
}

/// Öteki sistemlerde izleme yok, yedek tarama çalışır
#[cfg(not(windows))]
pub struct Watch;
#[cfg(not(windows))]
impl Watch {
    pub fn roots(&self) -> Vec<String> {
        Vec::new()
    }
}
#[cfg(not(windows))]
pub fn watchable(_p: &std::path::Path) -> bool {
    false
}
#[cfg(not(windows))]
pub fn start(_list: Vec<PathBuf>, _tx: std::sync::mpsc::Sender<Msg>, _wanted: impl Fn(&std::path::Path, &str, bool) -> bool + Send + Sync + 'static) -> Option<Watch> {
    None
}
