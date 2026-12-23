import { useEffect, useMemo, useState } from "react";
import { fmt, useT } from "../lib/i18n";
import { wallThickness } from "../lib/api";
import { resumedOp } from "../lib/memo";
import { AXES } from "../lib/tools";
import { fmtNum, fmtShort } from "../lib/format";
import { toRanges } from "../lib/topology";
import { useArea } from "./AreaBrush";
import { Apply, Check, Field, Hint, Num, Seg, Slider, SmallBtn } from "./controls";
import { Waiting } from "./Waiting";
import type { ToolProps } from "./OptionsPanel";

/** Kesit görünümü: modeli değiştirmez, araç kapanınca biter */
export function Section({ stats, view }: ToolProps) {
  const t = useT();
  const [axis, setAxis] = useState(1);
  const [at, setAt] = useState(50);
  const [flip, setFlip] = useState(false);
  const { min, max } = stats.aabb;
  const pos = min[axis] + ((max[axis] - min[axis]) * at) / 100;
  const [raw, setRaw] = useState(false);
  useEffect(() => view()?.setSection({ axis, pos, flip, raw }), [axis, pos, flip, raw, view]);
  useEffect(() => () => view()?.setSection(null), [view]);
  return (
    <>
      <Field label={t.optAxis}>
        <Seg value={axis} def={1} label={t.optAxis} options={AXES.map((a, v) => ({ v, label: a }))} onChange={setAxis} />
      </Field>
      <Field label={t.secInside}>
        <Seg value={raw ? "raw" : "full"} def="full" label={t.secInside} options={[{ v: "raw", label: t.secRaw }, { v: "full", label: t.secFull }]} onChange={(v) => setRaw(v === "raw")} />
      </Field>
      <Slider label={t.secPos} value={at} def={50} onChange={setAt} min={0} max={100} step={0.5} unit="%" />
      <span className="text-[12px] text-muted tabular-nums">
        {AXES[axis]} = {fmtNum(pos, 2)} mm
      </span>
      <SmallBtn onClick={() => setFlip(!flip)}>{t.secFlip}</SmallBtn>
      <Hint>{t.hintSection}</Hint>
    </>
  );
}

/** Destek isteyen aşağı bakan yüzeyler */
export function Overhang({ stats, view }: ToolProps) {
  const t = useT();
  const [angle, setAngle] = useState(30);
  const faces = useMemo(() => view()?.overhang(angle) ?? new Set<number>(), [angle, stats, view]);
  const area = useMemo(() => view()?.faceInfo(faces)?.area ?? 0, [faces, view]);
  useEffect(() => view()?.setPicked(faces, "#e5534b", 0.85), [faces, view]);
  useEffect(() => () => view()?.setPicked(null), [view]);
  return (
    <>
      <Slider label={t.ovAngle} value={angle} def={30} onChange={setAngle} min={5} max={85} step={1} unit="°" />
      <Field label={t.ovArea}>
        <b className="text-[13px] tabular-nums">{fmtNum(area / 100, 2)} cm²</b>
      </Field>
      <Hint>{faces.size ? t.hintOverhang : t.ovNone}</Hint>
    </>
  );
}

/** İnce duvarlar */
export function Thickness({ stats, view, target, busy, run, stale }: ToolProps) {
  const t = useT();
  const [from] = useState(() => resumedOp("thicken"));
  const [wall, setWall] = useState(from?.min ?? 0.8);
  const [soft, setSoft] = useState(from?.soft ?? true);
  const [all, setAll] = useState<Float32Array | null>(null);
  const brush = useArea({ stats, view, stale, fixed: !!from, shown: false });
  const [error, setError] = useState("");
  useEffect(() => {
    let live = true;
    setAll(null);
    setError("");
    wallThickness()
      .then((x) => live && setAll(x))
      .catch((e) => live && setError(String(e)));
    return () => {
      live = false;
    };
  }, [stats]);
  const { faces, least } = useMemo(() => {
    const faces = new Set<number>();
    let least = Infinity;
    const [from, to] = view()?.faceRange(target) ?? [0, 0];
    if (all)
      for (let f = from; f < Math.min(to, all.length); f++) {
        if (all[f] < least) least = all[f];
        if (all[f] < wall) faces.add(f);
      }
    return { faces, least };
  }, [all, wall, target, view]);
  const area = useMemo(() => view()?.faceInfo(faces)?.area ?? 0, [faces, view]);
  // boyama başlayınca yalnız kalınlaşacak yerler kırmızı kalır
  const marked = useMemo(() => (brush.on && brush.sel.size ? new Set([...faces].filter((f) => brush.sel.has(f))) : faces), [faces, brush.on, brush.sel]);
  useEffect(() => view()?.setPicked(marked, "#e5534b", 0.85), [marked, view]);
  useEffect(() => () => view()?.setPicked(null), [view]);
  return (
    <>
      <Slider label={t.thMin} value={wall} def={0.8} onChange={setWall} min={0.1} max={10} step={0.1} unit=" mm" />
      {error ? <span className="text-[12px] text-bad">{error}</span> : !all && <Waiting text={t.waitThick} />}
      {all && (
        <>
          <Field label={t.thLeast}>
            <b className="text-[13px] tabular-nums">{Number.isFinite(least) ? `${fmtNum(least, 2)} mm` : "—"}</b>
          </Field>
          <Field label={t.thArea}>
            <b className="text-[13px] tabular-nums">{fmtNum((100 * area) / Math.max(stats.area, 1e-9), 1)}%</b>
          </Field>
          {brush.ui}
          <Check label={t.thSoft} value={soft} onChange={setSoft} def={true} />
          <Apply label={t.thDo} disabled={busy || !marked.size || brush.empty} onClick={() => run(brush.on ? { op: "region", ranges: toRanges(marked), action: { kind: "thicken", min: wall, soft } } : { op: "thicken", min: wall, soft })} />
          <Hint>{faces.size ? t.hintThickness : fmt(t.thNone, { n: fmtShort(wall) })}</Hint>
        </>
      )}
    </>
  );
}

type Kind = "twist" | "bend" | "taper";

/** Burma, bükme, daraltma; canlı önizlemeyle */
export function Deform({ stats, target, busy, run, view, done }: ToolProps) {
  const t = useT();
  const [from] = useState(() => resumedOp("deform"));
  const [kind, setKind] = useState<Kind>(from?.kind ?? "twist");
  const [val, setVal] = useState<Record<Kind, number>>({ twist: 90, bend: 45, taper: 60, ...(from && { [from.kind]: from.kind === "taper" ? from.amount * 100 : from.amount }) });
  const [dir, setDir] = useState(from?.dir ?? 0);
  /** null: modelin en uzun ekseni */
  const [own, setAxis] = useState<number | null>(from?.axis ?? null);
  const size = [0, 1, 2].map((i) => stats.aabb.max[i] - stats.aabb.min[i]);
  const long = size.indexOf(Math.max(...size));
  // boyca yakınsa dikey eksen
  const axis = own ?? (size[2] > size[long] * 0.8 ? 2 : long);
  const amount = val[kind];
  const value = kind === "taper" ? amount / 100 : amount;
  useEffect(() => view()?.setDeform({ kind, amount: value, dir, axis }), [kind, value, dir, axis, stats, target, view]);
  useEffect(() => () => view()?.setDeform(null), [view]);
  const set = (v: number) => setVal({ ...val, [kind]: v });
  const [lo, hi] = kind === "twist" ? [-720, 720] : kind === "bend" ? [-180, 180] : [5, 300];
  // uygulanınca kapanır: önizleme aynı işlemi bir kez daha göstermesin
  const go = async () => {
    if (await run({ op: "deform", kind, amount: value, dir, axis })) done();
  };
  return (
    <>
      <Seg
        value={kind}
        def="twist"
        options={[
          { v: "twist", label: t.defTwist },
          { v: "bend", label: t.defBend },
          { v: "taper", label: t.defTaper },
        ]}
        onChange={setKind}
      />
      <Field label={t.optAxis}>
        <Seg value={axis} def={size[2] > size[long] * 0.8 ? 2 : long} label={t.optAxis} options={AXES.map((a, v) => ({ v, label: a }))} onChange={setAxis} />
      </Field>
      <Slider label={kind === "taper" ? t.defTop : t.optAngle} value={amount} def={{ twist: 90, bend: 45, taper: 60 }[kind]} onChange={set} min={lo} max={hi} step={kind === "taper" ? 1 : 5} unit={kind === "taper" ? "%" : "°"} />
      {kind === "bend" && (
        <Field label={t.defDir}>
          <Num label={t.defDir} value={dir} def={0} step={15} onChange={setDir} />
        </Field>
      )}
      <Apply label={t.apply} disabled={busy || amount === (kind === "taper" ? 100 : 0)} onClick={go} />
      <Hint>{t.hintDeform}</Hint>
    </>
  );
}
