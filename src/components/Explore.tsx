import { type PointerEvent, type ReactNode, useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { ArrowDownWideNarrow, ArrowUpNarrowWide, Box, ChevronRight, Clock, Cloud, Compass, Copy, Eye, EyeOff, Files, Folder as FolderIcon, FolderMinus, FolderOpen, FolderPlus, Info, LayoutGrid, List, Plus, Printer, RefreshCw, Search, Settings, Star, Trash2, X, type LucideIcon } from "lucide-react";
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import * as api from "../lib/api";
import { useSure } from "./AskDelete";
import { askThumb, clearCache, copiesOf, deleteFile, explore, find, groupOf, placesOf, type Folder, type Model, QUERY, type Query, refresh, rescan, setPrefs, type SortKey, SORTS, type Thumb, thumbOf, toggleIn, tree, turn, typeOf, under, uniqueCount, useExplore, type When } from "../lib/explore";
import { fmtBytes, fmtInt, fmtNum, localeOf } from "../lib/format";
import { fmt, type T, useT } from "../lib/i18n";
import { SELECT } from "./controls";
import { Toggle } from "./SettingsDialog";
import { sentText, SlicerButton } from "./SlicerButton";
import { MenuItem, Popover } from "./Toolbox";
import { Button, IconButton, Spinner } from "./ui";

const TYPES = ["stl", "3mf", "step", "obj", "ply", "3bc", "off", "xyz"];
const SIZES: [number, number][] = [[0, 0], [0, 1], [1, 20], [20, 100], [100, 0]];

const sortName = (k: SortKey, t: T) => ({ modified: t.exModified, created: t.exCreated, accessed: t.exAccessed, opened: t.exOpened, name: t.exName, size: t.exSize })[k];
const date = (ms: number) => (ms ? new Date(ms).toLocaleDateString(localeOf(), { day: "numeric", month: "short", year: "numeric" }) : "–");
const dateTime = (ms: number) => (ms ? new Date(ms).toLocaleString(localeOf(), { day: "numeric", month: "long", year: "numeric", hour: "2-digit", minute: "2-digit" }) : "–");
const lastDir = (dir: string) => dir.split(/[\\/]/).filter(Boolean).pop() ?? dir;

function useThumb(m: Model): Thumb | undefined {
  const [x, setX] = useState<Thumb | undefined>(() => thumbOf(m));
  useEffect(() => {
    setX(thumbOf(m));
    return askThumb(m, setX);
  }, [m.path, m.modified, m.size]);
  return x;
}

function Picture({ m, icon = 34 }: { m: Model; icon?: number }) {
  const x = useThumb(m);
  if (x?.url) return <img src={x.url} alt="" draggable={false} className="h-full w-full object-contain" />;
  const Icon = m.cloud ? Cloud : Box;
  return <div className={`grid h-full w-full place-items-center text-muted ${x ? "opacity-50" : "animate-pulse opacity-25"}`}>{<Icon size={icon} strokeWidth={1.3} />}</div>;
}

const HOME = { yaw: 0.69, pitch: 0.52, zoom: 1, pan: [0, 0] as [number, number] };
/** Küçük resim, sürükleyince modelin kendisi döner (resimle aynı çizici). `full`: kaydırma, yakınlaştırma, çift tıkla başa dönme */
function Spin({ m, icon, full = false }: { m: Model; icon?: number; full?: boolean }) {
  const picture = useThumb(m);
  const can = !!picture?.url && !m.cloud;
  const box = useRef<HTMLDivElement>(null);
  const canvas = useRef<HTMLCanvasElement>(null);
  const view = useRef({ ...HOME });
  const job = useRef({ busy: false, again: false, gone: false });
  const grab = useRef<{ x: number; y: number; button: number; moved: boolean } | null>(null);
  const turned = useRef(0);
  const [shown, setShown] = useState(false);
  const [wait, setWait] = useState(false);
  useEffect(() => {
    const j = job.current;
    j.gone = false;
    return () => void (j.gone = true);
  }, []);

  // önceki kare bitmeden yenisi istenmez; arada yalnız son bakış çizilir
  const draw = useCallback(async () => {
    const j = job.current;
    j.again = true;
    if (j.busy) return;
    j.busy = true;
    const slow = setTimeout(() => !j.gone && setWait(true), 250);
    try {
      while (j.again && !j.gone) {
        j.again = false;
        const size = full ? 440 : 320;
        const b = await api.exploreTurn(m.path, view.current, size);
        const c = canvas.current;
        if (j.gone || !c || b.byteLength !== size * size * 4) break;
        if (c.width !== size) c.width = c.height = size;
        c.getContext("2d")!.putImageData(new ImageData(new Uint8ClampedArray(b), size, size), 0, 0);
        clearTimeout(slow);
        setWait(false);
        setShown(true);
      }
    } catch {
      // dosya bu arada silinmiş olabilir: küçük resim kalır
    } finally {
      j.busy = false;
      clearTimeout(slow);
      if (!j.gone) setWait(false);
    }
  }, [m.path, full]);

  useEffect(() => {
    const el = box.current;
    if (!el || !full || !can) return;
    const wheel = (e: WheelEvent) => {
      e.preventDefault();
      view.current.zoom = Math.min(8, Math.max(0.4, view.current.zoom * Math.exp(-e.deltaY * 0.0015)));
      void draw();
    };
    el.addEventListener("wheel", wheel, { passive: false });
    return () => el.removeEventListener("wheel", wheel);
  }, [full, can, draw]);

  const down = (e: PointerEvent<HTMLDivElement>) => {
    if (!can || (e.button !== 0 && !(full && e.button === 2))) return;
    grab.current = { x: e.clientX, y: e.clientY, button: e.button, moved: false };
    e.currentTarget.setPointerCapture(e.pointerId);
  };
  const move = (e: PointerEvent<HTMLDivElement>) => {
    const g = grab.current;
    if (!g) return;
    const [dx, dy] = [e.clientX - g.x, e.clientY - g.y];
    if (!g.moved && Math.hypot(dx, dy) < 4) return;
    [g.x, g.y, g.moved] = [e.clientX, e.clientY, true];
    const v = view.current;
    if (g.button === 2) {
      const side = Math.min(e.currentTarget.clientWidth, e.currentTarget.clientHeight) / 2;
      v.pan = [v.pan[0] + dx / side, v.pan[1] + dy / side];
    } else {
      v.yaw -= dx * 0.012;
      v.pitch = Math.min(1.55, Math.max(-1.55, v.pitch + dy * 0.012));
    }
    void draw();
  };
  const up = () => {
    if (grab.current?.moved) turned.current = performance.now();
    grab.current = null;
  };
  return (
    <div
      ref={box}
      data-spin
      className={`relative h-full w-full ${can ? "cursor-grab active:cursor-grabbing" : ""}`}
      style={{ touchAction: full ? "none" : "pan-y" }}
      onPointerDown={down}
      onPointerMove={move}
      onPointerUp={up}
      onPointerCancel={up}
      onContextMenu={(e) => full && (e.preventDefault(), e.stopPropagation())}
      onDoubleClick={(e) => {
        // art arda iki kez döndürmek çift tıklama sayılmasın
        if (full || performance.now() - turned.current < 700) e.stopPropagation();
        if (full && can && performance.now() - turned.current >= 700) {
          view.current = { ...HOME };
          void draw();
        }
      }}
    >
      <div className={`h-full w-full ${shown ? "invisible" : ""}`}>
        <Picture m={m} icon={icon} />
      </div>
      <canvas ref={canvas} className={`pointer-events-none absolute inset-0 h-full w-full object-contain ${shown ? "" : "invisible"}`} />
      {wait && (
        <div className="absolute bottom-0 right-0">
          <Spinner size={14} />
        </div>
      )}
    </div>
  );
}
const stamp = (m: Model) => `${m.path}|${m.modified}|${m.size}`;

/** Aynı dosyanın sayısı */
function Copies({ m }: { m: Model }) {
  const t = useT();
  const n = copiesOf(m).length;
  if (n < 2) return null;
  return (
    <span title={fmt(t.exCopies, { n: fmtInt(n) })} className="flex shrink-0 items-center gap-1 rounded border border-line bg-panel px-1.5 text-[10px] font-semibold leading-4 text-accent">
      <Files size={10} />
      {fmtInt(n)}
    </span>
  );
}

const Badge = ({ ext }: { ext: string }) => <span className="rounded border border-line bg-panel px-1.5 text-[10px] font-semibold uppercase leading-4 text-muted">{ext}</span>;

interface CardProps {
  m: Model;
  on: boolean;
  star: boolean;
  pick: () => void;
  open: () => void;
  menu: (x: number, y: number) => void;
}
const act = ({ pick, open, menu }: CardProps) => ({
  onClick: pick,
  onDoubleClick: open,
  onContextMenu: (e: React.MouseEvent) => {
    e.preventDefault();
    e.stopPropagation();
    pick();
    menu(e.clientX, e.clientY);
  },
});

function Card(p: CardProps) {
  const { m, on, star } = p;
  return (
    <div role="option" aria-selected={on} title={m.path} {...act(p)} className={`flex h-full cursor-default flex-col overflow-hidden rounded-lg border transition-colors ${on ? "border-accent bg-accent/10" : "border-line bg-panel hover:border-accent/50"}`}>
      <div className="relative min-h-0 flex-1 p-2">
        <Spin key={stamp(m)} m={m} />
        <div className="absolute left-2 top-2 flex gap-1">
          <Badge ext={m.ext} />
          <Copies m={m} />
        </div>
        {star && <Star size={14} className="absolute right-2 top-2 fill-warn text-warn" />}
      </div>
      <div className="border-t border-line px-2.5 py-1.5">
        <div className="truncate font-medium">{api.stripExt(m.name)}</div>
        <div className="flex justify-between gap-2 text-[11px] text-muted">
          <span className="truncate">{lastDir(m.dir)}</span>
          <span className="shrink-0">{fmtBytes(m.size)}</span>
        </div>
      </div>
    </div>
  );
}

const COLS = "grid grid-cols-[44px_minmax(0,2fr)_minmax(0,3fr)_96px_80px] items-center gap-3 px-2";
function Line(p: CardProps & { when: SortKey }) {
  const { m, on, star, when } = p;
  const at = when === "opened" ? (explore().prefs.opened[m.path] ?? 0) : when === "name" || when === "size" ? m.modified : m[when];
  return (
    <div role="option" aria-selected={on} title={m.path} {...act(p)} className={`${COLS} h-full cursor-default rounded-md ${on ? "bg-accent/15" : "hover:bg-panel2"}`}>
      <div className="h-9 w-11">
        <Spin key={stamp(m)} m={m} icon={20} />
      </div>
      <div className="flex min-w-0 items-center gap-2">
        <span className="truncate font-medium">{api.stripExt(m.name)}</span>
        <Badge ext={m.ext} />
        <Copies m={m} />
        {star && <Star size={12} className="shrink-0 fill-warn text-warn" />}
      </div>
      <span className="truncate text-[12px] text-muted">{m.dir}</span>
      <span className="text-right text-[12px] text-muted">{date(at)}</span>
      <span className="text-right text-[12px] text-muted">{fmtBytes(m.size)}</span>
    </div>
  );
}

/** Yalnız görünen satırlar çizilir: on binlerce dosyada da akıcı */
function Results({ list, grid, sort, sel, setSel, open, remove, menu, top }: { list: Model[]; grid: boolean; sort: SortKey; /** seçili dosyanın grubu */ sel: string | null; setSel: (p: string) => void; open: (m: Model) => void; remove: (m: Model) => void; menu: (m: Model, x: number, y: number) => void; /** değişince başa döner */ top: string }) {
  const { prefs } = useExplore();
  const stars = useMemo(() => new Set(prefs.favorites), [prefs.favorites]);
  const box = useRef<HTMLDivElement>(null);
  const [size, setSize] = useState({ w: 800, h: 600 });
  const [y, setY] = useState(0);
  useLayoutEffect(() => {
    const el = box.current!;
    const see = () => setSize({ w: el.clientWidth - 24, h: el.clientHeight });
    see();
    const o = new ResizeObserver(see);
    o.observe(el);
    return () => o.disconnect();
  }, []);
  useEffect(() => {
    box.current?.scrollTo({ top: 0 });
  }, [top]);
  const cols = grid ? Math.max(1, Math.floor((size.w + 10) / 172)) : 1;
  const rowH = grid ? 188 : 44;
  const from = Math.max(0, Math.floor(y / rowH) - 1);
  const rows = Math.ceil(size.h / rowH) + 3;
  const at = list.findIndex((m) => groupOf(m) === sel);

  const onKey = (e: React.KeyboardEvent) => {
    const step = { ArrowLeft: -1, ArrowRight: 1, ArrowUp: -cols, ArrowDown: cols, PageDown: cols * Math.floor(size.h / rowH), PageUp: -cols * Math.floor(size.h / rowH), Home: -1e9, End: 1e9 }[e.key];
    if (e.key === "Enter" && at >= 0) return open(list[at]);
    if (e.key === "Delete" && at >= 0) return remove(list[at]);
    if (step === undefined || !list.length) return;
    e.preventDefault();
    const i = at < 0 ? 0 : Math.min(list.length - 1, Math.max(0, at + step));
    setSel(list[i].path);
    const r = Math.floor(i / cols) * rowH;
    const el = box.current!;
    if (r < el.scrollTop) el.scrollTop = r;
    else if (r + rowH + 12 > el.scrollTop + size.h) el.scrollTop = r + rowH + 12 - size.h;
  };
  return (
    <div ref={box} role="listbox" tabIndex={0} data-explore onKeyDown={onKey} onScroll={(e) => setY(e.currentTarget.scrollTop)} className="relative min-h-0 flex-1 overflow-y-auto px-3 outline-none">
      <div style={{ height: Math.ceil(list.length / cols) * rowH + 12 }}>
        {list.slice(from * cols, (from + rows) * cols).map((m, k) => {
          const i = from * cols + k;
          const p = { m, on: groupOf(m) === sel, star: copiesOf(m).some((x) => stars.has(x.path)), pick: () => setSel(m.path), open: () => open(m), menu: (x: number, z: number) => menu(m, x, z) };
          const w = (size.w - (cols - 1) * 10) / cols;
          return (
            <div key={groupOf(m)} className="absolute" style={{ top: Math.floor(i / cols) * rowH + 6, left: 12 + (i % cols) * (w + 10), width: w, height: rowH - (grid ? 10 : 0) }}>
              {grid ? <Card {...p} /> : <Line {...p} when={sort} />}
            </div>
          );
        })}
      </div>
    </div>
  );
}

function Branch({ f, depth, folder, setFolder, menu }: { f: Folder; depth: number; folder: string | null; setFolder: (p: string | null) => void; menu: (path: string, x: number, y: number) => void }) {
  const on = folder === f.path;
  const [open, setOpen] = useState(depth === 0 || (!!folder && under(folder, f.path)));
  return (
    <>
      <div
        className={`flex h-7 items-center rounded-md pr-2 ${on ? "bg-accent/15 text-accent" : "hover:bg-panel2"}`}
        style={{ paddingLeft: depth * 12 }}
        onContextMenu={(e) => {
          e.preventDefault();
          menu(f.path, e.clientX, e.clientY);
        }}
      >
        <button type="button" aria-label={f.name} onClick={() => setOpen(!open)} className={`grid h-6 w-5 shrink-0 place-items-center text-muted ${f.kids.length ? "" : "invisible"}`}>
          <ChevronRight size={13} className={open ? "rotate-90" : ""} />
        </button>
        <button type="button" title={f.path} onClick={() => setFolder(on ? null : f.path)} className="flex min-w-0 flex-1 items-center gap-1.5 text-left">
          <FolderIcon size={14} className="shrink-0 text-muted" />
          <span className="truncate">{f.name}</span>
          <span className="ml-auto pl-1 text-[11px] text-muted">{fmtInt(f.count)}</span>
        </button>
      </div>
      {open && f.kids.map((k) => <Branch key={k.path} {...{ f: k, depth: depth + 1, folder, setFolder, menu }} />)}
    </>
  );
}

function NavItem({ icon: Icon, label, count, on, onClick }: { icon: LucideIcon; label: string; count?: number; on: boolean; onClick: () => void }) {
  return (
    <button type="button" onClick={onClick} className={`flex h-8 w-full items-center gap-2 rounded-md px-2 text-left font-medium ${on ? "bg-accent/15 text-accent" : "hover:bg-panel2"}`}>
      <Icon size={15} />
      <span className="flex-1 truncate">{label}</span>
      {count !== undefined && <span className="text-[11px] font-normal text-muted">{fmtInt(count)}</span>}
    </button>
  );
}

const Block = ({ title, desc, children, side }: { title: string; desc: string; children?: ReactNode; side?: ReactNode }) => (
  <div className="rounded-xl border border-line bg-panel px-4 py-3">
    <div className="flex items-start gap-3">
      <div className="min-w-0 flex-1">
        <div className="font-semibold">{title}</div>
        <div className="mt-0.5 text-[12px] leading-snug text-muted">{desc}</div>
      </div>
      {side}
    </div>
    {children}
  </div>
);

function Paths({ list, remove, icon: Icon }: { list: string[]; remove: (p: string) => void; icon: LucideIcon }) {
  const t = useT();
  if (!list.length) return null;
  return (
    <div className="mt-2 max-h-40 overflow-y-auto rounded-lg border border-line">
      {list.map((p) => (
        <div key={p} className="flex h-8 items-center gap-2 border-b border-line px-2.5 last:border-0">
          <Icon size={14} className="shrink-0 text-muted" />
          <span className="min-w-0 flex-1 truncate" title={p}>
            {p}
          </span>
          <button type="button" title={t.exRemove} aria-label={t.exRemove} onClick={() => remove(p)} className="text-muted hover:text-bad">
            <X size={15} />
          </button>
        </div>
      ))}
    </div>
  );
}

function ExploreSettings() {
  const t = useT();
  const { prefs, items, running, finished, live } = useExplore();
  const [busy, setBusy] = useState(false);
  const change = (k: "exclude" | "extra", path: string) => {
    toggleIn(k, path);
    void rescan();
  };
  const add = async (k: "exclude" | "extra") => {
    const p = await openDialog({ directory: true, multiple: true });
    const fresh = (p ?? []).filter((x) => !prefs[k].includes(x));
    if (!fresh.length) return;
    setPrefs({ [k]: [...prefs[k], ...fresh] });
    void rescan();
  };
  const sure = useSure();
  const flip = async (on: boolean) => {
    if (!on && !(await sure(t.exMode, t.exCache, t.exCacheSure))) return;
    setBusy(true);
    await turn(on).finally(() => setBusy(false));
  };
  return (
    <div className="min-h-0 flex-1 overflow-y-auto p-4">
      <div className="mx-auto max-w-[720px] space-y-2.5">
        <Block title={t.exMode} desc={t.exModeDesc} side={<Toggle on={prefs.on} onChange={flip} disabled={busy} />} />
        <Block
          title={t.exLive}
          desc={t.exLiveDesc}
          side={
            <Toggle
              on={prefs.live}
              disabled={!prefs.on}
              onChange={(on) => {
                setPrefs({ live: on });
                void rescan();
              }}
            />
          }
        >
          {prefs.on && prefs.live && <div className="mt-1.5 text-[12px] text-muted">{live.length ? fmt(t.exLiveOn, { d: live.join(", ") }) : t.exLiveNone}</div>}
        </Block>
        <Block
          title={t.exEvery}
          desc={t.exEveryDesc}
          side={
            <select aria-label={t.exEvery} value={prefs.every} disabled={!prefs.on} onChange={(e) => setPrefs({ every: +e.target.value })} className={SELECT}>
              {([[10, t.exEvery10], [60, t.exEvery60], [360, t.exEvery360], [0, t.exEvery0]] as const).map(([v, n]) => (
                <option key={v} value={v}>
                  {n}
                </option>
              ))}
            </select>
          }
        />
        <Block
          title={t.exExclude}
          desc={t.exExcludeDesc}
          side={
            <Button icon={FolderMinus} onClick={() => add("exclude")}>
              {t.exAddFolder}
            </Button>
          }
        >
          <Paths list={prefs.exclude} remove={(p) => change("exclude", p)} icon={FolderMinus} />
        </Block>
        <Block
          title={t.exExtra}
          desc={t.exExtraDesc}
          side={
            <Button icon={FolderPlus} onClick={() => add("extra")}>
              {t.exAddFolder}
            </Button>
          }
        >
          <Paths list={prefs.extra} remove={(p) => change("extra", p)} icon={FolderIcon} />
        </Block>
        <Block title={t.exHidden} desc={t.exHiddenDesc}>
          <Paths list={prefs.hidden} remove={(p) => toggleIn("hidden", p)} icon={EyeOff} />
        </Block>
        <Block
          title={t.exCache}
          desc={finished ? fmt(t.exCacheDesc, { n: fmtInt(uniqueCount(items)), d: dateTime(finished) }) : t.exCacheNone}
          side={
            <Button
              icon={Trash2}
              disabled={busy || running || !prefs.on}
              onClick={async () => {
                if (!(await sure(t.exCacheClear, t.exCache, t.exCacheSure))) return;
                setBusy(true);
                await clearCache().then(rescan).finally(() => setBusy(false));
              }}
            >
              {t.exCacheClear}
            </Button>
          }
        />
        <p className="px-1 text-[11.5px] text-muted">{t.exPrivacy}</p>
      </div>
    </div>
  );
}

interface Actions {
  open: (path: string) => void;
  /** açık tablaya ekler; tabla boşsa null */
  add: ((path: string) => void) | null;
  notify: (t: string, bad?: boolean) => void;
}

/** Dosyanın bilgileri: sağ panel ve Bilgi penceresi aynı satırları gösterir */
function useFacts(m: Model): [string, string][] {
  const t = useT();
  const { prefs } = useExplore();
  const x = useThumb(m);
  return [
    [t.exSize, fmtBytes(m.size)],
    ...(x && x.dims.some((d) => d > 0) ? ([[t.exDims, `${x.dims.map((d) => fmtNum(d, 1)).join(" × ")} mm`]] as [string, string][]) : []),
    ...(x?.faces ? ([[t.triangles, fmtInt(x.faces)]] as [string, string][]) : []),
    [t.exModified, dateTime(m.modified)],
    [t.exCreated, dateTime(m.created)],
    [t.exAccessed, dateTime(m.accessed)],
    ...(prefs.opened[m.path] ? ([[t.exOpened, dateTime(prefs.opened[m.path])]] as [string, string][]) : []),
  ];
}

function InfoDialog({ m, close, notify }: { m: Model; close: () => void; notify: Actions["notify"] }) {
  const t = useT();
  const places = placesOf(m);
  const rows: [string, string][] = [[t.exType, m.ext.toUpperCase()], ...useFacts(m), ...(places.length > 1 ? ([[t.exSame, fmtInt(places.length)]] as [string, string][]) : [])];
  useEffect(() => {
    const key = (e: KeyboardEvent) => {
      e.stopImmediatePropagation();
      if (e.key === "Escape") close();
    };
    window.addEventListener("keydown", key, true);
    return () => window.removeEventListener("keydown", key, true);
  }, [close]);
  return (
    <div className="fixed inset-0 z-50 grid place-items-center bg-black/45" onMouseDown={close}>
      <div role="dialog" aria-label={t.exInfo} className="flex w-[560px] gap-5 rounded-lg border border-line bg-panel p-5 shadow-lg" onMouseDown={(e) => e.stopPropagation()}>
        <div className="h-[190px] w-[190px] shrink-0 rounded-lg bg-panel2 p-2">
          <Spin key={stamp(m)} m={m} icon={60} full />
        </div>
        <div className="min-w-0 flex-1">
          <h2 className="select-text break-words text-base font-semibold">{m.name}</h2>
          <div className="mt-1 max-h-24 select-text overflow-y-auto break-all text-[11.5px] text-muted">{places.map((p) => <div key={p.path}>{p.path}</div>)}</div>
          <dl className="mt-3 space-y-1.5 border-t border-line pt-3 text-[12px]">
            {rows.map(([k, v]) => (
              <div key={k} className="flex justify-between gap-3">
                <dt className="shrink-0 text-muted">{k}</dt>
                <dd className="text-right">{v}</dd>
              </div>
            ))}
          </dl>
          <div className="mt-4 flex justify-end gap-2">
            <Button icon={Copy} onClick={() => navigator.clipboard.writeText(m.path).then(() => notify(t.copied))}>
              {t.copyPath}
            </Button>
            <Button primary onClick={close}>
              {t.close}
            </Button>
          </div>
        </div>
      </div>
    </div>
  );
}

function Details({ m, sort, open, add, notify, remove }: { m: Model; sort: SortKey; remove: (m: Model) => void } & Actions) {
  const t = useT();
  const { prefs } = useExplore();
  const x = useThumb(m);
  const copies = placesOf(m, sort);
  const born = copies.map((c) => c.created).filter(Boolean);
  const oldest = born.length === copies.length && Math.min(...born) < Math.max(...born) ? Math.min(...born) : -1;
  // liste başka bir tarihe göre sıralıysa o da görünür: sıranın nedeni anlaşılsın
  const dates: SortKey[] = ["modified", "accessed", "opened"].includes(sort) ? ["created", sort] : ["created"];
  const paths = copies.map((c) => c.path);
  const star = paths.some((p) => prefs.favorites.includes(p));
  const hidden = prefs.hidden.includes(m.path);
  const reveal = (path: string) => api.exploreReveal(path).catch((e) => notify(String(e), true));
  const rows = useFacts(m);
  return (
    <aside className="flex w-[270px] shrink-0 flex-col overflow-y-auto border-l border-line bg-panel p-3">
      <div className="h-[220px] shrink-0 rounded-lg bg-panel2 p-2">
        <Spin key={stamp(m)} m={m} icon={60} full />
      </div>
      {x?.url && <div className="mt-1 text-center text-[10.5px] text-muted">{t.exTurnHint}</div>}
      <div className="mt-3 select-text break-words text-[14px] font-semibold">{m.name}</div>
      {m.cloud && <div className="mt-1 text-[11.5px] text-muted">{t.exCloud}</div>}
      <div className="mt-3 flex gap-2">
        <Button primary className="flex-1 justify-center" onClick={() => open(m.path)}>
          {t.open}
        </Button>
        {add && (
          <Button icon={Plus} onClick={() => add(m.path)}>
            {t.exAdd}
          </Button>
        )}
      </div>
      <div className="mt-2">
        <SlicerButton path={m.path} notify={notify} />
      </div>
      <div className="mt-2 flex justify-between">
        <IconButton icon={Star} label={star ? t.exUnstar : t.exStar} active={star} onClick={() => toggleIn("favorites", paths)} />
        <IconButton icon={FolderOpen} label={t.exReveal} onClick={() => reveal(m.path)} />
        <IconButton icon={Copy} label={t.copyPath} onClick={() => navigator.clipboard.writeText(m.path).then(() => notify(t.copied))} />
        <IconButton icon={hidden ? Eye : EyeOff} label={hidden ? t.exShow : t.exHide} onClick={() => toggleIn("hidden", paths)} />
        {copies.length < 2 && <IconButton icon={Trash2} label={t.exDelete} onClick={() => remove(m)} />}
      </div>
      {copies.length > 1 && (
        <div className="mt-3 border-t border-line pt-3">
          <div className="mb-1.5 text-[11px] font-semibold uppercase tracking-wider text-muted">{fmt(t.exPlaces, { n: fmtInt(copies.length) })}</div>
          <ul className="space-y-1.5">
            {copies.map((c) => (
              <li key={c.path} data-place title={c.path} className="rounded-lg border border-line bg-panel2 px-2 py-1.5">
                <div className="flex items-center gap-2">
                  <span className="min-w-0 flex-1 truncate text-[12px] font-medium">{c.name}</span>
                  {c.created === oldest && <span className="shrink-0 rounded border border-line px-1.5 text-[10px] font-semibold leading-4 text-warn">{t.exOldest}</span>}
                </div>
                <div className="break-all text-[11px] leading-snug text-muted">{c.dir}</div>
                <dl className="mt-1 text-[11px]">
                  {dates.map((k) => (
                    <div key={k} className="flex justify-between gap-2">
                      <dt className="shrink-0 text-muted">{sortName(k, t)}</dt>
                      <dd className="text-right">{dateTime(k === "opened" ? (prefs.opened[c.path] ?? 0) : (c[k as When] as number))}</dd>
                    </div>
                  ))}
                </dl>
                <div className="mt-1 flex items-center gap-1">
                  <Button onClick={() => open(c.path)}>{t.open}</Button>
                  <span className="flex-1" />
                  <IconButton icon={FolderOpen} label={t.exReveal} onClick={() => reveal(c.path)} />
                  <IconButton icon={Trash2} label={t.exDelete} onClick={() => remove(c)} />
                </div>
              </li>
            ))}
          </ul>
        </div>
      )}
      <dl className="mt-3 space-y-1.5 border-t border-line pt-3 text-[12px]">
        {rows.map(([k, v]) => (
          <div key={k} className="flex justify-between gap-3">
            <dt className="shrink-0 text-muted">{k}</dt>
            <dd className="text-right">{v}</dd>
          </div>
        ))}
      </dl>
      {copies.length < 2 && <div className="mt-3 select-text break-all text-[11.5px] text-muted">{m.dir}</div>}
    </aside>
  );
}

/** Son süzgeçler: sekme değişince kaybolmaz; asistan da buradan yazar */
let last: { q: Query; page: "list" | "settings"; sel: string | null } = { q: QUERY, page: "list", sel: null };
export const EXPLORE_EVENT = "karva-explore";
export function showQuery(q: Partial<Query>) {
  last = { q: { ...QUERY, ...q }, page: "list", sel: null };
  window.dispatchEvent(new Event(EXPLORE_EVENT));
}

/** Keşfet sekmesi: bilgisayardaki 3B modeller */
export function Explore({ open, add, notify }: Actions) {
  const t = useT();
  const s = useExplore();
  const { prefs, items, running } = s;
  const [q, setQ] = useState(last.q);
  const [page, setPage] = useState(last.page);
  const [sel, setSel] = useState(last.sel);
  const [menu, setMenu] = useState<{ x: number; y: number; m?: Model; dir?: string } | null>(null);
  last = { q, page, sel };
  const set = (p: Partial<Query>) => setQ((o) => ({ ...o, ...p }));
  useEffect(() => {
    refresh().catch((e) => notify(String(e), true));
    const again = window.setInterval(() => refresh().catch(() => {}), 60_000);
    const f = () => {
      setQ(last.q);
      setPage(last.page);
      setSel(last.sel);
    };
    window.addEventListener(EXPLORE_EVENT, f);
    return () => {
      window.clearInterval(again);
      window.removeEventListener(EXPLORE_EVENT, f);
      api.exploreTurnDone().catch(() => {});
    };
  }, [notify]);

  const loose = useMemo(() => find(q, true), [q.text, q.when, q.days, q.size, q.list, items, prefs.hidden, prefs.favorites, prefs.opened]);
  const list = useMemo(() => find(q), [q, items, prefs.hidden, prefs.favorites, prefs.opened]);
  const folders = useMemo(() => tree(loose), [loose]);
  const types = useMemo(() => {
    const n: Record<string, Set<string>> = {};
    for (const m of loose) if (!q.folder || under(m.dir, q.folder)) (n[typeOf(m.ext)] ??= new Set()).add(groupOf(m));
    return Object.fromEntries(Object.entries(n).map(([k, v]) => [k, v.size]));
  }, [loose, q.folder]);
  const total = useMemo(() => list.reduce((a, m) => a + m.size, 0), [list]);
  const chosen = useMemo(() => items.find((m) => m.path === sel), [items, sel]);
  const merged = useMemo(() => list.reduce((a, m) => a + copiesOf(m).length - 1, 0), [list]);
  const [shownAll, hiddenHere] = useMemo(() => {
    const h = new Set(prefs.hidden);
    return [uniqueCount(items.filter((m) => !h.has(m.path))), uniqueCount(items.filter((m) => h.has(m.path)))];
  }, [items, prefs.hidden]);
  const [info, setInfo] = useState<Model | null>(null);
  const closeInfo = useCallback(() => setInfo(null), []);
  const slice = (m: Model) => api.sendToSlicer(undefined, m.path).then((r) => notify(sentText(r, t)), (e) => notify(String(e), true));
  const sure = useSure();
  const remove = async (m: Model) => {
    const others = copiesOf(m).length - 1;
    if (!(await sure(t.exDelete, m.path, others ? `${t.exDeleteNote} ${fmt(t.exDeleteCopies, { n: fmtInt(others) })}` : t.exDeleteNote))) return;
    try {
      const rest = await deleteFile(m);
      if (last.sel === m.path) setSel(rest?.path ?? null);
      notify(fmt(t.exDeleted, { d: m.name }));
    } catch (e) {
      notify(String(e), true);
    }
  };
  const filtered = q.text || q.types.length || q.days || q.size[0] || q.size[1] || q.folder;
  const shutOut = (dir: string) => {
    toggleIn("exclude", dir);
    if (q.folder && under(q.folder, dir)) set({ folder: null });
    void rescan();
    notify(fmt(t.exExcluded, { d: lastDir(dir) }));
  };
  const go = (l: Query["list"]) => {
    setPage("list");
    set({ list: l, folder: null });
  };
  const settings = page === "settings";

  return (
    <div className="absolute inset-0 z-10 flex bg-bg">
      {/* sol: listeler ve klasörler */}
      <nav className="flex w-[220px] shrink-0 flex-col border-r border-line bg-panel p-2">
        <NavItem icon={Compass} label={t.exAll} count={prefs.on ? shownAll : undefined} on={!settings && q.list === "all"} onClick={() => go("all")} />
        <NavItem icon={Star} label={t.exFavorites} on={!settings && q.list === "favorites"} onClick={() => go("favorites")} />
        <NavItem icon={Clock} label={t.exOpenedList} on={!settings && q.list === "opened"} onClick={() => go("opened")} />
        {hiddenHere > 0 && <NavItem icon={EyeOff} label={t.exHidden} count={hiddenHere} on={!settings && q.list === "hidden"} onClick={() => go("hidden")} />}
        <div className="mb-1 mt-3 px-2 text-[11px] font-semibold uppercase tracking-wider text-muted">{t.exFolders}</div>
        <div className="min-h-0 flex-1 overflow-y-auto">
          {folders.map((f) => (
            <Branch
              key={f.path}
              f={f}
              depth={0}
              folder={q.folder}
              setFolder={(folder) => {
                setPage("list");
                set({ folder });
              }}
              menu={(dir, x, y) => setMenu({ dir, x, y })}
            />
          ))}
        </div>
        <div className="mt-1 border-t border-line pt-1">
          <NavItem icon={Settings} label={t.exSettings} on={settings} onClick={() => setPage(settings ? "list" : "settings")} />
        </div>
      </nav>

      {settings ? (
        <ExploreSettings />
      ) : !prefs.on ? (
        <div className="grid flex-1 place-items-center p-6">
          <div className="max-w-[440px] text-center">
            <div className="brand-gradient mx-auto grid h-16 w-16 place-items-center rounded-lg">
              <Compass size={30} className="text-white" />
            </div>
            <div className="mt-4 text-lg font-semibold">{t.exOffTitle}</div>
            <p className="mt-1.5 leading-relaxed text-muted">{t.exModeDesc}</p>
            <p className="mt-1.5 text-[12px] text-muted">{t.exPrivacy}</p>
            <div className="mt-4 flex justify-center gap-2">
              <Button primary icon={Search} onClick={() => turn(true).catch((e) => notify(String(e), true))}>
                {t.exTurnOn}
              </Button>
              <Button icon={Settings} onClick={() => setPage("settings")}>
                {t.exSettings}
              </Button>
            </div>
          </div>
        </div>
      ) : (
        <>
          <section className="flex min-w-0 flex-1 flex-col">
            <div className="flex flex-wrap items-center gap-2 px-3 pt-3">
              <div className="relative min-w-[180px] flex-1">
                <Search size={15} className="absolute left-2.5 top-2 text-muted" />
                <input autoFocus value={q.text} onChange={(e) => set({ text: e.target.value })} onKeyDown={(e) => e.key === "ArrowDown" && document.querySelector<HTMLElement>("[data-explore]")?.focus()} placeholder={t.exSearch} aria-label={t.exSearch} className="h-8 w-full rounded-lg border border-line bg-panel2 pl-8 pr-7 outline-none focus:border-accent" />
                {q.text && (
                  <button type="button" aria-label={t.exReset} onClick={() => set({ text: "" })} className="absolute right-2 top-2 text-muted hover:text-fg">
                    <X size={15} />
                  </button>
                )}
              </div>
              <select aria-label={t.exSort} title={t.exSort} value={q.sort} onChange={(e) => set({ sort: e.target.value as SortKey, desc: e.target.value !== "name" })} className={`${SELECT} h-8`}>
                {SORTS.map((k) => (
                  <option key={k} value={k}>
                    {sortName(k, t)}
                  </option>
                ))}
              </select>
              <IconButton icon={q.desc ? ArrowDownWideNarrow : ArrowUpNarrowWide} label={q.desc ? t.exDesc : t.exAsc} onClick={() => set({ desc: !q.desc })} />
              <IconButton icon={LayoutGrid} label={t.exGrid} active={prefs.view === "grid"} onClick={() => setPrefs({ view: "grid" })} />
              <IconButton icon={List} label={t.exList} active={prefs.view === "list"} onClick={() => setPrefs({ view: "list" })} />
              <IconButton icon={RefreshCw} label={t.exRescan} disabled={running} onClick={() => rescan().catch((e) => notify(String(e), true))} />
            </div>
            <div className="flex flex-wrap items-center gap-1.5 px-3 pt-2">
              {TYPES.filter((x) => types[x] || q.types.includes(x)).map((x) => {
                const on = q.types.includes(x);
                return (
                  <button key={x} type="button" aria-pressed={on} onClick={() => set({ types: on ? q.types.filter((y) => y !== x) : [...q.types, x] })} className={`h-7 rounded-md border px-2 text-[12px] font-semibold uppercase ${on ? "border-accent bg-accent/15 text-accent" : "border-line bg-panel text-muted hover:text-fg"}`}>
                    {x} <span className="font-normal">{fmtInt(types[x] ?? 0)}</span>
                  </button>
                );
              })}
              <div className="ml-auto flex items-center gap-1.5">
                <select aria-label={t.exWhen} title={t.exWhen} value={q.when} onChange={(e) => set({ when: e.target.value as When })} className={SELECT}>
                  {(["modified", "created", "accessed"] as When[]).map((k) => (
                    <option key={k} value={k}>
                      {sortName(k, t)}
                    </option>
                  ))}
                </select>
                <select aria-label={t.exPeriod} title={t.exPeriod} value={q.days} onChange={(e) => set({ days: +e.target.value })} className={SELECT}>
                  {([[0, t.exAnyTime], [1, t.exDay], [7, t.exWeek], [30, t.exMonth], [365, t.exYear]] as const).map(([v, n]) => (
                    <option key={v} value={v}>
                      {n}
                    </option>
                  ))}
                </select>
                <select aria-label={t.exSize} title={t.exSize} value={SIZES.findIndex((x) => x[0] === q.size[0] && x[1] === q.size[1])} onChange={(e) => set({ size: SIZES[+e.target.value] })} className={SELECT}>
                  {[t.exAnySize, "< 1 MB", "1–20 MB", "20–100 MB", "> 100 MB"].map((n, i) => (
                    <option key={n} value={i}>
                      {n}
                    </option>
                  ))}
                </select>
              </div>
            </div>
            <div className="flex h-8 shrink-0 items-center gap-2 px-3 text-[12px] text-muted">
              <span className="truncate">
                {fmt(t.exCount, { n: fmtInt(list.length), s: fmtBytes(total) })}
                {merged > 0 && ` · ${fmt(t.exMerged, { n: fmtInt(merged) })}`}
                {q.folder && ` · ${lastDir(q.folder)}`}
              </span>
              {filtered && (
                <button type="button" onClick={() => setQ({ ...QUERY, sort: q.sort, desc: q.desc, list: q.list })} className="text-accent hover:underline">
                  {t.exReset}
                </button>
              )}
              {running && (
                <span className="ml-auto flex items-center gap-2 whitespace-nowrap">
                  <Spinner size={13} />
                  {s.compare[1] ? fmt(t.exComparing, { n: fmtInt(s.compare[0]), m: fmtInt(s.compare[1]) }) : fmt(t.exScanning, { n: fmtInt(s.dirs) })}
                  <button type="button" onClick={() => void api.exploreStop()} className="text-accent hover:underline">
                    {t.stop}
                  </button>
                </span>
              )}
            </div>
            {list.length ? (
              <Results list={list} grid={prefs.view === "grid"} sort={q.sort} sel={chosen ? groupOf(chosen) : null} setSel={setSel} remove={remove} open={(m) => open(m.path)} menu={(m, x, y) => setMenu({ m, x, y })} top={JSON.stringify([q, prefs.view])} />
            ) : (
              <div className="grid flex-1 place-items-center text-muted">{running || !s.ready ? <Spinner /> : t.exNone}</div>
            )}
          </section>
          {chosen && <Details m={chosen} sort={q.sort} remove={remove} open={open} add={add} notify={notify} />}
        </>
      )}

      {info && <InfoDialog m={info} close={closeInfo} notify={notify} />}
      {menu && (
        <Popover x={menu.x} y={menu.y} onClose={() => setMenu(null)} className="min-w-[210px]">
          <div onClick={() => setMenu(null)}>
            {menu.m && (
              <>
                <MenuItem icon={FolderOpen} label={t.open} onClick={() => open(menu.m!.path)} />
                <MenuItem icon={Printer} label={t.openInSlicer} onClick={() => void slice(menu.m!)} />
                {add && <MenuItem icon={Plus} label={t.exAddPlate} onClick={() => add(menu.m!.path)} />}
                <MenuItem icon={Star} label={copiesOf(menu.m).some((c) => prefs.favorites.includes(c.path)) ? t.exUnstar : t.exStar} onClick={() => toggleIn("favorites", copiesOf(menu.m!).map((c) => c.path))} />
                <MenuItem icon={FolderIcon} label={t.exReveal} onClick={() => api.exploreReveal(menu.m!.path).catch((e) => notify(String(e), true))} />
                <MenuItem icon={Copy} label={t.copyPath} onClick={() => navigator.clipboard.writeText(menu.m!.path).then(() => notify(t.copied))} />
                <MenuItem icon={prefs.hidden.includes(menu.m.path) ? Eye : EyeOff} label={prefs.hidden.includes(menu.m.path) ? t.exShow : t.exHide} onClick={() => toggleIn("hidden", copiesOf(menu.m!).map((c) => c.path))} />
                <MenuItem icon={Info} label={t.exInfo} onClick={() => setInfo(menu.m!)} />
                <MenuItem icon={Trash2} label={`${t.exDelete}…`} onClick={() => void remove(menu.m!)} />
              </>
            )}
            <MenuItem icon={FolderMinus} label={t.exExcludeThis} onClick={() => shutOut(menu.m?.dir ?? menu.dir!)} />
          </div>
        </Popover>
      )}
    </div>
  );
}
