<img src="assets/icon.png" width="112" alt="">

# Karva Studio

[English](README.md) · **Türkçe**

*Karva*, İngilizcede oymak anlamındaki "carve" kelimesinden gelir.

3B baskı yapanlar için hızlı, sade bir **3B dosya önizleme ve düzenleme** uygulaması.
Modeli açın, kontrol edin, onarın, baskıya hazırlayın ve tek tıkla slicer'a gönderin.

![Tek bir deliğin çapını değiştirme](docs/images/tr-diameter.png)

## Ne işe yarar?

İnternetten indirdiğiniz, taradığınız ya da kendiniz çizdiğiniz modeli baskıya götürene kadar olan işleri tek programda toplar. Modeli baştan çizen bir CAD programı değildir; **hazır modeli** inceler, düzeltir ve değiştirir.

| Amacınız | Karva Studio'da |
|---|---|
| Dosyada ne olduğuna çabucak bakmak | Çift tıklayıp açın ya da Windows Gezgini'nde fareyle üzerine gelin |
| Bilgisayardaki bütün 3B modelleri bulmak | **Keşfet** sekmesi diskleri tarar, modelleri resimleriyle listeler |
| Baskıya uygun mu, bozuk mu bilmek | **Baskıya hazır mı?** altı konuyu denetler, her sorun için *Göster* ya da *Düzelt* sunar |
| Bozuk ya da delikli modeli düzeltmek | Otomatik onar, delikleri kapat, bozuk alanı fırçayla onar |
| 3B taramayı basılabilir yapmak | Taramadan katı, uçları kapat, fırçayla yumuşat |
| Kırık bir parçayı tamamlamak | Kırığı tamamla: simetriden, çevreden ya da çizerek |
| Yazıcıya sığmayan modeli basmak | Tablaya böl: pinli, birbirine geçen parçalar |
| Modeli kişiselleştirmek | Yazı, SVG, yüzey deseni, renk, hazır şekil ekleme |
| Ölçüsü yanlış modeli düzeltmek | İki noktayı ölçüp gerçek uzunluğu yazın |
| Dar gelen tek bir deliği düzeltmek | Deliğe tıklayıp yeni çapını yazın; modelin geri kalanı aynı kalır |
| Var olan deliğe vida dişi açmak | *Delik del* ile deliğe tıklayın: merkezi kendiliğinden bulunur, M10 ya da M15 gibi özel çap seçin |
| Duvarı, yuvayı ya da yüksekliği değiştirmek | Yüzeye tıklayıp yeni ölçüyü yazın; yalnız orası kayar |

**Kimler için?** 3B yazıcısı olan hobi kullanıcıları, tarama yapanlar, eğitimciler ve yedek parça onaranlar. İşletmede ya da para kazandıran bir işte kullanmak için [izin gerekir](#lisans).

## İndirme

Kurulum dosyaları [Releases](https://github.com/bytek3d/karva-studio/releases) sayfasındadır. Windows için kurulum programı ve kurulum istemeyen tek `.exe` vardır.

**Windows** ana sürümdür.

> **Linux deneme aşamasındadır.** Paket otomatik testlerden geçer ama gerçek bilgisayarda henüz denenmedi. **macOS paketi şimdilik yok**; Mac'te [kaynaktan derleyebilirsiniz](#derleme-ve-çalıştırma). Fareyle önizleme yalnız Windows'ta, klasörde küçük resim Windows ve Linux'ta vardır. Sorun görürseniz [bildirin](https://github.com/bytek3d/karva-studio/issues).

Arayüz **Tauri 2 + React + Three.js** ile yazıldı. Geometri çekirdeği ve dosya yöneticisi eklentisi **saf Rust**'tır, C++ kodu yoktur.

## Özellikler

### Keşfet
Bilgisayardaki 3B modelleri tek yerde görün.

![Keşfet: bilgisayardaki modeller resimleriyle](docs/images/tr-explore.png)

- Açtığınızda bütün sürücüler taranır, modeller küçük resmi, adı ve klasörüyle listelenir. Windows, program ve gizli klasörler atlanır.
- Ada ya da klasöre göre arama; tür, boyut, değiştirme, oluşturma ve son erişim süzgeçleri; altı ayrı sıralama; resimli ya da satır görünümü.
- Aynı dosyanın kopyaları tek görünür: ada değil içeriğe bakılır. Seçince bulunduğu bütün yerler listelenir; her yerden ayrı ayrı açılır, klasöründe gösterilir ya da silinir. En yeni kopya üsttedir, en eskisi işaretlidir.
- "Slicer'da aç" dosyayı programda açmadan doğrudan slicer'a gönderir. Sağ tık menüsünde açma, slicer, bilgi, silme ve ötekiler vardır.
- Modeli listede ve sağdaki önizlemede fareyle döndürün; önizlemede tekerlek yakınlaştırır, sağ tuş kaydırır.
- Dosya silme: onay ister, dosya çöp kutusuna gider.
- Canlı izleme (Windows): eklenen, taşınan ve silinen dosyalar birkaç saniyede listeye yansır. USB ve ağ sürücüleri taramayla güncellenir; tarama aralığı ayarlanır.
- Klasör ağacı, favoriler ve son açtıklarınız. Seçilen modelin ölçüsü, üçgen sayısı ve tarihleri sağda görünür.
- İstemediğiniz klasörü hariç tutun, tek dosyayı gizleyin, ağ sürücüsü gibi ek klasör ekleyin. Hepsi Keşfet ayarlarındadır; önbellek oradan temizlenip yeniden taranır.
- Keşfet siz açana kadar kapalıdır. Liste ve resimler yalnız bilgisayarınızda durur, kapatınca silinir.

### Önizleme
- Hazır görünümler (3D, üst, ön, sağ, sol, arka, alt), yön küpü (yüze, kenara ya da köşeye tıklayın, sürükleyin, oklarla çevirin, ev düğmesiyle dönün), üçgen ağ görünümü, yumuşak/düz gölgeleme, tabla ve eksenler, ekran görüntüsü.
- Fare: sol tuş döndürür, orta ve sağ tuş kaydırır, tekerlek yakınlaştırır. Düzenlemede model sürüklenince tablada taşınır.
- Güncelleme: açılışta GitHub'daki son yayına bakar (Ayarlar'dan kapatılabilir). Kurulu uygulama, onaylarsanız yeni sürümü indirir, doğrular ve kurar; taşınabilir exe ve .deb paketi yayın sayfasını açar.
- Bilgisayar puanı: Ayarlar'da işlemci, bellek ve ekran kartını 10 üzerinden ölçer, hangi büyüklükte ne beklemeniz gerektiğini ve gerekli yazılımları gösterir.
- Yazıcı tablası: seçtiğiniz yazıcının baskı alanını çizer, sığmayan model kızarır.
- Katman kaydırıcısı: slicer'daki gibi modeli katman katman gösterir.
- Açık kenarlar model rengine zıt renkte gösterilebilir.
- Model bilgisi: boyut, üçgen ve köşe sayısı, alan, hacim, parça sayısı, renk.
- Baskı kontrolü: su geçirmezlik, açık kenar, manifold olmayan kenar, ters yüz ve bozuk üçgen.
- Koyu/açık tema.
- Türkçe ve İngilizce arayüz: ilk açılışta sistem dilini kullanır, değiştirirseniz seçiminizi hatırlar.

### Dosya yöneticisi önizlemesi
Hiçbir program açmadan 3B dosyanın içinde ne olduğunu görün.

![Windows Gezgini'nde fareyle önizleme](docs/images/tr-explorer.png)

1. Gezgin'de ya da masaüstünde fareyi bir 3B dosyanın üzerinde bekletin. Yaklaşık yarım saniye sonra imlecin yanında panel açılır.
2. Panelde model, dosya türü ve boyutu, üçgen sayısı, mm cinsinden ölçü ve değiştirme tarihi görünür.
3. Fareyi panelin üstüne getirip modeli inceleyin: sürükleyince döner, sağ tuşla kayar, tekerlekle yakınlaşır.
4. Dosyayı Karva Studio'da ya da doğrudan slicer'da açın; ok düğmesi bilgisayardaki öteki slicer'ları listeler.
5. Fareyi çekince panel kapanır. Bu işi sistem tepsisindeki küçük yardımcı yapar, oradan duraklatılabilir.

Büyük simge görünümlerinde dosyalar modelin resmiyle, rengi varsa renkli görünür:

![Karva Studio'nun çizdiği küçük resimler](docs/images/thumbnails.png)

Çift tıklayınca tam ekran açılır; sağda modelin ayrıntıları ve baskı kontrolü vardır:

![Ayrıntı ekranı: model bilgisi ve baskı kontrolü](docs/images/tr-preview.png)

- **Windows:** hem fareyle önizleme paneli hem küçük resimler.
- **Linux:** freedesktop küçük resim sağlayıcısı (`karva-studio --thumbnail giriş çıkış boyut`).
- **macOS:** Quick Look eklentisi henüz planlama aşamasında.
- Hepsi Ayarlar penceresinden açılıp kapatılır, dosya türleri de buradan seçilir.

### Düzenleme araçları
Araçlar üstteki şerit menüde Giriş, Modelle, Ağ ve onarım, Boya sekmelerine ayrılmıştır. Ayarı olan araç seçilince görüntünün üstünde kendi paneli açılır. Tıklanan model kalın dış hatla gösterilir.

- **Model üzerinde:** taşı, döndür ve ölçekle tutamaçları; sürüklenip eğilebilen kesme düzlemi; oturabileceği yüzeylerin gösterilmesi. Shift adımlı ilerletir.
- **Sağ tık menüsü:** bu yüzeyi yatır, buradan kes, bu parçayı boya / sil / yalnız bunu tut.
- **Kısayollar:** V taşı, R döndür, S ölçekle, M aynala, L yatır, C kes, P it/çek, D delik, K şekillendir, T ölç, H içini boşalt, U yumuşat, A alanı boya, B fırça, G parçayı boya, J hazır şekil, I yüzey deseni, Y yazı, Z hamur, X renk değiştir, [ ] fırça boyu, Esc aracı bırak, Ctrl+D çoğalt, Ctrl+A hepsini seç, Delete modeli sil.
- **Merkeze otur:** delik, parça, yazı, çizim ve ölçüm araçları deliğin, dikdörtgen cebin ya da düz yüzün ortasını kendisi bulur; panelden kapatılabilir.
- **Silmeden önce sorar:** model, katman ve önbellek silinirken onay ister.

Aracın üzerinde bekleyince ne işe yaradığını çizimle anlatan ipucu açılır. Bütün işlemler geri alınabilir: 40 adıma kadar, Ctrl+Z / Ctrl+Y.

![Baskıya hazır mı? Altı denetim, her birinde Göster ya da Düzelt](docs/images/tr-check.png)

![Fırçayla yalnız boyanan yeri sadeleştirme](docs/images/tr-brush.png)

![Yazıcı tablasına bölme: turuncu düzlemler kesim yerleri](docs/images/tr-split.png)

![Yüzey deseni](docs/images/tr-pattern.png)

| Grup | Araçlar |
|---|---|
| Bozuk alan | Bozuk yere tıklayın: çevresinin eğimine göre yeniden örülür. Bozukları bulup tek tek ya da topluca onarma, tek deliği tıklayarak kapatma |
| Kırığı tamamla | Kırılan yüzeyi boyayın: eksik parça simetrik sağlam taraftan, çevredeki düz yüzlerden ya da sizin çiziminizden tamamlanır |
| Tablaya böl | Büyük modeli seçilen yazıcının tablasına sığan, istenirse birbirine geçen parçalara ayırır; hazır yazıcı listesi ve özel ölçü. Kesim yerleri sürüklenebilir, yazıcı tablası ekranda gösterilebilir |
| Seçim | Fırça, kenarlarla sınırlı alan ya da parça seçimi; seçileni onar, yumuşat, düzleştir, kaldır/göm, yeniden ör, sadeleştir, boya, sil, ayrı model yap |
| Ağ | Eşit üçgenlerle yeniden örme, tek kapalı gövde olarak baştan katılama ve kalınlaştırma |
| Taramadan katı | Üçgeni olmayan nokta bulutunu kapalı gövdeye çevirir: her yanı taranmış, altı açık ya da tek yüzlü. Başıboş noktalar atılır, eksikler kapanır, renkler korunur |
| Hazır şekil | Kutu, silindir, küre, koni, halka, rampa; tablaya ya da tıklanan yere |
| Onarım | Otomatik onar (kaynak, bozuk yüz, yön, delik, manifold olmayan kenar), delikleri kapat, yüzleri düzelt, küçük parçaları sil, içini dışına çevir |
| Yüzey | Yumuşat (Taubin), keskinleştir, sadeleştir (QEM), üçgenleri incelt. Bütün modele ya da yalnız fırçayla gezdiğiniz yere uygulanır |
| Tablaya yerleştir | Yüzeyden yatır (modelin oturabileceği yüzeyler saydam gösterilir, tıklanan tablaya gelir), amaca göre otomatik yönlendir (en az destek, en sağlam, en düzgün yüzey, en geniş taban, en alçak ya da dengeli), tablaya oturt, tablada ortala |
| Destek ekle | Ağaç, direk ya da duvar biçiminde baskı desteği, canlı görünür. Yerler otomatik, fırçayla ya da tıklayarak seçilir; aralık, modelle boşluk, uç ve gövde çapı, eşik açısı, ayrı ayrı üst ve alt arayüz katmanları ayarlanır, istenmeyen yerler engellenir. Destek modele bağlı ya da ayrı model olur. Modelle birlikte kaydedilir ve slicer'a gider |
| Dönüştür | Taşı, döndür (hızlı ±90°), ölçekle (mm/% ve birim dönüştürme: inç, cm, m), aynala |
| Kes | Eksene dik ya da eğik düzlemle kes. Kesit kapatılır, delikli kesitler de desteklenir. Alt, üst ya da iki parça yan yana tutulabilir. |
| Bağlantı | Kesilen parçalara pin, ayrı pin, tırnaklı geçme ya da M2–M8 vida yuvası (plastiğe diş, ısıl insert, somun). Yerler otomatik ya da kesite tıklayarak seçilir. |
| Çoklu model | Aynı tablaya model ekle (+ ya da sürükle-bırak), tıklayarak seç, göz düğmesiyle ekranda gizle ya da göster, çoğalt, tablaya diz, parçalara ayır, birleştir. 3MF'de ayrı nesne olarak kaydedilir. |
| Malzeme tahmini | %20 dolulukta yaklaşık gram (PLA), bilgi kartında. |
| Ölçüm | İki nokta arası mesafe, X/Y/Z farkı ve açı; köşe ve kenarlara yapışır. Tek tıkla et kalınlığı, delik ya da milde çap. Gerçek uzunluğu yazınca model ona göre ölçeklenir. |
| İçini boşalt | Seçilen duvar kalınlığını bırakıp içini boşaltır; boşaltma deliği yalnız ilk duvardan açılabilir. |
| Önizleme | Modeli değiştiren araçlar önce sonucu gösterir; Uygula deyince modele işlenir, Vazgeç deyince model olduğu gibi kalır |
| Katmanlar | Her işlem listede bir katmandır: kapatılır, silinir ya da çift tıklanıp ayarları değiştirilir |
| Proje dosyası | `.3bc`: model, katmanlar ve ayarları tek dosyada; sonra kaldığınız yerden devam edersiniz |
| Yüzey deseni | 65 hazır desen ve 30 hazır çizim (çiçek, böcek, hayvan…; sepet örgü, halat, zincir, iç içe halkalar; karbon fiber; 12 araç içi deri/trim dokusu; 10 ahşap: damar, lambri, parke, kütük, kabuk, bambu…; geometrik; taş, deri, dövme metal gibi doğal) ya da kendi SVG'niz; bütün modele, seçilen tarafa (ön, arka, yan, üst…), alana ya da fırçayla seçilen yere kabartma/oyma. Yön (otomatik, yatay, dikey), boyut, derinlik, aralık, açı, doluluk ayarlı, canlı önizlemeli; köşelerde bölünmeden tek parça sarılabilir, desenler adıyla aranır |
| Bük / Bur | Modeli X, Y ya da Z boyunca burma, bükme, daraltma; canlı önizlemeli |
| Hamur | Modeli oyun hamuru gibi tutup çekme, uzatıp bükme, şişirme, burma; canlı önizlemeli |
| Yazı ve parça ekle | Kabartma/oyma yazı ve hazır şekiller; istenirse yüzeyin biçimini alır. Parçanın kendi okları ve halkaları vardır, sonradan çift tıklayıp ya da katmanındaki kalemle yeniden düzenlenir |
| İnceleme | Baskıya hazır mı? (kapalı gövde, duvar kalınlığı, çıkıntı, tablaya sığma, tablaya oturma, kopuk parça), kesit görünümü, destek isteyen çıkıntılar, ince duvarlar |
| İnce duvar | Seçtiğiniz kalınlıktan ince yerleri bulur ve yalnız onları kalınlaştırır; istenirse yalnız fırçayla boyanan yerlerde |
| SVG / çizim | Hazır çizimi ya da kendi SVG'nizi tek parça olarak istediğiniz yere kabartır, oyar ya da ayrı model yapar |
| Yüzeyden birleştir | İki parçayı tıkladığınız yüzeylerden yanaştırıp tek gövde yapar ya da aralarını doldurur |
| Gövdeler | Üst üste binen gövdeleri kaynaştır, bir modeli diğerinden çıkar, iki modelin kesişimini al |
| Mesh | Tek bir yerin ölçüsünü değiştir (delik ya da mil çapı, duvar kalınlığı, yuva genişliği, yükseklik, deliğin yeri; geri kalan aynı kalır), delik del (birden çoğunu birlikte; yuvarlak, kare, altıgen; istenirse M2–M30 ya da özel çapta vida dişiyle; var olan deliğe merkezinden, istenirse önce doldurarak), düz yüzeyi it/çek, şekillendirme fırçası (kabart, oy, düzle, yumuşat, tut-çek) |
| Renk | Kenarlarla sınırlı alanı seçip boya (kenar açısı ayarlanır), fırça ile boya (istenirse yalnız tıklanan alanda), parçayı boya, tümünü boya, rengi kaldır (renkler 3MF, PLY, OBJ ve OFF'a yazılır) |

### Asistan (yapay zekâ)
- Üst çubuktaki yıldız düğmesi sohbet panelini açar: "yüksekliğini 100 mm yap", "ön yüzüne ALİ yaz", "dış yüzüne petek deseni ver", "8 mm'lik deliği 10 yap", "baskıya hazır mı?" gibi istekleri programın araçlarıyla yapar.
- Bilgisayarda kurulu ajanı kullanır: Claude (masaüstü uygulamasının içindeki de olur), Gemini CLI, Antigravity ya da Codex. İlk kullanımda gerekirse "Giriş yap" düğmesi çıkar. Anahtar istemez; ajan kendi hesabınızla çalışır, kullanım oradan düşer.
- Her değişiklik önce önizlenir, siz onaylarsınız (isterseniz kapatılır). İşlemler katman olarak eklenir, geri alınabilir.
- Yazdıklarınız ile modelin adı, ölçüleri (gerekince delikleri ve denetim sonucu) ve katmanları ajanın hizmetine gider; model dosyası gitmez. Keşfet'te arama isterseniz bulunan dosyaların adı ve bulunduğu klasörün adı gider, tam yolu gitmez.

### Slicer'a gönderme
- Kurulu slicer'lar otomatik bulunur (Bambu Studio, OrcaSlicer, PrusaSlicer, Cura, Creality Print vb.). Sistemin varsayılanı listenin başında gelir.
- Model değişmediyse özgün dosya gönderilir. Düzenlendiyse geçici bir dosyaya yazılıp o gönderilir: renksiz tek model STL, renkli ya da birden çok model 3MF.

## Desteklenen biçimler

| Biçim | Okuma | Yazma | Renk |
|---|---|---|---|
| STL (ikili/ASCII) | ✔ | ✔ | — |
| OBJ | ✔ | ✔ | ✔ |
| PLY (ikili/ASCII) | ✔ | ✔ | ✔ |
| OFF | ✔ | ✔ | ✔ |
| 3MF (Bambu Studio / OrcaSlicer filament ve boya renkleri dahil) | ✔ | ✔ | ✔ |
| STEP / STP | ✔ (her gövde ayrı model olur) | — | — |
| Nokta bulutu: PLY, OBJ, XYZ, PTS, ASC, PCD | ✔ | — | ✔ |

## Derleme ve çalıştırma

### Gereksinimler
- [Rust](https://rustup.rs) (stable) ve [Node.js](https://nodejs.org) 20+
- Tauri 2 sistem bağımlılıkları: <https://v2.tauri.app/start/prerequisites/>
  - **Windows:** Visual Studio Build Tools (C++ masaüstü iş yükü) ve WebView2 (Windows 11'de hazır gelir)
  - **macOS:** Xcode Command Line Tools (`xcode-select --install`)
  - **Linux (Debian/Ubuntu):**
    ```bash
    sudo apt install libwebkit2gtk-4.1-dev build-essential curl wget file libxdo-dev libssl-dev libayatana-appindicator3-dev librsvg2-dev
    ```

### Komutlar (üç platformda aynı)
```bash
npm install                 # arayüz bağımlılıkları
npm run tauri dev           # geliştirme modunda aç
npm run tauri build         # paketli sürüm (nsis, dmg/app, deb/AppImage)
npm run tauri build -- --no-bundle   # yalnız çalıştırılabilir dosya
```

### Testler
```bash
cargo test -p mesh-core     # geometri çekirdeği
cargo test -p karva-studio       # uygulama arka ucu
npm run build               # TypeScript denetimi + arayüz derlemesi
```

## Proje yapısı

```
karva-studio/
├─ crates/
│  ├─ mesh-core/        Saf Rust geometri çekirdeği
│  │  ├─ io/            STL, OBJ, PLY, OFF, 3MF okuma/yazma
│  │  ├─ step/          STEP → üçgen ağ (truck)
│  │  ├─ ops/           Düzenleme: repair, heal, remesh, shapes, smooth, decimate, cut, boolean, connect, imprint, sculpt, transform, color, triangulate
│  │  ├─ stats.rs       Baskı kontrolü ve ölçüler
│  │  └─ render.rs      Yazılım çizici (küçük resim ve önizleme paneli)
│  └─ shell-ext/        Windows Gezgin küçük resim eklentisi (COM DLL, Rust)
├─ src-tauri/           Tauri uygulaması
│  └─ src/
│     ├─ document.rs    Açık belge, kaydetme, geri al/yinele
│     ├─ edit.rs        Düzenleme komutları
│     ├─ slicers.rs     Kurulu slicer'ları bulma ve açma
│     └─ integration/   Gezgin/Linux entegrasyonu, fareyle önizleme ajanı
├─ src/                 React arayüzü
│  ├─ components/       Paneller ve pencereler
│  └─ lib/              Three.js sahnesi, komut köprüsü, TR/EN metinler
├─ assets/icon.svg      Uygulama simgesi (kaynak; 64 px ve altı icon-small.svg)
└─ samples/             Sentetik deneme modelleri
```

## Yapımcı

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/bytek-dark.png">
  <img src="assets/bytek-light.png" height="48" alt="ByTEK 3D">
</picture>

Karva Studio'nun yapımcısı ve sahibi **ByTEK**'tir ([github.com/bytek3d](https://github.com/bytek3d)). © 2026 ByTEK

## Lisans

[PolyForm Noncommercial 1.0.0](LICENSE). Kaynak kodu açıktır, **ticari olmayan** kullanım ücretsizdir.

- **Serbest:** kişisel kullanım, hobi, eğitim ve araştırma; kodu değiştirmek ve aynı şartlarla paylaşmak.
- **İzin gerekir:** programı ya da kodunu satmak, işletmede ya da para kazandıran bir işte kullanmak. Ticari izin için [ByTEK](https://github.com/bytek3d) ile iletişime geçin.

Bu özet bilgi içindir, geçerli olan [LICENSE](LICENSE) metnidir. Kullanılan üçüncü taraf paketler kendi lisanslarıyla dağıtılır.
