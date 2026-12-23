import { useEffect, useMemo, useRef, useState, type CSSProperties, type ReactNode } from "react";
import { flushSync } from "react-dom";
import * as THREE from "three";
import { Lock, RotateCcw, Unlock, X } from "lucide-react";
import { fmt, useT } from "../lib/i18n";
import { AXES, AXIS_COLORS, hexToRgba, toolById } from "../lib/tools";
import { dimAt, dimBetween, type DimMoving, type Gap, isCloud, isFull, type Picked, type Place, planConnectors, roundAt, threadAt, type RoundInfo, restFaces, RIM_WALL, type Rest, type ConnectorPlan, type Connectors, type EditOp, type MeshStats, type SculptBrush, type Vec3, type RegionAction } from "../lib/api";
import type { ClayKind } from "../lib/clay";
import type { Hit, SceneView } from "../lib/scene";
import { fmtInt, fmtNum } from "../lib/format";
import { toRanges } from "../lib/topology";
import { useArea, Where } from "./AreaBrush";
import { ToolArt } from "./ToolArt";
import { IconButton } from "./ui";
import { Texture } from "./TexturePanel";
import { Swatches } from "./Toolbox";
import { Apply, Check, type Defaults, DefaultsContext, dimsOf, EdgeAngle, Field, Hint, lastEdge, Num, Picks, type Rim, RimChoice, Seg, SELECT, setAt, Slider, SmallBtn, useBrushKeys, useLatest, useReset, XYZ, ZERO } from "./controls";
import { Waiting } from "./Waiting";
import { CloseHole, Defects, Heal, Reconstruct, Remesh, Repair, SelectFaces, Solidify, Mend } from "./MeshTools";
import { Deform, Overhang, Section, Thickness } from "./InspectTools";
import { memoKey, resumedOp } from "../lib/memo";
import { useCentre } from "../lib/centre";
import { coreOf, FITS, listedAs, pitchFor, screwFor, sizeIn, STANDARDS, THREAD_GAP, type Choice, type Form, type Size, type StandardId, type Thread } from "../lib/threads";
import { PlateSplit } from "./PlatePanel";
import { AutoOrient, SupportTool } from "./PrintTools";
import { PrintCheck } from "./PrintCheck";
import { partKey, Shape, SvgPart, TextPart } from "./PartTools";

// ---------------------------------------------------------------- araç seçenekleri

/** `drag`: model üstü tutamaçla yapıldı (yükleme perdesi ve kamera sığdırma yok) */
export type RunOp = (op: EditOp, drag?: boolean) => Promise<boolean>;

export interface ToolProps {
  stats: MeshStats;
  busy: boolean;
  run: RunOp;
  view: () => SceneView | null;
  color: string;
  setColor: (c: string) => void;
  /** seçili model; null: hepsi */
  target: number | null;
  /** tabladaki modellerin adları */
  names: string[];
  select: (i: number | null) => void;
  /** sağ tık menüsünden "buradan kes": düzlemin geçeceği nokta */
  cutAt: Vec3 | null;
  /** sağ tık menüsünden it/çek ve delik: başlangıç yüzü */
  toolHit: Hit | null;
  done: () => void;
  /** başka bir araca geçer; `at` o aracın başlangıç yüzü */
  open: (id: string, at?: Hit) => void;
  /** modele destek eklenmiş */
  supported?: boolean;
  /** bu aracın modele uygulanmış işlemlerini geri alır; yoksa tanımsız */
  original?: () => void;
  /** ayar değişti: gösterilen önizleme artık bu ayarın sonucu değil */
  stale?: () => void;
}

/** Taşı ve döndür: değer alanları tutamaçla birlikte değişir */
function MoveRotate({ kind, busy, run, view, original }: ToolProps & { kind: "move" | "rotate" }) {
  const t = useT();
  const [vec, setVec] = useState<Vec3>(ZERO);
  const go = async (v: Vec3, drag = false) => {
    const ok = await run({ op: kind, x: v[0], y: v[1], z: v[2] }, drag);
    setVec(ZERO);
    return ok;
  };
  const latest = useLatest(go);
  useEffect(() => {
    view()?.setGizmo({ kind, onChange: setVec, onCommit: (v) => latest.current(v, true) });
    return () => view()?.setGizmo(null);
  }, [kind, view, latest]);
  const idle = busy || vec.every((x) => x === 0);
  const back = useReset(kind === "move" ? t.optOffset : t.optAngles, vec.some((x) => x !== 0), false, () => setVec(ZERO));
  return (
    <>
      <Field label={<>{kind === "move" ? t.optOffset : t.optAngles}{back}</>}>
        <XYZ v={vec} step={kind === "move" ? 1 : 5} set={(i, x) => setVec(setAt(vec, i, x))} onEnter={() => !idle && go(vec)} />
      </Field>
      <Apply label={t.apply} disabled={idle} onClick={() => go(vec)} />
      {kind === "rotate" && (
        <div className="flex gap-1">
          {AXES.map((a, i) => (
            <SmallBtn key={a} disabled={busy} onClick={() => go(setAt(ZERO, i, 90))}>
              {a} +90°
            </SmallBtn>
          ))}
        </div>
      )}
      {original && (
        <SmallBtn disabled={busy} onClick={original}>
          {kind === "move" ? t.backPlace : t.backTurn}
        </SmallBtn>
      )}
      <Hint>{kind === "move" ? t.hintMove : t.hintRotate}</Hint>
    </>
  );
}

const UNITS: [string, number][] = [
  ["in → mm", 25.4],
  ["cm → mm", 10],
  ["m → mm", 1000],
  ["mm → in", 1 / 25.4],
];

function Scale({ stats, busy, run, view, original }: ToolProps) {
  const t = useT();
  const dims = dimsOf(stats);
  const [f, setF] = useState<Vec3>(() => {
    const o = resumedOp("scale");
    return o ? [o.x, o.y, o.z] : [1, 1, 1];
  });
  const [uniform, setUniform] = useState(() => f[0] === f[1] && f[1] === f[2]);
  const go = async (v: Vec3, drag = false) => {
    const ok = await run({ op: "scale", x: v[0], y: v[1], z: v[2] }, drag);
    if (ok || drag) setF([1, 1, 1]);
    return ok;
  };
  const latest = useLatest(go);
  useEffect(() => {
    view()?.setGizmo({ kind: "scale", uniform, onChange: setF, onCommit: (v) => latest.current(v, true) });
    return () => view()?.setGizmo(null);
  }, [uniform, view, latest]);
  const set = (i: number, x: number) => {
    if (x > 0 && Number.isFinite(x)) setF(uniform ? [x, x, x] : setAt(f, i, x));
  };
  const idle = busy || f.every((x) => x === 1);
  const enter = () => !idle && go(f);
  const back = useReset(t.optScalePct, f.some((x) => Math.abs(x - 1) > 1e-6), false, () => setF([1, 1, 1]));
  return (
    <>
      <div className="flex w-full items-center gap-1">
        <IconButton icon={uniform ? Lock : Unlock} size={15} label={t.optUniform} active={uniform} onClick={() => setUniform(!uniform)} />
        {back}
      </div>
      <Field label={t.optSize}>
        <XYZ v={dims.map((d, i) => d * f[i]) as Vec3} step={0.5} set={(i, x) => set(i, x / dims[i])} onEnter={enter} />
      </Field>
      <Field label={t.optScalePct}>
        <XYZ v={f.map((x) => x * 100) as Vec3} set={(i, x) => set(i, x / 100)} onEnter={enter} />
      </Field>
      <select
        aria-label={t.optUnits}
        value=""
        onChange={(e) => setF([+e.target.value, +e.target.value, +e.target.value])}
        className="h-7 rounded border border-line bg-panel2 px-1.5 text-[12px] text-fg"
      >
        <option value="" disabled>
          {t.optUnits}
        </option>
        {UNITS.map(([l, x]) => (
          <option key={l} value={x}>
            {l}
          </option>
        ))}
      </select>
      <Apply disabled={idle} onClick={() => go(f)} />
      {original && (
        <SmallBtn disabled={busy} onClick={original}>
          {t.backSize}
        </SmallBtn>
      )}
    </>
  );
}

function Cut({ stats, busy, run, view, cutAt, target, done }: ToolProps) {
  const t = useT();
  const bb = stats.aabb;
  const at = cutAt ?? ([0, 1, 2].map((i) => (bb.min[i] + bb.max[i]) / 2) as Vec3);
  const [from] = useState(() => resumedOp("cut"));
  const [plane, setPlane] = useState<{ n: Vec3; d: number }>(() => {
    if (from) return { n: from.normal, d: from.offset };
    // tıklanan nokta tam üst/alt yüzdeyse Z düzlemi hiçbir şeyi kesmez: içinden geçen en uzun eksene dön
    const size = dimsOf(stats);
    const inside = [2, 0, 1].filter((i) => Math.min(at[i] - bb.min[i], bb.max[i] - at[i]) > size[i] * 0.02);
    const a = inside[0] === 2 || !inside.length ? 2 : inside.reduce((p, i) => (size[i] > size[p] ? i : p));
    return { n: setAt(ZERO, a, 1), d: at[a] };
  });
  const [keep, setKeep] = useState<"below" | "above" | "both">(from?.keep ?? "both");
  const { n, d } = plane;
  useEffect(() => {
    view()?.setCutPlane({ normal: n, offset: d, onChange: (n, d) => setPlane({ n, d }) });
  }, [n, d, stats, view]);
  useEffect(() => () => view()?.setCutPlane(null), [view]);
  // modelin normal yönündeki aralığı
  const range = (f: (a: number, b: number) => number) => [0, 1, 2].reduce((s, i) => s + f(n[i] * bb.min[i], n[i] * bb.max[i]), 0);
  const [lo, hi] = [range(Math.min), range(Math.max)];
  const axis = n.findIndex((x) => x > 0.99999);
  // düzlemin açılıştaki yeri
  const [start] = useState(plane);
  const back = useReset(t.optPosition, Math.abs(d - start.d) > 1e-4 || n.some((x, i) => Math.abs(x - start.n[i]) > 1e-5), false, () => setPlane(start));
  const conn = useConnectors({ stats, target, view, n, d, room: Math.min(d - lo, hi - d), from: from?.connectors });
  return (
    <>
      <Field label={t.optAxis}>
        <Seg value={axis < 0 ? null : axis} options={AXES.map((a, i) => ({ v: i, label: a }))} onChange={(a) => setPlane({ n: setAt(ZERO, a, 1), d: at[a] })} />
      </Field>
      <Field label={<>{t.optPosition}{back}</>}>
        <input
          type="range"
          aria-label={t.optPosition}
          min={lo}
          max={hi}
          step={(hi - lo) / 500 || 0.01}
          value={d}
          onChange={(e) => setPlane({ n, d: parseFloat(e.target.value) })}
          className="w-32 accent-[var(--color-accent)]"
        />
        <Num label={t.optPosition} value={d} step={0.1} onChange={(d) => setPlane({ n, d })} />
      </Field>
      <Field label={t.optKeep}>
        <Seg
          value={keep}
          def="both"
          label={t.optKeep}
          options={[
            { v: "below", label: t.keepBelow },
            { v: "above", label: t.keepAbove },
            { v: "both", label: t.keepBoth },
          ]}
          onChange={setKeep}
        />
      </Field>
      {conn.ui}
      <Apply
        disabled={busy || d <= lo || d >= hi || conn.blocked}
        onClick={async () => {
          if (await run({ op: "cut", normal: n, offset: d, keep, connectors: conn.value })) done();
        }}
      />
    </>
  );
}

const SCREWS = [2, 2.5, 3, 4, 5, 6, 8];
/** Son kullanılan bağlantı ayarı (oturum boyunca) */
const CONN: Omit<Connectors, "points"> = { kind: "pin", shape: "circle", size: 5, depth: 5, gap: 0.15, angle: 0, hold: "tap", grip: 0, flip: false };
let lastConn = CONN;

/** Kesme aracının bağlantı bölümü: ayarlar, yer önizlemesi ve model üstünde yerleştirme */
function useConnectors({ stats, target, view, n, d, room, from }: { from?: Connectors; stats: MeshStats; target: number | null; view: () => SceneView | null; n: Vec3; d: number; room: number }) {
  const t = useT();
  const [on, setOn] = useState(!!from);
  const [c, setC] = useState<typeof lastConn>(from ?? lastConn);
  // ölçüyü kullanıcı vermediyse kesite göre seçilir
  const [sized, setSized] = useState(!!from);
  const [count, setCount] = useState(2);
  /** null: yerleri arka uç seçer */
  const [points, setPoints] = useState<Vec3[] | null>(from?.points ?? null);
  const [plan, setPlan] = useState<ConnectorPlan | null>(null);
  const set = (x: Partial<typeof c>) => setC((o) => (lastConn = { ...o, ...x }));

  useEffect(() => {
    if (!on) return setPlan(null);
    let live = true;
    const id = window.setTimeout(async () => {
      try {
        const p = await planConnectors(n, d, { ...c, points: points ?? [] }, points ? null : count, target);
        if (!live) return;
        if (!sized) {
          setSized(true);
          if (c.kind === "screw") return set({ depth: Math.max(2, Math.min(8, Math.floor((room - 0.6) * 2) / 2)) });
          else {
            const size = Math.min(12, Math.max(2, Math.round(p.widest * 1.6) / 2));
            return set({ size, depth: Math.max(1, Math.min(size, Math.round((room - 1) * 2) / 2)) });
          }
        }
        setPlan(p);
      } catch {
        if (live) setPlan(null);
      }
    }, 80);
    return () => {
      live = false;
      window.clearTimeout(id);
    };
  }, [on, n, d, c, points, count, sized, stats]);

  useEffect(() => {
    const v = view();
    if (!on || !plan) {
      v?.setConnectors(null);
      return;
    }
    const long = c.depth + c.gap;
    const up = c.kind === "screw" ? 0.4 : long;
    const down = c.kind === "screw" ? c.depth : c.kind === "dowel" ? long : 0.4;
    v?.setConnectors({
      normal: n,
      offset: d,
      section: plan.section,
      points: plan.points,
      outlines: plan.outlines,
      ok: plan.ok,
      below: c.flip ? up : down,
      above: c.flip ? down : up,
      onAdd: (p) => setPoints([...plan.points, p]),
      onMove: (i, p) => setPoints(plan.points.map((o, k) => (k === i ? p : o))),
      onRemove: (i) => setPoints(plan.points.filter((_, k) => k !== i)),
    });
    // n, d, c değişince plan da yenilenir
  }, [on, plan, view]);
  useEffect(() => () => view()?.setConnectors(null), [view]);

  const kinds: { v: "none" | Connectors["kind"]; label: string }[] = [
    { v: "none", label: t.connNone },
    { v: "pin", label: t.connPin },
    { v: "dowel", label: t.connDowel },
    { v: "snap", label: t.connSnap },
    { v: "screw", label: t.connScrew },
  ];
  const screw = c.kind === "screw";
  const num = (label: string, key: "size" | "depth" | "gap" | "angle" | "grip", step: number, min: number) => (
    <Field label={label}>
      <Num
        label={label}
        value={c[key]}
        def={key === "size" || key === "depth" ? undefined : CONN[key]}
        step={step}
        onChange={(v) => {
          setSized(true);
          set({ [key]: Math.max(min, v) });
        }}
      />
    </Field>
  );
  const bad = !!plan && plan.ok.some((x) => !x);
  const ui = (
    <>
      <Field label={t.optConnector}>
        <Seg
          value={on ? c.kind : "none"}
          def="none"
          label={t.optConnector}
          options={kinds}
          onChange={(k) => {
            setOn(k !== "none");
            if (k === "none" || k === c.kind) return;
            // vida çapı ile pin çapı ayrı ölçüler
            if ((k === "screw") !== screw) {
              setSized(false);
              set({ kind: k, ...(k === "screw" ? { size: 3 } : {}) });
            } else set({ kind: k });
          }}
        />
      </Field>
      {!on && <Hint>{t.hintCut}</Hint>}
      {on && (
        <div className="flex w-full flex-col gap-2 border-t border-line pt-2.5">
          {screw ? (
            <>
              <Field label={t.connScrew}>
                <select aria-label={t.optSize} className={SELECT} value={c.size} onChange={(e) => set({ size: +e.target.value })}>
                  {SCREWS.map((m) => (
                    <option key={m} value={m}>
                      M{m}
                    </option>
                  ))}
                </select>
              </Field>
              <Field label={t.optHold}>
                <select aria-label={t.optHold} className={SELECT} value={c.hold} onChange={(e) => set({ hold: e.target.value as Connectors["hold"] })}>
                  <option value="tap">{t.holdTap}</option>
                  <option value="insert">{t.holdInsert}</option>
                  <option value="nut">{t.holdNut}</option>
                </select>
              </Field>
            </>
          ) : (
            <>
              {c.kind !== "snap" && (
                <Field label={t.optShape}>
                  <select aria-label={t.optShape} title={t.optShape} className={SELECT} value={c.shape} onChange={(e) => set({ shape: e.target.value as Connectors["shape"] })}>
                    <option value="circle">{t.shapeCircle}</option>
                    <option value="square">{t.shapeSquare}</option>
                    <option value="hex">{t.shapeHex}</option>
                    <option value="triangle">{t.shapeTriangle}</option>
                    <option value="tongue">{t.shapeTongue}</option>
                  </select>
                </Field>
              )}
              {num(t.optSize, "size", 0.5, 1)}
            </>
          )}
          {num(t.optDepth, "depth", 0.5, 1)}
          {num(t.optGap, "gap", 0.05, 0)}
          {screw && <span title={t.gripTip} className="w-full">{num(t.optGrip, "grip", 1, 0)}</span>}
          {(c.kind === "snap" || (!screw && c.shape !== "circle")) && num(t.optAngle, "angle", 15, -360)}
          <Field label={t.optCount}>
            <Num
              label={t.optCount}
              value={plan?.points.length ?? count}
              def={points ? undefined : 2}
              onChange={(v) => {
                setCount(Math.min(20, Math.max(1, Math.round(v))));
                setPoints(null);
              }}
            />
          </Field>
          <div className="flex gap-2" title={t.connFlipTip}>
            <SmallBtn disabled={!points} onClick={() => setPoints(null)}>
              {t.connAuto}
            </SmallBtn>
            <SmallBtn onClick={() => set({ flip: !c.flip })}>{t.connFlip}</SmallBtn>
          </div>
          {bad || (plan && !plan.points.length && !points) ? (
            <span className="text-[12px] text-bad">{bad ? t.connBad : t.connNoFit}</span>
          ) : (
            <Hint>
              {t.connHint}
              {screw && plan && plan.screwLength > 0 && plan.points.length > 0 && ` ${fmt(t.connLength, { m: c.size, l: Math.floor(plan.screwLength) })}`}
            </Hint>
          )}
        </div>
      )}
    </>
  );
  return { ui, blocked: on && (!plan || bad || !plan.points.length), value: on && plan?.points.length ? { ...c, points: plan.points } : undefined };
}

function PushPull({ stats, busy, run, view, toolHit, stale }: ToolProps) {
  const t = useT();
  const [from] = useState(() => resumedOp("pushPull"));
  const plane = (h: Hit) => ({ face: h.face, point: h.point.toArray() as Vec3, normal: h.normal.toArray() as Vec3 });
  /** birlikte itilecek yüzeyler; ok sonuncudadır */
  const [list, setList] = useState(() => (from ? [from.face, ...(from.more ?? [])].map((f) => view()?.faceHit(f)) : [toolHit]).filter((h) => !!h).map(plane));
  const sel = list[list.length - 1] ?? null;
  /** uygulandı: sonraki tıklama yeni seçim başlatır */
  const over = useRef(false);
  const [dist, setDist] = useState(from?.distance ?? 0);
  const latest = useLatest(run);
  // kendi işlemimizden sonra seçim kalır; başka değişiklikte (geri al) yüz dizinleri kayar, seçim bırakılır
  const own = useRef(false);
  const seen = useRef(stats);
  useEffect(() => {
    if (seen.current === stats) return;
    seen.current = stats;
    if (!own.current) setList([]);
    own.current = false;
  }, [stats]);
  const apply = async (v: number) => {
    if (!sel) return false;
    own.current = true;
    const ok = await latest.current({ op: "pushPull", face: list[0].face, distance: v, ...(list.length > 1 && { more: list.slice(1).map((s) => s.face) }) });
    if (ok) {
      setList(list.map((s) => ({ ...s, point: s.point.map((x, i) => x + s.normal[i] * v) as Vec3 })));
      over.current = true;
      setDist(0);
    } else own.current = false;
    return ok;
  };
  const applyRef = useLatest(apply);
  const change = (l: typeof list) => {
    stale?.();
    setList(l);
  };
  const toggle = useLatest((h: Hit) => {
    const old = over.current ? [] : list;
    over.current = false;
    const same = view()!.regionOf(h.face);
    change(old.some((s) => same.has(s.face)) ? old.filter((s) => !same.has(s.face)) : [...old, plane(h)]);
  });
  useEffect(() => {
    view()?.setInteraction({ kind: "pick", highlight: true, onPick: (h) => toggle.current(h) });
    return () => view()?.setInteraction(null);
  }, [view, toggle]);
  useEffect(() => {
    const v = view();
    v?.setPicked(new Set(list.slice(0, -1).flatMap((s) => [...v.regionOf(s.face)])), "#1fa463", 0.55);
    return () => v?.setPicked(null);
  }, [list, stats, view]);
  useEffect(() => {
    const v = view();
    v?.setPull(sel && { ...sel, onChange: setDist, onCommit: (x) => applyRef.current(x) });
    return () => v?.setPull(null);
  }, [sel, stats, view, applyRef]);
  const go = () => {
    if (sel && dist) apply(dist);
  };
  return (
    <>
      <Field label={t.optDistance}>
        <Num label={t.optDistance} value={dist} def={0} step={0.5} onChange={setDist} onEnter={go} />
      </Field>
      <Picks n={list.length} last={() => change(list.slice(0, -1))} none={() => change([])} />
      <Apply disabled={busy || !sel || !dist} onClick={go} />
      <Hint>{t.hintPushPull}</Hint>
    </>
  );
}

/** Metrik vidanın serbest geçiş deliği (mm) */
const CLEARANCE: Record<string, number> = { M2: 2.4, "M2.5": 2.9, M3: 3.4, M4: 4.5, M5: 5.5, M6: 6.6, M8: 9, M10: 11, M12: 13.5, M14: 15.5, M16: 17.5, M18: 20, M20: 22, M24: 26, M30: 33 };

/** Delinecek yer; `filled`: yeniden düzenlenen işlemde önce doldurulan delik */
type Spot = Hit & { filled?: boolean };

const ownThread = (x: Choice): Choice => ({ ...x, standard: null });

/** Diş standardı, ölçü ve geçme payı: Delik del ile Vida dişi ortak kullanır */
function useThreadSize(from: ({ screw: number } & Thread) | null) {
  const t = useT();
  const [c, setC] = useState<Choice>(() =>
    from ? { standard: listedAs(from.screw, from.pitch, from.form), form: from.form ?? "iso", d: from.screw, pitch: from.pitch } : { standard: "metric", form: "iso", d: 6, pitch: 1 }
  );
  const [gap, setGap] = useState(from?.gap ?? THREAD_GAP);
  /** seçilen yerin çapı: standart değişince ona en uygun ölçü gelir */
  const spot = useRef<{ d: number; hole: boolean } | null>(null);
  const suggest = (d: number, hole: boolean) => {
    spot.current = { d, hole };
    setC((x) => (x.standard === "metric" ? screwFor(d, hole) : x.standard ? sizeIn(x.standard, d, hole) : x));
  };
  const names: Record<StandardId, string> = { metric: t.stMetric, metricFine: t.stFine, unc: t.stUnc, unf: t.stUnf, bsw: t.stBsw, pipe: t.stPipe, trapezoid: t.stTrap };
  const sizes = STANDARDS.find((x) => x.id === c.standard)?.sizes;
  const setPitch = (v: number, d = c.d) => setC({ ...c, d, pitch: +Math.min(d * 0.4, Math.max(0.2, v)).toFixed(4) });
  const fields = (
    <>
      <Field label={t.stLabel}>
        <select
          aria-label={t.stLabel}
          className={SELECT}
          value={c.standard ?? "own"}
          onChange={(e) => {
            const id = e.target.value as StandardId | "own";
            setC(id === "own" ? ownThread(c) : spot.current ? sizeIn(id, spot.current.d, spot.current.hole) : sizeIn(id, c.d));
          }}
        >
          {STANDARDS.map((x) => (
            <option key={x.id} value={x.id}>{names[x.id]}</option>
          ))}
          <option value="own">{t.drOwn}</option>
        </select>
      </Field>
      {sizes ? (
        <Field label={t.drScrew}>
          <select aria-label={t.drScrew} className={SELECT} value={sizes.findIndex((x) => Math.abs(x.d - c.d) < 0.002 && Math.abs(x.pitch - c.pitch) < 0.002)} onChange={(e) => setC({ ...c, ...pickSize(sizes[+e.target.value]) })}>
            {sizes.map((x, i) => (
              <option key={x.name} value={i}>{x.name}</option>
            ))}
          </select>
        </Field>
      ) : (
        <>
          <Field label={t.stForm}>
            <select aria-label={t.stForm} className={SELECT} value={c.form} onChange={(e) => setC({ ...c, form: e.target.value as Form })}>
              <option value="iso">{t.stForm60}</option>
              <option value="pipe">{t.stForm55}</option>
              <option value="trapezoid">{t.stForm30}</option>
            </select>
          </Field>
          <Field label={t.drScrewDia}>
            <Num
              label={t.drScrewDia}
              value={c.d}
              step={0.5}
              onChange={(v) => {
                const d = Math.min(200, Math.max(1, v));
                setPitch(c.form === "iso" ? pitchFor(d) : c.pitch, d);
              }}
            />
          </Field>
          <Field label={t.drPitch}>
            <Num label={t.drPitch} value={c.pitch} def={c.form === "iso" ? pitchFor(c.d) : undefined} step={0.25} onChange={(v) => setPitch(v)} />
          </Field>
        </>
      )}
      <Slider label={t.drGap} value={gap} def={THREAD_GAP} onChange={setGap} min={0} max={1} step={0.05} unit=" mm" nudge={0.05} />
      <div className="flex items-center justify-between gap-2" title={`${t.fitBoth}: ${fmtNum(gap * 2, 2)} mm`}>
        <Seg value={gap} options={[{ v: FITS.tight, label: t.fitTight }, { v: FITS.normal, label: t.fitNormal }, { v: FITS.loose, label: t.fitLoose }]} onChange={setGap} />
        <span className="text-[11px] tabular-nums text-muted">{`↔ ${fmtNum(gap * 2, 2)} mm`}</span>
      </div>
    </>
  );
  const thread: Thread = { pitch: c.pitch, gap, ...(c.form !== "iso" && { form: c.form }) };
  return { screw: c.d, gap, thread, core: coreOf(c.d + gap, c.pitch, c.form), suggest, fields };
}
const pickSize = ({ d, pitch }: Size) => ({ d, pitch });

type ThreadPick = Place & { round?: RoundInfo };

/** Vida dişi: mile tıklayınca dıştan, deliğe tıklayınca içten */
function ThreadTool({ stats, busy, run, view, stale }: ToolProps) {
  const t = useT();
  const [from] = useState(() => resumedOp("screwThread"));
  const size = useThreadSize(from ? { screw: from.diameter, ...from.thread } : null);
  const [part, setPart] = useState(!!from?.length);
  const [long, setLong] = useState(from?.length || 10);
  const [picks, setPicks] = useState<ThreadPick[]>(() => (from ? [{ point: from.point, normal: from.normal }, ...(from.more ?? [])] : []));
  const [none, setNone] = useState(false);
  const last = useRef(0);
  const change = (l: ThreadPick[]) => {
    setPicks(l);
    stale?.();
  };
  const latest = useLatest(async (h: Hit) => {
    const n = ++last.current;
    const r = await threadAt(h.face, h.point.toArray()).catch(() => null);
    if (n !== last.current) return;
    setNone(!r);
    if (!r) return;
    const twin = (x: ThreadPick) => !!x.round && Math.hypot(...x.round.center.map((v, i) => v - r.center[i])) < 0.05 && Math.abs(x.round.radius - r.radius) < 0.01;
    if (!picks.length) size.suggest(r.radius * 2, r.hole);
    change(picks.some(twin) ? picks.filter((x) => !twin(x)) : [...picks, { point: h.point.toArray(), normal: h.normal.toArray(), round: r }]);
  });
  useEffect(() => {
    view()?.setInteraction({ kind: "pick", highlight: true, edge: 40, centre: "in", onPick: (h) => void latest.current(h) });
    return () => view()?.setInteraction(null);
  }, [view, latest]);
  // model değişince seçilen yerler eskir
  const model = useRef(stats);
  useEffect(() => {
    if (model.current === stats) return;
    model.current = stats;
    last.current++;
    setPicks([]);
  }, [stats]);
  const r = picks[picks.length - 1]?.round;
  useEffect(() => {
    const rounds = picks.flatMap((p) => p.round ?? []);
    const end = rounds[rounds.length - 1];
    view()?.setMeasure(end ? { points: [end.at], rounds, label: `Ø ${fmtNum(end.radius * 2, 2)} mm` } : null);
    return () => view()?.setMeasure(null);
  }, [picks, view]);
  const go = () => {
    const [first, ...more] = picks.map(({ point, normal }) => ({ point, normal }));
    if (first) void run({ op: "screwThread", ...first, diameter: size.screw, length: part ? long : 0, thread: size.thread, ...(more.length && { more }) });
  };
  const shafts = picks.flatMap((p) => (p.round && !p.round.hole ? p.round.radius * 2 : []));
  const thin = shafts.some((d) => d < size.screw - size.gap - 0.05);
  const thick = shafts.some((d) => d > size.screw + 0.3);
  const small = picks.some((p) => p.round?.hole && size.screw + size.gap <= p.round.radius * 2 + 0.01);
  const shallow = !small && picks.some((p) => p.round?.hole && p.round.radius * 2 > size.core + 0.1);
  return (
    <>
      {none && <span className="text-[12px] text-warn">{t.scNone}</span>}
      {picks.length > 0 && (
        <>
          {r && <Value label={r.hole ? t.scNut : t.scBolt}>{`Ø ${fmtNum(r.radius * 2, 2)} × ${fmtNum(r.length, 2)} mm`}</Value>}
          {size.fields}
          <div className="flex items-center justify-between gap-2">
            <Seg value={part ? 1 : 0} options={[{ v: 0, label: t.scAll }, { v: 1, label: t.scPart }]} onChange={(v) => setPart(v === 1)} />
            {part && <Num label={t.scLength} value={long} step={1} onChange={(v) => setLong(Math.max(0.5, v))} />}
          </div>
          {thin && <Hint>{t.scGrow}</Hint>}
          {thick && <Hint>{t.scTurn}</Hint>}
          {small && <Hint>{t.scSmall}</Hint>}
          {shallow && <Hint>{t.scShallow}</Hint>}
          <Picks n={picks.length} last={() => change(picks.slice(0, -1))} none={() => change([])} />
          <Apply disabled={busy || small} onClick={go} />
          <Hint>{size.screw < 6 ? t.drSmall : t.drThreadTip}</Hint>
        </>
      )}
      {!picks.length && <Hint>{t.hintThread}</Hint>}
    </>
  );
}

function Drill({ busy, run, view, toolHit, stale }: ToolProps) {
  const t = useT();
  const [from] = useState(() => resumedOp("drill"));
  const [dia, setDia] = useState(from && !from.thread ? from.diameter : 5);
  const [mode, setMode] = useState<"through" | "wall" | "blind">(!from || !from.depth ? "through" : from.depth < 0 ? "wall" : "blind");
  const [depth, setDepth] = useState(from && from.depth > 0 ? from.depth : 5);
  const [sides, setSides] = useState(from?.sides ?? 0);
  const [threaded, setThreaded] = useState(!!from?.thread);
  const size = useThreadSize(from?.thread ? { screw: from.diameter, ...from.thread } : null);
  const { screw, gap } = size;
  const [fill, setFill] = useState(!!from?.fill);
  const [centre, setCentre] = useCentre();
  /** birlikte açılacak yerler, tıklama sırasıyla */
  const [spots, setSpots] = useState<Spot[]>(() =>
    from ? [from, ...(from.more ?? [])].map((s) => ({ face: 0, point: new THREE.Vector3(...s.point), normal: new THREE.Vector3(...s.normal), filled: s.fill })) : toolHit ? [toolHit] : []
  );
  // son tıklanan yerde zaten bir delik var
  const last = spots[spots.length - 1];
  const mouth = last?.centre?.open ? last.centre : null;
  const wide = threaded ? screw + gap : dia;
  /** bu delikte alınacak malzeme kalmıyor */
  const loose = (h: Hit) => !fill && !!h.centre?.open && h.centre.shape === "round" && wide <= h.centre.size[0] + 0.01;
  const half = threaded && !fill && spots.some((h) => h.centre?.open && h.centre.shape === "round" && !loose(h) && h.centre.size[0] > size.core + 0.1);
  const canFill = spots.some((h) => (h.centre ? h.centre.open && h.centre.shape === "round" : h.filled));
  const tight = spots.some(loose);
  const drill = async (list: Spot[]) => {
    if (!list.length || list.some(loose)) return;
    const [first, ...more] = list.map((h) => ({ point: h.point.toArray(), normal: h.normal.toArray(), ...(fill && (h.centre ? h.centre.open && h.centre.shape === "round" : h.filled) && { fill: true }) }));
    if (await run({ op: "drill", ...first, diameter: threaded ? screw : dia, depth: mode === "through" ? 0 : mode === "wall" ? -1 : depth, sides: threaded ? 0 : sides, ...(threaded && { thread: size.thread }), ...(more.length && { more }) })) setSpots([]);
  };
  const change = (list: Spot[]) => {
    setSpots(list);
    if (list.length && !list.some(loose)) void drill(list);
    else stale?.();
  };
  /** seçilmiş yere yeniden tıklamak onu kaldırır */
  const toggle = (h: Hit) => {
    const near = (s: Spot) => s.point.distanceTo(h.point) < wide / 2 && s.normal.dot(h.normal) > 0.7;
    change(spots.some(near) ? spots.filter((s) => !near(s)) : [...spots, h]);
  };
  const latest = useLatest(toggle);
  useEffect(() => {
    view()?.setInteraction({
      kind: "pick",
      ring: (threaded ? screw : dia) / 2,
      centre: centre ? "in" : undefined,
      onPick: (h) => latest.current(h),
    });
    return () => view()?.setInteraction(null);
  }, [dia, threaded, screw, centre, view, latest]);
  useEffect(() => {
    view()?.setRounds(spots.map((h) => ({ at: h.point.toArray(), dir: h.normal.toArray(), radius: wide / 2 })));
    return () => view()?.setRounds([]);
  }, [spots, wide, view]);
  return (
    <>
      <Check label={t.drThread} value={threaded} def={false} onChange={setThreaded} />
      {threaded ? (
        <>
          {size.fields}
          <Hint>{screw < 6 ? t.drSmall : t.drThreadTip}</Hint>
        </>
      ) : (
        <>
          <Seg
            value={sides}
            def={0}
            options={[
              { v: 0, label: t.shapeCircle },
              { v: 4, label: t.shapeSquare },
              { v: 6, label: t.shapeHex },
            ]}
            onChange={setSides}
          />
          <Field label={t.optDiameter}>
            <Num label={t.optDiameter} value={dia} def={5} step={0.5} onChange={(v) => setDia(Math.max(0.2, v))} />
            <select aria-label={t.optScrewHole} className={SELECT} value={Object.keys(CLEARANCE).find((k) => CLEARANCE[k] === dia) ?? ""} onChange={(e) => setDia(CLEARANCE[e.target.value])}>
              <option value="" disabled>
                {t.optScrewHole}
              </option>
              {Object.keys(CLEARANCE).map((k) => (
                <option key={k}>{k}</option>
              ))}
            </select>
          </Field>
        </>
      )}
      <Seg
        value={mode}
        def="through"
        options={[
          { v: "through", label: t.optThrough },
          { v: "wall", label: t.optFirstWall },
          { v: "blind", label: t.optBlind },
        ]}
        onChange={setMode}
      />
      {mode === "blind" && (
        <Field label={t.optDepth}>
          <Num label={t.optDepth} value={depth} def={5} step={0.5} onChange={(v) => setDepth(Math.max(0.1, v))} />
        </Field>
      )}
      <Check label={t.centreOn} value={centre} def={true} onChange={setCentre} />
      {mouth && <Value label={t.drFound}>{mouth.shape === "round" ? `Ø ${fmtNum(mouth.size[0], 2)} mm` : `${fmtNum(mouth.size[0], 2)} × ${fmtNum(mouth.size[1], 2)} mm`}</Value>}
      {canFill && <Check label={t.drFill} value={fill} def={false} onChange={setFill} />}
      {mouth?.rough && !fill && <Hint>{t.drRough}</Hint>}
      {tight && !mouth?.rough && <Hint>{t.drLoose}</Hint>}
      {half && <Hint>{t.drHalf}</Hint>}
      <Picks n={spots.length} last={() => change(spots.slice(0, -1))} none={() => change([])} />
      {last && <Apply disabled={busy || tight} onClick={() => drill(spots)} />}
      <Hint>{t.hintDrill}</Hint>
    </>
  );
}

/** Yuvarlak yerin ölçüleri */
function RoundValues({ r }: { r: RoundInfo }) {
  const t = useT();
  const mm = (x: number) => `${fmtNum(x, 2)} mm`;
  return (
    <>
      <Value label={isFull(r) ? (r.hole ? t.roundHole : t.roundShaft) : t.roundPiece}>Ø {mm(r.radius * 2)}</Value>
      {!isFull(r) && <Value label={t.roundRadius}>{mm(r.radius)}</Value>}
      <Value label={t.roundLength}>{mm(r.length)}</Value>
    </>
  );
}

/** Ölç aracından gelen ikinci nokta */
let handed: Hit | null = null;

type RoundPick = Picked & { round: RoundInfo };
const fullRound = (x: Picked | "none" | null): x is RoundPick => !!x && x !== "none" && !!x.round && isFull(x.round);

/** Tek bir yerin ölçüsü (çap, kalınlık, yuva, yükseklik, delik yeri); modelin geri kalanı değişmez */
function ResizeRound({ stats, busy, run, view, toolHit, stale }: ToolProps) {
  const t = useT();
  const [oldDia] = useState(() => resumedOp("resizeRound"));
  const [oldGap] = useState(() => resumedOp("setDistance"));
  const [first, setFirst] = useState<Picked | "none" | null>(() => (oldGap ? { ...oldGap.a, round: null, across: [oldGap.b] } : null));
  /** `first` ile aynı çapa getirilecek öteki yuvarlak yerler, tıklama sırasıyla */
  const [picks, setPicks] = useState<RoundPick[]>([]);
  /** elle seçilen ikinci yer; yoksa karşı yüzeylerden `side` */
  const [second, setSecond] = useState<Place | null>(null);
  const [side, setSide] = useState(0);
  const [adding, setAdding] = useState(false);
  const [gap, setGap] = useState<Gap | null>(null);
  const [why, setWhy] = useState("");
  const [dia, setDia] = useState(oldDia?.diameter ?? 0);
  const [dist, setDist] = useState(oldGap?.distance ?? 0);
  const [moving, setMoving] = useState<DimMoving>(oldGap?.moving ?? "first");
  const last = useRef(0);
  const fresh = useRef(!oldGap);
  const choose = (l: RoundPick[]) => {
    setPicks(l.slice(0, -1));
    setFirst(l[l.length - 1] ?? null);
  };
  const pick = async (h: Hit, add: boolean) => {
    const n = ++last.current;
    stale?.();
    const p = await dimAt(h.face, h.point.toArray()).catch(() => null);
    if (n !== last.current) return;
    fresh.current = true;
    setAdding(false);
    if (add && p) return setSecond(p);
    setSecond(null);
    setSide(0);
    const now = [...picks, first].filter(fullRound);
    if (!second && now.length && fullRound(p)) {
      // yeniden tıklamak seçimi kaldırır
      const twin = (x: RoundPick) => Math.hypot(...x.round.center.map((v, i) => v - p.round.center[i])) < 0.05 && Math.abs(x.round.radius - p.round.radius) < 0.01;
      return choose(now.some(twin) ? now.filter((x) => !twin(x)) : [...now, p]);
    }
    setPicks([]);
    setFirst(p ?? "none");
    if (p?.round) setDia(+(p.round.radius * 2).toFixed(2));
  };
  const latest = useLatest((h: Hit) => pick(h, adding));
  useEffect(() => {
    view()?.setInteraction({ kind: "pick", highlight: true, edge: 40, onPick: (h) => void latest.current(h) });
    return () => view()?.setInteraction(null);
  }, [view, latest]);
  useEffect(() => {
    if (!toolHit) return;
    const b = handed;
    handed = null;
    void pick(toolHit, false).then(() => b && pick(b, true));
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [toolHit]);
  // model değişince seçilen yer eskir
  const model = useRef(stats);
  useEffect(() => {
    if (model.current === stats) return;
    model.current = stats;
    last.current++;
    setPicks([]);
    setFirst(null);
    setSecond(null);
    setAdding(false);
  }, [stats]);
  const a = first === "none" ? null : first;
  const b = second ?? a?.across[side] ?? null;
  useEffect(() => {
    let live = true;
    setGap(null);
    setWhy("");
    if (a && b)
      dimBetween(a, b).then(
        (g) => {
          if (!live) return;
          setGap(g);
          if (fresh.current) setDist(+g.distance.toFixed(2));
          fresh.current = true;
        },
        (e) => live && setWhy(String(e)),
      );
    return () => {
      live = false;
    };
  }, [a, b]);
  const r = a?.round && !second ? a.round : null;
  useEffect(() => {
    const v = view();
    if (r) v?.setMeasure({ points: [r.at], rounds: [...picks.map((p) => p.round), r], label: `Ø ${fmtNum(r.radius * 2, 2)} mm` });
    else if (a && gap) v?.setMeasure({ points: [gap.from, gap.to], rounds: a.round ? [a.round] : [], label: `${fmtNum(gap.distance, 2)} mm` });
    else v?.setMeasure(a ? { points: [a.point], label: "•" } : null);
    return () => v?.setMeasure(null);
  }, [a, r, picks, gap, view]);
  /** çapı değişecek yerler; zaten o çapta olanlar geçilir */
  const spots: Place[] = r
    ? [...picks.map((p) => p.round), r].filter((x) => isFull(x) && Math.abs(dia - x.radius * 2) > 0.004).map((x) => ({ point: x.at, normal: x.normal }))
    : !first && oldDia
      ? [{ point: oldDia.point, normal: oldDia.normal }, ...(oldDia.more ?? [])]
      : [];
  const canDia = !busy && spots.length > 0 && dia > 0.05;
  const goDia = () => {
    const [at, ...more] = spots;
    if (at) void run({ op: "resizeRound", ...at, diameter: dia, ...(more.length && { more }) });
  };
  const canGap = !busy && !!gap && dist >= 0.01 && Math.abs(dist - gap.distance) > 0.004;
  const goGap = () => a && b && void run({ op: "setDistance", a: { point: a.point, normal: a.normal }, b: { point: b.point, normal: b.normal }, distance: dist, moving });
  const kinds = { solid: t.dimSolid, empty: t.dimEmpty, step: t.dimStep, axis: t.dimAxis };
  return (
    <>
      {first === "none" && <span className="text-[12px] text-warn">{t.roundNone}</span>}
      {r && <RoundValues r={r} />}
      {r && !isFull(r) && <Hint>{t.roundPart}</Hint>}
      {((r && isFull(r)) || (!first && oldDia)) && (
        <>
          <Field label={t.roundNew}>
            <Num label={t.roundNew} value={dia} step={0.1} def={r ? +(r.radius * 2).toFixed(2) : undefined} onChange={(v) => setDia(Math.max(0, v))} onEnter={() => canDia && goDia()} />
            <select aria-label={t.optScrewHole} className={SELECT} value={Object.keys(CLEARANCE).find((k) => CLEARANCE[k] === dia) ?? ""} onChange={(e) => setDia(CLEARANCE[e.target.value])}>
              <option value="" disabled>
                {t.optScrewHole}
              </option>
              {Object.keys(CLEARANCE).map((k) => (
                <option key={k}>{k}</option>
              ))}
            </select>
          </Field>
          <Picks n={r ? picks.length + 1 : 0} last={() => choose([...picks])} none={() => choose([])} />
          <Apply disabled={!canDia} onClick={goDia} />
        </>
      )}
      {a && !second && !picks.length && a.across.length > 1 && (
        <Field label={t.dimWhich}>
          <Seg value={side} options={[{ v: 0, label: t.dimSolid }, { v: 1, label: t.dimEmpty }]} onChange={setSide} />
        </Field>
      )}
      {why && !(r && !isFull(r)) && <span className="text-[12px] text-warn">{why}</span>}
      {gap && !picks.length && (
        <>
          <Value label={kinds[gap.kind]}>{`${fmtNum(gap.distance, 2)} mm`}</Value>
          <Field label={t.dimNew}>
            <Num label={t.dimNew} value={dist} step={0.5} def={+gap.distance.toFixed(2)} onChange={(v) => setDist(Math.max(0, v))} onEnter={() => canGap && goGap()} />
          </Field>
          <Field label={t.dimMove}>
            <Seg value={moving} def="first" label={t.dimMove} options={[{ v: "first", label: t.dimFirst }, { v: "second", label: second ? t.dimSecond : t.dimAcross }, { v: "both", label: t.dimBoth }]} onChange={setMoving} />
          </Field>
          <Apply disabled={!canGap} onClick={goGap} />
        </>
      )}
      {a && !picks.length && (!a.round || isFull(a.round)) && <SmallBtn onClick={() => setAdding(!adding)}>{adding ? t.dimCancel : t.dimPick}</SmallBtn>}
      <Hint>{adding ? t.dimPicking : t.hintRound}</Hint>
    </>
  );
}

function Duplicate({ busy, run }: ToolProps) {
  const t = useT();
  const [count, setCount] = useState(resumedOp("duplicate")?.count ?? 1);
  const go = () => run({ op: "duplicate", count });
  return (
    <>
      <Field label={t.optCopies}>
        <Num label={t.optCopies} value={count} def={1} onChange={(v) => setCount(Math.min(100, Math.max(1, Math.round(v))))} onEnter={go} />
      </Field>
      <Apply label={t.apply} disabled={busy} onClick={go} />
      <SmallBtn disabled={busy} onClick={() => run({ op: "arrange" })}>
        {t.toolArrange}
      </SmallBtn>
    </>
  );
}

/** İki modelin birleşimi, farkı, kesişimi. Birinci model tabladaki seçimdir. */
function Bool({ kind, names, target, select, busy, run, done }: ToolProps & { kind: "union" | "subtract" | "intersect" }) {
  const t = useT();
  const n = names.length;
  const a = target ?? 0;
  /** -1: hepsi (yalnız kaynaştırmada) */
  const [second, setSecond] = useState(kind === "union" ? -1 : a ? 0 : 1);
  const [keep, setKeep] = useState(false);
  const all = kind === "union" && second < 0;
  const b = second >= 0 && second !== a && second < n ? second : a ? 0 : 1;
  useEffect(() => {
    // hangi modelin değişeceği tabladaki seçimle görünsün
    if (!all && target === null && n > 1) select(0);
  }, [all, target, n, select]);
  const list = (skip: number) => names.map((x, i) => i !== skip && <option key={i} value={i}>{`${i + 1}. ${x}`}</option>);
  const wide = `${SELECT} w-[170px]`;
  return (
    <>
      {n > 1 && (
        <>
          {!all && (
            <Field label={t.optModelA}>
              <select aria-label={t.optModelA} className={wide} value={a} onChange={(e) => select(+e.target.value)}>
                {list(-1)}
              </select>
            </Field>
          )}
          <Field label={kind === "union" ? t.optModelB : kind === "subtract" ? t.optModelCut : t.optModelC}>
            <select aria-label={t.optModelB} className={wide} value={all ? -1 : b} onChange={(e) => setSecond(+e.target.value)}>
              {kind === "union" && <option value={-1}>{t.allModels}</option>}
              {list(a)}
            </select>
          </Field>
          {!all && (
            <>
              <Check label={t.optKeepB} value={keep} onChange={setKeep} def={false} />
              <SmallBtn
                onClick={() => {
                  setSecond(a);
                  select(b);
                }}
              >
                {t.boolSwap}
              </SmallBtn>
            </>
          )}
        </>
      )}
      <Apply
        disabled={busy}
        onClick={async () => {
          if (await run({ op: "boolean", kind, a, b: all || n < 2 ? null : b, keep })) done();
        }}
      />
      <Hint>{kind === "union" ? t.hintUnion : kind === "subtract" ? t.hintSubtract : t.hintIntersect}</Hint>
    </>
  );
}

/** İki parçayı tıklanan yüzeylerinden birleştirir */
function JoinFaces({ stats, busy, run, view, done }: ToolProps) {
  const t = useT();
  const [edge, setEdge] = useState(lastEdge);
  const [areas, setAreas] = useState<{ seed: number; faces: Set<number> }[]>([]);
  const [fill, setFill] = useState(false);
  const [spin, setSpin] = useState(0);
  const [round, setRound] = useState(false);
  const [dia, setDia] = useState(10);
  const [center, setCenter] = useState(true);
  /** yuvarlak alanda tıklanan yerler: ilki yerinde kalan parçada */
  const [spots, setSpots] = useState<Hit[]>([]);
  useEffect(() => {
    setAreas([]);
    setSpots([]);
  }, [stats]);
  const biggest = Math.max(1, ...dimsOf(stats));
  useBrushKeys(setDia, 0.5, biggest);
  const at = center ? edge : undefined;
  useEffect(() => {
    if (!round) return;
    const v = view();
    if (!v) return;
    const areas = () => spots.map((h) => v.roundAt(h, dia / 2, at));
    v.setRounds(areas());
    v.setInteraction({
      kind: "pick",
      onHover: (h) => v.setRounds(areas(), h && v.roundAt(h, dia / 2, at)),
      onPick: (h) => {
        const p = new THREE.Vector3(...v.roundAt(h, dia / 2, at).at);
        const on = areas().findIndex((r) => p.distanceTo(new THREE.Vector3(...r.at)) < (center ? 1e-3 : dia / 2));
        setSpots(on >= 0 ? spots.filter((_, i) => i !== on) : [...spots.slice(0, 1), h]);
      },
    });
    return () => {
      v.setInteraction(null);
      v.setRounds([]);
    };
  }, [round, spots, dia, at, center, view]);
  useEffect(() => {
    if (round) return;
    const v = view();
    setAreas((a) => a.map(({ seed }) => ({ seed, faces: v!.sideOf(seed, edge) })));
    v?.setInteraction({
      kind: "pick",
      highlight: true,
      area: (h) => v.sideOf(h.face, edge),
      onPick: (h) => setAreas((a) => (a.some((x) => x.faces.has(h.face)) ? a.filter((x) => !x.faces.has(h.face)) : [...a, { seed: h.face, faces: v.sideOf(h.face, edge) }])),
    });
    return () => v?.setInteraction(null);
  }, [round, edge, view]);
  useEffect(() => {
    const all = new Set<number>();
    if (!round) for (const a of areas) for (const f of a.faces) all.add(f);
    view()?.setPicked(all);
  }, [round, areas, view]);
  const count = round ? spots.length : areas.length;
  useEffect(() => () => view()?.setPicked(null), [view]);
  return (
    <>
      <Seg
        value={fill ? 1 : 0}
        def={0}
        options={[
          { v: 0, label: t.joinMove },
          { v: 1, label: t.joinFill },
        ]}
        onChange={(v) => setFill(v === 1)}
      />
      <Seg
        value={round ? 1 : 0}
        def={0}
        options={[
          { v: 0, label: t.joinWhole },
          { v: 1, label: t.joinRound },
        ]}
        onChange={(v) => setRound(v === 1)}
      />
      {round && (
        <>
          <Field label={t.optDiameter}>
            <Num label={t.optDiameter} value={+dia.toFixed(2)} def={10} step={1} onChange={(v) => setDia(Math.min(biggest, Math.max(0.5, v)))} />
          </Field>
          <Check label={t.joinCenter} value={center} def={true} onChange={setCenter} />
        </>
      )}
      {(!round || center) && <EdgeAngle value={edge} onChange={setEdge} />}
      {!fill && (
        <Field label={t.partSpin}>
          <Num label={t.partSpin} value={spin} def={0} step={15} onChange={setSpin} />
        </Field>
      )}
      <div className="flex w-full items-center justify-between text-[12px]">
        {fmt(t.joinCount, { n: count })}
        <SmallBtn disabled={!count} onClick={() => (round ? setSpots([]) : setAreas([]))}>
          {t.measClear}
        </SmallBtn>
      </div>
      <Apply
        disabled={busy || count < 2}
        onClick={async () => {
          const v = view();
          const pick = round && v ? { faces: spots.map((h) => h.face), rounds: spots.map((h) => v.roundAt(h, dia / 2, at)) } : { faces: areas.map((a) => a.seed) };
          if (await run({ op: "joinFaces", ...pick, angle: edge, fill, spin: fill ? 0 : spin })) done();
        }}
      />
      <Hint>{count < 2 ? (count ? t.hintJoin2 : t.hintJoin1) : round ? (fill ? t.hintJoinRoundFill : t.hintJoinRoundMove) : fill ? t.hintJoinFill : t.hintJoinMove}</Hint>
    </>
  );
}

function FillHoles({ stats, busy, run }: ToolProps) {
  const t = useT();
  const [o, setO] = useState<{ rim: Rim; wall: number }>({ rim: "open", wall: RIM_WALL });
  return (
    <>
      <RimChoice {...o} set={(p) => setO({ ...o, ...p })} />
      <Apply disabled={busy || !stats.openEdges} onClick={() => run({ op: "fillHoles", rim: o.rim !== "open", wall: o.rim === "ends" ? o.wall : 0 })} />
      <Hint>{t.hintFillHoles}</Hint>
    </>
  );
}

function Hollow({ stats, busy, run }: ToolProps) {
  const t = useT();
  const [wall, setWall] = useState(resumedOp("hollow")?.wall ?? 2);
  const go = () => run({ op: "hollow", wall });
  return (
    <>
      <Field label={t.optWall}>
        <Num label={t.optWall} value={wall} def={2} step={0.2} onChange={(v) => setWall(Math.max(0.2, v))} onEnter={go} />
      </Field>
      <Apply disabled={busy || wall * 2 >= Math.min(...dimsOf(stats))} onClick={go} />
      <Hint>{t.hintHollow}</Hint>
    </>
  );
}

const Value = ({ label, children }: { label: string; children: ReactNode }) => (
  <Field label={label}>
    <b className="text-[13px] whitespace-nowrap text-fg tabular-nums">{children}</b>
  </Field>
);

function Measure({ stats, busy, run, view, target, names, open }: ToolProps) {
  const t = useT();
  /** iki nokta arasının olması gereken uzunluğu */
  const [real, setReal] = useState<number | null>(null);
  const [pts, setPts] = useState<Hit[]>([]);
  // model değişince noktalar geçersiz
  useEffect(() => setPts([]), [stats]);
  useEffect(() => {
    view()?.setInteraction({ kind: "pick", snap: true, centre: "near", onPick: (h) => setPts((p) => (p.length === 1 ? [...p, h] : [h])) });
    return () => view()?.setInteraction(null);
  }, [view]);
  const [a, b] = pts;
  /** noktaların bulunduğu yuvarlak yerler; henüz bilinmiyorsa tanımsız */
  const [found, setFound] = useState<(RoundInfo | null)[]>([]);
  useEffect(() => {
    let live = true;
    setFound([]);
    void Promise.all(pts.map((h) => roundAt(h.face, h.point.toArray()).catch(() => null))).then((x) => live && setFound(x));
    return () => {
      live = false;
    };
  }, [pts]);
  const rounds = found.filter((r) => r !== null);
  const round = a && !b ? rounds[0] : undefined;
  /** iki deliğin eksenleri arası; eksenler paralel değilse anlamsız */
  const apart = useMemo(() => {
    if (!b || rounds.length !== 2) return null;
    const [p, q] = rounds.map((r) => new THREE.Vector3(...r.axis));
    if (Math.abs(p.dot(q)) < 0.9998) return null;
    const d = new THREE.Vector3(...rounds[1].center).sub(new THREE.Vector3(...rounds[0].center));
    const gap = d.addScaledVector(p, -d.dot(p)).length();
    return gap > 0.005 ? gap : null;
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [found, b]);
  const wall = a && !b && !a.centre?.open ? view()?.thickness(a) : null;
  /** ortasına tıklanan dikdörtgen */
  const rect = a && !b && a.centre && a.centre.shape !== "round" ? a.centre.size : null;
  const dist = b && a.point.distanceTo(b.point);
  const mm = (x: number) => `${fmtNum(x, 2)} mm`;
  useEffect(() => setReal(null), [pts]);
  const factor = dist && real ? real / dist : 1;
  // ölçülen model seçili değilse yanlış model büyümesin
  const off = !!b && target !== null && [a, b].some((h) => view()?.objectAt(h.face) !== target);
  const canScale = !busy && !off && Math.abs(factor - 1) > 1e-5;
  const scale = () => run({ op: "scale", x: factor, y: factor, z: factor });
  useEffect(() => {
    const v = view();
    v?.setMeasure(a ? { points: pts.map((h) => h.point.toArray()), rounds, label: dist !== undefined ? mm(dist) : round ? `Ø ${mm(round.radius * 2)}` : wall ? `${t.measWall}: ${mm(wall)}` : "•" } : null);
    return () => v?.setMeasure(null);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [pts, view, dist, wall, t, a, found]);
  return (
    <>
      {dist !== undefined && (
        <>
          <Value label={t.measDistance}>{mm(dist)}</Value>
          {AXES.map((x, i) => (
            <Value key={x} label={x}>
              <span className={AXIS_COLORS[i]}>{fmtNum(Math.abs(b.point.getComponent(i) - a.point.getComponent(i)), 2)}</span>
            </Value>
          ))}
          {apart !== null && <Value label={t.roundAxes}>{mm(apart)}</Value>}
          <Value label={t.measAngle}>{fmtNum((a.normal.angleTo(b.normal) * 180) / Math.PI, 1)}°</Value>
          <div data-keep className="flex w-full flex-col gap-2 border-t border-line pt-2.5">
            <Field label={t.measReal}>
              <Num label={t.measReal} value={real ?? dist} step={1} onChange={(v) => setReal(Math.max(0, v))} onEnter={() => canScale && scale()} />
            </Field>
            <Hint>{off ? t.measOther : target === null && names.length > 1 ? t.measAll : t.measScaleTip}</Hint>
          </div>
          <Apply disabled={!canScale} onClick={scale} />
          <SmallBtn
            onClick={() => {
              handed = b;
              open("resizeRound", a);
            }}
          >
            {t.dimOnly}
          </SmallBtn>
        </>
      )}
      {rect && <Value label={t.measRect}>{`${fmtNum(rect[0], 2)} × ${fmtNum(rect[1], 2)} mm`}</Value>}
      {round && <RoundValues r={round} />}
      {round && isFull(round) && <SmallBtn onClick={() => open("resizeRound", a)}>{t.roundChange}</SmallBtn>}
      {wall != null && !round && <Value label={t.measWall}>{mm(wall)}</Value>}
      {a && <SmallBtn onClick={() => setPts([])}>{t.measClear}</SmallBtn>}
      <Hint>{t.hintMeasure}</Hint>
    </>
  );
}

/** `only`: tek fırçayla (Yumuşat aracının fırçası) */
function Sculpt({ stats, run, view, only }: ToolProps & { only?: SculptBrush }) {
  const t = useT();
  const diag = Math.hypot(...dimsOf(stats)) || 1;
  const [min, max] = [Math.max(diag / 200, 0.2), Math.max(diag / 3, 1)];
  const [radius, setRadius] = useState(() => +(diag / 14).toFixed(1) || 1);
  const [strength, setStrength] = useState(0.4);
  const [brush, setBrush] = useState<SculptBrush>(only ?? "raise");
  const latest = useLatest(run);
  useEffect(() => {
    view()?.setInteraction({ kind: "paint", grab: brush === "grab", radius, color: [31, 164, 99], onStroke: (points) => latest.current({ op: "sculpt", points, radius, strength, brush }) });
  }, [radius, strength, brush, view, latest]);
  useEffect(() => () => view()?.setInteraction(null), [view]);
  useBrushKeys(setRadius, min, max);
  const brushes: { v: SculptBrush; label: string }[] = [
    { v: "raise", label: t.brushRaise },
    { v: "carve", label: t.brushCarve },
    { v: "flatten", label: t.brushFlatten },
    { v: "smooth", label: t.brushSmooth },
    { v: "grab", label: t.brushGrab },
  ];
  return (
    <>
      {!only && <Seg value={brush} def="raise" options={brushes} onChange={setBrush} />}
      <Slider label={t.optRadius} value={radius} def={+(diag / 14).toFixed(1) || 1} onChange={setRadius} min={min} max={max} step={0.1} />
      {brush !== "grab" && <Slider label={t.optStrength} value={strength} def={0.4} onChange={setStrength} min={0.05} max={1} step={0.05} />}
      <Hint>{only ? t.hintSmoothBrush : t.hintSculpt}</Hint>
    </>
  );
}

/** Hamur: modelin bir yerini tutup sürükleyerek biçim verir */
function Clay({ stats, run, view }: ToolProps) {
  const t = useT();
  const diag = Math.hypot(...dimsOf(stats)) || 1;
  const [min, max] = [Math.max(diag / 100, 0.2), Math.max(diag, 1)];
  const [radius, setRadius] = useState(() => +(diag / 4).toFixed(1) || 1);
  const [mode, setMode] = useState<ClayKind>("bend");
  const [linked, setLinked] = useState(true);
  const latest = useLatest(run);
  useEffect(() => {
    view()?.setInteraction({ kind: "clay", mode, radius, linked, onStroke: (g) => latest.current({ op: "clay", ...g }) });
  }, [radius, mode, linked, view, latest]);
  useEffect(() => () => view()?.setInteraction(null), [view]);
  useBrushKeys(setRadius, min, max);
  const modes: { v: ClayKind; label: string }[] = [
    { v: "bend", label: t.clayBend },
    { v: "pull", label: t.clayPull },
    { v: "inflate", label: t.clayInflate },
    { v: "twist", label: t.clayTwist },
  ];
  return (
    <>
      <Seg value={mode} def="bend" options={modes} onChange={setMode} />
      <Slider label={t.clayReach} value={radius} def={+(diag / 4).toFixed(1) || 1} onChange={setRadius} min={min} max={max} step={0.1} />
      <Check label={t.clayLinked} value={linked} onChange={setLinked} def={true} />
      <Hint>{{ bend: t.hintClayBend, pull: t.hintClayPull, inflate: t.hintClayInflate, twist: t.hintClayTwist }[mode]}</Hint>
      <Hint>{t.hintClay}</Hint>
    </>
  );
}

/** Kenarlarla sınırlı alanları seçip boyar */
function FillRegion({ stats, busy, run, view, color, setColor }: ToolProps) {
  const t = useT();
  const [edge, setEdge] = useState(lastEdge);
  /** her alandan tıklanan yüz ve alanın yüzleri */
  const [areas, setAreas] = useState<{ seed: number; faces: Set<number> }[]>([]);
  // model değişince yüz numaraları geçersiz
  useEffect(() => setAreas([]), [stats]);
  useEffect(() => {
    const v = view();
    // açı değişince seçili alanlar aynı yerden yeniden bulunur
    setAreas((a) => a.map(({ seed }) => ({ seed, faces: v!.regionOf(seed, edge) })));
    v?.setInteraction({
      kind: "pick",
      highlight: true,
      edge,
      onPick: (h) => setAreas((a) => (a.some((x) => x.faces.has(h.face)) ? a.filter((x) => !x.faces.has(h.face)) : [...a, { seed: h.face, faces: v.regionOf(h.face, edge) }])),
    });
    return () => v?.setInteraction(null);
  }, [edge, view]);
  useEffect(() => {
    const all = new Set<number>();
    for (const a of areas) for (const f of a.faces) all.add(f);
    view()?.setPicked(all, color);
  }, [areas, color, view]);
  useEffect(() => () => view()?.setPicked(null), [view]);
  const go = () => run({ op: "fillRegion", faces: areas.map((a) => a.seed), angle: edge, color: hexToRgba(color) });
  const goRef = useLatest(() => areas.length && !busy && go());
  useEffect(() => {
    const key = (e: KeyboardEvent) => e.key === "Enter" && !(e.target instanceof HTMLButtonElement) && goRef.current();
    window.addEventListener("keydown", key);
    return () => window.removeEventListener("keydown", key);
  }, [goRef]);
  return (
    <>
      <Swatches value={color} onChange={setColor} />
      <EdgeAngle value={edge} onChange={setEdge} />
      <div className="flex w-full items-center justify-between text-[12px]">
        {fmt(t.regionCount, { n: areas.length })}
        <SmallBtn disabled={!areas.length} onClick={() => setAreas([])}>
          {t.measClear}
        </SmallBtn>
      </div>
      <Apply label={t.paintNow} disabled={busy || !areas.length} onClick={go} />
      <Hint>{t.hintFillRegion}</Hint>
    </>
  );
}

function Paint({ stats, run, view, color, setColor }: ToolProps) {
  const t = useT();
  const diag = Math.hypot(...dimsOf(stats)) || 1;
  const [min, max] = [Math.max(diag / 400, 0.1), Math.max(diag / 6, 1)];
  const [radius, setRadius] = useState(() => +(diag / 40).toFixed(1) || 1);
  const [limit, setLimit] = useState(false);
  const [edge, setEdge] = useState(lastEdge);
  const latest = useLatest(run);
  useEffect(() => {
    const c = hexToRgba(color);
    view()?.setInteraction({ kind: "paint", radius, color: [c[0], c[1], c[2]], onStroke: (points) => latest.current({ op: "paint", points, radius, color: c, limit: limit ? edge : undefined }) });
  }, [color, radius, limit, edge, view, latest]);
  useEffect(() => () => view()?.setInteraction(null), [view]);
  useBrushKeys(setRadius, min, max);
  return (
    <>
      <Swatches value={color} onChange={setColor} />
      <Slider label={t.optRadius} value={radius} def={+(diag / 40).toFixed(1) || 1} onChange={setRadius} min={min} max={max} step={0.1} />
      <Check label={t.optLimit} value={limit} onChange={setLimit} def={false} />
      {limit && <EdgeAngle value={edge} onChange={setEdge} />}
      <Hint>{t.hintPaint}</Hint>
    </>
  );
}

/** Yüzeyden yatır: oturabileceği yüzeyler saydam görünür, tıklanan tablaya gelir */
function LayFlat({ stats, target, run, view }: ToolProps) {
  const t = useT();
  const latest = useLatest(run);
  const [list, setList] = useState<Rest[] | null>(null);
  const [error, setError] = useState("");
  useEffect(() => {
    let live = true;
    setList(null);
    setError("");
    restFaces(target)
      .then((x) => live && setList(x))
      .catch((e) => live && setError(String(e)));
    return () => {
      live = false;
    };
  }, [stats, target]);
  useEffect(() => {
    view()?.setInteraction({ kind: "rest", list: list ?? [], onPick: ({ dir, point }) => latest.current({ op: "layDir", dir, point }) });
    return () => view()?.setInteraction(null);
  }, [list, view, latest]);
  if (error) return <span className="text-[12px] text-bad">{error}</span>;
  return list ? <Hint>{list.length ? t.hintLayFlat : t.hintNoRest}</Hint> : <Waiting text={t.waitRest} />;
}

/** Tıklanan parçayı boyar */
function FillShell({ run, view, color, setColor }: ToolProps) {
  const t = useT();
  const latest = useLatest(run);
  useEffect(() => {
    view()?.setInteraction({ kind: "pick", onPick: (h) => latest.current({ op: "fillShell", face: h.face, color: hexToRgba(color) }) });
    return () => view()?.setInteraction(null);
  }, [color, view, latest]);
  return (
    <>
      <Swatches value={color} onChange={setColor} />
      <Hint>{t.hintFillShell}</Hint>
    </>
  );
}

/** Model üstü etkileşimi olmayan araçlar */
function Simple(p: ToolProps & { id: string }) {
  const { id, stats, busy, run, color, setColor } = p;
  const t = useT();
  const [from] = useState(() => ({ shells: resumedOp("removeSmallShells"), smooth: resumedOp("smooth"), sharpen: resumedOp("sharpen"), decimate: resumedOp("decimate") }));
  const [pct, setPct] = useState(from.shells && from.shells.percent < 100 ? from.shells.percent : 5);
  const [largest, setLargest] = useState(from.shells?.percent === 100);
  const [iters, setIters] = useState(from.smooth?.iterations ?? 5);
  const [strength, setStrength] = useState(from.smooth?.strength ?? 0.5);
  const [keep, setKeep] = useState(!from.smooth || from.smooth.keep != null);
  const [edge, setEdge] = useState(from.smooth?.keep ?? lastEdge);
  const [amount, setAmount] = useState(from.sharpen?.amount ?? 0.6);
  const [ratio, setRatio] = useState(from.decimate ? Math.round(from.decimate.ratio * 100) : 50);
  const area = useArea({ stats, view: p.view, stale: p.stale, fixed: !["sharpen", "decimate", "subdivide"].includes(id) || !!(from.sharpen || from.decimate) });
  const [brush, setBrush] = useState(false);
  const region = (action: RegionAction) => run({ op: "region", ranges: toRanges(area.sel), action });
  switch (id) {
    case "mirror":
      return (
        <Field label={t.optAxis}>
          <div className="flex gap-1">
            {AXES.map((a, i) => (
              <SmallBtn key={a} disabled={busy} onClick={() => run({ op: "mirror", axis: i })}>
                {a}
              </SmallBtn>
            ))}
          </div>
        </Field>
      );
    case "removeShells":
      return (
        <>
          {!largest && <Slider label={t.optThreshold} value={pct} def={5} onChange={setPct} min={1} max={90} step={1} unit="%" />}
          <Check label={t.optKeepLargest} value={largest} onChange={setLargest} def={false} />
          <Apply disabled={busy} onClick={() => run({ op: "removeSmallShells", percent: largest ? 100 : pct })} />
        </>
      );
    case "smooth":
      if (brush)
        return (
          <>
            <Where on set={setBrush} />
            <Sculpt {...p} only="smooth" />
          </>
        );
      return (
        <>
          {!from.smooth && <Where on={false} set={setBrush} />}
          <Slider label={t.optIterations} value={iters} def={5} onChange={setIters} min={1} max={50} step={1} />
          <Slider label={t.optStrength} value={strength} def={0.5} onChange={setStrength} min={0.1} max={0.7} step={0.05} />
          <Check label={t.optKeepEdges} value={keep} onChange={setKeep} def={true} />
          {keep && <EdgeAngle value={edge} onChange={setEdge} />}
          <Apply disabled={busy} onClick={() => run({ op: "smooth", iterations: iters, strength, keep: keep ? edge : undefined })} />
        </>
      );
    case "sharpen":
      return (
        <>
          {area.ui}
          <Slider label={t.optAmount} value={amount} def={0.6} onChange={setAmount} min={0.1} max={2} step={0.05} />
          <Apply disabled={busy || area.empty} onClick={() => (area.on ? region({ kind: "sharpen", amount }) : run({ op: "sharpen", amount }))} />
        </>
      );
    case "decimate":
      return (
        <>
          {area.ui}
          <Slider label={t.optTarget} value={ratio} def={50} onChange={setRatio} min={5} max={95} step={1} unit="%" />
          <span className="text-[12px] text-muted tabular-nums">
            {fmtInt(stats.faces)} → {fmtInt(Math.round(area.on ? stats.faces - area.sel.size * (1 - ratio / 100) : (stats.faces * ratio) / 100))}
          </span>
          <Apply disabled={busy || area.empty} onClick={() => (area.on ? region({ kind: "decimate", ratio: ratio / 100 }) : run({ op: "decimate", ratio: ratio / 100 }))} />
          <Hint>{t.hintDecimate}</Hint>
        </>
      );
    case "subdivide":
      return (
        <>
          {area.ui}
          <span className="text-[12px] text-muted tabular-nums">
            {fmtInt(stats.faces)} → {fmtInt(area.on ? stats.faces + area.sel.size * 3 : stats.faces * 4)}
          </span>
          <Apply disabled={busy || area.empty} onClick={() => (area.on ? region({ kind: "subdivide" }) : run({ op: "subdivide" }))} />
          <Hint>{t.hintSubdivide}</Hint>
        </>
      );
    case "fillHoles":
      return (
        <>
          <Field label={t.openEdges}>{fmtInt(stats.openEdges)}</Field>
          <FillHoles {...p} />
        </>
      );
    case "fixNormals":
    case "flipAll":
      return (
        <>
          <Apply disabled={busy} onClick={() => run({ op: id })} />
          <Hint>{id === "flipAll" ? t.hintFlipAll : t.hintFixNormals}</Hint>
        </>
      );
    case "fillColor":
      return (
        <>
          <Swatches value={color} onChange={setColor} />
          <Apply disabled={busy} onClick={() => run({ op: "fillColor", color: hexToRgba(color) })} />
        </>
      );
    default:
      return null;
  }
}

/** Nokta bulutunda da çalışan araçlar */
const CLOUD_TOOLS = ["move", "rotate", "scale", "mirror", "duplicate", "shape", "section", "reconstruct"];

function Options({ id, ...p }: ToolProps & { id: string }) {
  const t = useT();
  if (isCloud(p.stats) && !CLOUD_TOOLS.includes(id)) return <Hint>{t.scanFirst}</Hint>;
  switch (id) {
    case "move":
    case "rotate":
      return <MoveRotate key={id} kind={id} {...p} />;
    case "scale":
      return <Scale {...p} />;
    case "cut":
      return <Cut key={`${p.cutAt}/${p.target}`} {...p} />;
    case "pushPull":
      return <PushPull key={p.toolHit?.face} {...p} />;
    case "drill":
      return <Drill {...p} />;
    case "thread":
      return <ThreadTool {...p} />;
    case "resizeRound":
      return <ResizeRound {...p} />;
    case "printCheck":
      return <PrintCheck {...p} />;
    case "duplicate":
      return <Duplicate {...p} />;
    case "hollow":
      return <Hollow {...p} />;
    case "measure":
      return <Measure {...p} />;
    case "clay":
      return <Clay {...p} />;
    case "sculpt":
      return <Sculpt {...p} />;
    case "union":
    case "subtract":
    case "intersect":
      return <Bool key={id} kind={id} {...p} />;
    case "fillRegion":
      return <FillRegion {...p} />;
    case "paint":
      return <Paint {...p} />;
    case "autoOrient":
      return <AutoOrient {...p} />;
    case "support":
      return <SupportTool {...p} />;
    case "layFlat":
      return <LayFlat {...p} />;
    case "fillShell":
      return <FillShell {...p} />;
    case "heal":
      return <Heal {...p} />;
    case "splitPlate":
      return <PlateSplit {...p} />;
    case "mend":
      return <Mend {...p} />;
    case "defects":
      return <Defects {...p} />;
    case "closeHole":
      return <CloseHole {...p} />;
    case "select":
      return <SelectFaces {...p} />;
    case "repair":
      return <Repair {...p} />;
    case "remesh":
      return <Remesh key={p.stats.faces} {...p} />;
    case "reconstruct":
      return <Reconstruct {...p} />;
    case "solidify":
      return <Solidify {...p} />;
    case "shape":
      return <Shape key={`${id}/${partKey()}`} first="new" {...p} />;
    case "texture":
      return <Texture {...p} />;
    case "deform":
      return <Deform {...p} />;
    case "section":
      return <Section {...p} />;
    case "overhang":
      return <Overhang {...p} />;
    case "thickness":
    case "thicken":
      return <Thickness {...p} />;
    case "partAdd":
      return <Shape key={`${id}/${partKey()}`} first="add" {...p} />;
    case "partCut":
      return <Shape key={`${id}/${partKey()}`} first="cut" {...p} />;
    case "text":
      return <TextPart key={partKey()} {...p} />;
    case "svgPart":
      return <SvgPart key={partKey()} {...p} />;
    case "joinFaces":
      return <JoinFaces {...p} />;
    default:
      return <Simple id={id} {...p} />;
  }
}

/** Panelin ayar kaydı ve "Varsayılana dön": ayarlar tek tek sıfırlanır, model değişmez */
function useDefaults() {
  const [any, setAny] = useState(false);
  const [hub] = useState<Defaults>(() => {
    const items = new Map<string, () => void>();
    return { items, sync: () => setAny(items.size > 0) };
  });
  const reset = () => {
    // bir ayar sıfırlanınca başkaları görünebilir; her adım öncekinin sonucunu görmeli
    for (let round = 0; round < 3 && hub.items.size; round++) for (const id of [...hub.items.keys()]) flushSync(() => hub.items.get(id)?.());
  };
  return { any, hub, reset };
}

/** Seçili aracın ayar paneli: görüntüleyicinin sol üstünde yüzer, araç yokken görünmez */
export function OptionsPanel({ active, ...p }: ToolProps & { active: string | null }) {
  const t = useT();
  const tool = toolById(active);
  const { any, hub, reset } = useDefaults();
  if (!tool) return null;
  return (
    <section aria-label={t[tool.key]} style={{ "--paint": p.color } as CSSProperties} className="glass absolute top-3 left-3 z-10 flex max-h-[calc(100%-24px)] w-[300px] flex-col rounded-lg shadow-lg">
      <header className="flex shrink-0 items-center gap-2 border-b border-line py-1 pr-1 pl-3 font-semibold">
        <ToolArt id={tool.id} size={20} />
        <span className="min-w-0 flex-1 truncate">{t[tool.key]}</span>
        {any && (
          <button
            type="button"
            title={t.resetTip}
            onClick={() => {
              p.stale?.();
              reset();
            }}
            className="flex h-6 shrink-0 items-center gap-1 rounded px-1.5 text-[11.5px] font-medium whitespace-nowrap text-warn transition hover:bg-panel2 hover:text-fg"
          >
            <RotateCcw size={12} /> {t.resetAll}
          </button>
        )}
        <IconButton icon={X} label={`${t.closeTool} (Esc)`} onClick={p.done} />
      </header>
      <div
        className="flex min-h-0 flex-col items-start gap-2.5 overflow-y-auto p-3"
        onInputCapture={(e) => !(e.target as Element).closest("[data-keep]") && p.stale?.()}
        onClickCapture={(e) => {
          const b = (e.target as Element).closest("button");
          if (b && !b.closest("[data-apply], [data-keep]")) p.stale?.();
        }}
      >
        <DefaultsContext.Provider value={hub}>
          <Options key={memoKey()} id={tool.id} {...p} />
        </DefaultsContext.Provider>
      </div>
    </section>
  );
}
