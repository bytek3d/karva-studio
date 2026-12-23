import { plateOp, savedPlate } from "../components/PlatePanel";
import * as THREE from "three";
import guide from "./assistant-guide.md?raw";
import { layerName } from "../components/LayerList";
import * as api from "./api";
import { centreList, dimAt, dimBetween, isFull, planConnectors, roundList, sideFaces, wallThickness, type Centre, type Connectors, type EditOp, type Place, type RoundInfo, type LayerInfo, type MeshStats, type ObjectInfo, type ShapeKind, type Vec3 } from "./api";
import { copiesOf, deleteFile, explore, find, type Model, QUERY, type Query, refresh, type SortKey, SORTS, typeOf } from "./explore";
import { MOTIFS } from "./motifs";
import { PRESETS, savedSvgs } from "./patterns";
import { checkRows, shapeOf, thinFaces } from "./printCheck";
import { SIDE_AXES, Hit, SceneView, ViewName } from "./scene";
import { hexToRgba, RIBBON } from "./tools";
import { toRanges } from "./topology";
import { fmt, type T } from "./i18n";
import { supportDefaults } from "./support";
import { partPlan } from "../components/PartTools";
import { namedSize, pitchFor, screwFor, sizeIn, STANDARDS, THREAD_GAP, type Choice, type Thread } from "./threads";
import { texturePlan } from "../components/TexturePanel";

/**
 * Yapay zekâ asistanı: ajan yalnız metin üretir, işlemleri burada denetlenip programın kendi komutlarına çevrilir.
 * Yeni işlem: `COMMANDS`'a (modeli değiştiren) ya da `QUERIES`'e (yalnız bilgi veren) ekle, `assistant-guide.md`de anlat.
 * Her şerit aracının ajanda karşılığı olmalı: aynı adla, `ALIAS` ile ya da nedeni yazılı `HAND` satırıyla
 * (`tools_have_agent_commands` testi denetler; bkz. `ajan` skill'i).
 */

export type Action = { do: string } & Record<string, unknown>;

/** Sohbet satırı. `result`: işlemlerin sonucu, ajana geri verilir */
export interface Message {
  who: "user" | "agent" | "result";
  text: string;
  steps?: Step[];
}
export interface Step {
  action: Action;
  state: "wait" | "run" | "ok" | "fail" | "skip";
  note?: string;
  /** ajana giden ayrıntı; kullanıcıya `note` görünür */
  data?: string;
}

/** Programın asistana açtığı işler (App.tsx) */
export interface Host {
  view: () => SceneView | null;
  state: () => { name: string | null; stats: MeshStats | null; objects: ObjectInfo[]; selected: number | null; layers: LayerInfo[] };
  /** `ask`: önce önizle ve onay bekle. Hata metniyle reddedilir; dönen null: kullanıcı vazgeçti */
  apply: (op: EditOp, target: number | null, ask: boolean) => Promise<string | null>;
  select: (i: number | null) => void;
  undoRedo: (redo: boolean) => Promise<void>;
  layer: (id: number, on: boolean | null) => Promise<void>;
  /** ekranda gizlenen modeller */
  hidden: () => number[];
  hide: (i: number, on: boolean) => void;
  /** silmeden önce kullanıcıya sorar */
  sure: (title: string, name: string, note?: string) => Promise<boolean>;
  about: () => void;
  tool: (id: string) => void;
  open: () => Promise<void>;
  /** Keşfet'te bulunan dosyayı açar ya da tablaya ekler; false: açılmadı */
  openPath: (path: string, add: boolean) => Promise<boolean>;
  /** Keşfet sekmesini bu aramayla gösterir */
  explore: (q: Partial<Query>) => void;
  save: () => Promise<void>;
  slicer: () => Promise<string>;
  /** süren işi ve bekleyen önizlemeyi bırakır */
  cancel: () => void;
}

const has = (o: object, k: string) => Object.prototype.hasOwnProperty.call(o, k);
export const MAX_ACTIONS = 12;
/** Bir istekte ajana en çok bu kadar dönülür */
export const MAX_ROUNDS = 8;

const round = (x: number) => +x.toFixed(2);

function tools(): string[] {
  return RIBBON.flatMap((t) => t.groups.flatMap((g) => g.tools)).filter((x) => !x.op && !x.action).map((x) => x.id);
}

/** Ajana giden metnin tamamı: kılavuz + durum + sohbet. Ajan önceki turu hatırlamaz, her seferinde hepsi gider */
export function buildPrompt(host: Host, chat: Message[], t: T): string {
  const s = host.state();
  const box = (x: MeshStats) => ({ min: x.aabb.min.map(round), max: x.aabb.max.map(round), size: x.aabb.max.map((v, i) => round(v - x.aabb.min[i])) });
  const state = s.stats
    ? {
        file: s.name,
        selected: s.selected === null ? null : s.selected + 1,
        models: s.objects.slice(0, 60).map(({ name, stats: x }, i) => ({
          no: i + 1,
          name: name.slice(0, 80),
          ...box(x),
          triangles: x.faces,
          volumeCm3: round(x.volume / 1000),
          closed: x.watertight,
          openEdges: x.openEdges,
          shells: x.shells,
          colored: x.hasColors,
          hidden: host.hidden().includes(i) || undefined,
        })),
        layers: s.layers.slice(-40).map((l) => ({ id: l.id, op: l.op, target: l.target, on: l.on, error: l.error ?? undefined })),
      }
    : "Açık model yok. Model gereken işlemler çalışmaz; gerekirse findModels ile bul ya da open ile dosya seçtir.";
  const talk = chat.slice(-30).map((m) => JSON.stringify({ [m.who === "user" ? "kullanici" : m.who === "agent" ? "sen" : "sonuc"]: m.text.slice(0, 4000), ...(m.who === "agent" && m.steps?.length ? { actions: m.steps.map((x) => x.action) } : {}) }));
  const head = guide.replace("{{PATTERNS}}", [...PRESETS.map((p) => `${p.id} (${t[p.key]})`), ...savedSvgs().map((x) => `svg:${x.name}`)].join(", ")).replace("{{DRAWINGS}}", [...MOTIFS.map((m) => m.id), ...savedSvgs().map((x) => `svg:${x.name}`)].join(", ")).replace("{{TOOLS}}", tools().join(", "));
  return `${head}\n# Şu anki durum\n${JSON.stringify(state)}\n\n# Sohbet (en yenisi sonda)\n${talk.join("\n")}\n\nŞimdi yalnız JSON nesnesiyle yanıt ver.`;
}

/** Yanıttaki JSON'u ayıklar; JSON yoksa metin olduğu gibi mesajdır */
export function parseReply(raw: string): { say: string; actions: Action[] } {
  const text = raw.trim();
  for (let from = text.indexOf("{"); from >= 0; from = text.indexOf("{", from + 1)) {
    for (let to = text.lastIndexOf("}"); to > from; to = text.lastIndexOf("}", to - 1)) {
      let v: { say?: unknown; actions?: unknown };
      try {
        v = JSON.parse(text.slice(from, to + 1));
      } catch {
        continue;
      }
      if (typeof v.say !== "string" && !Array.isArray(v.actions)) break;
      const actions = (Array.isArray(v.actions) ? v.actions : []).filter((a): a is Action => !!a && typeof a === "object" && typeof (a as Action).do === "string").slice(0, MAX_ACTIONS);
      return { say: typeof v.say === "string" ? v.say : "", actions };
    }
    // bozuk ve uzun yanıtta takılma
    if (from > 2000) break;
  }
  return { say: text.slice(0, 4000), actions: [] };
}

const STANDARD_IDS = STANDARDS.map((x) => x.id);
/** Vida ölçüsü: `size` (hazır ölçü) ya da `diameter`, `pitch`, `form`; hiçbiri yoksa `spot` için önerilen */
function screwArgs(a: Args, spot?: RoundInfo): { diameter: number; thread: Thread } {
  const id = a.has("standard") ? a.one("standard", STANDARD_IDS) : undefined;
  const std = STANDARDS.find((x) => x.id === id);
  let c: Choice;
  if (a.has("size")) {
    if (["diameter", "pitch", "form"].some((k) => a.has(k))) throw new Error("size ile diameter, pitch ya da form birlikte verilmez");
    const s = namedSize(a.text("size", 30), id);
    if (!s) throw new Error(`size: listede yok${std ? `; ${std.id}: ${std.sizes.map((x) => x.name).join(", ")}` : "; standard da ver ya da diameter, pitch, form ile elle gir"}`);
    c = s;
  } else if (a.has("diameter")) {
    const d = a.num("diameter", 1, 200);
    const listed = std?.sizes.filter((x) => Math.abs(x.d - d) < 0.05) ?? [];
    if (std && !listed.length) throw new Error(`diameter: ${std.id} içinde bu çap yok; ${std.sizes.map((x) => x.name).join(", ")}`);
    const form = a.one("form", ["iso", "pipe", "trapezoid"] as const, std?.form ?? "iso");
    if (form !== "iso" && !std && !a.has("pitch")) throw new Error("pitch: bu diş biçiminde adımı da ver ya da size kullan");
    c = { standard: null, form, d: listed[0]?.d ?? d, pitch: a.num("pitch", 0.2, d * 0.4, listed[0]?.pitch ?? pitchFor(d)) };
  } else if (spot) {
    const s = id ? sizeIn(id, spot.radius * 2, spot.hole) : screwFor(spot.radius * 2, spot.hole);
    c = { ...s, form: a.one("form", ["iso", "pipe", "trapezoid"] as const, s.form), pitch: a.num("pitch", 0.2, s.d * 0.4, s.pitch) };
  } else throw new Error("size ya da diameter ver");
  return { diameter: c.d, thread: { pitch: c.pitch, gap: a.num("allowance", 0, 2, THREAD_GAP), ...(c.form !== "iso" && { form: c.form }) } };
}

/** Verilmeyen ayar modelin boyuna göre seçilir */
function supportArgs({ a, stats }: { a: Args; stats: MeshStats }) {
  const d = supportDefaults([0, 1, 2].map((i) => stats.aabb.max[i] - stats.aabb.min[i]) as Vec3, a.one("kind", ["tree", "pillar", "wall"] as const, "tree"));
  return { ...d, angle: a.num("angle", 0, 90, d.angle), spacing: a.num("spacing", 0.8, 100, d.spacing), gap: a.num("gap", 0, 3, d.gap), roof: a.num("interface", 0, 10, 0), floor: a.num("interfaceBottom", 0, 10, 0), plateOnly: a.bool("plateOnly", false), critical: a.bool("critical", false), skipBridges: a.bool("skipBridges", false), separate: a.bool("separate", false) ? "Destek" : null };
}

/** İşlemin ayarlarını okur; yanlış tür ya da sınır dışı değer ajana hata olarak döner */
class Args {
  constructor(private a: Action) {}
  has(k: string) {
    return this.a[k] !== undefined && this.a[k] !== null;
  }
  num(k: string, min: number, max: number, def?: number): number {
    if (!this.has(k) && def !== undefined) return def;
    const v = this.a[k];
    if (typeof v !== "number" || !Number.isFinite(v)) throw new Error(`${k}: sayı gerekli`);
    if (v < min || v > max) throw new Error(`${k}: ${min} ile ${max} arasında olmalı`);
    return v;
  }
  bool(k: string, def: boolean): boolean {
    if (!this.has(k)) return def;
    if (typeof this.a[k] !== "boolean") throw new Error(`${k}: true ya da false olmalı`);
    return this.a[k] as boolean;
  }
  one<V extends string>(k: string, of: readonly V[], def?: V): V {
    if (!this.has(k) && def !== undefined) return def;
    if (!of.includes(this.a[k] as V)) throw new Error(`${k}: şunlardan biri olmalı: ${of.join(", ")}`);
    return this.a[k] as V;
  }
  text(k: string, max: number, def?: string): string {
    if (!this.has(k) && def !== undefined) return def;
    const v = this.a[k];
    if (typeof v !== "string" || !v.trim() || v.length > max) throw new Error(`${k}: en çok ${max} harflik metin gerekli`);
    return v;
  }
  vec(k: string, min: number, max: number, def?: Vec3): Vec3 {
    if (!this.has(k) && def !== undefined) return def;
    const v = this.a[k];
    if (!Array.isArray(v) || v.length !== 3 || v.some((x) => typeof x !== "number" || !Number.isFinite(x) || x < min || x > max)) throw new Error(`${k}: [x, y, z] biçiminde üç sayı gerekli (${min}…${max})`);
    return v as Vec3;
  }
  vecs(k: string, min: number, max: number, count: number): Vec3[] {
    const v = this.a[k];
    if (!Array.isArray(v) || !v.length || v.length > count) throw new Error(`${k}: 1 ile ${count} arası [x, y, z] içeren liste olmalı`);
    return v.map((x) => new Args({ [k]: x } as unknown as Action).vec(k, min, max));
  }
  /** Yer tariflerinin listesi */
  list(k: string, max: number): Args[] {
    const v = this.a[k];
    if (!Array.isArray(v) || !v.length || v.length > max || v.some((x) => !x || typeof x !== "object" || Array.isArray(x))) throw new Error(`${k}: 1 ile ${max} arası {...} içeren liste olmalı`);
    return v.map((x) => new Args(x as Action));
  }
  /** İç içe ayar: yer tarifi gibi */
  sub(k: string): Args {
    const v = this.a[k];
    if (!v || typeof v !== "object" || Array.isArray(v)) throw new Error(`${k}: {...} biçiminde olmalı`);
    return new Args(v as Action);
  }
  hex(k: string): string {
    const v = this.a[k];
    if (typeof v !== "string" || !/^#[0-9a-f]{6}$/i.test(v)) throw new Error(`${k}: "#rrggbb" biçiminde olmalı`);
    return v;
  }
  sides(): Side[] | null {
    if (!this.has("sides")) return null;
    const v = this.a.sides;
    if (!Array.isArray(v) || !v.length || v.some((x) => !SIDES.includes(x))) throw new Error(`sides: şunlardan bir liste: ${SIDES.join(", ")}`);
    return [...new Set(v as Side[])];
  }
}

const SIDES = ["front", "back", "left", "right", "top", "bottom"] as const;
type Side = (typeof SIDES)[number];
const DIRS: Record<Side, Vec3> = { front: [0, -1, 0], back: [0, 1, 0], left: [-1, 0, 0], right: [1, 0, 0], top: [0, 0, 1], bottom: [0, 0, -1] };
const AXES = ["x", "y", "z"] as const;
const FAR = 10_000;

interface Ctx {
  host: Host;
  a: Args;
  t: T;
  /** `model` ayarı ya da seçili model; null: hepsi */
  target: number | null;
  stats: MeshStats;
  view: SceneView;
}

/** Tarafın yüzeyindeki nokta */
function hitOn(c: Ctx, side: Side): Hit {
  const h = c.view.sideHit(side, c.a.num("u", -FAR, FAR, 0), c.a.num("v", -FAR, FAR, 0), c.target);
  if (!h) throw new Error("Bu noktada yüzey yok (delik ya da model dışı); u ve v değerlerini değiştir");
  return h;
}

/** Önce tek model isteyen işlemler */
function single(c: Ctx): number {
  if (c.target !== null) return c.target;
  if (c.host.state().objects.length === 1) return 0;
  throw new Error("Birden çok model var: model numarası ver");
}

/** Verilen noktadaki açıklık ya da yüz merkezi (`centres` ve `holes` listesindeki `at`); `side` verilirse o yana bakan ağız */
async function centreNear(c: Ctx, k: string): Promise<Hit> {
  const p = c.a.vec(k, -FAR, FAR);
  const to = c.a.has("side") ? SIDE_AXES[c.a.one("side", SIDES)][0] : null;
  const off = (x: Centre) => {
    const d = x.at.map((v, i) => p[i] - v);
    const h = -d.reduce((s, v, i) => s + v * x.normal[i], 0);
    // deliğin içindeki nokta ağzına bağlanır
    const deep = x.open ? (x.depth ?? FAR) : 0;
    const along = h < 0 ? -h : Math.max(0, h - deep);
    return Math.hypot(...d.map((v, i) => v + x.normal[i] * h)) + along + (x.open ? Math.max(h, 0) * 1e-3 : 0.01);
  };
  const l = (await centreList()).filter(([i, x]) => (c.target === null || i === c.target) && (!to || x.normal.reduce((s, v, i) => s + v * to[i], 0) > 0.7)).map(([, x]) => [off(x), x] as const);
  const best = l.reduce<(typeof l)[number] | null>((a, b) => (!a || b[0] < a[0] ? b : a), null);
  if (!best || best[0] > Math.max(1, Math.min(...best[1].size) / 2)) throw new Error("Bu noktada merkez yok; önce centres ile listele");
  const x = best[1];
  return { face: x.face, point: new THREE.Vector3(...x.at), normal: new THREE.Vector3(...x.normal), centre: x };
}

/** Verilen noktaya en yakın yuvarlak yer (`holes` listesindeki `at`) */
async function roundAtPoint(c: Ctx, p: Vec3): Promise<RoundInfo> {
  const near = (r: RoundInfo) => {
    // eksen boyunca kaymış nokta da olur
    const d = r.center.map((x, i) => p[i] - x);
    const h = d.reduce((s, x, i) => s + x * r.axis[i], 0);
    return Math.hypot(Math.hypot(...d.map((x, i) => x - r.axis[i] * h)), Math.max(0, Math.abs(h) - r.length / 2));
  };
  const best = (await roundList(c.target)).map(([, r]) => [near(r), r] as const).sort((a, b) => a[0] - b[0])[0];
  if (!best || best[0] > Math.max(1, best[1].radius)) throw new Error("Bu noktada delik ya da mil yok; önce holes ile listele");
  return best[1];
}

/** Ölçü yeri: {side, u, v} ya da {hole: [x, y, z]} */
async function placeOf(c: Ctx, a: Args): Promise<Place & { across: Place[]; round: RoundInfo | null }> {
  if (a.has("hole")) {
    const r = await roundAtPoint(c, a.vec("hole", -FAR, FAR));
    return { point: r.at, normal: r.normal, across: [], round: r };
  }
  const h = hitOn({ ...c, a }, a.one("side", SIDES));
  const p = await dimAt(h.face, h.point.toArray());
  if (!p) throw new Error("Burada ölçülebilecek düz ya da yuvarlak bir yüzey yok");
  return p;
}

/** Aranın iki ucu; `to` yoksa karşıdaki paralel yüzey */
async function ends(c: Ctx): Promise<[Place, Place]> {
  const from = await placeOf(c, c.a.has("from") ? c.a.sub("from") : c.a);
  const to = c.a.has("to") ? await placeOf(c, c.a.sub("to")) : from.across[0];
  if (!to) throw new Error("Karşısında paralel yüzey yok; to ile ikinci yeri ver");
  return [from, to];
}

const plain = (op: EditOp) => () => op;

/** İşlem adı → programın düzenleme komutu */
const COMMANDS: Record<string, (c: Ctx) => EditOp | Promise<EditOp>> = {
  move: ({ a }) => ({ op: "move", x: a.num("x", -FAR, FAR, 0), y: a.num("y", -FAR, FAR, 0), z: a.num("z", -FAR, FAR, 0) }),
  rotate: ({ a }) => ({ op: "rotate", x: a.num("x", -360, 360, 0), y: a.num("y", -360, 360, 0), z: a.num("z", -360, 360, 0) }),
  scale: ({ a }) => {
    const f = a.num("factor", 0.001, 1000, 1);
    return { op: "scale", x: a.num("x", 0.001, 1000, f), y: a.num("y", 0.001, 1000, f), z: a.num("z", 0.001, 1000, f) };
  },
  resize: ({ a, stats }) => {
    const given = AXES.filter((k) => a.has(k));
    if (!given.length) throw new Error("x, y ya da z gerekli");
    const k = AXES.map((ax, i) => {
      const now = stats.aabb.max[i] - stats.aabb.min[i];
      if (!a.has(ax)) return null;
      const to = a.num(ax, 0.01, FAR);
      if (!(now > 0)) throw new Error(`${ax}: modelin bu yönde ölçüsü yok`);
      return to / now;
    });
    const rest = given.length === 1 && a.bool("keep", true) ? k.find((x) => x !== null)! : 1;
    return { op: "scale", x: k[0] ?? rest, y: k[1] ?? rest, z: k[2] ?? rest };
  },
  mirror: ({ a }) => ({ op: "mirror", axis: AXES.indexOf(a.one("axis", AXES)) }),
  place: plain({ op: "place" }),
  center: plain({ op: "center" }),
  dropToPlate: plain({ op: "dropToPlate" }),
  autoOrient: (c) => ({ op: "autoOrient", goal: c.a.one("goal", ["balanced", "support", "strength", "surface", "base", "height"] as const, "balanced") }),
  support: (c) => ({ op: "support", options: supportArgs(c) }),
  layFlat: (c) => ({ op: "layFlatFace", face: hitOn(c, c.a.one("side", SIDES)).face }),
  arrange: plain({ op: "arrange" }),
  duplicate: (c) => (single(c), { op: "duplicate", count: Math.round(c.a.num("count", 1, 100, 1)) }),
  remove: (c) => (single(c), { op: "removeObject" }),
  split: (c) => (single(c), { op: "splitObject" }),
  merge: plain({ op: "mergeObjects" }),
  splitPlate: (c) => {
    single(c);
    // verilmeyen ayar paneldeki son değerdir
    const s = savedPlate();
    const own = c.a.has("size") ? c.a.vec("size", 20, 5000) : null;
    return plateOp({ ...s, ...(own ? { printer: "own", own } : {}), margin: c.a.num("margin", 0, 50, s.margin), joint: c.a.has("joint") ? c.a.one("joint", ["none", "pin", "dowel", "snap"] as const) : s.joint });
  },
  repair: ({ a }) => ({ op: "repair", options: { weld: 0.001, clean: true, orient: true, holes: true, maxHole: 0, smallShells: 0, keepSurface: a.bool("keepSurface", false), closeRim: a.bool("closeRim", false), rimWall: a.num("edgeWall", 0, 20, 0) } }),
  fillHoles: ({ a }) => ({ op: "fillHoles", rim: a.bool("closeRim", false), wall: a.num("edgeWall", 0, 20, 0) }),
  fixNormals: plain({ op: "fixNormals" }),
  flipAll: plain({ op: "flipAll" }),
  removeSmallShells: ({ a }) => ({ op: "removeSmallShells", percent: a.num("percent", 1, 100, 5) }),
  healDefects: ({ a }) => ({ op: "healAll", angle: a.num("angle", 5, 90, 30) }),
  smooth: ({ a }) => ({ op: "smooth", iterations: Math.round(a.num("iterations", 1, 50, 5)), strength: a.num("strength", 0.1, 0.7, 0.5), keep: a.has("keep") ? a.num("keep", 5, 180) : undefined }),
  sharpen: ({ a }) => ({ op: "sharpen", amount: a.num("amount", 0.1, 2, 0.6) }),
  subdivide: plain({ op: "subdivide" }),
  decimate: ({ a }) => ({ op: "decimate", ratio: a.num("percent", 1, 99) / 100 }),
  remesh: ({ a }) => ({ op: "remesh", edge: a.num("edge", 0.05, 100) }),
  thicken: ({ a }) => ({ op: "thicken", min: a.num("min", 0.1, 50), soft: a.bool("soft", true) }),
  solidify: ({ a, stats }) => ({ op: "solidify", detail: a.num("detail", 0.05, 50, Math.max(0.1, round(Math.max(...stats.aabb.max.map((v, i) => v - stats.aabb.min[i])) / 200))), offset: a.num("offset", 0, 50, 0) }),
  reconstruct: ({ a }) => ({ op: "reconstruct", kind: a.one("kind", ["closed", "flat", "relief"] as const, "closed"), detail: 0, smooth: Math.round(a.num("smooth", 0, 5, 1)), clean: true, base: a.num("base", 0, 100, 2) }),
  hollow: ({ a }) => ({ op: "hollow", wall: a.num("wall", 0.2, 100) }),
  resizeHole: async (c) => {
    const all: Place[] = [];
    for (const p of c.a.has("holes") ? c.a.vecs("holes", -FAR, FAR, 200) : [c.a.vec("hole", -FAR, FAR)]) {
      const r = await roundAtPoint(c, p);
      all.push({ point: r.at, normal: r.normal });
    }
    const [first, ...more] = all;
    return { op: "resizeRound", ...first, diameter: c.a.num("diameter", 0.1, 10_000), ...(more.length && { more }) };
  },
  thread: async (c) => {
    const to = c.a.has("from") ? DIRS[c.a.one("from", SIDES)] : null;
    const rounds: RoundInfo[] = [];
    for (const p of c.a.has("holes") ? c.a.vecs("holes", -FAR, FAR, 200) : [c.a.vec("hole", -FAR, FAR)]) rounds.push(await roundAtPoint(c, p));
    const [first, ...more] = rounds.map((r): Place => {
      if (!to) return { point: r.at, normal: r.normal };
      const dot = (x: Vec3, y: Vec3) => x.reduce((s, v, i) => s + v * y[i], 0);
      const up = dot(r.axis, to);
      if (Math.abs(up) < 0.3) throw new Error("from: bu mil ya da delik o yöne uzanmıyor; eksenine (axis) uyan bir taraf ver");
      // duvarda, istenen uca yakın nokta
      const move = Math.sign(up) * r.length * 0.45 - dot(r.at.map((v, i) => v - r.center[i]) as Vec3, r.axis);
      return { point: r.at.map((v, i) => v + r.axis[i] * move) as Vec3, normal: r.normal };
    });
    return { op: "screwThread", ...first, ...(more.length && { more }), length: c.a.num("length", 0, FAR, 0), ...screwArgs(c.a, rounds[0]) };
  },
  setDistance: async (c) => {
    const [a, b] = await ends(c);
    const at = ({ point, normal }: Place) => ({ point, normal });
    return { op: "setDistance", a: at(a), b: at(b), distance: c.a.num("distance", 0.01, FAR), moving: c.a.one("moving", ["first", "second", "both"] as const, "first") };
  },
  joinFaces: (c) => {
    const spot = (k: string) => {
      const a = c.a.sub(k);
      const n = c.host.state().objects.length;
      const i = a.has("model") ? a.num("model", 1, n) - 1 : c.target;
      if (i !== null && !Number.isInteger(i)) throw new Error("model: tam sayı olmalı");
      return hitOn({ ...c, a, target: i }, a.one("side", SIDES)).face;
    };
    const fill = c.a.bool("fill", false);
    return { op: "joinFaces", faces: [spot("from"), spot("to")], angle: 30, fill, spin: fill ? 0 : c.a.num("spin", -360, 360, 0) };
  },
  cut: async (c) => {
    const i = AXES.indexOf(c.a.one("axis", AXES));
    single(c);
    const [lo, hi] = [c.stats.aabb.min[i], c.stats.aabb.max[i]];
    const at = c.a.num("at", -FAR, FAR);
    if (!(at > lo && at < hi)) throw new Error(`at: model bu eksende ${round(lo)} ile ${round(hi)} arasında`);
    const normal = [0, 1, 2].map((k) => +(k === i)) as Vec3;
    const joint = c.a.one("joint", ["none", "pin", "dowel", "snap"] as const, "none");
    return { op: "cut", normal, offset: at, keep: c.a.one("keep", ["both", "below", "above"] as const, "both"), connectors: joint === "none" ? undefined : await joints(c, joint, normal, at, Math.min(at - lo, hi - at)) };
  },
  drill: async (c) => {
    const fill = c.a.bool("fill", false);
    const spots: { point: Vec3; normal: Vec3; fill?: boolean }[] = [];
    for (const a of c.a.has("spots") ? c.a.list("spots", 200) : [c.a]) {
      const h = a.has("centre") ? await centreNear({ ...c, a }, "centre") : hitOn({ ...c, a }, a.one("side", SIDES));
      if (fill && !(h.centre?.open && h.centre.shape === "round")) throw new Error("fill: yalnız centre ile verilen yuvarlak delikte");
      spots.push({ point: h.point.toArray(), normal: h.normal.toArray(), ...(fill && { fill }) });
    }
    const [first, ...more] = spots;
    return { op: "drill", ...first, ...(more.length && { more }), depth: c.a.num("depth", 0, FAR, 0), sides: Math.round(c.a.num("sides", 0, 64, 0)), ...(c.a.bool("thread", false) ? screwArgs(c.a) : { diameter: c.a.num("diameter", 0.1, 1000) }) };
  },
  pushPull: (c) => {
    const [face, ...more] = (c.a.has("spots") ? c.a.list("spots", 200) : [c.a]).map((a) => hitOn({ ...c, a }, a.one("side", SIDES)).face);
    return { op: "pushPull", face, distance: c.a.num("distance", -1000, 1000), ...(more.length && { more }) };
  },
  deform: ({ a }) => {
    const kind = a.one("kind", ["twist", "bend", "taper"] as const);
    const [min, max] = kind === "twist" ? [-3600, 3600] : kind === "bend" ? [-360, 360] : [0.01, 10];
    return { op: "deform", kind, amount: a.num("amount", min, max), dir: a.num("dir", -360, 360, 0), axis: AXES.indexOf(a.one("axis", AXES, "z")) };
  },
  addShape: (c) => part(c, c.a.one("shape", ["box", "cylinder", "cone", "sphere", "torus", "wedge"] as const)),
  text: (c) => part(c, "text"),
  drawing: (c) => part(c, "drawing"),
  union: plain({ op: "boolean", kind: "union", a: 0, b: null }),
  subtract: (c) => pair(c, "subtract"),
  intersect: (c) => pair(c, "intersect"),
  texture: ({ a, view, stats, target, t }) => {
    const id = a.text("pattern", 80);
    const opt = (k: string, min: number, max: number) => (a.has(k) ? a.num(k, min, max) : undefined);
    return texturePlan(
      {
        id,
        depth: opt("depth", 0.05, 20),
        size: opt("size", 0.5, 500),
        gap: opt("gap", 0, 200),
        angle: opt("angle", -360, 360),
        fill: opt("fill", 0.05, 1),
        engrave: a.bool("engrave", false),
        flow: a.one("flow", ["auto", "h", "v"] as const, "auto"),
        wrap: a.has("wrap") ? a.bool("wrap", true) : null,
        color: a.has("color") ? a.hex("color") : null,
        sides: a.sides(),
      },
      view,
      stats,
      target,
      t
    );
  },
  color: async ({ a, target }) => {
    const color = hexToRgba(a.hex("hex"));
    const sides = a.sides();
    if (!sides) return { op: "fillColor", color };
    const { faces } = await sideFaces(sides.map((s) => DIRS[s]), 45, true, target);
    if (!faces.length) throw new Error("Bu tarafa bakan yüzey yok");
    return { op: "region", ranges: toRanges(new Set(faces)), action: { kind: "paint", color } };
  },
  clearColor: plain({ op: "clearColor" }),
};

/** Kesmede otomatik yerleşen bağlantılar; ölçüsü kesite göre seçilir (panelle aynı kural) */
async function joints(c: Ctx, kind: "pin" | "dowel" | "snap", normal: Vec3, at: number, room: number): Promise<Connectors> {
  const base: Connectors = { kind, shape: "circle", size: 5, depth: 5, gap: 0.15, angle: 0, hold: "tap", grip: 0, flip: false, points: [] };
  const count = Math.round(c.a.num("count", 1, 12, 2));
  const { widest } = await planConnectors(normal, at, base, count, c.target);
  base.size = c.a.num("jointSize", 1, 50, Math.min(12, Math.max(2, Math.round(widest * 1.6) / 2)));
  base.depth = Math.max(1, Math.min(base.size, Math.round((room - 1) * 2) / 2));
  const plan = await planConnectors(normal, at, base, count, c.target);
  const points = plan.points.filter((_, i) => plan.ok[i]);
  if (!points.length) throw new Error("Kesite bağlantı sığmıyor; jointSize değerini küçült ya da joint verme");
  return { ...base, points };
}

async function part(c: Ctx, kind: ShapeKind | "text" | "drawing"): Promise<EditOp> {
  const { a, t } = c;
  const text = kind === "text" || kind === "drawing";
  const mode = a.one("mode", ["add", "cut", "new"] as const, text ? "add" : "new");
  const sink = a.has("sink") ? a.num("sink", -FAR, FAR) : null;
  const wrap = a.bool("wrap", text);
  const find = async (a: Args) => {
    const x = { ...c, a };
    const up = !a.has("centre") && a.has("at");
    let at: Hit | null = null;
    if (a.has("centre")) at = await centreNear(x, "centre");
    else if (up) at = { face: 0, point: new THREE.Vector3(...a.vec("at", -FAR, FAR)), normal: new THREE.Vector3(0, 0, 1) };
    else if (a.has("side") || a.has("u") || a.has("v")) at = hitOn(x, a.one("side", SIDES, "front"));
    return { at, sink: sink ?? (up ? 0 : null), wrap: !!at && !up && !at.centre?.open && wrap };
  };
  const spots: Awaited<ReturnType<typeof find>>[] = [];
  for (const x of a.has("spots") ? a.list("spots", 200) : [a]) spots.push(await find(x));
  if ((mode !== "new" || spots.length > 1) && spots.some((s) => !s.at)) throw new Error("side, centre ya da at gerekli");
  const [first, ...more] = spots;
  const size: Vec3 = text ? [a.num("size", 0.5, 500, kind === "drawing" ? 30 : 10), a.num("spacing", -50, 50, 0), a.num("thick", 0.1, 500, 2)] : a.vec("size", 0, 2000);
  return partPlan(
    {
      kind,
      value: kind === "text" ? a.text("value", 200) : kind === "drawing" ? a.text("name", 80) : "",
      font: a.has("font") ? a.text("font", 100) : null,
      size,
      sides: Math.round(a.num("sides", 3, 512, 64)),
      mode,
      ...first,
      more: more.map((s) => ({ ...s, at: s.at! })),
      turn: a.vec("turn", -360, 360, [0, 0, 0]),
      color: a.has("color") ? a.hex("color") : null,
    },
    t
  );
}

function pair({ a, host }: Ctx, kind: "subtract" | "intersect"): EditOp {
  const n = host.state().objects.length;
  if (n < 2) throw new Error("Bu işlem için iki model gerekli");
  const [x, y] = [a.num("a", 1, n) - 1, a.num("b", 1, n) - 1];
  if (x === y || !Number.isInteger(x) || !Number.isInteger(y)) throw new Error("a ve b iki ayrı model numarası olmalı");
  return { op: "boolean", kind, a: x, b: y, keep: a.bool("keep", false) };
}

const xyz = (p: number[]) => `[${p.map(round).join(", ")}]`;
const describe = (r: RoundInfo) => ({ kind: r.hole ? "hole" : "shaft", diameter: round(r.radius * 2), length: round(r.length), at: r.center.map(round), axis: r.axis.map(round) });

/** Modeli değiştirmeyen sorular; `data` ajana, `note` kullanıcıya */
const QUERIES: Record<string, (c: Ctx) => Promise<Info>> = {
  centres: async (c) => {
    const l = (await centreList()).filter(([i]) => c.target === null || i === c.target);
    const line = ([i, x]: (typeof l)[number]) => JSON.stringify({ model: i + 1, kind: x.open ? "opening" : "face", shape: x.shape, size: x.shape === "round" ? round(x.size[0]) : x.size.map(round), ...(x.open && { depth: x.depth === null ? "through" : round(x.depth), ...(x.rough && { rough: true }) }), at: x.at.map(round), normal: x.normal.map(round) });
    return { note: fmt(c.t.asCentres, { n: l.length }), data: l.length ? l.slice(0, 50).map(line).join(" ") + (l.length > 50 ? ` … toplam ${l.length}` : "") : "Merkezi bulunabilen açıklık ya da yüz yok" };
  },
  holes: async (c) => {
    const l = await roundList(c.target);
    return { note: fmt(c.t.asFound, { n: l.length }), data: l.length ? l.slice(0, 40).map(([i, r]) => JSON.stringify({ model: i + 1, ...describe(r) })).join(" ") + (l.length > 40 ? ` … toplam ${l.length}` : "") : "Tam çevreli delik ya da mil yok" };
  },
  measure: async (c) => {
    const one = c.a.has("from") ? c.a.sub("from") : c.a;
    if (!c.a.has("to")) {
      const p = await placeOf(c, one);
      if (p.round) return { note: `Ø ${round(p.round.radius * 2)} mm`, data: JSON.stringify({ ...describe(p.round), full: isFull(p.round) }) };
    }
    const g = await dimBetween(...(await ends(c)));
    return { note: `${round(g.distance)} mm`, data: JSON.stringify({ distance: round(g.distance), kind: { solid: "thickness", empty: "gap", step: "height difference", axis: "distance to axis" }[g.kind] }) + ` ${xyz(g.from)} → ${xyz(g.to)}` };
  },
  check: async (c) => {
    const { host, stats, view, target, t } = c;
    const all = await wallThickness().catch(() => null);
    const supported = host.state().layers.some((l) => l.op === "support" && l.on && !l.error);
    const rows = checkRows({ stats, wall: all ? thinFaces(view, stats, target, all) : "fail", shape: shapeOf(view, target), supported }, t);
    const bad = rows.filter((r) => r.state !== "ok");
    return { note: bad.length ? fmt(t.pcSome, { n: bad.length }) : t.pcReady, data: rows.map((r) => `${r.title}: ${r.state === "ok" ? "tamam" : r.state === "bad" ? "SORUN" : "dikkat"}, ${r.text}`).join(" | ") };
  },
};

interface Info {
  note: string;
  data?: string;
}

/** Şeritteki aracın ajandaki adı farklıysa */
export const ALIAS: Record<string, string> = {
  resizeRound: "resizeHole", printCheck: "check", center: "place", partAdd: "addShape", partCut: "addShape", shape: "addShape", svgPart: "drawing",
  removeShells: "removeSmallShells", defects: "healDefects", fillColor: "color", fillRegion: "color", select: "select", thickness: "measure", duplicate: "duplicate",
  splitObject: "split", mergeObjects: "merge", removeObject: "remove",
};
/** Ajanın komutla yapamadığı araçlar: elle seçim ya da çizim ister, `tool` ile paneli açılır */
export const HAND: Record<string, string> = {
  wire: "yalnız görüntü", add: "dosyayı kullanıcı seçer", section: "yalnız görüntü", overhang: "yalnız görüntü; denetimi check yapar", sculpt: "fırça", clay: "elle çekme", heal: "fırça", mend: "kırık yer boyanır", closeHole: "delik tıklanır; hepsi için fillHoles", paint: "fırça", fillShell: "parça tıklanır",
};

/** Kullanıcı önizlemede vazgeçti: kalan işlemler de yapılmaz */
/** Keşfet araması: ekranla aynı süzgeç */
async function lookFor(a: Args): Promise<Query> {
  if (!explore().prefs.on) throw new Error("Keşfet modu kapalı. Kullanıcı Keşfet sekmesinden kendisi açmalı");
  await refresh();
  // ilk tarama sürüyorsa kısa süre beklenir
  for (let i = 0; i < 60 && explore().running && !explore().finished; i++) await new Promise((r) => setTimeout(r, 250));
  const sort = a.one<SortKey>("sort", SORTS, "modified");
  return {
    ...QUERY,
    text: a.has("search") ? a.text("search", 100) : "",
    types: a.has("type") ? [a.one("type", ["stl", "3mf", "step", "obj", "ply", "3bc", "off", "xyz"])] : [],
    sort,
    desc: !a.bool("oldest", sort === "name"),
    when: a.one("date", ["modified", "created", "accessed"], "modified"),
    days: a.has("days") ? a.num("days", 1, 36_500) : 0,
    list: a.one("list", ["all", "favorites", "opened"], "all"),
  };
}

/** Tam yol (kullanıcı adı içerir) ajana gitmez: ad, bulunduğu klasörün adı ve kimlik yeter */
const folderOf = (m: Model) => m.dir.split(/[\\/]/).filter(Boolean).pop();
const day = (ms: number) => (ms ? new Date(ms).toISOString().slice(0, 16) : undefined);
const brief = (m: Model) => JSON.stringify({ id: m.id, created: day(m.created), name: m.name, folder: folderOf(m), copies: copiesOf(m).length > 1 ? copiesOf(m).slice(1, 9).map((c) => ({ id: c.id, created: day(c.created), name: c.name === m.name ? undefined : c.name, folder: folderOf(c) })) : undefined, type: typeOf(m.ext), mb: round(m.size / 1048576), modified: m.modified ? new Date(m.modified).toISOString().slice(0, 10) : undefined });

export class Refused extends Error {}

/** İşlemi yapar; dönen: ajana ve kullanıcıya gösterilecek kısa sonuç. Hata: `Error` */
export async function perform(host: Host, action: Action, ask: boolean, t: T): Promise<Info> {
  const quiet = { note: "" };
  const a = new Args(action);
  const name = action.do;
  if (name === "open") return host.open().then(() => quiet);
  if (name === "findModels") {
    const l = find(await lookFor(a));
    return { note: fmt(t.asFoundModels, { n: l.length }), data: l.length ? `${l.slice(0, 25).map(brief).join(" ")}${l.length > 25 ? ` … toplam ${l.length}` : ""}` : "Uyan dosya yok" };
  }
  if (name === "explore") {
    host.explore(await lookFor(a));
    return quiet;
  }
  if (name === "about") {
    host.about();
    return quiet;
  }
  if (name === "openModel" || name === "sliceFile" || name === "revealFile" || name === "deleteFile") {
    const id = a.text("id", 40);
    const m = explore().items.find((x) => x.id === id);
    if (!m) throw new Error("Bu kimlikte dosya yok; önce findModels ile ara");
    if (name === "revealFile") return api.exploreReveal(m.path).then(() => ({ note: m.name }));
    if (name === "sliceFile") return api.sendToSlicer(undefined, m.path).then((r) => ({ note: `${m.name} → ${r.slicer}` }));
    if (name === "deleteFile") {
      // önizleme onayı kapalı olsa da her dosya ayrı sorulur
      if (!(await host.sure(t.exDelete, m.path, t.exDeleteNote))) throw new Error("Kullanıcı silmekten vazgeçti");
      await deleteFile(m);
      return { note: fmt(t.exDeleted, { d: m.name }) };
    }
    if (!(await host.openPath(m.path, a.bool("add", false)))) throw new Error("Dosya açılmadı");
    return { note: m.name };
  }
  const s = host.state();
  if (!s.stats) throw new Error("Açık model yok");
  const n = s.objects.length;
  let target = s.selected;
  if (action.model !== undefined) {
    target = action.model === null ? null : a.num("model", 1, n) - 1;
    if (target !== null && !Number.isInteger(target)) throw new Error("model: tam sayı olmalı");
  }
  switch (name) {
    case "select":
      host.select(target);
      return quiet;
    case "view":
      host.view()?.setView(a.one<ViewName>("side", [...SIDES, "iso"], "iso"));
      return quiet;
    case "undo":
    case "redo":
      return host.undoRedo(name === "redo").then(() => quiet);
    case "layer": {
      const id = a.num("id", 0, Number.MAX_SAFE_INTEGER);
      if (!s.layers.some((l) => l.id === id)) throw new Error("Bu numarada katman yok");
      if (a.bool("delete", false) && !(await host.sure(t.layerDelete, layerName(s.layers.find((l) => l.id === id)!, t)))) throw new Error("Kullanıcı silmekten vazgeçti");
      return host.layer(id, a.bool("delete", false) ? null : a.bool("on", true)).then(() => quiet);
    }
    case "hide":
    case "show": {
      const list = target === null ? s.objects.map((_, i) => i) : [target];
      list.forEach((i) => host.hide(i, name === "hide"));
      return quiet;
    }
    case "tool":
      host.tool(a.one("id", tools()));
      return quiet;
    case "save":
      return host.save().then(() => quiet);
    case "slicer":
      return { note: await host.slicer() };
  }
  const make = has(COMMANDS, name) ? COMMANDS[name] : null;
  const query = has(QUERIES, name) ? QUERIES[name] : null;
  if (!make && !query) throw new Error(`"${name}" adında işlem yok`);
  const view = host.view();
  if (!view) throw new Error("Görüntü hazır değil");
  const stats = target !== null ? s.objects[target].stats : s.stats;
  const c = { host, a, t, target, stats, view };
  if (!make) return query!(c);
  const op = await make(c);
  if (op.op === "removeObject" && target !== null && !(await host.sure(t.removeModel, s.objects[target].name))) throw new Error("Kullanıcı silmekten vazgeçti");
  const done = await host.apply(op, target, ask);
  if (done === null) throw new Refused(t.asRefused);
  return { note: done };
}

/** İşlemin kullanıcıya görünen adı */
export function actionName(action: Action, t: T): string {
  const own: Record<string, string> = {
    layFlat: t.toolLayFlat, place: t.toolCenter, resize: t.toolScale, remove: t.removeModel, split: t.toolSplit, merge: t.toolMerge,
    removeSmallShells: t.toolRemoveShells, healDefects: t.toolDefects, fixNormals: t.toolFlipNormals, addShape: t.toolShape, color: t.toolFillColor, resizeHole: t.toolResizeRound, setDistance: t.toolResizeRound, holes: t.asHoles, findModels: t.asFindModels, openModel: t.open, revealFile: t.exReveal, sliceFile: t.openInSlicer, about: t.about, deleteFile: t.exDelete, explore: t.explore, check: t.toolPrintCheck, joinFaces: t.toolJoin, drawing: t.toolSvg,
    select: t.toolSelect, view: t.asView, undo: t.undo, redo: t.redo, layer: t.layers, tool: t.asTool, open: t.open, save: t.saveAs, slicer: t.sendToSlicer,
  };
  if (has(own, action.do)) return own[action.do];
  const tool = RIBBON.flatMap((x) => x.groups.flatMap((g) => g.tools)).find((x) => x.id === action.do);
  return tool ? t[tool.key] : action.do;
}
