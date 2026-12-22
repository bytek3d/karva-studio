import * as THREE from "three";

const COLORS = [0xff2020, 0x18e018, 0x3048ff];
const AXIS = [new THREE.Vector3(1, 0, 0), new THREE.Vector3(0, 1, 0), new THREE.Vector3(0, 0, 1)];
/** tutamacın halkadaki yeri: X önde, Y üstte, Z sağda */
const REST = [new THREE.Vector3(0, -1, 0), new THREE.Vector3(0, 0, 1), new THREE.Vector3(1, 0, 0)];
const SEGMENTS = 96;
const DEG = Math.PI / 180;
/** tutamaç küpünün ekrandaki boyu (px) */
const HANDLE_PX = 13;

interface Ring {
  /** sürüklerken ekseni çevresinde döner */
  turn: THREE.Group;
  handle: THREE.Group;
  stem: THREE.Line;
  /** açı ölçeği: yalnız sürüklerken */
  scale: THREE.Group;
  line: THREE.LineBasicMaterial;
  solid: THREE.MeshLambertMaterial;
}

interface Drag {
  axis: number;
  /** başlangıç açısı; halka yandan görünüyorsa düzlem yerine kaydırma yönü kullanılır */
  from: number;
  slide: { plane: THREE.Plane; start: THREE.Vector3; dir: THREE.Vector3 } | null;
}

/**
 * Bambu Studio tarzı döndürme tutamacı: modelin çevresinde üç ince halka, her birinde çift oklu tutamaç.
 * Sürüklerken yalnız tutulan eksen kalır; fare halkanın içindeyken 45°, halkanın hemen dışındaki ölçekte 5° adımla
 * döner, daha dışarıda serbesttir.
 */
export class RotateGizmo {
  readonly group = new THREE.Group();
  enabled = true;
  private rings: Ring[] = [];
  private radius = 1;
  /** tutamaç merkezinin uzaklığı ve bir pikselin tutamaç yakınındaki boyu (mm) */
  private reach = 1;
  private px = 1;
  private hover: number | null = null;
  private drag: Drag | null = null;

  /** `axes`: kullanılacak halkalar (0 X, 1 Y, 2 Z) */
  constructor(private axes: number[] = [0, 1, 2]) {
    this.group.visible = false;
    for (let i = 0; i < 3; i++) {
      const line = new THREE.LineBasicMaterial({ color: COLORS[i], transparent: true, depthTest: false });
      const solid = new THREE.MeshLambertMaterial({ color: COLORS[i], emissive: COLORS[i], emissiveIntensity: 0.25, transparent: true, depthTest: false });
      const side = new THREE.Vector3().crossVectors(AXIS[i], REST[i]);
      const at = (a: number, r: number) => REST[i].clone().multiplyScalar(Math.cos(a) * r).addScaledVector(side, Math.sin(a) * r);
      const lines = (p: THREE.Vector3[]) => new THREE.BufferGeometry().setFromPoints(p);

      const circle = new THREE.LineLoop(lines(Array.from({ length: SEGMENTS }, (_, k) => at((k / SEGMENTS) * 2 * Math.PI, 1))), line);
      const stem = new THREE.Line(lines([new THREE.Vector3(), REST[i]]), line);
      const handle = new THREE.Group();
      handle.add(new THREE.Mesh(new THREE.BoxGeometry(1, 1, 1), solid));
      for (const s of [1, -1]) {
        const cone = new THREE.Mesh(new THREE.ConeGeometry(0.5, 1.9, 16), solid);
        cone.position.copy(side).multiplyScalar(s * 1.6);
        cone.quaternion.setFromUnitVectors(new THREE.Vector3(0, 1, 0), side.clone().multiplyScalar(s));
        handle.add(cone);
      }
      const ticks: THREE.Vector3[] = [];
      for (let a = 0; a < 360; a += 5) ticks.push(at(a * DEG, 1), at(a * DEG, a % 45 ? 1.05 : 1.1));
      // başlangıç yönü ve 45° adım bölgesi
      ticks.push(new THREE.Vector3(), at(0, 1.1));
      for (let a = 0; a < 360; a += 45) ticks.push(at(a * DEG, 1 / 3), at(a * DEG, 2 / 3));
      const scale = new THREE.Group();
      scale.add(new THREE.LineSegments(lines(ticks), line));
      scale.visible = false;

      const turn = new THREE.Group();
      turn.add(stem, handle);
      this.group.add(turn, circle, scale);
      circle.name = "circle";
      this.rings.push({ turn, handle, stem, scale, line, solid });
      circle.userData.axis = i;
    }
    this.group.traverse((o) => {
      o.renderOrder = 12;
      o.frustumCulled = false;
    });
  }

  get dragging() {
    return !!this.drag;
  }

  /** Işın halkanın kendi eksen takımına çevrilir */
  private local(ray: THREE.Ray): THREE.Ray {
    const q = this.group.quaternion.clone().invert();
    const c = this.group.position;
    return new THREE.Ray(ray.origin.clone().sub(c).applyQuaternion(q).add(c), ray.direction.clone().applyQuaternion(q));
  }

  /** `radius`: halkanın yarıçapı (mm), `orient`: eksen takımı (dönüşler buna göre) */
  show(center: THREE.Vector3, radius: number, orient?: THREE.Quaternion) {
    if (orient) this.group.quaternion.copy(orient);
    else this.group.quaternion.identity();
    this.group.position.copy(center);
    this.radius = Math.max(radius, 1e-3);
    this.group.visible = true;
    this.enabled = true;
    this.end();
  }

  hide() {
    this.group.visible = false;
    this.hover = null;
    this.end();
  }

  /** Her çizimden önce: tutamaçlar ekranda hep aynı boyda kalır */
  update(camera: THREE.PerspectiveCamera, height: number) {
    if (!this.group.visible) return;
    const dist = camera.position.distanceTo(this.group.position);
    this.px = (2 * Math.tan((camera.fov * DEG) / 2) * dist) / Math.max(height, 1);
    this.reach = Math.max(this.radius * 1.16, this.radius + this.px * HANDLE_PX * 1.5);
    this.rings.forEach((r, i) => {
      r.stem.scale.setScalar(this.reach);
      r.handle.position.copy(REST[i]).multiplyScalar(this.reach);
      r.handle.scale.setScalar(this.px * HANDLE_PX);
      r.scale.scale.setScalar(this.radius);
      const only = this.shown(i);
      r.turn.visible = only;
      r.scale.visible = this.drag?.axis === i;
      const c = new THREE.Color(COLORS[i]);
      if ((this.drag?.axis ?? this.hover) === i) c.lerp(new THREE.Color(0xffffff), 0.45);
      r.line.color.copy(c);
      r.solid.color.copy(c);
    });
    for (const o of this.group.children) {
      if (o.name !== "circle") continue;
      o.scale.setScalar(this.radius);
      o.visible = this.shown(o.userData.axis);
    }
  }

  /** Sürüklerken yalnız tutulan halka kalır */
  private shown(axis: number) {
    return this.drag ? this.drag.axis === axis : this.axes.includes(axis);
  }

  /** Işının altındaki eksen: önce tutamaçlar, sonra halkalar */
  private pick(ray: THREE.Ray): number | null {
    if (!this.group.visible || !this.enabled) return null;
    const c = this.group.position;
    const size = this.px * HANDLE_PX;
    let best: number | null = null;
    let near = Infinity;
    for (const i of this.axes) {
      const side = new THREE.Vector3().crossVectors(AXIS[i], REST[i]).multiplyScalar(size * 2.4);
      const at = REST[i].clone().multiplyScalar(this.reach).add(c);
      const on = new THREE.Vector3();
      if (ray.distanceSqToSegment(at.clone().add(side), at.clone().sub(side), on) > (size * 0.75) ** 2) continue;
      const d = on.distanceTo(ray.origin);
      if (d < near) [near, best] = [d, i];
    }
    if (best !== null) return best;
    let gap = (this.px * 6) ** 2;
    for (const i of this.axes) {
      const side = new THREE.Vector3().crossVectors(AXIS[i], REST[i]);
      const at = (k: number) => {
        const a = (k / SEGMENTS) * 2 * Math.PI;
        return REST[i].clone().multiplyScalar(Math.cos(a) * this.radius).addScaledVector(side, Math.sin(a) * this.radius).add(c);
      };
      for (let k = 0; k < SEGMENTS; k++) {
        const d = ray.distanceSqToSegment(at(k), at(k + 1));
        if (d < gap) [gap, best] = [d, i];
      }
    }
    return best;
  }

  /** Vurguyu günceller; değiştiyse `true` */
  setHover(ray: THREE.Ray): boolean {
    const old = this.hover;
    this.hover = this.pick(this.local(ray));
    return this.hover !== old;
  }

  get hovered() {
    return this.hover !== null;
  }

  /** Merkezden bakınca ışının halka düzlemindeki açısı ve uzaklığı */
  private angle(ray: THREE.Ray, axis: number): { a: number; r: number } | null {
    const p = ray.intersectPlane(new THREE.Plane().setFromNormalAndCoplanarPoint(AXIS[axis], this.group.position), new THREE.Vector3());
    if (!p) return null;
    p.sub(this.group.position);
    const side = new THREE.Vector3().crossVectors(AXIS[axis], REST[axis]);
    return { a: Math.atan2(p.dot(side), p.dot(REST[axis])), r: p.length() };
  }

  /** Tutulacak bir şey varsa sürüklemeyi başlatır */
  start(world: THREE.Ray): boolean {
    const ray = this.local(world);
    const axis = this.pick(ray);
    if (axis === null) return false;
    const n = AXIS[axis];
    const hit = Math.abs(n.dot(ray.direction)) > 0.2 ? this.angle(ray, axis) : null;
    if (hit) this.drag = { axis, from: hit.a, slide: null };
    else {
      const plane = new THREE.Plane().setFromNormalAndCoplanarPoint(ray.direction.clone().negate(), this.group.position);
      const start = ray.intersectPlane(plane, new THREE.Vector3());
      if (!start) return false;
      this.drag = { axis, from: 0, slide: { plane, start, dir: new THREE.Vector3().crossVectors(n, plane.normal).normalize() } };
    }
    return true;
  }

  /** Sürükleme sürerken modelin dönüşü; `coarse` (Shift): 15° adım */
  move(world: THREE.Ray, coarse: boolean): THREE.Quaternion | null {
    const ray = this.local(world);
    const d = this.drag;
    if (!d) return null;
    let a: number;
    let step = 0;
    if (d.slide) {
      const p = ray.intersectPlane(d.slide.plane, new THREE.Vector3());
      if (!p) return null;
      a = p.sub(d.slide.start).dot(d.slide.dir) / this.radius;
    } else {
      const h = this.angle(ray, d.axis);
      if (!h) return null;
      a = h.a - d.from;
      const r = h.r / this.radius;
      if (r > 1 / 3 && r < 2 / 3) step = 45 * DEG;
      else if (r >= 1 && r <= 1.1) step = 5 * DEG;
    }
    if (coarse) step = 15 * DEG;
    if (step) a = Math.round(a / step) * step;
    a = Math.atan2(Math.sin(a), Math.cos(a));
    const q = new THREE.Quaternion().setFromAxisAngle(AXIS[d.axis], a);
    this.rings[d.axis].turn.quaternion.copy(q);
    return q;
  }

  /** Sürüklemeyi bitirir, tutamaçları yerine alır */
  end() {
    this.drag = null;
    for (const r of this.rings) r.turn.quaternion.identity();
  }

  dispose() {
    this.group.traverse((o) => {
      const m = o as THREE.Mesh;
      m.geometry?.dispose();
      (m.material as THREE.Material | undefined)?.dispose();
    });
  }
}
