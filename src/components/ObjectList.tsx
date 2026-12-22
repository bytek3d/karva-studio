import { Plus, Trash2 } from "lucide-react";
import { useT } from "../lib/i18n";
import { isCloud, type ObjectInfo } from "../lib/api";
import { fmtGrams, printGrams } from "../lib/format";
import { IconButton } from "./ui";

/** Tabladaki modeller: tıklayınca seçilir; araçlar seçili modele, "Hepsi" seçiliyken tümüne uygulanır */
export function ObjectList({ objects, selected, select, add, remove }: { objects: ObjectInfo[]; selected: number | null; select: (i: number | null) => void; add: () => void; remove: (i: number) => void }) {
  const t = useT();
  const many = objects.length > 1;
  const row = (on: boolean) => `flex h-7 w-full items-center gap-2 rounded px-2 text-left text-[12.5px] ${on ? "bg-accent/20 text-accent" : "hover:bg-panel2"}`;
  return (
    <section className="mb-4">
      <div className="mb-1 flex items-center justify-between">
        <h3 className="text-[11px] font-semibold uppercase tracking-wider text-muted">
          {t.models} ({objects.length})
        </h3>
        <IconButton icon={Plus} size={16} label={t.addModel} onClick={add} />
      </div>
      {many && (
        <button type="button" onClick={() => select(null)} className={row(selected === null)}>
          {t.allModels}
        </button>
      )}
      <div className="max-h-[220px] overflow-y-auto">
        {objects.map((o, i) => (
          <div key={i} className="flex items-center">
            <button type="button" title={o.name} onClick={() => select(i)} className={row(selected === i)}>
              <span className="min-w-0 flex-1 truncate">{o.name}</span>
              <span className="text-[11px] whitespace-nowrap text-muted tabular-nums">{isCloud(o.stats) ? t.points : fmtGrams(printGrams(o.stats.area, o.stats.volume))}</span>
            </button>
            {many && <IconButton icon={Trash2} size={14} label={`${t.removeModel}: ${o.name}`} onClick={() => remove(i)} />}
          </div>
        ))}
      </div>
      {many && <p className="mt-1 text-[11.5px] text-muted">{t.hintSelect}</p>}
    </section>
  );
}
