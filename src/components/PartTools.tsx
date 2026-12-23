import { useEffect, useMemo, useRef, useState } from "react";
import { Plus } from "lucide-react";
import * as THREE from "three";
import { dictionaries, fmt, useT, type T } from "../lib/i18n";
import { useCentre } from "../lib/centre";
import { fontList, partMesh, type EditOp, type GlyphLines, type Part, type PartMode, type PartPlace, type ShapeKind, type Vec3 } from "../lib/api";
import { layout, loadFont } from "../lib/text";
import { MOTIFS } from "../lib/motifs";
import { drawSvg, MAX_SVG, savedSvgs, saveSvgs, type UserSvg } from "../lib/patterns";
import { trace } from "../lib/trace";
import type { Hit } from "../lib/scene";
import { hexToRgba } from "../lib/tools";
import { Apply, Check, Field, Hint, Num, Picks, Seg, SELECT, SmallBtn, SvgThumb, useLatest } from "./controls";
import type { ToolProps } from "./OptionsPanel";
import { Swatches } from "./Toolbox";

/** Modele parça ekleme: hazır şekil ve yazı; ayrı model, pozitif (eklenir) ya da negatif (oyulur) */

export const SHAPES: { v: ShapeKind; key: keyof T & `sh${string}`; dims: [keyof T & `sh${string}`, number][] }[] = [
  { v: "box", key: "shBox", dims: [["shW", 0], ["shD", 1], ["shH", 2]] },
  { v: "cylinder", key: "shCylinder", dims: [["shDia", 0], ["shH", 2]] },
  { v: "sphere", key: "shSphere", dims: [["shDia", 0]] },
  { v: "cone", key: "shCone", dims: [["shDia", 0], ["shTop", 1], ["shH", 2]] },
  { v: "torus", key: "shTorus", dims: [["shDia", 0], ["shThick", 1]] },
  { v: "wedge", key: "shWedge", dims: [["shW", 0], ["shD", 1], ["shH", 2]] },
];

const SIZES: Record<ShapeKind, Vec3> = { box: [20, 20, 20], cylinder: [20, 0, 20], cone: [20, 0, 20], sphere: [20, 0, 0], torus: [30, 6, 0], wedge: [20, 20, 10] };

/** Son ayarlar: araç kapanıp açılınca kalır */
const last = {
  kind: "box" as ShapeKind,
  size: SIZES,
  sides: 64,
  textMode: "add" as PartMode,
  text: { value: "ByTEK-3D", size: 10, thick: 2, spacing: 0 },
  font: null as string | null,
  /** tek parça çizim; `solid`: iç ayrıntı yok, yalnız dış biçim */
  art: { name: "", svg: "", size: 30, thick: 2, solid: false },
  /** yüzeyin biçimini alsın */
  wrapText: true,
  wrapShape: false,
};
let opened = 0;

/** Sağ tık menüsünden: paneli bu şekil ya da yazı ayarıyla baştan açar */
export function choosePart(kind: ShapeKind | "text" | "svg", mode: PartMode) {
  opened++;
  if (kind === "text" || kind === "svg") last.textMode = mode;
  else last.kind = kind;
}
export const partKey = () => opened;

/** Parçanın bir yeri */
interface Pin {
  at: Hit;
  sink: number | null;
  turn: Vec3;
  move: [number, number];
}

/** Parçanın yüzeydeki durumu */
interface Spot {
  at: Hit | null;
  /** null: ayrı modelde yüzeyde durur, eklenen ve oyulan parçanın yarısı gömülür */
  sink: number | null;
  /** X, Y, Z açıları (°) */
  turn: Vec3;
  move: [number, number];
  paint: string | null;
  /** aynı parçanın öteki yerleri */
  pins?: Pin[];
}

/** Eklenmiş parçaların ayarları (katman numarasıyla): yeniden açılıp değiştirilebilsin */
interface Saved {
  tool: string;
  last: typeof last;
  mode: PartMode;
  spot: Spot;
  sphere: { center: Vec3; radius: number } | null;
}
const saved = new Map<number, Saved>();
let pending: Saved | null = null;
/** düzenlenen parçanın ilk durumu */
let resumed: Saved | null = null;

/** Son uygulanan parçayı katmanına bağlar */
export function rememberPart(layer: number) {
  if (pending) saved.set(layer, pending);
}
export const forgetPart = (layer: number) => saved.delete(layer);

/** Proje dosyası için: noktalar düz diziye çevrilir */
const flatHit = (h: Hit) => ({ face: h.face, point: h.point.toArray(), normal: h.normal.toArray() });
const fullHit = (h: ReturnType<typeof flatHit>): Hit => ({ face: h.face, point: new THREE.Vector3(...h.point), normal: new THREE.Vector3(...h.normal) });
export const dumpParts = () => Object.fromEntries([...saved].map(([id, s]) => [id, { ...s, spot: { ...s.spot, at: s.spot.at && flatHit(s.spot.at), pins: s.spot.pins?.map((p) => ({ ...p, at: flatHit(p.at) })) } }]));
export function loadParts(x: unknown) {
  saved.clear();
  resumed = pending = null;
  for (const [id, s] of Object.entries((x ?? {}) as ReturnType<typeof dumpParts>)) {
    saved.set(+id, { ...s, spot: { ...s.spot, at: s.spot.at && fullHit(s.spot.at), pins: s.spot.pins?.map((p) => ({ ...p, at: fullHit(p.at) })) } });
  }
}
export const canEditPart = (layer: number) => saved.has(layer);
/** Panel bu parçanın ayarlarıyla açılır. Dönen: açılacak araç */
export function resumePart(layer: number): string | null {
  const s = saved.get(layer);
  if (!s) return null;
  Object.assign(last, structuredClone({ ...s.last, art: s.last.art ?? last.art }));
  last.textMode = s.mode;
  resumed = s;
  opened++;
  return s.tool;
}
export const endResume = () => (resumed = null);
/** Noktadaki parçanın katmanı */
export function partAt(p: THREE.Vector3, layers: number[]): number | null {
  let best: number | null = null;
  let near = Infinity;
  for (const id of layers) {
    const s = saved.get(id)?.sphere;
    if (!s) continue;
    const d = p.distanceTo(new THREE.Vector3(...s.center));
    if (d <= s.radius * 1.05 && d / s.radius < near) [near, best] = [d / s.radius, id];
  }
  return best;
}

const fontFrom = (list: string[], f: string) => (list.includes(f) ? f : ["Arial Bold", "Arial", "Helvetica", "DejaVu Sans Bold", "DejaVu Sans"].find((x) => list.includes(x)) ?? list[0] ?? "");

/** Asistanın eklediği parça */
export interface PartSpec {
  kind: ShapeKind | "text" | "drawing";
  /** yazı ya da çizimin adı (hazır çizim kimliği, `svg:<ad>`) */
  value: string;
  font: string | null;
  /** yazıda: harf boyu, harf arası, kalınlık */
  size: Vec3;
  sides: number;
  mode: PartMode;
  at: Hit | null;
  sink: number | null;
  turn: Vec3;
  wrap: boolean;
  color: string | null;
  /** aynı parçanın öteki yerleri */
  more?: { at: Hit; sink: number | null; wrap: boolean }[];
}

/** Panel kullanılmadan aynı işlemi kurar; katmanı sonradan panelde açılabilsin diye ayarları da bırakır */
export async function partPlan(p: PartSpec, t: T): Promise<EditOp> {
  const keep: typeof last = structuredClone(last);
  let part: Part;
  let wide: number;
  if (p.kind === "text") {
    const [size, spacing, thick] = p.size;
    const list = await fontList();
    if (p.font && !list.includes(p.font)) throw new Error(`font: "${p.font}" kurulu değil. Örnekler: ${list.slice(0, 40).join(", ")}`);
    keep.font = p.font ?? fontFrom(list, localStorage.getItem("textFont") ?? "");
    keep.text = { value: p.value, size, thick, spacing };
    keep.textMode = p.mode;
    keep.wrapText = p.wrap;
    const r = layout(await loadFont(keep.font), p.value, { size, spacing });
    if (!r.glyphs.length || r.missing) throw new Error(fmt(t.textMissing, { c: r.missing || p.value }));
    part = { shape: null, glyphs: r.glyphs, size: [0, 0, thick], sides: 0, name: p.value.trim().split("\n")[0].slice(0, 24) };
    wide = 2 * Math.max(...r.glyphs.flat(2).map(([x, y]) => Math.hypot(x, y)));
  } else if (p.kind === "drawing") {
    const [size, , thick] = p.size;
    const own = p.value.startsWith("svg:") ? savedSvgs().find((x) => `svg:${x.name}` === p.value) : undefined;
    const motif = MOTIFS.find((x) => x.id === p.value);
    const art = own ?? (motif && { name: motif.name[t === dictionaries.en ? 1 : 0], svg: motif.svg });
    if (!art) throw new Error(`drawing: "${p.value}" adında çizim yok`);
    const lines = trace(await drawSvg(art.svg, { px: 900, flat: true }), size, false);
    if (!lines.length) throw new Error(t.texBadSvg);
    keep.art = { ...keep.art, name: art.name, svg: art.svg, size, thick, solid: false };
    keep.textMode = p.mode;
    keep.wrapText = p.wrap;
    part = { shape: null, drawing: true, glyphs: [lines], size: [0, 0, thick], sides: 0, name: art.name.slice(0, 24) };
    wide = size * 1.5;
  } else {
    const cur = SHAPES.find((k) => k.v === p.kind)!;
    if (cur.dims.some(([, i]) => !(p.size[i] > 0) && !(p.kind === "cone" && i === 1))) throw new Error("size: ölçüler sıfırdan büyük olmalı");
    keep.kind = p.kind;
    keep.size = { ...keep.size, [p.kind]: p.size };
    keep.sides = p.sides;
    keep.wrapShape = p.wrap;
    part = { shape: p.kind, size: p.size, sides: p.sides, name: t[cur.key] };
    wide = Math.max(...p.size);
  }
  const depth = p.sink ?? (p.mode === "new" ? 0 : +(heightOf(part) / 2).toFixed(2));
  const put = (h: Hit, wrap: boolean, sink: number) => placeOn(h.point, p.mode === "new" && !wrap ? Z : h.normal, p.turn, [0, 0], sink, wrap);
  const place = p.at ? put(p.at, p.wrap, depth) : undefined;
  const more = p.more?.map((s) => ({ place: put(s.at, s.wrap, s.sink ?? depth), wrap: s.wrap }));
  const paint = p.mode === "cut" ? null : p.color;
  pending = {
    tool: p.kind === "text" ? "text" : p.kind === "drawing" ? "svgPart" : p.mode === "new" ? "shape" : p.mode === "add" ? "partAdd" : "partCut",
    mode: p.mode,
    last: keep,
    spot: { at: p.at, sink: p.sink, turn: p.turn, move: [0, 0], paint, pins: p.more?.map((s) => ({ at: s.at, sink: s.sink, turn: p.turn, move: [0, 0] })) },
    sphere: place ? { center: place.base, radius: Math.max(wide / 2, heightOf(part)) } : null,
  };
  return { op: "addShape", ...part, mode: p.mode, wrap: p.wrap, color: paint ? hexToRgba(paint) : undefined, place, ...(more?.length && { more }) };
}

const Z = new THREE.Vector3(0, 0, 1);

/** Yüzeydeki eksen takımı: z dışarı; yan yüzde y yukarı bakar */
function frameOn(normal: THREE.Vector3): THREE.Matrix4 {
  const n = normal.clone().normalize();
  const m = new THREE.Matrix4();
  if (Math.abs(n.z) > 0.9) return m.makeRotationFromQuaternion(new THREE.Quaternion().setFromUnitVectors(Z, n));
  const x = new THREE.Vector3().crossVectors(Z, n).normalize();
  return m.makeBasis(x, new THREE.Vector3().crossVectors(n, x), n);
}

const DEG = Math.PI / 180;
const turned = ([x, y, z]: Vec3) => new THREE.Matrix4().makeRotationFromEuler(new THREE.Euler(x * DEG, y * DEG, z * DEG, "ZYX"));
// three sütun sırasıyla tutar
const rows = ({ elements: e }: THREE.Matrix4) => [0, 1, 2].map((r) => [e[r], e[r + 4], e[r + 8]]) as PartPlace["rot"];

/** Parçanın yeri. `move` yüzey boyunca kaydırma, `sink` gömme (mm); `wrap` ise eğim sarmadan önce uygulanır */
function placeOn(point: THREE.Vector3, normal: THREE.Vector3, turn: Vec3, move: [number, number], sink: number, wrap: boolean): PartPlace {
  const m = frameOn(normal);
  const base = point.clone().add(new THREE.Vector3(move[0], move[1], -sink).applyMatrix4(m));
  const at = { point: point.toArray(), base: base.toArray() };
  if (!wrap) return { ...at, rot: rows(m.multiply(turned(turn))) };
  return { ...at, rot: rows(m.multiply(turned([0, 0, turn[2]]))), turn: rows(turned([turn[0], turn[1], 0])) };
}

/** Yerinde gelen önizleme */
const HERE: PartPlace = { point: [0, 0, 0], base: [0, 0, 0], rot: [[1, 0, 0], [0, 1, 0], [0, 0, 1]] };

const heightOf = (p: Part) => (p.shape === "sphere" ? p.size[0] : p.shape === "torus" ? p.size[1] : p.size[2]);

/** Yerleştirme, önizleme ve uygulama: şekil ve yazı ortak kullanır. `part` null ise henüz hazır değil */
function usePlacing({ stats, busy, run, view, toolHit, color, setColor }: ToolProps, part: Part | null, mode: PartMode, tool: string) {
  const t = useT();
  const [from] = useState(resumed);
  const [at, setAt] = useState<Hit | null>(from ? from.spot.at : toolHit);
  /** seçilmiş öteki yerler; `many` açıkken yeni tıklama öncekini buraya bırakır */
  const [pins, setPins] = useState<Pin[]>(from?.spot.pins ?? []);
  const [many, setMany] = useState(pins.length > 0);
  const [sink, setSink] = useState(from?.spot.sink ?? null);
  const [turn, setTurn] = useState<Vec3>(from?.spot.turn ?? [0, 0, 0]);
  const [move, setMove] = useState<[number, number]>(from?.spot.move ?? [0, 0]);
  const [paint, setPaint] = useState(!!from?.spot.paint);
  const flat = tool === "text" || tool === "svgPart";
  const key = flat ? "wrapText" : "wrapShape";
  const [wrap, setWrap] = useState(last[key]);
  last[key] = wrap;
  const [centre, setCentre] = useCentre();
  /** deliğin ağzında yüzey yoktur: parça orada düz durur */
  const onto = (h: Hit) => wrap && !h.centre?.open;
  const [handle, setHandle] = useState<"move" | "rotate">("move");
  /** sürükleme bitti: tutamaç yeni yerine konur */
  const [settle, setSettle] = useState(0);
  const [error, setError] = useState("");
  const [ready, setReady] = useState(false);
  useEffect(() => {
    if (from?.spot.paint) setColor(from.spot.paint);
  }, []);
  const half = mode === "new" || !part ? 0 : +(heightOf(part) / 2).toFixed(2);
  const depth = sink ?? half;
  // ayrı model yüzeye oturmuyorsa dik durur
  const up = (h: Hit) => (mode === "new" && !wrap && !h.centre?.open ? Z : h.normal);
  const placeAt = (h: Hit) => placeOn(h.point, up(h), turn, move, depth, onto(h));
  const placePin = (p: Pin) => placeOn(p.at.point, up(p.at), p.turn, p.move, p.sink ?? half, onto(p.at));
  const pin = (h: Hit): Pin => ({ at: h, sink, turn, move });
  const tint = paint && mode !== "cut" ? color : mode === "cut" ? "#e5534b" : "#1fa463";

  // model değişti: tıklanan yer artık geçerli olmayabilir
  const seen = useRef(stats);
  useEffect(() => {
    if (seen.current !== stats) {
      setAt(null);
      setPins([]);
    }
    seen.current = stats;
  }, [stats]);

  // yüzeye oturan parça her yerde baştan hesaplanır: hep yalnız son istenen yer, sırayla
  const queue = useRef<{ busy: boolean; next: Part | null; seq: number }>({ busy: false, next: null, seq: 0 });
  const ask = useRef(async (p: Part, color: string) => {
    const q = queue.current;
    q.next = p;
    if (q.busy) return;
    q.busy = true;
    while (q.next) {
      const now: Part = q.next;
      const seq = q.seq;
      q.next = null;
      try {
        const tris = await partMesh(now);
        if (seq !== q.seq) continue;
        view()?.setGhost(tris);
        view()?.placeGhost(now.wrap ? HERE : (now.place ?? HERE), color);
        setError("");
      } catch (e) {
        if (seq === q.seq && !q.next) {
          view()?.placeGhost(null, color);
          setError(String(e));
        }
      }
    }
    q.busy = false;
  });
  const show = (h: Hit | null) => {
    if (!h || !part) {
      queue.current.seq++;
      queue.current.next = null;
      view()?.placeGhost(null, tint);
    } else if (wrap) ask.current({ ...part, wrap: onto(h), place: placeAt(h) }, tint);
    else view()?.placeGhost(placeAt(h), tint);
  };
  const latest = useLatest({ show, at, move, depth, turn, up, wrap });

  // düz parçada gövde yalnız şekil değişince hesaplanır; yer değişince önizleme yalnız taşınır
  useEffect(() => {
    setReady(false);
    queue.current.seq++;
    view()?.setGhost(null);
    if (!part) return;
    if (wrap) return setReady(true);
    let live = true;
    const id = window.setTimeout(async () => {
      try {
        const tris = await partMesh(part);
        if (!live) return;
        view()?.setGhost(tris);
        latest.current.show(latest.current.at);
        setError("");
        setReady(true);
      } catch (e) {
        if (!live) return;
        setError(String(e));
      }
    }, 60);
    return () => {
      live = false;
      window.clearTimeout(id);
    };
  }, [part, wrap, view, latest]);
  useEffect(
    () => () => {
      queue.current.seq++;
      queue.current.next = null;
      view()?.setPartGizmo(null);
      view()?.setGhost(null);
      view()?.placeGhost(null, "#ffffff");
    },
    [view]
  );
  useEffect(() => show(at), [at, part, wrap, mode, turn, move, depth, tint, view]);
  const made = useRef(new Map<Pin, { key: unknown[]; tris: Float32Array; place: PartPlace }>());
  const pickRef = useLatest((h: Hit) => {
    setMove([0, 0]);
    if (!many) return setAt(h);
    // seçilmiş yere yeniden tıklamak onu kaldırır
    const r = part ? Math.max(1, Math.min(...(part.shape ? part.size.filter((x) => x > 0) : [part.size[2] * 2])) / 2) : 1;
    const near = (x: Hit) => x.point.distanceTo(h.point) < r;
    if (at && near(at)) return setAt(null);
    if (pins.some((p) => near(p.at))) return setPins(pins.filter((p) => !near(p.at)));
    if (at) {
      const p = pin(at);
      // fareyle gelen kopya hazır: yeniden hesaplanana kadar boşluk olmasın
      const tris = !queue.current.busy && view()?.ghostTris();
      if (tris) made.current.set(p, { key: [part, wrap, mode], tris, place: onto(at) ? HERE : placePin(p) });
      setPins([...pins, p]);
    }
    setAt(h);
  });
  useEffect(() => {
    // yer seçilene kadar parça fareyi izler; sonra tıklanan yere taşınır
    view()?.setInteraction({
      kind: "pick",
      centre: centre ? "in" : undefined,
      onHover: at ? undefined : (h) => latest.current.show(h),
      onPick: (h) => pickRef.current(h),
    });
    return () => view()?.setInteraction(null);
  }, [!at, centre, view, latest, pickRef]);

  // öteki yerlerdeki kopyalar; yüzeye oturan parça her yerde ayrı hesaplanır
  useEffect(() => {
    if (!part || !pins.length) return view()?.setPins([]);
    let live = true;
    const id = window.setTimeout(async () => {
      const key = [part, wrap, mode];
      let shared: Float32Array | undefined;
      try {
        for (const p of pins) {
          if (made.current.get(p)?.key.every((x, i) => x === key[i])) continue;
          const place = placePin(p);
          const bent = onto(p.at);
          const tris = bent ? await partMesh({ ...part, wrap: true, place }) : (shared ??= await partMesh(part));
          if (!live) return;
          made.current.set(p, { key, tris, place: bent ? HERE : place });
        }
        view()?.setPins(pins.map((p) => made.current.get(p)!), tint);
      } catch (e) {
        if (live) setError(String(e));
      }
    }, 60);
    return () => {
      live = false;
      window.clearTimeout(id);
    };
  }, [pins, part, wrap, mode, tint, view]);
  useEffect(() => () => view()?.setPins([]), [view]);

  // parçanın kendi okları: x ve y yüzey boyunca, z içeri dışarı
  const drag = useRef<{ at: Hit; move: [number, number]; sink: number; turn: Vec3; base: THREE.Vector3; frame: THREE.Matrix4 } | null>(null);
  useEffect(() => {
    const v = view();
    if (!v) return;
    if (!at || !part || busy) return v.setPartGizmo(null);
    const begin = () => {
      const { at, move, depth, turn, up } = latest.current;
      const frame = frameOn(up(at!));
      return (drag.current ??= { at: at!, move, sink: depth, turn, frame, base: at!.point.clone().add(new THREE.Vector3(...move, 0).applyMatrix4(frame)) });
    };
    const end = (done: boolean) => {
      if (!done) return;
      drag.current = null;
      setSettle((n) => n + 1);
    };
    const f = frameOn(up(at));
    v.setPartGizmo({
      kind: handle,
      at: at.point.clone().add(new THREE.Vector3(...move, -depth).applyMatrix4(f)),
      axes: new THREE.Quaternion().setFromRotationMatrix(f),
      onMove: ([x, y, z], done) => {
        const d = begin();
        if (Math.abs(x) + Math.abs(y) > 1e-4) {
          if (latest.current.wrap && !d.at.centre?.open) {
            // yüzey boyunca kayar: eğri yüzeyde parça ve eksenleri yüzeyle döner
            const h = v.surfaceNear(d.base.clone().add(new THREE.Vector3(x, y, 0).applyMatrix4(d.frame)), new THREE.Vector3(0, 0, 1).applyMatrix4(d.frame));
            if (h) {
              setAt(h);
              setMove([0, 0]);
            }
          } else setMove([+(d.move[0] + x).toFixed(3), +(d.move[1] + y).toFixed(3)]);
        }
        if (Math.abs(z) > 1e-4) setSink(+(d.sink - z).toFixed(3));
        end(done);
      },
      onTurn: (q, done) => {
        const d = begin();
        const e = new THREE.Euler().setFromRotationMatrix(new THREE.Matrix4().makeRotationFromQuaternion(q).multiply(turned(d.turn)), "ZYX");
        setTurn([e.x, e.y, e.z].map((r) => +(r / DEG).toFixed(2)) as Vec3);
        end(done);
      },
      onSlide: (h) => {
        setAt(h);
        setMove([0, 0]);
      },
    });
  }, [at, !!part, busy, mode, wrap, handle, move, depth, settle, view, latest]);

  const spots = at ? [...pins, pin(at)] : pins;
  const blocked = busy || !ready || !part || (mode !== "new" && !spots.length);
  const go = async () => {
    if (blocked) return;
    const sphere = view()?.ghostSphere() ?? null;
    pending = { tool, mode, last: structuredClone(last), spot: { at, sink, turn, move, paint: paint && mode !== "cut" ? color : null, pins }, sphere };
    const [first, ...more] = spots.map((p) => ({ place: placePin(p), wrap: onto(p.at) }));
    if (await run({ op: "addShape", ...part, mode, color: paint && mode !== "cut" ? hexToRgba(color) : undefined, ...(spots.length ? first : { wrap: false }), ...(more.length && { more }) })) {
      setAt(null);
      setPins([]);
    }
  };
  const goRef = useLatest(go);
  useEffect(() => {
    const key = (e: KeyboardEvent) => {
      const el = e.target;
      if (e.key === "Enter" && !(el instanceof HTMLButtonElement || el instanceof HTMLTextAreaElement || el instanceof HTMLSelectElement)) goRef.current();
    };
    window.addEventListener("keydown", key);
    return () => window.removeEventListener("keydown", key);
  }, [goRef]);

  return (
    <>
      <Check label={t.partWrap} value={wrap} onChange={setWrap} def={flat} />
      <Check label={t.centreOn} value={centre} onChange={setCentre} def={true} />
      <div className="flex w-full items-center gap-2">
        <Check
          label={t.partMany}
          value={many}
          def={false}
          onChange={(v) => {
            setMany(v);
            if (!v) setPins([]);
          }}
        />
        <Picks
          short
          n={spots.length}
          last={() => (at ? setAt(null) : setPins(pins.slice(0, -1)))}
          none={() => {
            setAt(null);
            setPins([]);
          }}
        />
      </div>
      {at && (
        <div className="flex w-full items-center justify-between gap-2">
          <Seg
            value={handle}
            options={[
              { v: "move", label: t.toolMove },
              { v: "rotate", label: t.toolRotate },
            ]}
            onChange={setHandle}
          />
          <SmallBtn onClick={() => setAt(null)}>{t.partRelease}</SmallBtn>
        </div>
      )}
      <Field label={t.partSink}>
        <Num label={t.partSink} value={depth} def={mode === "new" || !part ? 0 : +(heightOf(part) / 2).toFixed(2)} step={0.5} onChange={setSink} />
      </Field>
      <Field label={t.partSpin}>
        <Num label={t.partSpin} value={turn[2]} def={0} step={15} onChange={(z) => setTurn([turn[0], turn[1], z])} />
        <SmallBtn onClick={() => setTurn([turn[0], turn[1], turn[2] >= 180 ? turn[2] - 270 : turn[2] + 90])}>+90°</SmallBtn>
      </Field>
      {at && (handle === "rotate" || turn[0] !== 0 || turn[1] !== 0) && (
        <Field label={t.partTilt}>
          <Num label={`${t.partTilt} X`} value={turn[0]} def={0} step={5} onChange={(x) => setTurn([x, turn[1], turn[2]])} />
          <Num label={`${t.partTilt} Y`} value={turn[1]} def={0} step={5} onChange={(y) => setTurn([turn[0], y, turn[2]])} />
        </Field>
      )}
      {at && (
        <Field label={t.partShift}>
          <Num label={`${t.partShift} X`} value={move[0]} def={0} step={0.5} onChange={(v) => setMove([v, move[1]])} />
          <Num label={`${t.partShift} Y`} value={move[1]} def={0} step={0.5} onChange={(v) => setMove([move[0], v])} />
        </Field>
      )}
      {mode !== "cut" && (
        <Check label={t.partPaint} value={paint} onChange={setPaint} def={false} />
      )}
      {paint && mode !== "cut" && <Swatches value={color} onChange={setColor} />}
      {error && <span className="text-[12px] text-bad">{error}</span>}
      <Apply label={from ? t.partSave : mode === "add" ? t.partDoAdd : mode === "cut" ? t.partDoCut : at ? t.partDoPlace : t.shAdd} disabled={blocked} onClick={go} />
      <Hint>{many ? t.hintPartMany : at ? t.hintPartPlaced : mode === "new" ? t.hintShape : t.hintPart}</Hint>
    </>
  );
}

const useModes = () => {
  const t = useT();
  return [
    { v: "add" as PartMode, label: t.partAdd },
    { v: "cut" as PartMode, label: t.partCut },
    { v: "new" as PartMode, label: t.partNew },
  ];
};

/** Hazır şekil (küp, silindir, küre, koni, halka, rampa) */
export function Shape({ first, ...p }: ToolProps & { first: PartMode }) {
  const t = useT();
  const [mode, setMode] = useState(resumed?.mode ?? first);
  const [kind, setKind] = useState(last.kind);
  const [size, setSize] = useState(last.size);
  const [sides, setSides] = useState(last.sides);
  Object.assign(last, { kind, size, sides });
  const cur = SHAPES.find((k) => k.v === kind)!;
  const name = t[cur.key];
  const part = useMemo<Part>(() => ({ shape: kind, size: size[kind], sides, name }), [kind, size, sides, name]);
  const placing = usePlacing(p, part, mode, first === "new" ? "shape" : first === "add" ? "partAdd" : "partCut");
  return (
    <>
      <Seg value={mode} def={first} options={useModes()} onChange={setMode} />
      <Seg value={kind} def="box" options={SHAPES.map((x) => ({ v: x.v, label: t[x.key] }))} onChange={setKind} />
      {cur.dims.map(([label, i]) => (
        <Field key={label} label={`${t[label]} (mm)`}>
          <Num label={t[label]} value={size[kind][i]} def={SIZES[kind][i]} onChange={(v) => setSize({ ...size, [kind]: size[kind].map((o, k) => (k === i ? Math.max(0, v) : o)) as Vec3 })} />
        </Field>
      ))}
      {!["box", "wedge"].includes(kind) && (
        <Field label={t.shSides}>
          <Num label={t.shSides} value={sides} def={64} onChange={(v) => setSides(Math.round(Math.min(512, Math.max(3, v))))} />
        </Field>
      )}
      {placing}
    </>
  );
}

/** Kurulu yazı tipiyle kabartma ya da oyma yazı */
export function TextPart(p: ToolProps) {
  const t = useT();
  const [mode, setMode] = useState(last.textMode);
  const [fonts, setFonts] = useState<string[] | null>(null);
  const [font, setFont] = useState(() => (resumed && last.font) || (localStorage.getItem("textFont") ?? ""));
  const [s, setS] = useState(last.text);
  const [glyphs, setGlyphs] = useState<GlyphLines[] | null>(null);
  const [note, setNote] = useState("");
  last.textMode = mode;
  last.text = s;
  last.font = font;
  const set = (x: Partial<typeof s>) => setS((o) => ({ ...o, ...x }));
  const { value, size, thick, spacing } = s;

  useEffect(() => {
    let live = true;
    fontList()
      .catch((): string[] => [])
      .then((list) => {
        if (!live) return;
        setFonts(list);
        setFont((f) => fontFrom(list, f));
      });
    return () => {
      live = false;
    };
  }, []);

  useEffect(() => {
    if (!fonts || !font) return;
    let live = true;
    loadFont(font)
      .then((f) => {
        if (!live) return;
        const r = layout(f, value, { size, spacing });
        setGlyphs(r.glyphs.length ? r.glyphs : null);
        setNote(r.missing ? fmt(t.textMissing, { c: r.missing }) : "");
      })
      .catch(() => {
        if (!live) return;
        setGlyphs(null);
        setNote(t.textBadFont);
      });
    return () => {
      live = false;
    };
  }, [fonts, font, value, size, spacing, t]);

  const name = value.trim().split("\n")[0].slice(0, 24) || t.toolText;
  const part = useMemo<Part | null>(() => glyphs && { shape: null, glyphs, size: [0, 0, thick], sides: 0, name }, [glyphs, thick, name]);
  const placing = usePlacing(p, part, mode, "text");
  return (
    <>
      <Seg value={mode} options={useModes()} onChange={setMode} />
      <textarea
        aria-label={t.toolText}
        value={value}
        rows={2}
        maxLength={200}
        spellCheck={false}
        onChange={(e) => set({ value: e.target.value })}
        className="w-full shrink-0 resize-y rounded border border-line bg-panel2 px-2 py-1 text-[13px] text-fg outline-none focus:border-accent"
      />
      <select
        aria-label={t.textFont}
        title={t.textFont}
        className={`${SELECT} w-full shrink-0`}
        value={font}
        disabled={!fonts?.length}
        onChange={(e) => {
          setFont(e.target.value);
          localStorage.setItem("textFont", e.target.value);
        }}
      >
        {!fonts?.length && <option value={font}>{fonts ? t.textNoFont : t.loading}</option>}
        {fonts?.map((f) => (
          <option key={f}>{f}</option>
        ))}
      </select>
      <Field label={t.textSize}>
        <Num label={t.textSize} value={size} def={10} onChange={(v) => set({ size: Math.min(500, Math.max(0.5, v)) })} />
      </Field>
      <Field label={`${t.shThick} (mm)`}>
        <Num label={t.shThick} value={thick} def={2} step={0.2} onChange={(v) => set({ thick: Math.max(0.1, v) })} />
      </Field>
      <Field label={t.textSpacing}>
        <Num label={t.textSpacing} value={spacing} def={0} step={0.1} onChange={(v) => set({ spacing: v })} />
      </Field>
      {note && <span className="text-[12px] text-warn">{note}</span>}
      {placing}
    </>
  );
}

/** SVG çizimini tekrarlamadan, yazı gibi istenen yere kabartır ya da oyar */
export function SvgPart(p: ToolProps) {
  const t = useT();
  const lang = t === dictionaries.en ? 1 : 0;
  const [mode, setMode] = useState(last.textMode);
  const [svgs, setSvgs] = useState<UserSvg[]>(savedSvgs);
  const [s, setS] = useState(() => (last.art.svg ? last.art : { ...last.art, name: MOTIFS[0].name[lang], svg: MOTIFS[0].svg }));
  const [glyphs, setGlyphs] = useState<GlyphLines[] | null>(null);
  const [note, setNote] = useState("");
  const file = useRef<HTMLInputElement>(null);
  last.textMode = mode;
  last.art = s;
  const set = (x: Partial<typeof s>) => setS((o) => ({ ...o, ...x }));
  const { name, svg, size, thick, solid } = s;
  useEffect(() => {
    let live = true;
    const id = window.setTimeout(
      () =>
        drawSvg(svg, { px: 900, flat: true })
          .then((tile) => {
            if (!live) return;
            const g = trace(tile, size, solid);
            setGlyphs(g.length ? [g] : null);
            setNote(g.length ? "" : t.texBadSvg);
          })
          .catch(() => {
            if (!live) return;
            setGlyphs(null);
            setNote(t.texBadSvg);
          }),
      60
    );
    return () => {
      live = false;
      window.clearTimeout(id);
    };
  }, [svg, size, solid, t]);
  const load = async (f: File | undefined) => {
    if (!f) return;
    try {
      const text = await f.text();
      if (text.length > MAX_SVG) return setNote(t.texBigSvg);
      await drawSvg(text);
      const name = f.name.replace(/\.svg$/i, "").slice(0, 40);
      const list = [...svgs.filter((x) => x.name !== name), { name, svg: text }];
      setSvgs(list);
      set({ name, svg: text });
      if (!saveSvgs(list)) setNote(t.texNoRoom);
    } catch {
      setNote(t.texBadSvg);
    }
  };
  const part = useMemo<Part | null>(() => glyphs && { shape: null, drawing: true, glyphs, size: [0, 0, thick], sides: 0, name: name.slice(0, 24) }, [glyphs, thick, name]);
  const placing = usePlacing(p, part, mode, "svgPart");
  const cell = (on: boolean) => `h-[46px] w-[46px] overflow-hidden rounded border-2 bg-panel2 p-1 ${on ? "border-accent" : "border-line hover:border-accent/60"}`;
  return (
    <>
      <Seg value={mode} options={useModes()} onChange={setMode} />
      <div className="flex max-h-[200px] w-full shrink-0 flex-wrap gap-1 overflow-y-auto">
        <button type="button" title={t.texAdd} aria-label={t.texAdd} onClick={() => file.current?.click()} className="flex h-[46px] w-[46px] flex-col items-center justify-center rounded border-2 border-dashed border-line text-[10.5px] text-muted hover:border-accent hover:text-fg">
          <Plus size={15} />
          SVG
        </button>
        {[...svgs].reverse().map((x) => (
          <button key={`o${x.name}`} type="button" title={x.name} aria-label={x.name} aria-pressed={x.svg === svg} onClick={() => set(x)} className={cell(x.svg === svg)}>
            <SvgThumb svg={x.svg} />
          </button>
        ))}
        {MOTIFS.map((x) => (
          <button key={x.id} type="button" title={x.name[lang]} aria-label={x.name[lang]} aria-pressed={x.svg === svg} onClick={() => set({ name: x.name[lang], svg: x.svg })} className={cell(x.svg === svg)}>
            <SvgThumb svg={x.svg} />
          </button>
        ))}
        <input
          ref={file}
          type="file"
          accept=".svg,image/svg+xml"
          className="hidden"
          onChange={(e) => {
            load(e.target.files?.[0]);
            e.target.value = "";
          }}
        />
      </div>
      <b className="text-[12px]">{name}</b>
      <Field label={`${t.shW} (mm)`}>
        <Num label={t.shW} value={size} def={30} onChange={(v) => set({ size: Math.min(500, Math.max(1, v)) })} />
      </Field>
      <Field label={`${t.shThick} (mm)`}>
        <Num label={t.shThick} value={thick} def={2} step={0.2} onChange={(v) => set({ thick: Math.max(0.1, v) })} />
      </Field>
      <Check label={t.svgSolid} value={solid} onChange={(v) => set({ solid: v })} def={false} />
      {note && <span className="text-[12px] text-warn">{note}</span>}
      {placing}
    </>
  );
}
