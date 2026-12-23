import { useState } from "react";
import type { Centre } from "./api";

/** "in": açıklığın içine tıklamak yeter; "near": yalnız merkezin yakınında */
export type CentreMode = "in" | "near";

let on = localStorage.getItem("centre") !== "0";
/** "Merkeze otur" seçeneği: yer seçen bütün araçlarda ortaktır */
export function useCentre(): [boolean, (v: boolean) => void] {
  const [value, set] = useState(on);
  return [
    value,
    (v) => {
      on = v;
      localStorage.setItem("centre", v ? "1" : "0");
      set(v);
    },
  ];
}

type P = ArrayLike<number>;
const dot = (a: P, b: P) => a[0] * b[0] + a[1] * b[1] + a[2] * b[2];

/** Çizginin düzlemindeki nokta içeride mi */
export function inside(p: P, line: P[], normal: P): boolean {
  // düzlemin en az yattığı iki eksen
  const n = [0, 1, 2].map((k) => Math.abs(normal[k]));
  const k = n.indexOf(Math.max(...n));
  const [x, y] = [(k + 1) % 3, (k + 2) % 3];
  let odd = false;
  for (let i = 0, j = line.length - 1; i < line.length; j = i++) {
    const [a, b] = [line[i], line[j]];
    if (a[y] > p[y] !== b[y] > p[y] && p[x] < ((b[x] - a[x]) * (p[y] - a[y])) / (b[y] - a[y]) + a[x]) odd = !odd;
  }
  return odd;
}

/**
 * Işının gösterdiği merkez. `hit`: ışının modele değdiği uzaklık (yoksa sonsuz), `px`: merkezin fareye ekran uzaklığı.
 * Derin açıklıkta (delik) içine tıklamak yeter; sığ cepte ve dolu yüzde fare merkeze yaklaşmalıdır
 */
export function centreUnder(list: Centre[], from: P, dir: P, hit: number, px: (at: P) => number, mode: CentreMode, eps: number): Centre | null {
  let best: Centre | null = null;
  let rank = Infinity;
  for (const c of list) {
    const down = dot(c.normal, dir);
    if (down > -0.02) continue;
    const t = (dot(c.normal, c.at) - dot(c.normal, from)) / down;
    // önünde başka yüzey var
    if (t <= 0 || hit < t - eps) continue;
    if (!c.open) {
      if (Math.abs(hit - t) > eps || (best && best.open)) continue;
      const d = px(c.at);
      if (d < 12 && d < rank) [best, rank] = [c, d];
      continue;
    }
    const near = px(c.at) < 14;
    if (!near) {
      const deep = c.depth === null || c.depth > 0.5 * Math.min(...c.size);
      if (!(mode === "in" ? deep : hit === Infinity) || !inside([0, 1, 2].map((k) => from[k] + dir[k] * t), c.outline, c.normal)) continue;
    }
    if (!best || !best.open || t < rank) [best, rank] = [c, t];
  }
  return best;
}
