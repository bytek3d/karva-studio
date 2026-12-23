import { AlertTriangle, Box, Eye, EyeOff, Lock, Pencil, Trash2 } from "lucide-react";
import { fmt, useT, type T } from "../lib/i18n";
import type { LayerInfo } from "../lib/api";
import { canEdit } from "../lib/memo";
import { toolById } from "../lib/tools";
import { canEditPart } from "./PartTools";
import { ToolArt } from "./ToolArt";
import { IconButton } from "./ui";

/** Adı araç kimliğinden farklı olan işlemler → aynı çizim ve adı kullanan araç */
const TOOL: Record<string, string> = {
  layFlatFace: "layFlat",
  setDistance: "resizeRound",
  screwThread: "thread",
  layDir: "layFlat",
  removeSmallShells: "removeShells",
  healAll: "defects",
  addShape: "shape",
  region: "select",
  brushSmooth: "smooth",
};

export const editable = (l: LayerInfo) => l.steps === 1 && (canEdit(l.id) || (["text", "svgPart", "partAdd", "partCut", "addShape"].includes(l.op) && canEditPart(l.id)));

export const layerName = (l: LayerInfo, t: T) => label(l.op, t);
function label(op: string, t: T): string {
  if (op === "removeObject") return t.removeModel;
  if (op === "removeShell") return t.ctxRemovePart;
  if (op === "keepShell") return t.ctxKeepPart;
  const tool = toolById(TOOL[op] ?? op);
  return tool ? t[tool.key] : op;
}

/** Yapılan işlemler, en yenisi üstte: göz kapatır/açar, çöp kutusu siler; model kalan katmanlarla yeniden hesaplanır */
export function LayerList({ layers, busy, set, edit }: { layers: LayerInfo[]; busy: boolean; set: (id: number, on: boolean | null) => void; /** eklenen yazı ve şekli yeniden açar */ edit: (id: number) => void }) {
  const t = useT();
  return (
    <section className="mt-4">
      <h3 className="mb-1 text-[11px] font-semibold uppercase tracking-wider text-muted">
        {t.layers} ({layers.length})
      </h3>
      <div className="max-h-[300px] overflow-y-auto rounded border border-line">
        {[...layers].reverse().map((l) => {
          const name = label(l.op, t);
          return (
            <div key={l.id} onDoubleClick={(e) => !busy && !(e.target as Element).closest("button") && edit(l.id)} title={editable(l) ? t.layerDouble : undefined} className="flex select-none items-center border-b border-line pr-0.5 hover:bg-panel2">
              <IconButton icon={l.on ? Eye : EyeOff} size={15} disabled={busy} label={`${l.on ? t.layerHide : t.layerShow}: ${name}`} onClick={() => set(l.id, !l.on)} />
              <div className={`flex min-w-0 flex-1 items-center gap-2 py-1 ${l.on ? "" : "opacity-45"}`}>
                <ToolArt id={TOOL[l.op] ?? l.op} size={20} />
                <div className="min-w-0 flex-1 leading-tight">
                  <div className="truncate text-[12.5px]" title={name}>
                    {name}
                    {l.steps > 1 && <span className="text-muted"> ×{l.steps}</span>}
                  </div>
                  {l.target && (
                    <div className="truncate text-[11px] text-muted" title={l.target}>
                      {l.target}
                    </div>
                  )}
                </div>
                {l.error && (
                  <span title={fmt(t.layerError, { e: l.error })} className="shrink-0 text-warn">
                    <AlertTriangle size={15} />
                  </span>
                )}
              </div>
              {editable(l) && <IconButton icon={Pencil} size={14} disabled={busy} label={`${t.layerEdit}: ${name}`} onClick={() => edit(l.id)} />}
              <IconButton icon={Trash2} size={14} disabled={busy} label={`${t.layerDelete}: ${name}`} onClick={() => set(l.id, null)} />
            </div>
          );
        })}
        <div className="flex h-8 items-center gap-2 px-2 text-[12.5px] text-muted">
          <Box size={15} />
          <span className="flex-1">{t.layerBase}</span>
          <Lock size={13} />
        </div>
      </div>
    </section>
  );
}
