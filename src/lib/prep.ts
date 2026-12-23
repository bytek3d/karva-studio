/** Görüntü için ağır hazırlık: ayrı iş parçacığında (prep.worker.ts) koşar; three.js kullanmaz */

/** Işın araması için kutu ağacı: üçgenler uzaydaki sıraya dizilir, `LEAF`lik yapraklar tam ikili ağaçta toplanır */
export interface Bvh {
  /** sıralanmış üçgen numaraları */
  order: Uint32Array;
  /** düğüm başına en küçük ve en büyük köşe; kök 1, çocuklar 2i ve 2i + 1 */
  box: Float32Array;
  /** ilk yaprağın düğüm numarası */
  first: number;
}

export interface Prepared {
  /** köşeleri paylaşılmayan üçgenler; null: çok büyük ağ, köşeler paylaşılır ve normaller yumuşaktır */
  position: Float32Array | null;
  normal: Float32Array;
  /** köşe başına RGBA */
  color: Uint8Array | null;
}

/** Köşe normalleri (alan ağırlıklı) */
export function smoothNormals(P: Float32Array, I: Uint32Array): Float32Array {
  const N = new Float32Array(P.length);
  for (let k = 0; k < I.length; k += 3) {
    const a = I[k] * 3, b = I[k + 1] * 3, c = I[k + 2] * 3;
    const ux = P[b] - P[a], uy = P[b + 1] - P[a + 1], uz = P[b + 2] - P[a + 2];
    const vx = P[c] - P[a], vy = P[c + 1] - P[a + 1], vz = P[c + 2] - P[a + 2];
    const x = uy * vz - uz * vy, y = uz * vx - ux * vz, z = ux * vy - uy * vx;
    N[a] += x; N[a + 1] += y; N[a + 2] += z;
    N[b] += x; N[b + 1] += y; N[b + 2] += z;
    N[c] += x; N[c + 1] += y; N[c + 2] += z;
  }
  for (let i = 0; i < N.length; i += 3) {
    const l = Math.sqrt(N[i] * N[i] + N[i + 1] * N[i + 1] + N[i + 2] * N[i + 2]) || 1;
    N[i] /= l; N[i + 1] /= l; N[i + 2] /= l;
  }
  return N;
}

const LEAF = 8;

export function buildBvh(P: Float32Array, I: Uint32Array): Bvh {
  const n = I.length / 3;
  const lo = [Infinity, Infinity, Infinity];
  const hi = [-Infinity, -Infinity, -Infinity];
  for (let k = 0; k < P.length; k++) {
    const a = k % 3;
    if (P[k] < lo[a]) lo[a] = P[k];
    if (P[k] > hi[a]) hi[a] = P[k];
  }
  const span = Math.max(hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]) || 1;
  const s = 1023 / span / 3;
  // Morton sırası: uzayda yakın üçgenler dizide de yakın
  const spread = (x: number) => {
    x = (x | (x << 16)) & 0x030000ff;
    x = (x | (x << 8)) & 0x0300f00f;
    x = (x | (x << 4)) & 0x030c30c3;
    return (x | (x << 2)) & 0x09249249;
  };
  const code = new Uint32Array(n);
  for (let f = 0; f < n; f++) {
    const a = I[f * 3] * 3, b = I[f * 3 + 1] * 3, c = I[f * 3 + 2] * 3;
    const x = (P[a] + P[b] + P[c] - 3 * lo[0]) * s, y = (P[a + 1] + P[b + 1] + P[c + 1] - 3 * lo[1]) * s, z = (P[a + 2] + P[b + 2] + P[c + 2] - 3 * lo[2]) * s;
    code[f] = spread(x) | (spread(y) << 1) | (spread(z) << 2);
  }
  let order = new Uint32Array(n);
  let other = new Uint32Array(n);
  for (let f = 0; f < n; f++) order[f] = f;
  for (let shift = 0; shift < 30; shift += 10) {
    const at = new Uint32Array(1025);
    for (let f = 0; f < n; f++) at[((code[f] >>> shift) & 1023) + 1]++;
    for (let i = 1; i < 1025; i++) at[i] += at[i - 1];
    for (let i = 0; i < n; i++) other[at[(code[order[i]] >>> shift) & 1023]++] = order[i];
    [order, other] = [other, order];
  }
  let first = 1;
  while (first * LEAF < n) first *= 2;
  const box = new Float32Array(first * 12);
  for (let i = 0; i < first * 2; i++) for (let k = 0; k < 3; k++) [box[i * 6 + k], box[i * 6 + 3 + k]] = [Infinity, -Infinity];
  for (let i = 0; i < n; i++) {
    const o = (first + ((i / LEAF) | 0)) * 6;
    for (let c = 0; c < 3; c++) {
      const v = I[order[i] * 3 + c] * 3;
      for (let k = 0; k < 3; k++) {
        const x = P[v + k];
        if (x < box[o + k]) box[o + k] = x;
        if (x > box[o + 3 + k]) box[o + 3 + k] = x;
      }
    }
  }
  for (let i = first - 1; i > 0; i--)
    for (let k = 0; k < 3; k++) {
      box[i * 6 + k] = Math.min(box[i * 12 + k], box[i * 12 + 6 + k]);
      box[i * 6 + 3 + k] = Math.max(box[i * 12 + 3 + k], box[i * 12 + 9 + k]);
    }
  return { order, box, first };
}

/** Kenar payı: iki üçgenin tam ortak kenarına gelen ışın yuvarlama yüzünden ikisini de kaçırıp arkadaki yüze vurmasın */
const EDGE = 1e-6;

/** Işının ilk kestiği üçgen (iki yüzü de); `bvh` hazır değilse bütün üçgenlere bakar */
export function castRay(P: Float32Array, I: Uint32Array, bvh: Bvh | null, [ox, oy, oz]: ArrayLike<number> & Iterable<number>, [dx, dy, dz]: ArrayLike<number> & Iterable<number>, /** atlanan yüzler: [ilk, son) */ skip: [number, number][] = []): { face: number; dist: number } | null {
  let best = Infinity;
  let face = -1;
  const test = (f: number) => {
    const a = I[f * 3] * 3, b = I[f * 3 + 1] * 3, c = I[f * 3 + 2] * 3;
    const ax = P[a], ay = P[a + 1], az = P[a + 2];
    const ux = P[b] - ax, uy = P[b + 1] - ay, uz = P[b + 2] - az;
    const vx = P[c] - ax, vy = P[c + 1] - ay, vz = P[c + 2] - az;
    const px = dy * vz - dz * vy, py = dz * vx - dx * vz, pz = dx * vy - dy * vx;
    const det = ux * px + uy * py + uz * pz;
    if (det === 0) return;
    const tx = ox - ax, ty = oy - ay, tz = oz - az;
    const s = (tx * px + ty * py + tz * pz) / det;
    if (s < -EDGE || s > 1 + EDGE) return;
    const qx = ty * uz - tz * uy, qy = tz * ux - tx * uz, qz = tx * uy - ty * ux;
    const r = (dx * qx + dy * qy + dz * qz) / det;
    if (r < -EDGE || s + r > 1 + EDGE) return;
    const d = (vx * qx + vy * qy + vz * qz) / det;
    if (d > 0 && d < best && !skip.some(([a, b]) => f >= a && f < b)) {
      best = d;
      face = f;
    }
  };
  const n = I.length / 3;
  if (!bvh) for (let f = 0; f < n; f++) test(f);
  else {
    const { box, order, first } = bvh;
    const [ix, iy, iz] = [1 / (dx || 1e-30), 1 / (dy || 1e-30), 1 / (dz || 1e-30)];
    const enter = (i: number) => {
      const o = i * 6;
      if (box[o] > box[o + 3]) return Infinity;
      const x0 = (box[o] - ox) * ix, x1 = (box[o + 3] - ox) * ix;
      const y0 = (box[o + 1] - oy) * iy, y1 = (box[o + 4] - oy) * iy;
      const z0 = (box[o + 2] - oz) * iz, z1 = (box[o + 5] - oz) * iz;
      const near = Math.max(Math.min(x0, x1), Math.min(y0, y1), Math.min(z0, z1), 0);
      const far = Math.min(Math.max(x0, x1), Math.max(y0, y1), Math.max(z0, z1));
      return near <= far * 1.000001 + 1e-6 ? near : Infinity;
    };
    const stack = [1];
    const dist = [enter(1)];
    while (stack.length) {
      const i = stack.pop()!;
      if (dist.pop()! >= best) continue;
      if (i >= first) {
        const from = (i - first) * LEAF;
        for (let k = from, e = Math.min(n, from + LEAF); k < e; k++) test(order[k]);
        continue;
      }
      const [a, b] = [i * 2, i * 2 + 1];
      const [da, db] = [enter(a), enter(b)];
      if (da < db) {
        if (db < best) stack.push(b), dist.push(db);
        if (da < best) stack.push(a), dist.push(da);
      } else {
        if (da < best) stack.push(a), dist.push(da);
        if (db < best) stack.push(b), dist.push(db);
      }
    }
  }
  return face < 0 ? null : { face, dist: best };
}

/** Renkler üçgen köşelerine dağıtılır */
export function cornerColors(I: Uint32Array, colors: Uint8Array, perFace: boolean): Uint8Array {
  const src = new Uint32Array(colors.byteOffset % 4 ? colors.slice().buffer : colors.buffer, colors.byteOffset % 4 ? 0 : colors.byteOffset, colors.length / 4);
  const out = new Uint32Array(I.length);
  for (let k = 0; k < out.length; k++) out[k] = src[perFace ? (k / 3) | 0 : I[k]];
  return new Uint8Array(out.buffer);
}

/**
 * Köşeleri paylaşılmayan üçgenler ve kırışık normalleri: açısı `cos` eşiğinden keskin olan komşu yüzler birbirini
 * yumuşatmaz. three.js toCreasedNormals ile aynı sonuç, düz dizilerle çok daha hızlı (köşeler zaten birleşik).
 */
export function creased(P: Float32Array, I: Uint32Array, cos: number): { position: Float32Array; normal: Float32Array } {
  const nf = I.length / 3;
  const N = new Float32Array(I.length);
  const position = new Float32Array(I.length * 3);
  const off = new Uint32Array(P.length / 3 + 1);
  for (let f = 0; f < nf; f++) {
    const [a, b, c] = [I[f * 3] * 3, I[f * 3 + 1] * 3, I[f * 3 + 2] * 3];
    const o = f * 9;
    for (let i = 0; i < 3; i++) {
      position[o + i] = P[a + i];
      position[o + 3 + i] = P[b + i];
      position[o + 6 + i] = P[c + i];
    }
    const ux = P[b] - P[a], uy = P[b + 1] - P[a + 1], uz = P[b + 2] - P[a + 2];
    const vx = P[c] - P[a], vy = P[c + 1] - P[a + 1], vz = P[c + 2] - P[a + 2];
    const x = uy * vz - uz * vy, y = uz * vx - ux * vz, z = ux * vy - uy * vx;
    const l = Math.sqrt(x * x + y * y + z * z) || 1;
    N[f * 3] = x / l;
    N[f * 3 + 1] = y / l;
    N[f * 3 + 2] = z / l;
  }
  // köşe → yüzler
  for (let k = 0; k < I.length; k++) off[I[k] + 1]++;
  for (let i = 1; i < off.length; i++) off[i] += off[i - 1];
  const at = off.slice();
  const list = new Uint32Array(I.length);
  for (let k = 0; k < I.length; k++) list[at[I[k]]++] = (k - (k % 3)) / 3;
  const normal = new Float32Array(I.length * 3);
  for (let k = 0; k < I.length; k++) {
    const f = k - (k % 3);
    const x = N[f], y = N[f + 1], z = N[f + 2];
    let sx = 0, sy = 0, sz = 0;
    for (let j = off[I[k]], e = off[I[k] + 1]; j < e; j++) {
      const g = list[j] * 3;
      if (x * N[g] + y * N[g + 1] + z * N[g + 2] > cos) {
        sx += N[g];
        sy += N[g + 1];
        sz += N[g + 2];
      }
    }
    const l = Math.sqrt(sx * sx + sy * sy + sz * sz);
    normal[k * 3] = l ? sx / l : x;
    normal[k * 3 + 1] = l ? sy / l : y;
    normal[k * 3 + 2] = l ? sz / l : z;
  }
  return { position, normal };
}
