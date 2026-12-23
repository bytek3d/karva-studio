import { useEffect, useState, type ReactNode } from "react";
import * as THREE from "three";
import type { MeshStats } from "../lib/api";
import { fmt, useT } from "../lib/i18n";
import { fmtInt } from "../lib/format";
import { SELECT_MAX, selectLimit } from "../lib/limits";
import type { SceneView } from "../lib/scene";
import { dimsOf, Hint, Seg, Slider, SmallBtn, useBrushKeys } from "./controls";

const nice = (v: number) => +v.toPrecision(2);

/** Aracın tüm modele mi yoksa fırçanın gezdiği yere mi uygulanacağı */
export function Where({ on, set }: { on: boolean; set: (on: boolean) => void }) {
  const t = useT();
  return (
    <Seg
      value={on ? "brush" : "all"}
      def="all"
      options={[
        { v: "all", label: t.areaAll },
        { v: "brush", label: t.areaBrush },
      ]}
      onChange={(v) => set(v === "brush")}
    />
  );
}

export interface Area {
  /** fırça açık */
  on: boolean;
  /** fırçayla boyanan yüzler */
  sel: Set<number>;
  /** fırça açık ama henüz bir yer boyanmadı */
  empty: boolean;
  ui: ReactNode;
}

/**
 * "Tüm model / Fırça" seçeneği: fırçayla boyanan yüzler birikir, araç onları `region` işlemiyle gönderir.
 * `fixed`: katmanı yeniden düzenlenen araçta seçenek çıkmaz (yüz numaraları o anki modelindir). `shown` false: boyanan
 * yeri aracın kendisi gösterir.
 */
export function useArea({ stats, view, stale, fixed = false, shown = true }: { stats: MeshStats; view: () => SceneView | null; stale?: () => void; fixed?: boolean; shown?: boolean }): Area {
  const t = useT();
  const diag = Math.hypot(...dimsOf(stats)) || 1;
  const [min, max] = [Math.max(diag / 400, 0.1), Math.max(diag / 4, 1)];
  const [on, setOn] = useState(false);
  const [radius, setRadius] = useState(() => nice(diag / 20));
  const [sel, setSel] = useState<Set<number>>(() => new Set());
  useBrushKeys(setRadius, min, max);
  // model değişince yüz numaraları geçersiz
  useEffect(() => setSel(new Set()), [stats]);
  useEffect(() => {
    if (!on || !shown) return;
    view()?.setPicked(sel, "#1fa463", 0.55);
    return () => view()?.setPicked(null);
  }, [on, shown, sel, view]);
  useEffect(() => {
    const v = view();
    if (!v || !on) return;
    v.setInteraction({
      kind: "paint",
      once: true,
      radius,
      color: [31, 164, 99],
      onStroke: (pts, faces, e) => {
        const topo = v.topology();
        if (!topo) return;
        stale?.();
        setSel((s) => {
          const out = new Set(s);
          pts.forEach((q, i) => {
            for (const f of topo.blob(faces[i], new THREE.Vector3(...q), radius)) {
              if (e.ctrlKey) out.delete(f);
              else out.add(f);
            }
          });
          return out;
        });
      },
    });
    return () => v.setInteraction(null);
  }, [on, radius, view, stale]);
  const big = on && !view()?.topology();
  const ui = fixed ? null : (
    <>
      <Where on={on} set={setOn} />
      {big && <Hint>{fmt(t.selTooBig, { n: selectLimit(), max: SELECT_MAX })}</Hint>}
      {on && !big && (
        <>
          <Slider label={t.optRadius} value={radius} def={nice(diag / 20)} onChange={setRadius} min={min} max={max} step={0.05} unit=" mm" />
          <div className="flex w-full items-center justify-between text-[12px] text-muted">
            {fmt(t.selCount, { n: fmtInt(sel.size) })}
            <SmallBtn disabled={!sel.size} onClick={() => setSel(new Set())}>
              {t.mendClear}
            </SmallBtn>
          </div>
          <Hint>{t.hintAreaBrush}</Hint>
        </>
      )}
    </>
  );
  return { on, sel, empty: on && !sel.size, ui };
}
