import { useEffect } from "react";
import { Check, Save } from "lucide-react";
import { useT } from "../lib/i18n";
import { Button } from "./ui";

export type AskAnswer = "save" | "discard" | "cancel";

/** Kaydedilmemiş değişiklik sorusu: kaydet, kaydetme ya da vazgeç. `pattern`: modele işlenmemiş desen sorusu */
export function AskSave({ name, pattern, onAnswer }: { name: string; pattern?: boolean; onAnswer: (a: AskAnswer) => void }) {
  const t = useT();
  const title = pattern ? t.askTexTitle : t.askSaveTitle;
  useEffect(() => {
    const key = (e: KeyboardEvent) => e.key === "Escape" && onAnswer("cancel");
    window.addEventListener("keydown", key);
    return () => window.removeEventListener("keydown", key);
  }, [onAnswer]);
  return (
    <div className="fixed inset-0 z-50 grid place-items-center bg-black/45" onMouseDown={() => onAnswer("cancel")}>
      <div role="alertdialog" aria-label={title} className="w-[420px] rounded-lg border border-line bg-panel p-5 shadow-lg" onMouseDown={(e) => e.stopPropagation()}>
        <h2 className="text-base font-semibold">{title}</h2>
        <p className="mt-2 break-words text-muted">
          <span className="font-medium text-fg">{name}</span>: {pattern ? t.askTexText : t.askSaveText}
        </p>
        <div className="mt-5 flex justify-end gap-2">
          <Button onClick={() => onAnswer("cancel")}>{t.cancel}</Button>
          <Button onClick={() => onAnswer("discard")}>{pattern ? t.askTexSkip : t.dontSave}</Button>
          <Button primary icon={pattern ? Check : Save} onClick={() => onAnswer("save")}>
            {pattern ? t.askTexApply : t.save}
          </Button>
        </div>
      </div>
    </div>
  );
}
