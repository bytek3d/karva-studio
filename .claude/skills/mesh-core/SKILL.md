---
name: mesh-core
description: Karva Studio geometri çekirdeği (crates/mesh-core) yapısı ve yeni dosya biçimi ya da ağ işlemi ekleme kuralları. Okuma/yazma, onarım, yumuşatma, sadeleştirme, yönlendirme gibi Rust geometri işi yaparken kullan.
---

# mesh-core

Saf Rust, C++ yok. Uygulama ve Gezgin önizleme eklentisi ortak kullanır.

## Yapı
- `mesh.rs`: `Mesh { vertices: Vec<[f32;3]>, faces: Vec<[u32;3]>, colors: Option<Vec<[u8;4]>> }` (köşe başı RGBA, mm).
  Yardımcılar: `Welder` (1 µm kaynak, renkli), `from_triangle_soup`, `aabb`, `vertex_normals`, `face_normal`, `transform(R,t)` (det<0 ise yüzleri çevirir), `translate`, `compact`; vektör fn'leri `sub/cross/dot/len/normalize`.
- `stats.rs`: `compute(&Mesh) -> MeshStats` (alan, hacim, açık/manifold dışı/ters kenar, bozuk yüz, parça), `edge_key`, `shell_labels`.
- `io/`: `Format` enum (stl obj ply off 3mf step), `load(path)`, `load_bytes(data, Option<Format>)` (içerikten tahmin), `to_bytes`, `save` (geçici dosya + rename), `SaveOptions { ascii, no_colors }`.
  - `raw.rs` `RawMesh`: dosya birimi → mm (bildirilmemişse <0.5 ise metre), çokgen yelpaze, renk.
  - `zip.rs`: kendi zip okuyucu/yazıcı (miniz_oxide deflate, crc32). 3MF renk: colorgroup/basematerials ↔ köşe rengi.
- `step/` (feature `step`, truck): `parse_step`, `step_to_mesh`, `run_convert` (alt işlem; app `--step-convert in out` ile çağırır, panik izolasyonu).

## Kurallar
- Yeni biçim: `io/<ad>.rs` içinde `read(&[u8]) -> Result<Mesh,String>` ve `write(...) -> Vec<u8>`; `Format`'a, `from_ext`, `ext`, `supports_color`, `load_bytes`, `to_bytes`, `READ_EXTENSIONS`'a ekle; `io::tests::roundtrip_all_formats` listesine ekle.
- Yeni işlem: `ops/<ad>.rs` (yoksa oluştur, `lib.rs`'e `pub mod ops`), girdi `&mut Mesh`, renkleri koru (köşe silinirse `compact`). Her işleme küp (`io::tests::cube()`) üzerinde test yaz.
- Hata metinleri şimdilik Türkçe `String`.
- Dış crate eklemeden önce kullanıcıya sor.

- `render.rs`: yazılım çizici (küçük resim + fareyle önizleme), `View{yaw,pitch,zoom,pan}`, `encode_png`. `io::crc32` dışa açık.

## ops/ (düzenleme, 3. aşama)
- `mod.rs`: `vertex_neighbors`, `boundary_vertices`, `append`, `boundary_loops` (yüz yönünde; kapak ters dizilir).
- `transform` (taşı/döndür/ölçek/aynala/tabla: z=0, merkez 0,0; `lay_flat_face`, `auto_orient`), `repair` (`auto_repair`, seçenekli `repair_with(RepairOptions)`, `fill_holes`, `fix_orientation`, `remove_small_shells`), `smooth` (Taubin, `sharpen`, `subdivide`), `decimate` (QEM), `cut` (kapaklı kesit; düzlem köşeye denk gelirse eps kadar kaydırılır), `color` (`fill/clear/paint/fill_shell`), `triangulate` (delikli kulak kesme).
- Uygulama tarafı: `src-tauri/src/edit.rs` `EditOp` (serde tag "op", camelCase) → ops; `document.rs` geri al/yinele (40 adım, ~1.5 GB).

## Renk (2026-12-21)
- `Mesh.colors` köşe başına, `Mesh.face_colors` yüz başına; ikisi birden dolu olmaz. Yüz ekleyen/silen her işlem `face_colors`'ı da güncellemeli: silmede `retain_faces`, birleştirmede `append`, çevirmede `to_face_colors`. Sınama: `ops::color::tests::face_colors_survive_edits`.
- `RawMesh::finish` karar verir: kaynaklanan köşeye farklı renk geliyorsa ve üçgenler düz renkliyse yüz rengi. OBJ/PLY/OFF yazarken `split_by_color` sınırdaki köşeyi çoğaltır, 3MF doğrudan yazar.
- 3MF: colorgroup/basematerials + Bambu/Orca/Prusa (`filament_colour`, parça `extruder`, `paint_color` / `mmu_segmentation` ağacı). Kısmen boyalı üçgen bölünür, komşusu da aynı noktadan bölünür (ağ kapalı kalır). Nesne kimliği dosya başınadır (`p:path`). Prusa'nın üçgen aralıklı parça (volume) filamentleri okunmaz.
- Kesme: `cut` eksene dik, `cut_plane` eğik. Kapak `delaunay` ile düzeltilir; köşe renkli modelde `add_interior_points` rengi yayar.
- `ops/color.rs` `paint`: önce `refine` darbenin değdiği büyük üçgenleri (kenar > 0.3 × yarıçap) en uzun kenardan böler; ağ kapalı kalır, üçgen sayısı artar.
- `ops/refine.rs`: `split_edges` (seçilen kenarları komşularıyla böler), `refine` (fırça altını küçültür).
- `ops/imprint.rs`: dışbükey izi +Z boyunca yüzeye işler (`imprint` → `patches` → `Weave::wall/ring/cap`); `drill` bununla deler. Basit cep/çıkıntıda hızlıdır; genel şekiller için `boolean.rs`. Sınır: iz tek diskten oluşmalı (kenara ya da başka deliğe denk gelirse hata).
- `ops/connect.rs`: kesme bağlantıları (pin, ayrı pin, tırnaklı, vida M2–M8). `plan` yerleri denetler/seçer, `cut_with` uygular. `Fit` duvar kalınlığını (0.4 mm) ve vida başı yerini denetler. Vida ölçüleri `SCREWS` tablosunda.
- `ops/sculpt.rs`: `sculpt` (kabart, oy, düzle, yumuşat, tut-çek) ve `push_pull` (düz yüzeyi it/çek; yan yüz dikse uzar, değilse duvar örülür).
- `ops/hollow.rs`: içini boşaltma. Uzaklık ızgarası (en çok 4M nokta) → yürüyen dörtyüzlüler → sadeleştirme → ters yönlü iç kabuk. İnce yerler dolu kalır.
- İç boşluk = başka kabuğun içinde, ona göre ters yönlü kabuk. `stats::shell_parents` bulur; `fix_orientation`, `remove_small_shells`, `split_shell` ve parça sayısı bunu korur. Kabuk bazlı yeni işlemde aynı ayrımı yap.
- `drill` derinliği: 0 boydan boya, > 0 kör, < 0 yalnız ilk duvar (boşaltma deliği).
- `ops/boolean.rs`: `boolean(a, b, Union|Subtract|Intersect)` ve `fuse` (tek ağdaki iç içe gövdeler). Tam sayı ızgarada i128 yön sınaması → kesişen yüzler kısıtlı üçgenleme (`Cdt`) ile bölünür → parçalar sarım sayısıyla ayrılır. İkinci katı hesapta 2 µm şişer (üst üste binen yüzeyler belirsiz kalmasın), çıktı köşeleri özgün ölçüdendir. Girdi kapalı olmalı; yozlaşmada farklı kaydırmayla 6 deneme. 786k + 786k üçgen ~1 sn. Süre: `cargo test --release -p mesh-core big_boolean -- --ignored --nocapture`.
- `color::region/fill_region`: kenar açısıyla sınırlı alan boyama (yüz rengi); `paint_within`: fırça yalnız ilk noktanın alanında.
- `ops/arrange.rs`: tablaya dizme (raf yerleşimi). `repair::split_solids`: parçalara ayırma. `stats::combine`: çok modelin toplamı.
- 3MF: `io::load_parts` tabladaki nesneleri ayrı okur, `io::save_parts` ayrı nesne yazar (ad ve renkle).
- Çoklu model çekirdekte değil `src-tauri/src/objects.rs` içindedir: `Object{name, mesh: Arc, stats: Arc}`. `apply(objs, op, target)`: seçili modele, seçim yoksa hepsine; yüz alan işlem yüzün, nokta alan işlem en yakın modele. Yeni `EditOp` eklerken oradaki dağıtıma da bak.
- `topo.rs`: hızlı komşuluk (`neighbors` yüz başına 3 komşu, `VertFaces` köşe→yüz) ve en yakın yüzey noktası (`Surface::closest`, kutu ağacı). Büyük ağda `HashMap`'li `face_adjacency` yerine bunları kullan.
- `ops/heal.rs`: `heal(m, yüzler)` alanı siler, çevre düzleminde üçgenler, yüksekliği ince plaka denklemiyle çözer (eğim sürer); düzleme açılamazsa `relax`. `find_defects` düz halkayla çevrili küçük kırışık öbekler, `heal_all`, `close_hole` (en yakın delik), seçim işlemleri `delete/separate/extrude/flatten/paint/relax`. `add_patches` yama köşegeni ağda var olan kenarla çakışırsa böler (yoksa kenarı 4 yüz paylaşır).
- Katmanlar `src-tauri/src/layers.rs`: her `edit`/`add` bir `Step`; `rebuild` değişen katmandan sonrasını, öncekinin saklanan sonucundan (`Layer.cache`, geri al ile ortak 1,5 GB sınır, `Arc` paylaşımlı) hesaplar. Yeni `EditOp` yüz numarası ya da model sırası taşıyorsa `faces_of`/`Anchor::adapt`/`bodies`e de ekle, yoksa katman yanlış yere uygulanır. Fırça gibi ardışık işlemler `GROUPED`.
- `cancel.rs`: durdurma. Uzun işlemde rayon dışındaki döngüye ve aşama aralarına `crate::cancel::check()` koy (yığını geri sarar, `run` `None` döner); belgeye yazmadan önce `cancel::commit()`.
- `ops/remesh.rs`: eş kenarlı yeniden örme (böl, birleştir, çevir, gevşet + özgün yüzeye izdüşür); ~41° üstü kenarlar, renk sınırları ve seçim sınırı korunur. `ops/shapes.rs`: hazır şekiller. `hollow::solidify`: ızgaradan tek kapalı gövde + kalınlaştırma.
- Süre: `cargo test --release -p mesh-core big_ -- --ignored --nocapture` (3,1M üçgende onarım 0,3 sn, 1M yeniden örme 3,5 sn).
- `topo::edge_groups/opposites`: aynı kenarı paylaşan yarım kenarlar (sıralama ile). Yeni kodda kenar `HashMap`'i kurma. `stats::compute`, `boundary_vertices`, `fix_orientation`, `color::region` bunu kullanır.
- `smooth_keep(.., keep)`: verilen açıdan keskin kenarlar yerinde kalır; güç en çok 0,7 (üstü kararsız). `decimate` ve `auto_orient` eşitlikte sıraya göre seçer: sonuç her koşuda aynı.
- `ops/text.rs` `extrude(harfler, yükseklik)`: harf çizgilerinden kapalı gövde; en büyük çizgi dış sınır, ters yönlüler delik. Yazı tipini çekirdek okumaz.
- Parça ekleme: `EditOp::AddShape(Part)` (`edit.rs`): `shape` ya da `glyphs`, `mode` new/add/cut, `place` (tıklanan nokta + dönme + kaydırma). add/cut noktaya en yakın modele `boolean` uygular. `Object::update`: yalnız renk ya da duruş değişince ölçüler baştan hesaplanmaz.
- `ops/pattern.rs`: gri tonlu karoyu (255 yüksek) yüzeye döşer; `Mapping` box/cylinder/flat, `detail` mm'ye kadar uyarlamalı böler, normal yönünde kaydırır, sabit kenarlara doğru söner. Döşeme kuralı `src/lib/scene.ts` `PATTERN_GLSL` ile **aynı olmalı**. En çok 5M üçgen.
- `ops/wrap.rs`: `wrap(parça, taban, nokta, dönüş)` parçayı yüzeye sarar (yüzeyde düz yollar izlenir, ızgara `Sheet`, katlanma kalmayana dek yumuşatma, uzun kenar bölme). `lib.rs` `init_threads(n, start)`: uygulama bir iki çekirdeği boş bırakır ve düşük öncelik kullanır, fare takılmasın.
- `ops/sides.rs`: `sides(m, yönler, açı, görünen)` öne/arkaya/yana bakan yüzler (`side_faces` komutu, desende "Taraf"). `border_distance` + `Pattern.soften`: yuvarlak yüzeyden geçen sınırda desen erir (önizlemede `aFar`). `pattern::apply` `clean` açıkken iğne üçgenli alanı önce `remesh_tracked` ile düzgün örer, sonra `decimate::tidy` hata payıyla sadeleştirir; sonuç sınırı aşarsa ayrıntıyı kendisi kabalaştırır. `Pattern.turn`: X/Y/Z yüzlerinde çeyrek tur.
- `ops/clay.rs`: hamur (`Grip`: pull/bend/twist/inflate). Bölge tutulan yüzden komşuluklarla bulunur (`linked`), büyük üçgenler bölünür, `warp` uygulanır. Arayüzdeki `lib/clay.ts` `CLAY_GLSL` aynı hesaptır, ikisi birlikte değişir.
- `ops/deform.rs`: seçilen eksen boyunca bur/bük/daralt (önce yan yüzleri böler). `refine::split_where` koşullu bölme, `decimate_region` seçimi sadeleştirir, `topo::thickness` yüz başına duvar kalınlığı.
- Sınamada `assert_eq!((st.lock().., st.lock()..))` yazma: aynı ifadede iki kilit kendini kilitler.
- Nokta bulutu: yüzü olmayan `Mesh` (`is_cloud()`), isteğe bağlı `normals`. Okuma: PLY/OBJ yüzsüzse `RawMesh::cloud`, ayrıca `io/points.rs` (XYZ/PTS/ASC sütun tahmini, PCD üç türü). En çok 12M nokta, yazılmaz. `objects::apply` bulutta yalnız duruş işlemlerine ve `Reconstruct`'a izin verir; `compact` noktaları siler, bulutta çağırma.
- `ops/scan.rs` `reconstruct`: seyreltme → başıboş nokta temizliği → komşu düzleminden yön → en az dönen yolla tutarlılık + ışınla dış yan → kabadan inceye perdelenmiş Poisson (en çok 16M düğüm) → `hollow::isosurface` → yumuşatma, sadeleştirme, renk. `Kind` closed/flat/relief. 3M nokta ~7–13 sn (çoğu sadeleştirme).
- `decimate` maliyetine kısa kenar payı eklenir: düz geniş yüzeyde tek köşeye binlerce yüz bağlanıp süre patlamasın (`flat_grid_stays_even`).
- `ops/pattern.rs` `clean`: iğne üçgenli alan önce `remesh_tracked` ile örülür, karo `smoothed()` ile üçgen boyuna göre yumuşar, sonra `decimate::tidy`. `creases`: yalnız uzun, kesintisiz keskin kenarlar sabit sayılır; tek tük bozuk kenar desende oyuk açmasın.
- `remesh` bölme adımı komşuluğu yerinde günceller (43k → 140k yüz 2,2 sn; bütün ağı yeniden taramak iki kat sürüyordu).
- `.3bc` projesi `src-tauri/src/project.rs` (zip: `project.json` + `mesh/N.bin`, kayıpsız). `EditOp` ve içindeki türler `Serialize` + `Deserialize` olmalı; var olan alanı yeniden adlandırma, yeni alana `#[serde(default)]` ver, yoksa eski projeler açılmaz. Düzen değişirse `VERSION` artar. Yüz özeti `layers.rs` `Fnv` dosyada saklanır, değiştirme.
- `ops/remesh.rs` `dir`: köşede özgün yüzeyin yönü (özgün keskin kenarda sıfır). Birleştirme, çevirme ve gevşetme `SMOOTH`tan (~32°) çok ayrılan yüz üretmez; keskinlik yalnız özgün modelden gelir. Bozulursa desende yarık çıkar; ölçüm: `PATTERN_FILE=… cargo test --release -p mesh-core pattern_defects -- --ignored --nocapture` (0,22 mm'de katlanan kenar 0 olmalı). Tur sayısını 6'nın altına indirme: denendi, kırışık geri geliyor.
- `Mapping::Wrap`: desen dik eksen çevresine yol çizelgeleriyle tek parça sarılır; çizelgeyi arayüz üretir (`src/lib/wrap.ts`).
- İmza: her yazıcı `io::SIGN`i ("Karva Studio <sürüm>") biçimin ayırdığı yere koyar (STL başlığı, 3MF `Application`, OBJ/PLY/OFF yorumu). İkili STL başlığı "solid" ile başlamamalı; test `signature_leaves_model_alone`.
- `ops/outline.rs` `union`: 2B çizgi birleşimi (tam sayı ızgara, sarım sayısı). `text::extrude` harfleri önce burada birleştirir.
- Uygulama `boolean::boolean_any` / `fuse_any` / `imprint::drill_any` kullanır: olmazsa onarır, o da yetmezse `solidify` ile baştan örer (`OpReport.rebuilt` = ızgara adımı). Kullanıcıya "önce onarın" diyen yeni hata ekleme; önce kendin onarmayı dene.
- Yazı sınaması (13 yazı tipi × 9 durum): `GLYPHS=… MODEL=… cargo test --profile fast-release -p karva-studio --lib text_fonts -- --ignored --nocapture`.
- `ops/untangle.rs`: ikiden çok yüzün paylaştığı kenarları çözer (`auto_repair` içinden, temizlik ve delik kapama açıkken): gövdeye yapışık sıfır kalınlıktaki kırıntılar silinir (`drop_scraps`), yüzler kenar çevresindeki açısal sırayla eşlenir, ortak köşeler çoğaltılıp kıl payı ayrılır (kaydedip açınca yeniden kaynamasın). Rapor: `RepairReport.untangled`.
- `ops/thicken.rs` `thicken(m, min, soft)`: ince yerlere uzaklık ızgarasından takviye gövdesi örüp kaynatır, kalın yüzeyi değiştirmez; model kendini kesiyorsa (`boolean::crosses_itself`) aynı ızgaradan baştan örer (`rebuilt`). Köşe kaydırma yöntemi denendi, taramada diken yapıyor.
- `topo::thickness` eğik karşı yüzeyi (kama ucu) ince saymaz; arayüz `sound_thickness` kullanır: açık/düğümlü ağda ölçüm onarılmış kopyadadır.
- `ops/join.rs` `join(m, fa, fb, moving, fill, spin)`: iki yüzeyi karşılıklı getirir (`fill`: yerinde bırakıp arasını doldurur). Çevreler uyuşuyorsa dikilir (20 µm pay), uyuşmuyorsa `boolean_any`. Uygulamada `EditOp::JoinFaces`, dağıtımı `objects.rs`; ilk tıklanan yüzün parçası yerinde kalır, tek modeldeki iki ayrı kabukta da çalışır.
  - `join::side`: seçilecek yüzeyi bulur. `color::region` alanı gövdeyi dolanıp yönünü yitirirse (bileşke < 0,5 × alan; ör. yumuşak kenarlı düz taban) yalnız tıklanan düz yüz alınır. Arayüzde `scene.sideOf` **aynı kural**.
  - `join_round`: yüzeyin tamamı yerine `Round{at, dir, radius}` alanlar (`JoinFaces.rounds`, `faces` ile aynı sırada). Temas düzlemi çemberin yüzeye değdiği yüksekliktir (`seat`), kavisli yüzey o kadar gömülür; `fill` iki çember arasına `column` örer, pürüzlü yüzeyde yanaştırmada da araya girer. Ortayı ve yönü yalnız arayüz hesaplar (`scene.roundAt`).
  - Kullanıcı modeliyle sınama: `JOIN_FILE=…/samples/cup.3mf cargo test --release -p mesh-core cup_ball -- --ignored --nocapture`.
- `ops/rests.rs` `rests(m)`: tablaya oturabilecek yüzeyler. Dışbükey kabuk 2^20 tam sayı ızgarada kesin hesaplanır, 1° içindeki komşular birleşir, kavisli yerin yakın şeritleri elenir. Uygulama: `rest_faces` komutu → `EditOp::LayDir{dir, point}`.
- `ops/cap.rs` `cap`: düz olmayan açık kenarı, kenarı izleyen en küçük alanlı yüzeyle kapatır (O(n³) seçim, 2400 köşeye dek tam; sonra `remesh` + `heal::relax`). Var olan yüzeyin üstüne yatan kısa bağlar cezalıdır. Düzlem üçgenlemesi (`triangulate`) yalnız yüksekliği genişliğinin %1'inden az değişen kenarda kullanılır; eğri kenarda uzun üçgenler boşluğu keser. Orta noktadan yelpaze yapma.
- `RepairOptions.close_rim`: genişliği parçasının yarısını geçen açık kenar delik değil, yüzeyin bittiği yerdir (`split_rims`). Arayüz ve asistan varsayılanı kapalı (kullanıcı kuralı: böyle işlemler isteğe bağlı olsun); çekirdek varsayılanı açık (boşaltma gibi iç kullanım ve eski projeler). `keep_surface`: düğüm çözme yüz silmez. `EditOp::FillHoles.rim` aynı.
- Tarama sınaması: `SCAN_FILE=…/samples/1494dis.stl SCAN_OUT=<klasör> cargo test --release -p mesh-core scan_repair -- --ignored --nocapture` (görüntü de yazar).
- Kendine değen kesit: `cut` önce kulak kesmeyi dener, olmazsa `bridge` delikleri tek çizgiye bağlar, `cap::span` kapatır (köşe eklemez). `heal::clear` kapağın yüzeye giren iç köşelerini dışarı iter (`boolean::crossing_list`). Gerçek taramada sınama: `SCAN_FILE=… cargo test --profile fast-release -p mesh-core --lib scan_cuts -- --ignored --nocapture`.
- `ops/ends.rs` `close_ends(m, wall)`: açık taramanın yalnız uçlarını kapatır (içi boş kalır): kapatılmış kopyanın içinden, yüzeyden `wall` uzakta örülen boşluk çıkarılır; `tidy` kopuk kırıntıları siler, kenar şeridini düzler. Özgün köşelere dokunma. Ölçüm: `SCAN_FILE=… SCAN_OUT=… cargo test --profile fast-release -p mesh-core --lib scan_ends -- --ignored --nocapture`.
- `ops/mend.rs` `mend(m, yüzler, Way)`: kırık tamamlama. "Sağlam gövde" (ayna, çevre düzlemleri ya da çizim) ile modelin farkı ızgarada bulunur, yalnız kırığa değen kısmı `boolean` ile kaynatılır. `tidy`/`spread` kaba boyamayı düzeltir; yeni yol eklerken kaba boyamayla da dene (`sloppy_paint_is_enough`). `Way::Around` taşan sonucu reddeder.
- `ops/plate.rs` `layout(m, Plate)` kesim yerlerini seçer ya da elle verileni (`planes`) denetler, `split(m, Plate)` böler: tablaya sığan ızgara bölme; kesit yeri `seam` (en kısa çevre) ile kayar, bağlantı sonraki eksenin kesitine denk getirilmez. Arayüzdeki `PlatePanel.tsx` `grid` aynı sayım. `connect::cut_parts` parçaları yerinde, ayrı döndürür.
- Açılan dosya `objects::seat` ile topluca ortalanır ve z = 0'a oturur (proje dosyası hariç); belge değişmiş sayılmaz.
- Bölgesel işlemler: `smooth::sharpen_region/subdivide_region`, `decimate_region`, `remesh(.., sel)`, `thicken(.., sel)` (duvarın karşı yüzü de alınır). Alanın dışı değişmez, ağ kapalı kalır.
- Gerçek modelle deneme: `PLATE_FILES=…` `plate_files` (bölme: çakışma, sığma), `MEND_FILES=…` `mend_files` (`MEND_CASE`, `MEND_OUT` ile STL döker), `png_dump` `DUMP_VIEW="yaw,pitch,zoom,x,y,boy"`. `mend` `Around`: kırık iki ayrı parçadaysa çizim ister.
- `ops/orient.rs`: amaca göre baskı duruşu (`Goal`, `plan` her amacın ölçüleri, `orient`). `AutoOrient.goal` yoksa eski `transform::auto_orient` (eski projeler).
- `ops/thread.rs` `tap`: ISO metrik dişli delik (`EditOp::Drill.thread`; o zaman `diameter` M ölçüsüdür).
- `ops/support.rs`: baskı desteği. `Prepared::new(m)` ağır hazırlık (uzaklık ızgarası, ~1-4 sn), `build` ucuz (0,02-0,4 sn); `objects::supports` hazırı `READY`de tutar, araç kapanınca `support_done` boşaltır. Ağaç/direk `grow`, duvar `walls`, arayüz `Roof` (üstte sık çizgi, altta taşıyıcı çubuk; bir desteğe bağlı olmayan çizgi atılır). Çizgiler bilerek ayrı kapalı gövdedir: kaynatmak denendi, yavaş ve kırılgan. Gerçek modelde ölçüm: `SUPPORT_FILES=… SUPPORT_SPACING=9 SUPPORT_ROOF=0.8 SUPPORT_OUT=… cargo test --profile fast-release -p mesh-core --lib support_files -- --ignored --nocapture`. `boolean` ile ortak hacim ölçme: çözülemeyince yanıltır, `dig` kullan.
- İlerleme (`cancel.rs`): işlem `Meter::new()` açar, `at(0.4)` / `span(0.4, 0.8, || …)` / `ticks(a, b, n)` (rayon içinde `tick()`) ile bildirir. En dıştaki sayaç geçerlidir, içeride çağrılan işlemin sayacı susar. Uzun yeni işleme ekle; ölçmek için `PACE_FILE=… PACE_OPS=… cargo test … pace -- --ignored --nocapture`. Bilinmiyorsa 0 kalır, uydurma yüzde verme.
- Destek ayarları (`Support`): üst/alt arayüz ayrı (`roof*`, `floor*`), boşluklar ayrı (`gap`, `gap_low`, `roof_dist`, `floor_dist`, `side`; `None` = bağlı olduğu değer), `paint`/`block` fırça küreleri, `separate` = ayrı model ("<model> - Destek"). `EditOp::Support`ta `ranges` yok.
- Duruş hesabı büyük modelde örnekle yapılır (`rests::outer`, `orient::SAMPLE`), sonuç `objects::poses` içinde ağ başına saklanır.
- `io/quick.rs`: 2M üçgenden büyük ikili STL'nin kaba görünümü (yalnız ekranda, ~0,5 sn).
