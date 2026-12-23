import type { T } from "./i18n";
import type { EditOp, Rgba } from "./api";

export interface Tool {
  /** aynı zamanda çizim adı (ToolArt) */
  id: string;
  key: keyof T & `tool${string}`;
  /** tek tuş kısayolu (düzenleme modunda) */
  shortcut?: string;
  /** seçenek gerektirmeyen araç: tıklayınca hemen uygulanır */
  op?: EditOp;
  /** App'in yaptığı iş */
  action?: "add" | "wire";
  /** en az bu kadar model gerekir */
  models?: number;
}

export interface RibbonTab {
  id: string;
  key: keyof T & `tab${string}`;
  groups: { key: keyof T & `grp${string}`; tools: Tool[] }[];
}

/** Üçgen ağ görünümü: görüntünün altındaki çubukta da durur */
const WIRE: Tool = { id: "wire", key: "toolWire", shortcut: "w", action: "wire" };

/** Şerit menü: sekme → grup → araç. `op`'u olmayan araç ayar panelini açar. */
export const RIBBON: RibbonTab[] = [
  {
    id: "home",
    key: "tabHome",
    groups: [
      {
        key: "grpModels",
        tools: [
          { id: "add", key: "toolAdd", action: "add" },
          { id: "duplicate", key: "toolDuplicate" },
          { id: "arrange", key: "toolArrange", op: { op: "arrange" } },
          { id: "splitObject", key: "toolSplit", op: { op: "splitObject" } },
          { id: "mergeObjects", key: "toolMerge", op: { op: "mergeObjects" }, models: 2 },
        ],
      },
      {
        key: "grpTransform",
        tools: [
          { id: "move", key: "toolMove", shortcut: "v" },
          { id: "rotate", key: "toolRotate", shortcut: "r" },
          { id: "scale", key: "toolScale", shortcut: "s" },
          { id: "mirror", key: "toolMirror", shortcut: "m" },
        ],
      },
      {
        key: "grpPlate",
        tools: [
          { id: "layFlat", key: "toolLayFlat", shortcut: "l" },
          { id: "autoOrient", key: "toolAutoOrient" },
          { id: "support", key: "toolSupport" },
          { id: "dropToPlate", key: "toolDropToPlate", op: { op: "dropToPlate" } },
          { id: "center", key: "toolCenter", op: { op: "center" } },
        ],
      },
      { key: "grpInspect", tools: [{ id: "measure", key: "toolMeasure", shortcut: "t" }, { id: "section", key: "toolSection" }, { id: "overhang", key: "toolOverhang" }, { id: "thickness", key: "toolThickness" }, { id: "printCheck", key: "toolPrintCheck" }] },
    ],
  },
  {
    id: "model",
    key: "tabModel",
    groups: [
      {
        key: "grpParts",
        tools: [
          { id: "partAdd", key: "toolPartAdd" },
          { id: "partCut", key: "toolPartCut" },
          { id: "text", key: "toolText", shortcut: "y" },
          { id: "svgPart", key: "toolSvg" },
          { id: "shape", key: "toolShape", shortcut: "j" },
        ],
      },
      {
        key: "grpBodies",
        tools: [
          { id: "joinFaces", key: "toolJoin" },
          { id: "union", key: "toolUnion" },
          { id: "subtract", key: "toolSubtract", models: 2 },
          { id: "intersect", key: "toolIntersect", models: 2 },
        ],
      },
      { key: "grpCut", tools: [{ id: "cut", key: "toolCut", shortcut: "c" }, { id: "splitPlate", key: "toolSplitPlate" }] },
      {
        key: "grpShape",
        tools: [
          { id: "pushPull", key: "toolPushPull", shortcut: "p" },
          { id: "drill", key: "toolDrill", shortcut: "d" },
          { id: "thread", key: "toolThread" },
          { id: "resizeRound", key: "toolResizeRound" },
          { id: "hollow", key: "toolHollow", shortcut: "h" },
          { id: "sculpt", key: "toolSculpt", shortcut: "k" },
          { id: "clay", key: "toolClay", shortcut: "z" },
          { id: "texture", key: "toolTexture", shortcut: "i" },
          { id: "deform", key: "toolDeform" },
        ],
      },
    ],
  },
  {
    id: "mesh",
    key: "tabMesh",
    groups: [
      {
        key: "grpRepair",
        tools: [
          { id: "heal", key: "toolHeal", shortcut: "q" },
          { id: "mend", key: "toolMend" },
          { id: "defects", key: "toolDefects" },
          { id: "closeHole", key: "toolCloseHole", shortcut: "o" },
          { id: "repair", key: "toolRepair" },
          { id: "thicken", key: "toolThicken" },
          { id: "fillHoles", key: "toolFillHoles" },
          { id: "fixNormals", key: "toolFlipNormals" },
          { id: "removeShells", key: "toolRemoveShells" },
          { id: "flipAll", key: "toolFlipAll" },
        ],
      },
      { key: "grpSelect", tools: [{ id: "select", key: "toolSelect", shortcut: "n" }, WIRE] },
      {
        key: "grpSurface",
        tools: [
          { id: "smooth", key: "toolSmooth", shortcut: "u" },
          { id: "sharpen", key: "toolSharpen" },
          { id: "decimate", key: "toolDecimate" },
          { id: "subdivide", key: "toolSubdivide" },
          { id: "remesh", key: "toolRemesh" },
          { id: "solidify", key: "toolSolidify" },
          { id: "reconstruct", key: "toolReconstruct" },
        ],
      },
    ],
  },
  {
    id: "paint",
    key: "tabPaint",
    groups: [
      {
        key: "grpPaint",
        tools: [
          { id: "fillRegion", key: "toolFillRegion", shortcut: "a" },
          { id: "paint", key: "toolPaint", shortcut: "b" },
          { id: "fillShell", key: "toolFillShell", shortcut: "g" },
          { id: "fillColor", key: "toolFillColor" },
          { id: "clearColor", key: "toolClearColor", op: { op: "clearColor" } },
        ],
      },
      { key: "grpColors", tools: [] },
    ],
  },
];

const inTab = (x: RibbonTab) => x.groups.flatMap((g) => g.tools);
const ALL_TOOLS = RIBBON.flatMap(inTab);
export const toolById = (id: string | null) => ALL_TOOLS.find((t) => t.id === id) ?? null;
export const toolByKey = (key: string) => ALL_TOOLS.find((t) => t.shortcut === key) ?? null;
export const tabOf = (id: string) => RIBBON.find((x) => inTab(x).some((t) => t.id === id))?.id ?? null;

export const AXES = ["X", "Y", "Z"];
export const AXIS_COLORS = ["text-[#e5484d]", "text-[#30a46c]", "text-[#3e63dd]"];
export const PALETTE = ["#f2f2f2", "#1f1f1f", "#8a8f98", "#d93a3a", "#f08a24", "#f2c230", "#2fa84f", "#2f6fd6", "#7a45c9", "#e66aa6", "#8b5a2b", "#19b3b3"];

export function hexToRgba(h: string): Rgba {
  const n = parseInt(h.slice(1), 16);
  return [(n >> 16) & 255, (n >> 8) & 255, n & 255, 255];
}
