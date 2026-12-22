//! COM tarafı: sınıf fabrikası ve küçük resim sağlayıcı.

use std::cell::RefCell;
use std::ffi::c_void;
use std::panic::{catch_unwind, AssertUnwindSafe};
use windows::core::{implement, Interface, Ref, GUID, HRESULT};
use windows::Win32::Foundation::{CLASS_E_CLASSNOTAVAILABLE, CLASS_E_NOAGGREGATION, E_FAIL, E_POINTER, E_UNEXPECTED, S_FALSE};
use windows::Win32::Graphics::Gdi::{CreateDIBSection, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HBITMAP};
use windows::Win32::System::Com::{IClassFactory, IClassFactory_Impl, IStream, STATSTG, STATFLAG_DEFAULT};
use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_SZ};
use windows::Win32::UI::Shell::PropertiesSystem::{IInitializeWithStream, IInitializeWithStream_Impl};
use windows::Win32::UI::Shell::{IThumbnailProvider, IThumbnailProvider_Impl, WTSAT_ARGB, WTS_ALPHATYPE};
use windows_core::{IUnknown, BOOL, PCWSTR};

fn clsid() -> GUID {
    // crate::CLSID_STR ile aynı (test denetler)
    GUID::from_u128(0xea1453f5_2e49_49a5_b441_0d5c6f49fe7f)
}

/// HKCU\Software\KarvaStudio\Preview altındaki metin değeri
pub fn read_pref(name: &str) -> Option<String> {
    let sub: Vec<u16> = crate::PREF_KEY.encode_utf16().chain([0]).collect();
    let nm: Vec<u16> = name.encode_utf16().chain([0]).collect();
    let mut buf = vec![0u16; 2048];
    let mut n = (buf.len() * 2) as u32;
    let r = unsafe {
        RegGetValueW(HKEY_CURRENT_USER, PCWSTR(sub.as_ptr()), PCWSTR(nm.as_ptr()), RRF_RT_REG_SZ, None, Some(buf.as_mut_ptr() as *mut c_void), Some(&mut n))
    };
    if r.is_err() {
        return None;
    }
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    Some(String::from_utf16_lossy(&buf[..len]))
}

// ------------------------------------------------------------------ küçük resim sağlayıcı

#[implement(IInitializeWithStream, IThumbnailProvider)]
struct Thumb {
    data: RefCell<Option<Vec<u8>>>,
}

impl IInitializeWithStream_Impl for Thumb_Impl {
    fn Initialize(&self, pstream: Ref<'_, IStream>, _grfmode: u32) -> windows::core::Result<()> {
        let s = pstream.ok()?;
        let r = catch_unwind(AssertUnwindSafe(|| read_stream(s)));
        match r {
            Ok(Ok(d)) => {
                *self.data.borrow_mut() = Some(d);
                Ok(())
            }
            Ok(Err(e)) => Err(e),
            Err(_) => Err(E_FAIL.into()),
        }
    }
}

fn read_stream(s: &IStream) -> windows::core::Result<Vec<u8>> {
    let mut st = STATSTG::default();
    unsafe { s.Stat(&mut st, STATFLAG_DEFAULT)? };
    // STATFLAG_DEFAULT ad belleği ayırır: serbest bırak
    if !st.pwcsName.is_null() {
        unsafe { windows::Win32::System::Com::CoTaskMemFree(Some(st.pwcsName.0 as *const c_void)) };
    }
    let size = st.cbSize as usize;
    if size == 0 || size > crate::MAX_FILE {
        return Err(E_FAIL.into());
    }
    let mut buf = vec![0u8; size];
    let mut off = 0usize;
    while off < size {
        let mut got = 0u32;
        let chunk = (size - off).min(16 * 1024 * 1024) as u32;
        let hr = unsafe { s.Read(buf[off..].as_mut_ptr() as *mut c_void, chunk, Some(&mut got)) };
        if hr.is_err() || got == 0 {
            break;
        }
        off += got as usize;
    }
    buf.truncate(off);
    Ok(buf)
}

impl IThumbnailProvider_Impl for Thumb_Impl {
    fn GetThumbnail(&self, cx: u32, phbmp: *mut HBITMAP, pdwalpha: *mut WTS_ALPHATYPE) -> windows::core::Result<()> {
        if phbmp.is_null() {
            return Err(E_POINTER.into());
        }
        let data = self.data.borrow_mut().take().ok_or(windows::core::Error::from(E_UNEXPECTED))?;
        let r = catch_unwind(AssertUnwindSafe(|| -> Result<HBITMAP, HRESULT> {
            let exe = read_pref("Exe").map(std::path::PathBuf::from);
            let mesh = crate::load_any(&data, None, exe.as_deref()).map_err(|_| E_FAIL)?;
            drop(data);
            let size = cx.clamp(16, 1024);
            let img = mesh_core::render::render(&mesh, size, &mesh_core::render::View::default());
            to_hbitmap(&img).ok_or(E_FAIL)
        }));
        match r {
            Ok(Ok(h)) => {
                unsafe {
                    *phbmp = h;
                    if !pdwalpha.is_null() {
                        *pdwalpha = WTSAT_ARGB;
                    }
                }
                Ok(())
            }
            Ok(Err(hr)) => Err(hr.into()),
            Err(_) => Err(E_FAIL.into()),
        }
    }
}

/// Düz RGBA -> ön çarpımlı BGRA, yukarıdan aşağı 32 bit DIB
pub fn to_hbitmap(img: &mesh_core::render::Image) -> Option<HBITMAP> {
    let mut bi = BITMAPINFO::default();
    bi.bmiHeader = BITMAPINFOHEADER {
        biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
        biWidth: img.width as i32,
        biHeight: -(img.height as i32),
        biPlanes: 1,
        biBitCount: 32,
        biCompression: BI_RGB.0,
        ..Default::default()
    };
    let mut bits: *mut c_void = std::ptr::null_mut();
    let h = unsafe { CreateDIBSection(None, &bi, DIB_RGB_COLORS, &mut bits, None, 0) }.ok()?;
    if bits.is_null() {
        return None;
    }
    let n = (img.width * img.height) as usize;
    let dst = unsafe { std::slice::from_raw_parts_mut(bits as *mut u8, n * 4) };
    for (d, s) in dst.chunks_exact_mut(4).zip(img.rgba.chunks_exact(4)) {
        let a = s[3] as u32;
        d[0] = ((s[2] as u32 * a + 127) / 255) as u8;
        d[1] = ((s[1] as u32 * a + 127) / 255) as u8;
        d[2] = ((s[0] as u32 * a + 127) / 255) as u8;
        d[3] = s[3];
    }
    Some(h)
}

// ------------------------------------------------------------------ sınıf fabrikası

#[implement(IClassFactory)]
struct Factory;

impl IClassFactory_Impl for Factory_Impl {
    fn CreateInstance(&self, punkouter: Ref<'_, IUnknown>, riid: *const GUID, ppvobject: *mut *mut c_void) -> windows::core::Result<()> {
        if ppvobject.is_null() || riid.is_null() {
            return Err(E_POINTER.into());
        }
        unsafe { *ppvobject = std::ptr::null_mut() };
        if punkouter.is_some() {
            return Err(CLASS_E_NOAGGREGATION.into());
        }
        let unk: IUnknown = Thumb { data: RefCell::new(None) }.into();
        unsafe { unk.query(riid, ppvobject).ok() }
    }

    fn LockServer(&self, _flock: BOOL) -> windows::core::Result<()> {
        Ok(())
    }
}

/// # Safety
/// COM tarafından geçerli işaretçilerle çağrılır.
#[no_mangle]
pub unsafe extern "system" fn DllGetClassObject(rclsid: *const GUID, riid: *const GUID, ppv: *mut *mut c_void) -> HRESULT {
    if rclsid.is_null() || riid.is_null() || ppv.is_null() {
        return E_POINTER;
    }
    *ppv = std::ptr::null_mut();
    if *rclsid != clsid() {
        return CLASS_E_CLASSNOTAVAILABLE;
    }
    let r = catch_unwind(|| {
        let f: IClassFactory = Factory.into();
        f.query(riid, ppv)
    });
    r.unwrap_or(E_FAIL)
}

/// Gezgin DLL'i bellekte tutsun: güncelleme yeni adlı DLL ile yapılır
#[no_mangle]
pub extern "system" fn DllCanUnloadNow() -> HRESULT {
    S_FALSE
}

#[cfg(test)]
mod tests {
    #[test]
    fn clsid_parses() {
        assert_eq!(format!("{{{:?}}}", super::clsid()), crate::CLSID_STR);
    }
}
