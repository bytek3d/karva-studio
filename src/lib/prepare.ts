import type { MeshBuffers } from "./api";
import type { Bvh, Prepared } from "./prep";

/** Kırışık normal hesabı bu sayıdan çok üçgende atlanır (bellek) */
export const CREASE_LIMIT = 4_000_000;

let worker: Worker | null = null;
let last = 0;
let pending: { b: MeshBuffers; done: () => void } | null = null;

const stop = () => {
  worker?.terminate();
  worker = null;
  pending?.done();
  pending = null;
};

/**
 * Yeni ağın görüntü verisini arka planda hazırlar; arayüz donmaz. Işın ağacı sonradan gelir, gelene kadar düz arama
 * kullanılır. Arka plan açılamazsa sahne aynı işi kendisi yapar.
 */
export function prepare(b: MeshBuffers): Promise<void> {
  // öncekinin sonucu artık gerekmez
  if (pending) stop();
  const id = ++last;
  return new Promise((ok) => {
    try {
      worker ??= new Worker(new URL("./prep.worker.ts", import.meta.url), { type: "module" });
    } catch {
      return ok();
    }
    pending = { b, done: ok };
    worker.onmessage = ({ data }: MessageEvent<{ id: number; view?: Prepared | null; bvh?: Bvh }>) => {
      if (data.id !== id) return;
      if (data.bvh) {
        b.bvh = data.bvh;
        pending = null;
      } else {
        b.view = data.view ?? undefined;
        ok();
      }
    };
    worker.onerror = stop;
    worker.postMessage({ id, P: b.positions, I: b.indices, colors: b.colors, faceColors: b.faceColors, crease: b.indices.length / 3 <= CREASE_LIMIT });
  });
}
