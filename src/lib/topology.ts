import * as THREE from "three";

export interface HoleLoop {
  /** ikişer köşe numarası */
  edges: number[];
}

/** Üçgen ağın komşulukları ve yüz seçimleri. Büyük ağlarda hızlı olsun diye düz dizilerle çalışır. */
export class Topology {
  /** yüz komşuları (yüz başına 3; yoksa -1) */
  readonly nb: Int32Array;
  private a = new THREE.Vector3();
  private b = new THREE.Vector3();
  private tri = new THREE.Triangle();

  constructor(
    readonly P: Float32Array,
    readonly I: Uint32Array
  ) {
    // küçük numaralı köşeye göre bağlı liste: aynı kenar ikinci kez görülünce iki yüz komşudur
    const n = (this.nb = new Int32Array(I.length).fill(-1));
    const head = new Int32Array(P.length / 3).fill(-1);
    const next = new Int32Array(I.length);
    for (let k = 0; k < I.length; k++) {
      const a = I[k];
      const b = I[k % 3 === 2 ? k - 2 : k + 1];
      const [lo, hi] = a < b ? [a, b] : [b, a];
      let o = head[lo];
      while (o >= 0) {
        const c = I[o];
        const d = I[o % 3 === 2 ? o - 2 : o + 1];
        if ((c < d ? d : c) === hi) break;
        o = next[o];
      }
      if (o >= 0) {
        n[k] = Math.floor(o / 3);
        n[o] = Math.floor(k / 3);
      } else {
        next[k] = head[lo];
        head[lo] = k;
      }
    }
  }

  get faces() {
    return this.I.length / 3;
  }

  normal(f: number, out: THREE.Vector3) {
    const { P, I } = this;
    const [a, c, d] = [I[f * 3] * 3, I[f * 3 + 1] * 3, I[f * 3 + 2] * 3];
    const ux = P[c] - P[a], uy = P[c + 1] - P[a + 1], uz = P[c + 2] - P[a + 2];
    const vx = P[d] - P[a], vy = P[d + 1] - P[a + 1], vz = P[d + 2] - P[a + 2];
    return out.set(uy * vz - uz * vy, uz * vx - ux * vz, ux * vy - uy * vx).normalize();
  }

  /** Yüzün ortası */
  middle(f: number): THREE.Vector3 {
    const { P, I } = this;
    const out = new THREE.Vector3();
    for (let k = 0; k < 3; k++) for (let j = 0; j < 3; j++) out.setComponent(j, out.getComponent(j) + P[I[f * 3 + k] * 3 + j] / 3);
    return out;
  }

  /** Yüz `p` noktasına `r`den yakın mı */
  private near(f: number, p: THREE.Vector3, r: number): boolean {
    const { P, I, tri } = this;
    tri.a.fromArray(P, I[f * 3] * 3);
    tri.b.fromArray(P, I[f * 3 + 1] * 3);
    tri.c.fromArray(P, I[f * 3 + 2] * 3);
    return tri.closestPointToPoint(p, this.a).distanceToSquared(p) <= r * r;
  }

  /** Yüzeyde `face`e bağlı, `p`ye `r`den yakın yüzler (ince duvarın arka yüzü girmez) */
  blob(face: number, p: THREE.Vector3, r: number): Set<number> {
    const out = new Set([face]);
    const stack = [face];
    while (stack.length) {
      const f = stack.pop()!;
      for (let k = 0; k < 3; k++) {
        const g = this.nb[f * 3 + k];
        if (g >= 0 && !out.has(g) && this.near(g, p, r)) {
          out.add(g);
          stack.push(g);
        }
      }
    }
    return out;
  }

  /** Komşularından biriyle `cos` eşiğinden keskin kırılan yüz */
  private sharp(f: number, cos: number): boolean {
    this.normal(f, this.a);
    for (let k = 0; k < 3; k++) {
      const g = this.nb[f * 3 + k];
      if (g >= 0 && this.normal(g, this.b).dot(this.a) < cos) return true;
    }
    return false;
  }

  /**
   * Tıklanan yerdeki kırışık öbek ve çevresinden iki halka. Öbek `r` dışına taşsa da bütün alınır; uzayıp gidiyorsa
   * (modelin gerçek kenarı) `r` içinde kalınır. Kırışık yoksa yarıçapın yarısı.
   */
  defect(face: number, p: THREE.Vector3, r: number): Set<number> {
    const wide = this.creased(face, p, r, 3 * r);
    if (!wide) return this.blob(face, p, r / 2);
    for (const f of wide) if (!this.near(f, p, 2.6 * r)) return this.grow(this.creased(face, p, r, r)!, 2);
    return this.grow(wide, 2);
  }

  private creased(face: number, p: THREE.Vector3, r: number, limit: number): Set<number> | null {
    const area = this.blob(face, p, limit);
    const cos = Math.cos(THREE.MathUtils.degToRad(25));
    const bad = new Set<number>();
    for (const f of area) if (this.sharp(f, cos)) bad.add(f);
    const start = [...this.blob(face, p, r * 0.5)].filter((f) => bad.has(f));
    if (!start.length) return null;
    // tek düz yüz atlanabilir: yıldız biçimli kırışıkta aralarda düz üçgenler kalır
    const out = new Set(start);
    const stack = start;
    while (stack.length) {
      const f = stack.pop()!;
      for (let k = 0; k < 3; k++) {
        const g = this.nb[f * 3 + k];
        if (g < 0 || out.has(g) || !area.has(g)) continue;
        if (bad.has(g) || bad.has(f)) {
          out.add(g);
          if (bad.has(g)) stack.push(g);
        }
      }
    }
    return out;
  }

  grow(s: Set<number>, rings = 1): Set<number> {
    let out = new Set(s);
    for (let i = 0; i < rings; i++) {
      const next = new Set(out);
      for (const f of out) for (let k = 0; k < 3; k++) if (this.nb[f * 3 + k] >= 0) next.add(this.nb[f * 3 + k]);
      out = next;
    }
    return out;
  }

  shrink(s: Set<number>): Set<number> {
    const out = new Set<number>();
    for (const f of s) if ([0, 1, 2].every((k) => this.nb[f * 3 + k] < 0 || s.has(this.nb[f * 3 + k]))) out.add(f);
    return out;
  }

  invert(s: Set<number>): Set<number> {
    const out = new Set<number>();
    for (let f = 0; f < this.faces; f++) if (!s.has(f)) out.add(f);
    return out;
  }

  /** Açık kenarlar, birbirine değen öbekler halinde */
  holes(): HoleLoop[] {
    const { I, nb } = this;
    const at = new Map<number, number>();
    const parent: number[] = [];
    const find = (x: number) => {
      while (parent[x] !== x) x = parent[x] = parent[parent[x]];
      return x;
    };
    const edges: number[] = [];
    for (let k = 0; k < I.length; k++) {
      if (nb[k] >= 0) continue;
      const [a, b] = [I[k], I[k % 3 === 2 ? k - 2 : k + 1]];
      for (const v of [a, b]) {
        if (!at.has(v)) {
          at.set(v, parent.length);
          parent.push(parent.length);
        }
      }
      parent[find(at.get(a)!)] = find(at.get(b)!);
      edges.push(a, b);
    }
    const out = new Map<number, HoleLoop>();
    for (let i = 0; i < edges.length; i += 2) {
      const r = find(at.get(edges[i])!);
      const h = out.get(r);
      if (h) h.edges.push(edges[i], edges[i + 1]);
      else out.set(r, { edges: [edges[i], edges[i + 1]] });
    }
    return [...out.values()];
  }
}

/** Yüz kümesi → [ilk, adet] çiftleri: büyük seçim arka uca kısa gider */
export function toRanges(faces: Iterable<number>): [number, number][] {
  const s = Uint32Array.from(faces).sort();
  const out: [number, number][] = [];
  for (const f of s) {
    const l = out[out.length - 1];
    if (l && l[0] + l[1] === f) l[1]++;
    else out.push([f, 1]);
  }
  return out;
}
