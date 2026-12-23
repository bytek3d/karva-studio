import type { ReactNode } from "react";

/**
 * Şerit menü çizimleri (32×32). Gövde yüzleri tema değişkenlerinden (--art-1..3), eylemi anlatan kısım vurgu
 * renginden gelir. Boya araçları seçili rengi `--paint` ile gösterir.
 */
const G = "var(--color-accent)";
const INK = "var(--art-ink)";
const BLUE = "#4b8ff0";
const AMBER = "#eaa23a";
const RED = "#e5534b";
const PAINT = "var(--paint, #d93a3a)";

type P = [number, number];
const pts = (p: P[]) => p.map((x) => x.map((v) => +v.toFixed(2)).join(",")).join(" ");

/** İzometrik küp: `r` kenar yarıçapı; yüz renkleri [üst, sol, sağ] */
function Cube({ x, y, r, c = ["var(--art-1)", "var(--art-2)", "var(--art-3)"], o = 1 }: { x: number; y: number; r: number; c?: [string, string, string] | string[]; o?: number }) {
  const w = r * 0.87;
  const h = r / 2;
  return (
    <g stroke={INK} strokeWidth={1} strokeLinejoin="round" opacity={o}>
      <polygon points={pts([[x, y - r], [x + w, y - h], [x, y], [x - w, y - h]])} fill={c[0]} />
      <polygon points={pts([[x - w, y - h], [x, y], [x, y + r], [x - w, y + h]])} fill={c[1]} />
      <polygon points={pts([[x + w, y - h], [x, y], [x, y + r], [x + w, y + h]])} fill={c[2]} />
    </g>
  );
}

const tint = (c: string) => [c, `color-mix(in srgb, ${c} 78%, black)`, `color-mix(in srgb, ${c} 58%, black)`];

/** Ok: (x1,y1) → (x2,y2) */
function Arrow({ d, c = G, w = 2.2 }: { d: [number, number, number, number]; c?: string; w?: number }) {
  const [x1, y1, x2, y2] = d;
  const l = Math.hypot(x2 - x1, y2 - y1);
  const [ux, uy] = [(x2 - x1) / l, (y2 - y1) / l];
  const s = w * 1.9;
  const [bx, by] = [x2 - ux * s, y2 - uy * s];
  return (
    <g>
      <line x1={x1} y1={y1} x2={bx} y2={by} stroke={c} strokeWidth={w} strokeLinecap="round" />
      <polygon points={pts([[x2, y2], [bx - uy * s * 0.75, by + ux * s * 0.75], [bx + uy * s * 0.75, by - ux * s * 0.75]])} fill={c} />
    </g>
  );
}

/** Tabla: yassı eşkenar dörtgen */
const Plate = ({ y = 25 }: { y?: number }) => <polygon points={pts([[16, y - 5], [30, y], [16, y + 5], [2, y]])} fill="var(--art-3)" stroke={INK} strokeWidth={1} strokeLinejoin="round" />;

const line = (d: string, c = INK, w = 1.4, dash?: string) => <path d={d} fill="none" stroke={c} strokeWidth={w} strokeLinecap="round" strokeLinejoin="round" strokeDasharray={dash} />;

const Badge = ({ children, c = G }: { children: ReactNode; c?: string }) => (
  <g>
    <circle cx={24} cy={24} r={6.5} fill={c} stroke="var(--color-panel)" strokeWidth={1.5} />
    <g stroke="#fff" strokeWidth={2} strokeLinecap="round" fill="none">
      {children}
    </g>
  </g>
);

const Mesh = ({ fill = "var(--art-2)" }: { fill?: string }) => (
  <g stroke={INK} strokeWidth={1} strokeLinejoin="round">
    <polygon points="16,3 28,10 28,22 16,29 4,22 4,10" fill={fill} />
    <path d="M16 3v26M4 10l24 12M28 10L4 22" fill="none" />
  </g>
);

const ART: Record<string, ReactNode> = {
  add: (
    <>
      <Cube x={14} y={14} r={12} />
      <Badge>
        <path d="M24 21v6M21 24h6" />
      </Badge>
    </>
  ),
  duplicate: (
    <>
      <Cube x={11} y={12} r={9.5} />
      <Cube x={21} y={20} r={9.5} c={tint(G)} />
    </>
  ),
  arrange: (
    <>
      <rect x={3} y={3} width={26} height={26} rx={2.5} fill="var(--art-3)" stroke={INK} />
      {line("M16 4v24M4 16h24", INK, 0.7, "2 2")}
      <rect x={6} y={6} width={7.5} height={7.5} rx={1} fill="var(--art-1)" stroke={INK} />
      <rect x={18.5} y={6} width={7.5} height={7.5} rx={1} fill={G} stroke={INK} />
      <rect x={6} y={18.5} width={7.5} height={7.5} rx={1} fill={G} stroke={INK} />
      <circle cx={22.2} cy={22.2} r={4} fill="var(--art-1)" stroke={INK} />
    </>
  ),
  splitObject: (
    <>
      <Cube x={9} y={13} r={8} />
      <Cube x={23.5} y={20} r={8} c={tint(BLUE)} />
      {line("M20 3L11 29", G, 1.8, "3 2.6")}
    </>
  ),
  mergeObjects: (
    <>
      <rect x={2} y={3} width={28} height={26} rx={3} fill="none" stroke={G} strokeWidth={1.6} strokeDasharray="3.5 2.5" />
      <Cube x={11.5} y={14} r={7.5} />
      <Cube x={20.5} y={18.5} r={7.5} />
    </>
  ),
  move: (
    <>
      <Cube x={16} y={16} r={7} />
      <Arrow d={[16, 8, 16, 1]} />
      <Arrow d={[16, 24, 16, 31]} />
      <Arrow d={[8, 16, 1, 16]} />
      <Arrow d={[24, 16, 31, 16]} />
    </>
  ),
  rotate: (
    <>
      <Cube x={16} y={17} r={7.5} />
      {line("M6.2 23.5A12.3 12.3 0 1 1 25.8 23.5", G, 2.3)}
      <polygon points="29,20.5 27.8,27.5 21.8,23.8" fill={G} />
    </>
  ),
  scale: (
    <>
      <path d="M16 2l12.2 7v14L16 30 3.8 23V9z" fill="none" stroke={G} strokeWidth={1.5} strokeDasharray="3 2.4" />
      <Cube x={14} y={18} r={7} />
      <Arrow d={[19, 13, 26, 7]} />
    </>
  ),
  mirror: (
    <>
      <polygon points="13,6 13,26 2,26" fill="var(--art-1)" stroke={INK} strokeLinejoin="round" />
      <polygon points="19,6 19,26 30,26" fill={G} fillOpacity={0.55} stroke={G} strokeLinejoin="round" strokeDasharray="2.5 1.8" />
      {line("M16 2v28", INK, 1.4, "3 2.4")}
    </>
  ),
  splitPlate: (
    <>
      <path d="M2 25h28" stroke={G} strokeWidth={3} strokeLinecap="round" />
      <path d="M3 8h9v5h3v4h-3v5H3z" fill="var(--art-1)" stroke={INK} strokeLinejoin="round" />
      <path d="M19 8h10v14H19v-5h3v-4h-3z" fill="var(--art-1)" stroke={INK} strokeLinejoin="round" />
    </>
  ),
  mend: (
    <>
      <path d="M4 27V11l9-7h6l-2 5 4 3-3 4 5 3-2 8z" fill="var(--art-1)" stroke={INK} strokeLinejoin="round" />
      <path d="M21 4h3l5 7v16h-6l2-8-5-3 3-4-4-3z" fill={G} stroke={INK} strokeLinejoin="round" strokeDasharray="2.500 1.500" />
    </>
  ),
  heal: (
    <>
      <path d="M2 24c4-6 7-8 14-8s10 2 14 8v6H2z" fill="var(--art-1)" stroke={INK} strokeLinejoin="round" />
      <path d="M8 18l3-7 2.500 4L17 7l1.500 7 3-3 1 7z" fill={RED} stroke={INK} strokeWidth={0.9} strokeLinejoin="round" />
      <g transform="rotate(-35 23 8)">
        <rect x={15.5} y={4.5} width={15} height={7} rx={3.5} fill={G} />
        <rect x={20.5} y={5.5} width={5} height={5} rx={1} fill="#fff" opacity={0.85} />
      </g>
    </>
  ),
  defects: (
    <>
      <Mesh fill="var(--art-1)" />
      <polygon points="16,16 28,10 28,22" fill={RED} stroke={INK} strokeLinejoin="round" />
      <circle cx={13} cy={13} r={7.5} fill="none" stroke={G} strokeWidth={2.5} />
      <path d="M7.500 18.500L2.500 24" stroke={G} strokeWidth={3} strokeLinecap="round" />
    </>
  ),
  closeHole: (
    <>
      <polygon points="16,3 29,11 25,27 7,27 3,11" fill="var(--art-1)" stroke={INK} strokeLinejoin="round" />
      <polygon points="16,9 23,13.500 21,22 11,22 9,13.500" fill={G} stroke={RED} strokeWidth={1.5} strokeLinejoin="round" />
      <path d="M12.500 16l2.700 2.700 4.600-4.900" fill="none" stroke="#fff" strokeWidth={2.2} strokeLinecap="round" strokeLinejoin="round" />
    </>
  ),
  select: (
    <>
      <Mesh fill="var(--art-1)" />
      <polygon points="16,3 28,10 16,16 4,10" fill={G} opacity={0.85} />
      <path d="M17 14l12 5.500-5 1.700-2 5z" fill="#fff" stroke={INK} strokeWidth={1.2} strokeLinejoin="round" />
    </>
  ),
  wire: (
    <g stroke={G} strokeWidth={1.7} strokeLinejoin="round" fill="var(--art-1)">
      <polygon points="16,3 29,25 3,25" />
      <path d="M9.500 14h13L16 25zM6.200 19.500h6.600L9.500 25zM19.200 19.500h6.600L22.500 25zM12.700 8.500h6.600L16 14z" fill="none" strokeWidth={1.2} />
    </g>
  ),
  remesh: (
    <g stroke={INK} strokeWidth={1} strokeLinejoin="round">
      <polygon points="8.500,4 23.500,4 31,16 23.500,28 8.500,28 1,16" fill={G} />
      <path d="M1 16h30M8.500 4l15 24M23.500 4l-15 24" fill="none" />
    </g>
  ),
  solidify: (
    <>
      <circle cx={12} cy={13} r={8.5} fill="none" stroke={RED} strokeWidth={1.4} strokeDasharray="3 2.200" />
      <Cube x={18} y={18} r={12} c={tint(G)} />
    </>
  ),
  reconstruct: (
    <>
      <Cube x={19} y={16} r={12} c={tint(G)} />
      <g fill={RED}>
        {[[3, 9], [7, 5], [12, 3], [2, 15], [7, 11], [3, 22], [7, 18], [11, 9], [8, 25], [13, 28]].map(([x, y]) => (
          <circle key={`${x}/${y}`} cx={x} cy={y} r={1.5} />
        ))}
      </g>
    </>
  ),
  texture: (
    <>
      <Cube x={16} y={16} r={14} />
      <path d="M4 12.500v12M7 14v12M10 15.500v12M13 17v12" stroke={G} strokeWidth={1.8} fill="none" />
      <path d="M19 17q3 3 0 6t0 6M23 15q3 3 0 6t0 6M27 13q2 3 0 5t0 6" stroke={G} strokeWidth={1.6} fill="none" />
    </>
  ),
  deform: (
    <>
      <path d="M9 30C5 22 17 18 11 4h10c5 13-6 18 2 26z" fill="var(--art-2)" stroke={INK} strokeLinejoin="round" />
      {line("M11 10q6 3 11 0M9 24q6-3 11 0", INK, 1)}
      <path d="M25 6a6 6 0 0 1 3 9m-3-1 3 1 1-3.500" stroke={G} strokeWidth={2} fill="none" strokeLinecap="round" strokeLinejoin="round" />
    </>
  ),
  section: (
    <>
      <Cube x={16} y={16} r={14} />
      <polygon points="3.800,9 16,16 16,30 3.800,23" fill={AMBER} stroke={INK} strokeLinejoin="round" />
      <polygon points="7,14.500 13,18 13,24.500 7,21" fill="var(--art-hole)" />
    </>
  ),
  support: (
    <>
      <Plate />
      <path d="M4 5h24v6H4z" fill="var(--art-2)" stroke={INK} strokeLinejoin="round" />
      {line("M16 26v-6M16 20l-7-8M16 20l7-8M16 20v-8M12.500 16l3-4", G, 2)}
      {line("M12 26h8", G, 2.4)}
    </>
  ),
  overhang: (
    <>
      <Plate />
      <path d="M13 24V13L4 6h24l-9 7v11z" fill="var(--art-2)" stroke={INK} strokeLinejoin="round" />
      {line("M4 6l9 7M28 6l-9 7", RED, 2.6)}
    </>
  ),
  thickness: (
    <>
      <path d="M4 4h24v24H4zM10 7v18h15V7z" fillRule="evenodd" fill="var(--art-2)" stroke={INK} strokeLinejoin="round" />
      <path d="M25 7h3v18h-3z" fill={RED} />
      {line("M10 16h15M13 13l-3 3 3 3M22 13l3 3-3 3", G, 1.8)}
    </>
  ),
  partAdd: (
    <>
      <Cube x={13} y={18} r={12} />
      <Cube x={20} y={10} r={7} c={tint(G)} />
      {line("M26 22v8M22 26h8", G, 2.6)}
    </>
  ),
  partCut: (
    <>
      <Cube x={13} y={18} r={12} />
      <Cube x={20} y={10} r={7} c={tint(RED)} o={0.75} />
      {line("M22 26h8", RED, 2.6)}
    </>
  ),
  text: (
    <>
      <polygon points="16,16 30,23 16,30 2,23" fill="var(--art-2)" stroke={INK} strokeLinejoin="round" />
      <path d="M7 3h18v6h-6v15h-6V9H7z" fill={G} stroke={INK} strokeLinejoin="round" />
    </>
  ),
  shape: (
    <>
      <Cube x={11} y={12} r={9} />
      <circle cx={23.5} cy={20} r={6.5} fill={G} stroke={INK} />
      <path d="M4 30l5-9 5 9z" fill={AMBER} stroke={INK} strokeLinejoin="round" />
    </>
  ),
  layFlat: (
    <>
      <Plate />
      <g transform="rotate(-28 15 14)">
        <rect x={7} y={8} width={16} height={10} rx={1} fill="var(--art-1)" stroke={INK} />
        <rect x={7} y={15.5} width={16} height={2.8} fill={G} />
      </g>
      <Arrow d={[27, 9, 27, 20]} />
    </>
  ),
  autoOrient: (
    <>
      <Plate />
      <Cube x={16} y={16} r={7.5} />
      <path d="M26 1.5l1.5 4 4 1.5-4 1.5-1.5 4-1.5-4-4-1.5 4-1.5z" fill={AMBER} />
      <path d="M6 5l1 2.6L9.600 8.600 7 9.600 6 12.200 5 9.600 2.400 8.600 5 7.600z" fill={AMBER} />
    </>
  ),
  dropToPlate: (
    <>
      <Plate />
      <Cube x={12} y={11} r={7.5} />
      <Arrow d={[25, 4, 25, 20]} />
    </>
  ),
  center: (
    <>
      <Plate y={20} />
      {line("M16 13v14M6 20h20", G, 1.5)}
      <Cube x={16} y={13} r={6.5} />
      <circle cx={16} cy={20} r={2} fill={G} />
    </>
  ),
  measure: (
    <>
      <Cube x={18} y={12} r={9.5} />
      <g transform="rotate(30 12 24)">
        <rect x={-1} y={20} width={25} height={7} rx={1} fill={AMBER} stroke={INK} />
        {line("M3 20v3M7 20v4.500M11 20v3M15 20v4.500M19 20v3", INK, 1.1)}
      </g>
    </>
  ),
  cut: (
    <>
      <path d="M5 20l11 6 11-6v4l-11 6-11-6z" fill="var(--art-2)" stroke={INK} strokeLinejoin="round" />
      <polygon points="16,9.500 31,17.500 16,25.500 1,17.500" fill={G} fillOpacity={0.75} stroke={G} strokeLinejoin="round" />
      <g stroke={INK} strokeLinejoin="round">
        <polygon points="16,1 27,7 16,13 5,7" fill="var(--art-1)" />
        <polygon points="5,7 16,13 16,18 5,12" fill="var(--art-2)" />
        <polygon points="27,7 16,13 16,18 27,12" fill="var(--art-3)" />
      </g>
    </>
  ),
  pushPull: (
    <>
      <g stroke={INK} strokeLinejoin="round">
        <polygon points="3,18 16,25 16,31 3,24" fill="var(--art-2)" />
        <polygon points="29,18 16,25 16,31 29,24" fill="var(--art-3)" />
        <polygon points="16,11 29,18 16,25 3,18" fill={G} />
      </g>
      <Arrow d={[16, 18, 16, 1]} c={INK} w={2.4} />
    </>
  ),
  drill: (
    <>
      <g stroke={INK} strokeLinejoin="round">
        <polygon points="3,20 16,27 16,31.500 3,24.500" fill="var(--art-2)" />
        <polygon points="29,20 16,27 16,31.500 29,24.500" fill="var(--art-3)" />
        <polygon points="16,13 29,20 16,27 3,20" fill="var(--art-1)" />
        <ellipse cx={16} cy={20} rx={5} ry={2.700} fill="var(--art-hole)" />
        <path d="M13 1h6v13l-3 5-3-5z" fill={G} />
      </g>
      {line("M13 5l6 3M13 9l6 3", "#fff", 1.3)}
    </>
  ),
  thread: (
    <>
      <polygon points="8,3 24,3 26.500,6.500 26.500,10.500 5.500,10.500 5.500,6.500" fill="var(--art-1)" stroke={INK} strokeLinejoin="round" />
      <path d="M10.500 10.500h11v17l-2.500 3h-6l-2.500-3z" fill="var(--art-2)" stroke={INK} strokeLinejoin="round" />
      {line("M9 16.500l14-3M9 21l14-3M9 25.500l14-3M10.500 29.500l11-2.500", G, 2.2)}
    </>
  ),
  resizeRound: (
    <>
      <g stroke={INK} strokeLinejoin="round">
        <polygon points="2,17 16,24.500 16,30 2,22.500" fill="var(--art-2)" />
        <polygon points="30,17 16,24.500 16,30 30,22.500" fill="var(--art-3)" />
        <polygon points="16,9.500 30,17 16,24.500 2,17" fill="var(--art-1)" />
        <ellipse cx={16} cy={17} rx={6} ry={3.200} fill="var(--art-hole)" />
      </g>
      <ellipse cx={16} cy={17} rx={9.500} ry={5} fill="none" stroke={G} strokeWidth={1.6} strokeDasharray="3 2" />
      {line("M6 5h20M9 2L6 5l3 3M23 2l3 3-3 3", G, 2)}
    </>
  ),
  printCheck: (
    <>
      <rect x={4} y={3} width={20} height={26} rx={2} fill="var(--art-1)" stroke={INK} />
      {line("M8 10l2 2 3-4M8 18l2 2 3-4M16 10h5M16 18h5M8 25h13", INK, 1.6)}
      <circle cx={24} cy={24} r={6.500} fill={G} stroke={INK} />
      {line("M21 24l2.200 2.200 4-4.400", "#fff", 2)}
    </>
  ),
  hollow: (
    <>
      <Cube x={16} y={16} r={14} />
      <polygon points="16,4.800 24.500,9.200 16,13.600 7.500,9.200" fill="var(--art-hole)" stroke={G} strokeWidth={1.6} strokeLinejoin="round" />
      <polygon points="16,8.500 20.800,11.100 16,13.600 11.200,11.100" fill={G} fillOpacity={0.5} />
    </>
  ),
  clay: (
    <>
      <path d="M4 29c-1-6 1-10 5-12 4-1.800 6-3.500 7-7 1-4 5-6.500 9-5 3.500 1.500 4 6 1.500 8.500-2.500 2.500-4 4-3.500 8 .3 3 1 5 1 7.500z" fill="var(--art-1)" stroke={INK} strokeLinejoin="round" />
      <path d="M9 26c0-5 9-5 10.500-13" fill="none" stroke={G} strokeWidth={2.400} strokeLinecap="round" />
      <Arrow d={[8, 11, 14, 3]} />
    </>
  ),
  sculpt: (
    <>
      <path d="M2 26c4 0 5-3 7.500-8S14 10 17 13s3 10 7 11 4 2 6 2v4H2z" fill="var(--art-1)" stroke={INK} strokeLinejoin="round" />
      <path d="M9.500 18C12 13 14 10 17 13s2.500 8 4.500 10" fill="none" stroke={G} strokeWidth={2.400} strokeLinecap="round" />
      <Arrow d={[15, 9, 15, 1]} />
      <circle cx={25.500} cy={9} r={4.500} fill="none" stroke={INK} strokeWidth={1.300} strokeDasharray="2.200 1.800" />
    </>
  ),
  repair: (
    <>
      <Mesh />
      <path d="M29.500 17.500a5 5 0 0 1-6.700 5.600l-6 6a2.300 2.300 0 0 1-3.300-3.300l6-6a5 5 0 0 1 5.700-6.700l-3 3 .8 2.700 2.700.8z" fill={AMBER} stroke={INK} strokeLinejoin="round" />
    </>
  ),
  fillHoles: (
    <>
      <Mesh />
      <polygon points="16,9 22,12.500 22,19.500 16,23 10,19.500 10,12.500" fill={G} stroke={INK} strokeLinejoin="round" />
      {line("M13 16l2.200 2.300 4-4.300", "#fff", 1.900)}
    </>
  ),
  fixNormals: (
    <>
      <g stroke={INK} strokeLinejoin="round">
        <polygon points="3,22 12,17 16,27" fill="var(--art-2)" />
        <polygon points="12,17 16,27 24,18" fill="var(--art-1)" />
        <polygon points="24,18 16,27 30,24" fill="var(--art-3)" />
      </g>
      <Arrow d={[10, 21, 6, 9]} />
      <Arrow d={[17, 20, 17, 5]} />
      <Arrow d={[24, 22, 28, 10]} />
    </>
  ),
  removeShells: (
    <>
      <Cube x={12} y={14} r={10.500} />
      <Cube x={26} y={8} r={3.500} c={tint(RED)} />
      <Cube x={27} y={18} r={3} c={tint(RED)} />
      <Badge c={RED}>
        <path d="M21.500 21.500l5 5M26.500 21.500l-5 5" />
      </Badge>
    </>
  ),
  flipAll: (
    <>
      <circle cx={16} cy={16} r={9} fill="var(--art-2)" stroke={INK} />
      <path d="M16 7a9 9 0 0 1 0 18z" fill={G} stroke={INK} />
      <Arrow d={[1, 10, 9, 13]} c={BLUE} />
      <Arrow d={[23, 19, 31, 22]} c={BLUE} />
    </>
  ),
  smooth: (
    <>
      {line("M2 12l4-7 4 7 4-7 4 7 4-7 4 7 4-7", "var(--art-line)", 1.800)}
      <path d="M2 26c5-9 9-9 14-4s9 4 14-3v11H2z" fill="var(--art-1)" />
      {line("M2 26c5-9 9-9 14-4s9 4 14-3", G, 2.500)}
    </>
  ),
  sharpen: (
    <>
      <polygon points="16,2 29,12 16,30 3,12" fill="var(--art-1)" stroke={INK} strokeLinejoin="round" />
      <polygon points="16,2 21,12 16,30 11,12" fill={G} stroke={INK} strokeLinejoin="round" />
      {line("M3 12h26", INK, 1)}
    </>
  ),
  decimate: (
    <>
      <g stroke={INK} strokeWidth={0.9} strokeLinejoin="round">
        <polygon points="1,16 7.500,5 14,16" fill="var(--art-1)" />
        <path d="M4.250 10.500h6.500L7.500 16zM2.600 13.250h3.300L4.250 16zM9.100 13.250h3.300L10.750 16zM5.900 7.750h3.200L7.500 10.500z" fill="none" />
        <polygon points="16,28 23.500,15.500 31,28" fill={G} />
      </g>
      <Arrow d={[8, 21, 15, 25]} c={INK} w={1.800} />
    </>
  ),
  subdivide: (
    <g stroke={INK} strokeLinejoin="round">
      <polygon points="16,3 30,28 2,28" fill="var(--art-1)" />
      <polygon points="9,15.500 23,15.500 16,28" fill={G} />
    </g>
  ),
  paint: (
    <>
      <path d="M3 27c5 3 13 2 14-3s-5-7-8-3-1 5-6 6z" fill={PAINT} stroke={INK} strokeLinejoin="round" />
      <path d="M11 18l3-4 5 4-3 4.500z" fill="var(--art-line)" stroke={INK} strokeLinejoin="round" />
      <path d="M14 14L26 2.500a2.500 2.500 0 0 1 4 3.500L19 18z" fill={AMBER} stroke={INK} strokeLinejoin="round" />
    </>
  ),
  fillRegion: (
    <>
      <Cube x={15} y={16} r={14} c={[PAINT, "var(--art-2)", "var(--art-3)"]} />
      <polygon points="15,2 27.200,9 15,16 2.800,9" fill="none" stroke="#fff" strokeWidth={1.600} strokeDasharray="3 2.200" strokeLinejoin="round" />
      <path d="M18 13l11 5-4.500 1.700L22.500 24z" fill="#fff" stroke="#222" strokeLinejoin="round" />
    </>
  ),
  fillShell: (
    <>
      <Cube x={11} y={21} r={10} c={tint(PAINT)} />
      <g stroke={INK} strokeLinejoin="round">
        <path d="M17 3l11 6-5 9-11-6z" fill="var(--art-line)" />
        <path d="M14.500 7.500l11 6-2.500 4.500-11-6z" fill={PAINT} />
      </g>
      <path d="M12 12c-3 1-4 4-4 6" fill="none" stroke={PAINT} strokeWidth={2.600} strokeLinecap="round" />
    </>
  ),
  fillColor: (
    <>
      <Cube x={10} y={12} r={8.500} c={tint(PAINT)} />
      <Cube x={22} y={20} r={8.500} c={tint(PAINT)} />
    </>
  ),
  clearColor: (
    <>
      <path d="M2 27h28" stroke={INK} strokeWidth={1.400} strokeLinecap="round" />
      <g stroke={INK} strokeLinejoin="round">
        <path d="M17 4l11 9-12 14H9l-5-4.500z" fill="#f29ab0" />
        <path d="M10.500 14.500l10.800 8.300L16 27H9l-5-4.500z" fill="var(--art-1)" />
      </g>
    </>
  ),
  svgPart: (
    <>
      <path d="M4 24l12 5 12-5-12-5z" fill="none" stroke={INK} strokeWidth={1.400} strokeLinejoin="round" />
      {[0, 72, 144, 216, 288].map((a) => (
        <circle key={a} cx={16} cy={6.5} r={4} fill={G} transform={`rotate(${a} 16 12.500)`} />
      ))}
      <circle cx={16} cy={12.5} r={3.2} fill={AMBER} stroke={INK} />
    </>
  ),
  thicken: (
    <>
      <path d="M12 4h8v24h-8z" fill={G} opacity={0.35} />
      <path d="M14.500 4h3v24h-3z" fill={G} />
      <path d="M4 16h7M8 13l3 3-3 3M28 16h-7M24 13l-3 3 3 3" fill="none" stroke={AMBER} strokeWidth={1.600} strokeLinecap="round" strokeLinejoin="round" />
    </>
  ),
  joinFaces: (
    <>
      <path d="M3 9h9v14H3zM20 9h9v14h-9z" fill="none" stroke={INK} strokeWidth={1.400} strokeLinejoin="round" />
      <path d="M12 9v14M20 9v14" stroke={G} strokeWidth={3} />
      <path d="M13.500 16h5M15 14l-2 2 2 2M17 14l2 2-2 2" fill="none" stroke={AMBER} strokeWidth={1.300} />
    </>
  ),
  union: (
    <>
      <circle cx={12} cy={16} r={9.500} fill={G} />
      <circle cx={20} cy={16} r={9.500} fill={G} />
      <path d="M16 7.400a9.500 9.500 0 1 0 0 17.200 9.500 9.500 0 1 0 0-17.200z" fill="none" stroke={INK} strokeWidth={1.200} />
    </>
  ),
  subtract: (
    <>
      <path d="M16 7.400a9.500 9.500 0 1 0 0 17.200 9.500 9.500 0 0 1 0-17.200z" fill={G} stroke={INK} strokeWidth={1.200} strokeLinejoin="round" />
      <circle cx={20} cy={16} r={9.500} fill="none" stroke={RED} strokeWidth={1.500} strokeDasharray="3 2.300" />
    </>
  ),
  intersect: (
    <>
      <circle cx={12} cy={16} r={9.500} fill="var(--art-2)" stroke={INK} strokeWidth={1.200} />
      <circle cx={20} cy={16} r={9.500} fill="var(--art-2)" stroke={INK} strokeWidth={1.200} />
      <path d="M16 7.400a9.500 9.500 0 0 1 0 17.200 9.500 9.500 0 0 1 0-17.200z" fill={G} stroke={INK} strokeWidth={1.200} strokeLinejoin="round" />
    </>
  ),
};

export function ToolArt({ id, size = 32 }: { id: string; size?: number }) {
  return (
    <svg width={size} height={size} viewBox="0 0 32 32" aria-hidden className="shrink-0">
      {ART[id]}
    </svg>
  );
}
