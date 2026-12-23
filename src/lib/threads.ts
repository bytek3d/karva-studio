/** ISO metrik normal diş: ölçü → adım (mm) */
export const THREADS: [number, number][] = [[2, 0.4], [2.5, 0.45], [3, 0.5], [4, 0.7], [5, 0.8], [6, 1], [8, 1.25], [10, 1.5], [12, 1.75], [14, 2], [16, 2], [18, 2.5], [20, 2.5], [22, 2.5], [24, 3], [27, 3], [30, 3.5]];
/** Özel çapa önerilen adım: en yakın ölçününki */
export const pitchFor = (d: number) => {
  const near = THREADS.reduce((a, b) => (Math.abs(b[0] - d) < Math.abs(a[0] - d) ? b : a));
  // listenin dışında çapla orantılı
  const p = d < 2 ? d * 0.2 : d > 33 ? Math.min(6, Math.round(d * 0.22) / 2) : near[1];
  return +Math.max(0.2, Math.min(p, d * 0.4)).toFixed(2);
};
/** Diş kesiti: 60° (metrik, UNC, UNF), 55° (boru, Whitworth), 30° (trapez) */
export type Form = "iso" | "pipe" | "trapezoid";
export type Thread = { pitch: number; gap: number; form?: Form };
/** iki yanda diş derinliği / adım; çekirdekteki `Form::shape` ile aynı */
const DEEP: Record<Form, number> = { iso: 1.0825, pipe: 1.2807, trapezoid: 1 };
/** diş dibi: deliğin dişsiz çapı */
export const coreOf = (d: number, pitch: number, form: Form = "iso") => d - DEEP[form] * pitch;

export type Size = { name: string; d: number; pitch: number };
export type StandardId = "metric" | "metricFine" | "unc" | "unf" | "bsw" | "pipe" | "trapezoid";
const metric = (l: [number, number][]) => l.map(([d, pitch]): Size => ({ name: `M${d}×${pitch}`, d, pitch }));
/** [ad, çap mm, inçteki diş] */
const inch = (l: [string, number, number][], name: (n: string, tpi: number) => string) => l.map(([n, d, tpi]): Size => ({ name: name(n, tpi), d, pitch: +(25.4 / tpi).toFixed(4) }));
const dash = (n: string, tpi: number) => `${n}-${tpi}`;
export const STANDARDS: { id: StandardId; form: Form; sizes: Size[] }[] = [
  { id: "metric", form: "iso", sizes: metric(THREADS) },
  { id: "metricFine", form: "iso", sizes: metric([[4, 0.5], [5, 0.5], [6, 0.75], [8, 1], [10, 1], [10, 1.25], [12, 1.25], [12, 1.5], [14, 1.5], [16, 1.5], [18, 1.5], [20, 1.5], [22, 1.5], [24, 2], [27, 2], [30, 2]]) },
  { id: "unc", form: "iso", sizes: inch([["#4", 2.845, 40], ["#6", 3.505, 32], ["#8", 4.166, 32], ["#10", 4.826, 24], ["1/4", 6.35, 20], ["5/16", 7.938, 18], ["3/8", 9.525, 16], ["7/16", 11.113, 14], ["1/2", 12.7, 13], ["9/16", 14.288, 12], ["5/8", 15.875, 11], ["3/4", 19.05, 10], ["7/8", 22.225, 9], ["1", 25.4, 8]], dash) },
  { id: "unf", form: "iso", sizes: inch([["#4", 2.845, 48], ["#6", 3.505, 40], ["#8", 4.166, 36], ["#10", 4.826, 32], ["1/4", 6.35, 28], ["5/16", 7.938, 24], ["3/8", 9.525, 24], ["7/16", 11.113, 20], ["1/2", 12.7, 20], ["9/16", 14.288, 18], ["5/8", 15.875, 18], ["3/4", 19.05, 16], ["7/8", 22.225, 14], ["1", 25.4, 12]], dash) },
  { id: "bsw", form: "pipe", sizes: inch([["1/8", 3.175, 40], ["3/16", 4.763, 24], ["1/4", 6.35, 20], ["5/16", 7.938, 18], ["3/8", 9.525, 16], ["7/16", 11.113, 14], ["1/2", 12.7, 12], ["5/8", 15.875, 11], ["3/4", 19.05, 10], ["7/8", 22.225, 9], ["1", 25.4, 8]], dash) },
  { id: "pipe", form: "pipe", sizes: inch([["1/8", 9.728, 28], ["1/4", 13.157, 19], ["3/8", 16.662, 19], ["1/2", 20.955, 14], ["5/8", 22.911, 14], ["3/4", 26.441, 14], ["1", 33.249, 11], ["1 1/4", 41.91, 11], ["1 1/2", 47.803, 11], ["2", 59.614, 11]], (n) => `G ${n}`) },
  { id: "trapezoid", form: "trapezoid", sizes: ([[8, 1.5], [8, 2], [10, 2], [12, 3], [14, 3], [16, 4], [18, 4], [20, 4], [22, 5], [24, 5], [26, 5], [28, 5], [30, 6], [32, 6], [36, 6], [40, 7]] as [number, number][]).map(([d, pitch]) => ({ name: `Tr ${d}×${pitch}`, d, pitch })) },
];
export type Choice = { standard: StandardId | null; form: Form; d: number; pitch: number };
const close = (a: number, b: number) => Math.abs(a - b) < 0.002;
/** Ölçülerin listedeki karşılığı; yoksa null */
export const listedAs = (d: number, pitch: number, form: Form = "iso"): StandardId | null =>
  STANDARDS.find((x) => x.form === form && x.sizes.some((s) => close(s.d, d) && close(s.pitch, pitch)))?.id ?? null;
/** Bir standartta yere en uygun ölçü: milde en yakın çap, delikte dişi tam çıkan en küçük */
export function sizeIn(id: StandardId, d: number, hole = false): Choice {
  const { form, sizes } = STANDARDS.find((x) => x.id === id)!;
  const near = sizes.reduce((a, b) => (Math.abs(b.d - d) < Math.abs(a.d - d) - 1e-6 ? b : a));
  const s = (hole && sizes.find((x) => coreOf(x.d + THREAD_GAP, x.pitch, form) >= d - 0.1)) || (hole ? sizes[sizes.length - 1] : near);
  return { standard: id, form, d: s.d, pitch: s.pitch };
}
/** Tıklanan yere önerilen vida. Mil bir standardın çapına tam uyuyorsa o, yoksa yakın M ölçüsü, o da yoksa kendi çapı */
export function screwFor(d: number, hole: boolean): Choice {
  const own = (x: number): Choice => ({ standard: null, form: "iso", d: x, pitch: pitchFor(x) });
  if (hole) return coreOf(30 + THREAD_GAP, 3.5) >= d - 0.1 ? sizeIn("metric", d, true) : own(Math.min(200, Math.ceil(d * 1.12)));
  const exact = STANDARDS.find((x) => x.sizes.some((s) => Math.abs(s.d - d) < 0.03));
  if (exact) return sizeIn(exact.id, d);
  const near = sizeIn("metric", d);
  return Math.abs(near.d - d) < 0.5 ? near : own(Math.min(200, Math.max(1, +d.toFixed(1))));
}
/** Yazılan ölçüyü listede bulur: "M10", "M10x1", "1/4-20", "G 1/2", "Tr 20x4" */
export function namedSize(text: string, id?: StandardId): Choice | null {
  const flat = (x: string) => x.toLowerCase().replace(/\s*[x×*]\s*/g, "x").replace(/["”″]/g, "").replace(/unc|unf|bsw/g, "").replace(/\s+/g, id ? "" : " ").trim().replace(/^(m|g|tr) /, "$1");
  const bare = (x: string) => (id ? flat(x).replace(/^(m|g|tr)/, "") : flat(x));
  const want = bare(text);
  const hint = id ?? (/unf/i.test(text) ? "unf" : /unc/i.test(text) ? "unc" : /bsw/i.test(text) ? "bsw" : undefined);
  const list = STANDARDS.filter((x) => !hint || x.id === hint);
  for (const same of [(n: string) => n === want, (n: string) => n.split(/[x-]/)[0] === want])
    for (const { id, form, sizes } of list) {
      const s = sizes.find((x) => same(bare(x.name)));
      if (s) return { standard: id, form, d: s.d, pitch: s.pitch };
    }
  return null;
}
/** hazır geçme payları (mm) */
export const FITS = { tight: 0.15, normal: 0.3, loose: 0.5 };
/** Diş açılırken baskı payı (mm): delikte çapa eklenir, milde çaptan düşülür */
export const THREAD_GAP = 0.3;
