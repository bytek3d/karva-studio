import { buildBvh, cornerColors, creased, smoothNormals } from "./prep";

/** Önce görüntü (hemen gerekir), sonra ışın ağacı */
export interface PrepJob {
  id: number;
  P: Float32Array;
  I: Uint32Array;
  colors: Uint8Array | null;
  faceColors: boolean;
  /** kırışık normal hesaplansın mı */
  crease: boolean;
}

const post = (m: unknown, t: ArrayBufferLike[]) => (self as unknown as { postMessage(m: unknown, t: ArrayBufferLike[]): void }).postMessage(m, t);

self.onmessage = (e: MessageEvent<PrepJob>) => {
  const { id, P, I, colors, faceColors, crease } = e.data;
  if (crease) {
    const g = creased(P, I, Math.cos(Math.PI / 6));
    const color = colors && cornerColors(I, colors, faceColors);
    post({ id, view: { ...g, color } }, [g.position.buffer, g.normal.buffer, ...(color ? [color.buffer] : [])]);
  } else {
    const normal = smoothNormals(P, I);
    post({ id, view: { position: null, normal, color: null } }, [normal.buffer]);
  }
  const b = buildBvh(P, I);
  post({ id, bvh: b }, [b.order.buffer, b.box.buffer]);
};
