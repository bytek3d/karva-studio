---
name: gelecek
description: Karva Studio'nun gelecekte eklenebilecek özellikleri, öncelik sırası ve bir fikri kabul/ret ölçütleri. Kullanıcı "ne ekleyebiliriz", "gelecekte neler yapılabilir", "yeni özellik öner" dediğinde ya da yeni bir araç tasarlanırken kullan. Onaylı ve açık işler için roadmap'e bak.
---

# Gelecek

Buradakiler **öneridir, onaylı iş değildir** (2026-12-22). Kullanıcı seçmeden başlama. Seçilen madde `roadmap`e taşınır, buradan silinir.

## Yön
Karva Studio, dosyayı bulduğun an ile slicer arasındaki adımdır: gör, onar, uyarla, süsle, gönder. CAD ya da slicer olmaya çalışmaz.

Yeni fikir şu soruların çoğuna "evet" demeli:
1. 3B baskı yapan biri bunu sık yaşıyor mu?
2. Slicer bunu yapmıyor ya da kötü mü yapıyor?
3. Teknik bilgisi olmayan biri tek panelde kullanabilir mi?
4. Var olan çekirdekle (boolean, onarım, desen, ızgara) yapılabilir mi?
5. Üç platformda çalışır mı, internet istemeden?

## Her yeni araçta uyulacaklar (kullanıcının koyduğu kurallar)
- Modeli değiştiren araç önce **önizler**, sonra Uygula ile işler; katman olur, çift tıklayınca yeniden düzenlenir, geri alınır.
- Uzun işlem Esc ile durur (`cancel::check`).
- Bozuk modelde hata verip bırakma: kendin onar ve devam et.
- Ayarlarda sayı alanı + eksi/artı düğmesi, ayar başına sıfırlama; panel kaydırma istemeden sığmalı.
- Üzerine gelince çizimli ipucu, TR ve EN metin, asistanın kullanabilmesi için `EditOp` + `assistant-guide.md`.
- Bambu Studio alışkanlıklarına uy; kodunu alma (AGPL).
- Saf Rust çekirdek. Dış paket için önce sor.

## Önerilen sıra
Önce `roadmap` 1. bölüm: gerçek kurulum ve gerçek modelle denemeler. Yeni araç bundan sonra.

### A. Az emek, çok fayda
| Fikir | Ne yapar | Dayandığı yer |
|---|---|---|
| **Baskıya hazır mı?** | Tek düğme: açık kenar, ince duvar, çıkıntı, tablaya sığma, kopuk parça. Her satırda "Düzelt" ya da "Göster" | `stats`, `repair`, `thicken`, çıkıntı ve kalınlık görünümü |
| **Yazıcı seçimi** | Tabla ölçüsü (hazır liste + elle); sığmayan modeli işaretler | tabla çizimi, `arrange` |
| **İşlem tarifi** | Katman listesini kaydet, başka dosyaya uygula | `layers.rs`, `.3bc` |
| **Toplu işlem** | Bir klasörü onar, dönüştür, tarif uygula | `io`, işlem tarifi |
| **Ölçüyle ölçekle** | İki nokta seç, gerçek uzunluğu yaz, model ona göre ölçeklenir | ölçüm aracı, `transform` |
| **Dizi çoğalt** | Doğrusal ve dairesel çoğaltma | `objects.rs` |
| **Hizala** | Modelleri yüzeyden, merkezden, kenardan hizala | `transform`, yüzey seçimi |
| **Hazır kalıplar** | İsimlik, anahtarlık, QR kod, kutu + kapak, etiket; ölçüler ayarlı | `shapes`, `text`, `boolean` |

### B. Orta emek, ayırt edici
| Fikir | Ne yapar | Dikkat |
|---|---|---|
| **Fotoğraftan kabartma / litofan** | Resmi düz ya da silindirik yüzeye işler | Desen motoru (`pattern`, `wrap`) yükseklik haritasıyla genişler; resim çözme tarayıcıda yapılabilir |
| **Büyük modeli böl** | Tablaya sığacak parçalara kendisi böler, bağlantıları koyar | Yazıcı seçimi ister; `cut` + `connect` |
| **Kenar yuvarlatma ve pah** | Seçilen keskin kenarı yuvarlar | Üçgen ağda zor; önce düz iki yüz arasındaki kenarla sınırla |
| **Kafes / Voronoi gövde** | Hafif, delikli dekoratif gövde | Izgara tabanlı (`hollow`, `scan`); bellek sınırı |
| **Taramayı modelle karşılaştır** | İki yüzeyin farkını renkle gösterir, hizalar | `topo::Surface::closest`; en yakın nokta hizalaması |
| **Destek boyama** | Destek istenen/istenmeyen yeri boya, 3MF'ye yaz | Slicer'ların 3MF alanı dosyadan doğrulanmalı |
| **Simetrik şekillendirme** | Fırça karşı yana da uygular | `sculpt`, `clay` |
| **Yaylı geçme ve menteşe** | Hazır mekanik bağlantılar | Boşluklar gerçek baskıyla ayarlanmalı |

### C. Büyük işler (ayrı aşama, önce karar)
- **wgpu görüntüleyici:** WebGL'in yerine. Yalnız 10M+ üçgen günlük ihtiyaç olursa; bugün 3M üçgen tümleşik kartta 59 kare/sn. Ara adım: uzaktayken seyreltilmiş görüntü (LOD), arayüze yalnız değişen parçayı göndermek.
- **Ölçülü çizim (sketch):** 2B çizip uzatma. CAD'e kayma riski; en çok çizgi, yay, uzatma, çıkarma.
- **Yapay zekâyla metinden/resimden model:** dış hizmet ister; hangi verinin gittiği açık yazılmalı, kullanıcının kendi hesabı kullanılmalı.
- **Eklenti düzeni:** işlem tarifi ve asistan işlemleri oturduktan sonra.
- **macOS Quick Look:** `roadmap` 4.

### Biçimler
Öncelik: GLB/glTF (okuma), DXF (2B, uzatarak), LAS/LAZ ve E57 (tarama), STEP okumanın sağlamlaştırılması. Ağı STEP olarak yazma: istenir ama sonuç düzenlenebilir katı olmaz, bunu açıkça söyle.

### Dağıtım
Uygulama içinden güncelleme (`roadmap` 3), kod imzalama (Windows uyarısı, macOS engeli; ücretli, kullanıcı karar verir), winget, tanıtım sayfası, kısa videolar, Intel Mac paketi, yeni diller.

## Yapılmayacaklar
- Dilimleme (G-code üretme): slicer'ın işi.
- C++ ya da OpenCASCADE bağlama; AGPL/GPL kod kopyalama (PolyForm Noncommercial ile bağdaşmaz).
- Hesap açma, zorunlu internet, habersiz veri gönderme.
- UPX sıkıştırma (virüs uyarısı), tarayıcıyı içine gömme.
