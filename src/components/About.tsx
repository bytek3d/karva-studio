import { type CSSProperties, type PointerEvent, useEffect, useRef } from "react";
import { Code2, MapPin, Scale, X } from "lucide-react";
import * as api from "../lib/api";
import { useT } from "../lib/i18n";
import logo from "../assets/logo-big.png";
import { Button, MakerLogo, PLACE } from "./ui";

/** Talaşlar: yer, boy, gecikme ve süre sabit dizilimden gelir, her açılışta aynı */
const CHIPS = Array.from({ length: 22 }, (_, i) => ({ left: (i * 37) % 100, size: 3 + ((i * 5) % 6), delay: -((i * 1.7) % 9), time: 6 + ((i * 3) % 6), blue: i % 3 === 0 }));

/** Hakkında penceresi. Bilerek hareketli (kullanıcı isteği); renkler uygulamanın yeşili ve ByTEK mavisi (index.css `.about`) */
export function About({ version, close, notify }: { version: string; close: () => void; notify: (t: string, bad?: boolean) => void }) {
  const t = useT();
  const card = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const key = (e: KeyboardEvent) => {
      e.stopImmediatePropagation();
      if (e.key === "Escape") close();
    };
    window.addEventListener("keydown", key, true);
    return () => window.removeEventListener("keydown", key, true);
  }, [close]);
  // kart fareye doğru hafifçe eğilir
  const tilt = (e: PointerEvent) => {
    const r = card.current!.getBoundingClientRect();
    card.current!.style.setProperty("--rx", `${((e.clientY - r.top) / r.height - 0.5) * -7}deg`);
    card.current!.style.setProperty("--ry", `${((e.clientX - r.left) / r.width - 0.5) * 7}deg`);
  };
  const level = () => ["--rx", "--ry"].forEach((k) => card.current?.style.setProperty(k, "0deg"));
  const go = (p: Parameters<typeof api.openPage>[0]) => api.openPage(p).catch((e) => notify(String(e), true));
  const step = (i: number) => ({ "--i": i }) as CSSProperties;
  return (
    <div className="about fixed inset-0 z-50 grid place-items-center bg-black/60" onMouseDown={close}>
      <div ref={card} role="dialog" aria-label={t.about} className="about-card" onMouseDown={(e) => e.stopPropagation()} onPointerMove={tilt} onPointerLeave={level}>
        <div className="about-in">
          <div className="about-glow" />
          {CHIPS.map((c, i) => (
            <i key={i} className="about-chip" style={{ left: `${c.left}%`, width: c.size, height: c.size, animationDelay: `${c.delay}s`, animationDuration: `${c.time}s`, background: c.blue ? "#2f7bff" : "var(--color-accent)" }} />
          ))}
          <button type="button" aria-label={t.close} title={t.close} onClick={close} className="absolute right-3 top-3 z-10 grid h-8 w-8 place-items-center rounded-md text-muted hover:bg-panel2 hover:text-fg">
            <X size={17} />
          </button>
          <div className="relative flex flex-col items-center px-8 pb-5 pt-7 text-center">
            <div className="about-logo">
              <img src={logo} width={132} height={132} alt="" draggable={false} />
            </div>
            <h2 className="about-name about-rise mt-4 text-[34px] font-bold leading-tight tracking-tight" style={step(1)}>
              Karva Studio
            </h2>
            <div className="about-rise mt-1 rounded-full border border-line bg-panel2 px-3 py-0.5 text-[12px] font-semibold text-accent" style={step(2)}>
              {version}
            </div>
            <p className="about-rise mt-3 text-muted" style={step(3)}>
              {t.aboutLine}
            </p>
            <button type="button" title="ByTEK" onClick={() => go("maker")} className="about-maker about-rise mt-6" style={step(4)}>
              <MakerLogo height={42} />
            </button>
            <div className="about-rise mt-2 text-[12.5px] font-medium" style={step(5)}>
              {t.madeBy}
            </div>
            <div className="about-rise mt-1 flex items-center gap-1.5 text-[12.5px] text-muted" style={step(6)}>
              <MapPin size={14} className="about-pin text-accent" />
              {PLACE}
            </div>
            <div className="about-rise mt-6 flex gap-2" style={step(7)}>
              <Button icon={Code2} onClick={() => go("app")}>
                {t.aboutSource}
              </Button>
              <Button icon={Scale} onClick={() => go("license")}>
                {t.aboutLicense}
              </Button>
            </div>
            <div className="about-rise mt-4 text-[11px] leading-relaxed text-muted" style={step(8)}>
              © 2026 ByTEK · PolyForm Noncommercial 1.0.0
              <br />
              {t.aboutFree}
            </div>
          </div>
        </div>
      </div>
    </div>
  );
}
