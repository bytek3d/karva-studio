/** Deseni dik eksen çevresine tek parça sarmak için yüzey ölçüleri */

/** Çizelge aralığı sayısı; çizelgeler `STEPS + 1` düğümdür */
export const STEPS = 256;

export interface WrapTables {
  center: [number, number];
  /** açı düğümüne (-π..π) kadar dış hat boyunca yol (mm) */
  around: Float64Array;
  /** z0..z1 düğümüne kadar yan yüzey boyunca yol (mm) */
  along: Float64Array;
  z0: number;
  z1: number;
  /** yan yüzeyin eksene dönük olan payı (0..1): düşükse sarma deseni çeker */
  share: number;
}

/** Boş aralıkları komşularından doldurur; hiç veri yoksa null */
function filled(sum: Float64Array, weight: Float64Array, round: boolean): Float64Array | null {
  const n = sum.length;
  const at = [...weight.keys()].filter((i) => weight[i] > 0);
  if (!at.length) return null;
  const out = new Float64Array(n);
  let k = 0;
  for (let i = 0; i < n; i++) {
    while (k < at.length && at[k] < i) k++;
    const hi = k < at.length ? at[k] : round ? at[0] + n : at[at.length - 1];
    const lo = weight[i] > 0 ? i : k > 0 ? at[k - 1] : round ? at[at.length - 1] - n : at[0];
    const v = (j: number) => sum[(j + n) % n] / weight[(j + n) % n];
    out[i] = hi === lo ? v(lo) : v(lo) + ((v(hi) - v(lo)) * (i - lo)) / (hi - lo);
  }
  return out;
}

/** `P` köşeleri, `I` yüzleri; [from, to) yüz aralığı */
export function wrapTables(P: Float32Array, I: Uint32Array, from: number, to: number): WrapTables | null {
  const [lo, hi] = [[Infinity, Infinity, Infinity], [-Infinity, -Infinity, -Infinity]];
  for (let i = from * 3; i < to * 3; i++)
    for (let k = 0; k < 3; k++) {
      const x = P[I[i] * 3 + k];
      if (x < lo[k]) lo[k] = x;
      if (x > hi[k]) hi[k] = x;
    }
  if (!(hi[2] - lo[2] > 1e-6)) return null;
  const [cx, cy, z0, high] = [(lo[0] + hi[0]) / 2, (lo[1] + hi[1]) / 2, lo[2], hi[2] - lo[2]];
  const step = Math.hypot(hi[0] - lo[0], hi[1] - lo[1], high) / STEPS;
  const [rs, rw, zs, zw] = [0, 0, 0, 0].map(() => new Float64Array(STEPS));
  let [good, all] = [0, 0];
  for (let f = from; f < to; f++) {
    const [a, b, c] = [I[f * 3] * 3, I[f * 3 + 1] * 3, I[f * 3 + 2] * 3];
    const [ux, uy, uz, vx, vy, vz] = [P[b] - P[a], P[b + 1] - P[a + 1], P[b + 2] - P[a + 2], P[c] - P[a], P[c + 1] - P[a + 1], P[c + 2] - P[a + 2]];
    const [nx, ny, nz] = [uy * vz - uz * vy, uz * vx - ux * vz, ux * vy - uy * vx];
    const l = Math.hypot(nx, ny, nz);
    const flat = Math.hypot(nx, ny);
    if (!(l > 0) || Math.abs(nz) > 0.9 * l) continue;
    // büyük üçgen birden çok yerinden örneklenir
    const n = Math.min(96, Math.max(1, Math.ceil(Math.sqrt(Math.max(ux * ux + uy * uy + uz * uz, vx * vx + vy * vy + vz * vz)) / step)));
    const w = l / (n * n);
    for (let i = 0; i < n; i++)
      for (let j = 0; j < n; j++) {
        // karenin üst yarısı üçgenin içine katlanır
        let [s, t] = [(i + 0.5) / n, (j + 0.5) / n];
        if (s + t > 1) [s, t] = [1 - s, 1 - t];
        const [x, y, z] = [P[a] + ux * s + vx * t - cx, P[a + 1] + uy * s + vy * t - cy, P[a + 2] + uz * s + vz * t];
        const r = Math.hypot(x, y);
        const out = r > 1e-6 ? (nx * x + ny * y) / (flat * r) : 0;
        all += w;
        if (Math.abs(out) > 0.35) good += w;
        // iç yüzler (delik, kap içi) dış hattı küçültmesin
        if (out < 0.2) continue;
        const k = Math.min(STEPS - 1, Math.max(0, Math.floor(((Math.atan2(y, x) + Math.PI) / (2 * Math.PI)) * STEPS)));
        const q = Math.min(STEPS - 1, Math.max(0, Math.floor(((z - z0) / high) * STEPS)));
        rs[k] += r * w;
        rw[k] += w;
        zs[q] += r * w;
        zw[q] += w;
      }
  }
  const [ring, side] = [filled(rs, rw, true), filled(zs, zw, false)];
  if (!ring || !side) return null;
  const [around, along] = [new Float64Array(STEPS + 1), new Float64Array(STEPS + 1)];
  const [da, dz] = [(2 * Math.PI) / STEPS, high / STEPS];
  for (let i = 0; i < STEPS; i++) {
    // girinti çıkıntı yolu gereğinden çok uzatmasın
    const turn = Math.min(Math.abs(ring[(i + 1) % STEPS] - ring[(i + STEPS - 1) % STEPS]) / 2, 2 * ring[i] * da);
    around[i + 1] = around[i] + Math.hypot(ring[i] * da, turn);
    const [p, q] = [Math.max(0, i - 4), Math.min(STEPS - 1, i + 4)];
    along[i + 1] = along[i] + Math.hypot(dz, Math.min((Math.abs(side[q] - side[p]) / (q - p)), 2 * dz));
  }
  return { center: [cx, cy], around, along, z0, z1: hi[2], share: all > 0 ? good / all : 0 };
}
