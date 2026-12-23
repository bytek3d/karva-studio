import { createContext, useCallback, useContext, useEffect, useRef, useState, type ReactNode } from "react";
import { Trash2 } from "lucide-react";
import { useT } from "../lib/i18n";
import { Button } from "./ui";

/** Silme onayı: `await sure("Modeli sil", "kapak")`; Vazgeç, Esc ve dışarı tıklama false döner */
export type Sure = (title: string, name: string, note?: string) => Promise<boolean>;
const SureContext = createContext<Sure>(() => Promise.resolve(false));
export const useSure = () => useContext(SureContext);

export function useAskDelete(): { sure: Sure; provide: (children: ReactNode) => ReactNode } {
  const [ask, setAsk] = useState<{ title: string; name: string; note?: string } | null>(null);
  const answer = useRef<((ok: boolean) => void) | null>(null);
  const sure = useCallback<Sure>((title, name, note) => {
    answer.current?.(false);
    setAsk({ title, name, note });
    return new Promise((r) => (answer.current = r));
  }, []);
  const done = useCallback((ok: boolean) => {
    setAsk(null);
    answer.current?.(ok);
    answer.current = null;
  }, []);
  return {
    sure,
    provide: (children) => (
      <SureContext.Provider value={sure}>
        {children}
        {ask && <Dialog {...ask} done={done} />}
      </SureContext.Provider>
    ),
  };
}

function Dialog({ title, name, note, done }: { title: string; name: string; note?: string; done: (ok: boolean) => void }) {
  const t = useT();
  const yes = useRef<HTMLDivElement>(null);
  useEffect(() => {
    yes.current?.querySelector<HTMLButtonElement>("button:last-child")?.focus();
    // arkadaki kısayollar çalışmasın
    const key = (e: KeyboardEvent) => {
      e.stopImmediatePropagation();
      if (e.key === "Escape") done(false);
    };
    window.addEventListener("keydown", key, true);
    return () => window.removeEventListener("keydown", key, true);
  }, [done]);
  return (
    <div className="fixed inset-0 z-50 grid place-items-center bg-black/45" onMouseDown={() => done(false)}>
      <div role="alertdialog" aria-label={title} className="w-[380px] rounded-lg border border-line bg-panel p-5 shadow-lg" onMouseDown={(e) => e.stopPropagation()}>
        <h2 className="text-base font-semibold">{title}</h2>
        <p className="mt-2 break-words text-muted">
          <span className="font-medium text-fg">{name}</span>: {t.askSure} {note}
        </p>
        <div ref={yes} className="mt-5 flex justify-end gap-2">
          <Button onClick={() => done(false)}>{t.cancel}</Button>
          <Button primary icon={Trash2} onClick={() => done(true)}>
            {t.del}
          </Button>
        </div>
      </div>
    </div>
  );
}
