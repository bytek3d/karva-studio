import { useEffect, useRef, useState } from "react";
import { Printer, ChevronDown, Check } from "lucide-react";
import * as api from "../lib/api";
import { fmt, useT } from "../lib/i18n";

/** "Slicer'a gönder" + kurulu slicer listesi. Kurulu slicer yoksa görünmez. */
export function SlicerButton({ disabled, before, notify }: { disabled: boolean; before: () => Promise<boolean>; notify: (t: string, bad?: boolean) => void }) {
  const t = useT();
  const [slicers, setSlicers] = useState<api.Slicer[]>([]);
  const [pref, setPref] = useState<string | null>(null);
  const [open, setOpen] = useState(false);
  const [busy, setBusy] = useState(false);
  const box = useRef<HTMLDivElement>(null);

  const load = () =>
    api
      .slicerList()
      .then((r) => {
        setSlicers(r.slicers);
        setPref(r.preferred);
      })
      .catch(() => setSlicers([]));

  useEffect(() => {
    load();
  }, []);

  useEffect(() => {
    if (!open) return;
    const close = (e: MouseEvent) => !box.current?.contains(e.target as Node) && setOpen(false);
    window.addEventListener("mousedown", close);
    return () => window.removeEventListener("mousedown", close);
  }, [open]);

  if (slicers.length === 0) return null;
  const current = slicers.find((s) => s.id === pref) ?? slicers[0];

  const send = async (id?: string) => {
    setOpen(false);
    if (!(await before())) return;
    setBusy(true);
    try {
      const r = await api.sendToSlicer(id);
      if (id) setPref(id);
      notify(`${t.sentToSlicer}: ${r.slicer}${r.exported ? ` (${fmt(t.sentAs, { f: r.path.split(".").pop()!.toUpperCase() })})` : ""}`);
    } catch (e) {
      notify(String(e), true);
    } finally {
      setBusy(false);
    }
  };

  const off = disabled || busy;
  return (
    <div ref={box} className="relative flex">
      <button
        type="button"
        disabled={off}
        onClick={() => send()}
        title={`${t.sendToSlicer}: ${current.name}`}
        className="flex h-8 items-center gap-1.5 rounded-l-lg border border-line bg-panel2 pl-2.5 pr-2 font-medium transition hover:border-accent/60 hover:text-fg disabled:opacity-40"
      >
        <Printer size={15} className="text-accent" />
        <span className="max-w-[150px] truncate">{t.sendToSlicer}</span>
      </button>
      <button
        type="button"
        disabled={off}
        onClick={() => {
          if (!open) load();
          setOpen(!open);
        }}
        aria-label={t.chooseSlicer}
        className="flex h-8 w-7 items-center justify-center rounded-r-lg border border-l-0 border-line bg-panel2 text-muted transition hover:text-fg disabled:opacity-40"
      >
        <ChevronDown size={15} />
      </button>
      {open && (
        <div className="glass absolute left-0 top-9 z-50 min-w-[230px] rounded-xl border border-line p-1 shadow-lg">
          <div className="px-2.5 pb-1 pt-1.5 text-[11px] font-semibold uppercase tracking-wider text-muted">{t.chooseSlicer}</div>
          {slicers.map((s) => (
            <button
              key={s.id}
              type="button"
              onClick={() => send(s.id)}
              title={s.id}
              className="flex h-8 w-full items-center gap-2 rounded-lg px-2.5 text-left hover:bg-accent/15"
            >
              <span className="w-4 text-accent">{s.id === current.id && <Check size={14} />}</span>
              <span className="flex-1 truncate">{s.name}</span>
              {s.isDefault && <span className="text-[11px] text-muted">{t.slicerDefault}</span>}
            </button>
          ))}
        </div>
      )}
    </div>
  );
}
