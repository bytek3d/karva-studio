import type { Font, Glyph, PathCommand } from "three/examples/jsm/libs/opentype.module.js";
import { fontRead, type GlyphLines } from "./api";

const cache = new Map<string, Promise<Font>>();

/** Kurulu yazı tipini okur; opentype.js ilk kullanımda yüklenir */
export function loadFont(name: string): Promise<Font> {
  let f = cache.get(name);
  if (!f) {
    f = Promise.all([import("three/examples/jsm/libs/opentype.module.js"), fontRead(name)]).then(([o, data]) => o.parse(data));
    // okunamayan yazı tipi yeniden denenebilsin
    f.catch(() => cache.delete(name));
    cache.set(name, f);
  }
  return f;
}

type P = [number, number];

/** Harf çizgisi → çokgenler; eğriler `n` parçaya bölünür. Yazı tipinde y aşağı bakar, burada çevrilir */
function flatten(cmds: PathCommand[], n: number): P[][] {
  const out: P[][] = [];
  let cur: P[] = [];
  let [px, py] = [0, 0];
  const end = () => {
    if (cur.length > 2) out.push(cur);
    cur = [];
  };
  for (const c of cmds) {
    if (c.type === "Z") {
      end();
      continue;
    }
    if (c.type === "M") end();
    if (c.type === "C" || c.type === "Q") {
      for (let i = 1; i < n; i++) {
        const t = i / n;
        const s = 1 - t;
        const mix = (a: number, b: number, c2: number, d: number) =>
          c.type === "C" ? s * s * s * a + 3 * s * s * t * b + 3 * s * t * t * c2 + t * t * t * d : s * s * a + 2 * s * t * b + t * t * d;
        cur.push([mix(px, c.x1, c.x2, c.x), -mix(py, c.y1, c.y2, c.y)]);
      }
    }
    cur.push([c.x, -c.y]);
    [px, py] = [c.x, c.y];
  }
  end();
  return out;
}

export interface TextStyle {
  /** büyük harf yüksekliği (mm) */
  size: number;
  /** harfler arasına eklenen boşluk (mm) */
  spacing: number;
}

/** Yazıyı dizer: satırlar ortalı, bütünün ortası (0, 0). `missing`: yazı tipinde olmayan harfler */
export function layout(font: Font, text: string, { size, spacing }: TextStyle): { glyphs: GlyphLines[]; missing: string } {
  const cap = font.charToGlyph("H").index ? font.charToGlyph("H").getBoundingBox() : null;
  // yazı tipi birimi → mm
  const unit = size / (cap && cap.y2 > cap.y1 ? cap.y2 - cap.y1 : font.unitsPerEm * 0.7);
  const em = unit * font.unitsPerEm;
  const line = Math.max((font.ascender - font.descender) * unit, size * 1.3);
  const missing = new Set<string>();
  const glyphs: GlyphLines[] = [];
  text.split("\n").forEach((row, r) => {
    let x = 0;
    let prev: Glyph | null = null;
    const items: { g: Glyph; x: number }[] = [];
    for (const ch of row) {
      const g = font.charToGlyph(ch);
      if (!g.index) {
        missing.add(ch);
        continue;
      }
      if (prev) {
        x += spacing;
        try {
          // opentype.js yeni aralık tablosunu her yazı tipinde bulamaz: eski tabloya da bakılır
          x += (font.getKerningValue(prev, g) || font.kerningPairs[`${prev.index},${g.index}`] || 0) * unit;
        } catch {
          // bazı yazı tiplerinin aralık tablosu desteklenmiyor: normal aralık kalır
        }
      }
      items.push({ g, x });
      x += (g.advanceWidth ?? 0) * unit;
      prev = g;
    }
    for (const it of items) {
      const c = flatten(it.g.getPath(it.x - x / 2, r * line, em).commands, 8);
      if (c.length) glyphs.push(c);
    }
  });
  let [lo, hi]: [P, P] = [[Infinity, Infinity], [-Infinity, -Infinity]];
  for (const g of glyphs) for (const c of g) for (const [x, y] of c) [lo, hi] = [[Math.min(lo[0], x), Math.min(lo[1], y)], [Math.max(hi[0], x), Math.max(hi[1], y)]];
  const [cx, cy] = [(lo[0] + hi[0]) / 2, (lo[1] + hi[1]) / 2];
  return { glyphs: glyphs.map((g) => g.map((c) => c.map(([x, y]): P => [x - cx, y - cy]))), missing: [...missing].join("") };
}
