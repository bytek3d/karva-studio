import { fmtInt } from "../lib/format";
import { useEffect, useMemo, useRef, useState } from "react";
import { Plus, Search, X } from "lucide-react";
import * as THREE from "three";
import { dictionaries, fmt, useT, type T } from "../lib/i18n";
import { MOTIFS } from "../lib/motifs";
import { blurred, drawPreset, drawSvg, type Flow, GROUPS, inverted, MAX_SVG, type Preset, PRESETS, quarterTurns, savedSvgs, saveSvgs, thumb, type Tile, type UserSvg } from "../lib/patterns";
import { sideFaces, type EditOp, type MeshStats, type PatternMap, type Vec3 } from "../lib/api";
import type { SceneView } from "../lib/scene";
import type { WrapTables } from "../lib/wrap";
import { hexToRgba } from "../lib/tools";
import { attach, resumedData } from "../lib/memo";
import { pending } from "../lib/pending";
import { toRanges } from "../lib/topology";
import { Apply, Check, dimsOf, EdgeAngle, Field, Hint, lastEdge, Num, Seg, Slider, SmallBtn, SvgThumb, Tabs, useBrushKeys, useReset } from "./controls";
import type { ToolProps } from "./OptionsPanel";
import { Swatches } from "./Toolbox";

const START = { size: 40, gap: 0, angle: 0, x: 0, y: 0, depth: 0.6, fill: 0.6, soft: 0.5, soften: 2, engrave: false, invert: false, stagger: false, keepEdges: true, skipBase: true, clean: true, paint: false, /** null: modele göre */ wrap: null as boolean | null, map: "box" as PatternMap["kind"], flow: "auto" as Flow };
/** Son ayarlar: araç kapanıp açılınca kalır */
let last = { id: "wood", ...START };

const SIDES = { front: [0, -1, 0], back: [0, 1, 0], left: [-1, 0, 0], right: [1, 0, 0], top: [0, 0, 1], bottom: [0, 0, -1] } satisfies Record<string, Vec3>;
type Side = keyof typeof SIDES;
let lastSides: { on: Side[]; angle: number; visible: boolean } = { on: ["front"], angle: 45, visible: true };

const thumbs = new Map<string, string>();
const presetThumb = (id: string) => {
  if (!thumbs.has(id)) {
    const p = PRESETS.find((x) => x.id === id)!;
    thumbs.set(id, thumb(drawPreset(p, p.fill, p.soft, 64)));
  }
  return thumbs.get(id)!;
};

/** Arama için: küçük harf, Türkçe imler düz harfe */
const plain = (s: string) =>
  s
    .toLocaleLowerCase("tr")
    .replace(/ı/g, "i")
    .normalize("NFD")
    .replace(/[\u0300-\u036f]/g, "");

/** Katmanla saklanan panel durumu */
interface Kept {
  s: typeof last;
  where: "all" | "side" | "area" | "brush";
  sides: typeof lastSides;
  ranges: [number, number][];
  /** seçimin geçerli olduğu ağın üçgen sayısı */
  total: number;
  fine: number | null;
  edge: number;
  color: string;
  svg?: UserSvg;
}

interface Area {
  area: number;
  normal: Vec3;
  size: Vec3;
}

/** Desene ve alana göre üçgen boyu (mm) */
const detailOf = (size: number, preset: Preset | undefined, area: number) => +Math.max(size / (preset && preset.px >= 256 ? 110 : preset ? 45 : 100), Math.sqrt(area / 9e5), 0.05).toFixed(2);

/** Desenin yüzeye serilişi; `tables` verilirse köşelerde bölünmeden sarılır */
function mappingOf(s: { size: number; gap: number; angle: number; map: PatternMap["kind"] }, tile: Tile | null, turn: [boolean, boolean, boolean], info: Area, stats: MeshStats, tables: WrapTables | null): PatternMap {
  const cell = (Math.abs(s.angle % 180) === 90) !== turn[0] && tile ? (s.size * tile.height) / tile.width + s.gap : s.size + s.gap;
  if (tables) {
    const { center, around, along, z0, z1 } = tables;
    const full = around[around.length - 1];
    // çevreye tam sayıda karo sığar; boyu da aynı oranda değişir ki desen basılmasın
    const k = (Math.max(1, Math.round(full / cell)) * cell) / full;
    return { kind: "wrap", center, around: Array.from(around, (x) => +(x * k).toFixed(4)), along: Array.from(along, (x) => +(x * k).toFixed(4)), z0, z1 };
  }
  if (s.map === "flat") return { kind: "flat", normal: info.normal };
  if (s.map === "box") return { kind: "box" };
  const { min, max } = stats.aabb;
  const r = (max[0] - min[0] + max[1] - min[1]) / 4;
  // çevreye tam sayıda karo sığar: arkada dikiş kalmaz
  return { kind: "cylinder", center: [(min[0] + max[0]) / 2, (min[1] + max[1]) / 2], radius: (Math.max(1, Math.round((2 * Math.PI * r) / cell)) * cell) / (2 * Math.PI) };
}

/** Asistanın istediği desen; verilmeyen ayar desenin kendi değeridir */
export interface TextureSpec {
  id: string;
  depth?: number;
  size?: number;
  gap?: number;
  angle?: number;
  fill?: number;
  engrave: boolean;
  flow: Flow;
  wrap: boolean | null;
  color: string | null;
  sides: Side[] | null;
}

/** Panel kullanılmadan aynı işlemi kurar; katmanı sonradan panelde açılabilsin diye ayarları da bırakır */
export async function texturePlan(p: TextureSpec, view: SceneView, stats: MeshStats, target: number | null, t: T): Promise<EditOp> {
  const preset = PRESETS.find((x) => x.id === p.id);
  const own = p.id.startsWith("svg:") ? savedSvgs().find((x) => `svg:${x.name}` === p.id) : undefined;
  if (!preset && !own) throw new Error(`pattern: "${p.id}" yok`);
  const s: typeof last = {
    ...START,
    id: p.id,
    size: p.size ?? preset?.size ?? 15,
    gap: p.gap ?? (preset ? 0 : 5),
    angle: p.angle ?? preset?.angle ?? 0,
    fill: p.fill ?? preset?.fill ?? START.fill,
    soft: preset?.soft ?? 0.5,
    depth: p.depth ?? preset?.depth ?? START.depth,
    engrave: p.engrave,
    flow: p.flow,
    wrap: p.wrap,
    paint: !!p.color,
  };
  const tile = preset ? drawPreset(preset, s.fill, s.soft) : blurred(await drawSvg(own!.svg), s.soft * 0.04);
  const sides = { on: p.sides ?? lastSides.on, angle: 45, visible: true };
  const sel = p.sides ? new Set((await sideFaces(p.sides.map((k) => SIDES[k]), sides.angle, sides.visible, target)).faces) : null;
  if (sel && !sel.size) throw new Error(t.asNoSide);
  const info: Area = (sel && view.faceInfo(sel)) ?? { area: stats.area, normal: [0, 0, 1], size: dimsOf(stats) };
  const turn = quarterTurns(s.id, s.flow, info.size);
  const tables = view.wrapTables(target);
  const mapping = mappingOf(s, tile, turn, info, stats, tables && (s.wrap ?? tables.share > 0.8) ? tables : null);
  attach({ s, where: sel ? "side" : "all", sides, ranges: [], total: view.faceRange(null)[1], fine: null, edge: lastEdge, color: p.color ?? "#ffffff", svg: own } satisfies Kept);
  return {
    op: "texture",
    ranges: sel ? toRanges(sel) : [],
    pattern: {
      ...tile, data: Array.from(tile.data), size: s.size, gap: s.gap, angle: s.angle, shift: [0, 0], stagger: false, depth: s.engrave ? -s.depth : s.depth, mapping, turn,
      detail: detailOf(s.size, preset, info.area), soften: sel ? s.soften : 0, keepEdges: true, skipBase: !p.sides?.includes("bottom"), clean: true, color: p.color ? hexToRgba(p.color) : undefined,
    },
  };
}

/** Yüzeye desen: hazır desenler ya da kullanıcının SVG'si; bütün modele ya da seçilen alana, canlı önizlemeyle */
export function Texture({ stats, target, busy, run, view, color, setColor, done }: ToolProps) {
  const t = useT();
  const [from] = useState(() => resumedData<Kept>("texture"));
  const [s, setS] = useState<typeof last>(from ? { ...last, ...from.s, wrap: "wrap" in from.s ? from.s.wrap : false } : last);
  last = s;
  const set = (x: Partial<typeof s>) => setS((o) => ({ ...o, ...x }));
  const [svgs, setSvgs] = useState<UserSvg[]>(() => {
    const list = savedSvgs();
    return from?.svg && !list.some((x) => x.name === from.svg!.name && x.svg === from.svg!.svg) ? [...list.filter((x) => x.name !== from.svg!.name), from.svg] : list;
  });
  const [query, setQuery] = useState("");
  const [raw, setRaw] = useState<Tile | null>(null);
  const [error, setError] = useState("");
  const [where, setWhere] = useState<Kept["where"]>(from?.where ?? "all");
  const [edge, setEdge] = useState(from?.edge ?? lastEdge);
  const diag = Math.hypot(...dimsOf(stats)) || 1;
  const [radius, setRadius] = useState(() => +(diag / 20).toFixed(1) || 1);
  const [sel, setSel] = useState<Set<number>>(() => {
    const out = new Set<number>();
    if (from && from.total === view()?.faceRange(null)[1]) for (const [a, n] of from.ranges) for (let i = 0; i < n; i++) out.add(a + i);
    return out;
  });
  /** taraf seçiminde köşelerin alan sınırına uzaklığı, `sel` sırasıyla */
  const [far, setFar] = useState<Float32Array | null>(null);
  const [sides, setSides] = useState(from?.sides ?? lastSides);
  lastSides = sides;
  /** null: desene ve yüzeye göre seçilir */
  const [fine, setFine] = useState<number | null>(from?.fine ?? null);
  const file = useRef<HTMLInputElement>(null);
  const preset = PRESETS.find((p) => p.id === s.id);
  const lang = t === dictionaries.en ? 1 : 0;
  const motif = s.id.startsWith("motif:") ? MOTIFS.find((x) => `motif:${x.id}` === s.id) : undefined;
  const user = s.id.startsWith("svg:") ? svgs.find((x) => `svg:${x.name}` === s.id) : undefined;
  const own = useMemo(() => (motif ? { name: motif.name[lang], svg: motif.svg } : user), [motif, user, lang]);
  const [group, setGroup] = useState<(typeof GROUPS)[number] | "motif" | "own">(preset?.group ?? (motif ? "motif" : "own"));
  useBrushKeys(setRadius, diag / 400, diag / 4);

  useEffect(() => {
    let live = true;
    if (preset) setRaw(drawPreset(preset, s.fill, s.soft));
    else if (own)
      drawSvg(own.svg)
        .then((x) => live && setRaw(x))
        .catch(() => live && (setRaw(null), setError(t.texBadSvg)));
    else set({ id: "wood" });
    return () => {
      live = false;
    };
  }, [preset, own, s.fill, preset && s.soft, t]);
  const tile = useMemo(() => {
    if (!raw) return null;
    const x = preset ? raw : blurred(raw, s.soft * 0.04);
    return s.invert ? inverted(x) : x;
  }, [raw, preset, preset ? 0 : s.soft, s.invert]);

  const choose = (id: string) => {
    setError("");
    const p = PRESETS.find((x) => x.id === id);
    // ince deri derinliği başka desene taşınmasın
    const depth = p?.depth ?? (preset?.depth === s.depth ? START.depth : s.depth);
    set(p ? { id, depth, size: p.size, fill: p.fill, soft: p.soft, gap: 0, angle: p.angle ?? 0 } : { id, size: 15, gap: 5, soft: 0.5 });
  };
  const load = async (f: File | undefined) => {
    if (!f) return;
    setError("");
    try {
      const svg = await f.text();
      if (svg.length > MAX_SVG) return setError(t.texBigSvg);
      await drawSvg(svg);
      const name = f.name.replace(/\.svg$/i, "").slice(0, 40);
      const list = [...svgs.filter((x) => x.name !== name), { name, svg }];
      setSvgs(list);
      if (!saveSvgs(list)) setError(t.texNoRoom);
      setGroup("own");
      setQuery("");
      set({ id: `svg:${name}`, size: 15, gap: 5, soft: 0.5 });
    } catch {
      setError(t.texBadSvg);
    }
  };

  // model değişince yüz numaraları geçersiz
  const seen = useRef(stats);
  useEffect(() => {
    if (seen.current !== stats) setSel(new Set());
    seen.current = stats;
  }, [stats]);
  useEffect(() => {
    if (from?.s.paint) setColor(from.color);
  }, []);
  useEffect(() => {
    const v = view();
    if (!v || where === "all" || where === "side") return;
    const put = (faces: Iterable<number>, remove: boolean) =>
      setSel((o) => {
        const out = new Set(o);
        for (const f of faces) remove ? out.delete(f) : out.add(f);
        return out;
      });
    if (where === "area") v.setInteraction({ kind: "pick", highlight: true, edge, onPick: (h, e) => put(v.regionOf(h.face, edge), e.ctrlKey) });
    else
      v.setInteraction({
        kind: "paint",
        once: true,
        radius,
        color: [31, 164, 99],
        onStroke: (pts, faces, e) => {
          const topo = v.topology();
          if (topo) pts.forEach((q, i) => put(topo.blob(faces[i], new THREE.Vector3(...q), radius), e.ctrlKey));
        },
      });
    return () => v.setInteraction(null);
  }, [where, edge, radius, view]);

  // seçilen taraflara bakan yüzler
  useEffect(() => {
    if (where !== "side") return;
    if (!sides.on.length) return setSel(new Set());
    let live = true;
    const id = window.setTimeout(async () => {
      try {
        const r = await sideFaces(sides.on.map((k) => SIDES[k]), sides.angle, sides.visible, target);
        if (!live) return;
        setFar(r.far);
        setSel(new Set(r.faces));
      } catch (e) {
        if (live) setError(String(e));
      }
    }, 120);
    return () => {
      live = false;
      window.clearTimeout(id);
    };
  }, [where, sides, stats, target]);
  const toggle = (k: Side) => {
    const off = sides.on.includes(k);
    setSides({ ...sides, on: off ? sides.on.filter((x) => x !== k) : [...sides.on, k] });
    // seçilen taraf görünsün
    if (!off) view()?.setView(k);
  };

  const info = useMemo(() => (where === "all" ? null : view()?.faceInfo(sel)) ?? { area: stats.area, normal: [0, 0, 1] as Vec3, size: dimsOf(stats) }, [where, sel, stats, view]);
  const detail = fine ?? detailOf(s.size, preset, info.area);
  const turn = useMemo(() => quarterTurns(s.id, s.flow, info.size), [s.id, s.flow, info]);
  const tables = useMemo(() => view()?.wrapTables() ?? null, [stats, target, view]);
  // yan yüzeyin çoğu dik eksene dönükse sarmak deseni çekiştirmez
  const wrapFits = !!tables && tables.share > 0.8;
  const wrapped = !!tables && (s.wrap ?? wrapFits);
  const map = useMemo(() => mappingOf(s, tile, turn, info, stats, wrapped ? tables : null), [s.map, s.size, s.gap, s.angle, turn, tile, info, stats, tables, wrapped]);
  const none = where !== "all" && !sel.size;
  const depth = s.engrave ? -s.depth : s.depth;
  const spec = useMemo(
    () => tile && { ...tile, size: s.size, gap: s.gap, angle: s.angle, shift: [s.x, s.y] as [number, number], stagger: s.stagger, depth, mapping: map, turn },
    [tile, s.size, s.gap, s.angle, s.x, s.y, s.stagger, depth, map, turn]
  );
  useEffect(() => {
    view()?.setPattern(spec && !none ? { ...spec, faces: where === "all" ? null : sel, far: where === "side" && far?.length === sel.size * 3 ? far : null, soften: s.soften, color: s.paint ? color : s.engrave ? "#101418" : "#ffffff" } : null);
  }, [spec, none, where, sel, far, s.soften, s.paint, s.engrave, color, stats, view]);
  useEffect(() => () => view()?.setPattern(null), [view]);

  const idle = busy || !spec || none || (s.depth === 0 && !s.paint);
  const go = async () => {
    if (!spec || idle) return false;
    attach({ s, where, sides, ranges: where === "area" || where === "brush" ? toRanges(sel) : [], total: view()?.faceRange(null)[1] ?? 0, fine, edge, color, svg: user } satisfies Kept);
    const ok = await run({
      op: "texture",
      ranges: where === "all" ? [] : toRanges(sel),
      pattern: { ...spec, data: Array.from(spec.data), detail, soften: where === "side" ? s.soften : 0, keepEdges: s.keepEdges, skipBase: s.skipBase && !(where === "side" && sides.on.includes("bottom")), clean: s.clean, color: s.paint ? hexToRgba(color) : undefined },
    });
    // önizleme gerçek kabartmanın üstünde kalmasın
    if (ok) done();
    return ok;
  };
  useEffect(() => {
    pending.apply = idle ? null : go;
    return () => {
      pending.apply = null;
    };
  });
  const check = (label: string, key: "invert" | "stagger" | "keepEdges" | "skipBase" | "clean" | "paint") => <Check label={label} value={s[key]} onChange={(v) => set({ [key]: v })} def={START[key]} />;
  const def = preset ? { size: preset.size, fill: preset.fill, soft: preset.soft, gap: 0, angle: preset.angle ?? 0, depth: preset.depth ?? START.depth } : { size: 15, fill: START.fill, soft: 0.5, gap: 5, angle: 0, depth: START.depth };
  // "Varsayılana dön" ayrıntıyı da otomatiğe alır
  useReset(t.texDetail, fine, null, setFine);
  const found = query.trim() ? plain(query.trim()) : "";
  const groupName = { wood: t.patGrWood, shape: t.patGrShape, braid: t.patGrBraid, nature: t.patGrNature, trim: t.patGrTrim };
  const shown = PRESETS.filter((p) => (found ? plain(`${t[p.key]} ${groupName[p.group]} ${p.id}`).includes(found) : p.group === group));
  const motifs = MOTIFS.filter((x) => (found ? plain(`${x.name.join(" ")} ${t.patGrMotif}`).includes(found) : group === "motif"));
  const ownShown = found ? svgs.filter((x) => plain(x.name).includes(found)) : group === "own" ? svgs : [];
  const cell = (id: string) => `h-[50px] w-[50px] overflow-hidden rounded border-2 bg-panel2 ${s.id === id ? "border-accent" : "border-line hover:border-accent/60"}`;
  return (
    <>
      <div data-keep className="flex w-full flex-col gap-1.5">
        <div className="flex h-7 items-center gap-1.5 rounded border border-line bg-panel2 px-2 text-muted focus-within:border-accent">
          <Search size={13} />
          <input
            type="text"
            value={query}
            aria-label={t.texSearch}
            placeholder={t.texSearch}
            spellCheck={false}
            onChange={(e) => setQuery(e.target.value)}
            onKeyDown={(e) => {
              if (e.key !== "Escape" || !query) return;
              e.stopPropagation();
              setQuery("");
            }}
            className="min-w-0 flex-1 bg-transparent text-[12px] text-fg outline-none placeholder:text-muted"
          />
          {query && (
            <button type="button" aria-label={t.measClear} onClick={() => setQuery("")} className="hover:text-fg">
              <X size={13} />
            </button>
          )}
        </div>
        <Tabs
          value={found ? null : group}
          options={[...GROUPS.map((v) => ({ v, label: groupName[v] })), { v: "motif" as const, label: t.patGrMotif }, { v: "own" as const, label: "SVG" }]}
          onChange={(g) => {
            setQuery("");
            setGroup(g);
          }}
        />
      </div>
      <div className="flex w-full flex-wrap gap-1">
        {found && !shown.length && !motifs.length && !ownShown.length && <span className="text-[12px] text-muted">{t.texNone}</span>}
        {shown.map((p) => (
          <button key={p.id} type="button" title={t[p.key]} aria-label={t[p.key]} aria-pressed={s.id === p.id} onClick={() => choose(p.id)} className={cell(p.id)} style={{ backgroundImage: `url(${presetThumb(p.id)})`, backgroundSize: p.px >= 256 && p.id !== "carbon" ? "cover" : "24px" }} />
        ))}
        {motifs.map((x) => (
          <button key={x.id} type="button" title={x.name[lang]} aria-label={x.name[lang]} aria-pressed={s.id === `motif:${x.id}`} onClick={() => choose(`motif:${x.id}`)} className={`${cell(`motif:${x.id}`)} p-1`}>
            <SvgThumb svg={x.svg} />
          </button>
        ))}
        {ownShown.map((x) => {
          const id = `svg:${x.name}`;
          return (
            <div key={id} className="group relative">
              <button type="button" title={x.name} aria-label={x.name} aria-pressed={s.id === id} onClick={() => choose(id)} className={`${cell(id)} p-1`}>
                <SvgThumb svg={x.svg} />
              </button>
              <button
                type="button"
                title={t.texRemove}
                aria-label={`${t.texRemove}: ${x.name}`}
                onClick={() => {
                  const list = svgs.filter((o) => o !== x);
                  setSvgs(list);
                  saveSvgs(list);
                  if (s.id === id) choose("wood");
                }}
                className="absolute -top-1 -right-1 hidden rounded-full border border-line bg-panel p-0.5 group-focus-within:block group-hover:block"
              >
                <X size={11} />
              </button>
            </div>
          );
        })}
        {group === "own" && !found && <button type="button" title={t.texAdd} aria-label={t.texAdd} onClick={() => file.current?.click()} className="flex h-[50px] w-[50px] flex-col items-center justify-center rounded border-2 border-dashed border-line text-[10.5px] text-muted hover:border-accent hover:text-fg">
          <Plus size={16} />
          SVG
        </button>}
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
      <b className="text-[12px]">{preset ? t[preset.key] : own?.name}</b>
      {error && <span className="text-[12px] text-bad">{error}</span>}
      <Seg
        value={where}
        def="all"
        options={[
          { v: "all", label: t.texAll },
          { v: "side", label: t.texSide },
          { v: "area", label: t.selArea },
          { v: "brush", label: t.selBrush },
        ]}
        onChange={(w) => {
          setWhere(w);
          setSel(new Set());
          if (w === "side" && sides.on.length) view()?.setView(sides.on[sides.on.length - 1]);
        }}
      />
      {where === "side" && (
        <>
          <div className="grid w-full grid-cols-3 gap-1">
            {(Object.keys(SIDES) as Side[]).map((k) => (
              <button key={k} type="button" aria-pressed={sides.on.includes(k)} onClick={() => toggle(k)} className={`h-7 rounded border text-[12px] font-medium transition ${sides.on.includes(k) ? "border-accent bg-accent text-white" : "border-line bg-panel2 text-muted hover:text-fg"}`}>
                {{ front: t.viewFront, back: t.viewBack, left: t.viewLeft, right: t.viewRight, top: t.viewTop, bottom: t.viewBottom }[k]}
              </button>
            ))}
          </div>
          <Slider label={t.texSideAngle} value={sides.angle} def={45} onChange={(angle) => setSides({ ...sides, angle })} min={5} max={90} step={1} nudge={1} unit="°" />
          <Check label={t.texVisible} value={sides.visible} onChange={(visible) => setSides({ ...sides, visible })} def={true} />
          <Slider label={t.texSoften} value={s.soften} def={START.soften} onChange={(soften) => set({ soften })} min={0} max={10} step={0.1} nudge={0.1} unit=" mm" />
        </>
      )}
      {where === "area" && <EdgeAngle value={edge} onChange={setEdge} />}
      {where === "brush" && <Slider label={t.optRadius} value={radius} def={+(diag / 20).toFixed(1) || 1} onChange={setRadius} min={diag / 400} max={diag / 4} step={0.05} nudge={0.1} unit=" mm" />}
      {(where === "area" || where === "brush") && (
        <div className="flex w-full items-center justify-between text-[12px]">
          {fmt(t.selCount, { n: fmtInt(sel.size) })}
          <SmallBtn disabled={!sel.size} onClick={() => setSel(new Set())}>
            {t.measClear}
          </SmallBtn>
        </div>
      )}
      <Seg
        value={s.engrave ? 1 : 0}
        def={0}
        options={[
          { v: 0, label: t.texRaise },
          { v: 1, label: t.texEngrave },
        ]}
        onChange={(v) => set({ engrave: v === 1 })}
      />
      <Field label={t.texDepth}>
        <Num label={t.texDepth} value={s.depth} def={def.depth} step={0.1} onChange={(v) => set({ depth: Math.min(50, Math.max(0, v)) })} />
      </Field>
      <Field label={t.texFlow}>
        <Seg
          label={t.texFlow}
          def={START.flow}
          value={s.flow}
          options={[
            { v: "auto", label: t.auto },
            { v: "h", label: t.texFlowH },
            { v: "v", label: t.texFlowV },
          ]}
          onChange={(flow) => set({ flow })}
        />
      </Field>
      <Slider label={t.texSize} value={s.size} def={def.size} onChange={(size) => set({ size })} min={1} max={Math.max(80, Math.ceil(s.size))} step={0.1} nudge={0.1} unit=" mm" />
      <Slider label={t.texGap} value={s.gap} def={def.gap} onChange={(gap) => set({ gap })} min={0} max={40} step={0.1} nudge={0.1} unit=" mm" />
      <Slider label={t.texAngle} value={s.angle} def={def.angle} onChange={(angle) => set({ angle })} min={-90} max={90} step={1} nudge={1} unit="°" />
      {preset && <Slider label={t.texFill} value={s.fill} def={def.fill} onChange={(fill) => set({ fill })} min={0.1} max={1} step={0.05} nudge={0.05} />}
      <Slider label={t.texSoft} value={s.soft} def={def.soft} onChange={(soft) => set({ soft })} min={0} max={1} step={0.05} nudge={0.05} />
      <Field label={t.partShift}>
        <Num label={`${t.partShift} X`} value={s.x} def={0} step={0.5} onChange={(x) => set({ x })} />
        <Num label={`${t.partShift} Y`} value={s.y} def={0} step={0.5} onChange={(y) => set({ y })} />
      </Field>
      {tables && <Check label={t.texWrap} value={wrapped} onChange={(v) => set({ wrap: v === wrapFits ? null : v })} def={wrapFits} />}
      {!wrapped && <Field label={t.texMap}>
        <Seg
          value={s.map}
          options={[
            { v: "box", label: t.texMapBox },
            { v: "cylinder", label: t.texMapCyl },
            { v: "flat", label: t.texMapFlat },
          ]}
          onChange={(m) => set({ map: m })}
          label={t.texMap}
          def={START.map}
        />
      </Field>}
      {check(t.texStagger, "stagger")}
      {check(t.texInvert, "invert")}
      {check(t.optKeepEdges, "keepEdges")}
      {check(t.texBase, "skipBase")}
      {check(t.texClean, "clean")}
      {check(t.texPaint, "paint")}
      {s.paint && <Swatches value={color} onChange={setColor} />}
      <Field label={t.texDetail}>
        <Num label={t.texDetail} value={detail} step={0.05} onChange={(v) => setFine(Math.max(0.03, v))} />
        {fine !== null && <SmallBtn onClick={() => setFine(null)}>{t.auto}</SmallBtn>}
      </Field>
      <Apply note={idle ? undefined : t.texPreviewOnly} disabled={idle} onClick={go} />
      <Hint>{none ? (where === "side" ? t.hintTexSide : t.hintTexPick) : t.hintTexture}</Hint>
    </>
  );
}
