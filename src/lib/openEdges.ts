import * as THREE from "three";
import { LineMaterial } from "three/examples/jsm/lines/LineMaterial.js";
import { LineSegments2 } from "three/examples/jsm/lines/LineSegments2.js";
import { LineSegmentsGeometry } from "three/examples/jsm/lines/LineSegmentsGeometry.js";
import type { MeshBuffers } from "./api";

/** Modelin renginden ayırt edilen canlı renk: karşı ton, zıt açıklık; renksiz (gri, siyah, beyaz) modelde pembe */
export function contrast(r: number, g: number, b: number): THREE.Color {
  const hsl = { h: 0, s: 0, l: 0 };
  new THREE.Color().setRGB(r / 255, g / 255, b / 255, THREE.SRGBColorSpace).getHSL(hsl, THREE.SRGBColorSpace);
  const h = hsl.s < 0.2 || hsl.l < 0.08 || hsl.l > 0.94 ? 0.92 : (hsl.h + 0.5) % 1;
  return new THREE.Color().setHSL(h, 1, hsl.l > 0.45 ? 0.45 : 0.62, THREE.SRGBColorSpace);
}

/** Karşısında yüz olmayan kenarlar kalın çizgiyle; arkada kalanlar soluk görünür. Açık kenar yoksa null */
export function openEdgeLines(b: MeshBuffers, nb: ArrayLike<number>, /** çizilmeyen yüzler: [ilk, son) */ skip: [number, number][] = []): THREE.Group | null {
  const { positions: P, indices: I, colors: C } = b;
  const open: number[] = [];
  for (let k = 0; k < I.length; k++) if (nb[k] < 0 && !skip.some(([a, b]) => k >= a * 3 && k < b * 3)) open.push(k);
  if (!open.length) return null;
  const pos = new Float32Array(open.length * 6);
  const col = new Float32Array(open.length * 6);
  const memo = new Map<number, THREE.Color>();
  open.forEach((k, i) => {
    const [u, v] = [I[k], I[k % 3 === 2 ? k - 2 : k + 1]];
    for (let j = 0; j < 3; j++) {
      pos[i * 6 + j] = P[u * 3 + j];
      pos[i * 6 + 3 + j] = P[v * 3 + j];
    }
    const q = (b.faceColors ? (k - (k % 3)) / 3 : u) * 4;
    const [r, g, bl] = C ? [C[q], C[q + 1], C[q + 2]] : [0xb4, 0xb9, 0xbf];
    const key = (r << 16) | (g << 8) | bl;
    let c = memo.get(key);
    if (!c) memo.set(key, (c = contrast(r, g, bl)));
    c.toArray(col, i * 6);
    c.toArray(col, i * 6 + 3);
  });
  const geo = new LineSegmentsGeometry();
  geo.setPositions(pos);
  geo.setColors(col);
  const make = (seen: boolean) => {
    const m = new LineMaterial({ vertexColors: true, linewidth: seen ? 4 : 2, transparent: true, opacity: seen ? 1 : 0.35, depthTest: seen, depthWrite: false, clipping: true });
    // yüzeyle aynı yerde: çizgi yüzeyin içine gömülmesin
    if (seen) Object.assign(m, { polygonOffset: true, polygonOffsetFactor: -4, polygonOffsetUnits: -4 });
    const o = new LineSegments2(geo, m);
    o.renderOrder = seen ? 7 : 6;
    o.frustumCulled = false;
    return o;
  };
  return new THREE.Group().add(make(false), make(true));
}
