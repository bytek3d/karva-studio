/** Seçim araçlarının çalıştığı en büyük model (milyon üçgen); komşuluk tablosu üçgen sayısıyla orantılı bellek ister */
export const SELECT_MIN = 1;
export const SELECT_MAX = 10;
const SELECT_DEFAULT = 6;

const clamp = (n: number) => Math.min(SELECT_MAX, Math.max(SELECT_MIN, Math.round(n)));

const saved = Number(localStorage.getItem("selectLimit"));
let limit = Number.isFinite(saved) && saved > 0 ? clamp(saved) : SELECT_DEFAULT;

/** Milyon üçgen */
export const selectLimit = () => limit;

export function setSelectLimit(millions: number) {
  limit = clamp(millions);
  localStorage.setItem("selectLimit", String(limit));
}
