/** Sayılar arayüz diliyle yazılır (sistem bölgesiyle değil): 1.234,5 / 1,234.5 */
let locale = "tr-TR";
export const setLocale = (lang: "tr" | "en") => void (locale = lang === "tr" ? "tr-TR" : "en-US");

export const localeOf = () => locale;

export function fmtNum(n: number, digits = 2): string {
  return n.toLocaleString(locale, { maximumFractionDigits: digits, minimumFractionDigits: digits });
}

/** En çok `digits` basamak; sondaki sıfırlar yazılmaz */
export const fmtShort = (n: number, digits = 2) => n.toLocaleString(locale, { maximumFractionDigits: digits });

/** Yazma kutusu için: binlik ayraç yok */
export const fmtPlain = (n: number, digits = 2) => n.toLocaleString(locale, { maximumFractionDigits: digits, useGrouping: false });

export function fmtInt(n: number): string {
  return n.toLocaleString(locale);
}

export function fmtBytes(b: number): string {
  if (b < 1024) return `${b} B`;
  if (b < 1024 * 1024) return `${fmtNum(b / 1024, 1)} KB`;
  return `${fmtNum(b / 1024 / 1024, 1)} MB`;
}

export function fmtArea(mm2: number): string {
  return mm2 >= 1e4 ? `${fmtNum(mm2 / 100, 2)} cm²` : `${fmtNum(mm2, 2)} mm²`;
}

export function fmtVolume(mm3: number): string {
  return mm3 >= 1e4 ? `${fmtNum(mm3 / 1000, 2)} cm³` : `${fmtNum(mm3, 2)} mm³`;
}

/** Dolu basılan dış duvar (2 çizgi × 0,42 mm), iç doluluk ve PLA yoğunluğu (g/mm³) */
const SHELL_MM = 0.84;
export const INFILL = 0.2;
const PLA = 0.00124;

/** Baskıda gidecek yaklaşık malzeme (gram): dolu dış duvar + içeride %20 doluluk. Destek dahil değil. */
export function printGrams(area: number, volume: number): number {
  const shell = Math.min(area * SHELL_MM, volume);
  return (shell + (volume - shell) * INFILL) * PLA;
}

export function fmtGrams(g: number): string {
  return `≈ ${fmtNum(g, g < 10 ? 1 : 0)} g`;
}
