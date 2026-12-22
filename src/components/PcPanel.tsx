import { useCallback, useEffect, useRef, useState } from "react";
import { CircleCheck, Cpu, MemoryStick, Monitor, TriangleAlert } from "lucide-react";
import type { LucideIcon } from "lucide-react";
import * as api from "../lib/api";
import { fmtNum } from "../lib/format";
import { fmt, useT } from "../lib/i18n";
import { type Measured, cpuScore, gpuScore, isSoftware, measureGpu, ramScore, saveMeasure, savedMeasure, totalScore } from "../lib/pcscore";
import { Button, Spinner } from "./ui";

const color = (s: number) => (s >= 7 ? "var(--color-ok)" : s >= 4 ? "var(--color-warn)" : "var(--color-bad)");
/** yazıdaki sayı ile renk/açıklama aynı basamaktan seçilir */
const round = (s: number) => Math.round(s * 10) / 10;

function Part({ icon: Icon, name, detail, note, score }: { icon: LucideIcon; name: string; detail: string; note: string; score: number | null }) {
  return (
    <div className="mt-2 flex items-center gap-3 rounded-xl border border-line bg-panel2/50 px-3 py-2">
      <div className="grid h-8 w-8 shrink-0 place-items-center rounded-lg bg-accent/15 text-accent">
        <Icon size={17} />
      </div>
      <div className="min-w-0 flex-1">
        <div className="truncate" title={detail}>
          <span className="font-semibold">{name}</span> <span className="text-[12px] text-muted">{detail}</span>
        </div>
        <div className="text-[12px] leading-snug text-muted">{note}</div>
      </div>
      {score !== null && (
        <div className="w-24 shrink-0">
          <div className="text-right font-semibold" style={{ color: color(score) }}>
            {fmtNum(score, 1)}
          </div>
          <div className="mt-1 h-1.5 overflow-hidden rounded-full bg-line">
            <div className="h-full rounded-full" style={{ width: `${score * 10}%`, background: color(score) }} />
          </div>
        </div>
      )}
    </div>
  );
}

function Need({ ok, name, value, fix }: { ok: boolean; name: string; value: string; fix: string }) {
  const Icon = ok ? CircleCheck : TriangleAlert;
  return (
    <div className="flex min-w-0 items-start gap-2 text-[12px] leading-snug">
      <Icon size={15} className={`mt-px shrink-0 ${ok ? "text-ok" : "text-warn"}`} />
      <div className="min-w-0">
        <div className="truncate" title={value}>
          <span className="font-semibold">{name}</span> <span className="text-muted">{value}</span>
        </div>
        {!ok && <div className="text-warn">{fix}</div>}
      </div>
    </div>
  );
}

/** Donanım puanı ve gerekli yazılımlar; ilk açılışta kendi ölçer, sonucu saklar */
export function PcPanel({ active, gpu, slicers, notify }: { active: boolean; gpu: string; slicers: api.Slicer[] | null; notify: (t: string, bad?: boolean) => void }) {
  const t = useT();
  const [info, setInfo] = useState<api.PcInfo | null>(null);
  const [got, setGot] = useState<Measured | null>(savedMeasure);
  const [busy, setBusy] = useState(false);
  const started = useRef(false);

  const measure = useCallback(async () => {
    setBusy(true);
    try {
      const i = await api.pcInfo(true);
      setInfo(i);
      const m = { seconds: i.seconds ?? 0, mtris: measureGpu() };
      saveMeasure(m);
      setGot(m);
    } catch (e) {
      notify(String(e), true);
    } finally {
      setBusy(false);
    }
  }, [notify]);

  useEffect(() => {
    if (!active || started.current) return;
    started.current = true;
    if (got) api.pcInfo(false).then(setInfo).catch((e) => notify(String(e), true));
    else measure();
  }, [active, got, measure, notify]);

  const pick = (s: number | null, texts: readonly [string, string, string]) => (s === null ? "" : texts[s >= 7 ? 0 : s >= 4 ? 1 : 2]);
  const cpu = got && !busy ? round(cpuScore(got.seconds)) : null;
  const ram = info && info.ram > 0 ? round(ramScore(info.ram)) : null;
  const card = got && !busy ? round(gpuScore(got.mtris, gpu)) : null;
  const total = cpu !== null && card !== null && info ? round(totalScore([cpu, card, ...(ram === null ? [] : [ram])])) : null;
  const level = total === null ? -1 : total >= 9 ? 0 : total >= 7 ? 1 : total >= 5 ? 2 : total >= 3 ? 3 : 4;

  const windows = /Windows/.test(navigator.userAgent);
  const webview = info?.webview ?? "";
  const webgl = got ? got.mtris > 0 && !isSoftware(gpu) : !isSoftware(gpu);

  return (
    <>
      <div className="flex min-h-[74px] items-center gap-4 rounded-xl border border-line bg-panel2/50 px-4 py-2.5">
        {total === null ? (
          <>
            <Spinner />
            <div className="flex-1 text-muted">{t.pcBusy}</div>
          </>
        ) : (
          <>
            <div className="shrink-0 text-center leading-none" style={{ color: color(total) }}>
              <span className="text-3xl font-bold">{fmtNum(total, 1)}</span>
              <span className="text-[13px] font-semibold"> / 10</span>
            </div>
            <div className="min-w-0 flex-1">
              <div className="font-semibold">{t.pcLevels[level][0]}</div>
              <div className="text-[12px] leading-snug text-muted">{t.pcLevels[level][1]}</div>
            </div>
          </>
        )}
        <Button onClick={measure} disabled={busy || !info}>
          {t.pcAgain}
        </Button>
      </div>
      <Part icon={Cpu} name={t.pcCpu} detail={info ? `${info.cpu} · ${fmt(t.pcThreads, { n: info.threads })}` : ""} note={pick(cpu, t.pcCpuNotes)} score={cpu} />
      <Part icon={MemoryStick} name={t.pcRam} detail={info && info.ram > 0 ? fmt(info.ramFree > 0 ? t.pcRamFree : t.pcRamAll, { n: fmtNum(info.ram, 1), f: fmtNum(info.ramFree, 1) }) : ""} note={pick(ram, t.pcRamNotes)} score={ram} />
      <Part icon={Monitor} name={t.gpuTitle} detail={gpu} note={isSoftware(gpu) ? t.gpuNone : pick(card, t.pcGpuNotes)} score={card} />
      <div className="mt-2 rounded-xl border border-line bg-panel2/50 px-3 py-2">
        <div className="mb-1.5 text-[11px] font-semibold uppercase tracking-wider text-muted">{t.pcNeeds}</div>
        <div className="grid grid-cols-2 gap-x-6 gap-y-1.5">
          <Need ok name={t.pcOs} value={info?.os ?? ""} fix="" />
          <Need ok={!info || (webview !== "" && (!windows || parseInt(webview) >= 111))} name={windows ? "WebView2" : "WebView"} value={webview} fix={t.pcWebviewFix} />
          <Need ok={webgl} name="WebGL 2" value={webgl ? t.pcWebglOk : ""} fix={t.pcWebglFix} />
          <Need ok={!slicers || slicers.length > 0} name="Slicer" value={(slicers ?? []).map((s) => s.name).join(", ")} fix={t.pcSlicerFix} />
        </div>
      </div>
      <p className="mt-2 text-[11.5px] text-muted">{t.pcNote}</p>
    </>
  );
}
