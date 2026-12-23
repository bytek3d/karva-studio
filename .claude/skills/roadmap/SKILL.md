---
name: roadmap
description: Karva Studio yapılacaklar listesi; açık işler, bilinen sorunlar ve sıradaki aşamalar. Kullanıcı "sıradaki iş", "yapılacaklar", "nereden devam edelim" dediğinde ya da yeni bir aşamaya başlarken kullan.
---

# Yapılacaklar

Bir iş bitince buradan sil ya da "Bitenler"e taşı, tarih yaz. Yeni iş çıkınca ekle.
Durum: 1–3. aşamalar bitti (2026-12-21). Depo: github.com/bytek3d/karva-studio (gizli; ilk kullanılabilir sürümde herkese açılacak, PolyForm Noncommercial, 2026-12-22; önce MIT).

## 1. Elle denenecekler (kısa)
- [ ] ByTEK yapımcı yazısı/logosu (2026-12-22) 0.2.2 ile eklendi; kurulum penceresinde ve indirilen exe bilgisinde görülmeli.
- [ ] **Gezgin küçük resimleri**: Gezgin yeniden başlatılınca küçük resimler Karva Studio DLL'inden ve doğru renklerle gelmeli (eski DLL explorer.exe'de önbellekte kalabilir).
- [ ] **Slicer'a gönder**: gerçekten bir slicer açılıp dosya yüklenmeli.
- [ ] **NSIS kurulum/kaldırma**: 0.2.2 paketi kurulup denenmedi; eski "3D Craftora" kurulumunu kaldırıp ayarları taşıdığı da görülmeli. v0.1.x Release'lerini kullanıcı 2026-12-22'de sildi; yerel geçmiş aynı gün tek commit yapıldı (lisans değişti), eskisi yerelde `dist-exe/eski-gecmis.bundle`. Kaldırınca `--uninstall-cleanup` HKCU kayıtlarını silmeli; bu da denenmedi. Linux paketi de gerçek makinede açılmadı, paketler imzasız.

- [ ] **2026-12-22 değişikliklerinden elle denenecekler**: döndürme halkasını sürükleme, fırçayla uzun darbe, gerçek (büyük) modelde desen ve duvar kalınlığı süresi, katmanlarda çoklu model.
- [ ] Taramadan katı yapay taramalarla denendi; kullanıcının gerçek taramasıyla denenmedi. LAS/LAZ ve E57 okunmaz. Çok ince levhalar ve nokta aralığından küçük ayrıntılar kaybolur; XYZ/PCD için Gezgin önizlemesi yok.
- [ ] Desen: silindir kaplamada yan yüzle üst yüz arasında, otomatik kaplamada yön değişen yerde desen kaynaşır/kırılır. Derin desen dar yerlerde kendini kesebilir (denetlenmez).
- [ ] Eklenen parçayı yeniden düzenleme yalnız aynı oturumda çalışır (ayarları dosyaya yazılmaz).
- [ ] Katmanlar oturumluktur (dosyaya yazılmaz); sıralama yok; sonradan ayar değiştirme yalnız eklenen yazı ve şekillerde var.

- [ ] Yüzeyden birleştir kullanıcının kendi iki yarısıyla denenmedi (`kapak-1.stl` kesilip aynalanarak denendi). Kalınlaştırma kendini kesen taramada bütün yüzeyi ~0,3 mm ızgarayla baştan örer.
- [ ] Dış kenarı kapatınca tırtıklı kenarda küçük kesişmeler kalıyor (`1494dis.stl`: 358 binde 244 üçgen; 2026-12-23'te 568'den indi). Bu yüzden o kenara denk gelen Çıkar gövdeyi baştan örebilir; kesme sorunsuz.
- [ ] Açık kenar çizgileri ve katman kaydırıcısı (2026-12-23) betikle denendi; kullanıcı kendi eliyle denemeli.
- [ ] Asistanda Claude: kullanıcı "Giriş yap" ile girdikten sonra gerçek yanıtla denenecek.

- [ ] Ölçü değiştirme (kalınlık, yuva, yükseklik, delik yeri; 2026-12-23) betikle denendi: bazı ölçüler "burada verilemiyor" ile reddedilir (gerçek üç modelde 62 denemenin 5'i). Eğik ve kavisli yüzeyler arası ölçü değişmez.
- [ ] STEP: 94 gerçek dosyanın 93'ü kapalı açılıyor; kalan biri açık ağ içeriyor. Çok parçalı iki büyük montajda bazı gövdeler açık kalıyor (birinde 93 gövdenin 11'i: onu 1 mikronluk yazı katmanı, biri 6 açık kenarlı gerçek parça; öbürü açık yüzeyli).
- [ ] Çap değiştirme, çap ölçme ve "Baskıya hazır mı?" (2026-12-23) betikle denendi; kullanıcının kendi parçasıyla denenmedi.
- [ ] Fare düzeni Bambu Studio ile yan yana denenemedi (bilgisayar kullanımdaydı): sol döndürür, orta/sağ kaydırır, tekerlek yakınlaştırır, model sürüklenince taşınır. Tekerlek yönü/hızı ve boşluktan sürükleme karşılaştırılmalı.
- [ ] Yapımcının bilgisayarında küçük resim kaydı eski "3D Craftora 0.1.2"yi ve olmayan bir DLL'i gösteriyor; Karva Studio kurulunca düzeldiği görülmeli.

## 2. Bilinen küçük sorunlar
- [ ] Fırça küre biçimli: ince levhada yarıçap kalınlıktan büyükse arka yüz de boyanır.

- [ ] Delik, başka bir deliğin içinden ya da parça kenarından geçemez (reddedilir; bunun yerine ikinci bir modelle Çıkar kullanılabilir).
- [ ] Bağlantı boşlukları (0.15 mm) ve tırnaklı geçmenin sıkılığı gerçek baskıyla denenmedi.

- [ ] İçi boşaltılmış modeli delince ya da kesince birkaç sıfıra yakın alanlı üçgen ("Bozuk üçgen") kalabiliyor; ağ kapalı kalıyor. Boşluk Kesit görünümüyle görülür.
- [ ] Bozuk alanı onar yapay bozuk modellerle denendi; kullanıcının gerçek STL'iyle denenmedi.
- [ ] Bozuk alanı onar, sağlam ve kavisli yüzeyde (seyrek, uzun üçgenli modelde) çıkıntı yapabiliyor: alan tek düzleme açılıyor. Önizlemede görünür.
- [ ] Çoklu modelde bağlantılı kesme önizlemesi diğer modelleri de kırpılmış gösterir (yalnız görüntü).

## 3. 4. aşama: otomatik güncelleme
- Kod hazır (2026-12-23): uygulama yayını izler, indirir, imzasını denetler, kurar (`src-tauri/src/update.rs`, `UpdateDialog.tsx`). Yerel sahte yayınla denendi: indirme, yüzde, durdurma, kaydetme sorusu, bağlantı yok, paket yok, bozuk imza, açık ikinci pencere, kurulum programının başlaması. Paketleme imzayı üretiyor.
- [x] İmza anahtarı GitHub Secrets'ta, CI her itmede uygulamadakiyle eşleştiğini denetler (`scripts/check-key.mjs`).
- [ ] Depo açılıp ilk yayın çıkınca gerçek yayınla dene: kurulu 0.x → 0.y; AppImage hiç denenmedi. 0.2.2 ve öncesi kendini yenileyemez, elle kurulur.

## 5. İlk herkese açık sürüm öncesi
- [ ] Sürüm 0.1.0 → 1.0.0 kararı, CHANGELOG.
- [ ] Depoyu herkese aç (kullanıcı yapar).

## 6. Sonraki sürümler (kullanıcı kararı, 2026-12-22: 0.2.2'den sonra, başlamadan önce haber ver)
(Boş: seçilen maddeler 2026-12-23 (8) ile bitti.)

## Fikirler (sorulmadan yapma)
Yeni özellik önerileri ve sırası `gelecek` skill'inde; seçilen madde buraya taşınır.
Kullanıcı "3B işleri kolaylaştıran tam teşekküllü bir yapı" istiyor (2026-12-21); sıra ona sorulacak:
- Seçim sınırını yumuşatma (çekilen alanın kenarı üçgen sınırını izler).

## Bitenler
- 2026-12-20: 1. aşama (iskelet, görüntüleyici, okuma/yazma).
- 2026-12-21: 2. aşama (Windows Gezgin + hover, Linux thumbnailer), slicer'a gönderme, simge, 3. aşama düzenleme araçları, tema, README, ad değişikliği (3D Craftora), GitHub'a ilk yükleme.
- 2026-12-21: Photoshop tarzı araç çubuğu + seçenek çubuğu, model üstü tutamaçlar (taşı/döndür/ölçekle/kesme düzlemi), eğik kesme, sağ tık menüsü, 3MF yüz renkleri (Bambu/Orca/Prusa boyaları) ve doğru sRGB tonları, dengeli kesit kapağı, büyük üçgenlerde çalışan fırça, paketleme ayarları + kaldırma temizliği, CI dosyası, tek sürüm kaynağı (`Cargo.toml`). Taşı, döndür, ölçekle, kes, yatır, parça boya/sil/tut, fırça ve geri al gerçek uygulamada denendi.
- 2026-12-21: kesmeye bağlantılar (pin, ayrı pin, tırnaklı, vida), delik delme, yüzeyi it/çek, şekillendirme fırçası.
- 2026-12-21: ölçüm (mesafe, X/Y/Z, açı, et kalınlığı) ve içini boşaltma + ilk duvar deliği.
- 2026-12-21: aynı tablada birden çok model (ekle, seç, çoğalt, diz, ayır, birleştir), 3MF'ye ayrı nesne yazma, %20 dolulukta gram tahmini.
- 2026-12-21: Office tarzı şerit menü + çizim ikonlar + yüzen ayar paneli, kenarlarla sınırlı alanı boyama, gövde kaynaştırma/çıkarma/kesişim, seçili modelin dış hattı, yeni program ikonu.
- 2026-12-21: bozuk alanı tıklayıp onarma, bozukları bulma, tek delik kapatma, fırça/alan/parça seçimi ve seçime işlemler, yeniden örme, baştan katılama, hazır şekiller, hızlı üçgen ağ görünümü, yön küpü, büyük modelde hızlı görüntü kurma.
- 2026-12-21: CI üç platformda başarılı, ilk Release `v0.1.0` yayımlandı (kurulum, portable, dmg, deb, AppImage; ~25 dk).
- 2026-12-21: 0.1.0'da önizleme panelinin düğmesi ajanı çökertiyordu (iç içe `WM_CAPTURECHANGED` + `RefCell` + `panic=abort`), program açılmıyordu. 0.1.2'de düzeltildi, testi var; açılış/çökme günlüğü 0.1.1'de eklendi.
- 2026-12-22: seçim sınırı ayarı, onarım paneli, Esc ile durdurma, beyaz seçim çerçevesi, Bambu tarzı döndürme halkaları, kapatırken kaydetme sorusu, işlem katmanları, pozitif/negatif parça ve yazı, yüzey deseni (13 hazır + SVG), bük/bur/daralt, kesit, çıkıntı, duvar kalınlığı, seçimi sadeleştirme, çizimli ipuçları. Gerçek uygulamada betikle denendi; GitHub'a gönderilmedi.
- 2026-12-22: nokta bulutu okuma (PLY, OBJ, XYZ, PTS, ASC, PCD) ve taramadan katı gövde.
- 2026-12-22: yüzeyin biçimini alan yazı/şekil, eklenen parçanın kendi okları ve yeniden düzenlenmesi, bük/bur eksen seçimi ve önizlemesi, 29 yeni desen (9 ahşap), fare takılmasını gideren arka plan hazırlığı, güçlü ekran kartı seçimi, Hamur aracı (uzat/bük, çek, şişir, bur), desende yön (otomatik/yatay/dikey) ve taraf seçimi. GitHub'a gönderilmedi.
- 2026-12-22: işlemlerde önizleme çubuğu (Uygula/Vazgeç/Öncesi), katmana çift tıklayıp yeniden düzenleme, `.3bc` proje dosyası, onarım fırçası, 13 iç trim deseni + karbon + şimşek + pütür, desen sonrası yüzey temizliği, kaydırıcılarda −/+. GitHub'a gönderilmedi.
- 2026-12-22 (2): desen yarıkları giderildi (yeniden örme artık katlamıyor), tek parça sarma, desen arama, ayar başına sıfırlama, SVG sınırı kalktı, kaynaştırma/yazı/delik kendisi onarıyor. Bilinen: bütün saksıda ince desen önizlemesi 14-16 sn.
- 2026-12-22 (3): yapay zekâ asistanı (kurulu ajanla sohbet, önizlemeli işlemler), dosyalarda "Karva Studio <sürüm>" imzası, renksiz tek model slicer'a STL gider. Açık: Claude Code, Gemini CLI ve Codex ile gerçek deneme.
- 2026-12-22 (4): düğümlü (manifold olmayan) kenar onarımı, ince duvarı kalınlaştırma, yüzeyden birleştirme, SVG / çizim aracı (tek parça), 30 hazır çizim (çiçek, böcek…), 9 örgü/zincir/halka deseni, dosya yolunu kopyalama, asistanda kurulu bütün ajanlar.
- 2026-12-22: 0.2.1 yeni depoya yüklendi, CI'da eksik örnek dosya yüzünden düştü, Release çıkmadı; 0.2.2 düzeltti ve ByTEK yapımcı bilgisini ekledi (yukarıdaki 2026-12-22 işlerinin tamamı).
- 2026-12-22 (5): ters yüzlü dosyada canlı desen ve doğru yönde kabartma, kesme düzleminde dereceli halkalar, Bambu tarzı Yüzeyden yatır. Ad "Karva Studio" oldu (0.2.2 bu adla ve yeni ikonla çıkar); kurulum eski "3D Craftora" kopyasını `hooks.nsh` PREINSTALL ile kaldırır, gerçek kurulumda denenmedi.
- 2026-12-23: yüzeyden birleştirmede yumuşak kenarlı düz taban seçilebiliyor (`cup.3mf`), yuvarlak alan (çap, yüzeyin ortasına oturtma). Yuvarlak alanla "Arayı doldur" yalnız testte denendi.
- 2026-12-23 (2): onarım açık taramayı yelpaze gibi kapatmıyor (`1494dis.stl`); "Var olan yüzeyi koru" ve "Dış kenarı da kapat" seçenekleri; önceki katman kapanınca yüzeyden birleştirme doğru yüzde kalıyor (yeni projelerde).
- 2026-12-23 (3): açık kenar görünümü, katman kaydırıcısı, "Uçları kapat" (tarama boş kalır), Kırığı tamamla (simetri, düz yüzler, çevre, çizim), Tablaya böl (yazıcı listesi, pinli), dosya açılınca tablaya ortalama. Bilinen: uç kapatma `1494dis.stl`de ~15 sn; tırtıklı kenarda birkaç yüz kesişen üçgen kalır. Gerçek kırık taramayla denenmedi.
- 2026-12-23 (4): ölçüyle ölçekleme (Ölç aracında), yazıcı tablasını gösterme, tablaya bölmede sürüklenebilir kesim yerleri.
- 2026-12-23 (5): Yumuşat, Keskinleştir, Sadeleştir, Üçgenleri incelt, Yeniden ör, İnce duvar için fırça seçeneği; dil seçimi ve hata metinlerinin İngilizcesi; İngilizce README + `README.tr.md`, ekran görüntüleri. Bilinen sınır: tamamen kopmuş uç (el, parmak) çevreden geri gelmez, simetri ya da çizim gerekir.
- 2026-12-23 (6): açılış penceresi, amaca göre otomatik yönlendirme, baskı desteği (ağaç/direk/duvar, arayüz katmanı), dişli delik. Bilinen: iç içe gövdeli karışık modelde (`cup.3mf`) destek yer yer modele ~0,5 mm girer, bazı dar yerlere inemez (panelde kırmızı); gerçek baskıyla denenmedi.
- 2026-12-23 (7): işlem yüzdesi ve bekleme yazısı, büyük modelde donma giderildi (parçalı aktarım, hızlı duruş hesabı), kaba ilk görünüm, Bambu benzeri destek ayarları (ayrı üst/alt arayüz ve boşluk, boya/engelle, ayrı model), orijinale/varsayılana dön, WebView menüsü kapalı.
- 2026-12-23 (8): tek deliğin/milin çapını değiştirme, Ölç aracında çap, "Baskıya hazır mı?", yeni yön küpü, Bambu Studio fare düzeni, Enter ile işlenen sayı kutuları, README'de Gezgin önizlemesi. Bilinen: Benchy'nin Ø10 bacasını ve benzeri dar yerleri küçültmek "Bu çap buraya sığmıyor" ile reddedilebilir; keskin kenarı olmayan yuvarlak yer değiştirilemez. 0.4.0 ile çıktı.
- 2026-12-23 (9): STEP okuma baştan elden geçti (açık kenarlar, metre birimi, eksik yüzler, çok delikli düzlem, ayrı gövdeler, gömülü ağ), tek yerin ölçüsünü değiştirme düz yüzeylere ve delik yerine genişledi. 0.4.0 ile çıktı.
- 2026-12-23 (10): ajana yeni komutlar (delikleri bulma, çap, ölçü, delik taşıma, ölçme, baskı denetimi, yüzeyden birleştirme, çizim, bağlantılı kesme); her aracın ajan karşılığını test denetler. Hazır yanıtla denendi, gerçek ajanla denenmedi. Yuvarlak yer tanıma STEP'ten gelen çapraz üçgenli silindirde doğru çapı veriyor. 0.4.0 ile çıktı.
- 2026-12-23 (11): Keşfet sekmesi (diskteki modeller, süzgeç, hariç tutma, gizleme, önbellek), yer seçen araçlarda ortak merkez bulma, var olan deliğe vida dişi, özel vida çapı, önce doldurma, model başına göster/gizle, silme onayı; hepsinin ajan komutu. Bilinen: "Önce doldur" yalnız yuvarlak delikte; merkez taramalarda bulunmayabilir. 0.4.0 ile çıktı.
- 2026-12-23 (12): Keşfet'te içerik özetiyle tekilleştirme ve konum listesi, fareyle döndürme, onaylı silme (çöp kutusu), canlı izleme (Windows) ve yedek tarama aralığı; ajan: `copies`, `revealFile`, `deleteFile`. USB sürücüde izlenmeme ve çöp kutusu olmayan sürücüde silme gerçek donanımla denenmedi. 0.4.0 ile çıktı.
- 2026-12-23 (13): Keşfet'te konumlar yeniden eskiye + oluşturma tarihi, Slicer'da aç, Bilgi penceresi; hareketli Hakkında penceresi, Tekirdağ/Türkiye. Keşfet'ten gerçek slicer açılışı denenmedi. 0.4.0 ile çıktı.
- 2026-12-23 (14): birden çok yer birlikte: delik del (dişli, doldurmalı dahil), çap değiştirme, yüzey it/çek, delik kapatma, parça/yazı/çizim ekleme; ajan `spots`/`holes`. 0.4.0 ile çıktı.
- 2026-12-23: 0.4.0 (Windows ve Linux): (8)–(14) arasındaki bütün işler. Uygulama içi güncelleme 0.3.1 → 0.4.0 ile gerçek kurulumda denenebilir.
- 2026-12-23: macOS desteği kaldırıldı (kod, paket ayarı, CI, belgeler); hedef Windows, Linux deneme amaçlı.
- 2026-12-23 (15): Vida dişi aracı: milin dışına (erkek) ve deliğin içine (dişi), baştan sona ya da uçtan, geçme payı (sıkı/normal/gevşek), standartlar (metrik normal/ince, UNC, UNF, BSW, boru G, trapez Tr, elle); ajan komutu `thread`. Gerçek baskıyla denenmedi; konik boru dişi (NPT, R), sol diş ve çok ağızlı vida yok. Yeni sürüm çıkmadı.
- 2026-12-23 (16): pürüzlü deliğin merkezine oturma, doldurup düzgün delme; açık modelde delme hatası. İçinde kalıntı olan delikte merkez ancak bir kez delinince bulunur; o ikinci delmede çevre yüzeyde hafif çizgilenme görüldü, nedeni araştırılmadı.
- 2026-12-24: 0.5.0 (Windows ve Linux): vida dişi (erkek/dişi, standartlar, geçme payı), açık modelde delme düzeltmesi, pürüzlü delik.
