/** ISO metrik normal diş: ölçü → adım (mm) */
export const THREADS: [number, number][] = [[2, 0.4], [2.5, 0.45], [3, 0.5], [4, 0.7], [5, 0.8], [6, 1], [8, 1.25], [10, 1.5], [12, 1.75], [14, 2], [16, 2], [18, 2.5], [20, 2.5], [22, 2.5], [24, 3], [27, 3], [30, 3.5]];
/** Özel çapa önerilen adım: en yakın ölçününki */
export const pitchFor = (d: number) => {
  const near = THREADS.reduce((a, b) => (Math.abs(b[0] - d) < Math.abs(a[0] - d) ? b : a));
  // listenin dışında çapla orantılı
  const p = d < 2 ? d * 0.2 : d > 33 ? Math.min(6, Math.round(d * 0.22) / 2) : near[1];
  return +Math.max(0.2, Math.min(p, d * 0.4)).toFixed(2);
};
/** diş dibi: deliğin dişsiz çapı */
export const coreOf = (d: number, pitch: number) => d - 1.0825 * pitch;
/** diş açılırken baskı payı (mm) */
export const THREAD_GAP = 0.3;
