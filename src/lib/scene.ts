import * as THREE from "three";
import { cornerFrame, Outline } from "./outline";
import { OrbitControls } from "three/examples/jsm/controls/OrbitControls.js";
import { TransformControls } from "three/examples/jsm/controls/TransformControls.js";
import { wrapTables, type WrapTables } from "./wrap";
import type { Centre, Dab, MeshBuffers, PartPlace, PatternMap, Rest, RoundArea, RoundInfo, SupportPreview } from "./api";
import { selectLimit } from "./limits";
import { openEdgeLines } from "./openEdges";
import { RotateGizmo } from "./rotateGizmo";
import { CLAY_GLSL, clayAxis, clayFaces, clayGeometry, type ClayKind, type Grip } from "./clay";
import { centreUnder, type CentreMode } from "./centre";
import { castRay, cornerColors, creased, smoothNormals } from "./prep";
import { CREASE_LIMIT } from "./prepare";
import { Topology, type HoleLoop } from "./topology";

export type ViewName = "iso" | "top" | "bottom" | "front" | "back" | "left" | "right";

export interface SceneOptions {
  wireframe: boolean;
  smooth: boolean;
  plate: boolean;
  axes: boolean;
  dark: boolean;
  /** açık kenarları modele zıt renkle göster */
  openEdges?: boolean;
  /** yazıcı tablası (en, boy, yükseklik): çerçevesi çizilir, sığmayan model kızarır */
  bed?: Vec3 | null;
  /** düzenlemede tabla sabit: z = 0, merkez (0, 0) */
  fixedPlate?: boolean;
}

/** Tablaya bölme kesimleri: düzlemin modelden taşan kenarından tutulup sürüklenir */
export interface CutsView {
  planes: number[][];
  /** iki kesim arasında kalabilecek en uzun parça */
  room: Vec3;
  min: Vec3;
  max: Vec3;
  onMove: (axis: number, index: number, at: number) => void;
}
const MAX_BIG = 16;

export interface Hit {
  face: number;
  point: THREE.Vector3;
  normal: THREE.Vector3;
  /** köşe ya da kenara yapıştıysa fare altındaki asıl nokta */
  raw?: THREE.Vector3;
  /** deliğin, cebin ya da yüzün ortasına oturduysa */
  centre?: Centre;
}

export type Vec3 = [number, number, number];

/** Düzenleme etkileşimi: yüz seçme ya da fırçayla boyama */
export type Interaction =
  | { kind: "pick"; /** fare altındaki düz yüzeyi vurgula */ highlight?: boolean; /** düz yüzey yerine bu açıya (°) kadar kenarlarla sınırlı alanı vurgula */ edge?: number; /** fare altında bu yarıçapta halka göster */ ring?: number; /** köşe ve keskin kenarlara yapış */ snap?: boolean; /** deliğin, cebin, yüzün ortasına otur */ centre?: CentreMode; /** fare altında vurgulanacak yüzler (düz yüzey yerine) */ area?: (h: Hit) => Set<number>; /** fare gezinirken yüzeydeki yer; model dışında null */ onHover?: (h: Hit | null) => void; onPick: (h: Hit, e: PointerEvent) => void }
  | { kind: "paint"; /** fare altında vurgulanacak yüzler */ area?: (h: Hit) => Set<number>; /** ilk noktadan sürükle (şekillendirmede tut) */ grab?: boolean; /** bırakınca önizleme hemen silinir (seçim fırçası) */ once?: boolean; radius: number; color: [number, number, number]; /** `faces`: her noktanın yüzü */ onStroke: (pts: Vec3[], faces: number[], e: PointerEvent) => void }
  | { kind: "hole"; onPick: (p: Vec3) => void }
  /** tablaya oturacak yüzeyi seçme */
  | { kind: "rest"; list: Rest[]; onPick: (r: Rest) => void }
  /** boşlukta çizim: `center`den geçen, bakışa dik düzlemde. Sürükleyince serbest çizgi, tıklayınca köşe eklenir */
  | { kind: "draw"; center: Vec3; onChange: (points: Vec3[], dir: Vec3) => void }
  | { kind: "clay"; mode: ClayKind; radius: number; linked: boolean; /** bırakıldı; sonuç gelene kadar önizleme durur */ onStroke: (g: Grip) => Promise<boolean> }
  | null;

/**
 * Model üstü tutamaç. Değerler: move = kaydırma (mm), rotate = X, Y, Z açıları (°), scale = çarpanlar.
 * Sürüklerken `onChange`, bırakınca `onCommit`; işlem başarısızsa model eski yerine döner.
 */
export interface Gizmo {
  kind: "move" | "rotate" | "scale";
  /** ölçekte bütün eksenler birlikte */
  uniform?: boolean;
  onChange: (v: Vec3) => void;
  onCommit: (v: Vec3) => Promise<boolean>;
}

/** Kesme düzlemi: normal · p = offset */
export interface CutPlane {
  normal: Vec3;
  offset: number;
  onChange: (normal: Vec3, offset: number) => void;
}

/** Kesit üstündeki bağlantı yerleri; açıkken modelin kameraya yakın yarısı gizlenir ve kesit görünür */
export interface ConnectorView {
  normal: Vec3;
  offset: number;
  section: Vec3[];
  points: Vec3[];
  outlines: Vec3[][];
  ok: boolean[];
  /** düzlemden iki yana önizleme boyu */
  below: number;
  above: number;
  onAdd: (p: Vec3) => void;
  onMove: (i: number, p: Vec3) => void;
  onRemove: (i: number) => void;
}

/** Düz yüzeyi okla it/çek */
export interface PullView {
  face: number;
  point: Vec3;
  normal: Vec3;
  onChange: (d: number) => void;
  onCommit: (d: number) => Promise<boolean>;
}

/**
 * Eklenecek parçanın kendi okları ve halkaları. Eksenler parçanın yüzeydeki eksenleridir (x, y yüzey boyunca, z dışarı).
 * `done`: fare bırakıldı.
 */
export interface PartGizmo {
  kind: "move" | "rotate";
  at: THREE.Vector3;
  axes: THREE.Quaternion;
  onMove: (d: Vec3, done: boolean) => void;
  onTurn: (q: THREE.Quaternion, done: boolean) => void;
  /** gövdesinden sürükleme: parça yüzeyde kayar */
  onSlide: (h: Hit) => void;
}

/** Burma, bükme, daraltma önizlemesi */
export interface DeformView {
  kind: "twist" | "bend" | "taper";
  /** derece; daraltmada oran */
  amount: number;
  dir: number;
  axis: number;
}

/** Tabladaki modelin birleşik ağdaki payı ve kutusu */
export interface SceneObject {
  faces: number;
  vertices: number;
  min: Vec3;
  max: Vec3;
}

/** Desen önizlemesi; `faces` null ise seçili model (seçim yoksa hepsi) */
export interface PatternView {
  width: number;
  height: number;
  data: Uint8Array;
  size: number;
  gap: number;
  angle: number;
  shift: [number, number];
  stagger: boolean;
  depth: number;
  mapping: PatternMap;
  turn: [boolean, boolean, boolean];
  faces: Set<number> | null;
  /** `faces` köşelerinin alan sınırına uzaklığı; desen `soften` mm içinde erir */
  far: Float32Array | null;
  soften: number;
  color: string;
}

/** Nokta bulutu: renksizse yüksekliğe göre tonlanır, uzaktaki noktalar koyulaşır */
const CLOUD_VERTEX = `
uniform mat4 uPart;
uniform vec2 uRange, uZ;
uniform float uSize, uScale, uColored, uNear, uFar;
attribute vec4 color;
varying vec3 vC;
void main() {
  vec4 p = vec4(position, 1.0);
  if (float(gl_VertexID) >= uRange.x && float(gl_VertexID) < uRange.y) p = uPart * p;
  vec4 v = modelViewMatrix * p;
  gl_Position = projectionMatrix * v;
  gl_PointSize = clamp(uSize * uScale * projectionMatrix[1][1] / gl_Position.w, 1.5, 14.0);
  float t = clamp((position.z - uZ.x) / max(uZ.y - uZ.x, 1e-6), 0.0, 1.0);
  vec3 c = uColored > 0.5 ? pow(color.rgb, vec3(2.2)) : mix(vec3(0.05, 0.22, 0.30), vec3(0.62, 0.78, 0.60), t);
  vC = c * mix(1.0, 0.45, clamp((-v.z - uNear) / max(uFar - uNear, 1e-6), 0.0, 1.0));
}`;
const CLOUD_FRAGMENT = `
varying vec3 vC;
void main() {
  vec2 q = gl_PointCoord - 0.5;
  if (dot(q, q) > 0.25) discard;
  gl_FragColor = vec4(vC, 1.0);
  #include <colorspace_fragment>
}`;

/** Çekirdekteki ops/deform.rs ile aynı hesap; uTurn ekseni Z'ye getirir */
const DEFORM_GLSL = `
uniform mat3 uTurn;
uniform vec3 uBase;
uniform float uHeight, uAmount, uDir;
uniform int uKind;
vec3 deformed(vec3 world) {
  vec3 p = uTurn * world - uBase;
  float t = p.z / uHeight;
  float a = uAmount * t;
  if (uKind == 0) p.xy = mat2(cos(a), sin(a), -sin(a), cos(a)) * p.xy;
  else if (uKind == 2) p.xy *= 1.0 + (uAmount - 1.0) * t;
  else if (abs(uAmount) > 1e-4) {
    vec2 d = vec2(cos(uDir), sin(uDir));
    float along = dot(p.xy, d), side = p.y * d.x - p.x * d.y, r = uHeight / uAmount;
    p.z = (r - along) * sin(a);
    along = r - (r - along) * cos(a);
    p.xy = vec2(along * d.x - side * d.y, along * d.y + side * d.x);
  }
  return transpose(uTurn) * (p + uBase);
}
`;

/** Asıl modelin köşelerini paylaşan geometri: ekran kartındaki ortak tampon silinmeden bırakılır */
function release(g: THREE.BufferGeometry, shared: THREE.BufferGeometry | undefined) {
  if (shared && g !== shared && g.getAttribute("position") === shared.getAttribute("position")) {
    g.deleteAttribute("position");
    g.setIndex(null);
  }
  g.dispose();
}

/** Döşeme kuralı: mesh-core ops/pattern.rs ile aynı olmalı */
const PATTERN_GLSL = `
varying vec3 vP;
varying float vFar;
uniform float uSoften;
uniform sampler2D uTile;
uniform vec3 uCell; // en, boy, aralık
uniform vec4 uTurn; // cos, sin, kaydırma
uniform float uStagger, uDepth;
uniform int uMap;
uniform sampler2D uPath; // sarma çizelgeleri: r açı, g yükseklik
uniform vec4 uMapping; // silindir: orta, yarıçap; düz: yön
uniform vec3 uColor;
uniform vec3 uQuarter; // x, y, z yüzlerinde çeyrek tur
float tile(float u, float v) {
  float x = u * uTurn.x + v * uTurn.y + uTurn.z;
  float y = v * uTurn.x - u * uTurn.y + uTurn.w;
  vec2 cell = uCell.xy + uCell.z;
  float row = floor(y / cell.y);
  if (uStagger > 0.5 && mod(row, 2.0) >= 1.0) x += cell.x * 0.5;
  vec2 f = vec2(x - floor(x / cell.x) * cell.x, y - row * cell.y);
  if (f.x > uCell.x || f.y > uCell.y) return 0.0;
  return textureLod(uTile, vec2(f.x / uCell.x, 1.0 - f.y / uCell.y), 0.0).r;
}
vec2 path(float t) {
  int n = textureSize(uPath, 0).x;
  float x = clamp(t, 0.0, 1.0) * float(n - 1);
  int i = min(int(x), n - 2);
  return mix(texelFetch(uPath, ivec2(i, 0), 0).rg, texelFetch(uPath, ivec2(i + 1, 0), 0).rg, x - float(i));
}
float turned(float q, float u, float v) {
  return q > 0.5 ? tile(v, -u) : tile(u, v);
}
float flatTile(vec3 p, vec3 n) {
  float k = abs(n.z) > 0.9 ? uQuarter.z : abs(n.x) > abs(n.y) ? uQuarter.x : uQuarter.y;
  vec2 q = vec2(p.x * sign(n.z), p.y);
  if (abs(n.z) <= 0.9) {
    vec3 u = normalize(cross(vec3(0.0, 0.0, 1.0), n));
    q = vec2(dot(p, u), dot(p, cross(n, u)));
  }
  return turned(k, q.x, q.y);
}
float height(vec3 p, vec3 n) {
  float h = 0.0;
  vec3 w = pow(abs(n), vec3(6.0));
  w *= step(vec3((w.x + w.y + w.z) * 0.02), w);
  if (uMap == 2) {
    w = vec3(0.0);
    h = flatTile(p, normalize(uMapping.xyz));
  } else if (uMap == 3) {
    w = vec3(0.0);
    vec2 q = vec2(path((atan(p.y - uMapping.y, p.x - uMapping.x) / 6.28318530718 + 0.5)).r, path((p.z - uMapping.z) / max(uMapping.w - uMapping.z, 1e-6)).g);
    h = abs(n.z) < 0.9 ? turned(uQuarter.x, q.x, q.y) : flatTile(p, vec3(0.0, 0.0, sign(n.z)));
  } else if (uMap == 1) {
    w = vec3(0.0);
    vec2 q = abs(n.z) < 0.75 ? vec2(atan(p.y - uMapping.y, p.x - uMapping.x) * uMapping.z, p.z) : vec2(p.x * sign(n.z), p.y);
    h = turned(abs(n.z) < 0.75 ? uQuarter.x : uQuarter.z, q.x, q.y);
  }
  if (w.x > 0.0) h += w.x * turned(uQuarter.x, p.y * sign(n.x), p.z);
  if (w.y > 0.0) h += w.y * turned(uQuarter.y, -p.x * sign(n.y), p.z);
  if (w.z > 0.0) h += w.z * turned(uQuarter.z, p.x * sign(n.z), p.y);
  return uMap == 0 ? h / max(w.x + w.y + w.z, 1e-6) : h;
}
void main() {
  vec3 dx = dFdx(vP), dy = dFdy(vP);
  vec3 n = normalize(cross(dx, dy));
  float h = height(vP, n);
  // eğimden ışık: sol üstten aydınlanan kabartma
  float e = max(length(dx), length(dy)) * 1.5;
  vec3 a = normalize(dx), b = normalize(dy);
  float slope = (height(vP + a * e, n) - height(vP - a * e, n) - height(vP + b * e, n) + height(vP - b * e, n)) * uDepth / e;
  float light = clamp(-slope * 0.35, -0.6, 0.6);
  vec3 c = mix(uColor, light > 0.0 ? vec3(1.0) : vec3(0.0), abs(light));
  float blend = uSoften > 0.0 ? smoothstep(0.0, uSoften, vFar) : 1.0;
  gl_FragColor = vec4(c, clamp(h * 0.4 + abs(light), 0.0, 0.9) * blend);
  #include <colorspace_fragment>
}`;

/** Ölçüm çizgisi; `label` ortasında yazılır */
export interface MeasureView {
  points: Vec3[];
  label: string;
  /** yuvarlak yerlerin iki ucuna çember, ortasına çap çizgisi */
  rounds?: RoundInfo[];
}

/** Ayarlardaki sınırdan çok üçgende yüzey vurgusu yalnız tek üçgeni gösterir (komşuluk tablosu bellek ister) */
const overLimit = (b: MeshBuffers) => b.indices.length / 3 > selectLimit() * 1e6;

/** Taraf → dışa bakan yön, karşıdan bakınca sağ ve yukarı */
export const SIDE_AXES: Record<Exclude<ViewName, "iso">, [Vec3, Vec3, Vec3]> = {
  front: [[0, -1, 0], [1, 0, 0], [0, 0, 1]],
  back: [[0, 1, 0], [-1, 0, 0], [0, 0, 1]],
  left: [[-1, 0, 0], [0, -1, 0], [0, 0, 1]],
  right: [[1, 0, 0], [0, 1, 0], [0, 0, 1]],
  top: [[0, 0, 1], [1, 0, 0], [0, 1, 0]],
  bottom: [[0, 0, -1], [1, 0, 0], [0, 1, 0]],
};
const VIEW_DIRS: Record<ViewName, [number, number, number]> = {
  iso: [1, -1.2, 0.9],
  // tam dik bakış OrbitControls'ta kilitlenir: çok küçük eğim
  top: [0, -0.0001, 1],
  bottom: [0, -0.0001, -1],
  front: [0, -1, 0],
  back: [0, 1, 0],
  left: [-1, 0, 0],
  right: [1, 0, 0],
};

/** Seçim dış hattı ve ayraçları: koyu temada beyaz, açık temada koyu */
const SELECT_COLOR = { dark: 0xffffff, light: 0x1f2226 };

/** Z yukarı, mm birimli görüntüleme sahnesi. React'tan bağımsız; Viewport bileşeni sarar. */
/** Fırça önizlemesinde gölgelendiriciye verilen en çok nokta */
const MAX_STROKE = 256;
/** Destek fırçasının modelde gösterilen izleri (en çok; fazlasında en yeniler) */
const MAX_DABS = 256;

/** Bambu Studio düzeni; setInteraction çağrılmadan da (önizlemede, araç seçilmemişken) geçerli olmalı */
const MOUSE_MAP = { LEFT: THREE.MOUSE.ROTATE, MIDDLE: THREE.MOUSE.PAN, RIGHT: THREE.MOUSE.PAN };

export class SceneView {
  readonly renderer: THREE.WebGLRenderer;
  readonly scene = new THREE.Scene();
  readonly camera: THREE.PerspectiveCamera;
  readonly controls: OrbitControls;
  private model: THREE.Mesh | null = null;
  /** üçgen kenarları gölgelendiricide çizilir (ek geometri yok) */
  private wireUniforms = { uWire: { value: 0 } };
  private plate = new THREE.Group();
  private axes = new THREE.Group();
  private buffers: MeshBuffers | null = null;
  private material = new THREE.MeshStandardMaterial({ color: 0xb4b9bf, roughness: 0.55, metalness: 0.08, side: THREE.DoubleSide });
  private opts: SceneOptions = { wireframe: false, smooth: true, plate: true, axes: false, dark: true };
  private observer: ResizeObserver;
  private raf = 0;
  private dirty = true;
  private radius = 50;
  private interaction: Interaction = null;
  private raycaster = new THREE.Raycaster();
  private brush: THREE.Mesh;
  private strokeCount = 0;
  private strokeUniforms = {
    uStroke: { value: Array.from({ length: MAX_STROKE }, () => new THREE.Vector4()) },
    uStrokeCount: { value: 0 },
    uStrokeColor: { value: new THREE.Color() },
    // (merkez, yarıçap); yarıçapı eksi olan engelleyicidir
    uDabs: { value: new THREE.DataTexture(new Float32Array(MAX_DABS * 4), MAX_DABS, 1, THREE.RGBAFormat, THREE.FloatType) },
    uDabCount: { value: 0 },
  };
  private gizmo: Gizmo | null = null;
  private pivot = new THREE.Object3D();
  private pivotBase = new THREE.Vector3();
  private tc: TransformControls;
  /** taşıma aracında model gövdesinden sürükleme */
  /** döndürme halkaları (taşıma ve ölçek `tc` ile) */
  private turner = new RotateGizmo();
  private bodyDrag: { plane: THREE.Plane; start: THREE.Vector3; /** araçsız sürükleme: fare bu noktadan belirgin uzaklaşınca başlar */ from?: { x: number; y: number } } | null = null;
  private cut: { group: THREE.Group; plane: THREE.Object3D; spec: CutPlane } | null = null;
  private cutMove: TransformControls;
  /** kesme düzleminin eğim halkaları: kendi normali çevresinde dönmek anlamsız, Z yok */
  private cutTurn = new RotateGizmo([0, 1]);
  /** halka tutulduğundaki düzlem duruşu */
  private cutFrom = new THREE.Quaternion();
  private highlight: THREE.Mesh;
  private conn: { spec: ConnectorView; group: THREE.Group; section: THREE.Mesh; pins: THREE.Mesh[] } | null = null;
  private connDrag: { i: number; x: number; y: number; moved: boolean } | null = null;
  private clip = new THREE.Plane();
  private pull: { spec: PullView; at: THREE.Object3D } | null = null;
  private pullMove: TransformControls;
  private grabLine: THREE.Line;
  private objects: SceneObject[] = [];
  private selected: number | null = null;
  private outline = new Outline(SELECT_COLOR.dark);
  /** seçili modelin köşe ayraçları; hangi model için kurulduğu `frameOf`ta */
  private frame = new THREE.LineSegments(new THREE.BufferGeometry(), new THREE.LineBasicMaterial({ color: SELECT_COLOR.dark, transparent: true }));
  private frameOf: SceneObject | null = null;
  /** modele tıklanınca (boşluğa tıklanınca null) */
  onSelect: ((i: number | null) => void) | null = null;
  /** Araç yokken model sürüklenerek taşındı (Bambu Studio gibi); null: sürükleme bakışı döndürür */
  onDrag: ((v: Vec3) => Promise<boolean>) | null = null;
  /** seçili model sürüklenirken yalnız onun köşeleri gölgelendiricide taşınır */
  private bigUniforms = { uBig: { value: Array.from({ length: MAX_BIG }, () => new THREE.Vector2()) }, uBigCount: { value: 0 } };
  private partUniforms = { uPart: { value: new THREE.Matrix4() }, uPartRange: { value: new THREE.Vector2(0, 0) } };
  private snapEvent: PointerEvent | null = null;
  private measure: { group: THREE.Group; mid: THREE.Vector3; label: HTMLDivElement } | null = null;
  private region: Set<number> | null = null;
  /** boyanmak üzere seçilen alanlar */
  private picked: THREE.Mesh;
  private pattern: THREE.Mesh<THREE.BufferGeometry, THREE.ShaderMaterial> | null = null;
  private cloud: THREE.Points<THREE.BufferGeometry, THREE.ShaderMaterial> | null = null;
  private cutUniforms = { uCut: { value: 0 } };
  /** eklenecek parçanın önizlemesi */
  private ghost = new THREE.Mesh(new THREE.BufferGeometry(), new THREE.MeshLambertMaterial({ transparent: true, opacity: 0.6, depthWrite: false, flatShading: true }));
  /** parçanın okları (`spec`), tutamacın bağlandığı nokta ve gövdesinden sürükleme */
  private part: PartGizmo | null = null;
  private partAt = new THREE.Object3D();
  private partMove: TransformControls;
  private partSlide: { offset: THREE.Vector3 } | null = null;
  private slideEvent: PointerEvent | null = null;
  /** hamur aracıyla tutulan bölge */
  private clay: { grip: Grip; mesh: THREE.Mesh; uniforms: Record<string, THREE.IUniform>; start: { x: number; y: number }; moved: boolean; sent: boolean; restore: () => void } | null = null;
  private deform: { group: THREE.Group; key: string } | null = null;
  private topo: Topology | null = null;
  private holes: { loops: HoleLoop[]; all: THREE.LineSegments; hot: THREE.LineSegments; over: number } | null = null;
  private hoverEvent: PointerEvent | null = null;
  private rightDown: { x: number; y: number } | null = null;
  /** sağ tık (sürüklemeden); model dışında hit = null */
  onContext: ((h: Hit | null, x: number, y: number) => void) | null = null;
  /** modele çift tık (araç seçili değilken) */
  onDouble: ((h: Hit) => void) | null = null;
  /** kamera değişince (yön küpü) */
  onView: ((camera: THREE.Camera) => void) | null = null;
  private turn = 0;
  private down: { x: number; y: number } | null = null;
  private stroke: Vec3[] | null = null;
  private strokeFaces: number[] = [];

  constructor(private host: HTMLElement) {
    this.renderer = new THREE.WebGLRenderer({ powerPreference: "high-performance", antialias: true, alpha: true, preserveDrawingBuffer: true });
    this.renderer.setPixelRatio(Math.min(window.devicePixelRatio, 2));
    this.renderer.outputColorSpace = THREE.SRGBColorSpace;
    host.appendChild(this.renderer.domElement);
    this.renderer.domElement.style.display = "block";

    // köşe renkleri sRGB bayttır; three doğrusal bekler. Çevrilmezse koyu renkler soluk görünür
    this.material.onBeforeCompile = (sh) => {
      sh.vertexShader = sh.vertexShader.replace(
        "#include <color_vertex>",
        "#include <color_vertex>\n#if defined(USE_COLOR_ALPHA) || defined(USE_COLOR)\n  vColor.rgb = pow(vColor.rgb, vec3(2.2));\n#endif\n  vStrokePos = position;\n  int corner = gl_VertexID % 3;\n  vBary = vec3(corner == 0, corner == 1, corner == 2);"
      );
      Object.assign(sh.uniforms, this.strokeUniforms, this.partUniforms, this.wireUniforms, this.cutUniforms, this.bigUniforms);
      sh.vertexShader =
        "attribute float aHide;\nattribute float aFlip;\nvarying float vFlip;\nvarying vec3 vStrokePos;\nvarying vec3 vBary;\nuniform mat4 uPart;\nuniform vec2 uPartRange;\n" +
        `varying float vBig;\nuniform vec2 uBig[${MAX_BIG}];\nuniform int uBigCount;\n` +
        sh.vertexShader
          .replace("#include <beginnormal_vertex>", "#include <beginnormal_vertex>\n  bool inPart = float(gl_VertexID) >= uPartRange.x && float(gl_VertexID) < uPartRange.y;\n  if (inPart) objectNormal = mat3(uPart) * objectNormal;")
          .replace("#include <begin_vertex>", "#include <begin_vertex>\n  if (inPart) transformed = (uPart * vec4(transformed, 1.0)).xyz;\n  if (aHide > 0.5) transformed = vec3(0.0);\n  vFlip = aFlip;\n  vBig = 0.0;\n  for (int i = 0; i < uBigCount; i++) if (float(gl_VertexID) >= uBig[i].x && float(gl_VertexID) < uBig[i].y) vBig = 1.0;");
      sh.fragmentShader =
        `varying float vBig;\nvarying vec3 vStrokePos;\nvarying vec3 vBary;\nvarying float vFlip;\nuniform float uWire;\nuniform float uCut;\nuniform vec4 uStroke[${MAX_STROKE}];\nuniform int uStrokeCount;\nuniform vec3 uStrokeColor;\nuniform highp sampler2D uDabs;\nuniform int uDabCount;\n` +
        sh.fragmentShader
          .replace(
            "#include <dithering_fragment>",
            `#include <dithering_fragment>
  // kesitte görünen iç yüzler düz renkli: kesilen gövde dolu görünür
  if (uCut > 0.0 && gl_FrontFacing == (vFlip > 0.5)) gl_FragColor = vec4(0.86, 0.5, 0.16, 1.0);
  if (uWire > 0.0) {
    vec3 gx = dFdx(vBary);
    vec3 gy = dFdy(vBary);
    vec3 w = sqrt(gx * gx + gy * gy);
    vec3 a = smoothstep(w * 0.35, w * 1.25, vBary);
    // üçgenler birkaç pikselden küçülünce çizgiler yavaşça solar, yüzey kararmaz
    float line = (1.0 - min(min(a.x, a.y), a.z)) * mix(0.75, 0.2, smoothstep(0.1, 0.9, max(max(w.x, w.y), w.z)));
    float lum = dot(gl_FragColor.rgb, vec3(0.3, 0.59, 0.11));
    gl_FragColor.rgb = mix(gl_FragColor.rgb, lum > 0.24 ? vec3(0.03, 0.05, 0.09) : vec3(0.8), line);
  }`
          )
          .replace(
          "#include <color_fragment>",
          `#include <color_fragment>
  if (vBig > 0.5) diffuseColor.rgb = mix(diffuseColor.rgb, vec3(0.72, 0.07, 0.08), 0.45);
  for (int i = 0; i < ${MAX_DABS}; i++) {
    if (i >= uDabCount) break;
    vec4 dab = texelFetch(uDabs, ivec2(i, 0), 0);
    if (distance(vStrokePos, dab.xyz) <= abs(dab.w)) { diffuseColor.rgb = dab.w > 0.0 ? vec3(0.02, 0.4, 0.14) : vec3(0.7, 0.05, 0.05); break; }
  }
  for (int i = 0; i < ${MAX_STROKE}; i++) {
    if (i >= uStrokeCount) break;
    if (distance(vStrokePos, uStroke[i].xyz) <= uStroke[i].w) { diffuseColor.rgb = uStrokeColor; break; }
  }`
        );
    };

    this.camera = new THREE.PerspectiveCamera(35, 1, 0.1, 100000);
    this.camera.up.set(0, 0, 1);
    this.camera.position.set(100, -120, 90);

    this.controls = new OrbitControls(this.camera, this.renderer.domElement);
    this.controls.enableDamping = true;
    this.controls.dampingFactor = 0.12;
    this.controls.screenSpacePanning = true;
    this.controls.mouseButtons = { ...MOUSE_MAP };
    this.controls.addEventListener("change", () => (this.dirty = true));

    // ışıklar: gökyüzü + kamerayla dönen ana ışık + arka dolgu
    this.scene.add(new THREE.HemisphereLight(0xffffff, 0x505357, 1.4));
    const key = new THREE.DirectionalLight(0xffffff, 1.6);
    key.position.set(0.6, 0.4, 1);
    const fill = new THREE.DirectionalLight(0xffffff, 0.5);
    fill.position.set(-0.8, -0.5, -0.6);
    this.camera.add(key, fill);
    this.scene.add(this.camera, this.plate, this.axes);

    this.brush = new THREE.Mesh(
      new THREE.RingGeometry(0.88, 1, 48),
      new THREE.MeshBasicMaterial({ color: 0xffffff, transparent: true, opacity: 0.9, depthTest: false, side: THREE.DoubleSide })
    );
    this.brush.renderOrder = 10;
    this.brush.visible = false;
    this.scene.add(this.brush);
    this.highlight = new THREE.Mesh(
      new THREE.BufferGeometry(),
      new THREE.MeshBasicMaterial({ color: 0x1fa463, transparent: true, opacity: 0.6, side: THREE.DoubleSide, depthWrite: false, polygonOffset: true, polygonOffsetFactor: -2, polygonOffsetUnits: -2 })
    );
    this.highlight.visible = false;
    this.picked = new THREE.Mesh(
      new THREE.BufferGeometry(),
      new THREE.MeshLambertMaterial({ transparent: true, opacity: 0.92, side: THREE.DoubleSide, depthWrite: false, polygonOffset: true, polygonOffsetFactor: -4, polygonOffsetUnits: -4 })
    );
    this.picked.visible = false;
    // gömülü kısım da soluk görünsün: aynı gövde bir de derinlik sınaması olmadan çizilir
    const inner = new THREE.Mesh(this.ghost.geometry, new THREE.MeshBasicMaterial({ transparent: true, opacity: 0.22, depthTest: false, depthWrite: false }));
    inner.renderOrder = 3;
    this.ghost.renderOrder = 2;
    this.ghost.add(inner);
    this.ghost.visible = this.ghost.matrixAutoUpdate = false;
    this.scene.add(this.ghost);
    // vurgunun üstünde: tıklanan alan hemen boya renginde görünür
    this.picked.renderOrder = 1;
    this.frame.matrixAutoUpdate = this.frame.frustumCulled = false;
    // saydam tablanın üstüne çizilir
    this.frame.renderOrder = 2;
    this.frame.visible = false;
    this.scene.add(this.highlight, this.picked, this.pivot, this.frame, this.turner.group, this.cutTurn.group);
    const el = this.renderer.domElement;
    this.tc = this.makeControls("translate", 1);
    this.cutMove = this.makeControls("translate", 0.75);
    this.tc.addEventListener("objectChange", () => this.pivotChanged(true));
    this.tc.addEventListener("mouseUp", () => this.commitGizmo());
    // kesme düzlemi: ok yalnız normal yönünde kaydırır
    this.cutMove.showX = this.cutMove.showY = false;
    this.pullMove = this.makeControls("translate", 0.8);
    this.pullMove.showX = this.pullMove.showY = false;
    this.pullMove.setSpace("local");
    this.pullMove.addEventListener("objectChange", () => this.pullChanged());
    this.pullMove.addEventListener("mouseUp", () => this.commitPull());
    this.scene.add(this.partAt);
    this.partMove = this.makeControls("translate", 0.9);
    this.partMove.setSpace("local");
    const moved = (done: boolean) => {
      const p = this.part;
      if (!p) return;
      const d = this.partAt.position.clone().sub(p.at).applyQuaternion(p.axes.clone().invert());
      p.onMove(d.toArray(), done);
    };
    this.partMove.addEventListener("objectChange", () => moved(false));
    this.partMove.addEventListener("mouseUp", () => moved(true));
    this.grabLine = new THREE.Line(new THREE.BufferGeometry().setFromPoints([new THREE.Vector3(), new THREE.Vector3()]), new THREE.LineBasicMaterial({ color: 0x1fa463, depthTest: false }));
    this.grabLine.visible = this.grabLine.frustumCulled = false;
    this.grabLine.renderOrder = 11;
    this.scene.add(this.grabLine);
    this.cutMove.setSpace("local");
    this.cutMove.addEventListener("objectChange", () => this.cutChanged());
    el.addEventListener("pointerdown", (e) => this.onDown(e));
    el.addEventListener("pointermove", (e) => this.onMove(e));
    el.addEventListener("pointerup", (e) => this.onUp(e));
    el.addEventListener("dblclick", (e) => {
      const h = !this.interaction && this.hit(e as unknown as PointerEvent);
      if (h) this.onDouble?.(h);
    });
    el.addEventListener("pointercancel", () => this.cancelDrag());
    el.addEventListener("contextmenu", (e) => e.preventDefault());
    // Bambu Studio'daki gibi Ctrl + tekerlek fırça boyunu değiştirir ([ ] tuşlarıyla aynı yol)
    el.addEventListener(
      "wheel",
      (e) => {
        if (!e.ctrlKey || (this.interaction?.kind !== "paint" && this.interaction?.kind !== "clay")) return;
        e.preventDefault();
        e.stopImmediatePropagation();
        window.dispatchEvent(new KeyboardEvent("keydown", { key: e.deltaY < 0 ? "]" : "[" }));
      },
      { capture: true, passive: false }
    );
    el.addEventListener("pointerleave", () => {
      this.brush.visible = false;
      this.hoverEvent = this.snapEvent = null;
      const i = this.interaction;
      this.showCentre(null);
      if ((i?.kind === "pick" || (i?.kind === "paint" && i.area)) && !this.pull) {
        this.setHighlight(null);
        if (i.kind === "pick") i.onHover?.(null);
      }
      this.dirty = true;
    });

    this.observer = new ResizeObserver(() => this.resize());
    this.observer.observe(host);
    this.resize();
    const loop = () => {
      this.raf = requestAnimationFrame(loop);
      // yüzey vurgusu kare başına en çok bir kez hesaplanır
      if (this.hoverEvent) {
        const e = this.hoverEvent;
        this.hoverEvent = null;
        const i = this.interaction;
        const h = i?.kind === "hole" || i?.kind === "rest" ? null : this.pickAt(e);
        if (i?.kind === "pick" && i.centre) this.showCentre(this.relief?.visible ? null : (h?.centre ?? null));
        if (i?.kind === "rest") this.hoverRest(this.restAt(e));
        // önizleme dururken vurgu özgün yüzeye göre olurdu: sonucun üstünde yanlış yer boyanır
        if (this.relief?.visible && i?.kind !== "hole") this.setHighlight(null);
        else if (i?.kind === "hole") this.hoverHole(this.holeAt(e));
        else if (i?.kind === "pick" && i.onHover) i.onHover(h);
        else if (i?.kind === "pick" && i.centre && !i.highlight && !i.area) this.setHighlight(null);
        else if (h && (i?.kind === "pick" || i?.kind === "paint") && i.area) this.showFaces(i.area(h));
        else this.setHighlight(h?.face ?? null, i?.kind === "pick" ? i.edge : undefined);
      }
      if (this.slideEvent) {
        const e = this.slideEvent;
        this.slideEvent = null;
        const h = this.hit(e);
        if (h && this.partSlide && this.part) this.part.onSlide(this.surfaceNear(h.point.clone().sub(this.partSlide.offset), h.normal) ?? h);
      }
      if (this.snapEvent) {
        const e = this.snapEvent;
        this.snapEvent = null;
        const h = this.pickAt(e);
        this.showSnap(h);
        this.showCentre(h?.centre ?? null);
      }
      if (this.controls.update() || this.dirty) {
        // önizlemede ve parça sürüklenirken çizgiler eski yerde kalırdı
        if (this.openLines) this.openLines.visible = !this.relief?.visible && this.partUniforms.uPartRange.value.y === 0;
        this.aimClip();
        this.placeMeasure();
        this.onView?.(this.camera);
        for (const g of [this.turner, this.cutTurn]) g.update(this.camera, this.renderer.domElement.clientHeight);
        this.renderer.render(this.scene, this.camera);
        if (this.model?.visible) this.outline.render(this.renderer, this.model, this.camera, this.cutting ? this.clip : null);
        this.dirty = false;
      }
    };
    loop();
  }

  dispose() {
    this.outline.dispose();
    this.turner.dispose();
    this.cutTurn.dispose();
    this.frame.geometry.dispose();
    this.frame.material.dispose();
    cancelAnimationFrame(this.raf);
    cancelAnimationFrame(this.turn);
    this.observer.disconnect();
    this.setMeasure(null);
    this.setGhost(null);
    this.setSupports(null);
    this.setPattern(null);
    this.setDeform(null);
    this.showRests([]);
    this.clearModel();
    for (const c of [this.tc, this.cutMove, this.pullMove, this.partMove]) c.dispose();
    this.controls.dispose();
    this.renderer.dispose();
    this.renderer.domElement.remove();
  }

  private resize() {
    const w = Math.max(1, this.host.clientWidth);
    const h = Math.max(1, this.host.clientHeight);
    this.renderer.setSize(w, h, false);
    this.renderer.domElement.style.width = `${w}px`;
    this.renderer.domElement.style.height = `${h}px`;
    this.camera.aspect = w / h;
    this.camera.updateProjectionMatrix();
    this.dirty = true;
  }

  private openLines: THREE.Group | null = null;
  private drawOpenEdges() {
    if (this.openLines) {
      this.scene.remove(this.openLines);
      for (const o of this.openLines.children as THREE.Mesh[]) {
        o.geometry.dispose();
        (o.material as THREE.Material).dispose();
      }
      this.openLines = null;
    }
    const nb = this.opts.openEdges && this.buffers?.indices.length ? this.topology()?.nb : null;
    if (nb) this.openLines = openEdgeLines(this.buffers!, nb, this.skipped());
    if (this.openLines) this.scene.add(this.openLines);
    this.clipLines();
    this.dirty = true;
  }

  private clipLines() {
    for (const o of (this.openLines?.children ?? []) as THREE.Mesh[]) {
      const m = o.material as THREE.Material;
      const planes = this.material.clippingPlanes;
      // kaydırıcı sürüklenirken her adımda yeniden derlenmesin
      if (!m.clippingPlanes !== !planes) m.needsUpdate = true;
      m.clippingPlanes = planes;
    }
  }

  private clearModel() {
    if (this.model) {
      this.scene.remove(this.model);
      this.model.geometry.dispose();
    }
    this.cloud?.geometry.dispose();
    this.cloud?.material.dispose();
    this.cloud = null;
    this.model = null;
  }

  setOptions(o: Partial<SceneOptions>) {
    const prev = this.opts;
    this.opts = { ...prev, ...o };
    // çok büyük ağ köşe paylaşır; üçgen çizgisi için açılması gerekir
    const open = this.opts.wireframe && !prev.wireframe && !!this.model?.geometry.index;
    if ((prev.smooth !== this.opts.smooth || open) && this.buffers) this.build();
    this.wireUniforms.uWire.value = this.opts.wireframe ? 1 : 0;
    if (prev.openEdges !== this.opts.openEdges) this.drawOpenEdges();
    this.plate.visible = this.opts.plate || !!this.opts.bed;
    this.axes.visible = this.opts.axes;
    if (prev.dark !== this.opts.dark) {
      const c = this.opts.dark ? SELECT_COLOR.dark : SELECT_COLOR.light;
      this.outline.setColor(c);
      this.frame.material.color.set(c);
    }
    if (prev.bed?.join() !== this.opts.bed?.join() || prev.dark !== this.opts.dark || prev.fixedPlate !== this.opts.fixedPlate) this.buildPlate();
    this.dirty = true;
  }

  /** Tabladaki modeller ve seçim; `setMesh`'ten önce verilir */
  setObjects(objects: SceneObject[], selected: number | null) {
    this.objects = objects;
    this.selected = selected;
  }

  private hiddenSet = new Set<number>();
  /** Ekranda gizlenen modeller; çizilmez ve tıklanmaz */
  setHidden(list: number[], redraw = true) {
    this.hiddenSet = new Set(list);
    if (!redraw || !this.model) return;
    if (this.cloud) this.build();
    this.showParts();
    this.drawOpenEdges();
    this.dirty = true;
  }
  /** gizli modellerin yüzleri: [ilk, son) */
  private skipped(): [number, number][] {
    return [...this.hiddenSet].filter((i) => i < this.objects.length).map((i) => this.faceRange(i));
  }
  /** önizlemedeki modellerin yüz sayıları */
  private reliefParts: number[] | null = null;
  private showParts() {
    const show = (mesh: THREE.Mesh | null, faces: number[]) => {
      if (!mesh) return;
      const geo = mesh.geometry;
      geo.clearGroups();
      const some = faces.some((_, i) => this.hiddenSet.has(i));
      mesh.material = some ? [this.material] : this.material;
      if (!some) return;
      let at = 0;
      faces.forEach((n, i) => {
        if (n && !this.hiddenSet.has(i)) geo.addGroup(at * 3, n * 3, 0);
        at += n;
      });
    };
    show(this.model, this.objects.map((o) => o.faces));
    // önizlemede model sayısı değiştiyse hangisinin gizli olduğu bilinmez
    show(this.relief, this.reliefParts?.length === this.objects.length ? this.reliefParts : []);
  }

  private centres: Centre[] = [];
  private centresOf: MeshBuffers | null = null;
  private centresReady: Promise<unknown> = Promise.resolve();
  /** merkez listesini getirir: (model sırası, merkez) */
  loadCentres: (() => Promise<[number, Centre][]>) | null = null;
  private wantCentres() {
    const b = this.buffers;
    if (!b?.indices.length || this.centresOf === b || !this.loadCentres) return;
    this.centresOf = b;
    this.centres = [];
    this.centresReady = this.loadCentres()
      .then((l) => {
        if (this.buffers === b) this.centres = l.map(([, c]) => c);
      })
      .catch(() => {});
  }
  /** Ekranın bu yerinden görünen açıklığın ortası */
  async centreAt(x: number, y: number): Promise<Hit | null> {
    this.wantCentres();
    await this.centresReady;
    const e = { clientX: x, clientY: y } as PointerEvent;
    const h = this.centreHit(e, this.hit(e), "in");
    return h?.centre?.open ? h : null;
  }
  private centreHit(e: PointerEvent, h: Hit | null, mode: CentreMode): Hit | null {
    if (!this.centres.length || this.centresOf !== this.buffers) return null;
    this.aim(e);
    const { origin, direction } = this.raycaster.ray;
    const el = this.renderer.domElement;
    const box = el.getBoundingClientRect();
    const px = (p: ArrayLike<number>) => {
      const v = new THREE.Vector3(p[0], p[1], p[2]).project(this.camera);
      return Math.hypot(((v.x + 1) / 2) * box.width - (e.clientX - box.left), ((1 - v.y) / 2) * box.height - (e.clientY - box.top));
    };
    const skip = this.skipped();
    const list = skip.length || this.cutting ? this.centres.filter((c) => !skip.some(([a, b]) => c.face >= a && c.face < b) && !(this.cutting && this.clip.distanceToPoint(new THREE.Vector3(...c.at)) < 0)) : this.centres;
    const c = centreUnder(list, origin.toArray(), direction.toArray(), h ? (h.raw ?? h.point).distanceTo(origin) : Infinity, px, mode, this.radius * 1e-4 + 0.02);
    if (!c) return null;
    // yapışılan köşe daha yakınsa o kalır
    if (h?.raw && px(h.point.toArray()) < px(c.at)) return null;
    return { face: c.face, point: new THREE.Vector3(...c.at), normal: new THREE.Vector3(...c.normal), centre: c };
  }
  /** Yer seçen araçta fare altındaki yer: önce merkez, yoksa yüzey */
  private pickAt(e: PointerEvent): Hit | null {
    const i = this.interaction;
    const h = i?.kind === "pick" && i.snap ? this.hitSnap(e) : this.hit(e);
    return (i?.kind === "pick" && i.centre && this.centreHit(e, h, i.centre)) || h;
  }
  private centreMark: THREE.Group | null = null;
  private marked: Centre | null = null;
  /** Oturulan merkezin çevresi ve artısı */
  private showCentre(c: Centre | null) {
    if (this.marked === c) return;
    this.marked = c;
    this.dirty = true;
    if (this.centreMark) {
      this.scene.remove(this.centreMark);
      for (const o of this.centreMark.children as THREE.Line[]) {
        o.geometry.dispose();
        (o.material as THREE.Material).dispose();
      }
      this.centreMark = null;
    }
    if (!c) return;
    const mat = () => new THREE.LineBasicMaterial({ color: 0x1fa463, depthTest: false, transparent: true });
    const at = new THREE.Vector3(...c.at);
    const x = new THREE.Vector3(...c.outline[0]).sub(at).normalize();
    const y = new THREE.Vector3(...c.normal).cross(x);
    const arm = Math.min(...c.size) * 0.18;
    const cross = [x, y].flatMap((d) => [at.clone().addScaledVector(d, -arm), at.clone().addScaledVector(d, arm)]);
    this.centreMark = new THREE.Group().add(
      new THREE.LineLoop(new THREE.BufferGeometry().setFromPoints(c.outline.map((p) => new THREE.Vector3(...p))), mat()),
      new THREE.LineSegments(new THREE.BufferGeometry().setFromPoints(cross), mat())
    );
    for (const o of this.centreMark.children) o.renderOrder = 11;
    this.scene.add(this.centreMark);
  }

  /** Seçimi değiştirir; null: hepsi */
  /** seçili model; null: hepsi */
  chosen() {
    return this.selected;
  }

  setSelected(i: number | null) {
    if (this.selected === i) return;
    this.selected = i;
    this.placeGizmo();
  }

  /** Birleşik yüz numarasının modeli */
  objectAt(face: number): number | null {
    for (let i = 0; i < this.objects.length; i++) {
      face -= this.objects[i].faces;
      if (face < 0) return i;
    }
    return null;
  }

  /** Seçili modelin, seçim yoksa hepsinin kutusu */
  private activeBox(): THREE.Box3 | null {
    const o = this.selected != null ? this.objects[this.selected] : null;
    if (o && this.model) return new THREE.Box3(new THREE.Vector3(...o.min), new THREE.Vector3(...o.max));
    return this.model?.geometry.boundingBox ?? null;
  }

  private select(i: number | null) {
    if (i === this.selected) return;
    this.setSelected(i);
    this.onSelect?.(i);
  }

  /** Yeni ağ: geometri kurulur, tabla modele göre ölçeklenir, kamera sığdırılır */
  setMesh(b: MeshBuffers, refit = true) {
    this.buffers = b;
    this.topo = null;
    this.framed = false;
    this.setRelief(null);
    if (!this.stroke) this.clearStroke();
    this.setHighlight(null);
    this.setPicked(null);
    if (this.deform) this.setDeform(null);
    this.clearClay();
    this.build();
    this.buildPlate();
    this.showCentre(null);
    if (this.interaction?.kind === "pick" && this.interaction.centre) this.wantCentres();
    if (refit) this.setView("iso");
  }

  clear() {
    this.setRelief(null);
    this.clearClay();
    this.setObjects([], null);
    this.buffers = null;
    this.topo = null;
    this.showHoles(false);
    this.setHighlight(null);
    this.clearModel();
    this.placeGizmo();
    this.dirty = true;
  }

  /** Uygulanmamış işlemin sonucu: modelin yerinde görünür, seçim ve fare özgün modelde kalır */
  private relief: THREE.Mesh | null = null;
  setRelief(b: MeshBuffers | null, parts: number[] | null = null) {
    this.reliefParts = parts;
    this.showCentre(null);
    // önizlemede parça yer değiştirir: seçilen yuvarlaklar havada kalmasın
    this.rounds.visible = !b;
    if (this.relief) {
      this.scene.remove(this.relief);
      this.relief.geometry.dispose();
      this.relief = null;
    }
    if (b) {
      this.relief = new THREE.Mesh(this.geometry(b), this.material);
      this.scene.add(this.relief);
      this.showParts();
    }
    this.frameRelief(this.relief);
    this.showRelief(!!b);
  }
  private framed = false;
  /** Sonuç modelden belirgin büyük bir yere yayılıyorsa (ör. parçalar yan yana dizildi) kamera yönü aynı kalarak uzaklaşır */
  private frameRelief(m: THREE.Mesh | null) {
    const now = this.model?.geometry.boundingSphere;
    const s = m ? (m.geometry.computeBoundingSphere(), m.geometry.boundingSphere) : this.framed ? now : null;
    // bozuk sonuç kamerayı da bozup görüntüyü siler
    if (!s || !now || !Number.isFinite(s.radius + s.center.lengthSq()) || (m && s.center.distanceTo(now.center) + s.radius < 1.3 * now.radius)) return;
    this.framed = !!m;
    cancelAnimationFrame(this.turn);
    const fov = (this.camera.fov * Math.PI) / 180;
    const dist = (s.radius / Math.sin(Math.min(fov, fov * this.camera.aspect) / 2)) * 1.08;
    const dir = this.camera.position.clone().sub(this.controls.target).normalize();
    this.controls.target.copy(s.center);
    this.camera.position.copy(s.center).addScaledVector(dir, dist);
    this.controls.update();
  }

  /** false: önizleme dururken özgün model gösterilir */
  showRelief(on: boolean) {
    const r = on && this.relief;
    if (this.relief) this.relief.visible = on;
    if (this.model) this.model.visible = !r;
    // sonucun yüz numaraları başkadır
    if (r) this.bigUniforms.uBigCount.value = 0;
    else this.markBig(this.opts.bed ?? null);
    if (this.cuts) this.cuts.group.visible = !r;
    // kırmızı/yeşil özgün model içindir; sonuç gösterilirken nötr
    for (const o of this.plate.children) if (o.userData.bed) ((o as THREE.LineSegments).material as THREE.LineBasicMaterial).color.set(r ? 0x9aa0a6 : o.userData.bed);
    if (this.pattern) this.pattern.visible = !r;
    if (r) {
      this.picked.visible = false;
      this.setHighlight(null);
    }
    const colored = r ? !!r.geometry.getAttribute("color") : !!this.buffers?.colors;
    if (this.material.vertexColors !== colored) {
      this.material.vertexColors = colored;
      this.material.color.set(colored ? 0xffffff : 0xb4b9bf);
      this.material.needsUpdate = true;
    }
    this.dirty = true;
  }

  private build() {
    const b = this.buffers;
    if (!b) return;
    this.clearModel();
    this.flipped = null;
    const geo = this.geometry(b);
    this.material.vertexColors = !!b.colors;
    this.material.color.set(b.colors ? 0xffffff : 0xb4b9bf);
    this.material.needsUpdate = true;
    this.model = new THREE.Mesh(geo, this.material);
    this.scene.add(this.model);
    this.showParts();
    this.buildCloud();
    if (this.cutting) this.markFlipped();

    if (this.holes) this.showHoles(true);
    this.drawOpenEdges();
    const s = geo.boundingSphere!;
    this.radius = Math.max(s.radius, 1);
    this.placeGizmo();
    if (this.relief) this.showRelief(this.relief.visible);
    this.dirty = true;
  }

  private geometry(b: MeshBuffers): THREE.BufferGeometry {
    let geo = new THREE.BufferGeometry();
    // keskin kenarlı (CAD) modeller düz, organik modeller yumuşak görünsün: 30° kırışık normaller
    const crease = this.opts.smooth && b.indices.length / 3 <= CREASE_LIMIT;
    geo.setAttribute("position", new THREE.BufferAttribute(b.positions, 3));
    if (b.colors && !b.faceColors) geo.setAttribute("color", new THREE.BufferAttribute(b.colors, 4, true));
    geo.setIndex(new THREE.BufferAttribute(b.indices, 1));
    const view = b.view;
    if (b.colors && b.faceColors && !crease) {
      // yüz rengi: köşeler paylaşılmaz, renk komşu yüze bulaşmaz
      geo = geo.toNonIndexed();
      geo.setAttribute("color", new THREE.BufferAttribute(cornerColors(b.indices, b.colors, true), 4, true));
    }
    if (crease) {
      // arka planda hazırlandıysa beklenmez
      const g = view?.position ? view : { ...creased(b.positions, b.indices, Math.cos(Math.PI / 6)), color: b.colors && cornerColors(b.indices, b.colors, b.faceColors) };
      if (g.color) geo.setAttribute("color", new THREE.BufferAttribute(g.color, 4, true));
      geo.setIndex(null);
      geo.setAttribute("position", new THREE.BufferAttribute(g.position!, 3));
      geo.setAttribute("normal", new THREE.BufferAttribute(g.normal, 3));
    } else if (this.opts.smooth) {
      if (geo.index) geo.setAttribute("normal", new THREE.BufferAttribute(view && !view.position ? view.normal : smoothNormals(b.positions, b.indices), 3));
      else geo.computeVertexNormals();
      if (this.opts.wireframe && geo.index) geo = geo.toNonIndexed();
    } else {
      if (geo.index) geo = geo.toNonIndexed();
      geo.computeVertexNormals();
    }
    // kutu paylaşılan köşelerden: açılmış geometride altı kat az iş
    const box = new THREE.Box3().setFromArray(b.positions);
    geo.boundingBox = box;
    geo.boundingSphere = box.isEmpty() ? new THREE.Sphere() : box.getBoundingSphere(new THREE.Sphere());
    return geo;
  }

  /** Üçgeni olmayan modeller nokta olarak çizilir; modelin çocuğudur, onunla birlikte taşınır */
  private buildCloud() {
    const b = this.buffers!;
    const model = this.model!;
    if (!this.objects.some((o) => !o.faces && o.vertices)) return;
    const geo = new THREE.BufferGeometry().setAttribute("position", new THREE.BufferAttribute(b.positions, 3));
    const colored = !!b.colors && !b.faceColors;
    if (colored) geo.setAttribute("color", new THREE.BufferAttribute(b.colors!, 4, true));
    let [at, n, area] = [0, 0, 0];
    const ids: number[][] = [];
    const box = new THREE.Box3();
    for (const [i, o] of this.objects.entries()) {
      if (!o.faces && !this.hiddenSet.has(i)) {
        ids.push([at, o.vertices]);
        n += o.vertices;
        const [x, y, z] = [0, 1, 2].map((k) => o.max[k] - o.min[k]);
        area += 2 * (x * y + y * z + z * x);
      }
      at += o.vertices;
      box.expandByPoint(new THREE.Vector3(...o.min)).expandByPoint(new THREE.Vector3(...o.max));
    }
    if (n < at) {
      const index = new Uint32Array(n);
      let k = 0;
      for (const [from, count] of ids) for (let i = 0; i < count; i++) index[k++] = from + i;
      geo.setIndex(new THREE.BufferAttribute(index, 1));
    }
    const mat = new THREE.ShaderMaterial({
      uniforms: {
        uPart: this.partUniforms.uPart,
        uRange: { value: new THREE.Vector2() },
        uZ: { value: new THREE.Vector2(box.min.z, box.max.z) },
        uSize: { value: Math.sqrt(area / Math.max(n, 1)) },
        uScale: { value: 1 },
        uColored: { value: colored ? 1 : 0 },
        uNear: { value: 0 },
        uFar: { value: 1 },
      },
      vertexShader: CLOUD_VERTEX,
      fragmentShader: CLOUD_FRAGMENT,
    });
    this.cloud = new THREE.Points(geo, mat);
    this.cloud.frustumCulled = false;
    const sphere = box.getBoundingSphere(new THREE.Sphere());
    this.cloud.onBeforeRender = (r, _s, cam) => {
      const h = r.getRenderTarget()?.height ?? r.domElement.height;
      const d = cam.getWorldPosition(new THREE.Vector3()).distanceTo(sphere.center);
      const u = mat.uniforms;
      u.uScale.value = h / 2;
      u.uNear.value = d - sphere.radius;
      u.uFar.value = d + sphere.radius;
      mat.uniformsNeedUpdate = true;
    };
    model.add(this.cloud);
    // üçgensiz geometrinin kutusu noktaları kapsamaz
    model.geometry.boundingBox = box;
    model.geometry.boundingSphere = sphere;
  }

  /** Tablaya hiçbir duruşta (çeyrek dönüş dahil) sığmayan modelleri işaretler */
  private markBig(bed: Vec3 | null): boolean {
    const box = this.model?.geometry.boundingBox;
    const u = this.bigUniforms;
    u.uBigCount.value = 0;
    if (!bed || !box) return false;
    const fits = (d: number[]) => d[2] <= bed[2] + 0.01 && ((d[0] <= bed[0] + 0.01 && d[1] <= bed[1] + 0.01) || (d[0] <= bed[1] + 0.01 && d[1] <= bed[0] + 0.01));
    const list = this.objects.length ? this.objects.map((o, i) => ({ d: [0, 1, 2].map((k) => o.max[k] - o.min[k]), r: this.faceRange(i) })) : [{ d: box.getSize(new THREE.Vector3()).toArray(), r: this.faceRange(null) }];
    const big = list.filter((o) => !fits(o.d)).slice(0, MAX_BIG);
    big.forEach((o, i) => u.uBig.value[i].set(o.r[0] * 3, o.r[1] * 3));
    // köşe paylaşan ağda numaralar yüze göre değildir: hepsi sığmıyorsa bütünü boyanır
    if (this.model?.geometry.index) {
      if (big.length === list.length) u.uBig.value[0].set(0, 1e9);
      else return big.length > 0;
    }
    u.uBigCount.value = big.length;
    return big.length > 0;
  }

  private buildPlate() {
    for (const g of [this.plate, this.axes]) {
      g.children.forEach((c) => {
        const m = c as THREE.Mesh;
        m.geometry?.dispose();
        (m.material as THREE.Material)?.dispose();
      });
      g.clear();
    }
    const box = this.model?.geometry.boundingBox;
    const fixed = !!this.opts.fixedPlate;
    const size = !box
      ? 100
      : fixed
        ? Math.max(Math.abs(box.min.x), Math.abs(box.max.x), Math.abs(box.min.y), Math.abs(box.max.y), 30) * 2
        : Math.max(box.max.x - box.min.x, box.max.y - box.min.y);
    // tabla: 10'un katı, modelin en az 1.6 katı
    const step = size > 400 ? 50 : size > 100 ? 10 : size > 20 ? 5 : 1;
    const bed = this.opts.bed;
    const span = Math.max(Math.ceil((Math.max(size * 1.6, bed ? Math.max(bed[0], bed[1]) * 1.1 : 0)) / (step * 10)) * step * 10, step * 10);
    const z = box && !fixed ? box.min.z : 0;
    const cx = box && !fixed ? (box.min.x + box.max.x) / 2 : 0;
    const cy = box && !fixed ? (box.min.y + box.max.y) / 2 : 0;
    const dark = this.opts.dark;

    const base = new THREE.Mesh(
      new THREE.PlaneGeometry(span, span),
      new THREE.MeshBasicMaterial({ color: dark ? 0x2a2c30 : 0xdfe2e5, transparent: true, opacity: 0.7, depthWrite: false })
    );
    const grid = new THREE.GridHelper(span, span / step, dark ? 0x4a4d53 : 0xb9bdc3, dark ? 0x34363b : 0xcfd2d6);
    grid.rotation.x = Math.PI / 2;
    for (const o of [base, grid]) {
      o.position.set(cx, cy, z - span * 0.0005);
      o.renderOrder = -1;
      this.plate.add(o);
    }
    if (bed) {
      const big = this.markBig(bed);
      const [x, y, h] = [bed[0] / 2, bed[1] / 2, bed[2]];
      const at = (sx: number, sy: number, up: number) => new THREE.Vector3(cx + sx * x, cy + sy * y, z + up);
      const corners = [[-1, -1], [1, -1], [1, 1], [-1, 1]];
      const color = big ? 0xe5484d : 0x1fa463;
      const lines = (pts: THREE.Vector3[], opacity: number) => {
        const l = new THREE.LineSegments(new THREE.BufferGeometry().setFromPoints(pts), new THREE.LineBasicMaterial({ color, transparent: true, opacity, depthWrite: false }));
        l.userData.bed = color;
        this.plate.add(l);
      };
      const ring = (up: number) => corners.flatMap((c, i) => [at(c[0], c[1], up), at(corners[(i + 1) % 4][0], corners[(i + 1) % 4][1], up)]);
      lines(ring(0), 1);
      lines([...ring(h), ...corners.flatMap((c) => [at(c[0], c[1], 0), at(c[0], c[1], h)])], 0.35);
    } else this.markBig(null);
    this.plate.visible = this.opts.plate || !!bed;

    const len = Math.max(size * 0.6, 10);
    const ax = new THREE.AxesHelper(len);
    ax.position.set(box && !fixed ? box.min.x : 0, box && !fixed ? box.min.y : 0, z);
    this.axes.add(ax);
    this.axes.visible = this.opts.axes;
    this.dirty = true;
  }

  /** Kamera hazır yönlerden birine bakar ve modeli sığdırır */
  setView(v: ViewName) {
    cancelAnimationFrame(this.turn);
    const target = this.model?.geometry.boundingSphere?.center.clone() ?? new THREE.Vector3();
    const dir = new THREE.Vector3(...VIEW_DIRS[v]).normalize();
    const fov = (this.camera.fov * Math.PI) / 180;
    const fit = Math.min(fov, fov * this.camera.aspect);
    const dist = (this.radius / Math.sin(fit / 2)) * 1.08;
    this.camera.position.copy(target).addScaledVector(dir, dist);
    this.camera.near = Math.max(dist / 1000, 0.01);
    this.camera.far = dist * 100;
    this.camera.updateProjectionMatrix();
    this.controls.target.copy(target);
    this.controls.update();
    this.dirty = true;
  }

  /** Bakış noktası ve uzaklık aynı kalarak kamera `dir` yönüne kısa bir hareketle döner */
  lookFrom(dir: THREE.Vector3) {
    cancelAnimationFrame(this.turn);
    const c = this.controls.target;
    const at = (d: THREE.Vector3) => {
      const l = Math.hypot(d.x, d.y);
      // tam tepede yön belirsizdir: ön taraf aşağıda kalsın
      return { az: l < 1e-3 * d.length() ? -Math.PI / 2 : Math.atan2(d.y, d.x), el: Math.atan2(d.z, l) };
    };
    const off = this.camera.position.clone().sub(c);
    const r = off.length();
    const [a, b] = [at(off), at(dir)];
    const top = Math.PI / 2 - 1e-4;
    b.el = Math.min(top, Math.max(-top, b.el));
    const da = Math.atan2(Math.sin(b.az - a.az), Math.cos(b.az - a.az));
    const t0 = performance.now();
    const step = () => {
      const k = Math.min(1, (performance.now() - t0) / 280);
      const s = 1 - (1 - k) ** 3;
      const [az, el] = [a.az + da * s, a.el + (b.el - a.el) * s];
      this.camera.position.set(c.x + r * Math.cos(el) * Math.cos(az), c.y + r * Math.cos(el) * Math.sin(az), c.z + r * Math.sin(el));
      this.controls.update();
      this.dirty = true;
      if (k < 1) this.turn = requestAnimationFrame(step);
    };
    step();
  }

  /** Yön küpünün okları: yanlara 90°, yukarı aşağı 45° adım; hazır yönlere oturur */
  turnBy(side: number, up: number) {
    const d = this.camera.position.clone().sub(this.controls.target);
    const [q, e] = [Math.PI / 2, Math.PI / 4];
    let az = Math.atan2(d.y, d.x);
    let el = Math.asin(THREE.MathUtils.clamp(d.z / (d.length() || 1), -1, 1));
    if (side) az += side * q;
    // tam adımda değilse önce sıradaki adıma
    if (up) el = THREE.MathUtils.clamp((up > 0 ? Math.floor(el / e + 0.02) + 1 : Math.ceil(el / e - 0.02) - 1) * e, -q, q);
    // tepede de yatay yön korunsun
    el = THREE.MathUtils.clamp(el, -q + 2e-3, q - 2e-3);
    this.lookFrom(new THREE.Vector3(Math.cos(el) * Math.cos(az), Math.cos(el) * Math.sin(az), Math.sin(el)));
  }

  /** Bakış noktası çevresinde döndürür (radyan; küpten sürükleme) */
  orbit(dx: number, dy: number) {
    cancelAnimationFrame(this.turn);
    const c = this.controls.target;
    const off = this.camera.position.clone().sub(c);
    const r = off.length();
    const az = Math.atan2(off.y, off.x) - dx;
    const el = Math.min(1.5706, Math.max(-1.5706, Math.asin(off.z / r) + dy));
    this.camera.position.set(c.x + r * Math.cos(el) * Math.cos(az), c.y + r * Math.cos(el) * Math.sin(az), c.z + r * Math.sin(el));
    this.controls.update();
    this.dirty = true;
  }

  // ---------------------------------------------------------------- düzenleme etkileşimi

  setInteraction(i: Interaction) {
    if (!this.clay?.sent) this.clearClay();
    this.interaction = i;
    if (i?.kind !== "draw") this.clearDrawing();
    this.showRests(i?.kind === "rest" ? i.list : []);
    this.stroke = null;
    this.clearStroke();
    this.hoverEvent = this.snapEvent = null;
    this.setHighlight(null);
    this.showCentre(null);
    if (i?.kind === "pick" && i.centre) this.wantCentres();
    // Bambu Studio düzeni: sol döndürür, orta ve sağ kaydırır, tekerlek yakınlaştırır. Fırça modelin üstünde boyar,
    // boşluktan sürükleyince döndürür. Çizim boşlukta da çizdiği için döndürme sağ tuştadır
    this.controls.mouseButtons = i?.kind === "draw"
      ? { LEFT: -1 as unknown as THREE.MOUSE, MIDDLE: THREE.MOUSE.PAN, RIGHT: THREE.MOUSE.ROTATE }
      : { ...MOUSE_MAP };
    this.brush.visible = this.grabLine.visible = false;
    this.renderer.domElement.style.cursor = i ? "crosshair" : "";
    this.dirty = true;
  }

  private aim(e: PointerEvent) {
    const r = this.renderer.domElement.getBoundingClientRect();
    const ndc = new THREE.Vector2(((e.clientX - r.left) / r.width) * 2 - 1, -((e.clientY - r.top) / r.height) * 2 + 1);
    this.raycaster.setFromCamera(ndc, this.camera);
  }

  private hit(e: PointerEvent): Hit | null {
    if (!this.model) return null;
    this.aim(e);
    const ray = this.raycaster.ray;
    if (this.cutting) {
      // gizlenen yandaki yüzey seçilemez: ışın kesit düzleminden başlar
      const d = this.clip.distanceToPoint(ray.origin);
      const v = this.clip.normal.dot(ray.direction);
      if (d < 0) {
        if (v <= 0) return null;
        ray.origin.addScaledVector(ray.direction, -d / v + this.radius * 1e-6);
      }
    }
    const h = this.hitModel();
    if (!h || !this.cutting) return h;
    if (this.clip.distanceToPoint(h.point) < 0) return null;
    // dolu kesitte yüzün içi kesit yüzeyi olarak görünür, arkasındaki yüz seçilmez
    return this.cutUniforms.uCut.value && this.innerSide(h.face, ray.direction) ? null : h;
  }

  private innerSide(f: number, dir: THREE.Vector3): boolean {
    const { positions: P, indices: I } = this.buffers!;
    const at = (k: number) => new THREE.Vector3().fromArray(P, I[f * 3 + k] * 3);
    return new THREE.Triangle(at(0), at(1), at(2)).getNormal(new THREE.Vector3()).dot(dir) > 0 !== this.flipped!.some(([a, b]) => f >= a && f < b);
  }

  /** yüzleri içe bakan modellerin yüz payları; kesit açılınca hesaplanır */
  private flipped: [number, number][] | null = null;
  /** Dosyada yüzleri ters duran model de kesitte dolu görünsün */
  private markFlipped() {
    const b = this.buffers;
    if (!b || !this.model || this.flipped) return;
    const { positions: P, indices: I } = b;
    const inward = (from: number, to: number) => {
      // açık yüzeyde sonuç başlangıca bağlı kalmasın diye hacim kutu ortasına göre
      const box = new THREE.Box3();
      const p = new THREE.Vector3();
      for (let k = from * 3; k < to * 3; k++) box.expandByPoint(p.fromArray(P, I[k] * 3));
      const [cx, cy, cz] = box.getCenter(p).toArray();
      let v = 0;
      for (let k = from * 3; k < to * 3; k += 3) {
        const [a, c, d] = [I[k] * 3, I[k + 1] * 3, I[k + 2] * 3];
        const [ax, ay, az] = [P[a] - cx, P[a + 1] - cy, P[a + 2] - cz];
        const [bx, by, bz] = [P[c] - cx, P[c + 1] - cy, P[c + 2] - cz];
        const [dx, dy, dz] = [P[d] - cx, P[d + 1] - cy, P[d + 2] - cz];
        v += ax * (by * dz - bz * dy) + ay * (bz * dx - bx * dz) + az * (bx * dy - by * dx);
      }
      return v < 0;
    };
    const parts = this.objects.length ? this.objects.map((_, i) => this.faceRange(i)) : [[0, I.length / 3] as [number, number]];
    this.flipped = parts.filter(([a, c]) => inward(a, c)) as [number, number][];
    if (!this.flipped.length) return;
    const geo = this.model.geometry;
    const mark = new Uint8Array(geo.getAttribute("position").count);
    for (const [a, c] of this.flipped) {
      if (geo.index) for (let k = a * 3; k < c * 3; k++) mark[I[k]] = 1;
      else mark.fill(1, a * 3, c * 3);
    }
    geo.setAttribute("aFlip", new THREE.BufferAttribute(mark, 1));
  }

  private hitModel(): Hit | null {
    if (!this.model) return null;
    // sürüklenmeyen modelde kendi taramamız three.js genel ışın taramasından birkaç kat hızlıdır
    if (this.buffers && this.model.matrix.equals(new THREE.Matrix4())) return this.cast(this.raycaster.ray);
    const x = this.raycaster.intersectObject(this.model, false)[0];
    if (!x || x.faceIndex == null || !x.face) return null;
    const n = x.face.normal.clone();
    // arka yüze tıklandıysa normali kameraya çevir
    if (n.dot(this.raycaster.ray.direction) > 0) n.negate();
    return { face: x.faceIndex, point: x.point.clone(), normal: n };
  }

  /** Işının ilk kestiği üçgen (iki yüzü de) */
  private cast(ray: THREE.Ray): Hit | null {
    const { positions: P, indices: I, bvh } = this.buffers!;
    const x = castRay(P, I, bvh ?? null, ray.origin.toArray(), ray.direction.toArray(), this.skipped());
    if (!x) return null;
    const at = (k: number) => new THREE.Vector3().fromArray(P, I[x.face * 3 + k] * 3);
    const n = new THREE.Triangle(at(0), at(1), at(2)).getNormal(new THREE.Vector3());
    if (n.dot(ray.direction) > 0) n.negate();
    return { face: x.face, point: ray.at(x.dist, new THREE.Vector3()), normal: n };
  }

  /** Tarafa karşıdan bakınca kutu ortasından `u` sağa, `v` yukarı (mm) kaydırılmış noktanın yüzeyi; `i` null: bütün tabla */
  sideHit(side: Exclude<ViewName, "iso">, u: number, v: number, i: number | null): Hit | null {
    if (!this.buffers || !this.model) return null;
    const o = i === null ? null : this.objects[i];
    const box = o ? new THREE.Box3(new THREE.Vector3(...o.min), new THREE.Vector3(...o.max)) : this.model.geometry.boundingBox;
    if (!box) return null;
    const [n, x, y] = SIDE_AXES[side].map((a) => new THREE.Vector3(...a));
    const far = box.getSize(new THREE.Vector3()).length() + 1;
    const at = box.getCenter(new THREE.Vector3()).addScaledVector(x, u).addScaledVector(y, v);
    // modelin hemen dışından: önündeki başka model araya girmesin
    const out = (box.max.dot(n) + box.min.dot(n) + Math.abs(box.max.dot(n) - box.min.dot(n))) / 2;
    at.addScaledVector(n, Math.min(far, out - at.dot(n) + 0.01));
    return this.cast(new THREE.Ray(at, n.negate()));
  }

  /** `p`nin `n` doğrultusunda en yakın yüzeyi: parça ok ile kaydırılınca yüzeye geri oturur */
  surfaceNear(p: THREE.Vector3, n: THREE.Vector3): Hit | null {
    if (!this.buffers) return null;
    let best: Hit | null = null;
    let near = Infinity;
    for (const s of [-1, 1]) {
      const dir = n.clone().multiplyScalar(s);
      // yüzeyin tam üstündeki nokta da bulunsun
      const back = this.radius * 1e-4;
      const h = this.cast(new THREE.Ray(p.clone().addScaledVector(dir, -back), dir));
      if (!h) continue;
      const d = Math.abs(h.point.distanceTo(p));
      // içeriden vurulan yüzün dış yönü
      if (s > 0) h.normal.negate();
      if (d < near && h.normal.dot(n) > 0) [near, best] = [d, h];
    }
    return best;
  }

  /** Fare altındaki nokta; yakınındaki köşeye ya da keskin kenara (12 px) yapışır */
  private hitSnap(e: PointerEvent): Hit | null {
    const h = this.hit(e);
    const b = this.buffers;
    if (!h || !b || overLimit(b)) return h;
    const nb = this.topology()!.nb;
    const at = (f: number, k: number) => new THREE.Vector3().fromArray(b.positions, b.indices[f * 3 + k] * 3);
    const normal = (f: number) => {
      const [p, q, r] = [at(f, 0), at(f, 1), at(f, 2)];
      return q.sub(p).cross(r.sub(p)).normalize();
    };
    const el = this.renderer.domElement;
    const px = (p: THREE.Vector3) => {
      const v = p.clone().project(this.camera);
      return new THREE.Vector2((v.x * el.clientWidth) / 2, (v.y * el.clientHeight) / 2);
    };
    const c = px(h.point);
    const n0 = normal(h.face);
    let corner: { d: number; p: THREE.Vector3 } | null = null;
    let edge: { d: number; p: THREE.Vector3 } | null = null;
    for (let k = 0; k < 3; k++) {
      const g = nb[h.face * 3 + k];
      if (g >= 0 && normal(g).dot(n0) > 0.94) continue;
      const line = new THREE.Line3(at(h.face, k), at(h.face, (k + 1) % 3));
      for (const p of [line.start, line.end]) {
        const d = px(p).distanceTo(c);
        if (d < 12 && (!corner || d < corner.d)) corner = { d, p };
      }
      const p = line.closestPointToPoint(h.point, true, new THREE.Vector3());
      const d = px(p).distanceTo(c);
      if (d < 12 && (!edge || d < edge.d)) edge = { d, p };
    }
    const s = corner ?? edge;
    return s ? { ...h, point: s.p.clone(), raw: h.point } : h;
  }

  /** Ölçüm imleci: yapışınca dolu yeşil, serbestken beyaz halka; ekranda sabit boy */
  private showSnap(h: Hit | null) {
    this.brush.visible = !!h;
    if (h) {
      this.brush.position.copy(h.point);
      this.brush.quaternion.copy(this.camera.quaternion);
      this.brush.scale.setScalar(this.pixel(h.point) * (h.raw || h.centre ? 8 : 5));
      (this.brush.material as THREE.MeshBasicMaterial).color.set(h.raw || h.centre ? 0x1fa463 : 0xffffff);
    }
    this.dirty = true;
  }

  /** `p` noktasında bir ekran pikselinin mm karşılığı */
  private pixel(p: THREE.Vector3): number {
    const d = p.clone().sub(this.camera.position).dot(this.camera.getWorldDirection(new THREE.Vector3()));
    return (2 * d * Math.tan(THREE.MathUtils.degToRad(this.camera.fov / 2))) / this.host.clientHeight;
  }

  /** Noktanın altındaki et kalınlığı: yüzeyden içeri, karşı yüze kadar */
  thickness(h: Hit): number | null {
    if (!this.model) return null;
    const eps = this.radius * 1e-5;
    const inward = h.normal.clone().negate();
    const from = (h.raw ?? h.point).clone().addScaledVector(inward, eps);
    const x = this.buffers && this.cast(new THREE.Ray(from, inward));
    return x ? x.point.distanceTo(from) + eps : null;
  }

  /** Ölçüm noktaları, aradaki çizgi ve etiketi; null ise kaldırılır */
  setMeasure(m: MeasureView | null) {
    if (this.measure) {
      this.scene.remove(this.measure.group);
      this.measure.group.traverse((o) => {
        if (o instanceof THREE.Mesh || o instanceof THREE.Line) {
          o.geometry.dispose();
          (o.material as THREE.Material).dispose();
        }
      });
      this.measure.label.remove();
      this.measure = null;
    }
    if (m?.points.length) {
      const pts = m.points.map((p) => new THREE.Vector3(...p));
      const group = new THREE.Group();
      for (const p of pts) {
        const dot = new THREE.Mesh(new THREE.SphereGeometry(1, 16, 12), new THREE.MeshBasicMaterial({ color: 0x1fa463, depthTest: false, transparent: true }));
        dot.position.copy(p);
        dot.renderOrder = 12;
        group.add(dot);
      }
      if (pts.length > 1) {
        const line = new THREE.Line(new THREE.BufferGeometry().setFromPoints(pts), new THREE.LineBasicMaterial({ color: 0x1fa463, depthTest: false, transparent: true }));
        line.renderOrder = 11;
        group.add(line);
      }
      for (const r of m.rounds ?? []) {
        const axis = new THREE.Vector3(...r.axis);
        const q = new THREE.Quaternion().setFromUnitVectors(new THREE.Vector3(0, 0, 1), axis);
        const c = new THREE.Vector3(...r.center);
        const draw = (pts: THREE.Vector3[]) => {
          const line = new THREE.Line(new THREE.BufferGeometry().setFromPoints(pts), new THREE.LineBasicMaterial({ color: 0x1fa463, depthTest: false, transparent: true }));
          line.renderOrder = 11;
          group.add(line);
        };
        const on = (a: number, h: number) => new THREE.Vector3(Math.cos(a) * r.radius, Math.sin(a) * r.radius, h).applyQuaternion(q).add(c);
        for (const h of [-0.5, 0.5]) draw(Array.from({ length: 97 }, (_, i) => on((i * Math.PI) / 48, h * r.length)));
        // çap çizgisi tıklanan noktadan geçer
        const at = new THREE.Vector3(...r.at).sub(c).applyQuaternion(q.clone().invert());
        const a = Math.atan2(at.y, at.x);
        draw([on(a, at.z), on(a + Math.PI, at.z)]);
      }
      this.scene.add(group);
      const label = document.createElement("div");
      label.className = "glass pointer-events-none absolute top-0 left-0 rounded px-2 py-0.5 text-[12px] font-semibold whitespace-nowrap text-fg tabular-nums";
      label.textContent = m.label;
      this.host.appendChild(label);
      this.measure = { group, label, mid: m.rounds?.length === 1 && pts.length === 1 ? new THREE.Vector3(...m.rounds[0].center) : pts.reduce((a, p) => a.add(p), new THREE.Vector3()).divideScalar(pts.length) };
    }
    this.dirty = true;
  }

  private placeMeasure() {
    if (!this.measure) return;
    const { group, mid, label } = this.measure;
    for (const o of group.children) if (o instanceof THREE.Mesh) o.scale.setScalar(this.pixel(o.position) * 4);
    const v = mid.clone().project(this.camera);
    label.style.display = v.z < 1 ? "" : "none";
    label.style.transform = `translate(${((v.x + 1) / 2) * this.host.clientWidth}px, ${((1 - v.y) / 2) * this.host.clientHeight}px) translate(-50%, calc(-100% - 10px))`;
  }

  private cuts: { spec: CutsView; group: THREE.Group } | null = null;
  private cutDrag: { mesh: THREE.Mesh; axis: number; i: number; from: number; at: number; origin: THREE.Vector3 } | null = null;
  setCuts(spec: CutsView | null) {
    // sürüklerken gelen eski plan tutulan düzlemi silmesin
    if (this.cutDrag && spec) return;
    if (this.cutDrag) this.controls.enabled = true;
    this.cutDrag = null;
    if (this.cuts) {
      this.scene.remove(this.cuts.group);
      this.cuts.group.traverse((o) => {
        const m = o as THREE.Mesh;
        m.geometry?.dispose();
        (m.material as THREE.Material)?.dispose();
      });
      this.cuts = null;
    }
    this.dirty = true;
    if (!spec) return;
    const group = new THREE.Group();
    const size = spec.max.map((x, k) => x - spec.min[k]);
    const over = Math.hypot(...size) * 0.05;
    spec.planes.forEach((list, axis) =>
      list.forEach((at, i) => {
        const [u, v] = [(axis + 1) % 3, (axis + 2) % 3];
        const geo = new THREE.PlaneGeometry(size[u] + 2 * over, size[v] + 2 * over);
        const mesh = new THREE.Mesh(geo, new THREE.MeshBasicMaterial({ color: 0xffa726, transparent: true, opacity: 0.28, side: THREE.DoubleSide, depthWrite: false }));
        const e = [0, 1, 2].map((k) => new THREE.Vector3().setComponent(k, 1));
        mesh.quaternion.setFromRotationMatrix(new THREE.Matrix4().makeBasis(e[u], e[v], e[axis]));
        mesh.position.set(...(spec.min.map((x, k) => (k === axis ? at : (x + spec.max[k]) / 2)) as Vec3));
        mesh.userData = { axis, i };
        mesh.renderOrder = 5;
        mesh.add(new THREE.LineSegments(new THREE.EdgesGeometry(geo), new THREE.LineBasicMaterial({ color: 0xffa726 })));
        group.add(mesh);
      })
    );
    this.scene.add(group);
    this.cuts = { spec, group };
    group.visible = !this.relief;
  }
  /** Fare altındaki kesim düzlemi; önünde model varsa yok sayılır */
  private cutPlaneAt(e: PointerEvent) {
    if (!this.cuts?.group.visible) return null;
    this.aim(e);
    const c = this.raycaster.intersectObjects(this.cuts.group.children, false)[0];
    if (!c) return null;
    const h = this.hit(e);
    return h && h.point.distanceTo(this.camera.position) < c.distance - 1e-3 ? null : c;
  }
  private moveCut(e: PointerEvent) {
    const d = this.cutDrag!;
    const { spec } = this.cuts!;
    this.aim(e);
    // fare ışınına, tutulan noktadan geçen eksen çizgisi üstünde en yakın yer
    const { origin: o, direction: r } = this.raycaster.ray;
    const w = d.origin.clone().sub(o);
    const a = new THREE.Vector3().setComponent(d.axis, 1);
    const b = a.dot(r);
    const den = 1 - b * b;
    if (den < 1e-3) return;
    const list = spec.planes[d.axis];
    const prev = d.i ? list[d.i - 1] : spec.min[d.axis];
    const next = d.i + 1 < list.length ? list[d.i + 1] : spec.max[d.axis];
    const room = spec.room[d.axis];
    const [lo, hi] = [Math.max(prev + 1, next - room), Math.min(next - 1, prev + room)];
    if (lo > hi) return;
    d.at = Math.min(hi, Math.max(lo, d.from + (b * r.dot(w) - a.dot(w)) / den));
    d.mesh.position.setComponent(d.axis, d.at);
    this.dirty = true;
  }

  // çizim: düzlem ilk noktada sabitlenir, sonra bakış dönse de aynı düzlemde sürer
  private drawing: { plane: THREE.Plane; dir: THREE.Vector3; points: THREE.Vector3[]; line: THREE.Line } | null = null;
  private drawFrom: { x: number; y: number } | null = null;
  clearDrawing() {
    if (this.drawing) {
      this.scene.remove(this.drawing.line);
      this.drawing.line.geometry.dispose();
      (this.drawing.line.material as THREE.Material).dispose();
    }
    this.drawing = this.drawFrom = null;
    this.dirty = true;
  }
  private drawTo(e: PointerEvent, center: Vec3) {
    this.aim(e);
    if (!this.drawing) {
      const dir = this.camera.getWorldDirection(new THREE.Vector3());
      // hazır bakışa yakınsa tam o yöne: çizilen kenar yüzlere paralel çıksın
      for (const k of [0, 1, 2]) if (Math.abs(dir.getComponent(k)) > 0.985) dir.set(0, 0, 0).setComponent(k, Math.sign(this.camera.getWorldDirection(new THREE.Vector3()).getComponent(k)));
      const line = new THREE.LineLoop(new THREE.BufferGeometry(), new THREE.LineBasicMaterial({ color: 0xffa726, depthTest: false, transparent: true }));
      line.renderOrder = 10;
      line.frustumCulled = false;
      this.scene.add(line);
      this.drawing = { plane: new THREE.Plane().setFromNormalAndCoplanarPoint(dir, new THREE.Vector3(...center)), dir, points: [], line };
    }
    const d = this.drawing;
    const p = this.raycaster.ray.intersectPlane(d.plane, new THREE.Vector3());
    if (!p) return;
    d.points.push(p);
    d.line.geometry.dispose();
    d.line.geometry = new THREE.BufferGeometry().setFromPoints(d.points);
    this.dirty = true;
  }

  private onDown(e: PointerEvent) {
    const plane = e.button === 0 ? this.cutPlaneAt(e) : null;
    if (plane) {
      cancelAnimationFrame(this.turn);
      const mesh = plane.object as THREE.Mesh;
      const { axis, i } = mesh.userData as { axis: number; i: number };
      const from = this.cuts!.spec.planes[axis][i];
      this.cutDrag = { mesh, axis, i, from, at: from, origin: plane.point.clone() };
      this.controls.enabled = false;
      this.renderer.domElement.style.cursor = "grabbing";
      this.renderer.domElement.setPointerCapture(e.pointerId);
      return;
    }
    if (this.interaction?.kind === "draw" && e.button === 0) {
      cancelAnimationFrame(this.turn);
      this.drawFrom = { x: e.clientX, y: e.clientY };
      this.renderer.domElement.setPointerCapture(e.pointerId);
      return this.drawTo(e, this.interaction.center);
    }
    cancelAnimationFrame(this.turn);
    if (e.button === 2) this.rightDown = { x: e.clientX, y: e.clientY };
    if (this.conn && e.button === 0) {
      const i = this.connAt(e);
      if (i >= 0) {
        this.connDrag = { i, x: e.clientX, y: e.clientY, moved: false };
        this.controls.enabled = false;
        this.renderer.domElement.setPointerCapture(e.pointerId);
      }
      this.down = { x: e.clientX, y: e.clientY };
      return;
    }
    // ok ile halka üst üste gelince ok önceliklidir
    if (e.button === 0 && this.cut && this.cutTurn.group.visible && !this.cutMove.axis) {
      this.aim(e);
      if (this.cutTurn.start(this.raycaster.ray)) {
        this.cutFrom.copy(this.cut.group.quaternion);
        this.cutMove.enabled = this.controls.enabled = false;
        this.renderer.domElement.style.cursor = "grabbing";
        this.renderer.domElement.setPointerCapture(e.pointerId);
        this.dirty = true;
        return;
      }
    }
    if (e.button === 0 && this.turner.group.visible) {
      this.aim(e);
      if (!this.partMove.dragging && this.turner.start(this.raycaster.ray)) {
        this.controls.enabled = false;
        this.renderer.domElement.style.cursor = "grabbing";
        this.renderer.domElement.setPointerCapture(e.pointerId);
        this.dirty = true;
        return;
      }
    }
    if (e.button === 0 && this.gizmo?.kind === "move" && !this.tc.dragging && this.tc.enabled) {
      const h = this.hit(e);
      if (h) {
        this.select(this.objectAt(h.face));
        this.bodyDrag = { plane: new THREE.Plane(new THREE.Vector3(0, 0, 1), -h.point.z), start: h.point };
        this.controls.enabled = false;
        this.renderer.domElement.setPointerCapture(e.pointerId);
      }
    }
    const i = this.interaction;
    if (e.button !== 0) return;
    if (this.onDrag && !i && !this.gizmo && !this.cut && !this.pull && !this.part && !this.relief && !this.cutting) {
      const h = this.hit(e);
      if (h) {
        this.select(this.objectAt(h.face));
        const drop = this.onDrag;
        this.gizmo = { kind: "move", onChange: () => {}, onCommit: drop };
        this.bodyDrag = { plane: new THREE.Plane(new THREE.Vector3(0, 0, 1), -h.point.z), start: h.point, from: { x: e.clientX, y: e.clientY } };
        this.controls.enabled = false;
        this.renderer.domElement.setPointerCapture(e.pointerId);
        return;
      }
    }
    if (this.part && !this.partMove.axis && this.ghost.visible) {
      this.aim(e);
      const g = this.raycaster.intersectObject(this.ghost, false)[0];
      const h = g && this.hit(e);
      if (h) {
        this.partSlide = { offset: h.point.clone().sub(this.part.at) };
        this.controls.enabled = false;
        this.renderer.domElement.style.cursor = "grabbing";
        this.renderer.domElement.setPointerCapture(e.pointerId);
        return;
      }
    }
    this.down = { x: e.clientX, y: e.clientY };
    if (!i) return;
    if (i.kind === "clay") {
      const h = !this.clay && this.hit(e);
      if (!h) return;
      this.startClay(h, i, e);
      this.brush.visible = this.controls.enabled = false;
      this.renderer.domElement.style.cursor = "grabbing";
      this.renderer.domElement.setPointerCapture(e.pointerId);
      return;
    }
    if (i.kind === "paint") {
      const h = this.hit(e);
      if (!h) return;
      this.clearStroke();
      this.controls.enabled = false;
      this.stroke = [[h.point.x, h.point.y, h.point.z]];
      this.strokeFaces = [h.face];
      this.paintLocal(h.point, i.radius, i.color);
      this.renderer.domElement.setPointerCapture(e.pointerId);
    }
  }

  private onMove(e: PointerEvent) {
    if (this.cutDrag) return this.moveCut(e);
    if (this.cuts && e.buttons === 0) this.renderer.domElement.style.cursor = this.cutPlaneAt(e) ? "grab" : "";
    if (this.drawFrom && this.interaction?.kind === "draw") {
      if (Math.hypot(e.clientX - this.drawFrom.x, e.clientY - this.drawFrom.y) < 5) return;
      this.drawFrom = { x: e.clientX, y: e.clientY };
      return this.drawTo(e, this.interaction.center);
    }
    if (this.conn) {
      const d = this.connDrag;
      if (d && (d.moved ||= Math.hypot(e.clientX - d.x, e.clientY - d.y) > 4)) {
        // yer önizlemesi hemen, denetim sonuç gelince
        const p = this.onSection(e);
        if (p) {
          this.conn.pins[d.i].position.copy(p).sub(new THREE.Vector3(...this.conn.spec.points[d.i]));
          this.dirty = true;
        }
      } else if (e.buttons === 0) this.renderer.domElement.style.cursor = this.connAt(e) >= 0 ? "grab" : this.onSection(e) ? "copy" : "";
      return;
    }
    if (this.cutTurn.dragging) {
      this.aim(e);
      const q = this.cutTurn.move(this.raycaster.ray, e.shiftKey);
      if (q && this.cut) {
        this.cut.group.quaternion.copy(this.cutFrom).multiply(q);
        this.cutChanged();
      }
      this.dirty = true;
      return;
    }
    if (this.turner.dragging) {
      this.aim(e);
      const q = this.turner.move(this.raycaster.ray, e.shiftKey);
      if (q && this.part) this.part.onTurn(q, false);
      else if (q) {
        this.pivot.quaternion.copy(q);
        this.pivotChanged(true);
      }
      this.dirty = true;
      return;
    }
    if (this.partSlide) {
      this.slideEvent = e;
      return;
    }
    if (this.cutTurn.group.visible && e.buttons === 0) {
      this.aim(e);
      this.cutTurn.enabled = !this.cutMove.axis;
      if (this.cutTurn.setHover(this.raycaster.ray)) {
        this.renderer.domElement.style.cursor = this.cutTurn.hovered ? "grab" : "";
        this.dirty = true;
      }
    }
    if (this.turner.group.visible && e.buttons === 0) {
      this.aim(e);
      if (this.turner.setHover(this.raycaster.ray)) {
        this.renderer.domElement.style.cursor = this.turner.hovered ? "grab" : this.interaction ? "crosshair" : "";
        this.dirty = true;
      }
    }
    if (this.bodyDrag) {
      const f = this.bodyDrag.from;
      if (f && Math.hypot(e.clientX - f.x, e.clientY - f.y) < 5) return;
      this.bodyDrag.from = undefined;
      this.aim(e);
      const p = this.raycaster.ray.intersectPlane(this.bodyDrag.plane, new THREE.Vector3());
      if (p) {
        const d = p.sub(this.bodyDrag.start);
        if (e.shiftKey) d.set(Math.round(d.x), Math.round(d.y), 0);
        this.pivot.position.set(this.pivotBase.x + d.x, this.pivotBase.y + d.y, this.pivotBase.z);
        this.pivotChanged(true);
      }
      return;
    }
    if (this.clay) {
      if (!this.clay.sent) this.moveClay(e);
      return;
    }
    const i = this.interaction;
    if (((i?.kind === "pick" && (i.highlight || i.area || i.onHover || i.centre)) || i?.kind === "hole" || i?.kind === "rest" || (i?.kind === "paint" && i.area)) && e.buttons === 0 && !this.pull) this.hoverEvent = e;
    if (i?.kind === "pick" && i.snap) {
      if (e.buttons === 0) this.snapEvent = e;
      return;
    }
    if (i?.kind === "paint" && i.grab && this.stroke) {
      // ilk noktadan geçen, kameraya bakan düzlemde sürükle
      const a = new THREE.Vector3(...this.stroke[0]);
      this.aim(e);
      const p = this.raycaster.ray.intersectPlane(new THREE.Plane().setFromNormalAndCoplanarPoint(this.camera.getWorldDirection(new THREE.Vector3()), a), new THREE.Vector3());
      if (p) {
        this.stroke[1] = p.toArray();
        this.brush.position.copy(p);
        this.grabLine.geometry.dispose();
        this.grabLine.geometry = new THREE.BufferGeometry().setFromPoints([a, p]);
        this.grabLine.visible = true;
        this.dirty = true;
      }
      return;
    }
    const ring = i?.kind === "paint" ? { radius: i.radius, color: i.color } : i?.kind === "clay" ? { radius: i.radius, color: [31, 164, 99] } : i?.kind === "pick" && i.ring ? { radius: i.ring, color: [31, 164, 99] } : null;
    if (!i || !ring) return;
    const h = i.kind === "pick" ? this.pickAt(e) : this.hit(e);
    this.brush.visible = !!h;
    if (h) {
      this.brush.position.copy(h.point).addScaledVector(h.normal, ring.radius * 0.02);
      // bozuk yüzeyde yüz normali oynaktır: halka kameraya bakar
      if (i.kind === "pick" && i.area) this.brush.quaternion.copy(this.camera.quaternion);
      else this.brush.lookAt(h.point.clone().add(h.normal));
      this.brush.scale.setScalar(ring.radius);
      (this.brush.material as THREE.MeshBasicMaterial).color.setRGB(ring.color[0] / 255, ring.color[1] / 255, ring.color[2] / 255, THREE.SRGBColorSpace);
      if (this.stroke && i.kind === "paint") {
        const last = this.stroke[this.stroke.length - 1];
        if (h.point.distanceTo(new THREE.Vector3(...last)) > i.radius * 0.3) {
          this.stroke.push([h.point.x, h.point.y, h.point.z]);
          this.strokeFaces.push(h.face);
          this.paintLocal(h.point, i.radius, i.color);
        }
      }
    }
    this.dirty = true;
  }

  private onUp(e: PointerEvent) {
    if (this.cutDrag && e.button === 0) {
      const d = this.cutDrag;
      this.cutDrag = null;
      this.controls.enabled = true;
      this.renderer.domElement.style.cursor = "";
      if (Math.abs(d.at - d.from) > 1e-3) this.cuts?.spec.onMove(d.axis, d.i, d.at);
      return;
    }
    if (this.drawFrom && e.button === 0) {
      this.drawFrom = null;
      const d = this.drawing;
      if (d && this.interaction?.kind === "draw") this.interaction.onChange(d.points.map((p) => p.toArray()), d.dir.toArray());
      return;
    }
    if (e.button === 2 && this.rightDown) {
      const d = Math.hypot(e.clientX - this.rightDown.x, e.clientY - this.rightDown.y);
      this.rightDown = null;
      if (d < 5) {
        const h = this.hit(e);
        if (h && this.opts.fixedPlate) this.select(this.objectAt(h.face));
        this.onContext?.(h, e.clientX, e.clientY);
      }
      return;
    }
    if (e.button === 0 && this.partSlide) {
      this.partSlide = null;
      this.controls.enabled = true;
      this.renderer.domElement.style.cursor = "crosshair";
      return;
    }
    if (e.button === 0 && this.cutTurn.dragging) {
      this.endCutTurn();
      return;
    }
    if (e.button === 0 && this.part && this.turner.dragging) {
      this.controls.enabled = true;
      this.renderer.domElement.style.cursor = "crosshair";
      this.aim(e);
      const q = this.turner.move(this.raycaster.ray, e.shiftKey);
      this.turner.end();
      if (q) this.part.onTurn(q, true);
      this.dirty = true;
      return;
    }
    if (e.button === 0 && this.turner.dragging) {
      this.controls.enabled = true;
      this.renderer.domElement.style.cursor = "";
      // sonuç gelene kadar yeni sürükleme başlamasın; halka yeni ağ gelince yenilenir
      this.turner.enabled = false;
      this.turner.end();
      this.commitGizmo();
      return;
    }
    if (e.button === 0 && this.bodyDrag) {
      this.bodyDrag = null;
      this.controls.enabled = true;
      const g = this.gizmo;
      const done = this.commitGizmo();
      // araçsız sürükleme: tutamaç yalnız sürükleme boyunca vardı
      if (g && g.onCommit === this.onDrag)
        void done.finally(() => {
          if (this.gizmo === g) this.setGizmo(null);
        });
      return;
    }
    if (this.conn && e.button === 0) {
      const { spec, pins } = this.conn;
      const d = this.connDrag;
      const still = this.down && Math.hypot(e.clientX - this.down.x, e.clientY - this.down.y) < 5;
      this.connDrag = this.down = null;
      this.controls.enabled = true;
      if (d) {
        if (d.moved) spec.onMove(d.i, new THREE.Vector3(...spec.points[d.i]).add(pins[d.i].position).toArray());
        else spec.onRemove(d.i);
      } else if (still) {
        const p = this.onSection(e);
        if (p) spec.onAdd(p.toArray());
      }
      return;
    }
    const i = this.interaction;
    if (e.button !== 0) return;
    const c = this.clay;
    if (c && !c.sent) {
      this.controls.enabled = true;
      this.renderer.domElement.style.cursor = "crosshair";
      if (!c.moved || i?.kind !== "clay") return this.clearClay();
      c.sent = true;
      const end = () => this.clay === c && this.clearClay();
      i.onStroke(c.grip).then(end, end);
      return;
    }
    const moved = this.down ? Math.hypot(e.clientX - this.down.x, e.clientY - this.down.y) : 99;
    this.down = null;
    if (!i) {
      // tıklama model seçer, boşluğa tıklama seçimi bırakır
      if (moved < 5 && !this.relief && !this.tc.axis && !this.cutMove.axis) {
        const h = this.hit(e);
        this.select(h ? this.objectAt(h.face) : null);
      }
      return;
    }
    if (i.kind === "paint" && this.stroke) {
      this.controls.enabled = true;
      const pts = this.stroke;
      this.stroke = null;
      this.grabLine.visible = false;
      if (!i.grab || pts.length > 1) i.onStroke(pts, this.strokeFaces, e);
      if (i.once || (i.grab && pts.length < 2)) this.clearStroke();
    } else if (i.kind === "pick" && moved < 5 && !this.pullMove.axis && !this.partMove.axis) {
      const h = this.pickAt(e);
      if (h) i.onPick(h, e);
    } else if (i.kind === "rest" && moved < 5) {
      const k = this.restAt(e);
      if (k >= 0) return i.onPick(i.list[k]);
      // başka modele tıklayınca onun yüzeylerine geçilir
      const h = this.hit(e);
      if (h) this.select(this.objectAt(h.face));
    } else if (i.kind === "hole" && moved < 5) {
      const k = this.holeAt(e);
      if (k >= 0) i.onPick(new THREE.Vector3().fromArray(this.buffers!.positions, this.holes!.loops[k].edges[0] * 3).toArray());
    }
  }

  // ---------------------------------------------------------------- oturma yüzeyleri

  private rests = new THREE.Group();
  private showRests(list: Rest[]) {
    for (const o of this.rests.children as THREE.Mesh<THREE.BufferGeometry, THREE.Material>[]) {
      o.geometry.dispose();
      o.material.dispose();
    }
    this.rests.clear();
    // modele yapışıp titremesin
    const lift = this.radius * 0.004;
    for (const r of list) {
      const n = new THREE.Vector3(...r.dir);
      const pts = r.outline.map((p) => new THREE.Vector3(...p).addScaledVector(n, lift));
      const geo = new THREE.BufferGeometry().setFromPoints(pts);
      geo.setIndex(pts.slice(2).flatMap((_, k) => [0, k + 1, k + 2]));
      const o = new THREE.Mesh(geo, new THREE.MeshBasicMaterial({ transparent: true, side: THREE.DoubleSide, depthWrite: false }));
      o.renderOrder = 6;
      this.rests.add(o);
    }
    if (list.length) this.scene.add(this.rests);
    else this.scene.remove(this.rests);
    this.hoverRest(-1);
  }

  private hoverRest(k: number) {
    this.rests.children.forEach((o, i) => {
      const m = (o as THREE.Mesh).material as THREE.MeshBasicMaterial;
      m.color.set(i === k ? 0x1fa463 : this.opts.dark ? 0xffffff : 0x3a4048);
      m.opacity = i === k ? 0.75 : 0.38;
    });
    if (this.interaction?.kind === "rest") this.renderer.domElement.style.cursor = k >= 0 ? "pointer" : "";
    this.dirty = true;
  }

  /** Fare altındaki yüzey; kabuğun kameraya bakan yüzü hep modelin önündedir */
  private restAt(e: PointerEvent): number {
    if (this.interaction?.kind !== "rest") return -1;
    this.aim(e);
    const { list } = this.interaction;
    const x = this.raycaster.intersectObjects(this.rests.children, false).find((x) => new THREE.Vector3(...list[this.rests.children.indexOf(x.object)].dir).dot(this.raycaster.ray.direction) < 0);
    return x ? this.rests.children.indexOf(x.object) : -1;
  }

  // ---------------------------------------------------------------- delikler

  /** Açık kenarları kırmızı çizgiyle gösterir; delik sayısını döner */
  showHoles(on: boolean): number {
    if (this.holes) {
      for (const o of [this.holes.all, this.holes.hot]) {
        this.scene.remove(o);
        o.geometry.dispose();
        (o.material as THREE.Material).dispose();
      }
      this.holes = null;
    }
    this.dirty = true;
    const topo = on ? this.topology() : null;
    if (!topo) return 0;
    const loops = topo.holes();
    const make = (color: number, order: number) => {
      const o = new THREE.LineSegments(new THREE.BufferGeometry(), new THREE.LineBasicMaterial({ color, depthTest: false, transparent: true }));
      o.renderOrder = order;
      o.frustumCulled = false;
      this.scene.add(o);
      return o;
    };
    this.holes = { loops, all: make(0xe5484d, 8), hot: make(0x1fd27a, 9), over: -1 };
    this.holes.all.geometry = this.holeLines(loops);
    this.holes.hot.visible = false;
    return loops.length;
  }

  private holeLines(loops: HoleLoop[]): THREE.BufferGeometry {
    const P = this.buffers!.positions;
    const pos = loops.flatMap((l) => l.edges.flatMap((v) => [P[v * 3], P[v * 3 + 1], P[v * 3 + 2]]));
    return new THREE.BufferGeometry().setAttribute("position", new THREE.Float32BufferAttribute(pos, 3));
  }

  private hoverHole(k: number) {
    const o = this.holes;
    if (!o || o.over === k) return;
    o.over = k;
    o.hot.visible = k >= 0;
    if (k >= 0) {
      o.hot.geometry.dispose();
      o.hot.geometry = this.holeLines([o.loops[k]]);
    }
    this.dirty = true;
  }

  /** Fare altındaki delik: ekranda fareyi çevreleyenlerin en yakını, yoksa kenarı en yakın olan (60 px içinde) */
  private holeAt(e: PointerEvent): number {
    const o = this.holes;
    if (!o || !this.buffers) return -1;
    const r = this.renderer.domElement.getBoundingClientRect();
    const [mx, my] = [e.clientX - r.left, e.clientY - r.top];
    const P = this.buffers.positions;
    const v = new THREE.Vector3();
    let inside = { i: -1, d: Infinity };
    let edge = { i: -1, d: 60 };
    o.loops.forEach((l, i) => {
      const xy = l.edges.map((k) => {
        const p = v.fromArray(P, k * 3).project(this.camera);
        return [((p.x + 1) / 2) * r.width, ((1 - p.y) / 2) * r.height, p.z];
      });
      let odd = false;
      let [near, depth] = [Infinity, 0];
      for (let k = 0; k < xy.length; k += 2) {
        const [[ax, ay, az], [bx, by]] = [xy[k], xy[k + 1]];
        if (ay > my !== by > my && mx < ax + ((my - ay) / (by - ay)) * (bx - ax)) odd = !odd;
        const s = Math.min(1, Math.max(0, ((mx - ax) * (bx - ax) + (my - ay) * (by - ay)) / ((bx - ax) ** 2 + (by - ay) ** 2 || 1)));
        near = Math.min(near, Math.hypot(ax + s * (bx - ax) - mx, ay + s * (by - ay) - my));
        depth += az / (xy.length / 2);
      }
      if (odd && depth < inside.d) inside = { i, d: depth };
      if (near < edge.d) edge = { i, d: near };
    });
    return inside.i >= 0 ? inside.i : edge.i;
  }

  /** Kamera yönünü koruyarak yüzlere yaklaşır */
  focus(faces: Iterable<number>) {
    if (!this.buffers) return;
    const { positions: P, indices: I } = this.buffers;
    const box = new THREE.Box3();
    const n = new THREE.Vector3();
    const v = [0, 1, 2].map(() => new THREE.Vector3());
    for (const f of faces) {
      v.forEach((p, k) => box.expandByPoint(p.fromArray(P, I[f * 3 + k] * 3)));
      n.add(v[1].sub(v[0]).cross(v[2].sub(v[0])));
    }
    if (box.isEmpty()) return;
    const c = box.getCenter(new THREE.Vector3());
    const d = Math.max(box.getSize(new THREE.Vector3()).length() * 4, this.radius * 0.05);
    // yüzeyin dışından bakılır; tam tepeden bakış denetimleri kilitler
    n.normalize();
    if (Math.hypot(n.x, n.y) < 0.05) n.y -= 0.1;
    this.controls.target.copy(c);
    this.camera.position.copy(c).addScaledVector(n.normalize(), d);
    this.controls.update();
    this.dirty = true;
  }

  /** Fırça önizlemesi: sunucu yanıtı gelene kadar darbe gölgelendiricide boyanır (üçgen boyundan bağımsız) */
  private paintLocal(p: THREE.Vector3, radius: number, rgb: [number, number, number]) {
    const u = this.strokeUniforms;
    // dizi dolarsa en eski noktanın önizlemesi düşer; asıl darbede hepsi vardır
    u.uStroke.value[this.strokeCount++ % MAX_STROKE].set(p.x, p.y, p.z, radius);
    u.uStrokeCount.value = Math.min(this.strokeCount, MAX_STROKE);
    u.uStrokeColor.value.setRGB(rgb[0] / 255, rgb[1] / 255, rgb[2] / 255, THREE.SRGBColorSpace);
    this.dirty = true;
  }

  /** Destek fırçasının boyadığı (yeşil) ve engellediği (kırmızı) yerler */
  setDabs(paint: Dab[], block: Dab[]) {
    const u = this.strokeUniforms;
    const all = [...block.map(([x, y, z, r]) => [x, y, z, -r]), ...paint].slice(-MAX_DABS);
    (u.uDabs.value.image.data as unknown as Float32Array).set(all.flat());
    u.uDabs.value.needsUpdate = true;
    u.uDabCount.value = all.length;
    this.dirty = true;
  }

  private clearStroke() {
    this.strokeCount = this.strokeUniforms.uStrokeCount.value = 0;
    this.dirty = true;
  }

  // ---------------------------------------------------------------- tutamaçlar

  private makeControls(mode: "translate" | "rotate", size: number): TransformControls {
    const c = new TransformControls(this.camera, this.renderer.domElement);
    c.setMode(mode);
    c.setSize(size);
    // serbest döndürme küresi ve dış halka kaldırılır: modelin üstünden bakış döndürmeyi engelliyorlar
    const g = (c as unknown as { _gizmo: { gizmo: Record<string, THREE.Object3D>; picker: Record<string, THREE.Object3D> } })._gizmo;
    for (const set of [g.gizmo.rotate, g.picker.rotate]) {
      for (const o of [...set.children]) if (o.name === "XYZE" || o.name === "E") set.remove(o);
    }
    c.addEventListener("change", () => (this.dirty = true));
    c.addEventListener("dragging-changed", (e) => (this.controls.enabled = !e.value));
    c.detach();
    this.scene.add(c.getHelper());
    return c;
  }

  setGizmo(g: Gizmo | null) {
    this.gizmo = g;
    this.placeGizmo();
  }

  /** Tutamaç modelin merkezine (ölçekte taban merkezine) konur, önizleme dönüşümü sıfırlanır */
  private placeGizmo() {
    const box = this.activeBox();
    const g = this.gizmo;
    this.bodyDrag = null;
    this.tc.enabled = true;
    if (box) {
      box.getCenter(this.pivotBase);
      if (g?.kind === "scale") this.pivotBase.z = box.min.z;
    }
    this.pivot.position.copy(this.pivotBase);
    this.pivot.quaternion.identity();
    this.pivot.scale.setScalar(1);
    this.pivotChanged(false);
    if (g && box && g.kind !== "rotate") {
      this.tc.setMode(g.kind === "move" ? "translate" : g.kind);
      this.tc.attach(this.pivot);
    } else this.tc.detach();
    if (g?.kind === "rotate" && box) this.turner.show(this.pivotBase, box.getSize(new THREE.Vector3()).length() * 0.45);
    else if (this.turner.group.visible && !this.part) {
      this.turner.hide();
      this.controls.enabled = true;
      this.renderer.domElement.style.cursor = this.interaction ? "crosshair" : "";
    }
    this.dirty = true;
  }

  private gizmoValue(): Vec3 {
    const p = this.pivot;
    if (this.gizmo?.kind === "move") return p.position.clone().sub(this.pivotBase).toArray();
    if (this.gizmo?.kind === "scale") return p.scale.toArray();
    // arka uçtaki sıra: önce X, sonra Y, sonra Z (Rz · Ry · Rx)
    const e = new THREE.Euler().setFromQuaternion(p.quaternion, "ZYX");
    return [e.x, e.y, e.z].map((r) => +THREE.MathUtils.radToDeg(r).toFixed(4)) as Vec3;
  }

  /** Model ve tel kafes tutamaçla birlikte hareket eder */
  private pivotChanged(notify: boolean) {
    const p = this.pivot;
    if (notify && this.gizmo?.kind === "scale") {
      const s = p.scale;
      const a = this.tc.axis;
      if (this.gizmo.uniform && a && a.length === 1) s.setScalar(s[a.toLowerCase() as "x" | "y" | "z"]);
      s.set(Math.max(s.x, 0.01), Math.max(s.y, 0.01), Math.max(s.z, 0.01));
    }
    p.updateMatrix();
    const m = p.matrix.clone().multiply(new THREE.Matrix4().makeTranslation(-this.pivotBase.x, -this.pivotBase.y, -this.pivotBase.z));
    const sel = this.selected != null ? this.objects[this.selected] : null;
    // tek model bütünüyle taşınır; çok modelde yalnız seçili olanın köşeleri
    const part = this.objects.length > 1 ? sel : null;
    const still = m.equals(new THREE.Matrix4());
    const o = this.model;
    if (o) {
      o.matrixAutoUpdate = false;
      if (part) o.matrix.identity();
      else o.matrix.copy(m);
      o.matrixWorldNeedsUpdate = true;
    }
    const range = this.partUniforms.uPartRange.value.set(0, 0);
    this.cloud?.material.uniforms.uRange.value.set(0, 0);
    this.outline.range.set(0, 0);
    this.outline.part.identity();
    if (sel && this.model) {
      const before = this.objects.slice(0, this.selected!);
      const n = this.model.geometry.index ? (o: SceneObject) => o.vertices : (o: SceneObject) => o.faces * 3;
      const from = before.reduce((a, o) => a + n(o), 0);
      this.outline.range.set(from, from + n(sel));
      if (part && !still) {
        range.copy(this.outline.range);
        const v = before.reduce((a, o) => a + o.vertices, 0);
        this.cloud?.material.uniforms.uRange.value.set(v, v + sel.vertices);
        this.partUniforms.uPart.value.copy(m);
        this.outline.part.copy(m);
      }
    }
    this.frame.visible = !!sel && !!this.model;
    if (sel && this.frame.visible) {
      if (this.frameOf !== sel) {
        this.frame.geometry.dispose();
        this.frame.geometry = cornerFrame(new THREE.Vector3(...sel.min), new THREE.Vector3(...sel.max));
        this.frameOf = sel;
      }
      this.frame.matrix.copy(m);
      this.frame.matrixWorldNeedsUpdate = true;
    }
    if (notify) this.gizmo?.onChange(this.gizmoValue());
    this.dirty = true;
  }

  private async commitGizmo() {
    const g = this.gizmo;
    if (!g) return;
    const v = this.gizmoValue();
    const zero = g.kind === "scale" ? 1 : 0;
    if (v.every((x) => Math.abs(x - zero) < 1e-4)) {
      this.placeGizmo();
      return;
    }
    // sonuç gelene kadar yeni sürükleme başlamasın; başarıda setMesh tutamacı yeniler
    this.tc.enabled = false;
    if (!(await g.onCommit(v))) this.placeGizmo();
  }

  private cancelDrag() {
    if (this.clay && !this.clay.sent) this.clearClay();
    if (this.partSlide) {
      this.partSlide = this.slideEvent = null;
      this.controls.enabled = true;
    }
    if (this.cutTurn.dragging) this.endCutTurn();
    if (this.stroke) {
      this.stroke = null;
      this.controls.enabled = true;
      this.grabLine.visible = false;
      this.clearStroke();
    }
    if (!this.bodyDrag && !this.turner.dragging) return;
    this.controls.enabled = true;
    if (this.gizmo && this.gizmo.onCommit === this.onDrag) this.gizmo = null;
    this.placeGizmo();
  }

  /** Shift basılıyken adımlı: 1 mm, 15°, %10 */
  setSnap(on: boolean) {
    this.tc.setTranslationSnap(on ? 1 : null);
    this.tc.setScaleSnap(on ? 0.1 : null);
    this.partMove.setTranslationSnap(on ? 1 : null);
    this.tc.setRotationSnap(on ? Math.PI / 12 : null);
    for (const c of [this.cutMove, this.pullMove]) c.setTranslationSnap(on ? 1 : null);
  }

  // ---------------------------------------------------------------- yüzey vurgusu

  /** Komşuluk tablosu: ilk istendiğinde kurulur, ağ değişince yenilenir; çok büyük ağda yok */
  topology(): Topology | null {
    const b = this.buffers;
    if (!b || overLimit(b)) return null;
    return (this.topo ??= new Topology(b.positions, b.indices));
  }

  /**
   * `face` ile bağlı bölge. `edge` yoksa aynı düzlemdeki yüzler (arka uçtaki lay_flat_face ile aynı eşik);
   * varsa komşusuyla açısı `edge` dereceyi geçen kenarlarda durur (arka uçtaki color::region ile aynı kural).
   */
  regionOf(face: number, edge?: number): Set<number> {
    const region = new Set([face]);
    const b = this.buffers;
    if (!b || overLimit(b)) return region;
    // kenarla sınırlı alanda her yüz aynı kümeyi verir: fare modele yeniden girince baştan taranmasın
    const last = this.lastRegion;
    if (edge !== undefined && last?.b === b && last.edge === edge && last.faces.has(face)) return last.faces;
    const topo = this.topology()!;
    const nb = topo.nb;
    const normal = (f: number, out: THREE.Vector3) => topo.normal(f, out);
    const from = normal(face, new THREE.Vector3());
    const n = new THREE.Vector3();
    const limit = edge === undefined ? 0.9985 : Math.cos(THREE.MathUtils.degToRad(edge));
    const stack = [face];
    while (stack.length) {
      const f = stack.pop()!;
      if (edge !== undefined) normal(f, from);
      for (let k = 0; k < 3; k++) {
        const g = nb[f * 3 + k];
        if (g >= 0 && !region.has(g) && normal(g, n).dot(from) >= limit) {
          region.add(g);
          stack.push(g);
        }
      }
    }
    if (edge !== undefined) this.lastRegion = { b, edge, faces: region };
    return region;
  }
  private lastRegion: { b: MeshBuffers; edge: number; faces: Set<number>; /** `sideOf`: belli bir yöne bakıyor mu */ oneWay?: boolean } | null = null;

  /**
   * Birleştirilecek yüzey: `regionOf` ile aynı alan; alan gövdeyi dolanıp yönünü yitiriyorsa yalnız tıklanan düz yüz
   * (arka uçtaki join::side ile aynı kural).
   */
  sideOf(face: number, edge: number): Set<number> {
    const region = this.regionOf(face, edge);
    const last = this.lastRegion;
    if (last?.faces !== region) return region;
    if (last.oneWay === undefined) {
      const { positions: P, indices: I } = this.buffers!;
      const [a, u, v, sum] = [new THREE.Vector3(), new THREE.Vector3(), new THREE.Vector3(), new THREE.Vector3()];
      let area = 0;
      for (const f of region) {
        a.fromArray(P, I[f * 3] * 3);
        u.fromArray(P, I[f * 3 + 1] * 3).sub(a);
        v.fromArray(P, I[f * 3 + 2] * 3).sub(a);
        u.cross(v);
        area += u.length();
        sum.add(u);
      }
      last.oneWay = sum.length() >= area * 0.5;
    }
    return last.oneWay ? region : this.regionOf(face);
  }

  private middles = new WeakMap<Set<number>, { at: THREE.Vector3; dir: THREE.Vector3 }>();

  /** Tıklanan yerdeki yuvarlak alan; `edge` verilirse tıklanan yüzeyin (`sideOf`) ortasına oturur */
  roundAt(h: Hit, radius: number, edge?: number): RoundArea {
    const { positions: P, indices: I } = this.buffers!;
    const t = new THREE.Triangle();
    const c = new THREE.Vector3();
    const load = (f: number) => {
      t.a.fromArray(P, I[f * 3] * 3);
      t.b.fromArray(P, I[f * 3 + 1] * 3);
      t.c.fromArray(P, I[f * 3 + 2] * 3);
      return t;
    };
    const dir = new THREE.Vector3();
    const n = new THREE.Vector3();
    let at = h.point;
    if (edge === undefined) {
      // dev üçgen küçüklerin yönünü ezmesin: ağırlık en çok çemberin alanı
      const most = Math.PI * radius * radius;
      const from = this.topology()?.normal(h.face, new THREE.Vector3());
      for (const f of this.topology()?.blob(h.face, h.point, radius) ?? []) {
        load(f).getNormal(n);
        if (n.dot(from!) > 0) dir.addScaledVector(n, Math.min(most, t.getArea()));
      }
    } else {
      const side = this.sideOf(h.face, edge);
      let mid = this.middles.get(side);
      if (!mid) {
        mid = { at: new THREE.Vector3(), dir: new THREE.Vector3() };
        let area = 0;
        for (const f of side) {
          const a = load(f).getArea();
          area += a;
          mid.at.addScaledVector(t.getMidpoint(c), a);
          mid.dir.addScaledVector(t.getNormal(n), a);
        }
        mid.at.divideScalar(area || 1);
        mid.dir.normalize();
        // kavisli yüzeyde ağırlık merkezi yüzeyin dışında kalır: yönü boyunca yüzeye indirilir
        let near = Infinity;
        const q = new THREE.Vector3();
        for (const f of side) {
          load(f).closestPointToPoint(mid.at, c);
          const d = c.distanceToSquared(mid.at);
          if (d < near) {
            near = d;
            q.copy(c);
          }
        }
        if (near < Infinity) mid.at.addScaledVector(mid.dir, q.sub(mid.at).dot(mid.dir));
        this.middles.set(side, mid);
      }
      at = mid.at;
      dir.copy(mid.dir);
    }
    if (dir.lengthSq() < 1e-12) dir.copy(h.normal);
    dir.normalize();
    // yüzleri ters duran dosyada da dışarı baksın
    if (dir.dot(h.normal) < 0) dir.negate();
    return { at: at.toArray(), dir: dir.toArray(), radius };
  }

  private rounds = new THREE.Group();
  /** Yuvarlak alanları gösterir; `hover` farenin altındaki (soluk) */
  setRounds(list: RoundArea[], hover: RoundArea | null = null) {
    for (const o of this.rounds.children as THREE.Mesh[]) {
      o.geometry.dispose();
      (o.material as THREE.Material).dispose();
    }
    this.rounds.clear();
    this.scene.add(this.rounds);
    for (const r of hover ? [...list, hover] : list) {
      const at = new THREE.Vector3(...r.at).addScaledVector(new THREE.Vector3(...r.dir), r.radius * 0.02);
      const add = (g: THREE.BufferGeometry, opacity: number, order: number) => {
        const o = new THREE.Mesh(g, new THREE.MeshBasicMaterial({ color: 0x1fa463, transparent: true, opacity, depthTest: false, depthWrite: false, side: THREE.DoubleSide }));
        o.position.copy(at);
        o.lookAt(at.clone().add(new THREE.Vector3(...r.dir)));
        o.scale.setScalar(r.radius);
        o.renderOrder = order;
        this.rounds.add(o);
      };
      // model yeşil olsa da seçilsin: beyaz çerçeve
      add(new THREE.CircleGeometry(1, 64), r === hover ? 0.2 : 0.5, 9);
      add(new THREE.RingGeometry(0.94, 1, 64), r === hover ? 0.6 : 1, 10);
      ((this.rounds.children[this.rounds.children.length - 1] as THREE.Mesh).material as THREE.MeshBasicMaterial).color.set(0xffffff);
    }
    this.dirty = true;
  }

  private facesGeometry(faces: Set<number>): THREE.BufferGeometry {
    const { positions: P, indices: I } = this.buffers!;
    const pos = new Float32Array(faces.size * 9);
    let o = 0;
    for (const f of faces)
      for (let k = 0; k < 3; k++) {
        const v = I[f * 3 + k] * 3;
        pos[o++] = P[v];
        pos[o++] = P[v + 1];
        pos[o++] = P[v + 2];
      }
    return new THREE.BufferGeometry().setAttribute("position", new THREE.BufferAttribute(pos, 3));
  }

  /** `face`in bölgesini yeşille gösterir (yatırmada tablaya oturacak yüzey, boyamada alan) */
  setHighlight(face: number | null, edge?: number) {
    if (face == null || !this.buffers) {
      if (this.highlight.visible) this.dirty = true;
      this.highlight.visible = false;
      this.region = null;
      return;
    }
    if (this.region?.has(face)) return;
    this.showFaces(this.regionOf(face, edge));
  }

  private showFaces(region: Set<number>) {
    this.highlight.geometry.dispose();
    this.highlight.geometry = this.facesGeometry(region);
    this.highlight.visible = true;
    this.region = region;
    this.dirty = true;
  }

  /** Boyanacak alanları seçili renkle gösterir; null ya da boş küme gizler */
  setPicked(faces: Set<number> | null, color = "#1fa463", opacity = 0.92) {
    this.picked.visible = !!faces?.size && !!this.buffers;
    if (this.picked.visible) {
      this.picked.geometry.dispose();
      this.picked.geometry = this.facesGeometry(faces!);
      this.picked.geometry.computeVertexNormals();
      const mat = this.picked.material as THREE.MeshLambertMaterial;
      mat.color.set(color);
      mat.opacity = opacity;
    }
    this.dirty = true;
  }

  /** Modelin birleşik ağdaki yüz aralığı [ilk, son); null: hepsi */
  faceRange(i: number | null): [number, number] {
    const all = (this.buffers?.indices.length ?? 0) / 3;
    if (i === null || !this.objects[i]) return [0, all];
    const from = this.objects.slice(0, i).reduce((s, o) => s + o.faces, 0);
    return [from, from + this.objects[i].faces];
  }

  /** Her modelin en büyük parçasından kopuk parçalar; kapalı boşluklar sayılmaz. Dönen: parça sayısı ve yüzleri */
  looseFaces(target: number | null): { count: number; faces: Set<number> } {
    const faces = new Set<number>();
    let count = 0;
    if (!this.buffers) return { count, faces };
    const { positions: P, indices: I } = this.buffers;
    const up = new Uint32Array(P.length / 3).map((_, i) => i);
    const root = (i: number) => {
      while (up[i] !== i) i = up[i] = up[up[i]];
      return i;
    };
    const list = target !== null ? [target] : this.objects.length ? this.objects.map((_, i) => i) : [null];
    for (const o of list) {
      const [from, to] = this.faceRange(o);
      for (let k = from * 3; k < to * 3; k += 3) {
        const a = root(I[k]);
        up[root(I[k + 1])] = a;
        up[root(I[k + 2])] = a;
      }
      const parts = new Map<number, { volume: number; area: number }>();
      for (let f = from; f < to; f++) {
        const r = root(I[f * 3]);
        let p = parts.get(r);
        if (!p) parts.set(r, (p = { volume: 0, area: 0 }));
        const [a, b, c] = [I[f * 3] * 3, I[f * 3 + 1] * 3, I[f * 3 + 2] * 3];
        const [ux, uy, uz, vx, vy, vz] = [P[b] - P[a], P[b + 1] - P[a + 1], P[b + 2] - P[a + 2], P[c] - P[a], P[c + 1] - P[a + 1], P[c + 2] - P[a + 2]];
        const [x, y, z] = [uy * vz - uz * vy, uz * vx - ux * vz, ux * vy - uy * vx];
        p.area += Math.hypot(x, y, z) / 2;
        p.volume += (P[a] * x + P[a + 1] * y + P[a + 2] * z) / 6;
      }
      if (parts.size < 2) continue;
      const main = [...parts].reduce((x, y) => (y[1].area > x[1].area ? y : x));
      // içteki boşluğun hacmi gövdeninkiyle ters işaretlidir
      const loose = new Set([...parts].filter(([r, p]) => r !== main[0] && p.volume * main[1].volume >= 0).map(([r]) => r));
      count += loose.size;
      if (loose.size) for (let f = from; f < to; f++) if (loose.has(root(I[f * 3]))) faces.add(f);
    }
    return { count, faces };
  }

  /** Tablaya değen düz alan (mm²): modelin en alt düzlemindeki yüzler */
  baseArea(target: number | null): number {
    if (!this.buffers) return 0;
    const { positions: P, indices: I } = this.buffers;
    const [from, to] = this.faceRange(target);
    let low = Infinity;
    for (let k = from * 3; k < to * 3; k++) low = Math.min(low, P[I[k] * 3 + 2]);
    let area = 0;
    for (let f = from; f < to; f++) {
      const [a, b, c] = [I[f * 3] * 3, I[f * 3 + 1] * 3, I[f * 3 + 2] * 3];
      if (Math.max(P[a + 2], P[b + 2], P[c + 2]) < low + 0.05) area += Math.abs((P[b] - P[a]) * (P[c + 1] - P[a + 1]) - (P[b + 1] - P[a + 1]) * (P[c] - P[a])) / 2;
    }
    return area;
  }

  /** Yüzün ortası ve yönü, tıklanmış gibi */
  faceHit(face: number): Hit | null {
    const b = this.buffers;
    if (!b || (face + 1) * 3 > b.indices.length) return null;
    const [p, q, r] = [0, 1, 2].map((k) => new THREE.Vector3().fromArray(b.positions, b.indices[face * 3 + k] * 3));
    return { face, point: p.clone().add(q).add(r).divideScalar(3), normal: q.sub(p).cross(r.sub(p)).normalize() };
  }

  /** Yüzlerin alanı ve alan ağırlıklı ortalama yönü */
  faceInfo(faces: Set<number>): { area: number; normal: Vec3; size: Vec3 } | null {
    if (!this.buffers || !faces.size) return null;
    const { positions: P, indices: I } = this.buffers;
    let area = 0;
    const s = [0, 0, 0];
    const [lo, hi] = [[Infinity, Infinity, Infinity], [-Infinity, -Infinity, -Infinity]];
    for (const f of faces) {
      const [a, b, c] = [I[f * 3] * 3, I[f * 3 + 1] * 3, I[f * 3 + 2] * 3];
      for (let k = 0; k < 3; k++) {
        lo[k] = Math.min(lo[k], P[a + k], P[b + k], P[c + k]);
        hi[k] = Math.max(hi[k], P[a + k], P[b + k], P[c + k]);
      }
      const [ux, uy, uz, vx, vy, vz] = [P[b] - P[a], P[b + 1] - P[a + 1], P[b + 2] - P[a + 2], P[c] - P[a], P[c + 1] - P[a + 1], P[c + 2] - P[a + 2]];
      const [x, y, z] = [uy * vz - uz * vy, uz * vx - ux * vz, ux * vy - uy * vx];
      area += Math.hypot(x, y, z) / 2;
      s[0] += x;
      s[1] += y;
      s[2] += z;
    }
    const l = Math.hypot(...s);
    return { area, size: [hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]], normal: l > 1e-6 ? [s[0] / l, s[1] / l, s[2] / l] : [0, 0, 1] };
  }

  /** Seçili modele deseni tek parça sarmak için ölçüler */
  wrapTables(i = this.selected): WrapTables | null {
    if (!this.buffers) return null;
    const [from, to] = this.faceRange(i);
    return wrapTables(this.buffers.positions, this.buffers.indices, from, to);
  }

  /** Tablaya değmeyen, yatayla açısı `deg`den küçük aşağı bakan yüzler */
  overhang(deg: number): Set<number> {
    const out = new Set<number>();
    if (!this.buffers) return out;
    const { positions: P, indices: I } = this.buffers;
    const limit = -Math.cos((deg * Math.PI) / 180);
    const [from, to] = this.faceRange(this.selected);
    const floor = (this.activeBox()?.min.z ?? 0) + 0.05;
    for (let f = from; f < to; f++) {
      const [a, b, c] = [I[f * 3] * 3, I[f * 3 + 1] * 3, I[f * 3 + 2] * 3];
      if (P[a + 2] < floor && P[b + 2] < floor && P[c + 2] < floor) continue;
      const [ux, uy, uz, vx, vy, vz] = [P[b] - P[a], P[b + 1] - P[a + 1], P[b + 2] - P[a + 2], P[c] - P[a], P[c + 1] - P[a + 1], P[c + 2] - P[a + 2]];
      const z = ux * vy - uy * vx;
      if (z < 0 && z < limit * Math.hypot(uy * vz - uz * vy, uz * vx - ux * vz, z)) out.add(f);
    }
    return out;
  }

  private cutting = false;
  /** Kesit görünümü: eksene dik düzlemin bir yanı gizlenir; null bitirir. `raw`: içi boş, yalnız yüzey; yoksa kesik yer dolu görünür */
  setSection(s: { axis: number; pos: number; flip: boolean; raw?: boolean } | null) {
    this.cutting = !!s;
    if (s) this.markFlipped();
    const was = !!this.material.clippingPlanes;
    if (s) {
      const side = s.flip ? 1 : -1;
      this.clip.normal.set(0, 0, 0).setComponent(s.axis, -side);
      this.clip.constant = s.pos * side;
    }
    this.renderer.localClippingEnabled = !!s;
    this.material.clippingPlanes = s ? [this.clip] : null;
    if (was !== !!s) this.material.needsUpdate = true;
    this.cutUniforms.uCut.value = s && !s.raw ? 1 : 0;
    this.clipLines();
    this.dirty = true;
  }

  /** Desen önizlemesi: model değişmez, desen yüzeyin üstüne ışıklı çizilir */
  setPattern(p: PatternView | null) {
    if (this.pattern) {
      this.scene.remove(this.pattern);
      release(this.pattern.geometry, this.model?.geometry);
      this.pattern.material.uniforms.uTile.value.dispose();
      this.pattern.material.uniforms.uPath.value?.dispose();
      this.pattern.material.dispose();
      this.pattern = null;
    }
    this.dirty = true;
    if (!p || !this.model) return;
    let geo: THREE.BufferGeometry;
    if (p.faces) {
      geo = this.facesGeometry(p.faces);
      if (p.far) geo.setAttribute("aFar", new THREE.BufferAttribute(p.far, 1));
    }
    else {
      const [from, to] = this.faceRange(this.selected);
      const g = this.model.geometry;
      geo = new THREE.BufferGeometry().setAttribute("position", g.getAttribute("position")).setIndex(g.index);
      geo.setDrawRange(from * 3, (to - from) * 3);
    }
    const tex = new THREE.DataTexture(p.data, p.width, p.height, THREE.RedFormat, THREE.UnsignedByteType);
    tex.wrapS = tex.wrapT = p.gap > 0 ? THREE.ClampToEdgeWrapping : THREE.RepeatWrapping;
    tex.minFilter = tex.magFilter = THREE.LinearFilter;
    tex.unpackAlignment = 1;
    tex.needsUpdate = true;
    const a = (p.angle * Math.PI) / 180;
    const m = p.mapping;
    let path: THREE.DataTexture | null = null;
    if (m.kind === "wrap") {
      path = new THREE.DataTexture(Float32Array.from({ length: m.around.length * 2 }, (_, i) => (i % 2 ? m.along : m.around)[i >> 1]), m.around.length, 1, THREE.RGFormat, THREE.FloatType);
      path.needsUpdate = true;
    }
    const mat = new THREE.ShaderMaterial({
      uniforms: {
        uTile: { value: tex },
        uSoften: { value: p.faces && p.far ? p.soften : 0 },
        uCell: { value: new THREE.Vector3(p.size, (p.size * p.height) / p.width, p.gap) },
        uTurn: { value: new THREE.Vector4(Math.cos(a), Math.sin(a), ...p.shift) },
        uQuarter: { value: new THREE.Vector3(...p.turn.map(Number)) },
        uStagger: { value: p.stagger ? 1 : 0 },
        uDepth: { value: p.depth },
        uMap: { value: { box: 0, cylinder: 1, flat: 2, wrap: 3 }[m.kind] },
        uPath: { value: path },
        uMapping: { value: m.kind === "cylinder" ? new THREE.Vector4(...m.center, m.radius, 0) : m.kind === "flat" ? new THREE.Vector4(...m.normal, 0) : m.kind === "wrap" ? new THREE.Vector4(...m.center, m.z0, m.z1) : new THREE.Vector4() },
        uColor: { value: new THREE.Color(p.color) },
      },
      vertexShader: "attribute float aFar;\nvarying vec3 vP;\nvarying float vFar;\nvoid main() {\n  vP = position;\n  vFar = aFar;\n  gl_Position = projectionMatrix * modelViewMatrix * vec4(position, 1.0);\n}",
      fragmentShader: PATTERN_GLSL,
      // yüzleri ters duran dosyada da görünsün (model de iki yüzlü çizilir)
      side: THREE.DoubleSide,
      transparent: true,
      depthWrite: false,
      polygonOffset: true,
      polygonOffsetFactor: -3,
      polygonOffsetUnits: -3,
    });
    this.pattern = new THREE.Mesh(geo, mat);
    this.pattern.frustumCulled = false;
    this.scene.add(this.pattern);
  }

  /** Eklenecek parçanın gövdesi (üçgen köşeleri); null kaldırır */
  setGhost(tris: Float32Array | null) {
    const g = new THREE.BufferGeometry();
    if (tris) g.setAttribute("position", new THREE.BufferAttribute(tris, 3));
    this.ghost.geometry.dispose();
    this.ghost.geometry = (this.ghost.children[0] as THREE.Mesh).geometry = g;
    this.ghost.userData.ready = !!tris;
    this.showGhost();
  }

  private supports: THREE.Group | null = null;
  /** Destek önizlemesi: gövdeler, temas noktaları (yeşil) ve destek inemeyen yerler (kırmızı) */
  setSupports(s: SupportPreview | null) {
    if (this.supports) {
      this.scene.remove(this.supports);
      for (const o of this.supports.children as THREE.Mesh<THREE.BufferGeometry, THREE.Material>[]) {
        o.geometry.dispose();
        o.material.dispose();
      }
      this.supports = null;
    }
    if (s) {
      const g = (this.supports = new THREE.Group());
      const geo = (a: Float32Array) => new THREE.BufferGeometry().setAttribute("position", new THREE.BufferAttribute(a, 3));
      const body = geo(s.tris);
      g.add(new THREE.Mesh(body, new THREE.MeshLambertMaterial({ color: 0xf0883e, flatShading: true, side: THREE.DoubleSide })));
      for (const [a, color] of [[s.points, 0x2ecc71], [s.missed, 0xe5534b]] as const) {
        const dots = new THREE.Points(geo(a), new THREE.PointsMaterial({ color, size: 8 * this.renderer.getPixelRatio(), sizeAttenuation: false }));
        // yüzeyin içinde kaybolmasın
        dots.position.z = -this.radius * 0.003;
        g.add(dots);
      }
      this.scene.add(g);
    }
    this.dirty = true;
  }

  /** Parçayı yerine koyar; null gizler */
  /** Önizlenen parçanın üçgenleri (yerine konmamış; yüzeye oturan parçada yerinde) */
  ghostTris(): Float32Array | null {
    return this.ghost.visible ? ((this.ghost.geometry.getAttribute("position") as THREE.BufferAttribute).array as Float32Array) : null;
  }

  private pins = new THREE.Group();
  /** Aynı parçanın seçilmiş öteki yerleri; `tris` ortak olabilir */
  setPins(list: { tris: Float32Array; place: PartPlace }[], color = "#1fa463") {
    for (const o of this.pins.children as THREE.Mesh[]) {
      o.geometry.dispose();
      (o.material as THREE.Material).dispose();
    }
    this.pins.clear();
    this.scene.add(this.pins);
    for (const { tris, place } of list) {
      const o = new THREE.Mesh(new THREE.BufferGeometry().setAttribute("position", new THREE.BufferAttribute(tris, 3)), (this.ghost.material as THREE.MeshLambertMaterial).clone());
      const [a, b, c] = place.rot;
      (o.material as THREE.MeshLambertMaterial).color.set(color);
      o.matrixAutoUpdate = false;
      o.matrix.set(...a, place.base[0], ...b, place.base[1], ...c, place.base[2], 0, 0, 0, 1);
      o.matrixWorldNeedsUpdate = true;
      o.renderOrder = 2;
      this.pins.add(o);
    }
    this.dirty = true;
  }

  placeGhost(p: PartPlace | null, color: string) {
    if (p) {
      const [a, b, c] = p.rot;
      this.ghost.matrix.set(...a, p.base[0], ...b, p.base[1], ...c, p.base[2], 0, 0, 0, 1);
      this.ghost.matrixWorldNeedsUpdate = true;
      for (const m of [this.ghost, this.ghost.children[0] as THREE.Mesh]) (m.material as THREE.MeshLambertMaterial).color.set(color);
    }
    this.ghost.userData.placed = !!p;
    this.showGhost();
  }

  /** Eklenecek parçanın okları ya da halkaları; null kaldırır. Sürüklerken çağrılırsa tutamaç yerinde kalır */
  setPartGizmo(p: PartGizmo | null) {
    const drag = this.partMove.dragging || (this.part && this.turner.dragging);
    if (p && drag && this.part) {
      this.part = { ...p, at: this.part.at, axes: this.part.axes };
      return;
    }
    const had = !!this.part;
    this.part = p;
    if (p?.kind === "move") {
      this.partAt.position.copy(p.at);
      this.partAt.quaternion.copy(p.axes);
      this.partMove.enabled = true;
      this.partMove.attach(this.partAt);
    } else this.partMove.detach();
    if (p?.kind === "rotate") {
      const g = this.ghost.geometry;
      if (!g.boundingSphere) g.computeBoundingSphere();
      this.turner.show(p.at, Math.max((g.boundingSphere?.radius || 0) * 1.15, this.radius * 0.05), p.axes);
    } else if (had) this.turner.hide();
    if (had && !p) this.partSlide = null;
    this.dirty = true;
  }

  /** Eklenecek parçanın dünyadaki ortası ve yarıçapı */
  ghostSphere(): { center: Vec3; radius: number } | null {
    if (!this.ghost.visible) return null;
    this.ghost.geometry.computeBoundingSphere();
    const s = this.ghost.geometry.boundingSphere!.clone().applyMatrix4(this.ghost.matrix);
    return { center: s.center.toArray(), radius: s.radius };
  }

  private startClay(h: Hit, i: { mode: ClayKind; radius: number; linked: boolean }, e: PointerEvent) {
    const { positions: P, indices: I } = this.buffers!;
    const model = this.model!;
    const range = this.faceRange(this.objectAt(h.face));
    const topo = i.linked ? this.topology() : null;
    const r = i.radius;
    const grip: Grip = { kind: "pull", at: h.point.toArray(), center: h.point.toArray(), axis: [0, 0, 1], radius: r, drag: [0, 0, 0], amount: 0, linked: !!topo };
    if (i.mode === "bend" || i.mode === "twist") {
      const { axis, base } = clayAxis(P, I, clayFaces(P, I, grip, h.face, topo, range), h.point, h.normal, r);
      grip.axis = axis.toArray();
      grip.center = base.toArray();
    } else if (i.mode === "inflate") grip.center = h.point.clone().addScaledVector(h.normal, -Math.min((this.thickness(h) ?? r) / 2, r / 2)).toArray();
    grip.kind = i.mode;
    const faces = clayFaces(P, I, grip, h.face, topo, range);

    // bölge asıl modelde gizlenir, yerine gölgelendiricide biçim değiştiren kopyası çizilir
    const geo = model.geometry;
    const index = geo.index;
    if (index) {
      const cut = index.array.slice();
      for (const f of faces) cut.fill(0, f * 3, f * 3 + 3);
      geo.setIndex(new THREE.BufferAttribute(cut, 1));
    } else {
      const hide = new Uint8Array(I.length);
      for (const f of faces) hide.fill(1, f * 3, f * 3 + 3);
      geo.setAttribute("aHide", new THREE.BufferAttribute(hide, 1));
    }
    const part = clayGeometry(P, I, faces, index ? new THREE.BufferGeometry().setIndex(index).setAttribute("normal", geo.getAttribute("normal")) : geo, r / 14);
    const uniforms = {
      uKind: { value: ["pull", "bend", "twist", "inflate"].indexOf(grip.kind) },
      uCenter: { value: new THREE.Vector3(...grip.center) },
      uAxis: { value: new THREE.Vector3(...grip.axis) },
      uDrag: { value: new THREE.Vector3() },
      uRadius: { value: r },
      uAmount: { value: 0 },
    };
    const mat = new THREE.MeshStandardMaterial({ color: this.material.color, roughness: 0.55, metalness: 0.08, side: THREE.DoubleSide, vertexColors: this.material.vertexColors });
    mat.onBeforeCompile = (sh) => {
      Object.assign(sh.uniforms, uniforms);
      sh.vertexShader =
        CLAY_GLSL +
        sh.vertexShader
          .replace("#include <color_vertex>", "#include <color_vertex>\n#if defined(USE_COLOR_ALPHA) || defined(USE_COLOR)\n  vColor.rgb = pow(vColor.rgb, vec3(2.2));\n#endif")
          .replace("#include <beginnormal_vertex>", "vec3 objectNormal = clayNormal(position, normalize(normal));")
          .replace("#include <begin_vertex>", "vec3 transformed = clay(position);");
    };
    const mesh = new THREE.Mesh(part, mat);
    mesh.frustumCulled = false;
    this.scene.add(mesh);
    this.outline.range.set(0, 0);
    this.frame.visible = false;
    this.clay = {
      grip,
      mesh,
      uniforms,
      start: { x: e.clientX, y: e.clientY },
      moved: false,
      sent: false,
      restore: () => {
        if (index) geo.setIndex(index);
        else geo.deleteAttribute("aHide");
      },
    };
    this.dirty = true;
  }

  private moveClay(e: PointerEvent) {
    const c = this.clay!;
    const g = c.grip;
    const [dx, dy] = [e.clientX - c.start.x, e.clientY - c.start.y];
    c.moved ||= Math.hypot(dx, dy) > 3;
    if (!c.moved) return;
    if (g.kind === "pull" || g.kind === "bend") {
      // tutulan noktadan geçen, kameraya bakan düzlemde sürüklenir
      const at = new THREE.Vector3(...g.at);
      this.aim(e);
      const p = this.raycaster.ray.intersectPlane(new THREE.Plane().setFromNormalAndCoplanarPoint(this.camera.getWorldDirection(new THREE.Vector3()), at), new THREE.Vector3());
      if (!p) return;
      const d = p.sub(at).clampLength(0, g.radius * 3);
      g.drag = d.toArray();
      c.uniforms.uDrag.value.copy(d);
    } else {
      // şişirme: sağa ve yukarı büyütür; burma: yatay sürükleme, bir piksel yarım derece
      g.amount = g.kind === "twist" ? (dx * Math.PI) / 360 : Math.min(1.5, Math.max(-0.8, (dx - dy) / 160));
      c.uniforms.uAmount.value = g.amount;
    }
    this.dirty = true;
  }

  private clearClay() {
    const c = this.clay;
    if (!c) return;
    this.clay = null;
    c.restore();
    this.scene.remove(c.mesh);
    c.mesh.geometry.dispose();
    (c.mesh.material as THREE.Material).dispose();
    this.controls.enabled = true;
    this.placeGizmo();
    this.dirty = true;
  }

  /** Burma/bükme önizlemesi: seçili model (seçim yoksa hepsi) gölgelendiricide biçim değiştirir; null kaldırır */
  setDeform(d: DeformView | null) {
    const drop = () => {
      this.deform?.group.traverse((o) => {
        if (o instanceof THREE.Mesh) {
          release(o.geometry, this.model?.geometry);
          (o.material as THREE.Material).dispose();
        }
      });
      if (this.deform) this.scene.remove(this.deform.group);
      this.deform = null;
    };
    this.dirty = true;
    if (!d || !this.model || !this.buffers) {
      if (!this.deform) return;
      drop();
      if (this.model) this.model.visible = true;
      this.placeGizmo();
      return;
    }
    const key = `${this.model.uuid}/${this.selected}/${d.axis}`;
    if (this.deform?.key !== key) {
      drop();
      const group = new THREE.Group();
      this.objects.forEach((o, i) => {
        if (!o.faces || (this.selected !== null && this.selected !== i)) return;
        group.add(this.deformMesh(i, d.axis));
      });
      this.scene.add(group);
      this.deform = { group, key };
      // asıl model gizlenir; çok modelde yalnız seçili olan noktaya büzülür
      const one = this.selected !== null && this.objects.length > 1;
      this.model.visible = one;
      if (one) {
        this.placeGizmo();
        this.partUniforms.uPartRange.value.copy(this.outline.range);
        this.partUniforms.uPart.value.makeScale(0, 0, 0);
      }
      this.outline.range.set(0, 0);
      this.frame.visible = false;
    }
    for (const m of this.deform.group.children) {
      const u = m.userData.uniforms;
      u.uKind.value = ["twist", "bend", "taper"].indexOf(d.kind);
      u.uAmount.value = d.kind === "taper" ? d.amount : (d.amount * Math.PI) / 180;
      u.uDir.value = (d.dir * Math.PI) / 180;
    }
  }

  private deformMesh(i: number, axis: number): THREE.Mesh {
    const o = this.objects[i];
    const [from, to] = this.faceRange(i);
    const { positions: P, indices: I } = this.buffers!;
    let geo: THREE.BufferGeometry;
    if (o.faces > 60_000) {
      // sık ağ olduğu gibi kullanılır (köşeler asıl modelle ortak)
      const g = this.model!.geometry;
      geo = new THREE.BufferGeometry().setAttribute("position", g.getAttribute("position")).setIndex(g.index);
      geo.setDrawRange(from * 3, (to - from) * 3);
    } else {
      // seyrek ağın uzun üçgenleri bölünür ki eğri görünsün
      const size = new THREE.Vector3(...o.max).sub(new THREE.Vector3(...o.min));
      const max = Math.max(size.length() / 60, 1e-3) ** 2;
      const out: number[] = [];
      const stack: number[][] = [];
      for (let f = from; f < to; f++) {
        stack.push([0, 1, 2].flatMap((k) => [0, 1, 2].map((c) => P[I[f * 3 + k] * 3 + c])));
        while (stack.length) {
          const t = stack.pop()!;
          const l = [0, 3, 6].map((a) => (t[a] - t[(a + 3) % 9]) ** 2 + (t[a + 1] - t[(a + 4) % 9]) ** 2 + (t[a + 2] - t[(a + 5) % 9]) ** 2);
          const k = l.indexOf(Math.max(...l));
          if (l[k] <= max || out.length > 4_000_000) {
            for (const x of t) out.push(x);
            continue;
          }
          const [a, b, c] = [0, 1, 2].map((j) => t.slice(((k + j) % 3) * 3, ((k + j) % 3) * 3 + 3));
          const m = a.map((x, j) => (x + b[j]) / 2);
          stack.push([...a, ...m, ...c], [...m, ...b, ...c]);
        }
      }
      geo = new THREE.BufferGeometry().setAttribute("position", new THREE.Float32BufferAttribute(out, 3));
    }
    const p = (v: Vec3) => [v[(axis + 1) % 3], v[(axis + 2) % 3], v[axis]];
    const [lo, hi] = [p(o.min), p(o.max)];
    const row = (k: number) => [0, 1, 2].map((c) => (c === k % 3 ? 1 : 0));
    const uniforms = {
      uTurn: { value: new THREE.Matrix3().set(...([...row(axis + 1), ...row(axis + 2), ...row(axis)] as Parameters<THREE.Matrix3["set"]>)) },
      uBase: { value: new THREE.Vector3((lo[0] + hi[0]) / 2, (lo[1] + hi[1]) / 2, lo[2]) },
      uHeight: { value: Math.max(hi[2] - lo[2], 1e-3) },
      uAmount: { value: 0 },
      uDir: { value: 0 },
      uKind: { value: 0 },
    };
    const mat = new THREE.MeshStandardMaterial({ color: 0x8fc7a6, roughness: 0.6, side: THREE.DoubleSide, flatShading: true });
    mat.onBeforeCompile = (sh) => {
      Object.assign(sh.uniforms, uniforms);
      sh.vertexShader = DEFORM_GLSL + sh.vertexShader.replace("#include <begin_vertex>", "vec3 transformed = deformed(position);");
    };
    const mesh = new THREE.Mesh(geo, mat);
    mesh.userData.uniforms = uniforms;
    mesh.frustumCulled = false;
    return mesh;
  }

  /** Görüntüyü çizen ekran kartı */
  gpu(): string {
    const g = this.renderer.getContext();
    const x = g.getExtension("WEBGL_debug_renderer_info");
    const s = String(g.getParameter(x ? x.UNMASKED_RENDERER_WEBGL : g.RENDERER));
    // "ANGLE (Intel, Intel(R) Iris(R) Xe Graphics (0x0000A7A1) Direct3D11 …)" → yalnız kartın adı
    return (/^ANGLE \([^,]+, (.+?)(?: \(0x| Direct3D|, )/.exec(s)?.[1] ?? s).trim();
  }

  private showGhost() {
    this.ghost.visible = !!(this.ghost.userData.ready && this.ghost.userData.placed);
    this.dirty = true;
  }

  // ---------------------------------------------------------------- kesme düzlemi

  /** Kesme düzlemi önizlemesi: okla kaydırılır, halkalarla eğilir; null ise gizlenir */
  setCutPlane(spec: CutPlane | null) {
    const box = this.activeBox();
    if (!spec || !box) {
      if (this.cut) {
        this.cutMove.detach();
        this.cutTurn.hide();
        this.cutMove.enabled = true;
        this.scene.remove(this.cut.group);
        this.cut.group.traverse((o) => {
          const m = o as THREE.Mesh;
          m.geometry?.dispose();
          (m.material as THREE.Material)?.dispose();
        });
        this.cut = null;
      }
      this.dirty = true;
      return;
    }
    if (!this.cut) {
      const geo = new THREE.PlaneGeometry(1, 1);
      const plane = new THREE.Group();
      plane.add(
        new THREE.Mesh(geo, new THREE.MeshBasicMaterial({ color: 0xe5484d, transparent: true, opacity: 0.22, side: THREE.DoubleSide, depthWrite: false })),
        new THREE.LineSegments(new THREE.EdgesGeometry(geo), new THREE.LineBasicMaterial({ color: 0xe5484d }))
      );
      const group = new THREE.Group();
      group.add(plane);
      group.renderOrder = 5;
      this.scene.add(group);
      this.cut = { group, plane, spec };
      this.cutMove.attach(group);
    }
    this.cut.spec = spec;
    this.cut.plane.scale.setScalar(box.getSize(new THREE.Vector3()).length() * 1.1 + 4);
    // sürüklerken konumu tutamaç belirler
    if (!this.cutMove.dragging && !this.cutTurn.dragging) {
      const n = new THREE.Vector3(...spec.normal).normalize();
      const c = box.getCenter(new THREE.Vector3());
      this.cut.group.position.copy(c).addScaledVector(n, spec.offset - c.dot(n));
      // yön aynıysa duruş korunur: halkaların tutamaçları sürükleme bitince yer değiştirmesin
      if (new THREE.Vector3(0, 0, 1).applyQuaternion(this.cut.group.quaternion).dot(n) < 0.999999) this.cut.group.quaternion.setFromUnitVectors(new THREE.Vector3(0, 0, 1), n);
      if (!this.conn) this.showCutTurn();
    }
    this.dirty = true;
  }

  /** Halkalar düzlemin merkezinde ve duruşunda, Döndür aracındakiyle aynı boyda */
  private showCutTurn() {
    const box = this.activeBox();
    if (this.cut && box && !this.cutTurn.dragging) this.cutTurn.show(this.cut.group.position, box.getSize(new THREE.Vector3()).length() * 0.45, this.cut.group.quaternion);
  }

  private endCutTurn() {
    this.cutTurn.end();
    this.cutMove.enabled = this.controls.enabled = true;
    this.renderer.domElement.style.cursor = "";
    this.showCutTurn();
    this.dirty = true;
  }

  private cutChanged() {
    if (!this.cut) return;
    if (!this.cutTurn.dragging) this.showCutTurn();
    const n = new THREE.Vector3(0, 0, 1).applyQuaternion(this.cut.group.quaternion);
    this.cut.spec.onChange(n.toArray(), n.dot(this.cut.group.position));
  }

  // ---------------------------------------------------------------- kesit bağlantıları

  setConnectors(spec: ConnectorView | null) {
    if (this.connDrag) return;
    if (this.conn) {
      this.scene.remove(this.conn.group);
      this.conn.group.traverse((o) => {
        const m = o as THREE.Mesh;
        m.geometry?.dispose();
        (m.material as THREE.Material)?.dispose();
      });
      this.conn = null;
      this.renderer.domElement.style.cursor = "";
    }
    const on = !!spec;
    if (this.cut) {
      // yer seçerken düzlem tutamaçları araya girmesin
      this.cut.plane.visible = !on;
      if (on) {
        this.cutMove.detach();
        this.cutTurn.hide();
      } else {
        this.cutMove.attach(this.cut.group);
        this.showCutTurn();
      }
    }
    this.renderer.localClippingEnabled = on;
    this.material.clippingPlanes = on ? [this.clip] : null;
    if (spec) {
      const n = new THREE.Vector3(...spec.normal).normalize();
      const group = new THREE.Group();
      const section = new THREE.Mesh(
        new THREE.BufferGeometry().setAttribute("position", new THREE.Float32BufferAttribute(spec.section.flat(), 3)),
        new THREE.MeshBasicMaterial({ color: 0x5b8def, side: THREE.DoubleSide, polygonOffset: true, polygonOffsetFactor: 1, polygonOffsetUnits: 1 })
      );
      group.add(section);
      const pins = spec.outlines.map((o, i) => {
        const k = o.length;
        const pos: number[] = [];
        const at = (j: number, h: number) => pos.push(o[j % k][0] + n.x * h, o[j % k][1] + n.y * h, o[j % k][2] + n.z * h);
        const [lo, hi] = [-spec.below, spec.above];
        for (let j = 0; j < k; j++) {
          for (const [q, h] of [[j, lo], [j + 1, lo], [j + 1, hi], [j, lo], [j + 1, hi], [j, hi]]) at(q, h);
          if (j > 0 && j < k - 1) for (const h of [lo, hi]) for (const q of [0, j, j + 1]) at(q, h);
        }
        const geo = new THREE.BufferGeometry().setAttribute("position", new THREE.Float32BufferAttribute(pos, 3));
        geo.computeVertexNormals();
        const pin = new THREE.Mesh(geo, new THREE.MeshStandardMaterial({ color: spec.ok[i] ? 0x1fa463 : 0xe5484d, roughness: 0.6, side: THREE.DoubleSide, transparent: true, opacity: 0.85 }));
        pin.renderOrder = 6;
        group.add(pin);
        return pin;
      });
      this.scene.add(group);
      this.conn = { spec, group, section, pins };
    }
    this.dirty = true;
  }

  /** Kesitin kamera tarafındaki yarısını gizler */
  private aimClip() {
    if (!this.conn) return;
    const { normal, offset } = this.conn.spec;
    const n = new THREE.Vector3(...normal).normalize();
    const side = n.dot(this.camera.position) > offset ? -1 : 1;
    this.clip.normal.copy(n).multiplyScalar(side);
    this.clip.constant = -offset * side;
  }

  private connAt(e: PointerEvent): number {
    if (!this.conn) return -1;
    this.aim(e);
    const h = this.raycaster.intersectObjects(this.conn.pins, false)[0];
    return h ? this.conn.pins.indexOf(h.object as THREE.Mesh) : -1;
  }

  private onSection(e: PointerEvent): THREE.Vector3 | null {
    if (!this.conn) return null;
    this.aim(e);
    return this.raycaster.intersectObject(this.conn.section, false)[0]?.point ?? null;
  }

  // ---------------------------------------------------------------- it/çek

  setPull(spec: PullView | null) {
    if (this.pull) {
      this.pullMove.detach();
      this.scene.remove(this.pull.at);
      this.pull = null;
    }
    this.highlight.position.set(0, 0, 0);
    if (spec) {
      const at = new THREE.Object3D();
      at.position.set(...spec.point);
      at.quaternion.setFromUnitVectors(new THREE.Vector3(0, 0, 1), new THREE.Vector3(...spec.normal));
      this.scene.add(at);
      this.pull = { spec, at };
      this.setHighlight(spec.face);
      this.pullMove.enabled = true;
      this.pullMove.attach(at);
    } else this.setHighlight(null);
    this.dirty = true;
  }

  private pullDist(): number {
    const { spec, at } = this.pull!;
    return at.position.clone().sub(new THREE.Vector3(...spec.point)).dot(new THREE.Vector3(...spec.normal));
  }

  private pullChanged() {
    if (!this.pull) return;
    this.highlight.position.copy(this.pull.at.position).sub(new THREE.Vector3(...this.pull.spec.point));
    this.pull.spec.onChange(this.pullDist());
  }

  private async commitPull() {
    const p = this.pull;
    if (!p) return;
    const d = this.pullDist();
    if (Math.abs(d) < 1e-3) return;
    this.pullMove.enabled = false;
    if (!(await p.spec.onCommit(d)) && this.pull === p) this.setPull(p.spec);
  }

  /** PNG ekran görüntüsü */
  snapshot(): string {
    // tutamaçlar ve vurgular görüntüye girmez
    const extras = [...(this.cuts ? [this.cuts.group] : []), this.rests, this.tc.getHelper(), this.turner.group, this.cutMove.getHelper(), this.cutTurn.group, this.pullMove.getHelper(), this.partMove.getHelper(), this.highlight, this.picked, this.ghost, this.pins, this.rounds, ...(this.supports ? [this.supports] : []), ...(this.pattern ? [this.pattern] : []), this.frame, this.brush, this.grabLine, ...(this.measure ? [this.measure.group] : []), ...(this.conn ? [this.conn.group] : []), ...(this.cut ? [this.cut.group] : [])];
    const vis = extras.map((o) => o.visible);
    extras.forEach((o) => (o.visible = false));
    this.renderer.render(this.scene, this.camera);
    extras.forEach((o, k) => (o.visible = vis[k]));
    this.dirty = true;
    return this.renderer.domElement.toDataURL("image/png");
  }
}
