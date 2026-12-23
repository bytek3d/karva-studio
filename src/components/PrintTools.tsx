import { useEffect, useRef, useState, type ReactNode } from "react";
import { fmt, useT, type T } from "../lib/i18n";
import { orientPlan, supportDone, supportPreview, type Goal, type Pose, type SupportKind, type SupportOptions, type SupportPreview, type Vec3 } from "../lib/api";
import { fmtArea, fmtGrams, fmtInt, fmtNum, printGrams } from "../lib/format";
import { resumedOp } from "../lib/memo";
import { dab, ROOF, supportDefaults, undab } from "../lib/support";
import { Apply, Check, dimsOf, Field, Hint, Seg, Slider, SmallBtn, useBrushKeys, useLatest } from "./controls";
import { Waiting } from "./Waiting";
import type { ToolProps } from "./OptionsPanel";

// ---------------------------------------------------------------- otomatik yönlendir

type Text = { [K in keyof T]: T[K] extends string ? K : never }[keyof T];
const GOALS: [Goal, Text, Text][] = [
  ["balanced", "goalBalanced", "goalBalancedTip"],
  ["support", "goalSupport", "goalSupportTip"],
  ["strength", "goalStrength", "goalStrengthTip"],
  ["surface", "goalSurface", "goalSurfaceTip"],
  ["base", "goalBase", "goalBaseTip"],
  ["height", "goalHeight", "goalHeightTip"],
];

/** Baskı duruşu: her amaç bir kart; tıklanınca sonucu önizlenir */
export function AutoOrient({ stats, target, busy, run }: ToolProps) {
  const t = useT();
  const [goal, setGoal] = useState<Goal | null>(() => resumedOp("autoOrient")?.goal ?? null);
  const [plan, setPlan] = useState<Partial<Record<Goal, Pose>> | null>(null);
  const [error, setError] = useState("");
  /** değişiklik bu panelden geldi: ölçüler duruşa bağlı değil, yeniden hesaplanmaz */
  const own = useRef(false);
  useEffect(() => {
    if (own.current) {
      own.current = false;
      return;
    }
    let live = true;
    setPlan(null);
    setError("");
    orientPlan(target)
      .then((x) => live && setPlan(Object.fromEntries(x)))
      .catch((e) => live && setError(String(e)));
    return () => {
      live = false;
    };
  }, [stats, target]);
  const go = async (g: Goal) => {
    setGoal(g);
    own.current = !!plan;
    if (!(await run({ op: "autoOrient", goal: g }))) own.current = false;
  };
  return (
    <>
      {error && <span className="text-[12px] text-bad">{error}</span>}
      {!plan && !error && !busy && <Waiting text={t.waitOrient} />}
      <div className="flex w-full flex-col gap-1.5">
        {GOALS.map(([g, name, tip]) => {
          const p = plan?.[g];
          return (
            <button
              key={g}
              type="button"
              data-goal={g}
              disabled={busy}
              aria-pressed={goal === g}
              onClick={() => go(g)}
              className={`w-full rounded border px-2.5 py-1.5 text-left transition disabled:opacity-50 ${goal === g ? "border-accent bg-accent/10" : "border-line bg-panel2 hover:border-accent/60"}`}
            >
              <span className="block text-[12.5px] font-semibold text-fg">{t[name]}</span>
              <span className="block text-[11.5px] leading-4 text-muted">{t[tip]}</span>
              {p && (
                <span className="mt-1 grid grid-cols-2 gap-x-3 text-[11.5px] leading-4 text-muted tabular-nums">
                  {(
                    [
                      [t.poseSupport, fmtArea(p.support)],
                      [t.poseBase, fmtArea(p.base)],
                      [t.poseHeight, `${fmtNum(p.height, 1)} mm`],
                      [t.poseStrength, `${Math.round(p.strength * 100)}%`],
                    ] as const
                  ).map(([k, v]) => (
                    <span key={k} className="flex justify-between gap-1">
                      {k}
                      <b className="font-medium text-fg">{v}</b>
                    </span>
                  ))}
                </span>
              )}
            </button>
          );
        })}
      </div>
      <Hint>{t.hintOrient}</Hint>
    </>
  );
}

// ---------------------------------------------------------------- destek

const far = (a: ArrayLike<number>, i: number, p: Vec3) => Math.hypot(a[i] - p[0], a[i + 1] - p[1], a[i + 2] - p[2]);

/** Açılır ayar öbeği */
function Group({ title, open = false, children }: { title: string; open?: boolean; children: ReactNode }) {
  return (
    <details open={open} className="w-full border-t border-line pt-2">
      <summary className="cursor-pointer text-[12px] font-semibold text-fg select-none">{title}</summary>
      <div className="flex flex-col gap-2.5 pt-2">{children}</div>
    </details>
  );
}

type Hand = "point" | "paint" | "block";

/** Baskı desteği: ayar değiştikçe canlı görünür; yerler tıklayarak ya da boyayarak da seçilir */
export function SupportTool({ stats, view, target, busy, run, done }: ToolProps) {
  const t = useT();
  const [from] = useState(() => resumedOp("support"));
  const dims = dimsOf(stats);
  // eski kayıtta olmayan ayar varsayılanından gelir
  const [o, setO] = useState<SupportOptions>(() => ({ ...supportDefaults(dims, from?.options.kind ?? "tree"), ...from?.options }));
  const def = supportDefaults(dims, o.kind);
  const set = (p: Partial<SupportOptions>) => setO((s) => ({ ...s, ...p }));
  const [show, setShow] = useState<SupportPreview | null>(null);
  const [error, setError] = useState("");
  const [wait, setWait] = useState(true);
  const [hand, setHand] = useState<Hand>("point");
  const diag = Math.hypot(...dims) || 1;
  const size = +(diag / 25).toPrecision(2);
  const [min, max] = [Math.max(diag / 400, 0.2), Math.max(diag / 5, 1)];
  const [radius, setRadius] = useState(size);
  useBrushKeys(setRadius, min, max);
  const empty = !o.auto && !o.add.length && !o.paint.length;

  // aynı anda tek hesap: sürerken değişen ayarın yalnız sonuncusu sıraya girer
  const line = useRef<{ on: boolean; next: (() => void) | null }>({ on: false, next: null });
  useEffect(() => {
    let live = true;
    setWait(true);
    const ask = () => {
      line.current.on = true;
      (empty ? Promise.resolve(null) : supportPreview(o, target))
        .then((x) => live && (setShow(x), setError("")))
        .catch((e) => live && (setShow(null), setError(String(e))))
        .finally(() => {
          line.current.on = false;
          const next = line.current.next;
          line.current.next = null;
          if (next) next();
          else if (live) setWait(false);
        });
    };
    const id = setTimeout(() => (line.current.on ? (line.current.next = ask) : ask()), 120);
    return () => {
      live = false;
      line.current.next = null;
      clearTimeout(id);
    };
  }, [o, empty, stats, target]);
  // kısa hesapta yazı yanıp sönmesin
  const [slow, setSlow] = useState(false);
  useEffect(() => {
    if (!wait) return setSlow(false);
    const id = setTimeout(() => setSlow(true), 350);
    return () => clearTimeout(id);
  }, [wait]);
  useEffect(() => view()?.setSupports(show), [show, view]);
  useEffect(() => view()?.setDabs(o.paint, o.block), [o.paint, o.block, view]);
  useEffect(
    () => () => {
      view()?.setSupports(null);
      view()?.setDabs([], []);
      supportDone();
    },
    [view]
  );

  const click = useLatest((p: Vec3) => {
    const near = o.spacing * 0.45;
    if (show) {
      let [best, at] = [near, -1];
      for (let i = 0; i < show.points.length; i += 3) {
        const d = far(show.points, i, p);
        if (d < best) [best, at] = [d, i];
      }
      if (at >= 0) {
        const q = Array.from(show.points.subarray(at, at + 3)) as Vec3;
        const own = o.add.filter((x) => far(x, 0, q) > 0.05);
        return set(own.length < o.add.length ? { add: own } : { skip: [...o.skip, q] });
      }
    }
    const back = o.skip.filter((x) => far(x, 0, p) > o.spacing * 0.6);
    set(back.length < o.skip.length ? { skip: back } : { add: [...o.add, p] });
  });
  useEffect(() => {
    if (hand === "point") view()?.setInteraction({ kind: "pick", ring: o.tip, onPick: (h) => click.current(h.point.toArray()) });
    else
      view()?.setInteraction({
        kind: "paint",
        once: true,
        radius,
        color: hand === "paint" ? [31, 164, 99] : [220, 70, 60],
        onStroke: (pts, _, e) =>
          setO((s) => {
            // boyanan yer engelden, engellenen yer boyadan çıkar
            const [paint, block] = [undab(s.paint, pts, hand === "paint" && !e.ctrlKey ? 0 : radius), undab(s.block, pts, hand === "block" && !e.ctrlKey ? 0 : radius)];
            if (e.ctrlKey) return { ...s, paint, block };
            return hand === "paint" ? { ...s, paint: dab(s.paint, pts, radius), block } : { ...s, paint, block: dab(s.block, pts, radius) };
          }),
      });
    return () => view()?.setInteraction(null);
  }, [hand, radius, o.tip, view, click]);

  const pick = (kind: SupportKind) => {
    // elle değiştirilmemiş kalınlık yeni türünkine geçer
    const [a, b] = [supportDefaults(dims, o.kind), supportDefaults(dims, kind)];
    set({ kind, width: o.width === a.width || kind === "wall" || o.kind === "wall" ? b.width : o.width });
  };
  const n = show ? show.points.length / 3 : 0;
  const missed = show ? show.missed.length / 3 : 0;
  const go = async () => {
    if (await run({ op: "support", options: o })) done();
  };
  const wall = o.kind === "wall";
  /** bağlı olduğu değere eşitse onu izlemeye devam eder */
  const tied = (v: number, to: number) => (Math.abs(v - to) < 1e-4 ? null : v);
  const low = o.gapLow ?? o.gap;
  const mm = (label: string, value: number, def: number, onChange: (v: number) => void, min: number, max: number, step: number) => (
    <Slider label={label} value={value} def={def} onChange={onChange} min={min} max={max} step={step} unit=" mm" nudge={step} />
  );
  return (
    <>
      <Field label={t.supKind}>
        <Seg value={o.kind} def="tree" label={t.supKind} options={[{ v: "tree", label: t.supTree }, { v: "pillar", label: t.supPillar }, { v: "wall", label: t.supWall }]} onChange={pick} />
      </Field>
      <Field label={t.supAs}>
        <Seg value={o.separate ? 1 : 0} def={0} label={t.supAs} options={[{ v: 0, label: t.supJoined }, { v: 1, label: t.supApart }]} onChange={(v) => set({ separate: v ? t.supPart : null })} />
      </Field>
      {slow ? (
        <Waiting text={t.waitSupport} />
      ) : error ? (
        <span className="text-[12px] text-bad">{error}</span>
      ) : (
        <div data-support className="flex w-full items-center justify-between text-[12px] text-muted tabular-nums">
          {wait && !show ? t.waitSupport : n ? fmt(t.supCount, { n: fmtInt(n) }) : empty ? t.supPaint : t.supNone}
          {show && n > 0 && <b className="text-fg">{fmtGrams(printGrams(show.area, show.volume))}</b>}
        </div>
      )}
      {missed > 0 && <p className="w-full text-[11.5px] leading-4 text-warn">{fmt(t.supMissed, { n: fmtInt(missed) })}</p>}

      <Group title={t.supPlaces} open>
        <Check label={t.supAuto} value={o.auto} def={true} onChange={(auto) => set({ auto })} />
        {(o.auto || o.paint.length > 0) && <Slider label={t.supAngle} value={o.angle} def={def.angle} onChange={(angle) => set({ angle })} min={5} max={80} step={1} unit="°" nudge={5} />}
        {o.auto && (
          <>
            <Check label={t.supCritical} value={o.critical} def={false} onChange={(critical) => set({ critical })} />
            <Check label={t.supBridges} value={o.skipBridges} def={false} onChange={(skipBridges) => set({ skipBridges })} />
          </>
        )}
        <Check label={t.supPlate} value={o.plateOnly} def={false} onChange={(plateOnly) => set({ plateOnly })} />
        <Field label={t.supHandTool}>
          <Seg value={hand} options={[{ v: "point", label: t.supPoint }, { v: "paint", label: t.supBrush }, { v: "block", label: t.supBlock }]} onChange={setHand} />
        </Field>
        {hand !== "point" && <Slider label={t.optRadius} value={radius} def={size} onChange={setRadius} min={min} max={max} step={0.05} nudge={0.5} />}
        <Hint>{{ point: t.hintSupport, paint: t.hintSupPaint, block: t.hintSupBlock }[hand]}</Hint>
        {(o.add.length > 0 || o.skip.length > 0) && (
          <div className="flex w-full items-center justify-between text-[12px] text-muted">
            {fmt(t.supHand, { a: o.add.length, b: o.skip.length })}
            <SmallBtn onClick={() => set({ add: [], skip: [] })}>{t.mendClear}</SmallBtn>
          </div>
        )}
        {(o.paint.length > 0 || o.block.length > 0) && (
          <div className="flex w-full items-center justify-between text-[12px] text-muted">
            {t.supPainted}
            <SmallBtn onClick={() => set({ paint: [], block: [] })}>{t.mendClear}</SmallBtn>
          </div>
        )}
      </Group>

      <Group title={t.supBody} open>
        {mm(wall ? t.supWallGap : t.supSpacing, o.spacing, def.spacing, (spacing) => set({ spacing }), 1.5, 25, 0.5)}
        {mm(wall ? t.supThick : t.supWidth, o.width, def.width, (width) => set({ width }), wall ? 0.4 : 0.8, wall ? 3 : 15, 0.1)}
        {!wall && mm(t.supTip, o.tip, def.tip, (tip) => set({ tip }), 0.3, 5, 0.1)}
        {o.kind === "tree" && <Slider label={t.supLean} value={o.lean} def={def.lean} onChange={(lean) => set({ lean })} min={10} max={45} step={1} unit="°" nudge={5} />}
        {wall && <Check label={t.supGrid} value={o.grid} def={false} onChange={(grid) => set({ grid })} />}
        {!wall && mm(t.supFoot, o.foot, def.foot, (foot) => set({ foot }), 0, 10, 0.5)}
      </Group>

      <Group title={t.supGaps} open>
        {mm(t.supGapTop, o.gap, def.gap, (gap) => set({ gap }), 0, 1, 0.05)}
        {!o.plateOnly && mm(t.supGapLow, low, o.gap, (v) => set({ gapLow: tied(v, o.gap) }), 0, 1, 0.05)}
        {mm(t.supSide, o.side, def.side, (side) => set({ side }), 0.1, 3, 0.05)}
      </Group>

      <Group title={t.supRoofTitle} open={o.roof > 0}>
        <Check label={t.supRoof} value={o.roof > 0} def={false} onChange={(on) => set({ roof: on ? ROOF : 0 })} />
        {o.roof > 0 && (
          <>
            {mm(t.supRoofThick, o.roof, ROOF, (roof) => set({ roof }), 0.2, 2, 0.1)}
            {mm(t.supRoofGap, o.roofGap, 1, (roofGap) => set({ roofGap }), 0.6, 4, 0.1)}
            {mm(t.supRoofDist, o.roofDist ?? o.gap, o.gap, (v) => set({ roofDist: tied(v, o.gap) }), 0, 1, 0.05)}
            <Check label={t.supRoofGrid} value={o.roofGrid} def={false} onChange={(roofGrid) => set({ roofGrid })} />
          </>
        )}
        <Hint>{t.supRoofTip}</Hint>
      </Group>

      {!o.plateOnly && (
        <Group title={t.supFloorTitle} open={o.floor > 0}>
          <Check label={t.supFloor} value={o.floor > 0} def={false} onChange={(on) => set({ floor: on ? ROOF : 0 })} />
          {o.floor > 0 && (
            <>
              {mm(t.supRoofThick, o.floor, ROOF, (floor) => set({ floor }), 0.2, 2, 0.1)}
              {mm(t.supRoofGap, o.floorGap, 1, (floorGap) => set({ floorGap }), 0.6, 4, 0.1)}
              {mm(t.supRoofDist, o.floorDist ?? low, low, (v) => set({ floorDist: tied(v, low) }), 0, 1, 0.05)}
            </>
          )}
          <Hint>{t.supFloorTip}</Hint>
        </Group>
      )}

      <Apply label={t.supDo} disabled={busy || wait || !n} onClick={go} />
      <Hint>{o.separate ? t.supApartTip : t.supSlicer}</Hint>
    </>
  );
}
