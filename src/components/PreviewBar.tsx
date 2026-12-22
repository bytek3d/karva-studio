import { Check, Eye, X } from "lucide-react";
import { useT } from "../lib/i18n";
import { Button } from "./ui";

export interface Shown {
  /** üçgen sayısı: önce, sonra */
  faces: [number, number];
  report: string;
  /** önizleme yerine özgün model görünüyor */
  before: boolean;
}

/** İşlemin sonucu gösterilirken: uygula, vazgeç, öncesiyle karşılaştır. Model uygulanana kadar değişmez */
export function PreviewBar({ shown, beside, compare, cancel, apply }: { shown: Shown; /** solda araç paneli açık: üstüne binmesin */ beside: boolean; compare: (before: boolean) => void; cancel: () => void; apply: () => void }) {
  const t = useT();
  const [a, b] = shown.faces;
  return (
    <div className={`pointer-events-none absolute right-[130px] bottom-16 z-10 flex justify-center ${beside ? "left-[324px]" : "left-[130px]"}`}>
    <div role="region" aria-label={t.pvTitle} className="glass pointer-events-auto flex max-w-full flex-wrap items-center justify-center gap-x-3 gap-y-1.5 rounded-xl border-accent px-4 py-2 whitespace-nowrap shadow-lg">
      <div className="min-w-[210px] flex-1 leading-tight">
        <div className="font-semibold text-accent">{shown.before ? t.pvBefore : t.pvTitle}</div>
        <div className="truncate text-[11.5px] text-muted tabular-nums">
          {shown.report || t.pvUnchanged}
          {!shown.report && a !== b && ` · ${a.toLocaleString()} → ${b.toLocaleString()} ${t.triangles.toLowerCase()}`}
        </div>
      </div>
      <Button icon={Eye} onClick={() => compare(!shown.before)}>
        {shown.before ? t.pvAfterBtn : t.pvBeforeBtn}
      </Button>
      <Button icon={X} onClick={cancel}>
        {t.cancel}
      </Button>
      <Button primary icon={Check} onClick={apply}>
        {t.apply}
      </Button>
    </div>
    </div>
  );
}
