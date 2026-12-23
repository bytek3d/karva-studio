import { useEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { ArrowLeftRight, ChevronDown, ChevronUp, Redo2, Undo2 } from "lucide-react";
import { useT } from "../lib/i18n";
import { tipOf } from "../lib/tips";
import { RIBBON, tabOf, type Tool } from "../lib/tools";
import { ToolArt } from "./ToolArt";
import { Swatches } from "./Toolbox";
import { IconButton } from "./ui";

const TIP_WIDTH = 320;

/** Çizimli ipucu kutusu: düğmenin altında, ekranın içinde kalacak biçimde */
function Tip({ tool, at }: { tool: Tool; at: DOMRect }) {
  const t = useT();
  const need = (tool.models ?? 1) > 1;
  return createPortal(
    <div role="tooltip" id={`tip-${tool.id}`} style={{ left: Math.max(6, Math.min(at.left, window.innerWidth - TIP_WIDTH - 6)), top: at.bottom + 6, width: TIP_WIDTH }} className="glass pointer-events-none fixed z-50 flex gap-3 rounded-lg p-3 shadow-lg">
      <div className="flex h-[76px] w-[76px] shrink-0 items-center justify-center rounded-md border border-line bg-panel2">
        <ToolArt id={tool.id} size={60} />
      </div>
      <div className="min-w-0 text-left">
        <div className="flex items-center gap-2 text-[13px] font-semibold text-fg">
          {t[tool.key]}
          {tool.shortcut && <kbd className="rounded border border-line bg-panel2 px-1.5 font-sans text-[11px] text-muted">{tool.shortcut.toUpperCase()}</kbd>}
        </div>
        <p className="mt-1 text-[12px] leading-[17px] text-muted">{tipOf(t, tool.id)}</p>
        {need && <p className="mt-1 text-[11.5px] text-warn">{t.tipModels}</p>}
      </div>
    </div>,
    document.body
  );
}

function RibbonButton({ tool, on, disabled, onClick }: { tool: Tool; on: boolean; disabled: boolean; onClick: () => void }) {
  const t = useT();
  const name = t[tool.key];
  const [tip, setTip] = useState<DOMRect | null>(null);
  const box = useRef<HTMLDivElement>(null);
  const timer = useRef(0);
  const show = (wait: number) => {
    window.clearTimeout(timer.current);
    timer.current = window.setTimeout(() => setTip(box.current?.getBoundingClientRect() ?? null), wait);
  };
  const hide = () => {
    window.clearTimeout(timer.current);
    setTip(null);
  };
  useEffect(() => () => window.clearTimeout(timer.current), []);
  return (
    // kapalı düğme fare olayı vermez: ipucunu çevresindeki kutu açar
    <div ref={box} className="shrink-0" onPointerEnter={() => show(350)} onPointerLeave={hide} onPointerDown={hide} onFocus={(e) => e.target.matches(":focus-visible") && show(0)} onBlur={hide}>
    <button
      type="button"
      disabled={disabled}
      aria-describedby={tip ? `tip-${tool.id}` : undefined}
      aria-label={name}
      aria-pressed={tool.op || tool.action === "add" ? undefined : on}
      onClick={onClick}
      className={`flex h-[70px] w-[63px] shrink-0 flex-col items-center gap-1 rounded-md border px-0.5 pt-1.5 text-center transition-colors disabled:pointer-events-none disabled:opacity-40 ${
        on ? "border-accent bg-accent/20 text-fg" : "border-transparent text-fg hover:border-line hover:bg-panel2"
      }`}
    >
      <ToolArt id={tool.id} size={30} />
      <span className="line-clamp-2 text-[11px] leading-[13px]">{name}</span>
    </button>
    {tip && <Tip tool={tool} at={tip} />}
    </div>
  );
}

export interface RibbonProps {
  active: string | null;
  busy: boolean;
  /** üçgen ağ görünümü açık mı */
  wire: boolean;
  /** tabladaki model sayısı: iki model isteyen araçlar tek modelde kapalıdır */
  models: number;
  pick: (x: Tool, toggle: boolean) => void;
  /** [boya rengi, ikinci renk] */
  colors: [string, string];
  setColors: (c: [string, string]) => void;
  canUndo: boolean;
  canRedo: boolean;
  onUndo: () => void;
  onRedo: () => void;
}

/** Office tarzı şerit: sekmeler, adlandırılmış gruplar, resimli düğmeler. Sekmeye çift tık şeridi daraltır. */
export function Ribbon({ active, wire, busy, models, pick, colors, setColors, canUndo, canRedo, onUndo, onRedo }: RibbonProps) {
  const t = useT();
  const [tab, setTab] = useState(RIBBON[0].id);
  const [open, setOpen] = useState(() => localStorage.getItem("ribbon") !== "closed");
  const toggle = () => {
    localStorage.setItem("ribbon", open ? "closed" : "open");
    setOpen(!open);
  };
  // kısayol ya da sağ tıkla seçilen aracın sekmesi öne gelir
  useEffect(() => {
    const x = active && tabOf(active);
    if (x) setTab(x);
  }, [active]);
  const cur = RIBBON.find((x) => x.id === tab)!;
  const [fg, bg] = colors;
  return (
    <div aria-label={t.tools} role="toolbar" className="z-10 shrink-0 border-b border-line bg-panel" style={{ "--paint": fg } as React.CSSProperties}>
      <div className="flex h-8 items-end gap-1 border-b border-line px-2" role="tablist">
        {RIBBON.map((x) => (
          <button
            key={x.id}
            type="button"
            role="tab"
            aria-selected={x.id === tab}
            onClick={() => {
              setTab(x.id);
              if (!open) toggle();
            }}
            onDoubleClick={() => open && toggle()}
            className={`h-7 border-b-2 px-3.5 text-[12.5px] font-medium transition-colors ${x.id === tab ? "border-accent text-fg" : "border-transparent text-muted hover:text-fg"}`}
          >
            {t[x.key]}
          </button>
        ))}
        <div className="ml-auto flex items-center">
          <IconButton icon={Undo2} label={`${t.undo} (Ctrl+Z)`} disabled={!canUndo || busy} onClick={onUndo} />
          <IconButton icon={Redo2} label={`${t.redo} (Ctrl+Y)`} disabled={!canRedo || busy} onClick={onRedo} />
          <IconButton icon={open ? ChevronUp : ChevronDown} label={open ? t.ribbonHide : t.ribbonShow} onClick={toggle} />
        </div>
      </div>
      {open && (
        <div className="flex overflow-x-auto px-1.5 pt-1">
          {cur.groups.map((g) => (
            <div key={g.key} role="group" aria-label={t[g.key]} className="flex shrink-0 flex-col border-r border-line px-1.5 last:border-r-0">
              <div className="flex gap-0.5">
                {g.tools.map((x) => (
                  <RibbonButton key={x.id} tool={x} on={x.id === "wire" ? wire : x.id === active} disabled={busy || models < (x.models ?? 1)} onClick={() => pick(x, true)} />
                ))}
                {g.key === "grpColors" && (
                  <div className="flex h-[70px] items-center gap-3 px-1.5">
                    <div className="relative h-11 w-11 shrink-0">
                      <button type="button" title={t.colorBack} aria-label={t.colorBack} onClick={() => setColors([bg, fg])} style={{ background: bg }} className="absolute right-0 bottom-0 h-7 w-7 rounded border border-line" />
                      <span title={t.colorFront} style={{ background: fg }} className="absolute top-0 left-0 h-7 w-7 rounded border border-line ring-2 ring-panel" />
                    </div>
                    <button type="button" title={`${t.colorSwap} (X)`} aria-label={t.colorSwap} onClick={() => setColors([bg, fg])} className="rounded p-1 text-muted hover:text-fg">
                      <ArrowLeftRight size={14} />
                    </button>
                    <div className="w-[190px]">
                      <Swatches value={fg} onChange={(c) => setColors([c, bg])} />
                    </div>
                  </div>
                )}
              </div>
              <div className="pb-0.5 text-center text-[10.5px] text-muted">{t[g.key]}</div>
            </div>
          ))}
        </div>
      )}
    </div>
  );
}
