import { useEffect, useState } from "react";
import { Download, ExternalLink } from "lucide-react";
import * as api from "../lib/api";
import { fmt, useT } from "../lib/i18n";
import { Button } from "./ui";
import { Waiting } from "./Waiting";

/** Yeni sürüm: indir ve kur. `ready` kaydedilmemiş değişikliği sorar, vazgeçilirse `false` */
export function UpdateDialog({ tag, version, ready, onClose }: { tag: string; version: string; ready: () => Promise<boolean>; onClose: () => void }) {
  const t = useT();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");

  useEffect(() => {
    const key = (e: KeyboardEvent) => {
      // kaydetme sorusu üstteyken Esc onundur
      if (e.key !== "Escape" || document.querySelector("[role=alertdialog]")) return;
      if (busy) api.cancelWork().catch(() => {});
      else onClose();
    };
    window.addEventListener("keydown", key);
    return () => window.removeEventListener("keydown", key);
  }, [busy, onClose]);

  const install = async () => {
    setError("");
    if (!(await ready())) return;
    setBusy(true);
    try {
      await api.updateInstall();
    } catch (e) {
      setBusy(false);
      if (String(e) !== "cancelled") setError(String(e));
    }
  };

  return (
    <div className="fixed inset-0 z-40 grid place-items-center bg-black/45" onMouseDown={() => !busy && onClose()}>
      <div role="dialog" aria-label={t.updDialog} data-update className="w-[440px] rounded-lg border border-line bg-panel p-5 shadow-lg" onMouseDown={(e) => e.stopPropagation()}>
        <h2 className="text-base font-semibold">{fmt(t.updateNew, { v: tag.replace(/^v/, "") })}</h2>
        <p className="mt-2 text-muted">{fmt(t.updText, { v: version })}</p>
        {busy && (
          <div className="mt-4">
            <Waiting text={t.updLoading} />
          </div>
        )}
        {error && (
          <p role="alert" className="mt-3 text-bad">
            {error}
          </p>
        )}
        <div className="mt-5 flex justify-end gap-2">
          {busy ? (
            <Button onClick={() => api.cancelWork().catch(() => {})}>{t.stop}</Button>
          ) : (
            <>
              <Button onClick={onClose}>{t.updLater}</Button>
              <Button icon={ExternalLink} onClick={() => api.openRelease(tag).catch((e) => setError(String(e)))}>
                {t.updPage}
              </Button>
              <Button primary icon={Download} onClick={install}>
                {t.updInstall}
              </Button>
            </>
          )}
        </div>
      </div>
    </div>
  );
}
