import { type ReactNode, useEffect, useState } from "react";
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

function Row({ icon: Icon, title, desc, on, onChange, disabled, children }: { icon: LucideIcon; title: string; desc: string; on: boolean; onChange: (v: boolean) => void; disabled?: boolean; children?: ReactNode }) {
  return (
    <div className={`flex items-start gap-3 rounded-xl border border-line bg-panel2/50 px-3 py-2.5 ${disabled ? "opacity-50" : ""}`}>
      <div className="mt-0.5 grid h-8 w-8 shrink-0 place-items-center rounded-lg bg-accent/15 text-accent">
        <Icon size={17} />
      </div>
      <div className="min-w-0 flex-1">
        <div className="font-semibold">{title}</div>
        <div className="mt-0.5 text-[12px] leading-snug text-muted">{desc}</div>
        {children}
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
    <Row
      icon={RefreshCw}
      title={t.updateTitle}
      desc={t.updateDesc}
      on={on}
      onChange={(v) => {
        setAutoCheck(v);
        setOn(v);
      }}
    >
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
    </Row>
  );
}

/** Seçim sınırı: hemen kaydedilir (Uygula'yı beklemez) */
function SelectLimitRow() {
  const t = useT();
  const [value, setValue] = useState(selectLimit);
  return (
    <div className="mt-2 flex items-start gap-3 rounded-xl border border-line bg-panel2/50 px-3 py-2.5">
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
  const [tab, setTab] = useState<"general" | "files">("general");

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
      <div className="flex max-h-[94vh] w-[740px] max-w-[94vw] flex-col rounded-lg border border-line bg-panel shadow-lg" onMouseDown={(e) => e.stopPropagation()}>
        <div className="flex h-11 shrink-0 items-center border-b border-line px-5">
          <h2 className="mr-5 text-base font-semibold">{t.settings}</h2>
          <div role="tablist" className="mr-auto flex h-full">
            {([["general", t.general], ["files", t.integration]] as const).map(([id, name]) => (
              <button
                key={id}
                type="button"
                role="tab"
                aria-selected={tab === id}
                onClick={() => setTab(id)}
                className={`-mb-px border-b-2 px-3.5 font-medium transition-colors ${tab === id ? "border-accent text-fg" : "border-transparent text-muted hover:text-fg"}`}
              >
                {name}
              </button>
            ))}
          </div>
          <button type="button" className="text-muted hover:text-fg" onClick={onClose} aria-label={t.cancel}>
            <X size={18} />
          </button>
        </div>
        {/* iki sekme aynı hücrede: pencere yüksekliği sekme değişince oynamaz, kaydırma gerekmez */}
        <div className="grid min-h-0 flex-1 overflow-y-auto px-5 py-3.5">
          <section role="tabpanel" className={`col-start-1 row-start-1 min-w-0 ${tab === "general" ? "" : "invisible"}`}>
            <UpdateRow version={version} onUpdate={onUpdate} />
            <SelectLimitRow />
            <div className="mt-2 flex items-start gap-3 rounded-xl border border-line bg-panel2/50 px-3 py-2.5">
              <div className="mt-0.5 grid h-8 w-8 shrink-0 place-items-center rounded-lg bg-accent/15 text-accent">
                <Cpu size={17} />
              </div>
              <div className="min-w-0 flex-1">
                <div className="font-semibold">{t.gpuTitle}</div>
                <div className="mt-0.5 text-[12px] leading-snug text-muted">{/swiftshader|basic render|llvmpipe|software/i.test(gpu) ? t.gpuNone : t.gpuDesc}</div>
                <div className="mt-1 text-[12px]">{gpu}</div>
              </div>
            </div>
            {st?.supported && form && (
              <div className="mt-2 flex items-start gap-3 rounded-xl border border-line bg-panel2/50 px-3 py-2.5">
                <div className="mt-0.5 grid h-8 w-8 shrink-0 place-items-center rounded-lg bg-accent/15 text-accent">
                  <Printer size={17} />
                </div>
                <div className="min-w-0 flex-1">
                  <div className="font-semibold">{t.slicerTitle}</div>
                  <div className="mt-0.5 text-[12px] leading-snug text-muted">{t.slicerDesc}</div>
                </div>
                {slicers === null ? (
                  <div>
                    <Spinner />
                  </div>
                ) : slicers.length === 0 ? (
                  <div className="self-center text-[12px] text-muted">{t.slicerNone}</div>
                ) : (
                  <select
                    value={slicer}
                    onChange={(e) => setSlicer(e.target.value)}
                    className="h-8 w-60 shrink-0 self-center rounded-lg border border-line bg-panel2 px-2 text-fg outline-none focus:border-accent"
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
            )}
          </section>
          <section role="tabpanel" className={`col-start-1 row-start-1 min-w-0 ${tab === "files" ? "" : "invisible"}`}>
            {!st || !form ? (
              <div className="grid h-40 place-items-center">
                <Spinner />
              </div>
            ) : !st.supported ? (
              <p className="py-6 text-muted">{t.integrationUnsupported}</p>
            ) : (
              <>
                <p className="mb-2.5 text-[12px] text-muted">{t.integrationHint}</p>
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
                <div className="mb-1.5 mt-3 text-[11px] font-semibold uppercase tracking-wider text-muted">{t.fileTypes}</div>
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
                <p className="mt-2.5 text-[11.5px] text-muted">{t.thumbCacheNote}</p>
              </>
            )}
          </section>
        </div>
        <div className="flex shrink-0 flex-wrap items-center gap-x-4 gap-y-2 border-t border-line px-5 py-3">
          <MakerLogo />
          <div className="mr-auto min-w-0 text-[12px] leading-snug text-muted">
            <div>
              <span className="font-semibold text-fg">Karva Studio {version}</span> · {t.madeBy}
            </div>
            <div>© 2026 ByTEK · PolyForm Noncommercial 1.0.0</div>
          </div>
          <button type="button" title={t.logHint} className="text-[12px] text-muted underline-offset-2 hover:text-fg hover:underline" onClick={() => api.openLog().catch((e) => notify(String(e), true))}>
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
