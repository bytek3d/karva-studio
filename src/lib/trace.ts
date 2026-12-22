import type { GlyphLines } from "./api";
import type { Tile } from "./patterns";

type P = [number, number];

/** Noktaları azaltır (Douglas–Peucker); `tol` piksel */
function simplify(p: P[], tol: number): P[] {
  const keep = new Uint8Array(p.length);
  // kapalı çizgi: ilk nokta ve ona en uzak olan sabit
  let far = 0;
  p.forEach((q, i) => Math.hypot(q[0] - p[0][0], q[1] - p[0][1]) > Math.hypot(p[far][0] - p[0][0], p[far][1] - p[0][1]) && (far = i));
  keep[0] = keep[far] = 1;
  const stack: [number, number][] = [[0, far], [far, p.length]];
  while (stack.length) {
    const [a, b] = stack.pop()!;
    const [s, e] = [p[a], p[b % p.length]];
    const [dx, dy] = [e[0] - s[0], e[1] - s[1]];
    const l = Math.hypot(dx, dy);
    let [best, at] = [tol, -1];
    for (let i = a + 1; i < b; i++) {
      const d = l > 1e-9 ? Math.abs((p[i][0] - s[0]) * dy - (p[i][1] - s[1]) * dx) / l : Math.hypot(p[i][0] - s[0], p[i][1] - s[1]);
      if (d > best) [best, at] = [d, i];
    }
    if (at < 0) continue;
    keep[at] = 1;
    stack.push([a, at], [at, b]);
  }
  return p.filter((_, i) => keep[i]);
}

/** Çizimin koyu yerlerinin sınırları, `width` mm enine ölçeklenmiş ve ortalanmış. Dış sınır ve delik zıt yönlüdür; `solid`: delikler dolar */
export function trace(t: Tile, width: number, solid = false): GlyphLines {
  // çevresinde boş bir piksel: çizgiler hep kapanır
  const [w, h] = [t.width + 2, t.height + 2];
  const v = new Float32Array(w * h);
  for (let y = 0; y < t.height; y++) for (let x = 0; x < t.width; x++) v[(y + 1) * w + x + 1] = t.data[y * t.width + x] / 255;
  const L = 0.5;
  /** kenar numarası → sonraki kenar; yatay kenar 2i, dikey kenar 2i + 1 */
  const next = new Map<number, number>();
  for (let y = 0; y < h - 1; y++)
    for (let x = 0; x < w - 1; x++) {
      const i = y * w + x;
      const [a, b, c, d] = [v[i] > L, v[i + 1] > L, v[i + w + 1] > L, v[i + w] > L];
      if (a === b && b === c && c === d) continue;
      const E = [2 * i, 2 * (i + 1) + 1, 2 * (i + w), 2 * i + 1];
      const s = [a, b, c, d];
      // koyu yer solda kalacak biçimde: koyudan açığa geçen kenardan girilir
      const ins = [0, 1, 2, 3].filter((k) => s[k] && !s[(k + 1) % 4]);
      for (const k of ins) {
        // köşegen durumda koyu köşeler ayrı kalır
        let j = (k + 3) % 4;
        while (!(s[(j + 1) % 4] && !s[j])) j = (j + 3) % 4;
        next.set(E[k], E[j]);
      }
    }
  const point = (e: number): P => {
    const i = e >> 1;
    const o = e & 1 ? i + w : i + 1;
    const k = (L - v[i]) / (v[o] - v[i]);
    const [x, y] = [i % w, Math.floor(i / w)];
    return e & 1 ? [x, y + k] : [x + k, y];
  };
  const loops: P[][] = [];
  const areas: number[] = [];
  while (next.size) {
    const first = next.keys().next().value!;
    const p: P[] = [];
    let e: number | undefined = first;
    while (e !== undefined && next.has(e)) {
      p.push(point(e));
      const n: number = next.get(e)!;
      next.delete(e);
      e = n;
    }
    const s = simplify(p, 0.35);
    let area = 0;
    s.forEach((q, i) => (area += q[0] * s[(i + 1) % s.length][1] - s[(i + 1) % s.length][0] * q[1]));
    // birkaç piksellik lekeler
    if (s.length > 2 && Math.abs(area) > 16) {
      loops.push(s);
      areas.push(area);
    }
  }
  const big = areas.reduce((a, b) => (Math.abs(b) > Math.abs(a) ? b : a), 0);
  const kept = solid ? loops.filter((_, i) => areas[i] > 0 === big > 0) : loops;
  let [x0, y0, x1, y1] = [Infinity, Infinity, -Infinity, -Infinity];
  for (const l of loops) for (const [x, y] of l) [x0, y0, x1, y1] = [Math.min(x0, x), Math.min(y0, y), Math.max(x1, x), Math.max(y1, y)];
  const k = width / Math.max(x1 - x0, 1);
  return kept.map((l) => l.map(([x, y]): P => [+((x - (x0 + x1) / 2) * k).toFixed(4), +(((y0 + y1) / 2 - y) * k).toFixed(4)]));
}
