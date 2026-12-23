---
name: platform
description: Karva Studio'nun Windows, macOS ve Linux desteği için platform ayrımı kuralları ve dosya yöneticisi önizleme planı. İşletim sistemine özgü kod yazarken ya da Gezgin/Finder/Nautilus önizlemesi üzerinde çalışırken kullan.
---

# Platform

Uygulama üç platformda derlenip çalışmalı (kullanıcı kararı, 2026-12-20).

- Windows'a özgü kodu `#[cfg(windows)]` içine al (ör. `CREATE_NO_WINDOW`, `kernel32 SetErrorMode`). Diğer platformlarda derlenmeyen `use` bırakma.
- Dosyayla açılış: Windows/Linux komut satırı argümanı (`AppState.launch_file`); macOS `RunEvent::Opened` → arayüze `open-file` olayı (`src-tauri/src/lib.rs`).
- Yol işlemleri `PathBuf` ile; arayüzde ayırıcı `[\\/]`.
- Dosya yöneticisi önizlemesi (2. aşama):
  - Windows: Rust `cdylib` küçük resim sağlayıcı (IThumbnailProvider) + fareyle önizleme; kendi CLSID'i, HKCU kaydı, CRAFT ile yan yana; ayarlardan "önizlemeyi bu uygulama yapsın".
  - macOS: Quick Look eklentisi (planlanacak).
  - Linux: freedesktop thumbnailer (`.thumbnailer` dosyası + `karva-studio --thumbnail in out size`).
- Ortak işleyici `mesh-core`'u `default-features = false` (STEP'siz) kullanır; STEP için exe çağrılır.

## Uygulanan (2. aşama)
- `src-tauri/src/integration/`: `mod.rs` (status/set/startup, `--thumbnail` CLI), `windows.rs` (HKCU kayıt, DLL `%LOCALAPPDATA%\KarvaStudio\shell\karva_shell_<hash>.dll`, önceki CLSID `Prev.<i>.<ext>` olarak saklanır/geri konur, Run anahtarı `KarvaStudioPreview`), `hover.rs` (`--preview-agent`: UIA + IShellWindows, katmanlı panel, tepsi), `linux.rs`.
- DLL `src-tauri/build.rs` içinde iç içe cargo ile `--profile shell` (panic=unwind) derlenip `include_bytes!` ile gömülür.
- Tercihler: `HKCU\Software\KarvaStudio\Preview` (Exts, Hover, Autostart, Lang, Exe).
- Test: `cargo test -p karva-shell` (COM yolu, `samples/` gerekir). Gezgin işleyiciyi süreç içinde önbelleğe alır: kayıt değişince Gezgin yeniden başlamadan eski işleyici kullanılabilir.
- Slicer'la açma: `src-tauri/src/slicers.rs` (Windows: SHAssocEnumHandlers + Uninstall kayıtları, varsayılan = .stl'in varsayılan exe'si; Linux: .desktop + xdg-mime; macOS: /Applications). Tercih: Windows `Preview\Slicer`, diğerleri config dosyası. Komutlar `slicer_list/slicer_set/slicer_open`. Panelde 2. düğme + ok menüsü. Listeyi görmek: `cargo test -p karva-studio slicers -- --ignored --nocapture`.
- Ad geçişi: `windows::migrate_legacy` (`OLD_NAMES`: 3DCraft, 3DCraftora; kayıtlar, ajan, `.3bc`), `remove_old_dirs`, Linux `migrate_legacy`, arayüz verisi `lib.rs` `migrate_ui_data` (yeni klasörde dosya varsa dokunmaz). `hooks.nsh` PREINSTALL eski "3D Craftora" kurulumunu kaldırır; deb `conflicts/replaces: 3d-craftora`.
- Kaldırma: NSIS kancası `src-tauri/windows/hooks.nsh` → `--uninstall-cleanup` → `windows::cleanup` (kayıtlar başka konumdaki kopyaya aitse dokunmaz; güncellemede çalışmaz).
- `KARVA_NO_INTEGRATION=1`: açılışta kayıt/ajan işlemleri atlanır (deneme exe'si kurulu kopyanın kayıtlarını üstüne almasın).
- Günlük: `src-tauri/src/crash.rs` → `%LOCALAPPDATA%\KarvaStudio\log.txt` (diğerlerinde geçici klasör `karva-studio-log.txt`). Sırayla "başladı" (sürüm, Windows, argümanlar), "webview", "pencere kuruldu", "arayüz yüklendi", "dosya açılıyor/açıldı", "kapandı"; eksik satır sorunun yerini gösterir. Ana iş parçacığındaki panik ve sistem hatası pencere de açar. Sınama: `karva-studio.exe --crash-test panic|fault`. Yayın profili `panic = "unwind"` kalmalı (abort sessizce kapatır).
- Claude uygulamasından başlatılan exe yalıtılmış AppData/HKCU görür: gerçek koşul için `explorer.exe <exe>` ile aç.
- `hover.rs` durumuna yalnız `with` ile eriş (`try_borrow_mut`): Win32 çağrıları (`ReleaseCapture`, `SetWindowPos`…) içeriden yeni ileti gönderebilir. Sessiz kapanmada önce Olay Günlüğü (Application, 1000/1001, `karva-studio.exe`) ve süreç numarasına bak: çöken ana program değil ajan olabilir.
- `.3bc` dosya türü: Windows `bind_project` (HKCU, açılışta; uzantı başka programdaysa dokunmaz, kaldırırken silinir), Linux "Birlikte aç" ile mime kaydı, macOS `tauri.macos.conf.json`. Linux ve macOS denenmedi.
- README'deki Gezgin görüntüsü: `hover.rs` `explorer_shot` (`#[ignore]`). Klasörü Gezgin'de aç (ayrıntı görünümü, pencere en üstte), sonra `SHOT_DIR=… SHOT_FILE=vase.stl SHOT_OUT=… cargo test --profile fast-release -p karva-studio --lib explorer_shot -- --ignored --nocapture`; `tr-/en-explorer.png` yazar. Fareyi oynatmaz; yalnız dosya listesini çeker (adres çubuğu kişisel veri gösterir). `docs/images/thumbnails.png` `png_dump` çıktısındandır, küçük resim eklentisi aynı çiziciyi kullanır.
- Keşfet taraması `src-tauri/src/explore.rs`: sabit ve çıkarılabilir sürücüler, 2-8 iş parçacığı, sistem/gizli/AppData/node_modules atlanır, kısayol izlenmez; şüpheli uzantılar (obj, off, xyz, pts, asc) içeriğe bakılarak elenir. Veri `%LOCALAPPDATA%\KarvaStudio` (denemede `KARVA_DATA`): `explore-db.txt` (ilk satır başlık, sonra satır başına bir JSON) ve `thumbs/` (en çok 400 MB). Deneme kökü `KARVA_EXPLORE`. Linux ve macOS'ta denenmedi. Ölçüm: `whole_disk` (`#[ignore]`).
- Keşfet'te aynı dosyalar: `explore.rs` `compare` yalnız boyu eşit dosyaları okur, `digest` 128 bit özet verir (ikili STL başlığı katılmaz, `COLOR=` varsa katılır); özet `Item.hash`te saklanır, dosya değişmedikçe yeniden okunmaz. Buluttaki dosya okunmaz.
- Canlı izleme `explore_watch.rs`: sürücü başına bir `ReadDirectoryChangesW`; `wanted` gereksiz bildirimi eler, `follow` 1,5 sn durulunca `settle` ile yalnız değişen yolları işler ve `explore-changed` olayı gönderir. Bildirim taşarsa en sık 10 dakikada bir baştan tarar. USB (açık tutamak güvenle kaldırmayı engeller) ve ağ sürücüsü izlenmez; Linux ve macOS'ta izleme yok, yedek tarama var. Ölçüm (2026-12-23): boşta 15 sn'de 0,06 sn işlemci.
- Dosya silme `explore_delete`: yalnız listedeki dosya, yalnız çöp kutusuna (`SHFileOperationW` + `FOF_WANTNUKEWARNING`: çöp kutusu olmayan sürücüde Windows kendisi sorar; Linux `gio trash`, macOS Finder, ikisi denenmedi). Kalıcı silme ekleme.
