import { fmtPlain, fmtShort } from "../lib/format";
import { createContext, useContext, useEffect, useId, useRef, useState, type ReactNode } from "react";
import { flushSync } from "react-dom";
import { Check as Tick, ChevronDown, ChevronUp, Eye, Minus, Plus, RotateCcw, Undo2, X } from "lucide-react";
import { useT } from "../lib/i18n";
import { AXES, AXIS_COLORS } from "../lib/tools";
import { RIM_EVENT, RIM_WALL, type MeshStats, type Vec3 } from "../lib/api";

/** Ayar panelinin ortak denetimleri ve kancaları */

// ---------------------------------------------------------------- küçük denetimler

export function Field({ label, children }: { label: ReactNode; children: ReactNode }) {
  return (
    <div className="flex w-full flex-wrap items-center justify-between gap-x-2 gap-y-1">
      <span className="flex items-center gap-1 text-[12px] whitespace-nowrap text-muted">{label}</span>
      <div className="flex min-w-0 items-center gap-2">{children}</div>
    </div>
  );
}

/** Paneldeki, varsayılanı bilinen ayarlar: başlıktaki "Varsayılana dön" hepsini buradan sıfırlar */
export interface Defaults {
  items: Map<string, () => void>;
  sync: () => void;
}
export const DefaultsContext = createContext<Defaults | null>(null);

const same = (a: unknown, b: unknown) => (typeof a === "number" && typeof b === "number" ? Math.abs(a - b) < 1e-4 : Object.is(a, b));

/** Değer varsayılandan farklıysa küçük sıfırlama düğmesi. `def` verilmezse hiç çıkmaz */
export function useReset<V>(label: string, value: V, def: V | undefined, onChange: (v: V) => void): ReactNode {
  const t = useT();
  const id = useId();
  const hub = useContext(DefaultsContext);
  const changed = def !== undefined && !same(value, def);
  const back = useLatest(() => onChange(def as V));
  useEffect(() => {
    if (!hub || !changed) return;
    hub.items.set(id, () => back.current());
    hub.sync();
    return () => {
      hub.items.delete(id);
      hub.sync();
    };
  }, [hub, changed, id, back]);
  if (!changed) return null;
  return (
    <button type="button" title={t.resetOne} aria-label={`${t.resetOne}: ${label}`} onClick={() => back.current()} className="grid h-5 w-5 shrink-0 place-items-center rounded text-warn transition hover:bg-panel2 hover:text-fg">
      <RotateCcw size={12} />
    </button>
  );
}

export function Check({ label, value, onChange, def }: { label: string; value: boolean; onChange: (v: boolean) => void; def?: boolean }) {
  const reset = useReset(label, value, def, onChange);
  return (
    <div className="flex min-h-5 w-full items-center gap-1 text-[12px]">
      <label className="flex items-center gap-2">
        <input type="checkbox" checked={value} onChange={(e) => onChange(e.target.checked)} className="accent-[var(--color-accent)]" />
        {label}
      </label>
      {reset}
    </div>
  );
}

/** Sayı kutusu: serbestçe silinip yazılır, değer Enter'a basınca ya da kutudan çıkınca işlenir (sınıra çekme de o zaman).
 *  Esc yazılanı bırakır; ok tuşları ve oklar hemen işler. `onEnter` yeni değerle çalışır */
export function Num({ value, onChange, step = 1, label, onEnter, def }: { value: number; onChange: (v: number) => void; step?: number; label: string; onEnter?: () => void; def?: number }) {
  const reset = useReset(label, value, def, onChange);
  const [text, setText] = useState<string | null>(null);
  const enter = useLatest(onEnter);
  const shown = fmtPlain(Number.isFinite(value) ? value : 0, 2);
  const commit = () => {
    if (text === null) return;
    const v = parseTyped(text);
    // panelin yeni değeri görmesi beklenir: hemen ardından onEnter çalışabilir
    flushSync(() => {
      setText(null);
      if (v !== null && text !== shown) onChange(v);
    });
  };
  const nudge = (d: number) => {
    const from = (text === null ? null : parseTyped(text)) ?? value;
    setText(null);
    onChange(+(from + d * step).toFixed(4));
  };
  return (
    <>
      {reset}
      <span className="group/num relative inline-flex">
        <input
          type="text"
          inputMode="decimal"
          autoComplete="off"
          aria-label={label}
          data-typing={text === null ? undefined : ""}
          value={text ?? shown}
          onChange={(e) => setText(e.target.value)}
          onBlur={commit}
          onKeyDown={(e) => {
            if (e.key === "ArrowUp" || e.key === "ArrowDown") {
              e.preventDefault();
              nudge(e.key === "ArrowUp" ? 1 : -1);
            } else if (e.key === "Escape" && text !== null) {
              e.stopPropagation();
              setText(null);
            } else if (e.key === "Enter") {
              // ilk Enter yazılanı işler; panelin kendi Enter'ı aynı basışta çalışmasın
              if (text !== null) e.stopPropagation();
              commit();
              enter.current?.();
            }
          }}
          className="h-7 w-[68px] rounded border border-line bg-panel2 pr-4 pl-1.5 text-fg tabular-nums outline-none focus:border-accent"
        />
        <span className="absolute inset-y-px right-px flex w-3.5 flex-col opacity-0 transition group-focus-within/num:opacity-100 group-hover/num:opacity-100">
          {([1, -1] as const).map((d) => (
            <button key={d} type="button" tabIndex={-1} aria-label={`${label} ${d > 0 ? "+" : "−"}${step}`} onPointerDown={(e) => e.preventDefault()} onMouseDown={(e) => e.preventDefault()} onClick={() => nudge(d)} className="grid flex-1 place-items-center text-muted hover:text-fg">
              {d > 0 ? <ChevronUp size={11} /> : <ChevronDown size={11} />}
            </button>
          ))}
        </span>
      </span>
    </>
  );
}

/** "12,5 mm", "0.8", "-3" gibi yazılan sayı; tanınmazsa null */
export function parseTyped(text: string): number | null {
  const s = text.trim().replace(/\s+/g, "").replace(/[^\d.,+-].*$/, "").replace(",", ".");
  return /^[+-]?(\d+\.?\d*|\.\d+)$/.test(s) ? parseFloat(s) : null;
}

/** Gösterilen değer; çift tıklayınca yazılır. Enter ya da dışarı tıklama işler, Esc vazgeçer */
export function Typed({ label, value, digits, unit = "", onCommit }: { label: string; value: number; digits: number; unit?: string; onCommit: (v: number) => void }) {
  const t = useT();
  const [text, setText] = useState<string | null>(null);
  const open = () => setText(fmtPlain(value, digits));
  const done = (keep: boolean) => {
    // Enter kutuyu kapatırken odak da düşer: ikinci kez işlenmesin
    if (text === null) return;
    const v = keep ? parseTyped(text) : null;
    setText(null);
    if (v !== null && text !== fmtPlain(value, digits)) onCommit(v);
  };
  if (text === null)
    return (
      <span role="button" tabIndex={0} data-typed aria-label={`${label}: ${fmtShort(value, digits)}${unit}`} title={t.typeTip} onDoubleClick={open} onKeyDown={(e) => {
        if (e.key !== "Enter") return;
        e.preventDefault();
        e.stopPropagation();
        open();
      }} className="cursor-text rounded border border-transparent px-1 select-none hover:border-line hover:bg-panel2 focus-visible:border-accent focus-visible:outline-none">
        {fmtShort(value, digits)}
        {unit}
      </span>
    );
  return (
    <span className="flex items-center">
      <input
        autoFocus
        type="text"
        inputMode="decimal"
        data-typing
        aria-label={label}
        value={text}
        onFocus={(e) => e.target.select()}
        onChange={(e) => setText(e.target.value)}
        onBlur={() => done(true)}
        onKeyDown={(e) => {
          if (e.key !== "Enter" && e.key !== "Escape") return;
          // panelin kendi Enter/Esc'i de çalışmasın
          e.preventDefault();
          e.stopPropagation();
          done(e.key === "Enter");
        }}
        className="h-5 w-14 rounded border border-accent bg-panel2 px-1 text-right text-fg tabular-nums outline-none"
      />
      {unit}
    </span>
  );
}

export function Slider({ label, value, onChange, min, max, step, unit = "", nudge, def }: { label: string; value: number; onChange: (v: number) => void; min: number; max: number; step: number; unit?: string; /** verilirse sağda bu kadar azaltıp artıran düğmeler çıkar */ nudge?: number; def?: number }) {
  const reset = useReset(label, value, def, onChange);
  const move = (d: number) => onChange(Math.min(max, Math.max(min, +(value + d).toFixed(3))));
  const button = (d: number, Icon: typeof Plus) => (
    <button type="button" aria-label={`${label} ${d > 0 ? "+" : "−"}${Math.abs(d)}`} title={`${d > 0 ? "+" : "−"}${Math.abs(d)}${unit}`} disabled={d > 0 ? value >= max : value <= min} onClick={() => move(d)} className="grid h-5 w-5 place-items-center rounded border border-line bg-panel2 text-muted transition hover:border-accent hover:text-fg disabled:opacity-40">
      <Icon size={12} />
    </button>
  );
  return (
    <div className="w-full">
      <div className="flex items-center justify-between text-[12px]">
        <span className="flex h-5 items-center gap-1 text-muted">
          {label}
          {reset}
        </span>
        <span className="flex items-center gap-1 text-fg tabular-nums">
          {/* tam adımlı ayar tam sayı ister */}
          <Typed label={label} value={value} digits={step < 1 ? 2 : 0} unit={unit} onCommit={(v) => onChange(Math.min(max, Math.max(min, step < 1 ? v : Math.round(v))))} />
          {nudge && button(-nudge, Minus)}
          {nudge && button(nudge, Plus)}
        </span>
      </div>
      <input type="range" aria-label={label} min={min} max={max} step={step} value={value} onChange={(e) => onChange(parseFloat(e.target.value))} className="block w-full accent-[var(--color-accent)]" />
    </div>
  );
}

export function Seg<V extends string | number>({ value, options, onChange, def, label = "" }: { value: V | null; options: { v: V; label: string }[]; onChange: (v: V) => void; def?: V; label?: string }) {
  const reset = useReset<V | null>(label, value, def, (v) => onChange(v as V));
  const seg = (
    <div className="flex flex-wrap rounded border border-line bg-panel2 p-0.5">
      {options.map((o) => (
        <button
          key={String(o.v)}
          type="button"
          onClick={() => onChange(o.v)}
          className={`h-6 flex-1 rounded-sm px-2 text-[12px] whitespace-nowrap font-medium transition ${value === o.v ? "bg-accent text-white" : "text-muted hover:text-fg"}`}
        >
          {o.label}
        </button>
      ))}
    </div>
  );
  return def === undefined ? (
    seg
  ) : (
    <div className="flex items-center gap-1">
      {seg}
      {reset}
    </div>
  );
}

/** Şeritteki gibi altı çizgili sekmeler: tek satır, panelin enine yayılır */
export function Tabs<V extends string>({ value, options, onChange }: { value: V | null; options: { v: V; label: string }[]; onChange: (v: V) => void }) {
  return (
    <div role="group" className="flex w-full flex-wrap justify-between border-b border-line">
      {options.map((o) => (
        <button
          key={o.v}
          type="button"
          aria-pressed={value === o.v}
          onClick={() => onChange(o.v)}
          className={`-mb-px h-7 border-b-2 px-1.5 text-[12px] font-medium whitespace-nowrap transition ${value === o.v ? "border-accent text-fg" : "border-transparent text-muted hover:text-fg"}`}
        >
          {o.label}
        </button>
      ))}
    </div>
  );
}

export function XYZ({ v, set, step = 1, onEnter }: { v: Vec3; set: (i: number, x: number) => void; step?: number; onEnter?: () => void }) {
  return (
    <div className="flex gap-2">
      {AXES.map((a, i) => (
        <div key={a} className="flex items-center gap-1">
          <span className={`text-[11px] font-bold ${AXIS_COLORS[i]}`}>{a}</span>
          <Num label={a} value={v[i]} step={step} onChange={(x) => set(i, x)} onEnter={onEnter} />
        </div>
      ))}
    </div>
  );
}

export type Rim = "open" | "ends" | "full";
/** Açık yüzeyin dış kenarı: açık kalsın, yalnız uçları kapansın ya da altı örtülsün */
export function RimChoice({ rim, wall, set }: { rim: Rim; wall: number; set: (p: { rim?: Rim; wall?: number }) => void }) {
  const t = useT();
  useRimEvent(() => set({ rim: "ends" }));
  return (
    <>
      <Field label={t.repRim}>
        <Seg value={rim} def="open" label={t.repRim} options={[{ v: "open", label: t.rimOpen }, { v: "ends", label: t.rimEnds }, { v: "full", label: t.rimFull }]} onChange={(rim) => set({ rim })} />
      </Field>
      {rim === "ends" && <Slider label={t.rimWall} value={wall} def={RIM_WALL} onChange={(wall) => set({ wall })} min={0.4} max={5} step={0.1} unit=" mm" nudge={0.1} />}
      <Hint>{rim === "open" ? t.repRimTip : rim === "ends" ? t.rimEndsTip : t.rimFullTip}</Hint>
    </>
  );
}

/** Önizlemede "Uçları kapat"a basılınca panelin seçimi de değişir */
function useRimEvent(on: () => void) {
  const f = useRef(on);
  f.current = on;
  useEffect(() => {
    const go = () => f.current();
    window.addEventListener(RIM_EVENT, go);
    return () => window.removeEventListener(RIM_EVENT, go);
  }, []);
}

/** Birden çok yer seçilen araçlarda sayı ve kaldırma düğmeleri; tek yerde görünmez. `short`: başka denetimin yanında */
export function Picks({ n, last, none, short }: { n: number; last: () => void; none: () => void; short?: boolean }) {
  const t = useT();
  if (n < 2) return null;
  const btn = "grid h-6 w-7 shrink-0 place-items-center rounded border border-line bg-panel2 text-fg transition hover:border-accent/60";
  return (
    <div className={`flex items-center gap-1.5 text-[12.5px] font-medium whitespace-nowrap ${short ? "shrink-0" : "w-full"}`}>
      <span className={short ? "" : "mr-auto"} title={t.pkCount}>
        {short ? n : `${t.pkCount}: ${n}`}
      </span>
      <button type="button" title={t.pkLast} aria-label={t.pkLast} onClick={last} className={btn}>
        <Undo2 size={13} />
      </button>
      <button type="button" title={t.pkNone} aria-label={t.pkNone} onClick={none} className={btn}>
        <X size={13} />
      </button>
    </div>
  );
}

export function SmallBtn({ children, onClick, disabled }: { children: ReactNode; onClick: () => void; disabled?: boolean }) {
  return (
    <button
      type="button"
      disabled={disabled}
      onClick={onClick}
      className="h-7 rounded border border-line bg-panel2 px-2 text-[12px] font-medium whitespace-nowrap text-fg transition hover:border-accent/60 disabled:opacity-40"
    >
      {children}
    </button>
  );
}

export function Apply({ onClick, disabled, label, note }: { onClick: () => void; disabled?: boolean; /** boşsa "Önizle": sonuç önce gösterilir */ label?: string; note?: string }) {
  const t = useT();
  const now = useLatest({ onClick, disabled });
  return (
    // uzun panelde de hep görünsün: kaydırma alanının altına yapışır
    <div className="sticky -bottom-3 z-10 w-full bg-panel py-2">
      {/* `disabled` değil: sayı yazıp doğrudan buna basınca değer önce işlenir, düğme ancak o an açılır. Yakalama: değer işlenince satır kayarsa tıklama yine bu düğmenindir */}
      <button type="button" data-apply aria-disabled={disabled} onPointerDown={(e) => e.currentTarget.setPointerCapture(e.pointerId)} onClick={() => !now.current.disabled && now.current.onClick()} className="flex h-8 w-full items-center justify-center gap-1.5 rounded bg-accent px-3 font-semibold text-white transition hover:brightness-110 aria-disabled:cursor-default aria-disabled:opacity-40 aria-disabled:hover:brightness-100">
        {label ? <Tick size={14} /> : <Eye size={14} />} {label ?? t.pvBtn}
      </button>
      {note && <p className="mt-1 text-center text-[11.5px] leading-4 text-warn">{note}</p>}
    </div>
  );
}

export const SELECT = "h-7 rounded border border-line bg-panel2 px-1.5 text-[12px] text-fg outline-none focus:border-accent";

/** SVG'nin küçük resmi; resim olarak yüklendiği için içindeki betik çalışmaz */
export const SvgThumb = ({ svg }: { svg: string }) => <img alt="" src={`data:image/svg+xml;charset=utf-8,${encodeURIComponent(svg)}`} className="h-full w-full bg-white object-contain" />;

export const Hint = ({ children }: { children: ReactNode }) => <p className="w-full text-[11.5px] leading-4 text-muted">{children}</p>;

export const ZERO: Vec3 = [0, 0, 0];
export const setAt = (v: Vec3, i: number, x: number) => v.map((o, k) => (k === i ? x : o)) as Vec3;
export const dimsOf = (s: MeshStats) => [0, 1, 2].map((i) => s.aabb.max[i] - s.aabb.min[i]) as Vec3;

/** Son değeri okuyan ref: sahneye bir kez verilen geri çağrılar eski `run`'ı tutmasın */
export function useLatest<V>(v: V) {
  const r = useRef(v);
  r.current = v;
  return r;
}

/** Photoshop'taki gibi [ ve ] fırçayı küçültüp büyütür */
export function useBrushKeys(setRadius: (f: (r: number) => number) => void, min: number, max: number) {
  useEffect(() => {
    const key = (e: KeyboardEvent) => {
      if (e.key === "[" || e.key === "]") setRadius((r) => Math.min(max, Math.max(min, r * (e.key === "]" ? 1.15 : 1 / 1.15))));
    };
    window.addEventListener("keydown", key);
    return () => window.removeEventListener("keydown", key);
  }, [setRadius, min, max]);
}

/** Son kullanılan kenar açısı (oturum boyunca) */
export let lastEdge = 30;

export function EdgeAngle({ value, onChange }: { value: number; onChange: (v: number) => void }) {
  const t = useT();
  return (
    <div className="w-full" title={t.edgeTip}>
      <Slider
        label={t.optEdge}
        value={value}
        def={30}
        min={1}
        max={89}
        step={1}
        unit="°"
        onChange={(v) => {
          lastEdge = v;
          onChange(v);
        }}
      />
    </div>
  );
}

