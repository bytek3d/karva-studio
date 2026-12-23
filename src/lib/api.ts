import type { Thread } from "./threads";
import type { Bvh, Prepared } from "./prep";
import type { Grip } from "./clay";
import { prepare } from "./prepare";
import { invoke as call, type InvokeArgs } from "@tauri-apps/api/core";
import { errorText } from "./errors";

/** Komut çağrısı; hata metni arayüz dilinde döner */
export const invoke = <R>(cmd: string, args?: InvokeArgs): Promise<R> =>
  call<R>(cmd, args).catch((e) => {
    throw typeof e === "string" ? errorText(e) : e;
  });

export type Format = "stl" | "obj" | "ply" | "off" | "3mf" | "step" | "xyz" | "pcd";

export interface Aabb {
  min: [number, number, number];
  max: [number, number, number];
}

export interface MeshStats {
  vertices: number;
  faces: number;
  aabb: Aabb;
  area: number;
  volume: number;
  openEdges: number;
  nonManifoldEdges: number;
  flippedEdges: number;
  degenerateFaces: number;
  shells: number;
  watertight: boolean;
  hasColors: boolean;
}

/** Üçgeni olmayan tarama */
export const isCloud = (s: MeshStats) => s.faces === 0;

/** Tabladaki model */
export interface ObjectInfo {
  name: string;
  stats: MeshStats;
}

export interface OpenResult {
  path: string;
  name: string;
  format: Format;
  fileSize: number;
  stats: MeshStats;
  objects: ObjectInfo[];
  stepBadFaces: number;
  /** `.3bc` projesi: katmanlar ve kayıtlı araç ayarları gelir */
  project: boolean;
  layers: LayerInfo[];
  ui: unknown;
}

export interface LaunchInfo {
  file: string | null;
  version: string;
  readExts: string[];
  /** uygulama içinden güncellenebilir mi; değilse yayın sayfası açılır */
  canUpdate: boolean;
}

export interface SaveOptions {
  ascii?: boolean;
  noColors?: boolean;
}

/** Arka uçtan gelen ikili ağ (bkz. src-tauri/src/document.rs mesh_buffer) */
export interface MeshBuffers {
  positions: Float32Array;
  indices: Uint32Array;
  colors: Uint8Array | null;
  /** renkler yüz başına mı (keskin sınırlı 3MF); değilse köşe başına */
  faceColors: boolean;
  /** arka planda hazırlananlar (prepare.ts) */
  view?: Prepared;
  bvh?: Bvh;
}

export const WRITE_FORMATS: { id: Format; label: string; color: boolean; ascii: boolean }[] = [
  { id: "stl", label: "STL", color: false, ascii: true },
  { id: "3mf", label: "3MF", color: true, ascii: false },
  { id: "obj", label: "OBJ", color: true, ascii: false },
  { id: "ply", label: "PLY", color: true, ascii: true },
  { id: "off", label: "OFF", color: true, ascii: false },
];

export const launchInfo = () => invoke<LaunchInfo>("launch_info");
/** Gezgin'deki önizleme paneli de aynı dili kullansın */
export const setLanguage = (lang: string) => invoke<void>("set_language", { lang });
/** İlk çizim bitti: pencere gösterilir, açılış penceresi kapanır */
export const uiReady = () => invoke<void>("ui_ready");
/** Sonraki açılışta pencere bu temanın renginde başlar */
export const setTheme = (light: boolean) => invoke<void>("set_theme", { light });
export const openLog = () => invoke<void>("open_log");
export const logUi = (text: string) => invoke<void>("log_ui", { text });
export const openRelease = (tag: string) => invoke<void>("open_release", { tag });
/** İndirip kurar; başarılıysa uygulama kapanıp yeni sürümle açılır. `cancelWork` durdurur */
export const updateInstall = () => invoke<void>("update_install");
export const openFile = (path: string) => invoke<OpenResult>("open_file", { path });
export const meshStats = () => invoke<MeshStats>("mesh_stats");
export const saveFile = (path: string, format: Format, options: SaveOptions) => invoke<string>("save_file", { path, format, options });
export const closeFile = () => invoke<void>("close_file");

export const PROJECT_EXT = "3bc";
export const saveProject = (path: string, ui: unknown) => invoke<string>("save_project", { path, ui });

/** Süren işin ilerlemesi 0..1; 0: bilinmiyor */
export const workProgress = () => invoke<number>("work_progress");

/** Büyük veri parça parça gelir: tek yanıt aktarım boyunca pencereyi dondururdu. Dönen: veri ve başladığı yer */
async function gather(head: ArrayBuffer): Promise<[ArrayBuffer, number]> {
  const [id, size] = new Uint32Array(head, 0, 2);
  if (!id) return [head, 8];
  const all = new Uint8Array(size);
  for (let at = 0; at < size; ) {
    const part = new Uint8Array(await invoke<ArrayBuffer>("buffer_piece", { id, at }));
    all.set(part, at);
    at += part.length;
  }
  return [all.buffer, 0];
}

/** Büyük dosya okunurken gösterilecek kaba görünüm; gerekmiyorsa null */
export async function quickLook(path: string): Promise<MeshBuffers | null> {
  const b = await invoke<ArrayBuffer>("quick_look", { path });
  return b.byteLength ? unpack(...(await gather(b))) : null;
}

/** `preview`: uygulanmamış işlemin sonucu (bkz. `previewEdit`) */
export const meshBuffers = async (preview = false): Promise<MeshBuffers> => unpack(...(await gather(await invoke<ArrayBuffer>(preview ? "preview_buffer" : "mesh_buffer"))));

async function unpack(buf: ArrayBuffer, start: number): Promise<MeshBuffers> {
  const head = new Uint32Array(buf, start, 4);
  const [nv, nf, hasColor] = [head[0], head[1], head[2]];
  let off = start + 16;
  const positions = new Float32Array(buf, off, nv * 3);
  off += nv * 12;
  const indices = new Uint32Array(buf, off, nf * 3);
  off += nf * 12;
  const faceColors = hasColor === 2;
  const colors = hasColor ? new Uint8Array(buf, off, (faceColors ? nf : nv) * 4) : null;
  const b: MeshBuffers = { positions, indices, colors, faceColors };
  await prepare(b);
  return b;
}

export function extOf(path: string): string {
  const m = /\.([^.\\/]+)$/.exec(path);
  return m ? m[1].toLowerCase() : "";
}

export function baseName(path: string): string {
  return path.split(/[\\/]/).pop() ?? path;
}

export function stripExt(name: string): string {
  return name.replace(/\.[^.]+$/, "");
}

export interface IntegrationStatus {
  supported: boolean;
  hoverSupported: boolean;
  thumbs: boolean;
  hover: boolean;
  autostart: boolean;
  openWith: boolean;
  exts: string[];
}

export interface IntegrationSettings {
  thumbs: boolean;
  hover: boolean;
  autostart: boolean;
  openWith: boolean;
  exts: string[];
  lang: string;
}

export const integrationStatus = () => invoke<IntegrationStatus>("integration_status");
export const integrationSet = (settings: IntegrationSettings) => invoke<IntegrationStatus>("integration_set", { settings });

/** Keşfet'in bulduğu dosya; zamanlar milisaniye, bilinmiyorsa 0 */
export interface Found {
  path: string;
  size: number;
  modified: number;
  created: number;
  accessed: number;
  /** içeriği yalnız bulutta: küçük resmi yok */
  cloud: boolean;
  /** içerik özeti; yalnız aynı boyda başka dosya varsa gelir */
  hash?: string;
}
export const exploreScan = (exclude: string[], extra: string[], live: boolean) => invoke<void>("explore_scan", { exclude, extra, live });
export const exploreStop = () => invoke<void>("explore_stop");
export const exploreClear = () => invoke<void>("explore_clear");
export const exploreList = (gen: number, from: number) => invoke<{ gen: number; items: Found[]; total: number; running: boolean; dirs: number; compare: [number, number]; live: string[]; finished: number }>("explore_list", { gen, from });
/** Üçgen sayısı (u32), X/Y/Z ölçüsü (f32) ve PNG */
export const exploreThumb = (path: string) => invoke<ArrayBuffer>("explore_thumb", { path });
/** Modelin verilen bakıştan RGBA resmi (`size`×`size`); çizilemezse boş */
export const exploreTurn = (path: string, v: { yaw: number; pitch: number; zoom: number; pan: [number, number] }, size: number) => invoke<ArrayBuffer>("explore_turn", { path, ...v, size });
export const exploreTurnDone = () => invoke<void>("explore_turn_done");
/** Çöp kutusuna taşır; sormak çağıranın işi */
export const exploreDelete = (path: string) => invoke<void>("explore_delete", { path });
export const exploreReveal = (path: string) => invoke<void>("explore_reveal", { path });

export interface Slicer {
  id: string;
  name: string;
  isDefault: boolean;
}

export interface PcInfo {
  cpu: string;
  threads: number;
  ram: number;
  ramFree: number;
  os: string;
  webview: string;
  seconds: number | null;
}

/** Donanım bilgisi; `measure` işlemci hızını da ölçer (~1 sn) */
export const pcInfo = (measure: boolean) => invoke<PcInfo>("pc_info", { measure });
export const openPage = (page: "app" | "maker" | "license") => invoke<void>("open_page", { page });
export const slicerList = () => invoke<{ slicers: Slicer[]; preferred: string | null }>("slicer_list");
export const slicerSet = (id: string) => invoke<void>("slicer_set", { id });
export const slicerOpen = (id: string, path: string) => invoke<void>("slicer_open", { id, path });
/** `path` verilirse açık model yerine o dosya gider */
export const sendToSlicer = (id?: string, path?: string) => invoke<{ slicer: string; path: string; exported: boolean }>("send_to_slicer", { id: id ?? null, path: path ?? null });

/** Kurulu yapay zekâ ajanları (bkz. src-tauri/src/assistant.rs) */
export interface Agent {
  id: string;
  name: string;
  /** login: oturum açılmamış; app: yalnız kendi penceresiyle çalışır, kullanılamaz */
  state: "ready" | "login" | "app";
}
export const assistantList = () => invoke<Agent[]>("assistant_list");
export const assistantLogin = (agent: string) => invoke<void>("assistant_login", { agent });
export const assistantAsk = (agent: string, prompt: string) => invoke<string>("assistant_ask", { agent, prompt });
export const assistantStop = () => invoke<void>("assistant_stop");

export type Rgba = [number, number, number, number];
export type Vec3 = [number, number, number];
/** Yüzeyde yuvarlak alan: ortası, dışarı bakan yönü, yarıçapı */
export interface RoundArea {
  at: Vec3;
  dir: Vec3;
  radius: number;
}

export type SculptBrush = "raise" | "carve" | "flatten" | "smooth" | "grab";

/** Kesilen parçalara eklenen bağlantı (bkz. mesh-core ops/connect.rs) */
export interface Connectors {
  kind: "pin" | "dowel" | "snap" | "screw";
  shape: "circle" | "square" | "hex" | "triangle" | "tongue";
  size: number;
  depth: number;
  gap: number;
  angle: number;
  hold: "tap" | "insert" | "nut";
  grip: number;
  flip: boolean;
  points: Vec3[];
}

export interface ConnectorPlan {
  points: Vec3[];
  ok: boolean[];
  outlines: Vec3[][];
  section: Vec3[];
  widest: number;
  screwLength: number;
}

/** Otomatik onarım adımları (bkz. mesh-core ops/repair.rs); 0 değerli sayı: weld ve smallShells kapalı, maxHole sınırsız */
export interface RepairOptions {
  weld: number;
  clean: boolean;
  orient: boolean;
  holes: boolean;
  maxHole: number;
  smallShells: number;
  /** var olan yüzlerin yeri değişmez */
  keepSurface?: boolean;
  /** açık yüzeyin (tarama) dış kenarı da kapatılır; yoksa true */
  closeRim?: boolean;
  /** > 0: dış kenarın yalnız uçları bu kalınlıkla (mm) kapanır, içi boş kalır */
  rimWall?: number;
}

/** Baskı duruşunun amacı (bkz. mesh-core ops/orient.rs) */
export type Goal = "balanced" | "base" | "support" | "strength" | "surface" | "height";
export interface Pose {
  dir: Vec3;
  /** mm² */
  base: number;
  height: number;
  support: number;
  /** 0..1, en iyi duruş 1 */
  strength: number;
  rough: number;
}

export type SupportKind = "tree" | "pillar" | "wall";
/** Baskı desteği (bkz. mesh-core ops/support.rs) */
export interface SupportOptions {
  kind: SupportKind;
  angle: number;
  spacing: number;
  tip: number;
  width: number;
  gap: number;
  /** arayüz çizgilerinin kalınlığı; 0: yok */
  roof: number;
  roofGap: number;
  /** üst arayüzle model arası; null: `gap` */
  roofDist: number | null;
  roofGrid: boolean;
  /** modelin üstüne basan ucun boşluğu; null: `gap` */
  gapLow: number | null;
  /** alt arayüz (modelin üstüne basan yerde); 0: yok */
  floor: number;
  floorGap: number;
  /** null: `gapLow` */
  floorDist: number | null;
  /** modelin yan yüzlerine uzaklık */
  side: number;
  /** dalın dikeyden en çok yatması (derece) */
  lean: number;
  /** tabanın gövdeden taşması */
  foot: number;
  grid: boolean;
  critical: boolean;
  skipBridges: boolean;
  plateOnly: boolean;
  auto: boolean;
  add: Vec3[];
  skip: Vec3[];
  paint: Dab[];
  block: Dab[];
  /** ayrı modelin adı; null: modele eklenir */
  separate: string | null;
}
/** Fırça izi: merkez ve yarıçap (mm) */
export type Dab = [number, number, number, number];
export interface SupportPreview {
  points: Float32Array;
  missed: Float32Array;
  tris: Float32Array;
  area: number;
  volume: number;
}

export type EditOp =
  | { op: "move" | "rotate" | "scale"; x: number; y: number; z: number }
  | { op: "mirror"; axis: number }
  | { op: "dropToPlate" | "center" | "place" | "fixNormals" | "flipAll" | "subdivide" | "clearColor" }
  | { op: "autoOrient"; goal: Goal }
  | { op: "support"; options: SupportOptions }
  /** `rim`: açık yüzeyin dış kenarı da kapanır */
  | { op: "fillHoles"; rim: boolean; wall?: number }
  | { op: "repair"; options: RepairOptions }
  | { op: "layDir"; dir: Vec3; point: Vec3 }
  | { op: "layFlatFace" | "removeShell" | "keepShell"; face: number }
  | { op: "removeSmallShells"; percent: number }
  /** `keep`: bu açıdan (°) keskin kenarlar yerinde kalır */
  | { op: "smooth"; iterations: number; strength: number; keep?: number }
  | { op: "sharpen"; amount: number }
  | { op: "decimate"; ratio: number }
  | { op: "cut"; normal: Vec3; offset: number; keep: "below" | "above" | "both"; connectors?: Connectors }
  | { op: "drill"; point: Vec3; normal: Vec3; diameter: number; depth: number; sides: number; /** dişli delik: `diameter` vidanın ölçüsü */ thread?: Thread; /** `point` var olan deliğin merkezidir, önce doldurulur */ fill?: boolean; /** aynı ölçüde öteki delikler */ more?: { point: Vec3; normal: Vec3; fill?: boolean }[] }
  /** `point`, `normal`: yuvarlak yerin yüzeyinde bir nokta (bkz. `roundAt`) */
  | { op: "resizeRound"; point: Vec3; normal: Vec3; diameter: number; more?: Place[] }
  /** Milin dışına ya da deliğin içine diş; `length` 0: baştan sona, değilse `point`e yakın uçtan */
  | { op: "screwThread"; point: Vec3; normal: Vec3; diameter: number; length: number; thread: Thread; more?: Place[] }
  /** Yalnız `moving` olan yer kayar (bkz. mesh-core ops/dims.rs) */
  | { op: "setDistance"; a: Place; b: Place; distance: number; moving: DimMoving }
  | { op: "duplicate"; count: number }
  | { op: "boolean"; kind: "union" | "subtract" | "intersect"; a: number; b: number | null; keep?: boolean }
  | { op: "removeObject" | "splitObject" | "mergeObjects" | "arrange" }
  | SplitPlate
  | { op: "hollow"; wall: number }
  | { op: "pushPull"; face: number; distance: number; more?: number[] }
  | ({ op: "clay" } & Grip)
  | { op: "sculpt"; points: Vec3[]; radius: number; strength: number; brush: SculptBrush }
  | { op: "fillColor"; color: Rgba }
  | { op: "paint"; points: Vec3[]; radius: number; color: Rgba; limit?: number }
  | { op: "fillRegion"; faces: number[]; angle: number; color: Rgba }
  | { op: "fillShell"; face: number; color: Rgba }
  /** `ranges`: [ilk yüz, adet] çiftleri (bkz. topology.ts toRanges) */
  | { op: "region"; ranges: [number, number][]; action: RegionAction }
  | { op: "healAll"; angle: number }
  | { op: "closeHole"; point: Vec3; flat: boolean; more?: Vec3[] }
  | { op: "remesh"; edge: number }
  | { op: "solidify"; detail: number; offset: number }
  | { op: "thicken"; min: number; soft: boolean }
  | { op: "joinFaces"; faces: number[]; angle: number; fill: boolean; spin: number; /** yüzeyin tamamı yerine, `faces` sırasıyla yuvarlak alanlar */ rounds?: RoundArea[] }
  /** nokta bulutundan katı; `detail` 0: nokta sıklığına göre */
  | { op: "reconstruct"; kind: "closed" | "flat" | "relief"; detail: number; smooth: number; clean: boolean; base: number }
  | ({ op: "addShape" } & Part)
  /** `ranges` boşsa bütün modele */
  | { op: "texture"; ranges: [number, number][]; pattern: Pattern }
  | { op: "deform"; kind: "twist" | "bend" | "taper"; amount: number; dir: number; axis: number };

export type PatternMap = { kind: "box" } | { kind: "cylinder"; center: [number, number]; radius: number } | { kind: "wrap"; center: [number, number]; around: number[]; along: number[]; z0: number; z1: number } | { kind: "flat"; normal: Vec3 };

/** Yüzey deseni (bkz. mesh-core ops/pattern.rs) */
export interface Pattern {
  width: number;
  height: number;
  data: number[];
  size: number;
  gap: number;
  angle: number;
  shift: [number, number];
  stagger: boolean;
  depth: number;
  detail: number;
  mapping: PatternMap;
  /** X, Y, Z yönüne bakan yüzeylerde çeyrek tur */
  turn: [boolean, boolean, boolean];
  /** alan sınırında erime mesafesi (mm) */
  soften: number;
  keepEdges: boolean;
  skipBase: boolean;
  /** iğne üçgenleri düzelt, işledikten sonra fazla üçgenleri at */
  clean: boolean;
  color?: Rgba;
}

export type ShapeKind = "box" | "cylinder" | "cone" | "sphere" | "torus" | "wedge";

/** Bir harfin kapalı çizgileri (mm) */
export type GlyphLines = [number, number][][];
/** ayrı model, pozitif (modele eklenir), negatif (modelden oyulur) */
export type PartMode = "new" | "add" | "cut";

/** Eklenecek parça (bkz. src-tauri/src/edit.rs) */
export interface Part {
  /** null: yazı ya da çizim (`glyphs`) */
  shape: ShapeKind | null;
  /** `glyphs` bir SVG çizimidir */
  drawing?: boolean;
  glyphs?: GlyphLines[];
  size: Vec3;
  sides: number;
  name: string;
  mode?: PartMode;
  color?: Rgba;
  place?: PartPlace;
  /** altındaki yüzeyin biçimini alır */
  wrap?: boolean;
  /** aynı parçanın konacağı öteki yerler */
  more?: { place: PartPlace; wrap: boolean }[];
}

export interface PartPlace {
  /** tıklanan nokta: parça buna en yakın modele uygulanır */
  point: Vec3;
  /** dönme satırları ve kaydırma */
  rot: [Vec3, Vec3, Vec3];
  base: Vec3;
  /** yüzeye oturan parçada sarmadan önceki eğim */
  turn?: [Vec3, Vec3, Vec3];
}

/** Tablaya sığan parçalara ayırma; `size`: kenar payı düşülmüş ölçü */
export interface SplitPlate {
  op: "splitPlate";
  size: Vec3;
  connectors: Connectors | null;
  count: number;
  /** elle seçilen kesim yerleri; yoksa çekirdek seçer */
  planes?: [number[], number[], number[]] | null;
}

export interface PlateLayout {
  planes: [number[], number[], number[]];
  room: Vec3;
  turn: boolean;
}

export type RegionAction =
  | { kind: "heal" | "delete" | "flatten" }
  | { kind: "relax"; strength: number }
  | { kind: "extrude"; distance: number; straight: boolean }
  | { kind: "remesh"; edge: number }
  | { kind: "decimate"; ratio: number }
  | { kind: "sharpen"; amount: number }
  | { kind: "subdivide" }
  | { kind: "thicken"; min: number; soft: boolean }
  | { kind: "paint"; color: Rgba }
  | { kind: "separate"; close: boolean }
  | { kind: "mend"; way: MendWay };

/** Kırık yeri tamamlama yolu; `points`: çizilen dış hat, `dir`: bakış yönü */
export type MendWay = { kind: "auto" | "mirror" | "around" } | { kind: "draw"; points: Vec3[]; dir: Vec3 };

/** İşlem katmanı (bkz. src-tauri/src/layers.rs) */
export interface LayerInfo {
  id: number;
  /** `EditOp` adı; gövde işlemlerinde türü, dosya eklemede "add" */
  op: string;
  target: string | null;
  /** toplanan ardışık adım (fırça darbesi) sayısı */
  steps: number;
  on: boolean;
  /** yeniden hesapta uygulanamadıysa nedeni */
  error: string | null;
}

export interface EditResult {
  stats: MeshStats;
  objects: ObjectInfo[];
  layers: LayerInfo[];
  /** işlemden sonra seçili model; null: hepsi */
  selected: number | null;
  report: {
    repair?: { welded: number; removedFaces: number; flipped: number; holes: number; shells: number; removedShells: number; untangled: number; leftOpen: number; closedEnds: number };
    /** kırık yerin nasıl tamamlandığı */
    mended?: "mirror" | "planes" | "around" | "draw";
    /** tablaya bölme: eksen başına bölme, parça, bağlantı ve bağlantı sığmayan yüz sayısı */
    plate?: { grid: number[]; parts: number; joints: number; bare: number };
    count?: number;
    faces?: [number, number];
    /** desen sığmadığı için kabalaşan ayrıntı (mm) */
    detail?: number;
    /** çözülemeyen yüzey baştan örüldü: ızgara adımı (mm) */
    rebuilt?: number;
    /** ince yüzey oranı: önce, sonra */
    thin?: [number, number];
  };
  canUndo: boolean;
  canRedo: boolean;
  dirty: boolean;
}

/** `target`: seçili model; null ise hepsi */
/** İşlemi belgeye dokunmadan hesaplar; ardından aynı `editMesh` hazır sonucu yerleştirir */
export const previewEdit = (op: EditOp, target: number | null) => invoke<{ stats: MeshStats; report: EditResult["report"]; /** modellerin yüz sayıları */ parts: number[] }>("preview_edit", { op, target });
export const dropPreview = () => invoke<void>("drop_preview");
export const editMesh = (op: EditOp, target: number | null) => invoke<EditResult>("edit_mesh", { op, target });
/** Katmanı açar/kapatır; null siler */
/** Parçayı düzenlemek için katmanı geçici gizler; `releaseLayer` vazgeçer, `editLayer` değiştirir */
/** `before`: sonraki katmanlar da gizlenir */
export const holdLayer = (id: number, before: boolean) => invoke<EditResult>("hold_layer", { id, before });
export const releaseLayer = () => invoke<EditResult>("release_layer");
export const editLayer = (id: number, op: EditOp) => invoke<EditResult>("edit_layer", { id, op });
export const setLayer = (id: number, on: boolean | null) => invoke<EditResult>("set_layer", { id, on });
/** Süren açma, ekleme ya da düzenlemeyi durdurur; bekleyen komut `CANCELLED` ile reddedilir */
export const cancelWork = () => invoke<void>("cancel_work");
export const CANCELLED = "cancelled";
/** Parçanın yerine konmamış üçgenleri (önizleme) */
/** Yüzeye oturan parça yerinde, diğerleri başlangıç noktasında gelir */
export const partMesh = async (part: Part) => new Float32Array(await invoke<ArrayBuffer>("part_mesh", { part }));
/** Yüz başına et kalınlığı (mm); karşısı açıksa sonsuz */
export const wallThickness = async () => new Float32Array(await invoke<ArrayBuffer>("wall_thickness"));
/** Kurulu yazı tiplerinin adları */
export const fontList = () => invoke<string[]>("font_list");
export const fontRead = (name: string) => invoke<ArrayBuffer>("font_read", { name });
/** Bozuk görünen küçük yerlerin yüzleri */
export const findDefects = (angle: number) => invoke<number[][]>("find_defects", { angle });
/** Önizlemedeki "Uçları kapat" düğmesi: açık panel kendi seçimini değiştirir */
export const RIM_EVENT = "karva-close-rim";

/** Kenar ucunun hazır kalınlığı (mm) */
export const RIM_WALL = 1;

/** Onarım dış kenarı açık bıraktıysa uçlarını da kapatan aynı işlem; gerekmiyorsa null */
export function withRim(op: EditOp, r: Pick<EditResult, "stats" | "report">): EditOp | undefined {
  if (op.op === "repair" && r.report.repair?.leftOpen) return { ...op, options: { ...op.options, closeRim: true, rimWall: RIM_WALL } } as EditOp;
  if (op.op === "fillHoles" && !op.rim && r.stats.openEdges) return { ...op, rim: true, wall: RIM_WALL };
  return undefined;
}

/** Modelin tablaya oturabileceği yüzey: çevresi, dışa bakan yönü, üstündeki bir nokta */
export interface Rest {
  outline: Vec3[];
  dir: Vec3;
  point: Vec3;
}
/** Yuvarlak yer (bkz. mesh-core ops/round.rs) */
export interface RoundInfo {
  center: Vec3;
  axis: Vec3;
  radius: number;
  length: number;
  /** delik; değilse mil */
  hole: boolean;
  /** çevrenin var olan kısmı (derece); 360: tam */
  arc: number;
  at: Vec3;
  normal: Vec3;
}
/** Diş açılacak tam yuvarlak mil ya da delik; düz ucuna tıklanınca da bulunur */
export const threadAt = (face: number, point: Vec3) => invoke<RoundInfo | null>("thread_at", { face, point });
export const roundAt = (face: number, point: Vec3) => invoke<RoundInfo | null>("round_at", { face, point });
/** Açıklığın (delik, cep ağzı) ya da düz yüzün merkezi */
export interface Centre {
  at: Vec3;
  /** dışarı bakan yön */
  normal: Vec3;
  shape: "round" | "rect" | "other";
  /** en ve boy; yuvarlakta ikisi de çap */
  size: [number, number];
  /** açıklık; değilse dolu yüz */
  open: boolean;
  /** açıklığın derinliği; altı boşsa null */
  depth: number | null;
  face: number;
  outline: Vec3[];
  /** duvarı pürüzlü delik; `size` içinden geçen en büyük dairedir */
  rough: boolean;
}
/** (model sırası, merkez) */
export const centreList = () => invoke<[number, Centre][]>("centre_list");
/** Yüzeyde seçilen yer */
export interface Place {
  point: Vec3;
  normal: Vec3;
}
export type DimMoving = "first" | "second" | "both";
/** Tıklanan yer; düzse `across` karşısındaki paralel yüzeylerdir */
export interface Picked extends Place {
  round: RoundInfo | null;
  across: Place[];
}
export interface Gap {
  distance: number;
  from: Vec3;
  to: Vec3;
  /** dolu: et kalınlığı; boş: yuva; basamak: aynı yöne bakanlar; eksen: delik/mil merkezinden */
  kind: "solid" | "empty" | "step" | "axis";
}
/** Tam çevreli delik ve miller: [model sırası, yer] */
export const roundList = (target: number | null) => invoke<[number, RoundInfo][]>("round_list", { target });
export const dimAt = (face: number, point: Vec3) => invoke<Picked | null>("dim_at", { face, point });
export const dimBetween = (a: Place, b: Place) => invoke<Gap>("dim_between", { a: { point: a.point, normal: a.normal }, b: { point: b.point, normal: b.normal } });
/** Çapı değiştirilebilir: çevresi tam */
export const isFull = (r: RoundInfo) => r.arc >= 359;
export const orientPlan = (target: number | null) => invoke<[Goal, Pose][]>("orient_plan", { target });
export const supportPreview = async (options: SupportOptions, target: number | null): Promise<SupportPreview> => {
  const b = await invoke<ArrayBuffer>("support_preview", { options, target });
  const [n, m] = new Uint32Array(b, 0, 2);
  const [area, volume] = new Float32Array(b, 8, 2);
  return { area, volume, points: new Float32Array(b, 16, n * 3), missed: new Float32Array(b, 16 + n * 12, m * 3), tris: new Float32Array(b, 16 + (n + m) * 12) };
};
export const supportDone = () => invoke<void>("support_done");
export const restFaces = (target: number | null) => invoke<Rest[]>("rest_faces", { target });
/** `dirs` yönlerine bakan yüzler ve köşelerinin alan sınırına uzaklığı (yüz başına 3) */
export const sideFaces = async (dirs: Vec3[], angle: number, visible: boolean, target: number | null) => {
  const b = await invoke<ArrayBuffer>("side_faces", { dirs, angle, visible, target });
  const n = new Uint32Array(b, 0, 1)[0];
  return { faces: new Uint32Array(b, 4, n), far: new Float32Array(b, 4 + n * 4, n * 3) };
};
export const addFiles = (paths: string[]) => invoke<EditResult>("add_files", { paths });
export const undoRedo = (redo: boolean) => invoke<EditResult>("undo_redo", { redo });
/** `auto`: yerleri arka uç seçsin (sayı); null ise `connectors.points` denetlenir */
export const planPlate = (plate: SplitPlate, target: number | null) => invoke<PlateLayout>("plan_plate", { plate, target });
export const planConnectors = (normal: Vec3, offset: number, connectors: Connectors, auto: number | null, target: number | null) =>
  invoke<ConnectorPlan>("plan_connectors", { normal, offset, connectors, auto, target });
