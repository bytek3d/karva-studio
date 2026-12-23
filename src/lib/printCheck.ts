import type { EditOp, MeshStats } from "./api";
import { fmtInt, fmtNum, fmtShort } from "./format";
import { fmt, type T } from "./i18n";
import type { SceneView } from "./scene";
import { plateOf, savedPlate } from "../components/PlatePanel";

/** "Baskıya hazır mı?" denetimi: panel (`PrintCheck.tsx`) ve asistan (`check`) aynı hesabı kullanır */

/** 0,4 mm uçta iki çizgi: bundan ince duvar kırılgan basılır */
const WALL = 0.8;
/** yatayla bu açıdan (°) az eğimli yüzey destek ister */
const ANGLE = 30;

export type CheckState = "ok" | "warn" | "bad" | "wait";
export interface CheckRow {
  id: string;
  state: CheckState;
  title: string;
  text: string;
  /** "Göster" ile kırmızı görünecek yüzler */
  faces?: Set<number>;
  /** çözümü: araç aç ya da işlem yap */
  fix?: { tool: string } | { op: EditOp };
}

export function thinFaces(view: SceneView | null, stats: MeshStats, target: number | null, all: Float32Array | null) {
  const faces = new Set<number>();
  const [from, to] = view?.faceRange(target) ?? [0, 0];
  if (all) for (let f = from; f < Math.min(to, all.length); f++) if (all[f] < WALL) faces.add(f);
  return { faces, share: (100 * (view?.faceInfo(faces)?.area ?? 0)) / Math.max(stats.area, 1e-9) };
}

export function shapeOf(view: SceneView | null, target: number | null) {
  const hang = view?.overhang(ANGLE) ?? new Set<number>();
  return { hang, hangArea: view?.faceInfo(hang)?.area ?? 0, loose: view?.looseFaces(target) ?? { count: 0, faces: new Set<number>() }, base: view?.baseArea(target) ?? 0 };
}

interface Input {
  stats: MeshStats;
  /** duvar kalınlığı: ölçülüyor ya da ölçülemedi */
  wall: "wait" | "fail" | ReturnType<typeof thinFaces>;
  shape: ReturnType<typeof shapeOf>;
  /** modele destek eklenmiş */
  supported: boolean;
}

export function checkRows({ stats, wall, shape: { hang, hangArea, loose, base }, supported }: Input, t: T): CheckRow[] {
  const dims = stats.aabb.max.map((v, i) => v - stats.aabb.min[i]);
  const plate = plateOf(savedPlate());
  const over = (a: number, b: number) => a > b + 1e-3;
  const fits = !over(dims[2], plate[2]) && ((!over(dims[0], plate[0]) && !over(dims[1], plate[1])) || (!over(dims[0], plate[1]) && !over(dims[1], plate[0])));
  const errors = stats.openEdges + stats.nonManifoldEdges + stats.flippedEdges + stats.degenerateFaces;
  const lift = stats.aabb.min[2];
  const thin = typeof wall === "object" && wall.share > 0.5 ? wall : null;
  const hangs = hangArea > 20 && !supported;
  return [
    {
      id: "solid",
      // birkaç bozuk üçgen baskıyı durdurmaz; açık yüzey durdurur
      state: stats.watertight ? (errors ? "warn" : "ok") : "bad",
      title: t.pcSolid,
      text: errors ? [stats.openEdges && `${t.openEdges}: ${fmtInt(stats.openEdges)}`, stats.nonManifoldEdges && `${t.nonManifold}: ${fmtInt(stats.nonManifoldEdges)}`, stats.flippedEdges && `${t.flipped}: ${fmtInt(stats.flippedEdges)}`, stats.degenerateFaces && `${t.degenerate}: ${fmtInt(stats.degenerateFaces)}`].filter(Boolean).join(", ") : t.pcSolidOk,
      fix: errors ? { tool: "repair" } : undefined,
    },
    {
      id: "wall",
      state: wall === "wait" ? "wait" : wall === "fail" || thin ? "warn" : "ok",
      title: t.pcWall,
      text: wall === "fail" ? t.pcWallFail : wall === "wait" ? t.waitThick : thin ? fmt(t.pcWallBad, { p: fmtNum(thin.share, 1), n: fmtShort(WALL) }) : fmt(t.pcWallOk, { n: fmtShort(WALL) }),
      faces: thin?.faces,
      fix: thin ? { tool: "thicken" } : undefined,
    },
    {
      id: "hang",
      state: hangs ? "warn" : "ok",
      title: t.pcHang,
      text: hangArea <= 20 ? t.pcHangOk : supported ? t.pcHangHeld : fmt(t.pcHangBad, { a: fmtNum(hangArea / 100, 1) }),
      faces: hangs ? hang : undefined,
      fix: hangs ? { tool: "support" } : undefined,
    },
    {
      id: "fit",
      state: fits ? "ok" : "bad",
      title: t.pcFit,
      text: fmt(fits ? t.pcFitOk : t.pcFitBad, { a: dims.map((x) => fmtNum(x, 0)).join(" × "), b: plate.join(" × ") }),
      fix: fits ? undefined : { tool: "splitPlate" },
    },
    {
      id: "base",
      state: Math.abs(lift) > 0.02 ? "bad" : base < 25 ? "warn" : "ok",
      title: t.pcBase,
      text: Math.abs(lift) > 0.02 ? fmt(lift > 0 ? t.pcBaseHigh : t.pcBaseLow, { d: fmtNum(Math.abs(lift), 2) }) : base < 25 ? fmt(t.pcBaseSmall, { a: fmtNum(base, 0) }) : t.pcBaseOk,
      fix: Math.abs(lift) > 0.02 ? { op: { op: "dropToPlate" } } : base < 25 ? { tool: "layFlat" } : undefined,
    },
    {
      id: "loose",
      state: loose.count ? "warn" : "ok",
      title: t.pcLoose,
      text: loose.count ? fmt(t.pcLooseBad, { n: loose.count }) : t.pcLooseOk,
      faces: loose.count ? loose.faces : undefined,
      fix: loose.count ? { tool: "removeShells" } : undefined,
    },
  ];
}
