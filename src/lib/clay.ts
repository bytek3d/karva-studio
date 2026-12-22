import * as THREE from "three";
import type { Vec3 } from "./api";
import type { Topology } from "./topology";

export type ClayKind = "pull" | "bend" | "twist" | "inflate";

/** Arka uçtaki `ops/clay.rs` `Grip` */
export interface Grip {
  kind: ClayKind;
  at: Vec3;
  center: Vec3;
  axis: Vec3;
  radius: number;
  drag: Vec3;
  amount: number;
  linked: boolean;
}

/** `ops/clay.rs` `warp` ile aynı hesap; normal, biçim değişiminin eğiminden bulunur */
export const CLAY_GLSL = `
uniform vec3 uCenter, uAxis, uDrag;
uniform float uRadius, uAmount;
uniform int uKind;
vec3 clay(vec3 p) {
  vec3 d = p - uCenter;
  if (uKind == 0 || uKind == 3) {
    float x = 1.0 - dot(d, d) / (uRadius * uRadius);
    if (x <= 0.0) return p;
    return uKind == 0 ? p + uDrag * x * x : p + d * uAmount * x * x;
  }
  float t = dot(d, uAxis) / uRadius;
  if (t <= 0.0) return p;
  float s = min(t, 1.0);
  vec3 q = d - uAxis * t * uRadius;
  if (uKind == 2) {
    float a = uAmount * s * s * (3.0 - 2.0 * s);
    return p + q * (cos(a) - 1.0) + cross(uAxis, q) * sin(a);
  }
  float a = max(dot(uDrag, uAxis), -0.6 * uRadius);
  vec3 e = uDrag - uAxis * dot(uDrag, uAxis);
  vec3 tan_ = normalize(uAxis * (uRadius + a * 6.0 * s * (1.0 - s)) + e * s * (3.0 - 1.5 * s));
  vec3 mid = uCenter + uAxis * (uRadius * s + a * s * s * (3.0 - 2.0 * s)) + e * s * s * (3.0 - s) / 2.0 + tan_ * uRadius * (t - s);
  vec3 w = cross(uAxis, tan_);
  float c = dot(uAxis, tan_);
  return mid + q * c + cross(w, q) + w * dot(w, q) / (1.0 + c);
}
vec3 clayNormal(vec3 p, vec3 n) {
  vec3 a = normalize(abs(n.z) < 0.9 ? vec3(n.y, -n.x, 0.0) : vec3(0.0, n.z, -n.y));
  vec3 b = cross(n, a);
  float h = uRadius * 0.004;
  return normalize(cross(clay(p + a * h) - clay(p - a * h), clay(p + b * h) - clay(p - b * h)));
}
`;

/** Bölgeye değen yüzler. `topo` verilirse yalnız `seed`e bağlı olanlar, yoksa [from, to) aralığındaki hepsi */
export function clayFaces(P: Float32Array, I: Uint32Array, g: Grip, seed: number, topo: Topology | null, [from, to]: [number, number]): Uint32Array {
  const round = g.kind === "pull" || g.kind === "inflate";
  const c = new THREE.Vector3(...g.center);
  const tri = new THREE.Triangle();
  const near = new THREE.Vector3();
  const [cx, cy, cz] = g.center;
  const [ax, ay, az] = g.axis;
  const r2 = g.radius * g.radius;
  const touches = (f: number) => {
    // çoğu yüzde köşelere bakmak yeter
    for (let k = 0; k < 3; k++) {
      const v = I[f * 3 + k] * 3;
      const x = P[v] - cx, y = P[v + 1] - cy, z = P[v + 2] - cz;
      if (round ? x * x + y * y + z * z < r2 : x * ax + y * ay + z * az > 0) return true;
    }
    if (!round) return false;
    tri.a.fromArray(P, I[f * 3] * 3);
    tri.b.fromArray(P, I[f * 3 + 1] * 3);
    tri.c.fromArray(P, I[f * 3 + 2] * 3);
    return tri.closestPointToPoint(c, near).distanceToSquared(c) < r2;
  };
  const list = new Uint32Array(to - from);
  let n = 0;
  if (!topo) {
    for (let f = from; f < to; f++) if (touches(f)) list[n++] = f;
    return list.slice(0, n);
  }
  const seen = new Uint8Array(I.length / 3);
  seen[seed] = 1;
  list[n++] = seed;
  for (let i = 0; i < n; i++)
    for (let k = 0; k < 3; k++) {
      const o = topo.nb[list[i] * 3 + k];
      if (o < 0 || seen[o]) continue;
      seen[o] = 1;
      if (touches(o)) list[n++] = o;
    }
  return list.slice(0, n);
}

/** Yüzlerin önizleme geometrisi; büyük üçgenler `edge` altına bölünür ki kıvrım düzgün görünsün */
export function clayGeometry(P: Float32Array, I: Uint32Array, faces: Uint32Array, source: THREE.BufferGeometry, edge: number): THREE.BufferGeometry {
  const index = source.index;
  const attrs = (["normal", "color"] as const).map((n) => source.getAttribute(n) as THREE.BufferAttribute | undefined);
  // köşe başına: konum 3, normal 3, renk 4
  const read = (f: number, k: number) => {
    const v = I[f * 3 + k] * 3;
    const s = index ? index.array[f * 3 + k] : f * 3 + k;
    const [n, c] = attrs;
    return [P[v], P[v + 1], P[v + 2], n ? n.getX(s) : 0, n ? n.getY(s) : 0, n ? n.getZ(s) : 1, c ? c.getX(s) : 1, c ? c.getY(s) : 1, c ? c.getZ(s) : 1, 1];
  };
  const MAX = 900_000;
  let cap = faces.length * 3 + 30_000;
  let data = new Float32Array(cap * 10);
  let n = 0;
  const put = (v: number[]) => {
    if (n === cap) {
      const old = data;
      cap *= 2;
      data = new Float32Array(cap * 10);
      data.set(old);
    }
    data.set(v, n++ * 10);
  };
  const limit = edge * edge;
  const len2 = (a: number[], b: number[]) => (a[0] - b[0]) ** 2 + (a[1] - b[1]) ** 2 + (a[2] - b[2]) ** 2;
  const stack: number[][] = [];
  const side2 = (i: number, j: number) => (P[i] - P[j]) ** 2 + (P[i + 1] - P[j + 1]) ** 2 + (P[i + 2] - P[j + 2]) ** 2;
  const [N, C] = attrs;
  // sık ağda tek tek dizi kurmak saniyeler sürer: bölünmeyecek üçgen doğrudan kopyalanır
  const cn = C ? (C.array as Uint8Array) : null;
  const nn = N ? (N.array as Float32Array) : null;
  for (const f of faces) {
    const [i, j, k] = [I[f * 3] * 3, I[f * 3 + 1] * 3, I[f * 3 + 2] * 3];
    if (n + 3 <= cap && nn && side2(i, j) <= limit && side2(j, k) <= limit && side2(k, i) <= limit) {
      for (let q = 0; q < 3; q++) {
        const v = I[f * 3 + q] * 3;
        const s = index ? index.array[f * 3 + q] : f * 3 + q;
        const o = n++ * 10;
        data[o] = P[v];
        data[o + 1] = P[v + 1];
        data[o + 2] = P[v + 2];
        data[o + 3] = nn[s * 3];
        data[o + 4] = nn[s * 3 + 1];
        data[o + 5] = nn[s * 3 + 2];
        data[o + 6] = cn ? cn[s * 4] / 255 : 1;
        data[o + 7] = cn ? cn[s * 4 + 1] / 255 : 1;
        data[o + 8] = cn ? cn[s * 4 + 2] / 255 : 1;
        data[o + 9] = 1;
      }
      continue;
    }
    stack.push(read(f, 0), read(f, 1), read(f, 2));
    while (stack.length) {
      const c = stack.pop()!, b = stack.pop()!, a = stack.pop()!;
      const [x, y, z] = [len2(a, b), len2(b, c), len2(c, a)];
      const m = Math.max(x, y, z);
      if (m <= limit || n > MAX) {
        put(a);
        put(b);
        put(c);
        continue;
      }
      const [p, q, r] = m === x ? [a, b, c] : m === y ? [b, c, a] : [c, a, b];
      const mid = p.map((v, i) => (v + q[i]) / 2);
      stack.push(p, mid, r, mid, q, r);
    }
  }
  const buf = new THREE.InterleavedBuffer(data.subarray(0, n * 10), 10);
  const geo = new THREE.BufferGeometry();
  geo.setAttribute("position", new THREE.InterleavedBufferAttribute(buf, 3, 0));
  geo.setAttribute("normal", new THREE.InterleavedBufferAttribute(buf, 3, 3));
  geo.setAttribute("color", new THREE.InterleavedBufferAttribute(buf, 4, 6));
  return geo;
}

/** Tutulan uzantının yönü ve dibi: noktaya yakın ve uzak yarının ortaları arasındaki çizgi. Düz yerde yüzeyin yönü kullanılır */
export function clayAxis(P: Float32Array, I: Uint32Array, faces: Uint32Array, at: THREE.Vector3, normal: THREE.Vector3, r: number): { axis: THREE.Vector3; base: THREE.Vector3 } {
  const near = new THREE.Vector3(), far = new THREE.Vector3();
  let [wn, wf] = [0, 0];
  const tri = new THREE.Triangle();
  const p = new THREE.Vector3();
  // sık ağda birkaç on bin yüz ortayı bulmaya yeter
  const step = Math.max(1, Math.floor(faces.length / 40_000));
  for (let q = 0; q < faces.length; q += step) {
    const f = faces[q];
    tri.a.fromArray(P, I[f * 3] * 3);
    tri.b.fromArray(P, I[f * 3 + 1] * 3);
    tri.c.fromArray(P, I[f * 3 + 2] * 3);
    // büyük üçgen birkaç noktayla örneklenir
    const area = tri.getArea();
    const n = Math.min(24, Math.max(1, Math.ceil(Math.sqrt(area) / (r * 0.12))));
    for (let i = 0; i < n; i++)
      for (let j = 0; j < 2 * i + 1; j++) {
        const row = Math.floor(j / 2);
        const [u, v] = j % 2 ? [(i - row - 1 + 2 / 3) / n, (row + 2 / 3) / n] : [(i - row + 1 / 3) / n, (row + 1 / 3) / n];
        p.copy(tri.a).multiplyScalar(1 - u - v).addScaledVector(tri.b, u).addScaledVector(tri.c, v);
        const d = p.distanceTo(at);
        const w = area / (n * n);
        if (d < r / 2) {
          near.addScaledVector(p, w);
          wn += w;
        } else if (d < r) {
          far.addScaledVector(p, w);
          wf += w;
        }
      }
  }
  let axis = normal.clone();
  let on = at;
  if (wn > 0 && wf > 0) {
    near.divideScalar(wn);
    far.divideScalar(wf);
    const d = near.clone().sub(far);
    if (d.length() > r * 0.12) {
      axis = d.normalize();
      on = far;
    }
  }
  const base = on.clone().addScaledVector(axis, at.clone().sub(on).dot(axis) - r);
  return { axis, base };
}
