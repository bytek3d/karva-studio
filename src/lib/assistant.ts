import { plateOp, savedPlate } from "../components/PlatePanel";
import * as THREE from "three";
import guide from "./assistant-guide.md?raw";
import { sideFaces, type EditOp, type LayerInfo, type MeshStats, type ObjectInfo, type ShapeKind, type Vec3 } from "./api";
import { PRESETS, savedSvgs } from "./patterns";
import type { Hit, SceneView, ViewName } from "./scene";
import { hexToRgba, RIBBON } from "./tools";
import { toRanges } from "./topology";
import type { T } from "./i18n";
import { supportDefaults } from "./support";
import { partPlan } from "../components/PartTools";
import { THREAD_GAP, THREADS } from "./threads";
import { texturePlan } from "../components/TexturePanel";

/**
 * Yapay zekâ asistanı: ajan yalnız metin üretir, işlemleri burada denetlenip programın kendi komutlarına çevrilir.
 * Yeni işlem: `COMMANDS`'a ekle, `assistant-guide.md`de anlat.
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
  tool: (id: string) => void;
  open: () => Promise<void>;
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
        })),
        layers: s.layers.slice(-40).map((l) => ({ id: l.id, op: l.op, target: l.target, on: l.on, error: l.error ?? undefined })),
      }
    : "Açık model yok. Model gereken işlemler çalışmaz; gerekirse open ile dosya seçtir.";
  const talk = chat.slice(-30).map((m) => JSON.stringify({ [m.who === "user" ? "kullanici" : m.who === "agent" ? "sen" : "sonuc"]: m.text.slice(0, 4000), ...(m.who === "agent" && m.steps?.length ? { actions: m.steps.map((x) => x.action) } : {}) }));
  const head = guide.replace("{{PATTERNS}}", [...PRESETS.map((p) => `${p.id} (${t[p.key]})`), ...savedSvgs().map((x) => `svg:${x.name}`)].join(", ")).replace("{{TOOLS}}", tools().join(", "));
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

/** Dişli delik: `diameter` standart bir M ölçüsü olmalı */
function threadArgs(a: Args) {
  if (!a.bool("thread", false)) return {};
  const pitch = THREADS.find((x) => x[0] === a.num("diameter", 0.1, 1000))?.[1];
  if (!pitch) throw new Error(`diameter: dişli delikte şunlardan biri olmalı: ${THREADS.map((x) => x[0]).join(", ")}`);
  return { thread: { pitch, gap: a.num("allowance", 0, 2, THREAD_GAP) } };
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
  cut: (c) => {
    const i = AXES.indexOf(c.a.one("axis", AXES));
    single(c);
    const [lo, hi] = [c.stats.aabb.min[i], c.stats.aabb.max[i]];
    const at = c.a.num("at", -FAR, FAR);
    if (!(at > lo && at < hi)) throw new Error(`at: model bu eksende ${round(lo)} ile ${round(hi)} arasında`);
    return { op: "cut", normal: [0, 1, 2].map((k) => +(k === i)) as Vec3, offset: at, keep: c.a.one("keep", ["both", "below", "above"] as const, "both") };
  },
  drill: (c) => {
    const h = hitOn(c, c.a.one("side", SIDES));
    return { op: "drill", point: h.point.toArray(), normal: h.normal.toArray(), diameter: c.a.num("diameter", 0.1, 1000), depth: c.a.num("depth", 0, FAR, 0), sides: Math.round(c.a.num("sides", 0, 64, 0)), ...threadArgs(c.a) };
  },
  pushPull: (c) => ({ op: "pushPull", face: hitOn(c, c.a.one("side", SIDES)).face, distance: c.a.num("distance", -1000, 1000) }),
  deform: ({ a }) => {
    const kind = a.one("kind", ["twist", "bend", "taper"] as const);
    const [min, max] = kind === "twist" ? [-3600, 3600] : kind === "bend" ? [-360, 360] : [0.01, 10];
    return { op: "deform", kind, amount: a.num("amount", min, max), dir: a.num("dir", -360, 360, 0), axis: AXES.indexOf(a.one("axis", AXES, "z")) };
  },
  addShape: (c) => part(c, c.a.one("shape", ["box", "cylinder", "cone", "sphere", "torus", "wedge"] as const)),
  text: (c) => part(c, "text"),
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

function part(c: Ctx, kind: ShapeKind | "text"): Promise<EditOp> {
  const { a, t } = c;
  const text = kind === "text";
  const mode = a.one("mode", ["add", "cut", "new"] as const, text ? "add" : "new");
  let at: Hit | null = null;
  let up = false;
  if (a.has("at")) {
    at = { face: 0, point: new THREE.Vector3(...a.vec("at", -FAR, FAR)), normal: new THREE.Vector3(0, 0, 1) };
    up = true;
  } else if (a.has("side") || a.has("u") || a.has("v")) at = hitOn(c, a.one("side", SIDES, "front"));
  if (!at && mode !== "new") throw new Error("side ya da at gerekli");
  const size: Vec3 = text ? [a.num("size", 0.5, 500, 10), a.num("spacing", -50, 50, 0), a.num("thick", 0.1, 500, 2)] : a.vec("size", 0, 2000);
  return partPlan(
    {
      kind,
      value: text ? a.text("value", 200) : "",
      font: a.has("font") ? a.text("font", 100) : null,
      size,
      sides: Math.round(a.num("sides", 3, 512, 64)),
      mode,
      at,
      sink: a.has("sink") ? a.num("sink", -FAR, FAR) : up ? 0 : null,
      turn: a.vec("turn", -360, 360, [0, 0, 0]),
      wrap: !!at && !up && a.bool("wrap", text),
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

/** Kullanıcı önizlemede vazgeçti: kalan işlemler de yapılmaz */
export class Refused extends Error {}

/** İşlemi yapar; dönen: ajana ve kullanıcıya gösterilecek kısa sonuç. Hata: `Error` */
export async function perform(host: Host, action: Action, ask: boolean, t: T): Promise<string> {
  const a = new Args(action);
  const name = action.do;
  if (name === "open") return host.open().then(() => "");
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
      return "";
    case "view":
      host.view()?.setView(a.one<ViewName>("side", [...SIDES, "iso"], "iso"));
      return "";
    case "undo":
    case "redo":
      return host.undoRedo(name === "redo").then(() => "");
    case "layer": {
      const id = a.num("id", 0, Number.MAX_SAFE_INTEGER);
      if (!s.layers.some((l) => l.id === id)) throw new Error("Bu numarada katman yok");
      return host.layer(id, a.bool("delete", false) ? null : a.bool("on", true)).then(() => "");
    }
    case "tool":
      host.tool(a.one("id", tools()));
      return "";
    case "save":
      return host.save().then(() => "");
    case "slicer":
      return host.slicer();
  }
  const make = has(COMMANDS, name) ? COMMANDS[name] : null;
  if (!make) throw new Error(`"${name}" adında işlem yok`);
  const view = host.view();
  if (!view) throw new Error("Görüntü hazır değil");
  const stats = target !== null ? s.objects[target].stats : s.stats;
  const op = await make({ host, a, t, target, stats, view });
  const done = await host.apply(op, target, ask);
  if (done === null) throw new Refused(t.asRefused);
  return done;
}

/** İşlemin kullanıcıya görünen adı */
export function actionName(action: Action, t: T): string {
  const own: Record<string, string> = {
    layFlat: t.toolLayFlat, place: t.toolCenter, resize: t.toolScale, remove: t.removeModel, split: t.toolSplit, merge: t.toolMerge,
    removeSmallShells: t.toolRemoveShells, healDefects: t.toolDefects, fixNormals: t.toolFlipNormals, addShape: t.toolShape, color: t.toolFillColor,
    select: t.toolSelect, view: t.asView, undo: t.undo, redo: t.redo, layer: t.layers, tool: t.asTool, open: t.open, save: t.saveAs, slicer: t.sendToSlicer,
  };
  if (has(own, action.do)) return own[action.do];
  const tool = RIBBON.flatMap((x) => x.groups.flatMap((g) => g.tools)).find((x) => x.id === action.do);
  return tool ? t[tool.key] : action.do;
}
