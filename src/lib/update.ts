/**
 * Güncelleme denetimi: GitHub'daki son yayının etiketi uygulama sürümüyle karşılaştırılır.
 * İndirip kurma arka uçtadır (`src-tauri/src/update.rs`, `UpdateDialog`). Depo adresi değişirse `lib.rs` `RELEASES` ve `tauri.conf.json` `endpoints` de değişir.
 * Depo gizliyken ya da yayın yokken adres 404 verir ("none"); depo açılınca başka değişiklik gerekmez.
 */
const LATEST = "https://api.github.com/repos/bytek3d/karva-studio/releases/latest";
const EVERY = 12 * 3600 * 1000;

export type UpdateResult = { kind: "new"; tag: string } | { kind: "current" } | { kind: "none" };

const parse = (v: string) => /^v?(\d+)\.(\d+)\.(\d+)$/.exec(v.trim())?.slice(1).map(Number);

/** `tag` yayını `version` sürümünden yeni mi (biçimi tanınmayan etiket yeni sayılmaz) */
export function isNewer(tag: string, version: string): boolean {
  const [a, b] = [parse(tag), parse(version)];
  if (!a || !b) return false;
  const i = a.findIndex((x, k) => x !== b[k]);
  return i >= 0 && a[i] > b[i];
}

export const autoCheck = () => localStorage.getItem("updateCheck") !== "off";
export const setAutoCheck = (on: boolean) => localStorage.setItem("updateCheck", on ? "on" : "off");

const verdict = (tag: string, version: string): UpdateResult =>
  !tag ? { kind: "none" } : isNewer(tag, version) ? { kind: "new", tag } : { kind: "current" };

/** Şimdi denetler; bağlantı ya da sunucu hatasında fırlatır */
export async function checkUpdate(version: string): Promise<UpdateResult> {
  const r = await fetch(LATEST, {
    headers: { Accept: "application/vnd.github+json" },
    cache: "no-store",
    credentials: "omit",
    referrerPolicy: "no-referrer",
    signal: AbortSignal.timeout(10000),
  });
  if (!r.ok && r.status !== 404) throw new Error(`HTTP ${r.status}`);
  const tag = r.ok ? String((await r.json()).tag_name ?? "") : "";
  localStorage.setItem("updateSeen", JSON.stringify({ at: Date.now(), tag }));
  return verdict(tag, version);
}

/** Açılış denetimi: 12 saatte bir ağa çıkar, arada son sonucu kullanır */
export async function checkOnStart(version: string): Promise<UpdateResult> {
  try {
    const s = JSON.parse(localStorage.getItem("updateSeen") ?? "null");
    if (s && typeof s.tag === "string" && Math.abs(Date.now() - s.at) < EVERY) return verdict(s.tag, version);
  } catch {
    // bozuk kayıt: yeniden denetle
  }
  return checkUpdate(version);
}
