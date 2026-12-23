import * as THREE from "three";

const QUAD = "varying vec2 vUv;\nvoid main() { vUv = uv; gl_Position = vec4(position.xy, 0.0, 1.0); }";

/**
 * Seçili modelin dış hattı: model önce tek renk maskeye çizilir, sonra maskenin kenarı ekrana kalın çizgi olarak
 * basılır. Önünde başka model olsa da görünür.
 */
export class Outline {
  /** köşe aralığı [baş, son): bu aralığın dışındaki köşeler çizilmez */
  readonly range = new THREE.Vector2(0, 0);
  /** sürüklenen modelin geçici dönüşümü */
  readonly part = new THREE.Matrix4();
  /** kesitte görünen yan: normal + sabit; sıfır normal kesmez */
  private clip = new THREE.Vector4(0, 0, 0, 1);
  private target = new THREE.WebGLRenderTarget(1, 1, { samples: 4 });
  private maskScene = new THREE.Scene();
  private screen = new THREE.Scene();
  private flat = new THREE.Camera();
  private mask: THREE.Mesh;
  private edge: THREE.ShaderMaterial;
  private size = new THREE.Vector2();
  private drawn: number[] = [];

  constructor(color: number) {
    this.mask = new THREE.Mesh(
      new THREE.BufferGeometry(),
      new THREE.ShaderMaterial({
        side: THREE.DoubleSide,
        uniforms: { uRange: { value: this.range }, uPart: { value: this.part }, uClip: { value: this.clip } },
        vertexShader: `uniform vec2 uRange;
uniform mat4 uPart;
uniform vec4 uClip;
varying float vKeep;
void main() {
  vKeep = dot(uClip, modelMatrix * uPart * vec4(position, 1.0));
  bool on = float(gl_VertexID) >= uRange.x && float(gl_VertexID) < uRange.y;
  gl_Position = on ? projectionMatrix * modelViewMatrix * uPart * vec4(position, 1.0) : vec4(2.0, 2.0, 2.0, 1.0);
}`,
        fragmentShader: "varying float vKeep;\nvoid main() { if (vKeep < 0.0) discard; gl_FragColor = vec4(1.0); }",
      })
    );
    this.mask.frustumCulled = this.mask.matrixAutoUpdate = false;
    this.maskScene.add(this.mask);
    this.edge = new THREE.ShaderMaterial({
      transparent: true,
      depthTest: false,
      depthWrite: false,
      uniforms: { uMask: { value: this.target.texture }, uPx: { value: new THREE.Vector2() }, uColor: { value: new THREE.Color().setHex(color, THREE.LinearSRGBColorSpace) } },
      vertexShader: QUAD,
      fragmentShader: `varying vec2 vUv;
uniform sampler2D uMask;
uniform vec2 uPx;
uniform vec3 uColor;
void main() {
  float m = texture2D(uMask, vUv).r;
  float near = 0.0;
  for (int i = 0; i < 16; i++) {
    float a = float(i) * 0.3926991;
    vec2 d = vec2(cos(a), sin(a)) * uPx;
    near = max(near, max(texture2D(uMask, vUv + d).r, texture2D(uMask, vUv + d * 0.5).r));
  }
  // yalnız dışta çizgi: modelin rengi değişmez
  gl_FragColor = vec4(uColor, near * (1.0 - m));
}`,
    });
    const quad = new THREE.Mesh(new THREE.PlaneGeometry(2, 2), this.edge);
    quad.frustumCulled = false;
    this.screen.add(quad);
  }

  setColor(color: number) {
    this.edge.uniforms.uColor.value.setHex(color, THREE.LinearSRGBColorSpace);
  }

  render(r: THREE.WebGLRenderer, model: THREE.Mesh, camera: THREE.Camera, clip: THREE.Plane | null = null) {
    if (this.range.y <= this.range.x) return;
    if (clip) this.clip.set(...clip.normal.toArray(), clip.constant);
    else this.clip.set(0, 0, 0, 1);
    r.getDrawingBufferSize(this.size);
    this.target.setSize(this.size.x, this.size.y);
    // maske yalnız bakış, model ya da seçim değişince çizilir: fare gezinirken büyük model iki kez çizilmesin
    const key = [...camera.matrixWorldInverse.elements, ...camera.projectionMatrix.elements, ...model.matrixWorld.elements, ...this.part.elements, this.range.x, this.range.y, model.geometry.id, ...this.clip.toArray(), this.size.x, this.size.y];
    const same = key.length === this.drawn.length && key.every((x, i) => x === this.drawn[i]);
    this.drawn = key;
    const px = 3 * r.getPixelRatio();
    this.edge.uniforms.uPx.value.set(px / this.size.x, px / this.size.y);
    this.mask.geometry = model.geometry;
    this.mask.matrixWorld.copy(model.matrixWorld);
    this.mask.matrixWorldAutoUpdate = false;
    if (!same) {
      const alpha = r.getClearAlpha();
      r.setClearAlpha(0);
      r.setRenderTarget(this.target);
      r.clear();
      r.render(this.maskScene, camera);
      r.setRenderTarget(null);
      r.setClearAlpha(alpha);
    }
    const auto = r.autoClear;
    r.autoClear = false;
    r.render(this.screen, this.flat);
    r.autoClear = auto;
  }

  dispose() {
    this.target.dispose();
    this.edge.dispose();
    (this.mask.material as THREE.Material).dispose();
  }
}

/** Kutunun sekiz köşesinde kısa ayraçlar: seçili modelin ölçüsünü ve tabladaki yerini gösterir */
export function cornerFrame(min: THREE.Vector3, max: THREE.Vector3): THREE.BufferGeometry {
  const size = max.clone().sub(min);
  const longest = Math.max(size.x, size.y, size.z);
  // yüzeyle üst üste binip titremesin diye biraz dışarıda; altta tabla hizasında kalır
  const pad = longest * 0.005;
  const lo = [min.x - pad, min.y - pad, min.z];
  const hi = [max.x + pad, max.y + pad, max.z + pad];
  const pos: number[] = [];
  for (let c = 0; c < 8; c++) {
    const p = [0, 1, 2].map((i) => ((c >> i) & 1 ? hi[i] : lo[i]));
    for (let i = 0; i < 3; i++) {
      const q = p.slice();
      q[i] += ((c >> i) & 1 ? -1 : 1) * Math.min(longest * 0.12, (hi[i] - lo[i]) * 0.35);
      pos.push(...p, ...q);
    }
  }
  return new THREE.BufferGeometry().setAttribute("position", new THREE.Float32BufferAttribute(pos, 3));
}
