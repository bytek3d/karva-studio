import { useEffect, useRef, useState } from "react";
import * as THREE from "three";
import { fmt, useT } from "../lib/i18n";
import { SELECT_MAX, selectLimit } from "../lib/limits";
import { hexToRgba } from "../lib/tools";
import { findDefects, isCloud, RIM_WALL, type MendWay, type MeshStats, type RepairOptions, type RegionAction, type Vec3 } from "../lib/api";
import { resumedOp } from "../lib/memo";
import type { Hit } from "../lib/scene";
import { toRanges } from "../lib/topology";
import { Apply, Check, dimsOf, EdgeAngle, Field, Hint, lastEdge, Num, Picks, Seg, Slider, SmallBtn, useBrushKeys, useLatest, type Rim, RimChoice } from "./controls";
import { Waiting } from "./Waiting";
import { useArea } from "./AreaBrush";
import { fmtInt } from "../lib/format";
import type { ToolProps } from "./OptionsPanel";

const diagOf = (s: MeshStats) => Math.hypot(...dimsOf(s)) || 1;
/** Ortalama üçgen kenarı: eşkenar varsayımıyla alandan */
const meanEdge = (s: MeshStats) => Math.sqrt(s.area / Math.max(s.faces, 1) / 0.433) || 1;
const nice = (v: number) => +v.toPrecision(2);

/** Son kullanılan onarım ayarı (oturum boyunca); kapalı adımın sayısı da hatırlanır */
const REPAIR = { weld: true, tol: 0.001, clean: true, orient: true, holes: true, limit: false, maxHole: 10, small: false, percent: 5, keep: false, rim: "open" as Rim, wall: RIM_WALL };
let lastRepair = REPAIR;

/** Otomatik onarım: önce sorunlar ve adımlar gösterilir, "Onar"a basınca uygulanır */
export function Repair({ stats, busy, run }: ToolProps) {
  const t = useT();
  const [o, setO] = useState(() => {
    const x = resumedOp("repair")?.options;
    if (!x) return lastRepair;
    return { ...lastRepair, weld: x.weld > 0, tol: x.weld || lastRepair.tol, clean: x.clean, orient: x.orient, holes: x.holes, limit: x.maxHole > 0, maxHole: x.maxHole || lastRepair.maxHole, small: x.smallShells > 0, percent: x.smallShells || lastRepair.percent, keep: !!x.keepSurface, rim: (x.rimWall ? "ends" : (x.closeRim ?? true) ? "full" : "open") as Rim, wall: x.rimWall || lastRepair.wall };
  });
  const set = (p: Partial<typeof o>) => setO((lastRepair = { ...o, ...p }));
  const issues = (
    [
      [t.openEdges, stats.openEdges],
      [t.nonManifold, stats.nonManifoldEdges],
      [t.flipped, stats.flippedEdges],
      [t.repDegenerate, stats.degenerateFaces],
    ] as [string, number][]
  ).filter((x) => x[1] > 0);
  const check = (label: string, key: "weld" | "clean" | "orient" | "holes" | "limit" | "small" | "keep") => <Check key={key} label={label} value={o[key]} onChange={(v) => set({ [key]: v })} def={REPAIR[key]} />;
  const options: RepairOptions = {
    weld: o.weld ? o.tol : 0,
    clean: o.clean,
    orient: o.orient,
    holes: o.holes,
    maxHole: o.holes && o.limit ? o.maxHole : 0,
    smallShells: o.small ? o.percent : 0,
    keepSurface: o.keep,
    closeRim: o.holes && o.rim !== "open",
    rimWall: o.holes && o.rim === "ends" ? o.wall : 0,
  };
  return (
    <>
      <div className="w-full rounded border border-line bg-panel2 p-2 text-[12px]">
        {issues.length
          ? issues.map(([k, n]) => (
              <div key={k} className="flex justify-between">
                <span className="text-muted">{k}</span>
                <span className="text-bad tabular-nums">{fmtInt(n)}</span>
              </div>
            ))
          : t.repClean}
      </div>
      {check(t.repKeep, "keep")}
      {o.keep && <Hint>{t.repKeepTip}</Hint>}
      {check(t.repWeld, "weld")}
      {o.weld && <Slider label={t.repTol} value={o.tol * 1000} def={1} onChange={(v) => set({ tol: v / 1000 })} min={1} max={200} step={1} unit=" µm" />}
      {check(t.repFaces2, "clean")}
      {check(t.repOrient, "orient")}
      {check(t.toolFillHoles, "holes")}
      {o.holes && stats.openEdges > 0 && <RimChoice rim={o.rim} wall={o.wall} set={set} />}
      {o.holes && check(t.repLimit, "limit")}
      {o.holes && o.limit && (
        <Field label={t.repMaxHole}>
          <Num label={t.repMaxHole} value={o.maxHole} def={10} onChange={(v) => set({ maxHole: Math.max(0.1, v) })} />
        </Field>
      )}
      {check(t.toolRemoveShells, "small")}
      {o.small && <Slider label={t.optThreshold} value={o.percent} def={5} onChange={(percent) => set({ percent })} min={1} max={90} step={1} unit="%" />}
      <Apply disabled={busy || !(o.weld || o.clean || o.orient || o.holes || o.small)} onClick={() => run({ op: "repair", options })} />
      <Hint>{t.hintRepair}</Hint>
    </>
  );
}

/** Kırık ya da kopuk yeri tamamlar: önce kırık yüzey boyanır, sonra yol seçilir */
export function Mend({ stats, busy, run, view }: ToolProps) {
  const t = useT();
  const diag = diagOf(stats);
  const [min, max] = [Math.max(diag / 400, 0.1), Math.max(diag / 4, 1)];
  const [radius, setRadius] = useState(() => nice(diag / 25));
  const [way, setWay] = useState<MendWay["kind"]>("auto");
  const [sel, setSel] = useState<Set<number>>(() => new Set());
  const [step, setStep] = useState<"paint" | "sketch">("paint");
  const [shape, setShape] = useState<{ points: Vec3[]; dir: Vec3 } | null>(null);
  useBrushKeys(setRadius, min, max);
  const sketch = way === "draw" && step === "sketch" && sel.size > 0;
  useEffect(() => {
    setSel(new Set());
    setShape(null);
    setStep("paint");
  }, [stats]);
  useEffect(() => view()?.setPicked(sel, "#e5484d", 0.6), [sel, view]);
  useEffect(() => () => view()?.setPicked(null), [view]);
  useEffect(() => {
    const v = view();
    if (!v) return;
    if (sketch) {
      const c = new THREE.Vector3();
      for (const f of sel) c.add(v.faceHit(f)?.point ?? c);
      v.setInteraction({ kind: "draw", center: c.divideScalar(sel.size).toArray(), onChange: (points, dir) => setShape({ points, dir }) });
    } else {
      v.setInteraction({
        kind: "paint",
        once: true,
        radius,
        color: [229, 72, 77],
        onStroke: (pts, faces, e) => {
          const topo = v.topology();
          if (!topo) return;
          setSel((s) => {
            const out = new Set(s);
            pts.forEach((q, i) => {
              const at = new THREE.Vector3(...q);
              for (const f of topo.blob(faces[i], at, radius)) {
                // yandaki sağlam yüzeyin büyük üçgenleri fırçaya değdi diye alınmasın
                if (f !== faces[i] && topo.middle(f).distanceTo(at) > radius) continue;
                if (e.ctrlKey) out.delete(f);
                else out.add(f);
              }
            });
            return out;
          });
        },
      });
    }
    return () => v.setInteraction(null);
  }, [sketch, sel, radius, view]);
  if (!view()?.topology()) return <Hint>{fmt(t.selTooBig, { n: selectLimit(), max: SELECT_MAX })}</Hint>;
  const clear = () => {
    if (sketch) {
      view()?.clearDrawing();
      setShape(null);
    } else setSel(new Set());
  };
  const plan: MendWay | null = way !== "draw" ? { kind: way } : shape && shape.points.length > 2 ? { kind: "draw", ...shape } : null;
  return (
    <>
      <Field label={t.mendWay}>
        <Seg value={way} def="auto" label={t.mendWay} options={[{ v: "auto", label: t.mendAuto }, { v: "mirror", label: t.mendMirror }, { v: "around", label: t.mendAround }, { v: "draw", label: t.mendDraw }]} onChange={setWay} />
      </Field>
      <Hint>{{ auto: t.mendTipAuto, mirror: t.mendTipMirror, around: t.mendTipAround, draw: t.mendTipDraw }[way]}</Hint>
      {way === "draw" && <Seg value={sketch ? "sketch" : "paint"} options={[{ v: "paint", label: t.mendPaint }, { v: "sketch", label: t.mendSketch }]} onChange={(s) => setStep(s as "paint" | "sketch")} />}
      {!sketch && <Slider label={t.optHealSize} value={radius} def={nice(diag / 25)} onChange={setRadius} min={min} max={max} step={0.05} nudge={0.1} unit=" mm" />}
      {!sketch && <Hint>{t.mendStep1}</Hint>}
      <SmallBtn disabled={sketch ? !shape : !sel.size} onClick={clear}>
        {t.mendClear}
      </SmallBtn>
      <Apply disabled={busy || !sel.size || !plan} onClick={() => run({ op: "region", ranges: toRanges(sel), action: { kind: "mend", way: plan! } })} />
    </>
  );
}

/** Tıklanan bozuk yeri çevresine göre onarır */
export function Heal({ stats, busy, run, view }: ToolProps) {
  const t = useT();
  const diag = diagOf(stats);
  const [min, max] = [Math.max(diag / 400, 0.1), Math.max(diag / 5, 1)];
  const [radius, setRadius] = useState(() => nice(diag / 25));
  const [auto, setAuto] = useState(true);
  useBrushKeys(setRadius, min, max);
  /** önizlemede biriken alan: her darbe eklenir, uygulanınca ya da vazgeçilince boşalır */
  const sel = useRef(new Set<number>());
  const turn = useRef(0);
  const latest = useLatest(async (faces: Set<number>) => {
    if (busy || !faces.size) return;
    faces.forEach((f) => sel.current.add(f));
    const n = ++turn.current;
    await run({ op: "region", ranges: toRanges(sel.current), action: { kind: "heal" } });
    if (n === turn.current) sel.current.clear();
  });
  useEffect(() => sel.current.clear(), [stats]);
  useEffect(() => {
    const v = view();
    if (!v) return;
    const area = (h: Hit) => {
      const topo = v.topology();
      if (!topo) return new Set([h.face]);
      return auto ? topo.defect(h.face, h.point, radius) : topo.blob(h.face, h.point, radius);
    };
    // sol tuş fırçadır, modelin üstünde döndürmez; boşluktan sürüklemek döndürür
    v.setInteraction({
      kind: "paint",
      once: true,
      radius,
      color: [31, 164, 99],
      area,
      onStroke: (pts, faces) => {
        const all = new Set<number>();
        pts.forEach((q, i) => {
          // aynı bozuk yerin üstünde gezinirken alan bir kez aranır
          if (auto && all.has(faces[i])) return;
          const point = new THREE.Vector3(...q);
          area({ face: faces[i], point, normal: point }).forEach((f) => all.add(f));
        });
        latest.current(all);
      },
    });
    return () => v.setInteraction(null);
  }, [radius, auto, view, latest]);
  return (
    <>
      <Seg
        value={auto ? 1 : 0}
        def={1}
        options={[
          { v: 1, label: t.healAuto },
          { v: 0, label: t.healSize },
        ]}
        onChange={(v) => setAuto(v === 1)}
      />
      <div data-keep className="w-full">
        <Slider label={t.optHealSize} value={radius} def={nice(diag / 25)} onChange={setRadius} min={min} max={max} step={0.05} nudge={0.1} unit=" mm" />
      </div>
      <Hint>{t.hintHeal}</Hint>
    </>
  );
}

/** Bozuk yerleri arar; tek tek gezilip onarılır ya da hepsi birden */
export function Defects({ stats, busy, run, view }: ToolProps) {
  const t = useT();
  const [angle, setAngle] = useState(30);
  const [list, setList] = useState<number[][] | null>(null);
  const [at, setAt] = useState(0);
  // açılışta, eşik değişince ve her onarımdan sonra yeniden aranır
  useEffect(() => {
    let live = true;
    setList(null);
    const id = window.setTimeout(async () => {
      const d = await findDefects(angle).catch(() => []);
      if (!live) return;
      setList(d);
      setAt(0);
    }, 200);
    return () => {
      live = false;
      window.clearTimeout(id);
    };
  }, [stats, angle]);
  useEffect(() => {
    view()?.setPicked(list ? new Set(list.flat()) : null, "#e5484d", 0.6);
  }, [list, view]);
  useEffect(() => () => view()?.setPicked(null), [view]);
  const i = Math.min(at, (list?.length ?? 1) - 1);
  const cur = list?.[i];
  const go = (k: number) => {
    if (!list?.length) return;
    const n = (k + list.length) % list.length;
    setAt(n);
    view()?.focus(list[n]);
  };
  const heal = (d: number[][]) => run({ op: "region", ranges: toRanges(new Set(d.flat())), action: { kind: "heal" } });
  return (
    <>
      <Slider label={t.optSensitive} value={angle} def={30} onChange={setAngle} min={10} max={80} step={5} unit="°" />
      {!list && <Waiting text={t.waitDefects} />}
      <div className="w-full text-[12.5px] font-medium">{!list ? null : list.length ? fmt(t.defectsFound, { n: list.length }) : t.defectsNone}</div>
      {!!list?.length && cur && (
        <>
          <div className="flex w-full items-center justify-between">
            <SmallBtn onClick={() => go(i - 1)}>‹</SmallBtn>
            <button type="button" className="text-[12px] tabular-nums hover:text-accent" onClick={() => go(i)}>
              {fmt(t.defectAt, { i: i + 1, n: list.length })}
            </button>
            <SmallBtn onClick={() => go(i + 1)}>›</SmallBtn>
          </div>
          <div className="flex gap-1">
            <SmallBtn disabled={busy} onClick={() => heal([cur])}>
              {t.defectsOne}
            </SmallBtn>
            <SmallBtn onClick={() => setList(list.filter((d) => d !== cur))}>{t.defectsSkip}</SmallBtn>
          </div>
          <Apply label={t.defectsAll} disabled={busy} onClick={() => heal(list)} />
        </>
      )}
      <Hint>{t.hintDefects}</Hint>
    </>
  );
}

/** Açık kenarları gösterir, tıklanan deliği kapatır */
export function CloseHole({ stats, busy, run, view, stale }: ToolProps) {
  const t = useT();
  const [flat, setFlat] = useState(false);
  const [count, setCount] = useState(0);
  /** birlikte kapanacak delikler, tıklama sırasıyla */
  const [picks, setPicks] = useState<Vec3[]>([]);
  const go = ([point, ...more]: Vec3[]) => point && void run({ op: "closeHole", point, flat, ...(more.length && { more }) });
  const change = (l: Vec3[]) => {
    setPicks(l);
    if (l.length) go(l);
    else stale?.();
  };
  const latest = useLatest((p: Vec3) => {
    const at = String(p);
    if (!busy) change(picks.some((x) => String(x) === at) ? picks.filter((x) => String(x) !== at) : [...picks, p]);
  });
  useEffect(() => {
    setPicks([]);
    setCount(view()?.showHoles(true) ?? 0);
  }, [stats, view]);
  useEffect(() => {
    const v = view();
    v?.setInteraction({ kind: "hole", onPick: (p) => latest.current(p) });
    return () => {
      v?.setInteraction(null);
      v?.showHoles(false);
    };
  }, [view, latest]);
  return (
    <>
      <Seg
        value={flat ? 1 : 0}
        def={0}
        options={[
          { v: 0, label: t.holeCurved },
          { v: 1, label: t.holeFlat },
        ]}
        onChange={(v) => setFlat(v === 1)}
      />
      <div className="text-[12.5px] font-medium">{count ? fmt(t.holeCount, { n: count }) : t.holeNone}</div>
      <Picks n={picks.length} last={() => change(picks.slice(0, -1))} none={() => change([])} />
      {picks.length > 0 && <Apply disabled={busy} onClick={() => go(picks)} />}
      <SmallBtn disabled={busy || !count} onClick={() => run({ op: "fillHoles", rim: false })}>
        {t.toolFillHoles}
      </SmallBtn>
      <Hint>{t.hintCloseHole}</Hint>
    </>
  );
}

type SelMode = "brush" | "area" | "part";

/** Yüz seçimi ve seçime uygulanan işlemler */
export function SelectFaces({ stats, busy, run, view, color, names }: ToolProps) {
  const t = useT();
  const diag = diagOf(stats);
  const [min, max] = [Math.max(diag / 400, 0.1), Math.max(diag / 4, 1)];
  const [mode, setMode] = useState<SelMode>("brush");
  const [sub, setSub] = useState(false);
  const [radius, setRadius] = useState(() => nice(diag / 25));
  const [edge, setEdge] = useState(lastEdge);
  const [sel, setSel] = useState<Set<number>>(() => new Set());
  const [dist, setDist] = useState(2);
  const [straight, setStraight] = useState(true);
  useBrushKeys(setRadius, min, max);

  // işlem yüz numaralarını değiştirmediyse seçim durur, yoksa boşalır
  const keep = useRef(false);
  useEffect(() => {
    setSel((s) => new Set(keep.current ? s : []));
    keep.current = false;
  }, [stats]);
  useEffect(() => view()?.setPicked(sel, "#1fa463", 0.55), [sel, view]);
  useEffect(() => () => view()?.setPicked(null), [view]);

  useEffect(() => {
    const v = view();
    if (!v) return;
    const put = (faces: Set<number>, remove: boolean) =>
      setSel((s) => {
        const out = new Set(s);
        for (const f of faces) {
          if (remove) out.delete(f);
          else out.add(f);
        }
        return out;
      });
    if (mode === "brush") {
      v.setInteraction({
        kind: "paint",
        once: true,
        radius,
        color: sub ? [229, 72, 77] : [31, 164, 99],
        onStroke: (pts, faces, e) => {
          const topo = v.topology();
          if (!topo) return;
          const all = new Set<number>();
          pts.forEach((q, i) => topo.blob(faces[i], new THREE.Vector3(...q), radius).forEach((f) => all.add(f)));
          put(all, sub !== e.ctrlKey);
        },
      });
    } else {
      const a = mode === "area" ? edge : 180;
      v.setInteraction({ kind: "pick", highlight: true, edge: a, onPick: (h, e) => put(v.regionOf(h.face, a), sub !== e.ctrlKey) });
    }
    return () => v.setInteraction(null);
  }, [mode, radius, edge, sub, view]);

  const act = async (action: RegionAction) => {
    keep.current = ["relax", "flatten", "paint"].includes(action.kind) || (action.kind === "extrude" && names.length === 1);
    if (!(await run({ op: "region", ranges: toRanges(sel), action }))) keep.current = false;
  };
  const latest = useLatest(() => {
    if (sel.size && !busy) act({ kind: "delete" });
    return sel.size > 0;
  });
  useEffect(() => {
    const key = (e: KeyboardEvent) => {
      if (e.key !== "Delete" || (e.target as HTMLElement)?.tagName === "INPUT") return;
      // seçim varken Del modeli değil seçili yüzleri siler
      if (latest.current()) e.stopImmediatePropagation();
    };
    window.addEventListener("keydown", key, true);
    return () => window.removeEventListener("keydown", key, true);
  }, [latest]);

  const topo = view()?.topology();
  if (!topo) return <Hint>{fmt(t.selTooBig, { n: selectLimit(), max: SELECT_MAX })}</Hint>;
  const off = busy || !sel.size;
  const actions: [string, RegionAction][] = [
    [t.selHeal, { kind: "heal" }],
    [t.selRelax, { kind: "relax", strength: 0.6 }],
    [t.selFlatten, { kind: "flatten" }],
    [t.selRemesh, { kind: "remesh", edge: meanEdge(stats) }],
    [t.selDecimate, { kind: "decimate", ratio: 0.5 }],
    [t.selPaint, { kind: "paint", color: hexToRgba(color) }],
    [t.selDelete, { kind: "delete" }],
    [t.selSeparate, { kind: "separate", close: true }],
  ];
  return (
    <>
      <Seg
        value={mode}
        options={[
          { v: "brush", label: t.selBrush },
          { v: "area", label: t.selArea },
          { v: "part", label: t.selPart },
        ]}
        onChange={setMode}
      />
      <Seg
        value={sub ? 1 : 0}
        options={[
          { v: 0, label: t.selAdd },
          { v: 1, label: t.selSub },
        ]}
        onChange={(v) => setSub(v === 1)}
      />
      {mode === "brush" && <Slider label={t.optRadius} value={radius} def={nice(diag / 25)} onChange={setRadius} min={min} max={max} step={0.05} />}
      {mode === "area" && <EdgeAngle value={edge} onChange={setEdge} />}
      <div className="w-full text-[12.5px] font-medium">{fmt(t.selCount, { n: fmtInt(sel.size) })}</div>
      <div className="flex flex-wrap gap-1">
        <SmallBtn disabled={off} onClick={() => setSel(topo.grow(sel))}>
          {t.selGrow}
        </SmallBtn>
        <SmallBtn disabled={off} onClick={() => setSel(topo.shrink(sel))}>
          {t.selShrink}
        </SmallBtn>
        <SmallBtn disabled={busy} onClick={() => setSel(topo.invert(sel))}>
          {t.selInvert}
        </SmallBtn>
        <SmallBtn disabled={off} onClick={() => setSel(new Set())}>
          {t.measClear}
        </SmallBtn>
      </div>
      <div className="w-full border-t border-line pt-2 text-[11px] font-semibold text-muted">{t.selActions}</div>
      <div className="flex flex-wrap gap-1">
        {actions.map(([label, a]) => (
          <SmallBtn key={a.kind} disabled={off} onClick={() => act(a)}>
            {label}
          </SmallBtn>
        ))}
      </div>
      <Field label={t.selExtrude}>
        <Num label={t.selExtrude} value={dist} def={2} step={0.5} onChange={setDist} />
        <SmallBtn disabled={off || !dist} onClick={() => act({ kind: "extrude", distance: dist, straight })}>
          {t.apply}
        </SmallBtn>
      </Field>
      <Check label={t.selStraight} value={straight} onChange={setStraight} def={true} />
      <Hint>{t.hintSelectTool}</Hint>
    </>
  );
}

export function Remesh({ stats, busy, run, view, stale }: ToolProps) {
  const t = useT();
  const [edge, setEdge] = useState(() => resumedOp("remesh")?.edge ?? nice(Math.max(meanEdge(stats), diagOf(stats) / 300)));
  const [redo] = useState(() => !!resumedOp("remesh"));
  const area = useArea({ stats, view, stale, fixed: redo });
  const count = Math.round(stats.area / (0.433 * edge * edge));
  return (
    <>
      {area.ui}
      <Field label={t.optEdgeLen}>
        <Num label={t.optEdgeLen} value={edge} def={nice(Math.max(meanEdge(stats), diagOf(stats) / 300))} step={0.1} onChange={(v) => setEdge(Math.max(0.01, v))} />
      </Field>
      {!area.on && <span className="text-[12px] text-muted tabular-nums">{fmt(t.remeshCount, { n: fmtInt(count) })}</span>}
      <Apply disabled={busy || area.empty} onClick={() => run(area.on ? { op: "region", ranges: toRanges(area.sel), action: { kind: "remesh", edge } } : { op: "remesh", edge })} />
      <Hint>{t.hintRemesh}</Hint>
    </>
  );
}

type ScanKind = "closed" | "flat" | "relief";

/** Nokta bulutundan katı gövde */
export function Reconstruct({ stats, busy, run }: ToolProps) {
  const t = useT();
  const [from] = useState(() => resumedOp("reconstruct"));
  const [kind, setKind] = useState<ScanKind>(from?.kind ?? "closed");
  /** 0: nokta sıklığına göre */
  const [detail, setDetail] = useState(from?.detail ?? 0);
  const [smooth, setSmooth] = useState(from?.smooth ?? 1);
  const [clean, setClean] = useState(from?.clean ?? true);
  const [base, setBase] = useState(from?.base ?? 2);
  if (!isCloud(stats)) return <Hint>{t.scanNotCloud}</Hint>;
  return (
    <>
      <span className="text-[12px] text-muted tabular-nums">{fmt(t.scanPoints, { n: fmtInt(stats.vertices) })}</span>
      <Seg
        value={kind}
        def="closed"
        options={[
          { v: "closed", label: t.scanClosed },
          { v: "flat", label: t.scanFlat },
          { v: "relief", label: t.scanRelief },
        ]}
        onChange={setKind}
      />
      <Hint>{{ closed: t.hintScanClosed, flat: t.hintScanFlat, relief: t.hintScanRelief }[kind]}</Hint>
      {kind === "relief" && (
        <Field label={t.scanBase}>
          <Num label={t.scanBase} value={base} def={2} step={0.5} onChange={(v) => setBase(Math.min(1000, Math.max(0.2, v)))} />
        </Field>
      )}
      <Field label={t.texDetail}>
        {detail ? (
          <>
            <Num label={t.texDetail} value={detail} step={0.05} onChange={(v) => setDetail(Math.max(0.02, v))} />
            <SmallBtn onClick={() => setDetail(0)}>{t.auto}</SmallBtn>
          </>
        ) : (
          <SmallBtn onClick={() => setDetail(nice(diagOf(stats) / 250))}>{t.scanManual}</SmallBtn>
        )}
      </Field>
      <Slider label={t.scanSmooth} value={smooth} def={1} onChange={setSmooth} min={0} max={5} step={1} />
      <Check label={t.scanClean} value={clean} onChange={setClean} def={true} />
      <Apply disabled={busy} onClick={() => run({ op: "reconstruct", kind, detail, smooth, clean, base })} />
      <Hint>{t.hintScan}</Hint>
    </>
  );
}

export function Solidify({ stats, busy, run }: ToolProps) {
  const t = useT();
  const [detail, setDetail] = useState(() => resumedOp("solidify")?.detail ?? nice(Math.max(diagOf(stats) / 250, 0.05)));
  const [offset, setOffset] = useState(() => resumedOp("solidify")?.offset ?? 0);
  return (
    <>
      <Field label={t.optDetail}>
        <Num label={t.optDetail} value={detail} def={nice(Math.max(diagOf(stats) / 250, 0.05))} step={0.05} onChange={(v) => setDetail(Math.max(0.02, v))} />
      </Field>
      <Field label={t.optOffsetWall}>
        <Num label={t.optOffsetWall} value={offset} def={0} step={0.1} onChange={setOffset} />
      </Field>
      <Apply disabled={busy} onClick={() => run({ op: "solidify", detail, offset })} />
      <Hint>{t.hintSolidify}</Hint>
    </>
  );
}
