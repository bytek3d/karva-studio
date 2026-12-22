/** Hazır çizimler: koyu yer yüksek, beyaz ve saydam yer alçaktır. Desen olarak tekrarlanır ya da tek parça yerleştirilir */
export interface Motif {
  id: string;
  /** [Türkçe, İngilizce] */
  name: [string, string];
  svg: string;
}

const W = 'fill="#fff"';
const wrap = (body: string, extra = "") => `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100" ${extra}>${body}</svg>`;
/** (50, 50) çevresinde eşit aralıklı kopyalar */
const ring = (n: number, body: string, from = 0) => Array.from({ length: n }, (_, i) => `<g transform="rotate(${from + (i * 360) / n} 50 50)">${body}</g>`).join("");
/** Sağ yarının aynadaki görüntüsüyle birlikte */
const both = (body: string) => `${body}<g transform="matrix(-1 0 0 1 100 0)">${body}</g>`;
const line = (d: string, w: number, color = "#000") => `<path d="${d}" fill="none" stroke="${color}" stroke-width="${w}" stroke-linecap="round" stroke-linejoin="round"/>`;
const dot = (x: number, y: number, r: number, a = "") => `<circle cx="${x}" cy="${y}" r="${r}" ${a}/>`;

const LEAF = (x: number, y: number, a: number, s = 1) => `<g transform="translate(${x} ${y}) rotate(${a}) scale(${s})"><path d="M0 0C5-9 17-11 26-4 19 5 8 7 0 0z"/>${line("M4-.6L19-2.600", 1.4, "#fff")}</g>`;

const LIST: [string, string, string, string][] = [
  // çiçekler, yapraklar
  ["daisy", "Papatya", "Daisy", ring(12, '<ellipse cx="50" cy="22" rx="7" ry="18"/>') + dot(50, 50, 15, W) + dot(50, 50, 11)],
  ["flower", "Çiçek", "Flower", ring(5, dot(50, 27, 17)) + dot(50, 50, 13, W) + dot(50, 50, 8.5)],
  ["sakura", "Kiraz çiçeği", "Cherry blossom", ring(5, `<path d="M50 48C32 36 33 14 44 7l6 6 6-6c11 7 12 29-6 41z"/>${line("M50 42V27", 2, "#fff")}${dot(50, 24, 2.4, W)}`) + dot(50, 50, 5, W)],
  ["sunflower", "Ayçiçeği", "Sunflower", ring(16, '<path d="M50 32C43 24 45 10 50 3c5 7 7 21 0 29z"/>') + dot(50, 50, 21, W) + dot(50, 50, 18.5) + ring(8, dot(50, 38, 2, W)) + ring(5, dot(50, 44, 1.8, W), 20)],
  ["rose", "Gül", "Rose", `<path d="M50 5c17 0 31 12 31 28S67 62 50 62 19 49 19 33 33 5 50 5z"/>${line("M50 32c4-4 10 0 8 6-3 7-15 7-18-1-4-11 7-20 18-17 14 4 17 19 9 28", 3, "#fff")}${line("M27 26c-3 14 6 28 21 30", 3, "#fff")}${line("M50 62V97", 5)}${LEAF(51, 84, -18, 1.1)}${LEAF(49, 92, -150, 1.1)}`],
  ["tulip", "Lale", "Tulip", `<path d="M50 60C30 60 26 42 29 12c8 3 13 8 16 14 1-8 3-14 5-19 2 5 4 11 5 19 3-6 8-11 16-14 3 30-1 48-21 48z"/>${line("M43 32c1 9 3 15 7 20 4-5 6-11 7-20", 2.6, "#fff")}${line("M50 58V97", 5)}<path d="M50 94c-3-20-12-26-25-29 2 18 10 28 25 29zM50 94c3-20 12-26 25-29-2 18-10 28-25 29z"/>`],
  ["lotus", "Nilüfer", "Lotus", both(`<path d="M52 78C70 80 88 70 96 46c-14 0-24 6-31 15 3-11 4-19 1-31-9 7-14 16-16 26z"/>${line("M53 75c9-9 13-20 14-32M56 78c13-2 23-9 30-22", 2.4, "#fff")}`) + `<path d="M50 78C34 62 34 36 50 16c16 20 16 46 0 62z" stroke="#fff" stroke-width="2.600"/>${line("M20 88h60", 4)}`],
  ["leaf", "Yaprak", "Leaf", `<path d="M14 88C6 40 34 10 90 10 92 62 66 92 22 82z"/>${line("M10 94L70 30M34 68V44M34 68H60M50 51V32M50 51H72", 3, "#fff")}${line("M8 96L22 81", 5)}`],
  ["fern", "Dal", "Branch", line("M50 97C48 70 50 40 50 10", 3.6) + [22, 36, 50, 64, 78].map((y, i) => LEAF(50, y, -38, 0.75 + i * 0.16) + LEAF(50, y, -142, 0.75 + i * 0.16)).join("") + '<path d="M50 14c-6-4-5-9 0-13 5 4 6 9 0 13z"/>'],
  ["clover", "Dört yapraklı yonca", "Four-leaf clover", ring(4, `<path d="M50 48C34 42 28 30 33 21c5-8 14-6 17 1 3-7 12-9 17-1 5 9-1 21-17 27z"/>${line("M50 40V29", 2, "#fff")}`) + line("M52 52c4 16 10 28 20 40", 5)],
  // böcekler
  ["butterfly", "Kelebek", "Butterfly", both(`<path d="M52 44C58 20 78 6 94 12c4 20-6 38-26 40 16 2 24 14 18 30-14 8-30-4-34-28z"/><path d="M62 40c4-10 13-18 24-20 0 12-9 21-24 20zM62 58c8 0 15 6 16 16-9 1-15-6-16-16z" ${W}/>${line("M51 28c2-9 7-15 14-17", 2.4)}${dot(66, 10.5, 2.6)}`) + '<path d="M50 26c4 0 5 5 4 9 2 14 1 32-4 46-5-14-6-32-4-46-1-4 0-9 4-9z" stroke="#fff" stroke-width="1.600"/>'],
  ["ladybug", "Uğur böceği", "Ladybug", both(line("M74 40l14-8M78 56h16M74 72l13 9M56 14c2-6 6-8 11-9", 4)) + `<path d="M31 28C32 14 40 9 50 9s18 5 19 19z"/><ellipse cx="50" cy="57" rx="31" ry="34"/>${line("M20 34c18-9 42-9 60 0M50 29v62", 3, "#fff")}${both(dot(64, 46, 6, W) + dot(68, 65, 5.5, W) + dot(58, 78, 4.5, W))}`],
  ["bee", "Arı", "Bee", both(`<path d="M54 42C62 18 82 10 93 20c8 12-8 28-38 28z"/><path d="M62 38c6-10 15-15 23-13 2 7-8 13-23 13z" ${W}/>${line("M55 16c1-6 5-9 10-9", 2.6)}`) + `${dot(50, 24, 11)}<path d="M50 34c14 0 20 12 18 28-2 14-10 24-18 33-8-9-16-19-18-33-2-16 4-28 18-28z" stroke="#fff" stroke-width="1.600"/>${line("M35 51h30M34.500 63h31M39 75h22", 5, "#fff")}`],
  ["dragonfly", "Yusufçuk", "Dragonfly", both('<path d="M53 32C68 18 86 14 97 20c1 9-20 17-44 16zM53 40c18 0 36 6 41 16-8 7-30-2-41-12z"/>' + line("M60 32c10-5 20-8 30-9M60 43c10 2 19 5 27 10", 1.8, "#fff")) + both(dot(54.5, 17, 5.5)) + '<path d="M50 18c6 0 7 8 6 16-1 7-3 11-3.500 18L52 94c0 4-4 4-4 0l-1.500-42C46 45 44 41 44 34c-1-8 0-16 6-16z"/>'],
  ["ant", "Karınca", "Ant", both(line("M54 44l16-12 6-14M55 49l20 1 12 10M54 54l14 14 4 18M53 12c4-6 8-8 14-8", 3.4)) + '<ellipse cx="50" cy="20" rx="11" ry="10"/><ellipse cx="50" cy="45" rx="8" ry="13"/><ellipse cx="50" cy="76" rx="14" ry="20"/>'],
  ["spider", "Örümcek", "Spider", both(line("M58 42L76 24 82 6M60 47L82 38 95 24M60 53l22 6 12 16M57 58l16 14 5 21", 3.6)) + '<circle cx="50" cy="40" r="11"/><ellipse cx="50" cy="66" rx="16" ry="19"/><path d="M44 58h12l-9 14h6l-9 8h12" fill="none" stroke="#fff" stroke-width="2.200"/>'],
  ["snail", "Salyangoz", "Snail", `<path d="M4 88c0-6 6-8 14-8h44c12 0 14-10 13-24-1-9 4-15 11-15 8 0 11 7 10 15-2 20-10 32-28 32z"/>${line("M84 44L78 26M91 43l4-17", 3)}${dot(78, 24, 3.4)}${dot(95.5, 24, 3.4)}${dot(40, 50, 31, 'stroke="#fff" stroke-width="2.400"')}${line("M40 50c3-5 10-1 8 6-3 9-18 8-20-4-2-14 13-22 25-15 12 8 11 26 0 34", 3.4, "#fff")}`],
  // hayvanlar
  ["fish", "Balık", "Fish", `<path d="M4 50C18 26 48 20 70 44L95 24c-5 18-5 34 0 52L70 56C48 80 18 74 4 50z"/>${dot(22, 45, 4.4, W)}${line("M34 33c7 11 7 23 0 34M47 38c5 8 5 16 0 24M58 42c3 6 3 10 0 16", 2.8, "#fff")}`],
  ["bird", "Kuş", "Bird", `<path d="M6 34l15-7C24 14 40 10 50 20c8 8 10 16 20 24l26 6-20 10C70 80 50 90 34 80 20 72 16 56 19 40z"/>${dot(32, 27, 3.4, W)}${line("M34 48c6 16 20 20 34 12-8-3-12-10-14-18", 3, "#fff")}${line("M44 82l-4 14M54 82l-1 14", 3.2)}`],
  ["cat", "Kedi", "Cat", `<path d="M16 8l22 15a50 50 0 0 1 24 0L84 8c5 15 6 28 5 40 0 26-17 44-39 44S11 74 11 48C10 36 11 23 16 8z"/>${both(`<ellipse cx="66" cy="48" rx="6" ry="8" ${W}/>` + dot(66, 49, 3))}<path d="M44 63h12l-6 7z" ${W}/>${line("M50 70c0 7-8 9-12 5M50 70c0 7 8 9 12 5M20 60l14 3M20 71l14-3M80 60l-14 3M80 71l-14-3", 2.4, "#fff")}`],
  ["paw", "Pati", "Paw", '<path d="M50 46c14 0 28 18 28 32 0 10-10 14-28 14s-28-4-28-14c0-14 14-32 28-32z"/>' + both('<ellipse cx="63" cy="22" rx="9.500" ry="14" transform="rotate(8 63 22)"/><ellipse cx="85" cy="42" rx="8.500" ry="12.500" transform="rotate(24 85 42)"/>')],
  ["turtle", "Kaplumbağa", "Turtle", both('<path d="M68 26c8-10 20-11 25-4 1 9-8 17-19 17zM70 70c12 0 18 8 16 16-8 4-18-1-22-9z"/>') + `<ellipse cx="50" cy="12" rx="8.500" ry="10.500"/><path d="M46 84h8l-4 13z"/><ellipse cx="50" cy="53" rx="29" ry="34"/>${line("M50 36l14 9v17l-14 9-14-9V45zM50 36V21M64 45l12-7M64 62l12 7M50 71v14M36 62l-12 7M36 45l-12-7", 2.8, "#fff")}`],
  // işaretler
  ["heart", "Kalp", "Heart", '<path d="M50 92C18 66 5 50 5 32 5 17 16 8 28 8c10 0 18 6 22 15C54 14 62 8 72 8c12 0 23 9 23 24 0 18-13 34-45 60z"/>'],
  ["star", "Yıldız", "Star", '<path d="M50 4l14 31 34 4-25 23 7 34-30-17-30 17 7-34L2 39l34-4z"/>'],
  ["sun", "Güneş", "Sun", dot(50, 50, 21) + ring(12, '<path d="M45 24l5-21 5 21z"/>')],
  ["moon", "Ay yıldız", "Moon and star", '<path d="M62 12a40 40 0 1 0 0 76 32 32 0 1 1 0-76z"/><path d="M75 32l5 12 13 1-10 9 3 13-11-7-11 7 3-13-10-9 13-1z"/>'],
  ["snowflake", "Kar tanesi", "Snowflake", ring(6, line("M50 50V6M50 20l-10-9M50 20l10-9M50 34l-11-9M50 34l11-9", 4))],
  ["anchor", "Çapa", "Anchor", `<circle cx="50" cy="15" r="8" fill="none" stroke="#000" stroke-width="5.500"/>${line("M50 24V90M32 36h36", 6.5)}${line("M12 60c4 18 18 30 38 30s34-12 38-30", 6.5)}<path d="M4 68l9-16 12 13zM96 68l-9-16-12 13z"/>`],
  ["crown", "Taç", "Crown", `<path d="M10 80L5 30l22 20L50 14l23 36 22-20-5 50z"/>${line("M12 70h76", 3, "#fff")}${both(dot(94, 27, 5))}${dot(50, 11, 6)}`],
  ["note", "Nota", "Music note", '<path d="M34 14L86 4v64h-8V26L42 33v46h-8z"/><ellipse cx="29" cy="80" rx="14.500" ry="11" transform="rotate(-18 29 80)"/><ellipse cx="73" cy="69" rx="14.500" ry="11" transform="rotate(-18 73 69)"/>'],
];

export const MOTIFS: Motif[] = LIST.map(([id, tr, en, body]) => ({ id, name: [tr, en], svg: wrap(body) }));
