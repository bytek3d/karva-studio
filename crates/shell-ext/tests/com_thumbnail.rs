//! Gezgin'in izlediği yol: DllGetClassObject -> IClassFactory -> IInitializeWithStream -> IThumbnailProvider
#![cfg(windows)]

use std::ffi::c_void;
use windows::core::{Interface, GUID, HSTRING};
use windows::Win32::Graphics::Gdi::{DeleteObject, GetObjectW, BITMAP};
use windows::Win32::System::Com::{CoInitializeEx, IClassFactory, COINIT_APARTMENTTHREADED, STGM_READ};
use windows::Win32::UI::Shell::PropertiesSystem::IInitializeWithStream;
use windows::Win32::UI::Shell::{IThumbnailProvider, SHCreateStreamOnFileEx, WTS_ALPHATYPE, WTSAT_ARGB};

fn sample(name: &str) -> std::path::PathBuf {
    std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../samples").join(name)
}

#[test]
fn thumbnail_via_com() {
    let file = sample("torus_renkli.ply");
    if !file.exists() {
        return;
    }
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let clsid = GUID::from_u128(0xea1453f5_2e49_49a5_b441_0d5c6f49fe7f);
        let mut pv: *mut c_void = std::ptr::null_mut();
        karva_shell::DllGetClassObject(&clsid, &IClassFactory::IID, &mut pv).ok().unwrap();
        let cf = IClassFactory::from_raw(pv);
        let init: IInitializeWithStream = cf.CreateInstance(None).unwrap();
        let stream = SHCreateStreamOnFileEx(&HSTRING::from(file.as_os_str()), STGM_READ.0, 0, false, None).unwrap();
        init.Initialize(&stream, STGM_READ.0).unwrap();
        let tp: IThumbnailProvider = init.cast().unwrap();
        let mut hb = Default::default();
        let mut alpha = WTS_ALPHATYPE::default();
        tp.GetThumbnail(256, &mut hb, &mut alpha).unwrap();
        assert_eq!(alpha, WTSAT_ARGB);
        let mut bm = BITMAP::default();
        let n = GetObjectW(hb.into(), std::mem::size_of::<BITMAP>() as i32, Some(&mut bm as *mut _ as *mut c_void));
        assert!(n > 0);
        assert_eq!((bm.bmWidth, bm.bmHeight.abs(), bm.bmBitsPixel), (256, 256, 32));
        // ortası boyalı, köşe saydam
        let px = std::slice::from_raw_parts(bm.bmBits as *const u32, 256 * 256);
        assert_eq!(px[0] >> 24, 0);
        assert!(px.iter().filter(|&&p| p >> 24 == 255).count() > 256 * 256 / 5);
        let _ = DeleteObject(hb.into());

        // bozuk veri: hata döner, çökmez
        let garbage = std::env::temp_dir().join("karva_garbage.stl");
        std::fs::write(&garbage, [7u8; 300]).unwrap();
        let init2: IInitializeWithStream = cf.CreateInstance(None).unwrap();
        let s2 = SHCreateStreamOnFileEx(&HSTRING::from(garbage.as_os_str()), STGM_READ.0, 0, false, None).unwrap();
        init2.Initialize(&s2, STGM_READ.0).unwrap();
        let tp2: IThumbnailProvider = init2.cast().unwrap();
        assert!(tp2.GetThumbnail(128, &mut hb, &mut alpha).is_err());
    }
}
