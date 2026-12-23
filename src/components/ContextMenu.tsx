import { Blocks, Copy, LayoutGrid, ArrowDownToLine, ArrowUpFromLine, Crosshair, Drill, FlipHorizontal2, Focus, Layers, Maximize, Move3d, PaintBucket, Redo2, RotateCw, Scaling, Scissors, Trash2, Undo2, Wrench, Bandage, Lasso, Box, ChevronRight, Circle, Cone, Cylinder, Shapes, SquareMinus, SquarePlus, Torus, TriangleRight, Type, type LucideIcon } from "lucide-react";
import { useState } from "react";
import { useT, type T } from "../lib/i18n";
import { AXES, hexToRgba } from "../lib/tools";
import type { EditOp, PartMode, ShapeKind, Vec3 } from "../lib/api";
import type { Hit } from "../lib/scene";
import { MenuItem, Popover } from "./Toolbox";

export interface ContextTarget {
  hit: Hit | null;
  /** tıklanan yerdeki deliğin ya da cebin ortası */
  mouth?: Hit;
  x: number;
  y: number;
}

export interface ContextMenuProps {
  target: ContextTarget;
  /** tabladaki model sayısı */
  models: number;
  /** tıklanan modeldeki parça sayısı */
  shells: number;
  color: string;
  canUndo: boolean;
  canRedo: boolean;
  onClose: () => void;
  run: (op: EditOp) => void;
  setTool: (id: string) => void;
  cutAt: (p: Vec3) => void;
  pullAt: (h: Hit) => void;
  /** pozitif/negatif parça: panel bu yerde açılır */
  partAt: (kind: ShapeKind | "text", mode: PartMode, h: Hit) => void;
  drillAt: (h: Hit) => void;
  undoRedo: (redo: boolean) => void;
  fit: () => void;
}

const PARTS: { v: ShapeKind | "text"; key: keyof T & (`sh${string}` | "toolText"); icon: LucideIcon }[] = [
  { v: "box", key: "shBox", icon: Box },
  { v: "cylinder", key: "shCylinder", icon: Cylinder },
  { v: "sphere", key: "shSphere", icon: Circle },
  { v: "cone", key: "shCone", icon: Cone },
  { v: "torus", key: "shTorus", icon: Torus },
  { v: "wedge", key: "shWedge", icon: TriangleRight },
  { v: "text", key: "toolText", icon: Type },
];

/** Yana açılan parça listesi (Bambu Studio'daki "Parça ekle" gibi) */
function PartMenu({ icon: Icon, label, x, pick }: { icon: LucideIcon; label: string; x: number; pick: (k: ShapeKind | "text") => void }) {
  const t = useT();
  const [open, setOpen] = useState(false);
  // sağda yer yoksa sola açılır
  const left = x + 430 > window.innerWidth;
  return (
    <div className="relative" onPointerEnter={() => setOpen(true)} onPointerLeave={() => setOpen(false)}>
      <button type="button" role="menuitem" aria-haspopup="menu" aria-expanded={open} onClick={() => setOpen(true)} className={`flex h-8 w-full items-center gap-2.5 rounded px-2 text-left text-[12.5px] whitespace-nowrap ${open ? "bg-accent text-white" : ""}`}>
        <Icon size={16} strokeWidth={1.8} />
        <span className="flex-1">{label}</span>
        <ChevronRight size={14} />
      </button>
      {open && (
        <div role="menu" className={`glass absolute top-0 z-10 min-w-[150px] rounded-md p-1 shadow-lg ${left ? "right-full" : "left-full"}`}>
          {PARTS.map((p) => (
            <MenuItem key={p.v} icon={p.icon} label={t[p.key]} onClick={() => pick(p.v)} />
          ))}
        </div>
      )}
    </div>
  );
}

/** Modele sağ tık menüsü: tıklanan yüzeye ve parçaya uygun işlemler; boşlukta genel işlemler */
export function ContextMenu({ target, models, shells, color, canUndo, canRedo, onClose, run, setTool, cutAt, pullAt, partAt, drillAt, undoRedo, fit }: ContextMenuProps) {
  const t = useT();
  const { hit, mouth, x, y } = target;
  const act = (f: () => void) => () => {
    onClose();
    f();
  };
  const op = (o: EditOp) => act(() => run(o));
  const line = <div className="my-1 h-px bg-line" />;
  return (
    <Popover key={`${x},${y}`} x={x} y={y} onClose={onClose} className="min-w-[230px]">
      {hit && (
        <>
          <PartMenu icon={SquarePlus} label={t.ctxPartAdd} x={x} pick={(k) => act(() => partAt(k, "add", mouth ?? hit))()} />
          <PartMenu icon={SquareMinus} label={t.ctxPartCut} x={x} pick={(k) => act(() => partAt(k, "cut", mouth ?? hit))()} />
          {line}
          <MenuItem icon={Layers} label={t.ctxLayFlat} onClick={op({ op: "layFlatFace", face: hit.face })} />
          <MenuItem icon={Scissors} label={t.ctxCut} onClick={act(() => cutAt(hit.point.toArray()))} />
          <MenuItem icon={ArrowUpFromLine} label={t.ctxPushPull} shortcut="p" onClick={act(() => pullAt(hit))} />
          <MenuItem icon={Drill} label={t.ctxDrill} shortcut="d" onClick={act(() => drillAt(mouth ?? hit))} />
          <MenuItem icon={Bandage} label={t.toolHeal} shortcut="q" onClick={act(() => setTool("heal"))} />
          <MenuItem icon={Lasso} label={t.toolSelect} shortcut="n" onClick={act(() => setTool("select"))} />
          <MenuItem icon={PaintBucket} label={t.ctxPaintPart} onClick={op({ op: "fillShell", face: hit.face, color: hexToRgba(color) })} />
          {shells > 1 && (
            <>
              <MenuItem icon={Focus} label={t.ctxKeepPart} onClick={op({ op: "keepShell", face: hit.face })} />
              <MenuItem icon={Trash2} label={t.ctxRemovePart} onClick={op({ op: "removeShell", face: hit.face })} />
            </>
          )}
          {line}
          <MenuItem icon={Copy} label={t.toolDuplicate} shortcut="Ctrl+D" onClick={op({ op: "duplicate", count: 1 })} />
          {shells > 1 && <MenuItem icon={Blocks} label={t.toolSplit} onClick={op({ op: "splitObject" })} />}
          {models > 1 && <MenuItem icon={Trash2} label={t.removeModel} shortcut="Del" onClick={op({ op: "removeObject" })} />}
          {line}
          <MenuItem icon={Move3d} label={t.toolMove} shortcut="v" onClick={act(() => setTool("move"))} />
          <MenuItem icon={RotateCw} label={t.toolRotate} shortcut="r" onClick={act(() => setTool("rotate"))} />
          <MenuItem icon={Scaling} label={t.toolScale} shortcut="s" onClick={act(() => setTool("scale"))} />
          <div className="flex h-8 items-center gap-2.5 px-2 text-[12.5px]">
            <FlipHorizontal2 size={16} strokeWidth={1.8} />
            <span className="flex-1">{t.toolMirror}</span>
            <span className="flex gap-1">
              {AXES.map((a, axis) => (
                <button key={a} type="button" onClick={op({ op: "mirror", axis })} className="h-6 w-7 rounded border border-line bg-panel2 font-medium hover:border-accent hover:bg-accent hover:text-white">
                  {a}
                </button>
              ))}
            </span>
          </div>
          {line}
        </>
      )}
      {!hit && (
        <>
          {mouth && <MenuItem icon={Drill} label={t.ctxDrill} shortcut="d" onClick={act(() => drillAt(mouth))} />}
          <MenuItem icon={Shapes} label={t.toolShape} shortcut="j" onClick={act(() => setTool("shape"))} />
          <MenuItem icon={Type} label={t.toolText} shortcut="y" onClick={act(() => setTool("text"))} />
        </>
      )}
      {models > 1 && <MenuItem icon={LayoutGrid} label={t.toolArrange} onClick={op({ op: "arrange" })} />}
      <MenuItem icon={Crosshair} label={t.toolCenter} onClick={op({ op: "center" })} />
      <MenuItem icon={ArrowDownToLine} label={t.toolDropToPlate} onClick={op({ op: "dropToPlate" })} />
      <MenuItem icon={Wrench} label={t.toolRepair} onClick={act(() => setTool("repair"))} />
      {line}
      <MenuItem icon={Undo2} label={t.undo} disabled={!canUndo} onClick={act(() => undoRedo(false))} />
      <MenuItem icon={Redo2} label={t.redo} disabled={!canRedo} onClick={act(() => undoRedo(true))} />
      <MenuItem icon={Maximize} label={t.viewFit} shortcut="f" onClick={act(fit)} />
    </Popover>
  );
}
