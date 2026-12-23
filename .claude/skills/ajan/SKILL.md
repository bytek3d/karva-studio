---
name: ajan
description: Karva Studio asistanının (bağlı yapay zekâ ajanı) komutları ve entegrasyon kuralı. Yeni araç, işlem, denetim ya da ayar eklerken, var olanı değiştirirken ve asistan komutlarıyla çalışırken HER ZAMAN kullan.
---

# Ajan entegrasyonu

**Kural (kullanıcı, 2026-12-23): her geliştirme bağlı ajanla da yapılabilmeli.** Ajan komutu ve entegrasyonu olmayan iş bitmiş sayılmaz.

## Yeni geliştirmede sıra
1. **Komut**: `src/lib/assistant.ts`
   - Modeli değiştiren iş → `COMMANDS` (dönen `EditOp`). Önizleme, onay, katman ve geri alma kendiliğinden gelir.
   - Yalnız bilgi veren iş → `QUERIES` (dönen `{note, data}`: `note` kullanıcıya kısa, `data` ajana ayrıntılı).
   - Programı kullanan iş (seçim, görünüm, kaydetme) → `perform` içindeki `switch` ve gerekiyorsa `Host` (`App.tsx`).
2. **Kılavuz**: `src/lib/assistant-guide.md`. `komut` {ayar, ayar?: varsayılan}, birim, ne zaman kullanılacağı ve karışan komuttan farkı. Çok adımlı işse kısa bir örnek. Ajan yalnız bunu görür.
3. **Ad**: komut adı araç kimliğinden farklıysa `ALIAS`a; yalnız fırça ya da elle çizimle yapılabiliyorsa nedeniyle `HAND`e. `HAND` son çaredir: önce taraf (`side,u,v`), nokta ya da liste ile yapılabilir mi bak.
4. **Görünen ad**: `actionName` (TR/EN sözlükten); yeni `EditOp` için katman adı `LayerList.tsx` `TOOL`.
5. **Mantık ortak olsun**: panel ile ajan aynı işlevi çağırır (`checkRows`, `partPlan`, `texturePlan`, `plateOp`). Paneldeki hesabı kopyalama, `src/lib/`e taşı.
6. **Yer bulma**: ajan modeli görmez. Yeni bir yer türü gerekiyorsa onu listeleyen bir soru ekle (`holes` gibi) ve komut listedeki noktayı alsın (merkezler hazır: soru `centres`, ayar `centre`, işlev `centreNear`); numara verme, model değişince kayar.

## Ayarlar ve hatalar
- Her ayar `Args` ile okunur (tür, sınır, varsayılan). Hata metni ajana geri döner: neyin yanlış olduğunu ve ne yapması gerektiğini yaz ("önce holes ile listele").
- Biçim değiştiren adımlar varsayılan kapalı (kullanıcı kuralı).
- Silen komut `host.sure` ile kullanıcıya sorar; önizleme onayı kapalı olsa da.
- Ayar adı yayından sonra değişmez; yenisi isteğe bağlı eklenir.

## Denetim
- `cargo test -p karva-studio tools_have_agent_commands`: şeritteki her aracın kılavuzda ve kodda komutu var mı.
- Gerçek uygulamada kota harcamadan: CDP ile `window.__TAURI_INTERNALS__.invoke` sarılır, `assistant_list` ve `assistant_ask` hazır yanıt döndürür; gerisi gerçektir. En az bir başarılı ve bir hatalı çağrı dene, sonucu `Ölç`/model bilgisiyle doğrula.
- Gerçek ajanla deneme kota harcar: önce kullanıcıya sor.

Ajanların bulunması, çalıştırılması ve giriş: `frontend` skill'i "Asistan" bölümü, `src-tauri/src/assistant.rs`.
