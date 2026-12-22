import { useState } from "react";
import { Layers, X, Save } from "lucide-react";
import { WRITE_FORMATS, type Format, type SaveOptions } from "../lib/api";
import { useT } from "../lib/i18n";
import { Button } from "./ui";

export type SaveKind = Format | "3bc";

/** Kayıt biçimi ve seçenekleri; konum ardından sistem penceresiyle seçilir */
export function SaveDialog({
  initial,
  hasColors,
  onCancel,
  onSave,
}: {
  initial: SaveKind;
  hasColors: boolean;
  onCancel: () => void;
  onSave: (f: SaveKind, o: SaveOptions) => void;
}) {
  const t = useT();
  const start: SaveKind = initial === "3bc" || WRITE_FORMATS.some((f) => f.id === initial) ? initial : "stl";
  const [fmt, setFmt] = useState<SaveKind>(start);
  const [ascii, setAscii] = useState(false);
  const [colors, setColors] = useState(true);
  const info = WRITE_FORMATS.find((f) => f.id === fmt);

  return (
    <div className="fixed inset-0 z-50 grid place-items-center bg-black/45 " onMouseDown={onCancel}>
      <div className="w-[420px] rounded-lg border border-line bg-panel p-5 shadow-lg" onMouseDown={(e) => e.stopPropagation()}>
        <div className="mb-4 flex items-center justify-between">
          <h2 className="text-base font-semibold">{t.saveTitle}</h2>
          <button type="button" className="text-muted hover:text-fg" onClick={onCancel} aria-label={t.cancel}>
            <X size={18} />
          </button>
        </div>
        <button
          type="button"
          aria-pressed={fmt === "3bc"}
          onClick={() => setFmt("3bc")}
          className={`mb-4 flex w-full items-center gap-3 rounded-lg border p-3 text-left transition ${fmt === "3bc" ? "border-accent bg-accent/15" : "border-line bg-panel2 hover:border-accent/50"}`}
        >
          <Layers size={22} className="shrink-0 text-accent" />
          <span>
            <span className="block font-semibold">{t.saveProject}</span>
            <span className="block text-[12px] text-muted">{t.saveProjectHint}</span>
          </span>
        </button>
        <div className="mb-1.5 text-muted">{t.saveFormat}</div>
        <div className="mb-4 grid grid-cols-5 gap-1.5">
          {WRITE_FORMATS.map((f) => (
            <button
              key={f.id}
              type="button"
              onClick={() => setFmt(f.id)}
              className={`h-10 rounded-lg border font-semibold transition ${
                fmt === f.id ? "border-accent bg-accent/15 text-accent" : "border-line bg-panel2 text-fg hover:border-accent/50"
              }`}
            >
              {f.label}
            </button>
          ))}
        </div>
        <div className="space-y-2">
          {info?.ascii && (
            <label className="flex cursor-pointer items-center gap-2">
              <input type="checkbox" checked={ascii} onChange={(e) => setAscii(e.target.checked)} className="accent-[var(--color-accent)]" />
              {t.ascii}
            </label>
          )}
          {hasColors && info?.color && (
            <label className="flex cursor-pointer items-center gap-2">
              <input type="checkbox" checked={colors} onChange={(e) => setColors(e.target.checked)} className="accent-[var(--color-accent)]" />
              {t.keepColors}
            </label>
          )}
          {hasColors && info && !info.color && <p className="rounded-lg bg-warn/10 p-2 text-warn">{t.colorLost}</p>}
        </div>
        <div className="mt-5 flex justify-end gap-2">
          <Button onClick={onCancel}>{t.cancel}</Button>
          <Button primary icon={Save} onClick={() => onSave(fmt, { ascii: info?.ascii && ascii, noColors: !colors })}>
            {t.chooseLocation}
          </Button>
        </div>
      </div>
    </div>
  );
}
