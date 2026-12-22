import { CheckCircle2, AlertTriangle } from "lucide-react";
import { isCloud, type OpenResult, type MeshStats } from "../lib/api";
import { useT } from "../lib/i18n";
import { fmtArea, fmtBytes, fmtGrams, fmtInt, fmtNum, fmtVolume, printGrams } from "../lib/format";

function Row({ k, v, tone, title }: { k: string; v: string; title?: string; tone?: "bad" | "ok" }) {
  return (
    <div className="flex items-baseline justify-between gap-3 py-[3px]" title={title}>
      <span className="text-muted">{k}</span>
      <span className={`text-right font-medium tabular-nums ${tone === "bad" ? "text-bad" : tone === "ok" ? "text-ok" : ""}`}>{v}</span>
    </div>
  );
}

export function InfoPanel({ file, stats }: { file: OpenResult; stats: MeshStats }) {
  const t = useT();
  const s = stats;
  const sz = [0, 1, 2].map((i) => s.aabb.max[i] - s.aabb.min[i]);
  if (isCloud(s))
    return (
      <div className="space-y-3">
        <section>
          <Row k={t.format} v={file.format.toUpperCase()} />
          <Row k={t.fileSize} v={fmtBytes(file.fileSize)} />
          <Row k={t.size} v={`${sz.map((x) => fmtNum(x, 2)).join(" × ")} mm`} />
          <Row k={t.points} v={fmtInt(s.vertices)} />
          <Row k={t.colors} v={s.hasColors ? t.hasColors : t.noColors} />
        </section>
        <p className="flex gap-2 rounded-lg border border-line bg-panel2/60 p-2.5 text-[12px]">
          <AlertTriangle size={16} className="shrink-0 text-warn" />
          {t.scanInfo}
        </p>
      </div>
    );
  return (
    <div className="space-y-3">
      <section>
        <Row k={t.format} v={file.format.toUpperCase()} />
        <Row k={t.fileSize} v={fmtBytes(file.fileSize)} />
        <Row k={t.size} v={`${sz.map((x) => fmtNum(x, 2)).join(" × ")} mm`} />
        <Row k={t.triangles} v={fmtInt(s.faces)} />
        <Row k={t.vertices} v={fmtInt(s.vertices)} />
        <Row k={t.area} v={fmtArea(s.area)} />
        <Row k={t.volume} v={(s.watertight ? "" : "≈ ") + fmtVolume(s.volume)} />
        <Row k={t.material} v={fmtGrams(printGrams(s.area, s.volume))} title={t.materialHint} />
        <Row k={t.shells} v={fmtInt(s.shells)} />
        <Row k={t.colors} v={s.hasColors ? t.hasColors : t.noColors} />
      </section>
      <section className="rounded-lg border border-line bg-panel2/60 p-2.5">
        <div className={`mb-1 flex items-center gap-2 font-semibold ${s.watertight ? "text-ok" : "text-warn"}`}>
          {s.watertight ? <CheckCircle2 size={16} /> : <AlertTriangle size={16} />}
          {s.watertight ? t.watertight : t.notWatertight}
        </div>
        <Row k={t.openEdges} v={fmtInt(s.openEdges)} tone={s.openEdges ? "bad" : undefined} />
        <Row k={t.nonManifold} v={fmtInt(s.nonManifoldEdges)} tone={s.nonManifoldEdges ? "bad" : undefined} />
        <Row k={t.flipped} v={fmtInt(s.flippedEdges)} tone={s.flippedEdges ? "bad" : undefined} />
        <Row k={t.degenerate} v={fmtInt(s.degenerateFaces)} tone={s.degenerateFaces ? "bad" : undefined} />
      </section>
      {file.stepBadFaces > 0 && <p className="rounded-lg bg-warn/10 p-2 text-warn">{t.stepWarn(file.stepBadFaces)}</p>}
    </div>
  );
}
