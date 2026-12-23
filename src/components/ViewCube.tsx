import { useEffect, useRef } from "react";
import * as THREE from "three";
import { ChevronDown, ChevronLeft, ChevronRight, ChevronUp, House, type LucideIcon } from "lucide-react";
import type { SceneView } from "../lib/scene";
import { useT } from "../lib/i18n";

type V = [number, number, number];
type FaceKey = "viewTop" | "viewBottom" | "viewFront" | "viewBack" | "viewRight" | "viewLeft";
/** Yüzler: dış normal, yüzün sağı ve yukarısı (dünya eksenlerinde; sağ × yukarı = normal) */
const FACES: { key: FaceKey; n: V; u: V; up: V }[] = [
  { key: "viewTop", n: [0, 0, 1], u: [1, 0, 0], up: [0, 1, 0] },
  { key: "viewBottom", n: [0, 0, -1], u: [1, 0, 0], up: [0, -1, 0] },
  { key: "viewFront", n: [0, -1, 0], u: [1, 0, 0], up: [0, 0, 1] },
  { key: "viewBack", n: [0, 1, 0], u: [-1, 0, 0], up: [0, 0, 1] },
  { key: "viewRight", n: [1, 0, 0], u: [0, 1, 0], up: [0, 0, 1] },
  { key: "viewLeft", n: [-1, 0, 0], u: [0, -1, 0], up: [0, 0, 1] },
];
const SIZE = 74;
/** kırılmış kenarın payı */
const CUT = 11;
const BOX = 156;
const AXES: { name: string; color: string; d: V }[] = [
  { name: "X", color: "#e5484d", d: [1, 0, 0] },
  { name: "Y", color: "#30a46c", d: [0, 1, 0] },
  { name: "Z", color: "#4b7bec", d: [0, 0, 1] },
];
const vec = (v: V) => new THREE.Vector3(...v);

interface Tile {
  /** bakış yönü */
  dir: V;
  /** birim normal, sağ, yukarı ve merkez (px) */
  n: V;
  u: V;
  up: V;
  at: V;
  w: number;
  h: number;
  face?: FaceKey;
  /** köşe üçgeni */
  clip?: string;
}

/** Kenarları ve köşeleri kırılmış küp: 6 yüz, 12 kenar, 8 köşe; her biri ayrı düğme */
const TILES: Tile[] = (() => {
  const out: Tile[] = FACES.map((f) => ({ dir: f.n, n: f.n, u: f.u, up: f.up, at: f.n.map((x) => (x * SIZE) / 2) as V, w: SIZE - 2 * CUT, h: SIZE - 2 * CUT, face: f.key }));
  const arr = (v: THREE.Vector3) => v.toArray() as V;
  for (const x of [-1, 0, 1])
    for (const y of [-1, 0, 1])
      for (const z of [-1, 0, 1]) {
        const dir: V = [x, y, z];
        const zeros = dir.filter((k) => !k).length;
        if (zeros > 1) continue;
        const n = vec(dir).normalize();
        if (zeros === 1) {
          const u = new THREE.Vector3(...(dir.map((k) => +!k) as V));
          const up = n.clone().cross(u);
          out.push({ dir, n: arr(n), u: arr(u), up: arr(up), at: dir.map((k) => k * (SIZE - CUT) * 0.5) as V, w: SIZE - 2 * CUT, h: CUT * Math.SQRT2 });
        } else {
          // eşkenar üçgen: tepesi yukarı (ya da aşağı) bakan köşe
          const up = new THREE.Vector3(0, 0, z).addScaledVector(n, -z * n.z).normalize();
          const u = up.clone().cross(n);
          const side = CUT * Math.SQRT2;
          const h = (side * Math.sqrt(3)) / 2;
          // üçgenin ağırlık merkezi, kutunun ortasından yüksekliğin altıda biri kadar aşağıda
          const at = vec(dir).multiplyScalar(SIZE / 2 - (CUT * 2) / 3).addScaledVector(up, h / 6);
          out.push({ dir, n: arr(n), u: arr(u), up: arr(up), at: arr(at), w: side, h, clip: "polygon(50% 0, 100% 100%, 0 100%)" });
        }
      }
  return out;
})();
/** küpün üstüne vuran ışığın yönü (ekranda) */
const LIGHT = new THREE.Vector3(-0.35, 0.65, 0.67).normalize();

/**
 * Yön küpü: modelle birlikte döner. Yüz, kenar ya da köşeye tıklayınca kamera o yöne döner; sürükleyince model döner.
 * Çevresindeki oklar 90° çevirir, ev düğmesi genel bakışa döner.
 * Dik izdüşümlü küp CSS ile çizilir: yalnız kameraya bakan yüzler görünür olduğundan derinlik sıralaması gerekmez.
 */
export function ViewCube({ view }: { view: () => SceneView | null }) {
  const t = useT();
  const tiles = useRef<(HTMLButtonElement | null)[]>([]);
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
      TILES.forEach((f, i) => {
        const el = tiles.current[i];
        if (!el) return;
        const n = s(f.n);
        el.style.display = n[2] > 0.02 ? "" : "none";
        el.style.transform = `matrix3d(${[...s(f.u), 0, ...s(f.up, -1), 0, ...n, 0, ...s(f.at), 1].map((x) => x.toFixed(5)).join(",")})`;
        const light = Math.max(0, n[0] * LIGHT.x - n[1] * LIGHT.y + n[2] * LIGHT.z);
        el.style.setProperty("--shade", `${Math.round((1 - light) * 46)}%`);
        el.dataset.on = String(!!f.face && n[2] > 0.9995);
      });
      const svg = axes.current;
      if (!svg) return;
      // eksenler küpün sol-ön-alt köşesinin biraz dışından çıkar
      const o = s([-1, -1, -1], SIZE * 0.58);
      svg.style.zIndex = o[2] > 0 ? "2" : "0";
      AXES.forEach((a, i) => {
        const e = s(a.d, SIZE * 1.16).map((x, k) => x + o[k]);
        const g = svg.children[i];
        const [l, dot, txt] = [g.children[0], g.children[1], g.children[2]];
        l.setAttribute("x1", `${o[0]}`);
        l.setAttribute("y1", `${o[1]}`);
        l.setAttribute("x2", `${e[0]}`);
        l.setAttribute("y2", `${e[1]}`);
        const k = Math.hypot(e[0] - o[0], e[1] - o[1]) || 1;
        for (const [el, x, y] of [[dot, "cx", "cy"], [txt, "x", "y"]] as const) {
          el.setAttribute(x, `${e[0] + ((e[0] - o[0]) / k) * 5}`);
          el.setAttribute(y, `${e[1] + ((e[1] - o[1]) / k) * 5}`);
        }
        (g as SVGElement).style.opacity = k < 8 ? "0" : "1";
      });
    };
    v.onView = draw;
    draw(v.camera);
    return () => {
      v.onView = null;
    };
  }, [view]);

  // düğmeler ilk bakışta soluk durur, küpün üstüne gelince belirir
  const arrow = (Icon: LucideIcon, label: string, place: string, go: () => void) => (
    <button
      type="button"
      title={label}
      aria-label={label}
      onPointerDown={(e) => e.stopPropagation()}
      onClick={go}
      className={`absolute z-[3] grid h-6 w-6 place-items-center rounded-full border border-transparent text-muted opacity-45 transition group-hover:opacity-100 hover:border-line hover:bg-panel hover:text-accent focus-visible:border-accent focus-visible:opacity-100 focus-visible:outline-none ${place}`}
    >
      <Icon size={15} />
    </button>
  );
  return (
    <div
      role="group"
      aria-label={t.viewCube}
      className="group absolute right-3 bottom-3 cursor-grab touch-none select-none active:cursor-grabbing"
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
            <line stroke={a.color} strokeWidth={2} strokeLinecap="round" />
            <circle r={7} fill={a.color} />
            <text fill="#fff" fontSize={9.5} fontWeight={700} textAnchor="middle" dominantBaseline="central">
              {a.name}
            </text>
          </g>
        ))}
      </svg>
      {TILES.map((f, i) => (
        <button
          key={f.dir.join()}
          ref={(el) => {
            tiles.current[i] = el;
          }}
          type="button"
          tabIndex={f.face ? 0 : -1}
          title={f.face ? t[f.face] : undefined}
          aria-label={f.face ? t[f.face] : f.dir.map((x, k) => (x ? `${x > 0 ? "+" : "−"}${"XYZ"[k]}` : "")).join(" ")}
          onClick={() => {
            // sürüklemenin sonundaki tıklama yön değiştirmez
            const moved = drag.current?.moved;
            drag.current = null;
            if (!moved) view()?.lookFrom(vec(f.dir));
          }}
          className="cube-tile absolute z-[1] grid place-items-center text-[11.5px] font-semibold tracking-wide"
          style={{ width: f.w, height: f.h, left: (BOX - f.w) / 2, top: (BOX - f.h) / 2, clipPath: f.clip, borderRadius: f.face ? 5 : 0 }}
        >
          {f.face && t[f.face]}
        </button>
      ))}
      {arrow(House, t.viewIso, "top-0 left-0", () => view()?.setView("iso"))}
      {arrow(ChevronUp, t.cubeUp, "top-0 left-1/2 -translate-x-1/2", () => view()?.turnBy(0, 1))}
      {arrow(ChevronDown, t.cubeDown, "bottom-0 left-1/2 -translate-x-1/2", () => view()?.turnBy(0, -1))}
      {arrow(ChevronLeft, t.cubeLeft, "top-1/2 left-0 -translate-y-1/2", () => view()?.turnBy(-1, 0))}
      {arrow(ChevronRight, t.cubeRight, "top-1/2 right-0 -translate-y-1/2", () => view()?.turnBy(1, 0))}
    </div>
  );
}
