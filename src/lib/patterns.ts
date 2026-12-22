import type { T } from "./i18n";

/** Desen karosu: satırlar yukarıdan aşağı, 255 en yüksek */
export interface Tile {
  width: number;
  height: number;
  data: Uint8Array;
}

/** `fill`: desenin kapladığı oran, `soft`: kenar yumuşaklığı (0..1) */
type Height = (x: number, y: number, fill: number, soft: number) => number;

export interface Preset {
  id: string;
  key: keyof T & `pat${string}`;
  group: "wood" | "shape" | "braid" | "nature" | "trim";
  /** seçilince gelen açı (°) */
  angle?: number;
  /** karonun boyu / eni */
  ratio: number;
  px: number;
  /** uygun kabartma (mm); yoksa genel değer kalır */
  depth?: number;
  /** uygun ilk ayarlar */
  size: number;
  fill: number;
  soft: number;
  at: Height;
}

const TAU = Math.PI * 2;
const mod = (a: number, n: number) => ((a % n) + n) % n;
const clamp = (x: number) => Math.min(1, Math.max(0, x));
/** İşaretli uzaklık → yükseklik: içeride 1, dışarıda 0 */
const band = (d: number, soft: number) => clamp(0.5 - d / Math.max(soft * 0.25, 0.012));
/** 0,5'e uzaklık, karo sınırında sürekli */
const wrap = (d: number) => mod(d + 0.5, 1) - 0.5;

function hash(x: number, y: number, seed: number): number {
  let h = Math.imul(x, 374761393) ^ Math.imul(y, 668265263) ^ Math.imul(seed, 1274126177);
  h = Math.imul(h ^ (h >>> 13), 1274126177);
  return ((h ^ (h >>> 16)) >>> 0) / 4294967296;
}

/** Karoda dikişsiz yumuşak gürültü, 0..1 */
function noise(x: number, y: number, nx: number, ny: number, seed: number): number {
  const [u, v] = [x * nx, y * ny];
  const [i, j] = [Math.floor(u), Math.floor(v)];
  const s = (t: number) => t * t * (3 - 2 * t);
  const [a, b] = [s(u - i), s(v - j)];
  const at = (p: number, q: number) => hash(mod(p, nx), mod(q, ny), seed);
  return (at(i, j) * (1 - a) + at(i + 1, j) * a) * (1 - b) + (at(i, j + 1) * (1 - a) + at(i + 1, j + 1) * a) * b;
}

/** Budaklar: [x, y, güç]; damar çizgileri çevrelerinden dolanır */
const KNOTS = [[0.28, 0.3, 2.6], [0.74, 0.78, 1.9]];

const wood: Height = (x, y, fill, soft) => {
  let f = 7 * x + 1.1 * noise(x, y, 3, 2, 1) + 0.35 * noise(x, y, 9, 4, 2);
  for (const [kx, ky, k] of KNOTS) f += k * Math.exp(-((wrap(x - kx) / 0.1) ** 2) - (wrap(y - ky) / 0.17) ** 2);
  const line = Math.abs(mod(f, 1) - 0.5) * 2;
  const grain = clamp(0.5 + (line - (1 - fill)) / Math.max(soft, 0.08));
  return clamp(grain * (0.8 + 0.2 * noise(x, y, 70, 5, 3)));
};

const hexDist = (x: number, y: number) => Math.max(Math.abs(x), Math.abs(x) * 0.5 + Math.abs(y) * 0.8660254);

const near2 = (() => {
  const N = 6;
  /** en yakın iki hücre merkezine uzaklık */
  return (x: number, y: number) => {
    const [i, j] = [Math.floor(x * N), Math.floor(y * N)];
    let [a, b] = [9, 9];
    for (let p = i - 2; p <= i + 2; p++)
      for (let q = j - 2; q <= j + 2; q++) {
        const d = Math.hypot(p + 0.15 + 0.7 * hash(mod(p, N), mod(q, N), 7) - x * N, q + 0.15 + 0.7 * hash(mod(p, N), mod(q, N), 8) - y * N);
        if (d < a) [a, b] = [d, a];
        else if (d < b) b = d;
      }
    return [a, b];
  };
})();
const cells = (x: number, y: number) => {
  const [a, b] = near2(x, y);
  return b - a;
};

/** Tahta yüzeyi: `u` enine, `v` boyuna (0..1); damarlar ince oluk. `seed` her tahtada başka */
function board(u: number, v: number, seed: number, soft: number): number {
  const [a, b] = [mod(u, 1), mod(v, 1)];
  // damar tahtanın ortasındaki uzun bir göz çevresinde açılır
  const eye = Math.exp(-(((u - 0.3 - 0.4 * hash(seed, 1, 9)) / 0.28) ** 2) - ((v - hash(seed, 2, 9)) / 0.3) ** 2);
  const f = 4 * u + 1.6 * eye + 1.1 * noise(a, b, 2, 3, seed) + 0.25 * noise(a, b, 7, 6, seed + 50);
  const line = Math.abs(mod(f, 1) - 0.5) * 2;
  return 0.94 - 0.12 * hash(seed, 3, 9) - 0.4 * clamp((0.4 - line) / (0.15 + 0.35 * soft)) + 0.06 * noise(a, b, 40, 4, seed + 90);
}
/** Kenar payı bırakılmış tahta: `w`, `l` tahtanın eni ve boyu (aynı birimde) */
const plank = (u: number, v: number, w: number, l: number, seed: number, fill: number, soft: number) => {
  const gap = (1 - fill) * 0.5 * w;
  const d = Math.min(Math.min(u, 1 - u) * w, Math.min(v, 1 - v) * l);
  return clamp((d - gap) / (0.02 + 0.05 * w)) * board(u, v, seed, soft);
};

/** Altıgen dizilişteki en yakın merkeze fark (karo 1 × √3) */
function hexNear(x: number, y: number): [number, number, number] {
  const H = Math.sqrt(3);
  const v = y * H;
  let best: [number, number, number] = [9, 9, 0];
  [[0.5, H / 4], [0, (H * 3) / 4]].forEach(([cx, cy], i) => {
    const d: [number, number, number] = [wrap(x - cx), mod(v - cy + H / 2, H) - H / 2, i];
    if (Math.hypot(d[0], d[1]) < Math.hypot(best[0], best[1])) best = d;
  });
  return best;
}
const dome = (t: number) => Math.sqrt(Math.max(0, 1 - t * t));
/** Yuvarlak kesitli tel; `d` ekseninden uzaklık (kenarı 1). `fill` kalınlık, `soft` sırtı yassılaştırır */
const tube = (d: number, fill: number, soft: number) => dome(d / fill) ** (1 - 0.6 * soft);

type Pt = [number, number];
const toLine = (x: number, y: number, [ax, ay]: Pt, [bx, by]: Pt): [number, number] => {
  const [ex, ey] = [bx - ax, by - ay];
  const t = clamp(((x - ax) * ex + (y - ay) * ey) / (ex * ex + ey * ey));
  return [Math.hypot(x - ax - t * ex, y - ay - t * ey), t];
};
/** Çokgenin kenarına işaretli uzaklık (içeride eksi) */
function polygon(x: number, y: number, p: Pt[]): number {
  let [d, inside] = [9, false];
  p.forEach((a, i) => {
    const b = p[(i + 1) % p.length];
    d = Math.min(d, toLine(x, y, a, b)[0]);
    if (a[1] > y !== b[1] > y && x < ((b[0] - a[0]) * (y - a[1])) / (b[1] - a[1]) + a[0]) inside = !inside;
  });
  return inside ? -d : d;
}
const BOLT: Pt[] = [[0.6, 1], [0.2, 0.44], [0.47, 0.44], [0.36, 0], [0.8, 0.6], [0.53, 0.6], [0.7, 1]];

/** Dallanan yıldırım: [baş, son, baştaki ve sondaki kalınlık]. Ana kollar karonun altından üstüne dikişsiz sürer */
const STORM = (() => {
  const out: [Pt, Pt, number, number][] = [];
  let n = 0;
  const rnd = () => hash(n++, 3, 271);
  const branch = (from: Pt, dir: number, steps: number, w: number) => {
    let p = from;
    for (let i = 0; i < steps; i++) {
      const a = dir + (rnd() - 0.5) * 1.5;
      const l = 0.035 + 0.035 * rnd();
      const q: Pt = [p[0] + Math.sin(a) * l, p[1] - Math.cos(a) * l];
      out.push([p, q, w * (1 - i / steps), w * (1 - (i + 1) / steps)]);
      if (w > 0.45 && i > 0 && rnd() < 0.3) branch(q, dir + (rnd() < 0.5 ? -0.7 : 0.7), Math.ceil((steps - i) * 0.6), w * 0.5);
      p = q;
    }
  };
  for (const cx of [0.27, 0.77]) {
    const N = 16;
    const at = (i: number): Pt => [cx + (hash(i % N, 7, 281 + cx * 100) - 0.5) * 0.13, 1 - i / N];
    for (let i = 0; i < N; i++) {
      out.push([at(i), at(i + 1), 1, 1]);
      if (i % 3 === 1) branch(at(i), (Math.floor(i / 3) % 2 ? -1 : 1) * (0.7 + 0.4 * rnd()), 5 + Math.floor(rnd() * 4), 0.62);
    }
  }
  return out;
})();

const seeds = new Map<string, Float32Array>();
/** çizilen karonun ölçüsü ve o ölçüde hesaplanmış taneler: doluluk ve yumuşaklık sürgüsü taneleri yeniden hesaplatmaz */
let grid = [1, 1];
const fields = new Map<string, Float32Array>();
/**
 * Deri tanesi: noktanın bulunduğu hücrenin kenarına uzaklığı (hücre boyu biriminde, köşeler yuvarlak) ve hücrenin rastgele sayısı.
 * `nx`, `ny` karodaki hücre sayısı, `jit` düzensizlik (0..1), `warp` kenarların eğriliği (hücre)
 */
function pebble(x: number, y: number, nx: number, ny: number, seed: number, jit = 0.62, warp = 0.22): [number, number] {
  const key = `${nx},${ny},${seed},${jit}`;
  const at = (Math.floor(y * grid[1]) * grid[0] + Math.floor(x * grid[0])) * 2;
  const name = `${key},${warp},${grid[0]}`;
  let field = fields.get(name);
  if (!field) fields.set(name, (field = new Float32Array(grid[0] * grid[1] * 2).fill(-1)));
  if (field[at] >= 0) return [field[at], field[at + 1]];
  let c = seeds.get(key);
  if (!c) {
    c = new Float32Array(nx * ny * 2);
    for (let j = 0; j < ny; j++)
      for (let i = 0; i < nx; i++) {
        c[(j * nx + i) * 2] = 0.5 + (hash(i, j, seed) - 0.5) * jit + (j % 2 && ny % 2 === 0 ? 0.5 : 0);
        c[(j * nx + i) * 2 + 1] = 0.5 + (hash(i, j, seed + 1) - 0.5) * jit;
      }
    seeds.set(key, c);
  }
  const u = x * nx + warp * (noise(x, y, nx, ny, seed + 2) - 0.5) * 2;
  const v = y * ny + warp * (noise(x, y, nx, ny, seed + 3) - 0.5) * 2;
  const [i, j] = [Math.floor(u), Math.floor(v)];
  const near: number[] = [];
  let [best, bx, by, id] = [99, 0, 0, 0];
  for (let q = j - 2; q <= j + 2; q++)
    for (let p = i - 2; p <= i + 2; p++) {
      const k = mod(q, ny) * nx + mod(p, nx);
      const [dx, dy] = [p + c[k * 2] - u, q + c[k * 2 + 1] - v];
      const d = dx * dx + dy * dy;
      if (d < best) [best, bx, by, id] = [d, dx, dy, k];
      near.push(dx, dy);
    }
  let sum = 0;
  for (let k = 0; k < near.length; k += 2) {
    const [ex, ey] = [near[k] - bx, near[k + 1] - by];
    const l = Math.hypot(ex, ey);
    if (l < 1e-6) continue;
    const d = (((near[k] + bx) / 2) * ex + ((near[k + 1] + by) / 2) * ey) / l;
    if (d < 1) sum += Math.exp(-9 * d);
  }
  field[at] = Math.max(0, -Math.log(sum) / 9);
  field[at + 1] = hash(id, 5, seed);
  return [field[at], field[at + 1]];
}
/** Kenara uzaklıktan şişkin tane: `fill` oluğu daraltır, `soft` taneyi yuvarlar */
const puff = (e: number, fill: number, soft: number) => Math.sin((Math.PI / 2) * clamp((e - (1 - fill) * 0.2) / (0.08 + 0.42 * soft)));
/** Torpido greni: iri taneler, içlerinde sığ ikincil kırışıklar, taneden taneye az yükseklik farkı */
function hide(x: number, y: number, n: number, seed: number, fill: number, soft: number): number {
  const [e, r] = pebble(x, y, n, n, seed);
  const [e2] = pebble(x, y, n * 2, n * 2, seed + 10, 0.9, 0.5);
  return puff(e, fill, soft) * (0.8 + 0.12 * r + 0.08 * puff(e2, 0.9, 0.4));
}

/** Belirgin bir yönü olan desenler ve açı 0 iken uzandıkları yön. "Otomatik" yalnız bunları döndürür */
const RUN: Record<string, "v" | "h"> = { wood: "v", woodFine: "v", woodArch: "v", planks: "v", floor: "v", herring: "v", bark: "v", bamboo: "v", lines: "v", flutes: "v", steps: "v", rope: "v", braid: "v", chain: "v", waves: "h", zigzag: "h", sand: "h", trimWrinkle: "h", trimCroc: "h", storm: "v" };
/** sıraları yatay olan ama kendiliğinden döndürülmeyenler */
const ROWS = ["bricks", "scales", "basket"];

export type Flow = "auto" | "h" | "v";
/** X, Y, Z yönüne bakan yüzeylerde desenin çeyrek tur dönüp dönmeyeceği. Son değer: kaplanan yerin ölçüleri */
export function quarterTurns(id: string, flow: Flow, [x, y, z]: number[]): [boolean, boolean, boolean] {
  const lies = RUN[id] === "h" || ROWS.includes(id);
  if (flow !== "auto") return [0, 1, 2].map(() => (flow === "h") !== lies) as [boolean, boolean, boolean];
  if (!RUN[id]) return [false, false, false];
  // yüzeyin uzun kenarı boyunca; kareye yakınsa dik
  const wide = (w: number, h: number) => w > h * 1.05 !== lies;
  const side = Math.max(x, y);
  // yan yüzlerin hepsi aynı yönde: yuvarlak gövdede desen ortadan kırılmasın
  return [wide(side, z), wide(side, z), wide(x, y)];
}

export const GROUPS = ["wood", "shape", "braid", "nature", "trim"] as const;

export const PRESETS: Preset[] = [
  { id: "wood", group: "wood", key: "patWood", ratio: 1, px: 384, size: 40, fill: 0.6, soft: 0.5, at: wood },
  // ahşap
  { id: "woodFine", group: "wood", key: "patWoodFine", ratio: 1, px: 384, size: 35, fill: 0.55, soft: 0.6, at: (x, y, f, s) => {
    const g = 16 * x + 1.3 * noise(x, y, 4, 2, 11) + 0.5 * noise(x, y, 16, 3, 12);
    const line = Math.abs(mod(g, 1) - 0.5) * 2;
    return clamp(0.5 + (line - 1 + f) / Math.max(s * 1.4, 0.1)) * (0.65 + 0.35 * noise(x, y, 60, 4, 13)) * (0.75 + 0.25 * noise(x, y, 6, 1, 14));
  } },
  { id: "woodArch", group: "wood", key: "patWoodArch", ratio: 1.6, px: 320, size: 30, fill: 0.6, soft: 0.5, at: (x, y, f, s) => {
    const d = wrap(x - 0.5);
    const g = 5 * y + 34 * d * d * (1 - 0.9 * d * d) + 0.9 * noise(x, y, 3, 4, 21) + 0.25 * noise(x, y, 9, 9, 22);
    const line = Math.abs(mod(g, 1) - 0.5) * 2;
    return clamp(clamp(0.5 + (line - 1 + f) / Math.max(s, 0.08)) * (0.8 + 0.2 * noise(x, y, 60, 6, 23)));
  } },
  { id: "planks", group: "wood", key: "patPlanks", ratio: 1, px: 384, size: 60, fill: 0.93, soft: 0.5, at: (x, y, f, s) => {
    const i = Math.floor(x * 4);
    const u = mod(x * 4, 1);
    const line = Math.abs(mod(4 * u + 1.6 * Math.exp(-(((u - 0.35 - 0.3 * hash(i, 1, 9)) / 0.28) ** 2) - (wrap(y - hash(i, 2, 9)) / 0.22) ** 2) + 1.1 * noise(u, y, 2, 3, 31 + i), 1) - 0.5) * 2;
    return clamp((Math.min(u, 1 - u) - (1 - f) / 2) / 0.12) * (0.94 - 0.12 * hash(i, 3, 9) - 0.4 * clamp((0.4 - line) / (0.15 + 0.35 * s)) + 0.06 * noise(x, y, 160, 4, 35));
  } },
  { id: "floor", group: "wood", key: "patFloor", ratio: 1, px: 384, size: 70, fill: 0.94, soft: 0.5, at: (x, y, f, s) => {
    const i = Math.floor(x * 5);
    const v = y + [0, 0.42, 0.78, 0.23, 0.6][i % 5];
    return plank(mod(x * 5, 1), mod(v, 1), 0.2, 1, 41 + i, f, s);
  } },
  { id: "herring", group: "wood", key: "patHerring", ratio: 1, px: 384, size: 50, angle: 45, fill: 0.92, soft: 0.5, at: (x, y, f, s) => {
    const K = 4;
    const [X, Y] = [x * 2 * K, y * 2 * K];
    const [i, j] = [Math.floor(X), Math.floor(Y)];
    const m = mod(i - j, 2 * K);
    return m < K ? plank(mod(Y, 1), (m + mod(X, 1)) / K, 1 / 8, 0.5, 51 + mod(j, 8), f, s) : plank(mod(X, 1), (2 * K - 1 - m + mod(Y, 1)) / K, 1 / 8, 0.5, 71 + mod(i, 8), f, s);
  } },
  { id: "parquet", group: "wood", key: "patParquet", ratio: 1, px: 384, size: 50, fill: 0.92, soft: 0.5, at: (x, y, f, s) => {
    const [i, j] = [Math.floor(x * 2), Math.floor(y * 2)];
    const [a, b] = (i + j) % 2 ? [mod(y * 2, 1), mod(x * 2, 1)] : [mod(x * 2, 1), mod(y * 2, 1)];
    return plank(mod(a * 4, 1), b, 1 / 8, 0.5, 81 + Math.floor(a * 4) + 4 * i + 8 * j, f, s);
  } },
  { id: "logs", group: "wood", key: "patLogs", ratio: Math.sqrt(3), px: 256, size: 25, fill: 0.94, soft: 0.5, at: (x, y, f, s) => {
    const [dx, dy, i] = hexNear(x, y);
    const a = Math.atan2(dy, dx);
    const r = (Math.hypot(dx, dy) / (0.5 * f)) * (1 + 0.03 * Math.sin(3 * a + i * 2) + 0.02 * Math.sin(7 * a + i));
    if (r > 1) return 0;
    if (r > 0.88) return clamp((1 - r) / 0.03);
    const line = Math.abs(mod(r * 6 + 0.12 * Math.sin(2 * a + i), 1) - 0.5) * 2;
    return 0.45 + 0.35 * clamp(0.5 + (line - 0.4) / Math.max(s, 0.1));
  } },
  { id: "bark", group: "wood", key: "patBark", ratio: 1.5, px: 320, size: 40, fill: 0.65, soft: 0.6, at: (x, y, f, s) => {
    const u = mod(x + 0.05 * (noise(x, y, 4, 5, 91) - 0.5), 1);
    const r = 1 - Math.abs(2 * noise(u, y, 9, 4, 92) - 1);
    const q = 1 - Math.abs(2 * noise(u, y, 19, 9, 93) - 1);
    return clamp(0.5 + (1 - 0.7 * r - 0.3 * q - (1 - f)) / Math.max(s, 0.15)) * (0.8 + 0.2 * noise(x, y, 50, 24, 94));
  } },
  { id: "bamboo", group: "wood", key: "patBamboo", ratio: 1.5, px: 256, size: 40, fill: 0.95, soft: 0.2, at: (x, y, f) => {
    const i = Math.floor(x * 4);
    const n = Math.abs(wrap(y - hash(i, 4, 5)));
    const node = clamp(1 - Math.abs(n - 0.012) / 0.008);
    return clamp(dome((mod(x * 4, 1) - 0.5) / (f / 2)) * (0.86 + 0.14 * node) - (n < 0.006 ? 0.15 : 0));
  } },
  // geometrik
  { id: "carbon", group: "shape", key: "patCarbon", ratio: 1, px: 384, size: 12, fill: 0.92, soft: 0.4, depth: 0.4, at: (x, y, f, s) => {
    const [i, j] = [Math.floor(x * 4), Math.floor(y * 4)];
    const m = mod(i - j, 4);
    // iki üst iki alt dimi: üstteki şerit iki göz boyunca kavislidir
    const [across, along] = m < 2 ? [mod(y * 4, 1), (m + mod(x * 4, 1)) / 2] : [mod(x * 4, 1), (3 - m + mod(y * 4, 1)) / 2];
    const side = Math.abs(across - 0.5) / (f / 2);
    if (side >= 1) return 0;
    // şerit boyunca ince elyaf çizgileri
    const fiber = 0.5 + 0.5 * Math.cos(TAU * 7 * across);
    return (0.3 + 0.7 * Math.sin(Math.PI * along) ** 0.6) * clamp((1 - side) / (0.05 + 0.4 * s)) ** 0.5 * (0.88 + 0.12 * fiber);
  } },
  { id: "lines", group: "shape", key: "patLines", ratio: 1, px: 96, size: 3, fill: 0.5, soft: 0.2, at: (x, _y, f, s) => band(Math.abs(x - 0.5) - f / 2, s) },
  { id: "flutes", group: "shape", key: "patFlutes", ratio: 1, px: 96, size: 4, fill: 0.9, soft: 0, at: (x, _y, f) => Math.sqrt(Math.max(0, 1 - ((x - 0.5) / (f / 2)) ** 2)) },
  { id: "waves", group: "shape", key: "patWaves", ratio: 0.5, px: 192, size: 12, fill: 0.45, soft: 0.3, at: (x, y, f, s) => band(Math.abs(wrap(y - 0.5 - 0.22 * Math.sin(TAU * x))) - f / 2, s) },
  { id: "grid", group: "shape", key: "patGrid", ratio: 1, px: 128, size: 5, fill: 0.75, soft: 0.15, at: (x, y, f, s) => band(Math.max(Math.abs(x - 0.5), Math.abs(y - 0.5)) - f / 2, s) },
  { id: "knurl", group: "shape", key: "patKnurl", ratio: 1, px: 128, size: 4, fill: 0.9, soft: 0, at: (x, y, f) => clamp((1 - 2 * Math.max(Math.abs(mod(x + y, 1) - 0.5), Math.abs(mod(x - y, 1) - 0.5))) / f) },
  { id: "hex", group: "shape", key: "patHex", ratio: Math.sqrt(3), px: 160, size: 8, fill: 0.82, soft: 0.12, at: (x, y, f, s) => {
    const v = y * Math.sqrt(3);
    const near = (cx: number, cy: number) => hexDist(wrap(x - cx), (mod(v - cy + Math.sqrt(3) / 2, Math.sqrt(3)) - Math.sqrt(3) / 2));
    return band(Math.min(near(0.5, Math.sqrt(3) / 4), near(0, (Math.sqrt(3) * 3) / 4)) - f / 2, s);
  } },
  { id: "dots", group: "shape", key: "patDots", ratio: 1, px: 128, size: 5, fill: 0.6, soft: 0.8, at: (x, y, f, s) => {
    const r = Math.hypot(x - 0.5, y - 0.5) / (f / 2);
    return r >= 1 ? 0 : clamp(Math.sqrt(1 - r * r) / Math.max(s, 0.05));
  } },
  { id: "bricks", group: "shape", key: "patBricks", ratio: 1, px: 192, size: 16, fill: 0.9, soft: 0.12, at: (x, y, f, s) => {
    const row = Math.floor(y * 2);
    const gap = (1 - f) / 2;
    return band(Math.max(Math.abs(mod(x + row * 0.5, 1) - 0.5) - 0.5 + gap, Math.abs(mod(y * 2, 1) - 0.5) / 2 - 0.25 + gap), s);
  } },
  { id: "weave", group: "braid", key: "patWeave", ratio: 1, px: 192, size: 10, fill: 0.85, soft: 0.2, at: (x, y, f, s) => {
    const over = (Math.floor(x * 2) + Math.floor(y * 2)) % 2 === 0;
    const [a, b] = over ? [x, y] : [y, x];
    return band(Math.abs(mod(b * 2, 1) - 0.5) / 2 - f / 4, s) * (0.35 + 0.65 * Math.sin(Math.PI * mod(a * 2, 1)));
  } },
  // örgü, zincir, halka: `tube` telin yuvarlak kesiti, ikinci çarpan üstten ya da alttan geçişi
  { id: "basket", group: "braid", key: "patBasket", ratio: 1, px: 256, size: 20, fill: 0.92, soft: 0.3, depth: 1, at: (x, y, f, s) => {
    const row = Math.floor(y * 6);
    const rod = tube((mod(y * 6, 1) - 0.5) * 2, f, s) * (0.5 + 0.5 * Math.cos(TAU * (x - 0.25) + Math.PI * row));
    return Math.max(rod, 0.62 * tube((mod(x * 2, 1) - 0.5) * 3.2, 1, s));
  } },
  { id: "twill", group: "braid", key: "patTwill", ratio: 1, px: 256, size: 20, fill: 0.92, soft: 0.3, depth: 1, at: (x, y, f, s) => {
    const [i, j] = [Math.floor(x * 4), Math.floor(y * 4)];
    const [u, v] = [mod(x * 4, 1), mod(y * 4, 1)];
    const m = mod(i - j, 4);
    // iki şeridin üstünden, ikisinin altından
    const [across, along] = m < 2 ? [v, (m + u) / 2] : [u, (3 - m + v) / 2];
    return clamp((f / 2 - Math.abs(across - 0.5)) / (0.04 + 0.3 * s)) * (0.4 + 0.6 * Math.sin(Math.PI * along));
  } },
  { id: "rope", group: "braid", key: "patRope", ratio: 1, px: 256, size: 12, fill: 0.95, soft: 0.2, depth: 1, at: (x, y, f, s) => {
    const u = mod(x * 2, 1) - 0.5;
    return tube(u * 2, f, s) * (0.45 + 0.55 * tube((mod(y * 3 + 1.1 * Math.sin(u * 2.6), 1) - 0.5) * 2, 1, 0));
  } },
  { id: "braid", group: "braid", key: "patBraid", ratio: 1.3, px: 256, size: 12, fill: 0.9, soft: 0.2, depth: 1.2, at: (x, y, f, s) => {
    let h = 0;
    for (let k = 0; k < 3; k++) {
      const a = TAU * (y + k / 3);
      // eğik giden telin gerçek kalınlığı için yatay uzaklık eğimle kısalır
      const d = (x - 0.5 - 0.26 * Math.sin(a)) / Math.hypot(1, (0.26 * TAU * Math.cos(a)) / 1.3);
      h = Math.max(h, tube(d / 0.17, f, s) * (0.65 + 0.35 * Math.sin(2 * a)));
    }
    return h;
  } },
  { id: "chain", group: "braid", key: "patChain", ratio: 1.8, px: 224, size: 10, fill: 0.9, soft: 0.2, depth: 1.2, at: (x, y, f, s) => {
    const X = x - 0.5;
    const Y = y * 1.8;
    // önden görünen bakla, aralarında yandan görünen bakla
    const front = Math.abs(Math.hypot(X, Math.max(0, Math.abs(Y - 0.9) - 0.32)) - 0.27);
    const side = Math.hypot(X, Math.max(0, Math.abs(mod(Y + 0.9, 1.8) - 0.9) - 0.42));
    return Math.max(0.72 * tube(front / 0.11, f, s), tube(side / 0.12, f, s));
  } },
  { id: "mail", group: "braid", key: "patMail", ratio: 1, px: 288, size: 16, fill: 0.85, soft: 0.2, depth: 0.8, at: (x, y, f, s) => {
    let h = 0;
    for (let j = -2; j <= 5; j++)
      for (let i = -1; i <= 2; i++) {
        const [dx, dy] = [x - (i + mod(j, 2) / 2) / 2 - 0.125, y - j / 4 - 0.125];
        const r = Math.hypot(dx, dy);
        // komşu sıralar karşılıklı yatar: her halka dördünün içinden geçer
        h = Math.max(h, tube((r - 0.185) / 0.045, f, s) * (0.62 + (0.38 * dy * (mod(j, 2) ? 1 : -1)) / 0.185));
      }
    return h;
  } },
  { id: "rings", group: "braid", key: "patRings", ratio: 1, px: 256, size: 16, fill: 0.85, soft: 0.2, depth: 0.8, at: (x, y, f, s) => {
    let h = 0;
    for (let j = -1; j <= 2; j++)
      for (let i = -1; i <= 2; i++) {
        const [dx, dy] = [x - i / 2 - 0.25, y - j / 2 - 0.25];
        h = Math.max(h, tube((Math.hypot(dx, dy) - 0.32) / 0.05, f, s) * (0.65 + 0.35 * Math.sin(2 * Math.atan2(dy, dx))));
      }
    return h;
  } },
  { id: "fence", group: "braid", key: "patFence", ratio: 1, px: 192, size: 12, fill: 0.7, soft: 0.2, depth: 0.8, at: (x, y, f, s) => {
    const [a, b] = [mod(x + y, 1) - 0.5, mod(x - y, 1) - 0.5];
    const over = Math.cos(TAU * x);
    return Math.max(tube(a / 0.16, f, s) * (0.7 + 0.3 * over), tube(b / 0.16, f, s) * (0.7 - 0.3 * over));
  } },
  { id: "net", group: "braid", key: "patNet", ratio: 1, px: 192, size: 12, fill: 0.7, soft: 0.2, depth: 0.8, at: (x, y, f, s) => {
    const [a, b] = [mod(x + y, 1) - 0.5, mod(x - y, 1) - 0.5];
    return Math.max(0.65 * tube(a / 0.12, f, s), 0.65 * tube(b / 0.12, f, s), tube(Math.hypot(a, b) / 0.24, f, s));
  } },
  { id: "zigzag", group: "shape", key: "patZigzag", ratio: 0.5, px: 128, size: 8, fill: 0.5, soft: 0.15, at: (x, y, f, s) => band((Math.abs(wrap(y - 0.5 - 0.9 * Math.abs(x - 0.5))) - f / 2) * 0.5, s) },
  { id: "diamond", group: "shape", key: "patDiamond", ratio: 1, px: 128, size: 8, fill: 0.85, soft: 0.15, at: (x, y, f, s) => band(Math.max(Math.abs(mod(x + y, 1) - 0.5), Math.abs(mod(x - y, 1) - 0.5)) - f / 2, s) },
  { id: "quilt", group: "shape", key: "patQuilt", ratio: 1, px: 160, size: 16, fill: 0.9, soft: 0.5, at: (x, y, f, s) => {
    const d = 0.5 - Math.max(Math.abs(mod(x + y, 1) - 0.5), Math.abs(mod(x - y, 1) - 0.5));
    return clamp((d - (1 - f) * 0.2) * 2) ** (0.25 + 0.6 * s);
  } },
  { id: "tread", group: "shape", key: "patTread", ratio: 1, px: 192, size: 14, fill: 0.8, soft: 0.4, at: (x, y, f, s) => {
    let h = 0;
    for (const [cx, cy, k] of [[0.25, 0.25, 1], [0.75, 0.75, 1], [0.75, 0.25, -1], [0.25, 0.75, -1]]) {
      const [dx, dy] = [wrap(x - cx), wrap(y - cy)];
      const [a, b] = [(dx + k * dy) / Math.SQRT2, (dx - k * dy) / Math.SQRT2];
      h = Math.max(h, (1 - (a / (0.37 * f)) ** 2 - (b / (0.11 * f)) ** 2) / Math.max(s, 0.05));
    }
    return clamp(h);
  } },
  { id: "triangles", group: "shape", key: "patTriangles", ratio: Math.sqrt(3), px: 160, size: 10, fill: 0.8, soft: 0.12, at: (x, y, f, s) => {
    const v = y * Math.sqrt(3);
    const line = (c: number) => (0.5 - Math.abs(mod(c, 1) - 0.5)) * 0.866;
    return band((1 - f) * 0.29 - Math.min(line((2 * v) / Math.sqrt(3)), line(x - v / Math.sqrt(3)), line(x + v / Math.sqrt(3))), s);
  } },
  { id: "cubes", group: "shape", key: "patCubes", ratio: Math.sqrt(3), px: 192, size: 12, fill: 0.9, soft: 0.1, at: (x, y, f) => {
    const [dx, dy] = hexNear(x, y);
    const a = mod(Math.atan2(dy, dx) * (180 / Math.PI) - 30, 360);
    return a < 120 ? 1 : a < 240 ? 1 - 0.8 * f : 1 - 0.42 * f;
  } },
  { id: "checker", group: "shape", key: "patChecker", ratio: 1, px: 128, size: 10, fill: 1, soft: 0.1, at: (x, y, f, s) => {
    const [a, b] = [Math.abs(wrap(x - 0.25)), Math.abs(wrap(y - 0.25))];
    return Math.max(band(Math.max(a, b) - f / 4, s), band(Math.max(0.5 - a, 0.5 - b) - f / 4, s));
  } },
  { id: "circles", group: "shape", key: "patCircles", ratio: 1, px: 192, size: 12, fill: 0.35, soft: 0.15, at: (x, y, f, s) => {
    let d = 9;
    for (const [cx, cy] of [[0, 0], [0.5, 0.5], [0.5, 0], [0, 0.5]]) d = Math.min(d, Math.abs(Math.hypot(wrap(x - cx), wrap(y - cy)) - 0.35));
    return band(d - f * 0.1, s * 0.5);
  } },
  { id: "clover", group: "shape", key: "patClover", ratio: 1, px: 192, size: 14, fill: 0.4, soft: 0.15, at: (x, y, f, s) => {
    let d = 9;
    for (const [cx, cy] of [[0.28, 0.5], [0.72, 0.5], [0.5, 0.28], [0.5, 0.72]]) d = Math.min(d, Math.hypot(x - cx, y - cy) - 0.205);
    return band(Math.abs(d) - f * 0.08, s * 0.5);
  } },
  { id: "holes", group: "shape", key: "patHoles", ratio: Math.sqrt(3), px: 160, size: 6, fill: 0.45, soft: 0.1, at: (x, y, f, s) => {
    const [dx, dy] = hexNear(x, y);
    return band((1 - f) * 0.5 - Math.hypot(dx, dy), s);
  } },
  { id: "plus", group: "shape", key: "patPlus", ratio: 1, px: 128, size: 8, fill: 0.7, soft: 0.1, at: (x, y, f, s) => {
    const [a, b] = [Math.abs(x - 0.5), Math.abs(y - 0.5)];
    return band(Math.min(Math.max(a - f / 2, b - f / 6), Math.max(b - f / 2, a - f / 6)), s);
  } },
  { id: "stars", group: "shape", key: "patStars", ratio: 1, px: 192, size: 12, fill: 0.9, soft: 0.1, at: (x, y, f, s) => {
    const T = Math.PI / 5;
    const a = Math.abs(mod(Math.atan2(x - 0.5, y - 0.53) + T, 2 * T) - T);
    const [R, r] = [0.5 * f, 0.2 * f];
    return band(Math.hypot(x - 0.5, y - 0.53) - (R * r * Math.sin(T)) / (r * Math.sin(T - a) + R * Math.sin(a)), s);
  } },
  { id: "hearts", group: "shape", key: "patHearts", ratio: 1, px: 192, size: 12, fill: 0.85, soft: 0.1, at: (x, y, f, s) => {
    // kalbin kenarına uzaklık: üstte yay, altta iki doğru
    const k = 1.25 / f;
    const [a, b] = [Math.abs(x - 0.5) * k, (y - 0.5) * k + 0.55];
    const m = Math.max(a + b, 0) / 2;
    const d = a + b > 1 ? Math.hypot(a - 0.25, b - 0.75) - Math.SQRT2 / 4 : Math.min(Math.hypot(a, b - 1), Math.hypot(a - m, b - m)) * Math.sign(a - b);
    return band(d / k, s);
  } },
  { id: "bolt", group: "shape", key: "patBolt", ratio: 1.5, px: 192, size: 12, fill: 0.85, soft: 0.1, at: (x, y, f, s) => band(polygon((x - 0.5) / f + 0.5, ((y - 0.5) / f) + 0.5, BOLT) * f, s) },
  { id: "knit", group: "braid", key: "patKnit", ratio: 0.8, px: 160, size: 7, fill: 0.95, soft: 0.2, at: (x, y, f) => {
    const u = Math.abs(x - 0.5);
    return dome((u - 0.25) / (0.26 * f)) * dome(wrap(y - 1.1 * u) / (0.5 * f));
  } },
  { id: "steps", group: "shape", key: "patSteps", ratio: 1, px: 128, size: 6, fill: 1, soft: 0, at: (x, _y, f) => clamp(1 - x / f) },
  // doğal
  { id: "storm", group: "nature", key: "patStorm", ratio: 1, px: 384, size: 50, fill: 0.5, soft: 0.4, at: (x, y, f, s) => {
    let h = 0;
    for (const [a, b, wa, wb] of STORM) {
      const [ax, ay] = [a[0] + Math.round(x - a[0]), a[1] + Math.round(y - a[1])];
      if (Math.abs(x - ax) > 0.11 || Math.abs(y - ay) > 0.11) continue;
      const [d, t] = toLine(x, y, [ax, ay], [ax + b[0] - a[0], ay + b[1] - a[1]]);
      const w = (0.006 + 0.022 * f) * (0.25 + 0.75 * (wa + (wb - wa) * t));
      h = Math.max(h, clamp((w - d) / (0.003 + w * s)) * (0.55 + 0.45 * (wa + (wb - wa) * t)));
    }
    return h;
  } },
  { id: "hammer", group: "nature", key: "patHammer", ratio: 1, px: 256, size: 30, fill: 0.7, soft: 0.5, at: (x, y, f) => clamp(near2(x, y)[0] * (0.7 + 0.9 * f)) ** 2 },
  { id: "sand", group: "nature", key: "patSand", ratio: 1, px: 256, size: 40, fill: 0.5, soft: 0.6, at: (x, y, f, s) => {
    const w = 0.5 + 0.5 * Math.sin(TAU * (6 * y + 1.4 * noise(x, y, 3, 3, 61) + 0.4 * noise(x, y, 7, 7, 62)));
    return clamp(0.5 + (w - 1 + f) / Math.max(s * 1.6, 0.1));
  } },
  { id: "camo", group: "nature", key: "patCamo", ratio: 1, px: 256, size: 50, fill: 0.5, soft: 0.1, at: (x, y, f, s) => clamp(0.5 + (0.65 * noise(x, y, 4, 5, 63) + 0.35 * noise(x, y, 9, 8, 64) - 0.75 + 0.5 * f) / Math.max(s * 0.4, 0.02)) },
  { id: "contour", group: "nature", key: "patContour", ratio: 1, px: 320, size: 50, fill: 0.3, soft: 0.2, at: (x, y, f, s) => {
    const h = 7 * (0.75 * noise(x, y, 3, 3, 65) + 0.25 * noise(x, y, 6, 6, 66));
    return clamp(0.5 + (f - Math.abs(mod(h, 1) - 0.5) * 2) / Math.max(s, 0.08));
  } },
  { id: "scales", group: "nature", key: "patScales", ratio: 1, px: 192, size: 8, fill: 0.9, soft: 0.2, at: (x, y, f) => {
    // üstteki sıra alttakini örter: noktayı kapsayan en öndeki pul
    for (let k = 0; k < 4; k++) {
      const row = Math.floor(y * 2) - 1 + k;
      const r = Math.hypot(wrap(x - 0.5 - mod(row, 2) * 0.5), y - (row + 1) * 0.5 + 0.5) / 0.56;
      if (r < 1 && y * 0.5 >= 0 && y - (row + 1) * 0.5 + 0.5 >= 0) return clamp(0.25 + 0.75 * r) * (r > 0.55 + 0.45 * f ? 0 : 1);
    }
    return 0;
  } },
  { id: "stone", group: "nature", key: "patStone", ratio: 1, px: 256, size: 30, fill: 0.85, soft: 0.5, at: (x, y, f, s) => clamp((cells(x, y) - (1 - f) * 0.8) / Math.max(s * 0.8, 0.05)) },
  { id: "leather", group: "nature", key: "patLeather", ratio: 1, px: 256, size: 20, fill: 0.6, soft: 0.8, at: (x, y, f, s) => {
    const n = 0.55 * noise(x, y, 14, 14, 4) + 0.3 * noise(x, y, 28, 28, 5) + 0.15 * noise(x, y, 56, 56, 6);
    return clamp(0.5 + (n - 1 + f) / Math.max(s, 0.1));
  } },
  // araç içi: deri görünümlü plastik ve kaplama dokuları
  { id: "trimDash", group: "trim", key: "patTrimDash", ratio: 1, px: 384, size: 32, fill: 0.75, soft: 0.6, depth: 0.3, at: (x, y, f, s) => hide(x, y, 14, 101, f, s) },
  { id: "trimFine", group: "trim", key: "patTrimFine", ratio: 1, px: 384, size: 20, fill: 0.8, soft: 0.7, depth: 0.2, at: (x, y, f, s) => {
    const [e, r] = pebble(x, y, 16, 16, 121, 0.7, 0.25);
    return puff(e, f, s) * (0.7 + 0.3 * r);
  } },
  { id: "trimCoarse", group: "trim", key: "patTrimCoarse", ratio: 1, px: 384, size: 45, fill: 0.88, soft: 0.5, depth: 0.45, at: (x, y, f, s) => {
    const [e, r] = pebble(x, y, 9, 9, 131, 0.75, 0.25);
    const [e2] = pebble(x, y, 22, 22, 141, 0.8, 0.3);
    return puff(e, f, s) * (0.62 + 0.13 * r + 0.25 * puff(e2, 0.85, 0.5));
  } },
  { id: "trimWrinkle", group: "trim", key: "patTrimWrinkle", ratio: 1, px: 384, size: 40, fill: 0.92, soft: 0.5, depth: 0.35, at: (x, y, f, s) => {
    const [e, r] = pebble(x, y, 7, 15, 151, 0.8, 0.45);
    const [e2] = pebble(x, y, 13, 26, 161, 0.8, 0.4);
    return puff(e, f, s) * (0.68 + 0.12 * r + 0.2 * puff(e2, 0.85, 0.5));
  } },
  { id: "trimNappa", group: "trim", key: "patTrimNappa", ratio: 1, px: 384, size: 25, fill: 0.7, soft: 0.6, depth: 0.2, at: (x, y, f, s) => {
    // neredeyse düz yüzeyde ince çizgiler ve gözenekler
    const [e] = pebble(x, y, 13, 13, 171, 0.75, 0.3);
    const [i, j] = [Math.floor(x * 26), Math.floor(y * 26)];
    const pore = Math.hypot(x * 26 - i - 0.3 - 0.4 * hash(i, j, 181), y * 26 - j - 0.3 - 0.4 * hash(i, j, 182));
    const deep = hash(i, j, 183) > 0.35 ? clamp(1 - pore / 0.24) : 0;
    return clamp(0.45 + 0.55 * puff(e, 0.5 + f / 2, s * 0.6) - 0.45 * deep);
  } },
  { id: "trimPerf", group: "trim", key: "patTrimPerf", ratio: 1, px: 384, size: 24, fill: 0.5, soft: 0.6, depth: 0.4, at: (x, y, f, s) => {
    let d = 9;
    for (const c of [0, 0.5]) d = Math.min(d, Math.hypot(wrap(x * 4 - c), wrap(y * 4 - c)));
    return (0.72 + 0.28 * hide(x, y, 14, 191, 0.8, s)) * clamp((d - 0.08 - 0.2 * f) / 0.07);
  } },
  { id: "trimQuilt", group: "trim", key: "patTrimQuilt", ratio: 1, px: 384, size: 40, fill: 0.8, soft: 0.5, depth: 1, at: (x, y, f, s) => {
    // baklava kapitone; dikiş çizgisi boyunca iplikler
    const [a, b] = [Math.abs(mod(x + y, 1) - 0.5), Math.abs(mod(x - y, 1) - 0.5)];
    const d = 0.5 - Math.max(a, b);
    const pad = clamp((d - (1 - f) * 0.12) * 2.2) ** (0.3 + 0.5 * s);
    const along = a > b ? mod((x - y) * 12, 1) : mod((x + y) * 12, 1);
    const thread = clamp(1.4 - d / 0.013) * clamp((0.36 - Math.abs(along - 0.5)) * 8) * 0.35;
    return Math.max(pad * (0.9 + 0.1 * hide(x, y, 20, 201, 0.8, 0.6)), thread);
  } },
  { id: "trimCroc", group: "trim", key: "patTrimCroc", ratio: 1, px: 384, size: 60, fill: 0.7, soft: 0.45, depth: 0.7, at: (x, y, f, s) => {
    const [e, r] = pebble(x, y, 5, 8, 211, 0.4, 0.25);
    return puff(e, f, s) * (0.8 + 0.1 * r + 0.1 * noise(x, y, 40, 40, 221));
  } },
  { id: "trimOstrich", group: "trim", key: "patTrimOstrich", ratio: 1, px: 384, size: 45, fill: 0.6, soft: 0.6, depth: 0.6, at: (x, y, f, s) => {
    const [i, j] = [Math.floor(x * 6), Math.floor(y * 6)];
    let h = 0;
    for (let q = j - 1; q <= j + 1; q++)
      for (let p = i - 1; p <= i + 1; p++) {
        const [a, b, c] = [231, 232, 233].map((k) => hash(mod(p, 6), mod(q, 6), k));
        const r = Math.hypot(p + 0.2 + 0.6 * a - x * 6, q + 0.2 + 0.6 * b - y * 6) / ((0.18 + 0.2 * f) * (0.75 + 0.25 * c));
        // tepesinde tüy çukuru olan kabarcık
        if (r < 1) h = Math.max(h, (1 - r * r) ** (0.5 + s) - 0.35 * clamp(1 - r / 0.3));
      }
    return clamp(0.2 * hide(x, y, 18, 241, 0.75, 0.6) + 0.8 * h);
  } },
  { id: "trimStipple", group: "trim", key: "patTrimStipple", ratio: 1, px: 384, size: 20, fill: 0.85, soft: 0.8, depth: 0.2, at: (x, y, f, s) => {
    // erozyonla dokulanmış kalıp yüzeyi: boyu rastgele ince kum taneleri
    const [e, r] = pebble(x, y, 30, 30, 251, 0.95, 0.3);
    return puff(e, f, s) * (0.25 + 0.75 * r);
  } },
  { id: "trimRough", group: "trim", key: "patTrimRough", ratio: 1, px: 384, size: 25, fill: 0.85, soft: 0.8, depth: 0.5, at: (x, y, f, s) => {
    const [e, r] = pebble(x, y, 13, 13, 261, 0.95, 0.3);
    const [e2, r2] = pebble(x, y, 29, 29, 265, 0.95, 0.3);
    return 0.75 * puff(e, f, s) * (0.3 + 0.7 * r) + 0.25 * puff(e2, f, s) * r2;
  } },
  { id: "trimTech", group: "trim", key: "patTrimTech", ratio: 1, px: 256, size: 8, fill: 0.8, soft: 0.4, depth: 0.4, at: (x, y, f, s) => {
    // sırt sırta eğimli küçük baklavalar: yeni araçlardaki teknik doku
    const [a, b] = [Math.floor(x * 2 + y * 2), Math.floor(x * 2 - y * 2)];
    const [u, v] = [mod(x * 2 + y * 2, 1), mod(x * 2 - y * 2, 1)];
    const edge = Math.min(u, 1 - u, v, 1 - v);
    return clamp((edge - (1 - f) * 0.25) / (0.03 + 0.12 * s)) * (0.35 + 0.65 * (mod(a + b, 2) ? u : 1 - v));
  } },
];

export function drawPreset(p: Preset, fill: number, soft: number, px = p.px): Tile {
  const [width, height] = [px, Math.max(1, Math.round(px * p.ratio))];
  const data = new Uint8Array(width * height);
  grid = [width, height];
  for (let j = 0; j < height; j++) for (let i = 0; i < width; i++) data[j * width + i] = Math.round(255 * clamp(p.at((i + 0.5) / width, 1 - (j + 0.5) / height, fill, soft)));
  return { width, height, data };
}

export const inverted = (t: Tile): Tile => ({ ...t, data: t.data.map((x) => 255 - x) });

/** Kutu bulanıklığı (iki geçiş, dikişsiz); `r` karo enine oran */
export function blurred({ width, height, data }: Tile, r: number): Tile {
  const n = Math.round(r * width);
  if (n < 1) return { width, height, data };
  let src: ArrayLike<number> = data;
  for (let pass = 0; pass < 4; pass++) {
    const out = new Float32Array(width * height);
    const row = pass % 2 === 0;
    const [len, lines, step, next] = row ? [width, height, 1, width] : [height, width, width, 1];
    for (let l = 0; l < lines; l++) {
      let sum = 0;
      for (let k = -n; k <= n; k++) sum += src[l * next + mod(k, len) * step];
      for (let i = 0; i < len; i++) {
        out[l * next + i * step] = sum / (2 * n + 1);
        sum += src[l * next + mod(i + n + 1, len) * step] - src[l * next + mod(i - n, len) * step];
      }
    }
    src = out;
  }
  return { width, height, data: Uint8Array.from(src, Math.round) };
}

/** Karonun küçük resmi */
export function thumb(t: Tile): string {
  const c = document.createElement("canvas");
  [c.width, c.height] = [t.width, t.height];
  const g = c.getContext("2d")!;
  const im = g.createImageData(t.width, t.height);
  t.data.forEach((v, i) => im.data.set([40 + v * 0.75, 44 + v * 0.75, 50 + v * 0.75, 255], i * 4));
  g.putImageData(im, 0, 0);
  return c.toDataURL();
}

// ---------------------------------------------------------------- kullanıcının SVG'leri

export interface UserSvg {
  name: string;
  /** SVG metni; oturumlar arasında saklanır */
  svg: string;
}

const KEY = "patternSvgs";
export const MAX_SVG = 400_000;

export function savedSvgs(): UserSvg[] {
  try {
    const x = JSON.parse(localStorage.getItem(KEY) ?? "[]");
    return Array.isArray(x) ? x.filter((s) => typeof s?.name === "string" && typeof s?.svg === "string") : [];
  } catch {
    return [];
  }
}

/** Kalıcı saklar; yer kalmadıysa false (yalnız bu oturumda kullanılır) */
export function saveSvgs(list: UserSvg[]): boolean {
  try {
    localStorage.setItem(KEY, JSON.stringify(list));
    return true;
  } catch {
    return false;
  }
}

/** SVG'yi karoya çizer (`side`: uzun kenarı, `flat`: beyaz dışındaki her renk eşit yüksek): koyu yer yüksek, saydam ve beyaz yer alçaktır. Resim olarak yüklendiği için içindeki betik çalışmaz. */
export async function drawSvg(svg: string, { px: side = 384, flat = false } = {}): Promise<Tile> {
  const doc = new DOMParser().parseFromString(svg, "image/svg+xml");
  const root = doc.documentElement;
  if (root.nodeName !== "svg" || doc.querySelector("parsererror")) throw new Error("svg");
  const box = (root.getAttribute("viewBox") ?? "").split(/[\s,]+/).map(Number);
  const len = (a: string) => (root.getAttribute(a)?.includes("%") ? NaN : parseFloat(root.getAttribute(a) ?? ""));
  const [w, h] = [len("width") || box[2] || 100, len("height") || box[3] || 100];
  if (box.length !== 4) root.setAttribute("viewBox", `0 0 ${w} ${h}`);
  const k = side / Math.max(w, h);
  const [width, height] = [Math.max(8, Math.round(w * k)), Math.max(8, Math.round(h * k))];
  root.setAttribute("width", `${width}`);
  root.setAttribute("height", `${height}`);
  root.setAttribute("preserveAspectRatio", "none");
  const img = new Image();
  img.src = `data:image/svg+xml;charset=utf-8,${encodeURIComponent(new XMLSerializer().serializeToString(doc))}`;
  await img.decode();
  const c = document.createElement("canvas");
  [c.width, c.height] = [width, height];
  const g = c.getContext("2d", { willReadFrequently: true })!;
  g.drawImage(img, 0, 0, width, height);
  const px = g.getImageData(0, 0, width, height).data;
  const dark = new Float32Array(width * height);
  let max = 0;
  for (let i = 0; i < dark.length; i++) {
    const lum = (0.3 * px[i * 4] + 0.59 * px[i * 4 + 1] + 0.11 * px[i * 4 + 2]) / 255;
    dark[i] = (px[i * 4 + 3] / 255) * (flat ? clamp((0.97 - lum) / 0.1) : 1 - lum);
    max = Math.max(max, dark[i]);
  }
  // saydam zeminde beyaz çizim: biçimi saydamlık verir
  const data = Uint8Array.from(dark, (d, i) => (max > 0.1 ? (d / max) * 255 : px[i * 4 + 3]));
  if (!data.some((x) => x > 25)) throw new Error("empty");
  return { width, height, data };
}
