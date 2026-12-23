import { fmtInt } from "../lib/format";
import { Axis3d, Box, Triangle, Maximize, Sparkles, Camera, Layers2, CircleDashed, Printer } from "lucide-react";
import type { ViewName } from "../lib/scene";
import type { SceneOptions } from "../lib/scene";
import { useT } from "../lib/i18n";
import { Divider, IconButton } from "./ui";

const VIEWS: { id: ViewName; key: "viewIso" | "viewTop" | "viewFront" | "viewRight" | "viewLeft" | "viewBack" | "viewBottom"; short: string }[] = [
  { id: "iso", key: "viewIso", short: "3D" },
  { id: "top", key: "viewTop", short: "Ü" },
  { id: "front", key: "viewFront", short: "Ö" },
  { id: "right", key: "viewRight", short: "S" },
  { id: "left", key: "viewLeft", short: "L" },
  { id: "back", key: "viewBack", short: "A" },
  { id: "bottom", key: "viewBottom", short: "Alt" },
];

const SHORT_EN: Record<ViewName, string> = { iso: "3D", top: "T", front: "F", right: "R", left: "L", back: "B", bottom: "Bot" };

/** Görüntüleyicinin altında yüzen araç çubuğu: hazır bakışlar ve görünüm seçenekleri */
export function ViewToolbar({
  options,
  setOptions,
  onView,
  onFit,
  onSnapshot,
  lang,
  openEdges,
  bed,
  layers,
  onLayers,
}: {
  options: SceneOptions;
  setOptions: (o: Partial<SceneOptions>) => void;
  onView: (v: ViewName) => void;
  onFit: () => void;
  onSnapshot: () => void;
  lang: "tr" | "en";
  /** modeldeki açık kenar sayısı */
  openEdges: number;
  /** yazıcı tablası */
  bed: { on: boolean; size: number[]; toggle: () => void };
  layers: boolean;
  /** boşsa katman görünümü şu an kullanılamaz */
  onLayers?: () => void;
}) {
  const t = useT();
  return (
    <div className="glass pointer-events-auto flex items-center gap-0.5 rounded-xl px-1.5 py-1 shadow-md">
      {VIEWS.map((v) => (
        <button
          key={v.id}
          type="button"
          title={t[v.key]}
          onClick={() => onView(v.id)}
          className="h-8 min-w-8 rounded-lg px-1.5 text-[11px] font-semibold text-muted transition hover:bg-panel2 hover:text-fg"
        >
          {lang === "tr" ? v.short : SHORT_EN[v.id]}
        </button>
      ))}
      <Divider />
      <IconButton icon={Maximize} label={t.viewFit} onClick={onFit} />
      <button
        type="button"
        title={`${t.wireframe} (W)`}
        aria-pressed={options.wireframe}
        onClick={() => setOptions({ wireframe: !options.wireframe })}
        className={`flex h-8 items-center gap-1.5 rounded-lg px-2 text-[12px] font-medium transition ${options.wireframe ? "bg-accent text-white" : "text-muted hover:bg-panel2 hover:text-fg"}`}
      >
        <Triangle size={15} /> {t.toolWire}
      </button>
      <IconButton icon={Sparkles} label={t.smoothShading} active={options.smooth} onClick={() => setOptions({ smooth: !options.smooth })} />
      <IconButton icon={Box} label={t.plate} active={options.plate} onClick={() => setOptions({ plate: !options.plate })} />
      <IconButton icon={Axis3d} label={t.axes} active={options.axes} onClick={() => setOptions({ axes: !options.axes })} />
      <Divider />
      <IconButton icon={Printer} label={`${t.showBed} (${bed.size.join(" × ")} mm)`} active={bed.on} onClick={bed.toggle} />
      <IconButton icon={CircleDashed} label={openEdges ? `${t.showOpen} (${fmtInt(openEdges)})` : t.noOpen} active={!!options.openEdges && openEdges > 0} disabled={!openEdges} onClick={() => setOptions({ openEdges: !options.openEdges })} />
      <IconButton icon={Layers2} label={t.layers3d} active={layers} disabled={!onLayers} onClick={onLayers} />
      <Divider />
      <IconButton icon={Camera} label="PNG" onClick={onSnapshot} />
    </div>
  );
}
