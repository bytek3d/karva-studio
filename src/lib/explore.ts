import { useSyncExternalStore } from "react";
import { listen } from "@tauri-apps/api/event";
import * as api from "./api";
import { plain } from "./plain";

/** Keşfet: bulunan dosyaların listesi, süzgeçleri ve küçük resim sırası. Ekran ve asistan aynı `find`ı kullanır */

export interface Model extends api.Found {
  /** yoldan türeyen kısa kimlik; asistana yol yerine bu gider */
  id: string;
  name: string;
  dir: string;
  ext: string;
  /** aramada bakılan metin */
  text: string;
}

export interface Prefs {
  on: boolean;
  /** taranmayan klasörler */
  exclude: string[];
  /** ayrıca taranan klasörler (ağ sürücüsü, atlanan bir yer) */
  extra: string[];
  hidden: string[];
  favorites: string[];
  /** bu programla açılanlar: yol → an */
  opened: Record<string, number>;
  view: "grid" | "list";
  /** klasör değişikliklerini anında izle */
  live: boolean;
  /** yedek tarama aralığı, dakika; 0 = yalnız program açılınca */
  every: number;
}

const KEY = "explore";
const NONE: Prefs = { on: false, exclude: [], extra: [], hidden: [], favorites: [], opened: {}, view: "grid", live: true, every: 60 };
let prefs: Prefs = (() => {
  try {
    return { ...NONE, ...JSON.parse(localStorage.getItem(KEY) ?? "{}") };
  } catch {
    return NONE;
  }
})();

interface Snap {
  prefs: Prefs;
  items: Model[];
  running: boolean;
  dirs: number;
  /** aynı dosyaları arama: [okunan, okunacak] */
  compare: [number, number];
  /** canlı izlenen yerler */
  live: string[];
  finished: number;
  /** bu oturumda ilk yanıt geldi */
  ready: boolean;
}
let snap: Snap = { prefs, items: [], running: false, dirs: 0, compare: [0, 0], live: [], finished: 0, ready: false };
const watchers = new Set<() => void>();
const put = (p: Partial<Snap>) => {
  snap = { ...snap, ...p };
  watchers.forEach((f) => f());
};
export const useExplore = () => useSyncExternalStore((f) => (watchers.add(f), () => watchers.delete(f)), () => snap);
export const explore = () => snap;

export function setPrefs(p: Partial<Prefs>) {
  prefs = { ...prefs, ...p };
  try {
    localStorage.setItem(KEY, JSON.stringify(prefs));
  } catch {
    // yer kalmadı: bu oturumda geçerli kalır
  }
  put({ prefs });
}
/** Birden çok yol verilirse (aynı dosyanın kopyaları) hepsi birlikte girer ya da çıkar */
export function toggleIn(k: "hidden" | "favorites" | "exclude" | "extra", path: string | string[]) {
  const p = Array.isArray(path) ? path : [path];
  const rest = prefs[k].filter((x) => !p.includes(x));
  setPrefs({ [k]: rest.length < prefs[k].length ? rest : [...rest, ...p] });
}

/** Program bir dosyayı açtı; en yeni 200 kayıt tutulur */
export function noteOpened(path: string) {
  if (!prefs.on) return;
  setPrefs({ opened: Object.fromEntries(Object.entries({ ...prefs.opened, [path]: Date.now() }).sort((a, b) => b[1] - a[1]).slice(0, 200)) });
}

const hash = (s: string) => {
  let h = 0x811c9dc5;
  let g = 5381;
  for (let i = 0; i < s.length; i++) {
    h = Math.imul(h ^ s.charCodeAt(i), 0x01000193) >>> 0;
    g = (Math.imul(g, 33) + s.charCodeAt(i)) >>> 0;
  }
  return h.toString(36) + (g % 1296).toString(36);
};

function model(f: api.Found): Model {
  const cut = Math.max(f.path.lastIndexOf("/"), f.path.lastIndexOf("\\"));
  const name = f.path.slice(cut + 1);
  return { ...f, id: hash(f.path), name, dir: f.path.slice(0, cut) || f.path.slice(0, cut + 1), ext: api.extOf(f.path), text: plain(f.path) };
}

let gen = -1;
let timer = 0;
async function pull() {
  window.clearTimeout(timer);
  const r = await api.exploreList(Math.max(gen, 0), gen < 0 ? 0 : snap.items.length);
  const fresh = r.items.map(model);
  const items = r.gen === gen ? (fresh.length ? [...snap.items, ...fresh] : snap.items) : fresh;
  gen = r.gen;
  put({ items, running: r.running, dirs: r.dirs, compare: r.compare, live: r.live, finished: r.finished, ready: true });
  if (r.running) timer = window.setTimeout(() => void pull().catch(() => {}), 250);
}

/** Arka uç değişen klasörü listeye işledi */
let heard = false;
let started = false;
export async function rescan() {
  if (!prefs.on) return;
  if (!heard) {
    heard = true;
    await listen("explore-changed", () => void pull().catch(() => {}));
  }
  started = true;
  put({ running: true, dirs: 0, compare: [0, 0] });
  await api.exploreScan(prefs.exclude, prefs.extra, prefs.live);
  await pull();
}
/** Kayıtlı liste hemen gelir. Program açıldıktan sonra bir kez, ardından yedek tarama aralığı dolunca arkada yenilenir */
export async function refresh() {
  if (!prefs.on) return;
  await pull();
  if (!snap.running && (!started || (prefs.every > 0 && Date.now() - snap.finished > prefs.every * 60_000))) await rescan();
}
export async function clearCache() {
  thumbs.forEach((x) => x.url && URL.revokeObjectURL(x.url));
  thumbs.clear();
  await api.exploreClear();
  await pull();
}
export async function turn(on: boolean) {
  setPrefs({ on });
  if (on) await rescan();
  else await clearCache();
}

export type SortKey = "name" | "modified" | "created" | "accessed" | "opened" | "size";
export const SORTS: SortKey[] = ["modified", "created", "accessed", "opened", "name", "size"];
export type When = "modified" | "created" | "accessed";
export interface Query {
  text: string;
  /** boşsa hepsi; "step" stp'yi de kapsar */
  types: string[];
  sort: SortKey;
  desc: boolean;
  when: When;
  /** son kaç gün; 0 hepsi */
  days: number;
  /** MB: [en az, en çok]; 0 sınırsız */
  size: [number, number];
  /** klasör ve altı */
  folder: string | null;
  list: "all" | "favorites" | "opened" | "hidden";
}
export const QUERY: Query = { text: "", types: [], sort: "modified", desc: true, when: "modified", days: 0, size: [0, 0], folder: null, list: "all" };
export const typeOf = (ext: string) => (ext === "stp" ? "step" : ["pts", "asc", "pcd"].includes(ext) ? "xyz" : ext);

export const under = (dir: string, folder: string) => dir === folder || (dir.startsWith(folder) && (/[\\/]$/.test(folder) || /[\\/]/.test(dir[folder.length])));

// ---- aynı dosyalar: içeriği aynı olanlar listede tek görünür ----

export const groupOf = (m: Model) => m.hash || m.path;
let grouped: { items: Model[]; map: Map<string, Model[]> } = { items: [], map: new Map() };
/** Dosyanın bütün kopyaları, kendisi başta */
export function copiesOf(m: Model): Model[] {
  if (!m.hash) return [m];
  if (grouped.items !== snap.items) {
    const map = new Map<string, Model[]>();
    for (const x of snap.items) if (x.hash) map.get(x.hash)?.push(x) ?? map.set(x.hash, [x]);
    grouped = { items: snap.items, map };
  }
  return [m, ...(grouped.map.get(m.hash) ?? []).filter((x) => x.path !== m.path)];
}
/** Bütün kopyalar, en yeni üstte: listenin sıralandığı tarihe göre, eşitse ya da sıralama tarih değilse oluşturmaya göre */
export function placesOf(m: Model, sort: SortKey = "created"): Model[] {
  const at = (x: Model) => (sort === "opened" ? (prefs.opened[x.path] ?? 0) : sort === "name" || sort === "size" ? x.created : x[sort]);
  return copiesOf(m).sort((a, b) => at(b) - at(a) || b.created - a.created || a.path.localeCompare(b.path));
}
export const uniqueCount = (l: Model[]) => new Set(l.map(groupOf)).size;

/** Dosyayı çöp kutusuna taşır (sormak çağıranın işi); kalan bir kopyasını döndürür */
export async function deleteFile(m: Model): Promise<Model | undefined> {
  const rest = copiesOf(m)[1];
  await api.exploreDelete(m.path);
  const { [m.path]: _, ...opened } = prefs.opened;
  setPrefs({ hidden: prefs.hidden.filter((x) => x !== m.path), favorites: prefs.favorites.filter((x) => x !== m.path), opened });
  await pull();
  return rest;
}

/** Sonuçta aynı dosya bir kez geçer (sıralamada öndeki kopya). `loose`: tür ve klasör dışındaki süzgeçler, bütün kopyalarla (sayaçlar için) */
export function find(q: Query, loose = false): Model[] {
  const words = plain(q.text).split(/\s+/).filter(Boolean);
  const hidden = new Set(prefs.hidden);
  const favorites = new Set(prefs.favorites);
  const since = q.days ? Date.now() - q.days * 86_400_000 : 0;
  const [lo, hi] = q.size.map((x) => x * 1024 * 1024);
  const out = snap.items.filter(
    (m) =>
      hidden.has(m.path) === (q.list === "hidden") &&
      (q.list !== "favorites" || favorites.has(m.path)) &&
      (q.list !== "opened" || prefs.opened[m.path]) &&
      (loose || ((!q.types.length || q.types.includes(typeOf(m.ext))) && (!q.folder || under(m.dir, q.folder)))) &&
      (!since || m[q.when] >= since) &&
      m.size >= lo &&
      (!hi || m.size <= hi) &&
      words.every((w) => m.text.includes(w))
  );
  if (loose) return out;
  const value = (m: Model) => (q.sort === "opened" ? (prefs.opened[m.path] ?? 0) : q.sort === "name" ? 0 : m[q.sort]);
  const names = new Intl.Collator(undefined, { numeric: true, sensitivity: "base" });
  const side = q.desc ? -1 : 1;
  const seen = new Set<string>();
  out.sort((a, b) => side * (value(a) - value(b)) || (q.sort === "name" ? side : 1) * names.compare(a.name, b.name));
  return out.filter((m) => !seen.has(groupOf(m)) && seen.add(groupOf(m)));
}

export interface Folder {
  path: string;
  name: string;
  count: number;
  kids: Folder[];
}
/** Klasör ağacı; içinde model olmayan ara basamaklar tek satırda birleşir */
export function tree(list: Model[]): Folder[] {
  const root: Folder = { path: "", name: "", count: 0, kids: [] };
  const at = new Map<string, Folder>();
  const own = new Set(list.map((m) => m.dir));
  for (const dir of own) {
    const parts = dir.split(/([\\/]+)/);
    let path = "";
    let cur = root;
    for (let i = 0; i < parts.length; i += 2) {
      path += parts[i];
      const name = parts[i] || (i === 0 ? "/" : "");
      if (name) {
        let f = at.get(path);
        if (!f) {
          f = { path: path || "/", name, count: 0, kids: [] };
          at.set(path, f);
          cur.kids.push(f);
        }
        cur = f;
      }
      path += parts[i + 1] ?? "";
    }
  }
  // aynı dosyanın bir klasörün altındaki kopyaları bir sayılır
  const inside = new Map<string, Set<string>>();
  for (const m of list) (inside.get(m.dir) ?? inside.set(m.dir, new Set()).get(m.dir)!).add(groupOf(m));
  const counts = new Set(inside.keys());
  const close = (f: Folder): Folder => {
    f.kids = f.kids.map(close).sort((a, b) => a.name.localeCompare(b.name));
    const all = new Set(inside.get(f.path));
    for (const k of f.kids) inside.get(k.path)?.forEach((x) => all.add(x));
    inside.set(f.path, all);
    f.count = all.size;
    // ara klasörde model yoksa ve tek alt klasörü varsa birleşir
    if (f.kids.length === 1 && !counts.has(f.path)) return { ...f.kids[0], name: `${f.name === "/" ? "" : f.name}/${f.kids[0].name}` };
    return f;
  };
  return root.kids.map(close).sort((a, b) => a.name.localeCompare(b.name));
}

// ---- küçük resimler: görünenler, en son istenen önce; ekrandan çıkan beklemekten vazgeçer ----

export interface Thumb {
  url: string | null;
  faces: number;
  dims: api.Vec3;
}
const thumbs = new Map<string, Thumb>();
const waiting = new Map<string, Set<(t: Thumb) => void>>();
let working = 0;
const LANES = 3;
const KEEP = 900;
const keyOf = (m: Model) => `${m.path}|${m.modified}|${m.size}`;
export const thumbOf = (m: Model) => thumbs.get(keyOf(m));

function next() {
  while (working < LANES && waiting.size) {
    const key = [...waiting.keys()].pop()!;
    const asked = waiting.get(key)!;
    waiting.delete(key);
    working++;
    api
      .exploreThumb(key.split("|").slice(0, -2).join("|"))
      .then((b): Thumb => {
        const v = new DataView(b);
        return { faces: v.getUint32(0, true), dims: [4, 8, 12].map((o) => v.getFloat32(o, true)) as api.Vec3, url: b.byteLength > 16 ? URL.createObjectURL(new Blob([new Uint8Array(b, 16)], { type: "image/png" })) : null };
      })
      .catch((): Thumb => ({ url: null, faces: 0, dims: [0, 0, 0] }))
      .then((x) => {
        thumbs.set(key, x);
        if (thumbs.size > KEEP) {
          const [old, y] = thumbs.entries().next().value!;
          thumbs.delete(old);
          // ekranda olabilir: adres hemen bırakılmaz
          if (y.url) setTimeout(() => URL.revokeObjectURL(y.url!), 60_000);
        }
        asked.forEach((f) => f(x));
      })
      .finally(() => {
        working--;
        next();
      });
  }
}
export function askThumb(m: Model, got: (t: Thumb) => void): () => void {
  const key = keyOf(m);
  const have = thumbs.get(key);
  if (have) {
    // en son kullanılan sona geçer
    thumbs.delete(key);
    thumbs.set(key, have);
    got(have);
    return () => {};
  }
  const set = waiting.get(key) ?? new Set();
  set.add(got);
  waiting.delete(key);
  waiting.set(key, set);
  // hızlı kaydırmada geçilen kartlar sıraya girmesin
  const h = setTimeout(next, 60);
  return () => {
    clearTimeout(h);
    set.delete(got);
    if (!set.size && waiting.get(key) === set) waiting.delete(key);
  };
}
