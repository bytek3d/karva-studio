import { useEffect, useRef, useState } from "react";
import { Minus, Plus, X } from "lucide-react";
import type { SceneView } from "../lib/scene";
import type { MeshStats } from "../lib/api";
import { useT } from "../lib/i18n";
import { Num, Seg, Typed } from "./controls";
import { IconButton } from "./ui";

/** Dilimleyicideki gibi katman kaydırıcısı: üstte kalan katmanlar gizlenir. Yalnız görünümdür */
export function LayerSlider({ stats, view, right, close }: { stats: MeshStats; view: () => SceneView | null; /** sağdan uzaklık (px) */ right: number; close: () => void }) {
  const t = useT();
  const [height, setHeight] = useState(0.2);
  const [raw, setRaw] = useState(false);
  /** kesit yüksekliği (mm); null: en üst. Katman boyu değişince yer kaymasın diye sayı değil mm tutulur */
  const [z, setZ] = useState<number | null>(null);
  const min = stats.aabb.min[2];
  const count = Math.max(1, Math.ceil((stats.aabb.max[2] - min) / height - 1e-4));
  const at = z === null ? count : Math.min(count, Math.max(1, Math.round(z / height)));
  const go = (n: number) => setZ(n >= count ? null : Math.max(1, n) * height);
  const box = useRef<HTMLDivElement>(null);

  // tam katman sınırındaki düz yüzey titremesin diye kıl payı yukarıdan kesilir
  useEffect(() => view()?.setSection(at >= count ? null : { axis: 2, pos: min + at * height + 0.002, flip: true, raw }), [at, count, height, min, raw, view]);
  useEffect(() => () => view()?.setSection(null), [view]);

  const move = useRef(go);
  move.current = (d) => go(at + d);
  useEffect(() => {
    // React tekerlek dinleyicisi sayfanın kaymasını durduramaz
    const el = box.current!;
    const wheel = (e: WheelEvent) => {
      e.preventDefault();
      move.current((e.deltaY < 0 ? 1 : -1) * (e.shiftKey || e.ctrlKey ? 10 : 1));
    };
    el.addEventListener("wheel", wheel, { passive: false });
    return () => el.removeEventListener("wheel", wheel);
  }, []);

  return (
    <div ref={box} aria-label={t.layers3d} role="group" style={{ right }} className="glass absolute top-3 bottom-[150px] z-10 flex w-[116px] flex-col items-center gap-1.5 rounded-xl p-2 text-[12px] shadow-md">
      <div className="flex w-full items-center justify-between">
        <span className="font-semibold">{t.lyTitle}</span>
        <IconButton icon={X} label={t.lyClose} size={14} onClick={close} className="!h-6 !w-6" />
      </div>
      <Seg value={raw ? "raw" : "full"} options={[{ v: "raw", label: t.secRaw }, { v: "full", label: t.secFull }]} onChange={(v) => setRaw(v === "raw")} />
      <div className="text-center tabular-nums">
        <div className="flex items-center justify-center gap-1 font-semibold">
          <Typed label={t.lyTitle} value={at} digits={0} onCommit={(n) => go(Math.round(n))} /> / {count}
        </div>
        <div className="flex justify-center text-muted">
          <Typed label="Z" value={Math.min(at * height, stats.aabb.max[2] - min)} digits={2} unit=" mm" onCommit={(mm) => go(Math.round(mm / height))} />
        </div>
      </div>
      <IconButton icon={Plus} label={t.lyUp} size={14} disabled={at >= count} onClick={() => go(at + 1)} className="!h-6 !w-6" />
      <Track value={at} max={count} label={t.lyTitle} onChange={go} />
      <IconButton icon={Minus} label={t.lyDown} size={14} disabled={at <= 1} onClick={() => go(at - 1)} className="!h-6 !w-6" />
      <div className="flex items-center gap-1 text-muted" title={t.lyHeight}>
        <Num label={t.lyHeight} value={height} step={0.05} onChange={(v) => v >= 0.02 && setHeight(Math.min(v, 10))} />
        mm
      </div>
    </div>
  );
}

/**
 * Dikey kaydırıcı. Tarayıcının dikey `range`i ince ve zor tutuluyor; burada bütün şerit tutulur, tutamaç fareyle
 * aynı hızda gider ve fare şeritten çıksa da sürükleme sürer.
 */
function Track({ value, max, label, onChange }: { value: number; max: number; label: string; onChange: (v: number) => void }) {
  const bar = useRef<HTMLDivElement>(null);
  /** tutulan yerin tutamaç ortasına uzaklığı (px) */
  const grab = useRef<number | null>(null);
  const share = max > 1 ? (value - 1) / (max - 1) : 1;
  const set = (y: number) => {
    const r = bar.current!.getBoundingClientRect();
    onChange(1 + Math.round(Math.min(1, Math.max(0, (r.bottom - y) / r.height)) * (max - 1)));
  };
  const steps: Record<string, number> = { ArrowUp: 1, ArrowRight: 1, ArrowDown: -1, ArrowLeft: -1, PageUp: 10, PageDown: -10, Home: -max, End: max };
  return (
    <div
      role="slider"
      tabIndex={0}
      aria-label={label}
      aria-orientation="vertical"
      aria-valuemin={1}
      aria-valuemax={max}
      aria-valuenow={value}
      className="flex min-h-0 w-14 flex-1 cursor-ns-resize touch-none justify-center py-2.5 outline-none select-none focus-visible:ring-1 focus-visible:ring-accent"
      onPointerDown={(e) => {
        if (e.button !== 0) return;
        e.currentTarget.setPointerCapture(e.pointerId);
        const r = bar.current!.getBoundingClientRect();
        const off = e.clientY - (r.bottom - share * r.height);
        // tutamaçtan tutulduysa yerinden sıçramaz, şeride basıldıysa oraya gider
        grab.current = Math.abs(off) <= 10 ? off : 0;
        if (Math.abs(off) > 10) set(e.clientY);
      }}
      onPointerMove={(e) => grab.current !== null && set(e.clientY - grab.current)}
      onPointerUp={() => (grab.current = null)}
      onLostPointerCapture={() => (grab.current = null)}
      onKeyDown={(e) => {
        const d = steps[e.key];
        if (!d) return;
        e.preventDefault();
        e.stopPropagation();
        onChange(Math.min(max, Math.max(1, value + d)));
      }}
    >
      <div ref={bar} className="relative h-full w-2 rounded-full bg-line">
        <div className="absolute inset-x-0 bottom-0 rounded-full bg-accent" style={{ height: `${share * 100}%` }} />
        <div className="absolute left-1/2 h-5 w-9 -translate-x-1/2 translate-y-1/2 rounded-md border-2 border-white bg-accent shadow" style={{ bottom: `${share * 100}%` }} />
      </div>
    </div>
  );
}
