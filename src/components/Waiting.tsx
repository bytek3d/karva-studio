import { useEffect, useState, type ReactNode } from "react";
import { workProgress } from "../lib/api";
import { fmt, useT } from "../lib/i18n";

/** Süren işin ilerlemesi 0..1; 0: henüz bilinmiyor. Aynı bekleyişte geri gitmez */
function useProgress() {
  const [at, setAt] = useState(0);
  useEffect(() => {
    let live = true;
    const id = setInterval(() => {
      workProgress()
        .then((x) => live && setAt((was) => Math.max(was, Math.min(0.99, x))))
        .catch(() => {});
    }, 200);
    return () => {
      live = false;
      clearInterval(id);
    };
  }, []);
  return at;
}

/** Beklerken: yapılan iş, biliniyorsa yüzdesi ve çubuk; bilinmiyorsa kayan çubuk */
export function Waiting({ text, children }: { text: string; children?: ReactNode }) {
  const t = useT();
  const at = useProgress();
  const pct = Math.round(at * 100);
  return (
    <div data-waiting role="status" className="flex w-full min-w-[210px] flex-col gap-1.5">
      <div className="flex items-center justify-between gap-3 text-[12.5px]">
        <span>{text}</span>
        {pct > 0 && <b className="tabular-nums">{fmt(t.percent, { n: pct })}</b>}
      </div>
      <div role="progressbar" aria-valuemin={0} aria-valuemax={100} aria-valuenow={pct || undefined} className="h-1.5 w-full overflow-hidden rounded-full bg-line">
        <div className={`h-full rounded-full bg-accent ${pct ? "transition-[width] duration-200" : "bar-slide w-1/3"}`} style={pct ? { width: `${pct}%` } : undefined} />
      </div>
      {children}
    </div>
  );
}
