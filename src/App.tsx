import { setLocale, fmtNum, fmtInt } from "./lib/format";
import { PLATE_EVENT, plateOf, savedPlate } from "./components/PlatePanel";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { open as openDialog, save as saveDialog } from "@tauri-apps/plugin-dialog";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { FolderOpen, Save, Eye, PenTool, Sun, Moon, Info, X, Upload, Languages, Settings, Download, Sparkles, Copy, Compass } from "lucide-react";
import { Viewport, type ViewportHandle } from "./components/Viewport";
import { ViewCube } from "./components/ViewCube";
import { Waiting } from "./components/Waiting";
import { ViewToolbar } from "./components/ViewToolbar";
import { LayerSlider } from "./components/LayerSlider";
import { ObjectList } from "./components/ObjectList";
import { PreviewBar, type Shown } from "./components/PreviewBar";
import { dumpMemos, endMemo, loadMemos, remember, resume, toolOf } from "./lib/memo";
import { editable, layerName, LayerList } from "./components/LayerList";
import { InfoPanel } from "./components/InfoPanel";
import { ContextMenu, type ContextTarget } from "./components/ContextMenu";
import { canEditPart, choosePart, dumpParts, endResume, forgetPart, loadParts, partAt, rememberPart, resumePart } from "./components/PartTools";
import { OptionsPanel } from "./components/OptionsPanel";
import { Ribbon } from "./components/Ribbon";
import { SaveDialog, type SaveKind } from "./components/SaveDialog";
import { UpdateDialog } from "./components/UpdateDialog";
import { useAskDelete } from "./components/AskDelete";
import { AskSave, type AskAnswer } from "./components/AskSave";
import { About } from "./components/About";
import { SettingsDialog } from "./components/SettingsDialog";
import { SlicerButton } from "./components/SlicerButton";
import { Explore, showQuery } from "./components/Explore";
import { noteOpened } from "./lib/explore";
import { Assistant } from "./components/Assistant";
import { useLatest } from "./components/controls";
import type { Host } from "./lib/assistant";
import { Button, Divider, IconButton, Logo } from "./components/ui";
import { dictionaries, fmt, I18nContext, initialLang, saveLang, type Lang } from "./lib/i18n";
import * as api from "./lib/api";
import { setErrorLang } from "./lib/errors";
import { pending } from "./lib/pending";
import { autoCheck, checkOnStart } from "./lib/update";
import type { Hit, SceneOptions, ViewName } from "./lib/scene";
import { PALETTE, toolById, toolByKey, type Tool } from "./lib/tools";

type Mode = "explore" | "viewer" | "editor";

/** Sahnenin seçim ve sürükleme için ihtiyaç duyduğu paylar */
const sceneObjects = (o: api.ObjectInfo[]) => o.map(({ stats: s }) => ({ faces: s.faces, vertices: s.vertices, min: s.aabb.min, max: s.aabb.max }));

const READ_EXTS = ["3bc", "stl", "obj", "ply", "off", "3mf", "step", "stp", "xyz", "pts", "asc", "pcd"];

/** Hemen uygulananlar: tablaya yerleşim, fırça ve sonucu zaten modelin üstünde görünen araçlar. Kalanı önce önizlenir */
const DIRECT = ["move", "rotate", "place", "center", "dropToPlate", "layFlatFace", "layDir", "arrange", "duplicate", "removeObject", "splitObject", "mergeObjects", "paint", "sculpt", "clay", "fillRegion", "fillShell", "deform", "support"];
const showsFirst = (op: api.EditOp) => !DIRECT.includes(op.op) && !(op.op === "addShape" && (op.mode ?? "new") === "new");

export default function App() {
  const [lang, setLang] = useState<Lang>(initialLang);
  const t = dictionaries[lang];
  // alt bileşenler çizilmeden: sayılar ve arka uç hataları aynı dilde
  setLocale(lang);
  setErrorLang(lang);
  const [dark, setDark] = useState(() => localStorage.getItem("theme") !== "light");
  const [mode, setMode] = useState<Mode>("viewer");
  const modeRef = useRef(mode);
  modeRef.current = mode;
  const [file, setFile] = useState<api.OpenResult | null>(null);
  const [stats, setStats] = useState<api.MeshStats | null>(null);
  /** tabladaki modeller ve seçili olan (null: hepsi) */
  const [objects, setObjects] = useState<api.ObjectInfo[]>([]);
  const [selected, setSelected] = useState<number | null>(null);
  const [busy, setBusy] = useState<string | null>(null);
  const [toast, setToast] = useState<{ text: string; bad?: boolean } | null>(null);
  const [layers, setLayers] = useState<api.LayerInfo[]>([]);
  const [saveOpen, setSaveOpen] = useState(false);
  const [settingsOpen, setSettingsOpen] = useState(false);
  const [dragOver, setDragOver] = useState(false);
  const [showInfo, setShowInfo] = useState(true);
  const [version, setVersion] = useState("");
  /** daha yeni yayının etiketi */
  const [update, setUpdate] = useState<string | null>(null);
  const [canUpdate, setCanUpdate] = useState(false);
  /** güncelleme penceresi açık: yeni sürümün etiketi */
  const [updating, setUpdating] = useState<string | null>(null);
  const [sceneOpts, setSceneOpts] = useState<SceneOptions>({ wireframe: false, smooth: true, plate: true, axes: false, dark, openEdges: true });
  const [slicing, setSlicing] = useState(false);
  const [hist, setHist] = useState({ canUndo: false, canRedo: false });
  const [dirty, setDirty] = useState(false);
  const [tool, setTool] = useState<string | null>(null);
  const [colors, setColors] = useState<[string, string]>([PALETTE[3], PALETTE[0]]);
  /** sağ tık menüsünden it/çek ya da delik: başlangıç yüzü */
  const [toolHit, setToolHit] = useState<Hit | null>(null);
  const [cutAt, setCutAt] = useState<api.Vec3 | null>(null);
  const [menu, setMenu] = useState<ContextTarget | null>(null);
  const vp = useRef<ViewportHandle>(null);
  const view = useCallback(() => {
    const v = vp.current?.view() ?? null;
    if (v) v.loadCentres ??= api.centreList;
    return v;
  }, []);
  const { sure, provide } = useAskDelete();
  const [about, setAbout] = useState(false);
  const closeAbout = useCallback(() => setAbout(false), []);
  /** ekranda gizlenen modeller (sıraları); belge değişmez */
  const [hidden, setHidden] = useState<number[]>([]);
  const hiddenNow = useRef({ list: [] as number[], objects: [] as api.ObjectInfo[] });
  /** Yeni model listesinde aynı modeller gizli kalır; `setObjects`ten önce çağrılır */
  const keepHidden = useCallback(
    (next: api.ObjectInfo[]) => {
      const { list, objects: old } = hiddenNow.current;
      const key = (o: api.ObjectInfo) => JSON.stringify([o.name, o.stats.faces, o.stats.aabb]);
      const gone = new Set(list.map((i) => old[i] && key(old[i])));
      const now = old.length === next.length ? list : next.flatMap((o, i) => (gone.has(key(o)) ? [i] : []));
      hiddenNow.current = { list: now, objects: next };
      setHidden(now);
      view()?.setHidden(now, false);
    },
    [view]
  );
  const hide = useCallback(
    (i: number, on: boolean) => {
      const now = hiddenNow.current.list.filter((x) => x !== i).concat(on ? [i] : []);
      hiddenNow.current.list = now;
      setHidden(now);
      view()?.setHidden(now);
    },
    [view]
  );
  const toastTimer = useRef<number>(0);

  const notify = useCallback((text: string, bad = false) => {
    window.clearTimeout(toastTimer.current);
    setToast({ text, bad });
    toastTimer.current = window.setTimeout(() => setToast(null), bad ? 7000 : 2600);
  }, []);

  useEffect(() => void api.uiReady().catch(() => {}), []);

  useEffect(() => {
    document.documentElement.className = dark ? "dark" : "light";
    localStorage.setItem("theme", dark ? "dark" : "light");
    api.setTheme(!dark).catch(() => {});
    setSceneOpts((o) => ({ ...o, dark }));
  }, [dark]);

  useEffect(() => {
    document.documentElement.lang = lang;
    api.setLanguage(lang).catch(() => {});
  }, [lang]);

  // kaydedilmemiş değişiklik sorusu. window.confirm kullanma: dialog eklentisi onu Promise döndüren sürümle
  // değiştirir, `!confirm(...)` hep yanlış olur ve soru beklenmeden geçilir
  const dirtyRef = useRef(dirty);
  dirtyRef.current = dirty;
  const [ask, setAsk] = useState<{ pattern?: boolean; answer: (a: AskAnswer) => void } | null>(null);
  const asking = useRef(false);

  /** sonucu gösterilen, uygulanmamış işlem; `waiting` onu uygular (true) ya da bırakır (false) */
  const [shown, setShown] = useState<Shown | null>(null);
  const waiting = useRef<((ok: boolean) => void) | null>(null);
  const lastRun = useRef<Promise<boolean>>(Promise.resolve(true));
  const straight = useRef(false);
  const previews = useRef<{ n: number; chain: Promise<unknown> }>({ n: 0, chain: Promise.resolve() });
  const dropPreview = useCallback(() => {
    previews.current.n++;
    if (!waiting.current) return;
    waiting.current(false);
    view()?.setRelief(null);
    api.dropPreview().catch(() => {});
  }, [view]);
  /** açık kayıt penceresinin sonucu: kaydedildi mi */
  /** Önizlemesi duran desen modele işlensin mi? false: vazgeçildi */
  const settle = useCallback(async () => {
    if (!pending.apply && !waiting.current) return true;
    const a = await new Promise<AskAnswer>((answer) => setAsk({ pattern: true, answer }));
    setAsk(null);
    if (a === "cancel") return false;
    if (a === "discard") {
      dropPreview();
      return true;
    }
    if (waiting.current) {
      waiting.current(true);
      return lastRun.current;
    }
    // soru zaten soruldu: ikinci kez önizleme gösterme
    straight.current = true;
    try {
      return !pending.apply || (await pending.apply());
    } finally {
      straight.current = false;
    }
  }, [dropPreview]);
  const openSave = useCallback(async () => {
    if (await settle()) setSaveOpen(true);
  }, [settle]);
  const saveDone = useRef<((ok: boolean) => void) | null>(null);
  const endSave = useCallback((ok: boolean) => {
    saveDone.current?.(ok);
    saveDone.current = null;
  }, []);
  /** Açık model bırakılabilir mi; değişiklik varsa sorar, "Kaydet" denirse kayıt bitene kadar bekler */
  const mayLeave = useCallback(async (): Promise<boolean> => {
    if (!dirtyRef.current) return true;
    if (asking.current) return false;
    asking.current = true;
    try {
      const a = await new Promise<AskAnswer>((answer) => setAsk({ answer }));
      setAsk(null);
      if (a !== "save") return a === "discard";
      if (!(await settle())) return false;
      return await new Promise<boolean>((done) => {
        saveDone.current = done;
        setSaveOpen(true);
      });
    } finally {
      asking.current = false;
    }
  }, [settle]);

  /** kendini yenileyemeyen kopyada (taşınabilir, .deb) yayın sayfası açılır */
  const showUpdate = (tag: string) => {
    if (!canUpdate) return void api.openRelease(tag).catch((e) => notify(String(e), true));
    setSettingsOpen(false);
    setUpdating(tag);
  };

  // durdurulabilir işler (açma, ekleme, düzenleme): Esc hepsini durdurur
  const jobs = useRef(0);
  const [stoppable, setStoppable] = useState(false);
  /** ekranda dosyanın kaba hali var, tam model geliyor */
  const [rough, setRough] = useState(false);
  const job = useCallback(async <R,>(p: Promise<R>): Promise<R> => {
    jobs.current++;
    setStoppable(true);
    try {
      return await p;
    } finally {
      if (--jobs.current === 0) setStoppable(false);
    }
  }, []);
  /** son işlemin sonucu: asistana metin olarak döner */
  const outcome = useRef<{ error?: string; note?: string }>({});
  const fail = useCallback(
    (e: unknown) => {
      if (e === api.CANCELLED) return notify(t.stopped);
      outcome.current.error = String(e);
      notify(String(e), true);
    },
    [notify, t]
  );
  useEffect(() => {
    // diğer Esc kısayollarından önce: çalışan iş varken araç ve seçim kapanmaz
    const onEsc = (e: KeyboardEvent) => {
      if (e.key !== "Escape" || !jobs.current) return;
      e.preventDefault();
      e.stopImmediatePropagation();
      api.cancelWork().catch(() => {});
    };
    window.addEventListener("keydown", onEsc, true);
    return () => window.removeEventListener("keydown", onEsc, true);
  }, []);

  const load = useCallback(
    async (path: string): Promise<boolean> => {
      if (!READ_EXTS.includes(api.extOf(path))) {
        notify(t.unsupportedFile, true);
        return false;
      }
      if (!(await mayLeave())) return false;
      dropPreview();
      // Keşfet'ten açılan dosya hemen görünsün; açılamazsa listeye dönülür
      const from = modeRef.current;
      if (from === "explore") setMode("viewer");
      setBusy(t.loading);
      // büyük dosyada tam model okunurken kaba hali görünür; araçlar tam model gelince açılır
      let look: "wait" | "shown" | "over" = "wait";
      api
        .quickLook(path)
        .then((b) => {
          if (!b || look !== "wait") return;
          look = "shown";
          setTool(null);
          vp.current?.view()?.setHidden([], false);
          vp.current?.view()?.setObjects([], null);
          vp.current?.view()?.setMesh(b);
          setRough(true);
          setBusy(t.waitFull);
        })
        .catch(() => {});
      try {
        const r = await job(api.openFile(path));
        const ui = (r.ui ?? {}) as { ops?: unknown; parts?: unknown };
        loadMemos(ui.ops);
        loadParts(ui.parts);
        setEditing(null);
        setDirty(false);
        setTool(null);
        setHist({ canUndo: false, canRedo: false });
        const buf = await api.meshBuffers();
        const had = (look as string) === "shown";
        look = "over";
        hiddenNow.current.list = [];
        keepHidden(r.objects);
        vp.current?.view()?.setObjects(sceneObjects(r.objects), null);
        // kaba görünümde seçilen bakış korunur
        vp.current?.view()?.setMesh(buf, !had);
        setObjects(r.objects);
        setLayers(r.layers);
        setSelected(null);
        setFile(r);
        noteOpened(path);
        if (r.project) setMode("editor");
        setStats(r.stats);
        // nokta bulutuyla ilk yapılacak iş katıya çevirmek
        if (api.isCloud(r.stats)) {
          setMode("editor");
          setTool("reconstruct");
        }
        getCurrentWindow().setTitle(`${r.name} — Karva Studio`).catch(() => {});
        return true;
      } catch (e) {
        const had = (look as string) === "shown";
        look = "over";
        if (from === "explore") setMode("explore");
        fail(e);
        // açılamadı: kaba görünüm kalkar, önceki model geri gelir
        if (had) {
          const v = vp.current?.view();
          if (live.current.stats) {
            const buf = await api.meshBuffers().catch(() => null);
            v?.setHidden(hiddenNow.current.list, false);
            v?.setObjects(sceneObjects(live.current.objects), live.current.selected);
            if (buf) v?.setMesh(buf);
          } else v?.clear();
        }
        return false;
      } finally {
        look = "over";
        setRough(false);
        setBusy(null);
      }
    },
    [notify, fail, job, t, mayLeave, dropPreview]
  );
  // bir kez kurulan dinleyiciler (bırakma, open-file, pencere kapatma) güncel durumu görsün
  const loadRef = useRef(load);
  loadRef.current = load;

  const dropRef = useRef<(paths: string[]) => void>(() => {});

  // açılış: komut satırından gelen dosya (Gezgin/Finder "Birlikte aç")
  useEffect(() => {
    api
      .launchInfo()
      .then((info) => {
        setVersion(info.version);
        setCanUpdate(info.canUpdate);
        if (info.file) loadRef.current(info.file);
        // çevrimdışıyken ya da yayın yokken sessiz kalır
        if (autoCheck()) checkOnStart(info.version).then((r) => r.kind === "new" && setUpdate(r.tag)).catch(() => {});
      })
      .catch(() => {});
    const un1 = listen<string>("open-file", (e) => loadRef.current(e.payload));
    const un2 = getCurrentWebview().onDragDropEvent((e) => {
      const p = e.payload;
      if (p.type === "enter" || p.type === "over") setDragOver(true);
      else if (p.type === "leave") setDragOver(false);
      else if (p.type === "drop") {
        setDragOver(false);
        dropRef.current(p.paths);
      }
    });
    const un3 = getCurrentWindow().onCloseRequested(async (e) => {
      if (!(await mayLeave())) e.preventDefault();
    });
    return () => {
      un1.then((f) => f());
      un2.then((f) => f());
      un3.then((f) => f());
    };
  }, [mayLeave]);

  const pickFile = useCallback(async () => {
    const p = await openDialog({ multiple: false, filters: [{ name: "3D", extensions: READ_EXTS }] });
    if (typeof p === "string") await load(p);
  }, [load]);

  const doSave = useCallback(
    async (fmt: SaveKind, opts: api.SaveOptions, over = false): Promise<boolean> => {
      if (!file) return false;
      setSaveOpen(false);
      if (fmt === "3bc") {
        const path = over ? file.path : await saveDialog({ defaultPath: `${api.stripExt(file.path)}.3bc`, filters: [{ name: "Karva Studio", extensions: ["3bc"] }] });
        if (!path) return false;
        setBusy(t.saving);
        try {
          const saved = await api.saveProject(path, { ops: dumpMemos(), parts: dumpParts() });
          setDirty(false);
          setFile({ ...file, path: saved, name: api.baseName(saved), project: true });
          notify(`${t.saved}: ${api.baseName(saved)}`);
          return true;
        } catch (e) {
          notify(String(e), true);
          return false;
        } finally {
          setBusy(null);
        }
      }
      const ext = fmt;
      const def = `${api.stripExt(file.path)}.${ext}`;
      const path = await saveDialog({ defaultPath: def, filters: [{ name: ext.toUpperCase(), extensions: [ext] }] });
      if (!path) return false;
      setBusy(t.saving);
      try {
        const saved = await api.saveFile(path, fmt, opts);
        // projede dışa aktarma, projenin kendisini kaydetmez
        if (!file.project) setDirty(false);
        notify(`${t.saved}: ${api.baseName(saved)}`);
        return true;
      } catch (e) {
        notify(String(e), true);
        return false;
      } finally {
        setBusy(null);
      }
    },
    [file, notify, t]
  );

  const snapshot = useCallback(async () => {
    const v = vp.current?.view();
    if (!v || !file) return;
    const path = await saveDialog({ defaultPath: `${api.stripExt(file.path)}.png`, filters: [{ name: "PNG", extensions: ["png"] }] });
    if (!path) return;
    try {
      await api.invoke("save_png", { path, dataUrl: v.snapshot() });
      notify(`${t.saved}: ${api.baseName(path)}`);
    } catch (e) {
      notify(String(e), true);
    }
  }, [file, notify, t]);

  const closeModel = useCallback(async () => {
    if (!(await mayLeave())) return;
    dropPreview();
    await api.closeFile();
    setDirty(false);
    setHist({ canUndo: false, canRedo: false });
    vp.current?.view()?.clear();
    setFile(null);
    setStats(null);
    setObjects([]);
    setLayers([]);
    setSelected(null);
    setMode("viewer");
    setTool(null);
    getCurrentWindow().setTitle("Karva Studio").catch(() => {});
  }, [mayLeave, dropPreview]);

  // düzenleme sonucu: ağ yeniden yüklenir, kamera yerinde kalır
  const applyResult = useCallback(async (r: api.EditResult, refit = false) => {
    dropPreview();
    const buf = await api.meshBuffers();
    keepHidden(r.objects);
    vp.current?.view()?.setObjects(sceneObjects(r.objects), r.selected);
    vp.current?.view()?.setMesh(buf, refit);
    setObjects(r.objects);
    setLayers(r.layers);
    setSelected(r.selected);
    setStats(r.stats);
    setHist({ canUndo: r.canUndo, canRedo: r.canRedo });
    setDirty(r.dirty);
  }, [dropPreview, keepHidden]);

  /** yeniden açılan parçanın katmanı ve aracı; bitene kadar katman gizlidir */
  const [editing, setEditing] = useState<{ id: number; tool: string } | null>(null);
  const editingRef = useRef(editing);
  editingRef.current = editing;
  /** Parça düzenlemesinden vazgeçer: katman eski haliyle geri gelir */
  const dropEdit = useCallback(async () => {
    if (!editingRef.current) return;
    editingRef.current = null;
    setEditing(null);
    endResume();
    endMemo();
    await applyResult(await api.releaseLayer());
  }, [applyResult]);

  const reportText = useCallback(
    (op: api.EditOp, rep: api.EditResult["report"], faces: number): string => {
      if (rep.thin) return fmt(t.repThin, { a: fmtNum(100 * rep.thin[0], 1), b: fmtNum(100 * rep.thin[1], 1) }) + (rep.rebuilt ? `. ${fmt(t.repRebuilt, { d: fmtNum(rep.rebuilt, 2) })}` : "");
      if (rep.rebuilt) return fmt(t.repRebuilt, { d: fmtNum(rep.rebuilt, 2) });
      if (rep.repair) {
        const x = rep.repair;
        // yalnız yapılanlar yazılır; açık kalan kenar başta, dar kutuda kesilmesin
        const done: [string, number | undefined][] = [
          [t.repLeftOpen, x.leftOpen],
          [t.repEnds, x.closedEnds],
          [t.repWelded, x.welded],
          [t.repRemovedFaces, x.removedFaces],
          [t.repFlipped, x.flipped],
          [t.repHoles, x.holes],
          [t.repRemoved, x.removedShells],
          [t.repUntangled, x.untangled],
        ];
        return done.filter(([, n]) => n).map(([s, n]) => fmt(s, { n: n! })).join(", ") || t.repNothing;
      }
      const n = rep.count ?? 0;
      if (op.op === "fillHoles") return fmt(t.repHoles, { n });
      if (op.op === "fixNormals") return fmt(t.repFlipped, { n });
      if (op.op === "removeSmallShells") return fmt(t.repShells, { n });
      if (op.op === "splitObject") return fmt(t.repSplit, { n });
      if (op.op === "support") return n ? fmt(t.repSupport, { n }) : "";
      if (op.op === "boolean" && n) return fmt(t.repUnion, { n: n + 1 });
      if (op.op === "hollow") return fmt(t.repHollow, { n });
      if (rep.plate) {
        const { parts, joints, bare } = rep.plate;
        return [fmt(t.repPlate, { n: parts }), joints && fmt(t.repJoints, { n: joints }), bare && op.op === "splitPlate" && op.connectors && fmt(t.repBare, { n: bare })].filter(Boolean).join(", ");
      }
      if (rep.mended) return { mirror: t.mendByMirror, planes: t.mendByPlanes, around: t.mendByAround, draw: t.mendByDraw }[rep.mended];
      if (op.op === "region" && op.action.kind === "heal") return fmt(t.repHeal, { n });
      if (op.op === "reconstruct") return fmt(t.scanDone, { n: fmtInt(faces) });
      if (op.op === "closeHole") return fmt(t.repHoles, { n: 1 + (op.more?.length ?? 0) });
      if (!rep.faces) return "";
      return fmt(t.repFaces, { a: fmtInt(rep.faces[0]), b: fmtInt(rep.faces[1]) }) + (rep.detail ? `. ${fmt(t.repDetail, { d: fmtNum(rep.detail, 2) })}` : "");
    },
    [t]
  );

  const statsRef = useRef(stats);
  statsRef.current = stats;
  const runNow = useCallback(
    async (op: api.EditOp, drag: boolean, target: number | null, /** asistan: her işlemi önizle (true) ya da hiç sorma (false) */ first?: boolean): Promise<boolean> => {
      const cur = editingRef.current;
      const edit = cur && (op.op === "addShape" || toolOf(op) === cur.tool) ? cur : null;
      dropPreview();
      if (first ?? (!drag && !straight.current && showsFirst(op))) {
        try {
          if (!edit) await dropEdit();
        } catch (e) {
          fail(e);
          return false;
        }
        const p = previews.current;
        const n = ++p.n;
        const text = op.op !== "region" || op.action.kind !== "heal";
        if (text) setBusy(t.working);
        // istekler sırayla: yalnız son istenen gösterilir
        const work = p.chain.then(async () => {
          if (n !== p.n) return null;
          const r = await job(api.previewEdit(op, target));
          const buf = await api.meshBuffers(true);
          return n === p.n ? { r, buf } : null;
        });
        p.chain = work.catch(() => {});
        let got: Awaited<typeof work>;
        try {
          got = await work;
        } catch (e) {
          fail(e);
          return false;
        } finally {
          if (text) setBusy(null);
        }
        if (!got || n !== p.n) return false;
        view()?.setRelief(got.buf, got.r.parts);
        setShown({ faces: [statsRef.current?.faces ?? 0, got.r.stats.faces], report: reportText(op, got.r.report, got.r.stats.faces), before: false, close: first === undefined ? api.withRim(op, got.r) : undefined });
        const ok = await new Promise<boolean>((done) => (waiting.current = done));
        waiting.current = null;
        setShown(null);
        if (!ok) return false;
        view()?.showRelief(true);
      }
      // fırça ve seçimde yükleme perdesi göstermeden çalış
      const quiet = drag || ["paint", "sculpt", "clay", "pushPull", "drill", "resizeRound", "setDistance", "fillShell", "fillRegion", "layFlatFace", "layDir", "region", "closeHole"].includes(op.op) || (op.op === "addShape" && (op.mode ?? "new") === "new");
      if (!quiet) setBusy(t.working);
      try {
        if (!edit) await dropEdit();
        const r = await job(edit ? api.editLayer(edit.id, op) : api.editMesh(op, target));
        if (edit) {
          editingRef.current = null;
          setEditing(null);
          endResume();
          endMemo();
          setTool(null);
        }
        const layer = edit?.id ?? r.layers[r.layers.length - 1]?.id;
        if (layer !== undefined) {
          remember(layer, op);
          if (op.op === "addShape") rememberPart(layer);
          else forgetPart(layer);
        }
        // boyutu çok değiştiren işlemlerde kamera yeniden sığdırılır
        await applyResult(r, !drag && ["cut", "splitPlate", "scale", "autoOrient", "keepShell", "removeShell", "duplicate", "arrange", "reconstruct"].includes(op.op));
        const text = reportText(op, r.report, r.stats.faces);
        outcome.current.note = text;
        if (text) notify(text);
        return true;
      } catch (e) {
        view()?.setRelief(null);
        fail(e);
        return false;
      } finally {
        if (!quiet) setBusy(null);
      }
    },
    [applyResult, notify, fail, job, t, dropEdit, dropPreview, reportText, view]
  );
  /** İşlemi önce önizler; "Uygula" denince modele işler. Dönen: uygulandı mı */
  const run = useCallback(
    (op: api.EditOp, drag = false, target = selected) => {
      const p = runNow(op, drag, target);
      lastRun.current = p;
      return p;
    },
    [runNow, selected]
  );
  // araç, seçim ya da görünüm değişince önizleme bırakılır
  useEffect(() => {
    if (waiting.current) dropPreview();
  }, [tool, selected, mode, dropPreview]);
  // Enter uygular, Esc vazgeçer; odaktaki düğme ya da araç kısayolu araya girmesin
  useEffect(() => {
    if (!shown || ask) return;
    const key = (e: KeyboardEvent) => {
      if (e.key !== "Enter" && e.key !== "Escape") return;
      // değer yazılıyor: Enter önizlemeyi değil değeri işler
      if (e.target instanceof HTMLElement && e.target.matches("[data-typing]")) return;
      e.preventDefault();
      e.stopImmediatePropagation();
      if (e.key === "Enter") waiting.current?.(true);
      else dropPreview();
    };
    window.addEventListener("keydown", key, true);
    return () => window.removeEventListener("keydown", key, true);
  }, [shown, ask, dropPreview]);

  /** Eklenmiş yazı ya da şekli kendi okları ve ayarlarıyla yeniden açar */
  const editPart = useCallback(
    async (id: number) => {
      if (editingRef.current) return;
      const l = layers.find((x) => x.id === id);
      if (!l || !editable(l)) return notify(t.layerNoEdit, true);
      const part = canEditPart(id);
      dropPreview();
      setBusy(t.working);
      try {
        await applyResult(await job(api.holdLayer(id, !part)));
        const tool = (part ? resumePart(id) : resume(id))!;
        setCutAt(null);
        setToolHit(null);
        setEditing({ id, tool });
        setTool(tool);
      } catch (e) {
        fail(e);
      } finally {
        setBusy(null);
      }
    },
    [applyResult, job, fail, t, layers, notify, dropPreview]
  );
  // araç kapanınca ya da değişince uygulanmamış düzenleme bırakılır
  useEffect(() => {
    if (editing && tool !== editing.tool) dropEdit().catch(fail);
  }, [editing, tool, dropEdit, fail]);

  /** Katmanı açar/kapatır ya da siler (null); model kalan katmanlarla yeniden hesaplanır */
  const setLayer = useCallback(
    async (id: number, on: boolean | null) => {
      setBusy(t.working);
      try {
        const r = await job(api.setLayer(id, on));
        await applyResult(r);
        const n = r.layers.filter((l) => l.on && l.error).length;
        if (n) notify(fmt(t.layersSkipped, { n }), true);
      } catch (e) {
        fail(e);
      } finally {
        setBusy(null);
      }
    },
    [applyResult, notify, fail, job, t]
  );

  /** Sormadan silme yok (kullanıcı kuralı) */
  const removeModel = useCallback(
    async (i: number) => {
      if (objects[i] && (await sure(t.removeModel, objects[i].name))) await run({ op: "removeObject" }, false, i);
    },
    [objects, sure, run, t]
  );
  const askLayer = useCallback(
    async (id: number, on: boolean | null) => {
      const l = layers.find((x) => x.id === id);
      if (on === null && !(await sure(t.layerDelete, l ? layerName(l, t) : `${id}`))) return;
      await setLayer(id, on);
    },
    [layers, sure, setLayer, t]
  );

  /** Açık tablaya model ekler */
  const addModels = useCallback(
    async (paths: string[]) => {
      const ok = paths.filter((p) => READ_EXTS.includes(api.extOf(p)));
      if (ok.length < paths.length) notify(t.unsupportedFile, true);
      if (!ok.length) return;
      setBusy(t.loading);
      try {
        const r = await job(api.addFiles(ok));
        await applyResult(r, true);
        setMode("editor");
        if (r.selected !== null && api.isCloud(r.objects[r.selected].stats)) setTool("reconstruct");
      } catch (e) {
        fail(e);
      } finally {
        setBusy(null);
      }
    },
    [applyResult, notify, fail, job, t]
  );
  const pickAdd = useCallback(async () => {
    const p = await openDialog({ multiple: true, filters: [{ name: "3D", extensions: READ_EXTS }] });
    if (p?.length) addModels(p);
  }, [addModels]);
  // düzenlemede bırakılan dosya tablaya eklenir; önizlemede ilki açılır, kalanı eklenir
  dropRef.current = async (paths) => {
    if (file && mode === "editor") return addModels(paths);
    if (paths[0] && (await load(paths[0])) && paths.length > 1) await addModels(paths.slice(1));
  };

  const undoRedo = useCallback(
    async (redo: boolean) => {
      try {
        if (waiting.current) return dropPreview();
        // düzenlenen parça varken geri al, düzenlemeden vazgeçer
        if (editingRef.current) return setTool(null);
        const r = await api.undoRedo(redo);
        await applyResult({ ...r, selected: r.objects.length === objects.length ? selected : null });
      } catch (e) {
        notify(String(e), true);
      }
    },
    [applyResult, notify, objects.length, selected, dropPreview]
  );

  const select = useCallback(
    (i: number | null) => {
      setSelected(i);
      view()?.setSelected(i);
    },
    [view]
  );

  /** destek katmanı seçili modelin mi; ayrı duran destek seçiliyken de asıl modelin katmanıdır */
  const mine = useCallback(
    (l: api.LayerInfo) => {
      const real = objects.filter((x) => !/ - (Destek|Support)$/.test(x.name));
      const name = selected === null ? null : objects[selected]?.name;
      return real.length < 2 || l.target === name || (!!l.target && !!name?.startsWith(`${l.target} - `));
    },
    [objects, selected]
  );
  /** Taşı / döndür / ölçekle: seçili modele uygulanmış olanların hepsini kaldırır */
  const undoTool = useMemo(() => {
    const ids = ["move", "rotate", "scale"].includes(tool ?? "") ? layers.filter((l) => l.op === tool && l.on && (objects.length < 2 || l.target === (selected === null ? null : objects[selected]?.name))).map((l) => l.id) : [];
    if (!ids.length) return undefined;
    return async () => {
      setBusy(t.working);
      try {
        dropPreview();
        let r: api.EditResult | null = null;
        for (const id of ids) r = await job(api.setLayer(id, null));
        if (r) await applyResult(r, true);
      } catch (e) {
        fail(e);
      } finally {
        setBusy(null);
      }
    };
  }, [tool, layers, objects, selected, applyResult, dropPreview, job, fail, t]);

  const pickTool = useCallback(
    (x: Tool, toggle = false) => {
      if (x.action === "add") return void pickAdd();
      if (x.action === "wire") return setSceneOpts((o) => ({ ...o, wireframe: !o.wireframe }));
      if ((x.models ?? 1) > objects.length) return;
      if (x.op) {
        setTool(null);
        run(x.op);
        return;
      }
      // desteği olan modelde ikinci kat örülmesin: var olan katman düzenlemeye açılır
      const old = x.id === "support" && tool !== "support" ? [...layers].reverse().find((l) => l.op === "support" && l.on && !l.error && editable(l) && mine(l)) : undefined;
      if (old) return void editPart(old.id);
      // tek modele uygulanan araçta seçim yoksa ilk model seçilir
      if (["cut", "duplicate"].includes(x.id) && objects.length > 1 && selected === null) select(0);
      setCutAt(null);
      setToolHit(null);
      setTool((cur) => (toggle && cur === x.id ? null : x.id));
    },
    [run, objects.length, selected, select, pickAdd, layers, tool, editPart, mine]
  );
  const setColor = (c: string) => setColors([c, colors[1]]);

  // asistanın programda yapabildikleri; durum her çizimde tazelenir
  const [assistant, setAssistant] = useState(false);
  const live = useRef<ReturnType<Host["state"]>>(null!);
  live.current = { name: file?.name ?? null, stats, objects, selected, layers };
  const acts = useLatest({ runNow, select, undoRedo, setLayer, pickFile, openSave, settle, dropPreview, load, addModels, sure, hide });
  const host = useMemo<Host>(() => {
    // durum ve etkiler yerleşsin: hemen ardından başlayan önizlemeyi düşürmesinler
    const settled = () => new Promise<void>((r) => setTimeout(r, 60));
    return {
      view,
      state: () => live.current,
      hidden: () => hiddenNow.current.list,
      hide: (i, on) => acts.current.hide(i, on),
      sure: (title, name, note) => acts.current.sure(title, name, note),
      apply: async (op, target, ask) => {
        setMode("editor");
        setTool(null);
        await settled();
        outcome.current = {};
        const ok = await acts.current.runNow(op, false, target, ask);
        await settled();
        if (outcome.current.error) throw new Error(outcome.current.error);
        return ok ? (outcome.current.note ?? "") : null;
      },
      select: (i) => {
        setMode("editor");
        acts.current.select(i);
      },
      undoRedo: (redo) => acts.current.undoRedo(redo).then(settled),
      layer: (id, on) => acts.current.setLayer(id, on).then(settled),
      tool: (id) => {
        setMode("editor");
        setCutAt(null);
        setToolHit(null);
        setTool(id);
      },
      open: () => acts.current.pickFile().then(settled),
      openPath: (path, add) => (add && live.current.stats ? acts.current.addModels([path]) : acts.current.load(path)).then((ok) => settled().then(() => ok !== false)),
      explore: (q) => {
        showQuery(q);
        setMode("explore");
      },
      about: () => setAbout(true),
      save: () => acts.current.openSave(),
      slicer: async () => {
        if (!(await acts.current.settle())) return "";
        return (await api.sendToSlicer()).slicer;
      },
      cancel: () => {
        api.cancelWork().catch(() => {});
        acts.current.dropPreview();
      },
    };
  }, [view, acts]);

  // modele sağ tık: yüzey vurgulanır, menü açılır
  useEffect(() => {
    const v = view();
    if (!v) return;
    v.onSelect = setSelected;
    v.onDouble = (h) => {
      if (busy || mode !== "editor" || tool) return;
      const id = partAt(h.point, layers.filter((l) => l.on && !l.error).map((l) => l.id));
      if (id !== null) editPart(id);
    };
    v.onContext = (hit, x, y) => {
      if (busy) return;
      v.setHighlight(hit?.face ?? null);
      setMenu({ hit, x, y });
      // deliğe sağ tıklandıysa delik ve parça onun ortasına oturur
      void v.centreAt(x, y).then((mouth) => mouth && setMenu((m) => (m && m.x === x && m.y === y ? { ...m, mouth } : m)));
    };
  }, [view, busy, mode, tool, layers, editPart]);
  // Bambu Studio'daki gibi: araç yokken model sürüklenerek taşınır
  useEffect(() => {
    const v = view();
    if (!v) return;
    v.onDrag = mode === "editor" && !tool && !busy && stats ? (d) => acts.current.runNow({ op: "move", x: d[0], y: d[1], z: 0 }, true, v.chosen()) : null;
    return () => {
      v.onDrag = null;
    };
  }, [view, mode, tool, busy, stats, acts]);
  const closeMenu = useCallback(() => {
    view()?.setHighlight(null);
    setMenu(null);
  }, [view]);

  useEffect(() => {
    if (file) getCurrentWindow().setTitle(`${dirty ? "• " : ""}${file.name} — Karva Studio`).catch(() => {});
  }, [dirty, file]);

  // klavye kısayolları
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const el = e.target as HTMLInputElement;
      // yazı alanlarında kısayol yok; kaydırıcı ve onay kutusu kısayolları engellemez
      if (el?.tagName === "TEXTAREA" || el?.tagName === "SELECT" || (el?.tagName === "INPUT" && !["range", "checkbox", "color"].includes(el.type))) return;
      if (saveOpen || settingsOpen || ask) return;
      const k = e.key.toLowerCase();
      if (e.ctrlKey || e.metaKey) {
        if (file && mode === "editor" && (k === "d" || k === "a")) {
          e.preventDefault();
          if (busy) return;
          if (k === "a") select(null);
          else if (objects.length > 1 && selected === null) notify(t.pickFirst, true);
          else run({ op: "duplicate", count: 1 });
        } else if (k === "o") {
          e.preventDefault();
          pickFile();
        } else if (k === "s" && file && !editingRef.current) {
          e.preventDefault();
          if (file.project) settle().then((ok) => ok && doSave("3bc", {}, true));
          else openSave();
        } else if (file && mode === "editor" && (k === "z" || k === "y")) {
          e.preventDefault();
          const redo = k === "y" || e.shiftKey;
          if (!busy && (redo ? hist.canRedo : hist.canUndo)) undoRedo(redo);
        }
        return;
      }
      if (!file || e.altKey || mode === "explore") return;
      if (mode === "editor" && !busy) {
        const x = toolByKey(k);
        if (x) return pickTool(x);
        if (k === "escape") return tool ? setTool(null) : select(null);
        if (k === "delete" && objects.length > 1) return selected === null ? notify(t.pickFirst, true) : void removeModel(selected);
        if (k === "x") return setColors(([a, b]) => [b, a]);
      }
      const views: Record<string, ViewName> = { "0": "iso", "1": "front", "2": "back", "3": "left", "4": "right", "5": "top", "6": "bottom" };
      if (k === "f") vp.current?.view()?.setView("iso");
      else if (views[k]) vp.current?.view()?.setView(views[k]);
      else if (k === "w") setSceneOpts((o) => ({ ...o, wireframe: !o.wireframe }));
      else if (k === "e") setMode((m) => (m === "viewer" ? "editor" : "viewer"));
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [file, pickFile, mode, hist, undoRedo, busy, pickTool, saveOpen, settingsOpen, ask, select, selected, objects.length, run, notify, t, tool, openSave, settle, doSave]);

  // Shift: tutamaçlar adımlı ilerler
  useEffect(() => {
    const snap = (e: KeyboardEvent) => e.key === "Shift" && view()?.setSnap(e.type === "keydown");
    const off = () => view()?.setSnap(false);
    window.addEventListener("keydown", snap);
    window.addEventListener("keyup", snap);
    window.addEventListener("blur", off);
    return () => {
      window.removeEventListener("keydown", snap);
      window.removeEventListener("keyup", snap);
      window.removeEventListener("blur", off);
    };
  }, [view]);

  const editor = mode === "editor" && !!file;
  useEffect(() => setSceneOpts((o) => (o.fixedPlate === editor ? o : { ...o, fixedPlate: editor })), [editor]);

  // önizlemede seçim çerçevesi görünmez
  useEffect(() => {
    if (mode === "viewer") select(null);
  }, [mode, select]);

  /** araçların ve bilgi panelinin göreceği ölçüler: seçili model ya da tüm tabla */
  // kapalı modelde komşuluk boşuna kurulmasın
  const hasOpen = !!stats?.openEdges;
  // yazıcı tablası: düğmeyle ya da bölme aracı açıkken
  const [bed, setBed] = useState(() => plateOf(savedPlate()));
  useEffect(() => {
    const f = () => setBed(plateOf(savedPlate()));
    window.addEventListener(PLATE_EVENT, f);
    return () => window.removeEventListener(PLATE_EVENT, f);
  }, []);
  const [showBed, setShowBed] = useState(() => localStorage.getItem("showBed") === "1");
  useEffect(() => localStorage.setItem("showBed", showBed ? "1" : "0"), [showBed]);
  const bedOn = showBed || (mode === "editor" && tool === "splitPlate");
  const viewOpts = useMemo(() => ({ ...sceneOpts, openEdges: sceneOpts.openEdges && hasOpen, bed: bedOn ? bed : null }), [sceneOpts, hasOpen, bedOn, bed]);
  // bu araçlar aynı kesme düzlemini kullanır
  const canLayer = !!stats && !(mode === "editor" && ["section", "cut"].includes(tool ?? ""));
  const activeStats = selected !== null ? (objects[selected]?.stats ?? stats) : stats;

  return (
    <I18nContext.Provider value={t}>
      {provide(
      <div className="flex h-full flex-col">
        {/* üst çubuk */}
        <header className="z-20 flex h-12 shrink-0 items-center gap-2 border-b border-line bg-panel px-3">
          <div className="flex items-center gap-2 pr-2">
            <Logo size={26} />
            <span className="text-[15px] font-semibold tracking-tight whitespace-nowrap max-[1040px]:hidden">
              Karva <span className="text-accent">Studio</span>
            </span>
          </div>
          <Divider />
          <Button icon={FolderOpen} onClick={pickFile}>
            {t.open}
          </Button>
          <Button className="whitespace-nowrap" icon={Save} onClick={openSave} disabled={!file || !!editing}>
            {t.saveAs}
          </Button>
          <SlicerButton disabled={!file || !!busy || !!editing} before={settle} notify={notify} />
          <div className="mx-2 min-w-0 flex-1 truncate text-center text-muted" title={file?.path}>
            {file?.name}
            {dirty && <span className="ml-2 text-[11px] text-warn">● {t.unsaved}</span>}
          </div>
          <div className="flex shrink-0 rounded-lg border border-line bg-panel2 p-0.5">
            {([["explore", Compass, t.explore], ["viewer", Eye, t.viewer], ["editor", PenTool, t.editor]] as const).map(([m, Icon, name]) => (
              <button
                key={m}
                type="button"
                aria-pressed={mode === m}
                disabled={!!busy || (m === "editor" && !file)}
                onClick={() => setMode(m)}
                className={`flex h-7 items-center gap-1.5 rounded-md px-3 font-medium transition disabled:pointer-events-none ${mode === m ? "bg-accent text-white" : "text-muted hover:text-fg disabled:opacity-40"}`}
              >
                <Icon size={15} />
                {name}
              </button>
            ))}
          </div>
          <Divider />
          <IconButton icon={Sparkles} label={t.asTitle} active={assistant} onClick={() => setAssistant((o) => !o)} />
          <IconButton icon={Info} label={t.info} active={showInfo} disabled={!file} onClick={() => setShowInfo((s) => !s)} />
          <IconButton icon={Languages} label={`${t.language}: ${lang === "tr" ? "English" : "Türkçe"}`} onClick={() => setLang(saveLang(lang === "tr" ? "en" : "tr"))} />
          <IconButton icon={Settings} label={t.settings} onClick={() => setSettingsOpen(true)} />
          <IconButton icon={dark ? Sun : Moon} label={dark ? t.themeLight : t.themeDark} onClick={() => setDark(!dark)} />
          {file && <IconButton icon={X} label={t.close} onClick={closeModel} />}
        </header>

        {/* şerit menü */}
        {editor && stats && (
          <Ribbon
            active={tool}
            wire={sceneOpts.wireframe}
            busy={!!busy}
            models={objects.length}
            pick={pickTool}
            colors={colors}
            setColors={setColors}
            canUndo={hist.canUndo}
            canRedo={hist.canRedo}
            onUndo={() => undoRedo(false)}
            onRedo={() => undoRedo(true)}
          />
        )}

        <div className="relative flex min-h-0 flex-1">
          {/* orta: görüntüleyici */}
          <main className="relative min-w-0 flex-1">
            <Viewport ref={vp} options={viewOpts} />

            {/* seçili aracın ayarları */}
            {editor && stats && (
              <OptionsPanel
                active={tool}
                stats={activeStats ?? stats}
                target={selected}
                names={objects.map((o) => o.name)}
                select={select}
                busy={!!busy}
                run={run}
                view={view}
                color={colors[0]}
                setColor={setColor}
                cutAt={cutAt}
                toolHit={toolHit}
                done={() => setTool(null)}
                open={(id, at) => {
                  const x = toolById(id);
                  if (!x) return;
                  pickTool(x);
                  if (at) setToolHit(at);
                }}
                supported={layers.some((l) => l.op === "support" && l.on && !l.error)}
                stale={dropPreview}
                original={undoTool}
              />
            )}

            {!file && !busy && (
              <button
                type="button"
                onClick={pickFile}
                className="absolute inset-0 m-auto flex h-[300px] w-[440px] flex-col items-center justify-center gap-4 rounded-xl border-2 border-dashed border-line bg-panel/60 text-center transition hover:border-accent/70 hover:bg-panel/80"
              >
                <div className="brand-gradient grid h-16 w-16 place-items-center rounded-lg ">
                  <Upload size={28} className="text-white" />
                </div>
                <div>
                  <div className="text-lg font-semibold">{t.welcomeTitle}</div>
                  <div className="mt-1 text-muted">{t.welcomeHint}</div>
                </div>
                <div className="flex flex-wrap justify-center gap-1.5 px-6">
                  {["3BC", "STL", "OBJ", "PLY", "3MF", "OFF", "STEP", "XYZ", "PCD"].map((f) => (
                    <span key={f} className="rounded-md border border-line bg-panel2 px-2 py-0.5 text-[11px] font-semibold text-muted">
                      {f}
                    </span>
                  ))}
                </div>
              </button>
            )}

            {file && (
              <div className="pointer-events-none absolute inset-x-0 bottom-4 flex justify-center">
                <ViewToolbar
                  options={sceneOpts}
                  bed={{ on: bedOn, size: bed, toggle: () => setShowBed(!showBed) }}
                  setOptions={(o) => setSceneOpts((s) => ({ ...s, ...o }))}
                  onView={(v) => vp.current?.view()?.setView(v)}
                  onFit={() => vp.current?.view()?.setView("iso")}
                  onSnapshot={snapshot}
                  lang={lang}
                  openEdges={stats?.openEdges ?? 0}
                  layers={slicing && canLayer}
                  onLayers={canLayer ? () => setSlicing(!slicing) : undefined}
                />
              </div>
            )}

            {file && stats && slicing && canLayer && <LayerSlider key={file.name} stats={stats} view={view} right={showInfo && !editor ? 294 : 12} close={() => setSlicing(false)} />}

            {shown && (
              <PreviewBar
                shown={shown}
                beside={!!tool}
                compare={(before) => {
                  view()?.showRelief(!before);
                  setShown({ ...shown, before });
                }}
                cancel={dropPreview}
                apply={() => waiting.current?.(true)}
                closeRim={(op) => {
                  // paneldeki kutu da işaretlensin
                  window.dispatchEvent(new Event(api.RIM_EVENT));
                  void run(op);
                }}
              />
            )}

            {file && <ViewCube view={view} />}

            {/* bilgi kartı (önizleme modunda yüzen) */}
            {file && stats && showInfo && mode === "viewer" && (
              <div className="glass absolute right-3 top-3 w-[270px] rounded-xl p-3 shadow-md">
                <div className="mb-2 truncate font-semibold" title={file.name}>
                  {file.name}
                </div>
                <InfoPanel file={file} stats={stats} />
              </div>
            )}

            {file && mode === "viewer" && (
              <div className="absolute left-3 top-3">
                <Button primary icon={PenTool} onClick={() => setMode("editor")}>
                  {t.edit}
                </Button>
              </div>
            )}

            {mode === "explore" && <Explore open={(p) => void load(p)} add={file ? (p) => void addModels([p]) : null} notify={notify} />}

            {busy && (
              <div className={`absolute inset-0 z-20 grid ${rough ? "items-end justify-items-center pb-6" : "place-items-center bg-bg/40"}`}>
                <div className="glass flex items-center gap-3 rounded-xl px-4 py-3 shadow-md">
                  <Waiting text={busy} />
                  {stoppable && <Button className="shrink-0 whitespace-nowrap" onClick={() => api.cancelWork().catch(() => {})}>{t.stop}</Button>}
                </div>
              </div>
            )}

            {dragOver && (
              <div className="absolute inset-3 z-20 grid place-items-center rounded-lg border-2 border-dashed border-accent bg-accent/10 text-lg font-semibold text-accent">
                {t.dropHere}
              </div>
            )}

            {toast && (
              <div
                className={`glass absolute left-1/2 top-4 z-30 max-w-[70%] -translate-x-1/2 rounded-xl px-4 py-2.5 shadow-md ${toast.bad ? "border-bad/60 text-bad" : ""}`}
                onClick={() => setToast(null)}
              >
                {toast.text}
              </div>
            )}
          </main>

          {/* sağ: bilgi paneli (düzenleme modunda) */}
          {editor && stats && showInfo && file && (
            <aside className="z-10 w-[270px] shrink-0 overflow-y-auto border-l border-line bg-panel p-3">
              <ObjectList objects={objects} selected={selected} select={select} add={pickAdd} remove={removeModel} hidden={hidden} hide={hide} />
              <h3 className="mb-2 text-[11px] font-semibold uppercase tracking-wider text-muted">{t.info}</h3>
              <InfoPanel file={file} stats={activeStats ?? stats} />
              <LayerList layers={layers} busy={!!busy || !!editing} set={askLayer} edit={editPart} />
            </aside>
          )}
          <Assistant open={assistant} host={host} close={() => setAssistant(false)} />
        </div>

        {/* durum çubuğu */}
        <footer className="flex h-6 shrink-0 items-center justify-between border-t border-line bg-panel px-3 text-[11px] text-muted">
          <span className="flex min-w-0 items-center gap-1.5">
            <span className="truncate select-text">{file ? file.path : t.appTagline}</span>
            {file && (
              <button
                type="button"
                title={t.copyPath}
                aria-label={t.copyPath}
                onClick={() =>
                  navigator.clipboard
                    .writeText(file.path)
                    .then(() => notify(t.copied))
                    .catch((e) => notify(String(e), true))
                }
                className="shrink-0 rounded p-0.5 hover:bg-panel2 hover:text-fg"
              >
                <Copy size={12} />
              </button>
            )}
          </span>
          <span className="flex shrink-0 items-center gap-3 pl-3">
            {update && (
              <button
                type="button"
                title={canUpdate ? t.updInstall : t.updateOpen}
                onClick={() => showUpdate(update)}
                className="flex items-center gap-1 font-semibold text-accent hover:underline"
              >
                <Download size={12} />
                {fmt(t.updateNew, { v: update.replace(/^v/, "") })}
              </button>
            )}
            <span>
              Karva Studio {version} ·{" "}
              <button type="button" title={t.about} onClick={() => setAbout(true)} className="font-semibold text-fg hover:text-accent hover:underline">
                ByTEK 3D
              </button>
            </span>
          </span>
        </footer>

        {menu && stats && (
          <ContextMenu
            target={menu}
            models={objects.length}
            shells={(activeStats ?? stats).shells}
            color={colors[0]}
            canUndo={hist.canUndo}
            canRedo={hist.canRedo}
            onClose={closeMenu}
            run={(op) => {
              setMode("editor");
              if (op.op === "removeObject" && selected !== null) void removeModel(selected);
              else run(op);
            }}
            setTool={(id) => {
              setMode("editor");
              setToolHit(null);
              setTool(id);
            }}
            partAt={(kind, mode, h) => {
              setMode("editor");
              choosePart(kind, mode);
              setToolHit(h);
              setTool(kind === "text" ? "text" : mode === "cut" ? "partCut" : "partAdd");
            }}
            cutAt={(p) => {
              setMode("editor");
              setCutAt(p);
              setTool("cut");
            }}
            pullAt={(h) => {
              setMode("editor");
              setToolHit(h);
              setTool("pushPull");
            }}
            drillAt={(h) => {
              setMode("editor");
              setToolHit(h);
              setTool("drill");
            }}
            undoRedo={undoRedo}
            fit={() => view()?.setView("iso")}
          />
        )}
        {about && <About version={version} close={closeAbout} notify={notify} />}
        {settingsOpen && <SettingsDialog lang={lang} version={version} gpu={view()?.gpu() ?? ""} onUpdate={setUpdate} canUpdate={canUpdate} onShow={showUpdate} onClose={() => setSettingsOpen(false)} notify={notify} />}
        {updating && <UpdateDialog tag={updating} version={version} ready={mayLeave} onClose={() => setUpdating(null)} />}
        {ask && <AskSave name={file?.name ?? ""} pattern={ask.pattern} onAnswer={ask.answer} />}
        {saveOpen && file && (
          <SaveDialog initial={file.project ? "3bc" : file.format} hasColors={!!stats?.hasColors} onCancel={() => { setSaveOpen(false); endSave(false); }} onSave={async (f, o) => endSave(await doSave(f, o))} />
        )}
      </div>
      )}
    </I18nContext.Provider>
  );
}
