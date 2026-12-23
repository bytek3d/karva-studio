import type { EditOp } from "./api";

/** Katmana dönüşen işlemin ayarları: çift tıklayınca araç bunlarla açılır, proje dosyasına da yazılır */
interface Memo {
  tool: string;
  op?: EditOp;
  /** işlemden okunamayan panel durumu (yüzey deseni) */
  data?: unknown;
}

const TOOLS: Partial<Record<EditOp["op"], string>> = {
  smooth: "smooth",
  sharpen: "sharpen",
  decimate: "decimate",
  hollow: "hollow",
  remesh: "remesh",
  solidify: "solidify",
  thicken: "thicken",
  reconstruct: "reconstruct",
  deform: "deform",
  scale: "scale",
  mirror: "mirror",
  drill: "drill",
  resizeRound: "resizeRound",
  setDistance: "resizeRound",
  screwThread: "thread",
  pushPull: "pushPull",
  duplicate: "duplicate",
  repair: "repair",
  cut: "cut",
  splitPlate: "splitPlate",
  fillColor: "fillColor",
  removeSmallShells: "removeShells",
  texture: "texture",
  autoOrient: "autoOrient",
  support: "support",
};
export const toolOf = (op: EditOp) => TOOLS[op.op];

const memos = new Map<number, Memo>();
let current: Memo | null = null;
let opened = 0;
let extra: unknown;

/** Panel, işlemi göndermeden önce kendi durumunu bırakır */
export const attach = (data: unknown) => (extra = data);

/** Uygulanan işlemi katmanına bağlar; yeniden açılamayan işlemde eski kayıt silinir (geri alınca numara yeniden kullanılır) */
export function remember(layer: number, op: EditOp) {
  const tool = toolOf(op);
  if (!tool) return void memos.delete(layer);
  memos.set(layer, op.op === "texture" ? { tool, data: extra } : { tool, op });
}
export const canEdit = (layer: number) => memos.has(layer);

/** Panel bu katmanın ayarlarıyla açılır. Dönen: açılacak araç */
export function resume(layer: number): string | null {
  current = memos.get(layer) ?? null;
  opened++;
  return current?.tool ?? null;
}
export const endMemo = () => (current = null);
/** Panel anahtarı: katman açılınca panel baştan kurulur */
export const memoKey = () => opened;

/** Düzenlenen katmanın işlemi; başka bir araçsa null */
export function resumedOp<K extends EditOp["op"]>(op: K): (EditOp & { op: K }) | null {
  return current?.op?.op === op ? (current.op as EditOp & { op: K }) : null;
}
export const resumedData = <T>(tool: string) => (current?.tool === tool ? (current.data as T | undefined) ?? null : null);

export const dumpMemos = () => Object.fromEntries(memos);
export function loadMemos(x: unknown) {
  memos.clear();
  endMemo();
  for (const [k, v] of Object.entries((x ?? {}) as Record<string, Memo>)) if (v?.tool) memos.set(+k, v);
}
