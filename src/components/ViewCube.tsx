import { useEffect, useRef } from "react";
import * as THREE from "three";
import type { SceneView } from "../lib/scene";
import { useT } from "../lib/i18n";

type V = [number, number, number];
/** Yüzler: dış normal, yüzün sağı ve yukarısı (dünya eksenlerinde; sağ × yukarı = normal) */
const FACES: { key: "viewTop" | "viewBottom" | "viewFront" | "viewBack" | "viewRight" | "viewLeft"; n: V; u: V; up: V; shade: string }[] = [
  { key: "viewTop", n: [0, 0, 1], u: [1, 0, 0], up: [0, 1, 0], shade: "var(--art-1)" },
  { key: "viewBottom", n: [0, 0, -1], u: [1, 0, 0], up: [0, -1, 0], shade: "var(--art-3)" },
  { key: "viewFront", n: [0, -1, 0], u: [1, 0, 0], up: [0, 0, 1], shade: "var(--art-2)" },
  { key: "viewBack", n: [0, 1, 0], u: [-1, 0, 0], up: [0, 0, 1], shade: "var(--art-2)" },
  { key: "viewRight", n: [1, 0, 0], u: [0, 1, 0], up: [0, 0, 1], shade: "var(--art-3)" },
  { key: "viewLeft", n: [-1, 0, 0], u: [0, -1, 0], up: [0, 0, 1], shade: "var(--art-3)" },
];
const SIZE = 68;
const BOX = 148;
const AXES: { name: string; color: string; d: V }[] = [
  { name: "X", color: "#e5484d", d: [1, 0, 0] },
  { name: "Y", color: "#30a46c", d: [0, 1, 0] },
  { name: "Z", color: "#4b7bec", d: [0, 0, 1] },
];
const vec = (v: V) => new THREE.Vector3(...v);

/**
 * Yön küpü: modelle birlikte döner. Yüz, kenar ya da köşeye tıklayınca kamera o yöne döner; sürükleyince model döner.
 * Dik izdüşümlü küp CSS ile çizilir: yalnız kameraya bakan yüzler görünür olduğundan derinlik sıralaması gerekmez.
 */
export function ViewCube({ view }: { view: () => SceneView | null }) {
  const t = useT();
  const faces = useRef<(HTMLDivElement | null)[]>([]);
  const axes = useRef<SVGSVGElement>(null);
  const drag = useRef<{ x: number; y: number; moved: boolean } | null>(null);

  useEffect(() => {
    const v = view();
    if (!v) return;
    const draw = (camera: THREE.Camera) => {
      const q = camera.quaternion.clone().invert();
      // ekran ekseni: y aşağı
      const s = (p: V, k = 1) => {
        const w = vec(p).multiplyScalar(k).applyQuaternion(q);
        return [w.x, -w.y, w.z];
      };
      FACES.forEach((f, i) => {
        const el = faces.current[i];
        if (!el) return;
        const n = s(f.n);
        el.style.display = n[2] > 0.01 ? "" : "none";
        const [u, d] = [s(f.u), s(f.up, -1)];
        const at = n.map((x) => (x * SIZE) / 2);
        el.style.transform = `matrix3d(${[...u, 0, ...d, 0, ...n, 0, ...at, 1].map((x) => x.toFixed(5)).join(",")})`;
      });
      const svg = axes.current;
      if (!svg) return;
      // eksenler küpün sol-ön-alt köşesinin biraz dışından çıkar
      const o = s([-1, -1, -1], SIZE * 0.6);
      svg.style.zIndex = o[2] > 0 ? "2" : "0";
      AXES.forEach((a, i) => {
        const e = s(a.d, SIZE * 1.25).map((x, k) => x + o[k]);
        const g = svg.children[i];
        const [l, txt] = [g.children[0], g.children[1]];
        l.setAttribute("x1", `${o[0]}`);
        l.setAttribute("y1", `${o[1]}`);
        l.setAttribute("x2", `${e[0]}`);
        l.setAttribute("y2", `${e[1]}`);
        const k = Math.hypot(e[0] - o[0], e[1] - o[1]) || 1;
        txt.setAttribute("x", `${e[0] + ((e[0] - o[0]) / k) * 7}`);
        txt.setAttribute("y", `${e[1] + ((e[1] - o[1]) / k) * 7}`);
        (g as SVGElement).style.opacity = k < 8 ? "0" : "1";
      });
    };
    v.onView = draw;
    draw(v.camera);
    return () => {
      v.onView = null;
    };
  }, [view]);

  return (
    <div
      role="group"
      aria-label={t.viewCube}
      title={t.viewCube}
      className="absolute right-3 bottom-3 cursor-grab touch-none select-none active:cursor-grabbing"
      style={{ width: BOX, height: BOX }}
      onPointerDown={(e) => {
        if (e.button === 0) drag.current = { x: e.clientX, y: e.clientY, moved: false };
      }}
      onPointerMove={(e) => {
        const d = drag.current;
        if (!d || !(e.buttons & 1)) return;
        const [dx, dy] = [e.clientX - d.x, e.clientY - d.y];
        if (!d.moved && Math.hypot(dx, dy) < 4) return;
        if (!d.moved) e.currentTarget.setPointerCapture(e.pointerId);
        d.moved = true;
        d.x = e.clientX;
        d.y = e.clientY;
        view()?.orbit(dx * 0.012, dy * 0.012);
      }}
      onContextMenu={(e) => e.preventDefault()}
    >
      <svg ref={axes} viewBox={`${-BOX / 2} ${-BOX / 2} ${BOX} ${BOX}`} className="pointer-events-none absolute inset-0 overflow-visible">
        {AXES.map((a) => (
          <g key={a.name}>
            <line stroke={a.color} strokeWidth={2.5} strokeLinecap="round" />
            <text fill={a.color} fontSize={11} fontWeight={700} textAnchor="middle" dominantBaseline="central">
              {a.name}
            </text>
          </g>
        ))}
      </svg>
      {FACES.map((f, i) => (
        <div
          key={f.key}
          ref={(el) => {
            faces.current[i] = el;
          }}
          className="absolute z-[1] grid border border-[var(--art-ink)]"
          style={{ width: SIZE, height: SIZE, left: (BOX - SIZE) / 2, top: (BOX - SIZE) / 2, background: f.shade, gridTemplate: "22% 56% 22% / 22% 56% 22%" }}
        >
          {[1, 0, -1].flatMap((y) =>
            [-1, 0, 1].map((x) => (
              <button
                key={`${x}${y}`}
                type="button"
                tabIndex={x || y ? -1 : 0}
                aria-label={x || y ? undefined : t[f.key]}
                onClick={() => {
                  // sürüklemenin sonundaki tıklama yön değiştirmez
                  const moved = drag.current?.moved;
                  drag.current = null;
                  if (!moved) view()?.lookFrom(vec(f.n).addScaledVector(vec(f.u), x).addScaledVector(vec(f.up), y));
                }}
                className="outline-none hover:bg-accent/70 focus-visible:bg-accent/70"
              />
            ))
          )}
          <span className="pointer-events-none absolute inset-0 grid place-items-center text-[12px] font-bold text-[var(--art-ink)]">{t[f.key]}</span>
        </div>
      ))}
    </div>
  );
}
