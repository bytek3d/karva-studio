import { useEffect, useRef, useState, type ReactNode } from "react";
import type { LucideIcon } from "lucide-react";
import { useT } from "../lib/i18n";
import { PALETTE } from "../lib/tools";

/** Dışarı tıklayınca ya da Esc ile kapanan, ekrana sığdırılan yüzen kutu */
export function Popover({ x, y, onClose, children, className = "" }: { x: number; y: number; onClose: () => void; children: ReactNode; className?: string }) {
  const ref = useRef<HTMLDivElement>(null);
  const [pos, setPos] = useState({ x, y });
  const close = useRef(onClose);
  close.current = onClose;
  useEffect(() => {
    const r = ref.current!.getBoundingClientRect();
    setPos({ x: Math.max(4, Math.min(x, window.innerWidth - r.width - 4)), y: Math.max(4, Math.min(y, window.innerHeight - r.height - 4)) });
  }, [x, y]);
  useEffect(() => {
    const down = (e: PointerEvent) => {
      if (!ref.current?.contains(e.target as Node)) close.current();
    };
    const key = (e: KeyboardEvent) => {
      if (e.key !== "Escape") return;
      e.stopPropagation();
      close.current();
    };
    window.addEventListener("pointerdown", down, true);
    window.addEventListener("keydown", key, true);
    return () => {
      window.removeEventListener("pointerdown", down, true);
      window.removeEventListener("keydown", key, true);
    };
  }, []);
  return (
    <div ref={ref} style={{ left: pos.x, top: pos.y }} onContextMenu={(e) => e.preventDefault()} className={`glass fixed z-50 rounded-md p-1 shadow-lg ${className}`}>
      {children}
    </div>
  );
}

export function MenuItem({ icon: Icon, label, shortcut, onClick, active, disabled }: { icon: LucideIcon; label: string; shortcut?: string; onClick: () => void; active?: boolean; disabled?: boolean }) {
  return (
    <button
      type="button"
      role="menuitem"
      disabled={disabled}
      onClick={onClick}
      className={`flex h-8 w-full items-center gap-2.5 rounded px-2 text-left text-[12.5px] whitespace-nowrap disabled:pointer-events-none disabled:opacity-40 ${
        active ? "bg-accent/20 text-accent" : "hover:bg-accent hover:text-white"
      }`}
    >
      <Icon size={16} strokeWidth={1.8} />
      <span className="flex-1">{label}</span>
      {shortcut && <kbd className="pl-4 font-sans text-[11px] opacity-60">{shortcut.toUpperCase()}</kbd>}
    </button>
  );
}

export function Swatches({ value, onChange }: { value: string; onChange: (c: string) => void }) {
  const t = useT();
  return (
    <div className="flex flex-wrap items-center gap-1">
      {PALETTE.map((c) => (
        <button
          key={c}
          type="button"
          title={c}
          aria-label={c}
          onClick={() => onChange(c)}
          style={{ background: c }}
          className={`h-5 w-5 rounded-sm border ${value === c ? "border-accent ring-2 ring-accent/50" : "border-line"}`}
        />
      ))}
      <input
        type="color"
        title={t.customColor}
        aria-label={t.customColor}
        value={value}
        onChange={(e) => onChange(e.target.value)}
        className="h-6 w-8 cursor-pointer rounded-sm border border-line bg-panel2 p-0.5"
      />
    </div>
  );
}
