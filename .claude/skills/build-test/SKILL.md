---
name: build-test
description: Karva Studio derleme, test ve çalıştırma komutları. Kod değiştikten sonra derlerken, test koşarken ya da uygulamayı açarken kullan.
---

# Derle ve test et

Kök: depo klasörü (Cargo workspace: `crates/mesh-core`, `src-tauri`).

| Değişen yer | Komut | Süre |
|---|---|---|
| `crates/mesh-core` | `cargo test -p mesh-core` | ilk sefer uzun (truck/STEP), sonra saniyeler |
| `src-tauri` | `cargo test -p karva-studio` / `cargo build -p karva-studio` | |
| `src/` (React) | `npm run build` (tsc + vite) | ~5 sn |
| Uygulamayı aç (geliştirme) | `npm run tauri dev` | arka planda koş |
| Tek exe (paketsiz) | `npm run tauri build -- --no-bundle` → `target/release/KarvaStudio.exe` (ad `tauri.windows.conf.json` `mainBinaryName`; crate ve cargo çıktısı `karva-studio`) | uzun, arka planda |
| Hızlı yayın denemesi | `cargo build --profile fast-release -p karva-studio` | |

Kurallar:
- Uzun derlemeleri `run_in_background` ile koş; çıktıyı `grep -E "^(error|warning)|-->|test result"` ile süz, tam log okuma.
- `target/` kökte (workspace). `src-tauri/target` yoktur.
- STEP testi `step::tests::diag_step` `#[ignore]`: `STEP_DIR=... cargo test -p mesh-core diag_step -- --ignored --nocapture`.
- Geliştirme sunucusu portu 1430.
- Fareyle önizleme ajanı `target/debug/karva-studio.exe`'yi kilitleyebilir; o zaman `cargo test -p karva-studio --lib` ve fast-release kullan.
- Gerçek uygulamayı betikle deneme: `KARVA_NO_INTEGRATION=1 WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=--remote-debugging-port=9333 target/fast-release/karva-studio.exe dosya.stl`, sonra DevTools protokolüyle (Node `WebSocket`) fare/klavye ve ekran görüntüsü.
- Önizleme çizimini PNG'ye dökme: `DUMP_DIR=... DUMP_FILES="a.3mf;b.3mf" cargo test -p mesh-core png_dump -- --ignored`.
- Sürüm kökteki `Cargo.toml`'da; `package.json` aynı olmalı (`versions_match` testi), `tauri.conf.json`'a sürüm yazılmaz.
- CI: `.github/workflows/ci.yml`. Ana dalda `test` (Windows ve Linux) ve `warm` (bağımlılık ya da derleme ayarı değişince yayın önbelleğini hazırlar, anahtar `scripts/cache-key.sh`); etikette `tested` (`scripts/tested.sh`: aynı commit ana dalda geçti mi, sürüyorsa bekler) + `package` → `release`. Testler etikette yeniden koşmaz.
- Gerçek uygulamayı CDP ile sürerken (`WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=--remote-debugging-port=…`) her koşuda ayrı `WEBVIEW2_USER_DATA_FOLDER` ver; zorla kapatılan koşunun klasörü bir süre kilitli kalır (0x800700AA). `KARVA_NO_INTEGRATION=1` Gezgin kaydını atlar.

- Kullanıcıya deneme için `fast-release` exe'si ver (~40 sn); yayın derlemesini (~8 dk) yalnız sürüm çıkarken yap. Yayın derlerken `KarvaStudio.exe` açıksa son adım (yeniden adlandırma) "Erişim engellendi" verir.
- Yayından önce GitHub'ın gördüğünü dene: commit'i boş bir klasöre `git clone` et, orada CI'ın komutunu koş (`cargo test -p mesh-core -p karva-studio`). 0.2.1 yerelde geçti ama testin istediği `samples/kutu.stl` depoda olmadığı için CI'da düştü. Testin okuduğu örnekler (`kutu.stl`, `torus_renkli.ply`) depodadır, `samples/` içindeki diğerleri gitmez.

## Yayın (kullanıcı kuralı: GitHub'a yüklerken Release de yayımlanır)
1. Sürümü `Cargo.toml` (workspace) ve `package.json`'da birlikte artır, commit et, `main`e al; CI Windows ve Linux'ta yeşil olmalı.
2. `git tag v<sürüm> && git push origin v<sürüm>` → `.github/workflows/ci.yml` paketleri derler, Release'i taslaksız yayımlar. Etiket, `main`e gönderilmiş commit'te olmalı; yoksa `tested` yayını durdurur. Bağımlılık değiştiyse önce `warm`ın bitmesini bekle, yayın daha kısa sürer.
3. Uygulama `releases/latest`e bakar: etiket `v1.2.3` biçiminde olmalı; ön sürüm ve taslak görünmez, depo gizliyken 404.
4. İmza: CI `src-tauri/tauri.release.conf.json` ile paketler, anahtar Secrets `TAURI_SIGNING_PRIVATE_KEY`. Gizli anahtar yapımcıdadır, depoya girmez. `scripts/latest-json.mjs` dosya adlarını düzeltir ve `latest.json`u yazar; paket adı değişirse `KINDS` de değişir.
5. Güncellemeyi yerelde deneme: `TAURI_CONFIG='{"plugins":{"updater":{"endpoints":["http://127.0.0.1:8899/latest.json"],"dangerousInsecureTransportProtocol":true}}}'` ile derle, exe'nin yanına boş `uninstall.exe` koy, `localStorage` `updateSeen`e yeni etiket yaz. Sahte kurulum programı `npx tauri signer sign -f` ile imzalanır. Bu exe'yi kullanıcıya verme.
6. Hedef Windows, Linux deneme amaçlı. macOS desteklenmez, CI'da da yok (kullanıcı kararı, 2026-12-23); geri ekleme.
7. Kişisel veri (kullanıcı kuralı): göndermeden önce farkı, commit e-postasını ve ekran görüntülerindeki dosya yolunu tara. Yerelde derlenen exe'de kullanıcı klasörü yolu geçer, yayına yalnız CI paketi konur. `git push --tags/--all` kullanma.
8. Yayın sayısı (kullanıcı kuralı, 2026-12-23): yeni yayın çıkınca CI yalnız güncel ve bir önceki yayını bırakır, eskileri siler; etiketler kalır.
