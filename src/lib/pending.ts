/** Önizlemesi görünen ama modele henüz işlenmemiş iş (yüzey deseni). Kaydetmeden ve slicer'a göndermeden önce sorulur */
export const pending: { apply: (() => Promise<boolean>) | null } = { apply: null };
