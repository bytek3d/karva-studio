import { useEffect, useMemo, useRef, useState } from "react";
import { planPlate, type Connectors, type PlateLayout, type SplitPlate, type Vec3 } from "../lib/api";
import { fmt, useT } from "../lib/i18n";
import { fmtNum } from "../lib/format";
import { resumedOp } from "../lib/memo";
import { Apply, dimsOf, Field, Hint, Num, Seg, SELECT, SmallBtn } from "./controls";
import type { ToolProps } from "./OptionsPanel";

/** Yazıcıların baskı alanı (mm), üreticilerin sayfalarından */
export const PRINTERS: { id: string; name: string; size: Vec3 }[] = [
  { id: "bambu256", name: "Bambu Lab A1 / P1S / X1C", size: [256, 256, 256] },
  { id: "bambuMini", name: "Bambu Lab A1 mini", size: [180, 180, 180] },
  { id: "ender3se", name: "Creality Ender-3 V3 SE", size: [220, 220, 250] },
  { id: "k2", name: "Creality K2", size: [260, 260, 260] },
  { id: "k2pro", name: "Creality K2 Pro", size: [300, 300, 300] },
  { id: "k2plus", name: "Creality K2 Plus", size: [350, 350, 350] },
  { id: "mk4s", name: "Prusa MK4S", size: [250, 210, 220] },
  { id: "coreOne", name: "Prusa CORE One", size: [250, 220, 270] },
  { id: "xl", name: "Prusa XL", size: [360, 360, 360] },
  { id: "kobra3", name: "Anycubic Kobra 3", size: [250, 250, 260] },
  { id: "centauri", name: "Elegoo Centauri Carbon", size: [256, 256, 256] },
];

type Joint = "none" | "pin" | "dowel" | "snap";
interface Saved {
  printer: string;
  /** özel ölçü; hazır yazıcıya geçince de saklanır */
  own: Vec3;
  margin: number;
  joint: Joint;
  shape: Connectors["shape"];
  size: number;
  depth: number;
  gap: number;
  count: number;
}
const DEF: Saved = { printer: "bambu256", own: [256, 256, 256], margin: 3, joint: "pin", shape: "circle", size: 5, depth: 5, gap: 0.15, count: 2 };
const KEY = "plateSplit";

/** Son ayar; program kapanıp açılsa da kalır */
export function savedPlate(): Saved {
  try {
    const s = { ...DEF, ...JSON.parse(localStorage.getItem(KEY) ?? "{}") } as Saved;
    const good = (x: unknown) => typeof x === "number" && Number.isFinite(x);
    return Array.isArray(s.own) && s.own.length === 3 && s.own.every(good) && [s.margin, s.size, s.depth, s.gap, s.count].every(good) ? s : DEF;
  } catch {
    return DEF;
  }
}

export const plateOf = (s: Saved): Vec3 => PRINTERS.find((p) => p.id === s.printer)?.size ?? s.own;

/** Ayarın işlemi: kenar payı tablanın dört yanından düşer, yükseklikten düşmez */
export function plateOp(s: Saved): SplitPlate {
  const [x, y, z] = plateOf(s);
  return {
    op: "splitPlate",
    size: [x - 2 * s.margin, y - 2 * s.margin, z],
    count: s.joint === "none" ? 0 : s.count,
    connectors: s.joint === "none" ? null : { kind: s.joint, shape: s.shape, size: s.size, depth: s.depth, gap: s.gap, angle: 0, hold: "tap", grip: 0, flip: false, points: [] },
  };
}

/** Çekirdekteki `plate::pieces` ile aynı hesap */
function grid(dims: Vec3, o: SplitPlate): number[] {
  const pin = o.connectors && o.connectors.kind !== "dowel" ? o.connectors.depth + 1 : 0;
  const of = (s: Vec3) => dims.map((d, k) => (d <= s[k] + 1e-3 ? 1 : Math.ceil((d - 1e-3) / Math.max(s[k] - pin, 1))));
  const all = (g: number[]) => g.reduce((a, b) => a * b, 1);
  const [a, b] = [of(o.size), of([o.size[1], o.size[0], o.size[2]])];
  return all(b) < all(a) ? b : a;
}

/** Yazıcı değişince ekrandaki tabla da değişsin */
export const PLATE_EVENT = "karva-plate";

export function PlateSplit({ stats, busy, run, view, target, names }: ToolProps) {
  const t = useT();
  const [s, setS] = useState<Saved>(() => {
    const o = resumedOp("splitPlate");
    const last = savedPlate();
    if (!o) return last;
    const c = o.connectors;
    const own: Vec3 = [o.size[0] + 2 * last.margin, o.size[1] + 2 * last.margin, o.size[2]];
    const same = plateOf(last).every((v, k) => Math.abs(v - own[k]) < 1e-3);
    return { ...last, ...(same ? {} : { printer: "own", own }), ...(c ? { joint: c.kind as Joint, shape: c.shape, size: c.size, depth: c.depth, gap: c.gap, count: o.count } : { joint: "none" }) };
  });
  useEffect(() => {
    localStorage.setItem(KEY, JSON.stringify(s));
    window.dispatchEvent(new Event(PLATE_EVENT));
  }, [s]);
  const set = (x: Partial<Saved>) => setS((o) => ({ ...o, ...x }));
  const plate = plateOf(s);
  const op = useMemo(() => plateOp(s), [s]);
  const dims = dimsOf(stats);
  const g = grid(dims, op);
  const n = g[0] * g[1] * g[2];
  const pick = target == null && names.length > 1;
  const [plan, setPlan] = useState<PlateLayout | null>(null);
  /** elle taşınan kesimler; ayar ya da model değişince yeniden seçilir */
  const [own, setOwn] = useState<PlateLayout["planes"] | null>(null);
  const resumed = useRef(resumedOp("splitPlate")?.planes ?? null);
  useEffect(() => {
    setPlan(null);
    setOwn(null);
    if (pick || n < 2) return;
    let live = true;
    const id = window.setTimeout(() => {
      const planes = resumed.current;
      resumed.current = null;
      planPlate(op, target).then(
        (p) => {
          if (!live) return;
          setPlan(p);
          if (planes) setOwn(planes);
        },
        () => {}
      );
    }, 120);
    return () => {
      live = false;
      window.clearTimeout(id);
    };
  }, [op, stats, target, pick, n]);
  const planes = own ?? plan?.planes ?? null;
  useEffect(() => {
    const v = view();
    v?.setCuts(
      plan && planes
        ? {
            planes,
            room: plan.room,
            min: stats.aabb.min,
            max: stats.aabb.max,
            onMove: (axis, i, at) => setOwn(planes.map((l, k) => (k === axis ? l.map((x, j) => (j === i ? at : x)) : l)) as PlateLayout["planes"]),
          }
        : null
    );
  }, [plan, planes, stats, view]);
  useEffect(() => () => view()?.setCuts(null), [view]);
  const num = (label: string, key: "size" | "depth" | "gap" | "margin" | "count", step: number, min: number, max: number) => (
    <Field label={label}>
      <Num label={label} value={s[key]} def={DEF[key]} step={step} onChange={(v) => set({ [key]: Math.min(max, Math.max(min, key === "count" ? Math.round(v) : v)) })} />
    </Field>
  );
  return (
    <>
      <Field label={t.platePrinter}>
        <select aria-label={t.platePrinter} className={SELECT} value={s.printer} onChange={(e) => set(e.target.value === "own" ? { printer: "own", own: plate } : { printer: e.target.value })}>
          {PRINTERS.map((p) => (
            <option key={p.id} value={p.id}>
              {p.name} ({p.size.join(" × ")})
            </option>
          ))}
          <option value="own">{t.plateOwn}</option>
        </select>
      </Field>
      {s.printer === "own" &&
        ([0, 1, 2] as const).map((k) => (
          <Field key={k} label={[t.plateX, t.plateY, t.plateZ][k]}>
            <Num label={[t.plateX, t.plateY, t.plateZ][k]} value={s.own[k]} step={10} onChange={(v) => set({ own: s.own.map((o, i) => (i === k ? Math.min(5000, Math.max(20, v)) : o)) as Vec3 })} />
          </Field>
        ))}
      {num(t.plateMargin, "margin", 1, 0, 50)}
      <Field label={t.optConnector}>
        <Seg
          value={s.joint}
          def={DEF.joint}
          label={t.optConnector}
          options={[
            { v: "none", label: t.connNone },
            { v: "pin", label: t.connPin },
            { v: "dowel", label: t.connDowel },
            { v: "snap", label: t.connSnap },
          ]}
          onChange={(joint) => set({ joint })}
        />
      </Field>
      {s.joint !== "none" && (
        <>
          {s.joint !== "snap" && (
            <Field label={t.optShape}>
              <select aria-label={t.optShape} className={SELECT} value={s.shape} onChange={(e) => set({ shape: e.target.value as Saved["shape"] })}>
                <option value="circle">{t.shapeCircle}</option>
                <option value="square">{t.shapeSquare}</option>
                <option value="hex">{t.shapeHex}</option>
                <option value="triangle">{t.shapeTriangle}</option>
                <option value="tongue">{t.shapeTongue}</option>
              </select>
            </Field>
          )}
          {num(t.optSize, "size", 0.5, 1, 50)}
          {num(t.optDepth, "depth", 0.5, 1, 50)}
          {num(t.optGap, "gap", 0.05, 0, 2)}
          {num(t.plateCount, "count", 1, 1, 10)}
        </>
      )}
      <Hint>
        {pick
          ? t.platePick
          : `${dims.map((d) => fmtNum(d, 0)).join(" × ")} mm: ${n < 2 ? t.plateFits : fmt(t.plateInto, { g: g.join(" × "), n })}`}
      </Hint>
      <Hint>{t.plateTip}</Hint>
      {own && <SmallBtn onClick={() => setOwn(null)}>{t.plateReset}</SmallBtn>}
      <Apply disabled={busy || pick || n < 2} onClick={() => run(own ? { ...op, planes: own } : op)} />
    </>
  );
}
