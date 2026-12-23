import { useEffect, useMemo, useState, type ReactNode } from "react";
import { AlertTriangle, CheckCircle2, LoaderCircle, XCircle } from "lucide-react";
import { wallThickness } from "../lib/api";
import { fmt, useT } from "../lib/i18n";
import { checkRows, type CheckState, shapeOf, thinFaces } from "../lib/printCheck";
import { Hint, SmallBtn } from "./controls";
import type { ToolProps } from "./OptionsPanel";

const RED = "#e5534b";

const ICON: Record<CheckState, ReactNode> = {
  ok: <CheckCircle2 size={16} className="text-ok" />,
  warn: <AlertTriangle size={16} className="text-warn" />,
  bad: <XCircle size={16} className="text-bad" />,
  wait: <LoaderCircle size={16} className="animate-spin text-muted" />,
};

/** Baskıya hazır mı: her satır bir denetim; "Göster" yerini, "Düzelt" çözümünü açar */
export function PrintCheck({ stats, view, target, names, busy, run, open, supported }: ToolProps) {
  const t = useT();
  const [all, setAll] = useState<Float32Array | null>(null);
  const [failed, setFailed] = useState(false);
  const [shown, setShown] = useState<string | null>(null);
  useEffect(() => {
    let live = true;
    setAll(null);
    setFailed(false);
    setShown(null);
    wallThickness()
      .then((x) => live && setAll(x))
      .catch(() => live && setFailed(true));
    return () => {
      live = false;
    };
  }, [stats, target]);
  const thin = useMemo(() => thinFaces(view(), stats, target, all), [all, stats, target, view]);
  const shape = useMemo(() => shapeOf(view(), target), [stats, target, view]);
  const rows = checkRows({ stats, wall: failed ? "fail" : all ? thin : "wait", shape, supported: !!supported }, t).map(({ fix, ...r }) => ({
    ...r,
    fix: fix && (() => ("op" in fix ? void run(fix.op) : open(fix.tool))),
  }));
  const faces = rows.find((r) => r.id === shown)?.faces ?? null;
  useEffect(() => view()?.setPicked(faces, RED, 0.85), [faces, view]);
  useEffect(() => () => view()?.setPicked(null), [view]);
  const n = rows.filter((r) => r.state === "warn" || r.state === "bad").length;
  const wait = rows.some((r) => r.state === "wait");
  return (
    <>
      <p role="status" className={`w-full rounded border px-2.5 py-1.5 text-[12.5px] font-semibold ${n ? "border-warn/50 bg-warn/10 text-warn" : wait ? "border-line text-muted" : "border-ok/50 bg-ok/10 text-ok"}`}>
        {n ? fmt(t.pcSome, { n }) : wait ? t.pcWait : t.pcReady}
      </p>
      <ul className="flex w-full flex-col">
        {rows.map((r) => (
          <li key={r.id} data-check={r.id} data-state={r.state} className="flex gap-2 border-b border-line py-1.5 last:border-0">
            <span className="mt-px shrink-0">{ICON[r.state]}</span>
            <div className="min-w-0 flex-1">
              <div className="text-[12.5px] font-semibold text-fg">{r.title}</div>
              <div className="text-[11.5px] leading-4 text-muted">{r.text}</div>
              {(r.faces || r.fix) && (
                <div className="mt-1 flex gap-1.5">
                  {r.faces && <SmallBtn onClick={() => setShown(shown === r.id ? null : r.id)}>{shown === r.id ? t.pcHide : t.pcShow}</SmallBtn>}
                  {r.fix && (
                    <SmallBtn disabled={busy} onClick={r.fix}>
                      {t.pcFix}
                    </SmallBtn>
                  )}
                </div>
              )}
            </div>
          </li>
        ))}
      </ul>
      {target === null && names.length > 1 && <Hint>{t.pcAll}</Hint>}
    </>
  );
}
