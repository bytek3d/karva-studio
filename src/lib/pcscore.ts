/** Bilgisayar puanı: programın kendi işine göre 10 üzerinden. Eşikler amaca göredir, başka programların puanlarıyla kıyaslanmaz */
export interface Measured {
  /** 1 milyon üçgende ağır işlem (sn) */
  seconds: number;
  /** ekran kartının saniyede çizdiği üçgen (milyon); 0: çizilemedi */
  mtris: number;
}

const KEY = "pcScore";

export function savedMeasure(): Measured | null {
  try {
    const m = JSON.parse(localStorage.getItem(KEY) ?? "null");
    return m && m.seconds > 0 && m.mtris >= 0 ? m : null;
  } catch {
    return null;
  }
}

export const saveMeasure = (m: Measured) => localStorage.setItem(KEY, JSON.stringify(m));

export const isSoftware = (gpu: string) => /swiftshader|basic render|llvmpipe|software/i.test(gpu);

const clamp = (n: number) => Math.min(10, Math.max(1, n));

/** 0,5 sn ve altı 10; süre her ikiye katlandığında 2 puan düşer */
export const cpuScore = (seconds: number) => clamp(10 - 2 * Math.log2(seconds / 0.5));
/** 32 GB 10, 16 GB 8, 8 GB 5, 4 GB 2 */
export const ramScore = (gb: number) => clamp(8 + (gb > 16 ? 2 : 3) * Math.log2(gb / 16));
/** 3 milyon üçgenlik modelde 60 kare 10; kare hızı her yarıya indiğinde 2 puan düşer */
export const gpuScore = (mtris: number, gpu: string) => (mtris <= 0 ? 1 : Math.min(isSoftware(gpu) ? 2 : 10, clamp(10 + 2 * Math.log2(mtris / 180))));

/** En zayıf parça deneyimi belirler: ortalama ile en düşüğün ortası */
export const totalScore = (s: number[]) => (Math.min(...s) + s.reduce((a, b) => a + b, 0) / s.length) / 2;

/** Ekran kartı hızı (milyon üçgen/sn): görünmeyen küçük bir tuvale ~0,4 sn çizer */
export function measureGpu(): number {
  const canvas = document.createElement("canvas");
  canvas.width = 1280;
  canvas.height = 800;
  const gl = canvas.getContext("webgl2", { powerPreference: "high-performance", antialias: true });
  if (!gl) return 0;
  try {
    const p = gl.createProgram();
    const add = (type: number, src: string) => {
      const s = gl.createShader(type)!;
      gl.shaderSource(s, src);
      gl.compileShader(s);
      gl.attachShader(p, s);
    };
    // 1000 × 500 kareli küre, köşeler numaradan hesaplanır (bellek ayrılmaz)
    add(
      gl.VERTEX_SHADER,
      `#version 300 es
      uniform float a; out vec3 n;
      void main() {
        int q = gl_VertexID / 6, k = gl_VertexID % 6;
        vec2 c = vec2(q % 1000, q / 1000) + vec2(k == 1 || k == 2 || k == 4, k == 2 || k == 4 || k == 5);
        float u = c.x * 0.00628318 + a, v = c.y * 0.00628318;
        n = vec3(sin(v) * cos(u), cos(v), sin(v) * sin(u));
        gl_Position = vec4(n.x * 0.55, n.y * 0.9, n.z * 0.5, 1.0);
      }`,
    );
    add(
      gl.FRAGMENT_SHADER,
      `#version 300 es
      precision highp float; in vec3 n; out vec4 o;
      void main() { vec3 m = normalize(n); float d = max(dot(m, vec3(0.4, 0.7, -0.6)), 0.0); o = vec4(vec3(0.2 + 0.7 * d + 0.3 * pow(d, 24.0)), 1.0); }`,
    );
    gl.linkProgram(p);
    if (!gl.getProgramParameter(p, gl.LINK_STATUS)) return 0;
    gl.useProgram(p);
    gl.enable(gl.DEPTH_TEST);
    const angle = gl.getUniformLocation(p, "a");
    const px = new Uint8Array(4);
    const frame = (i: number) => {
      gl.uniform1f(angle, i * 0.01);
      gl.clear(gl.COLOR_BUFFER_BIT | gl.DEPTH_BUFFER_BIT);
      gl.drawArrays(gl.TRIANGLES, 0, 3_000_000);
      // çizim bitene kadar bekletir
      gl.readPixels(640, 400, 1, 1, gl.RGBA, gl.UNSIGNED_BYTE, px);
    };
    const warm = performance.now();
    let i = 0;
    do frame(i++);
    while (performance.now() - warm < 150);
    const t = performance.now();
    let n = 0;
    do {
      frame(i++);
      n++;
    } while (performance.now() - t < 350);
    return px[3] && !gl.getError() ? (n * 1000) / (performance.now() - t) : 0;
  } finally {
    gl.getExtension("WEBGL_lose_context")?.loseContext();
  }
}
