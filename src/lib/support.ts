import type { Dab, SupportKind, SupportOptions, Vec3 } from "./api";

export const KINDS: SupportKind[] = ["tree", "pillar", "wall"];
/** arayüz açılınca kalınlığı (mm) */
export const ROOF = 0.6;

/** `paint`/`block` listesine darbe ekler; zaten boyalı yere yenisi konmaz */
export function dab(list: Dab[], pts: Vec3[], r: number): Dab[] {
  const out = [...list];
  for (const p of pts) if (!out.some((d) => d[3] >= r * 0.99 && Math.hypot(d[0] - p[0], d[1] - p[1], d[2] - p[2]) < r * 0.25)) out.push([...p, r]);
  return out;
}
/** Fırçanın değdiği darbeleri siler */
export const undab = (list: Dab[], pts: Vec3[], r: number) => list.filter((d) => !pts.some((p) => Math.hypot(d[0] - p[0], d[1] - p[1], d[2] - p[2]) < Math.max(r, d[3] * 0.7)));

const nice = (v: number, step: number) => Math.round(v / step) * step;

/** Modelin boyuna uygun başlangıç ayarları; `dims` mm */
export function supportDefaults(dims: Vec3, kind: SupportKind): SupportOptions {
  // küçük parçada sık ve ince, büyükte seyrek ve kalın
  const size = Math.max(...dims);
  const spacing = nice(Math.min(10, Math.max(2.5, size / 15)), 0.5);
  const width = kind === "wall" ? 0.8 : nice(Math.min(6, Math.max(1.6, size / 40)), 0.2);
  return { kind, angle: 40, spacing, tip: size < 40 ? 0.6 : 0.8, width: +width.toFixed(1), gap: 0.2, roof: 0, roofGap: 1, roofDist: null, roofGrid: false, gapLow: null, floor: 0, floorGap: 1, floorDist: null, side: 0.5, lean: 40, foot: 1.5, grid: false, critical: false, skipBridges: false, plateOnly: false, auto: true, add: [], skip: [], paint: [], block: [], separate: null };
}
