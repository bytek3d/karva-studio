# Karva Studio

Genel 3B dosya önizleme ve basit düzenleme uygulaması (Tauri 2 + React/Three.js arayüz, saf Rust çekirdek). Hedef Windows; Linux deneme amaçlı. macOS desteklenmez (kullanıcı kararı, 2026-12-23).
Çekirdek saf Rust kalır, C++ eklenmez.

Ayrıntı için kodu baştan okumak yerine önce ilgili skill'i yükle:
- `build-test`: derleme, test, çalıştırma
- `mesh-core`: geometri çekirdeği, yeni biçim/işlem ekleme
- `frontend`: arayüz, komut köprüsü, tema, TR/EN
- `ajan`: bağlı yapay zekâ ajanının komutları; **her geliştirmede uygulanır**
- `platform`: platform ayrımı, dosya yöneticisi önizlemesi
- `roadmap`: yapılacaklar, bilinen sorunlar, sıradaki aşama (bir iş bitince güncelle)
- `gelecek`: eklenebilecek özellikler, öncelik ve kabul ölçütleri (yeni araç tasarlarken bak)

Ad: görünen ad "Karva Studio" (2026-12-22, önce "3D Craftora"); kayıt defteri/sınıf/klasör kimlikleri "KarvaStudio", uygulama kimliği `com.bytek3d.karvastudio`. Eski "3DCraft"/"3DCraftora" kayıtları açılışta `migrate_legacy`, arayüz verisi `migrate_ui_data` ile taşınır. Crate adı `karva-studio` (önce `craft3d`), Windows exe'si `KarvaStudio.exe`, eklenti `karva-shell`. Eski adlar yalnız geçiş kodunda kalır (`OLD_NAMES`, `migrate_*`, `hooks.nsh`). Depo: github.com/bytek3d/karva-studio (PolyForm Noncommercial, 2026-12-22; önce MIT).

Yapımcısı ve sahibi: **ByTEK** (logo `assets/bytek-*.png`).

Kurallar: cevaplar kısa ve Türkçe. Her geliştirmenin ajan komutu ve entegrasyonu da yapılır (`ajan` skill'i). Yer seçen her araç (delik, parça, yazı, çizim, ölçüm…) deliğin, cebin ve yüzün **merkezine oturur** (`centre`, `frontend` skill'i). Silen her düğme önce onay sorar (`useSure`). Dış paket eklemeden önce sor. Bir şey değiştiğinde ilgili skill'i de güncelle.

## Aşamalar
1. İskelet + görüntüleyici + okuma/yazma (bitti, 2026-12-20)
2. Dosya yöneticisi önizlemesi (Windows ve Linux, bitti)
3. Düzenleme araçları (bitti, 2026-12-21)
4. Paketleme ve CI (ayarlar hazır, denenmedi); uygulama içinden güncelleme yazıldı (GitHub Releases), gerçek yayınla denenmedi
