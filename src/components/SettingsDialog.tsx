import { useEffect, useState } from "react";
import { X, Image, MousePointer2, Power, ExternalLink, Check, Printer, RefreshCw, BoxSelect, Cpu } from "lucide-react";
import type { LucideIcon } from "lucide-react";
import * as api from "../lib/api";
import { fmt, useT } from "../lib/i18n";
import { autoCheck, checkUpdate, setAutoCheck } from "../lib/update";
import { SELECT_MAX, SELECT_MIN, selectLimit, setSelectLimit } from "../lib/limits";
import { Slider } from "./controls";
import { Button, MakerLogo, Spinner } from "./ui";

/** Arayüzde STEP tek seçenek; arka uca "step" ve "stp" birlikte gider */
const TYPES: { label: string; exts: string[] }[] = [
  { label: "STL", exts: ["stl"] },
  { label: "OBJ", exts: ["obj"] },
  { label: "PLY", exts: ["ply"] },
  { label: "3MF", exts: ["3mf"] },
  { label: "OFF", exts: ["off"] },
  { label: "STEP", exts: ["step", "stp"] },
];

function Toggle({ on, onChange, disabled }: { on: boolean; onChange: (v: boolean) => void; disabled?: boolean }) {
  return (
    <button
      type="button"
      role="switch"
      aria-checked={on}
      disabled={disabled}
      onClick={() => onChange(!on)}
      className={`relative h-5 w-9 shrink-0 rounded-full transition disabled:opacity-40 ${on ? "bg-accent" : "bg-line"}`}
    >
      <span className={`absolute top-0.5 h-4 w-4 rounded-full bg-white shadow transition-all ${on ? "left-[18px]" : "left-0.5"}`} />
    </button>
  );
}

function Row({ icon: Icon, title, desc, on, onChange, disabled }: { icon: LucideIcon; title: string; desc: string; on: boolean; onChange: (v: boolean) => void; disabled?: boolean }) {
  return (
    <div className={`flex items-start gap-3 rounded-xl border border-line bg-panel2/50 p-3 ${disabled ? "opacity-50" : ""}`}>
      <div className="mt-0.5 grid h-8 w-8 shrink-0 place-items-center rounded-lg bg-accent/15 text-accent">
        <Icon size={17} />
      </div>
      <div className="min-w-0 flex-1">
        <div className="font-semibold">{title}</div>
        <div className="mt-0.5 text-[12px] leading-snug text-muted">{desc}</div>
      </div>
      <Toggle on={on} onChange={onChange} disabled={disabled} />
    </div>
  );
}

/** Güncelleme denetimi: anahtar hemen kaydedilir (Uygula'yı beklemez) */
function UpdateRow({ version, onUpdate }: { version: string; onUpdate: (tag: string | null) => void }) {
  const t = useT();
  const [on, setOn] = useState(autoCheck);
  const [busy, setBusy] = useState(false);
  const [found, setFound] = useState<string | null>(null);
  const [text, setText] = useState("");

  const check = async () => {
    setBusy(true);
    setText("");
    try {
      const r = await checkUpdate(version);
      const tag = r.kind === "new" ? r.tag : null;
      setFound(tag);
      onUpdate(tag);
      setText(tag ? fmt(t.updateNew, { v: tag.replace(/^v/, "") }) : r.kind === "current" ? fmt(t.updateCurrent, { v: version }) : t.updateNone);
    } catch {
      setText(t.updateFail);
    } finally {
      setBusy(false);
    }
  };

  return (
    <div>
      <Row
        icon={RefreshCw}
        title={t.updateTitle}
        desc={t.updateDesc}
        on={on}
        onChange={(v) => {
          setAutoCheck(v);
          setOn(v);
        }}
      />
      <div className="mt-2 flex min-h-8 items-center gap-2">
        <Button onClick={check} disabled={busy}>
          {t.updateNow}
        </Button>
        {found && (
          <Button primary onClick={() => api.openRelease(found).catch((e) => setText(String(e)))}>
            {t.updateOpen}
          </Button>
        )}
        {busy ? <Spinner /> : <span className="text-[12px] text-muted">{text}</span>}
      </div>
    </div>
  );
}

/** Seçim sınırı: hemen kaydedilir (Uygula'yı beklemez) */
function SelectLimitRow() {
  const t = useT();
  const [value, setValue] = useState(selectLimit);
  return (
    <div className="mt-2 flex items-start gap-3 rounded-xl border border-line bg-panel2/50 p-3">
      <div className="mt-0.5 grid h-8 w-8 shrink-0 place-items-center rounded-lg bg-accent/15 text-accent">
        <BoxSelect size={17} />
      </div>
      <div className="min-w-0 flex-1">
        <div className="font-semibold">{t.selLimitTitle}</div>
        <div className="mb-2 mt-0.5 text-[12px] leading-snug text-muted">{t.selLimitDesc}</div>
        <Slider
          label={t.selLimitValue}
          value={value}
          min={SELECT_MIN}
          max={SELECT_MAX}
          step={1}
          unit={t.million}
          onChange={(v) => {
            setSelectLimit(v);
            setValue(v);
          }}
        />
      </div>
    </div>
  );
}

export function SettingsDialog({
  lang,
  version,
  gpu,
  onUpdate,
  onClose,
  notify,
}: { lang: string; version: string; gpu: string; onUpdate: (tag: string | null) => void; onClose: () => void; notify: (t: string, bad?: boolean) => void }) {
  const t = useT();
  const [st, setSt] = useState<api.IntegrationStatus | null>(null);
  const [form, setForm] = useState<Omit<api.IntegrationSettings, "lang"> | null>(null);
  const [busy, setBusy] = useState(false);
  const [slicers, setSlicers] = useState<api.Slicer[] | null>(null);
  const [slicer, setSlicer] = useState("");

  useEffect(() => {
    api
      .slicerList()
      .then((r) => {
        setSlicers(r.slicers);
        setSlicer(r.preferred ?? "");
      })
      .catch(() => setSlicers([]));
  }, []);

  useEffect(() => {
    api
      .integrationStatus()
      .then((s) => {
        setSt(s);
        setForm({ thumbs: s.thumbs, hover: s.hover, autostart: s.autostart, openWith: s.openWith, exts: s.exts });
      })
      .catch((e) => notify(String(e), true));
  }, [notify]);

  const apply = async () => {
    if (!form) return;
    setBusy(true);
    try {
      if (slicer) await api.slicerSet(slicer);
      const s = await api.integrationSet({ ...form, lang });
      setSt(s);
      notify(t.applied);
      onClose();
    } catch (e) {
      notify(String(e), true);
    } finally {
      setBusy(false);
    }
  };

  const set = (p: Partial<NonNullable<typeof form>>) => setForm((f) => (f ? { ...f, ...p } : f));
  const hasType = (exts: string[]) => !!form && exts.every((e) => form.exts.includes(e));
  const toggleType = (exts: string[]) =>
    form && set({ exts: hasType(exts) ? form.exts.filter((e) => !exts.includes(e)) : [...form.exts, ...exts] });

  return (
    <div className="fixed inset-0 z-50 grid place-items-center bg-black/45 " onMouseDown={onClose}>
      <div className="max-h-[94vh] w-[520px] max-w-[94vw] overflow-y-auto rounded-lg border border-line bg-panel p-5 shadow-lg" onMouseDown={(e) => e.stopPropagation()}>
        <div className="mb-3 flex items-center justify-between">
          <h2 className="text-base font-semibold">{t.settings}</h2>
          <button type="button" className="text-muted hover:text-fg" onClick={onClose} aria-label={t.cancel}>
            <X size={18} />
          </button>
        </div>
        <UpdateRow version={version} onUpdate={onUpdate} />
        <SelectLimitRow />
        <div className="mt-2 flex items-start gap-3 rounded-xl border border-line bg-panel2/50 p-3">
          <div className="mt-0.5 grid h-8 w-8 shrink-0 place-items-center rounded-lg bg-accent/15 text-accent">
            <Cpu size={17} />
          </div>
          <div className="min-w-0 flex-1">
            <div className="font-semibold">{t.gpuTitle}</div>
            <div className="mt-0.5 text-[12px] leading-snug text-muted">{/swiftshader|basic render|llvmpipe|software/i.test(gpu) ? t.gpuNone : t.gpuDesc}</div>
            <div className="mt-1 text-[12px]">{gpu}</div>
          </div>
        </div>
        <h3 className="mb-1 mt-4 font-semibold">{t.integration}</h3>
        {!st || !form ? (
          <div className="grid h-40 place-items-center">
            <Spinner />
          </div>
        ) : !st.supported ? (
          <p className="py-6 text-muted">{t.integrationUnsupported}</p>
        ) : (
          <>
            <p className="mb-4 text-[12px] text-muted">{t.integrationHint}</p>
            <div className="space-y-2">
              <Row icon={Image} title={t.thumbsTitle} desc={t.thumbsDesc} on={form.thumbs} onChange={(v) => set({ thumbs: v })} />
              {st.hoverSupported && (
                <>
                  <Row icon={MousePointer2} title={t.hoverTitle} desc={t.hoverDesc} on={form.hover} onChange={(v) => set({ hover: v })} />
                  <Row icon={Power} title={t.autostartTitle} desc={t.autostartDesc} on={form.autostart} onChange={(v) => set({ autostart: v })} disabled={!form.hover} />
                </>
              )}
              <Row icon={ExternalLink} title={t.openWithTitle} desc={t.openWithDesc} on={form.openWith} onChange={(v) => set({ openWith: v })} />
            </div>
            <div className="mb-2 mt-4 text-[11px] font-semibold uppercase tracking-wider text-muted">{t.fileTypes}</div>
            <div className="flex flex-wrap gap-1.5">
              {TYPES.map((ty) => {
                const on = hasType(ty.exts);
                return (
                  <button
                    key={ty.label}
                    type="button"
                    onClick={() => toggleType(ty.exts)}
                    className={`flex h-8 items-center gap-1.5 rounded-lg border px-3 font-semibold transition ${
                      on ? "border-accent bg-accent/15 text-accent" : "border-line bg-panel2 text-muted hover:text-fg"
                    }`}
                  >
                    {on && <Check size={14} />}
                    {ty.label}
                  </button>
                );
              })}
            </div>
            <div className="mt-4 flex items-start gap-3 rounded-xl border border-line bg-panel2/50 p-3">
              <div className="mt-0.5 grid h-8 w-8 shrink-0 place-items-center rounded-lg bg-accent/15 text-accent">
                <Printer size={17} />
              </div>
              <div className="min-w-0 flex-1">
                <div className="font-semibold">{t.slicerTitle}</div>
                <div className="mt-0.5 text-[12px] leading-snug text-muted">{t.slicerDesc}</div>
                {slicers === null ? (
                  <div className="mt-2">
                    <Spinner />
                  </div>
                ) : slicers.length === 0 ? (
                  <div className="mt-2 text-[12px] text-muted">{t.slicerNone}</div>
                ) : (
                  <select
                    value={slicer}
                    onChange={(e) => setSlicer(e.target.value)}
                    className="mt-2 h-8 w-full rounded-lg border border-line bg-panel2 px-2 text-fg outline-none focus:border-accent"
                  >
                    {slicers.map((sl) => (
                      <option key={sl.id} value={sl.id}>
                        {sl.name}
                        {sl.isDefault ? ` (${t.slicerDefault})` : ""}
                      </option>
                    ))}
                  </select>
                )}
              </div>
            </div>
            <p className="mt-4 text-[11.5px] text-muted">{t.thumbCacheNote}</p>
          </>
        )}
        <div className="mt-4 flex items-center gap-4 rounded-xl border border-line bg-panel2/50 p-3">
          <MakerLogo />
          <div className="min-w-0 text-[12px] leading-snug text-muted">
            <div className="font-semibold text-fg">Karva Studio {version}</div>
            <div>{t.madeBy}</div>
            <div>© 2026 ByTEK · PolyForm Noncommercial 1.0.0</div>
          </div>
        </div>
        <div className="mt-5 flex items-center gap-2">
          <button type="button" title={t.logHint} className="mr-auto text-[12px] text-muted underline-offset-2 hover:text-fg hover:underline" onClick={() => api.openLog().catch((e) => notify(String(e), true))}>
            {t.logOpen}
          </button>
          <Button onClick={onClose}>{t.cancel}</Button>
          <Button primary icon={Check} onClick={apply} disabled={busy || !st?.supported}>
            {t.apply}
          </Button>
        </div>
      </div>
    </div>
  );
}
