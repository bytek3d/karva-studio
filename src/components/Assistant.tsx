import { useCallback, useEffect, useRef, useState } from "react";
import { useSure } from "./AskDelete";
import { Check as Tick, Circle, LogIn, RefreshCw, Send, Square, Trash2, X } from "lucide-react";
import * as api from "../lib/api";
import { actionName, buildPrompt, type Host, MAX_ROUNDS, type Message, parseReply, perform, Refused, type Step } from "../lib/assistant";
import { fmt, useT } from "../lib/i18n";
import { Hint, SELECT } from "./controls";
import { Button, IconButton, Spinner } from "./ui";

function StepRow({ step }: { step: Step }) {
  const t = useT();
  const { state, note } = step;
  return (
    <li className="flex items-start gap-1.5 text-[12px]">
      <span className="mt-0.5 shrink-0">
        {state === "run" ? <Spinner size={13} /> : state === "ok" ? <Tick size={14} className="text-ok" /> : state === "fail" ? <X size={14} className="text-bad" /> : <Circle size={11} className="m-px text-muted" />}
      </span>
      <span className={`min-w-0 break-words ${state === "skip" || state === "wait" ? "text-muted" : ""}`}>
        {actionName(step.action, t)}
        {note && <span className={state === "fail" ? "text-bad" : "text-muted"}> · {note}</span>}
      </span>
    </li>
  );
}

/** Asistan paneli: kurulu yapay zekâ ajanıyla sohbet; ajanın istediği işlemleri programda yapar. Kapanınca sohbet kalır */
export function Assistant({ open, host, close }: { open: boolean; host: Host; close: () => void }) {
  const t = useT();
  const [agents, setAgents] = useState<api.Agent[] | null>(null);
  /** oturum açma penceresi açıldı, sonucu bekleniyor */
  const [signing, setSigning] = useState(false);
  const [agent, setAgent] = useState(() => localStorage.getItem("assistantAgent") ?? "");
  const sure = useSure();
  const [ask, setAsk] = useState(() => localStorage.getItem("assistantAsk") !== "0");
  const [chat, setChat] = useState<Message[]>([]);
  const [input, setInput] = useState("");
  const [running, setRunning] = useState<"think" | "act" | null>(null);
  const [error, setError] = useState("");
  /** süren isteğin numarası: durdurulunca değişir */
  const turn = useRef(0);
  const list = useRef<HTMLDivElement>(null);
  const box = useRef<HTMLTextAreaElement>(null);
  const askRef = useRef(ask);
  askRef.current = ask;

  const scan = useCallback(async (quiet = false) => {
    if (!quiet) setAgents(null);
    const l = await api.assistantList().catch((): api.Agent[] => []);
    setAgents(l);
    setAgent((a) => (l.some((x) => x.id === a && x.state !== "app") ? a : (l.find((x) => x.state !== "app")?.id ?? "")));
  }, []);
  const cur = agents?.find((a) => a.id === agent);
  const ready = cur?.state === "ready";
  // giriş tamamlanınca kendiliğinden hazır olsun
  useEffect(() => {
    if (!signing) return;
    if (cur?.state !== "login") return setSigning(false);
    const id = window.setTimeout(() => scan(true), 3000);
    return () => window.clearTimeout(id);
  }, [signing, agents, cur, scan]);
  const signIn = () => {
    setError("");
    api
      .assistantLogin(agent)
      .then(() => setSigning(true))
      .catch((e) => setError(String(e)));
  };
  useEffect(() => {
    if (open && !agents) scan();
    if (open) box.current?.focus();
  }, [open]);
  useEffect(() => {
    list.current?.scrollTo({ top: list.current.scrollHeight });
  }, [chat, running, error, open]);

  const stop = () => {
    turn.current++;
    api.assistantStop().catch(() => {});
    host.cancel();
    setRunning(null);
  };

  const send = async (text: string) => {
    text = text.trim();
    if (!text || running || !ready) return;
    const me = ++turn.current;
    const gone = () => me !== turn.current;
    let now: Message[] = [...chat, { who: "user", text }];
    const show = (x: Message[]) => {
      now = x;
      setChat(x);
    };
    show(now);
    setInput("");
    setError("");
    try {
      for (let k = 0; ; k++) {
        setRunning("think");
        const raw = await api.assistantAsk(agent, buildPrompt(host, now, t));
        if (gone()) return;
        const { say, actions } = parseReply(raw);
        const steps: Step[] = actions.map((action) => ({ action, state: "wait" }));
        show([...now, { who: "agent", text: say, steps }]);
        if (!steps.length) return;
        setRunning("act");
        const mark = (i: number, state: Step["state"], note?: string, data?: string) => {
          steps[i] = { ...steps[i], state, note, data };
          show([...now.slice(0, -1), { who: "agent", text: say, steps: [...steps] }]);
        };
        let refused = false;
        for (let i = 0; i < steps.length; i++) {
          mark(i, "run");
          try {
            const { note, data } = await perform(host, steps[i].action, askRef.current, t);
            if (gone()) return mark(i, "skip");
            mark(i, "ok", note || undefined, data);
          } catch (e) {
            refused = e instanceof Refused;
            mark(i, refused ? "skip" : "fail", e instanceof Error ? e.message : String(e));
            for (let j = i + 1; j < steps.length; j++) mark(j, "skip");
            break;
          }
        }
        if (gone()) return;
        const word = { ok: "yapıldı", fail: "HATA", skip: "yapılmadı", wait: "yapılmadı", run: "yapılmadı" };
        show([...now, { who: "result", text: (refused ? "Kullanıcı önizlemede vazgeçti. " : "") + steps.map((s, i) => `${i + 1}. ${s.action.do}: ${word[s.state]}${s.data ?? s.note ? ` (${s.data ?? s.note})` : ""}`).join("; ") }]);
        if (refused) return;
        if (k + 1 >= MAX_ROUNDS) return show([...now, { who: "agent", text: t.asLimit }]);
      }
    } catch (e) {
      if (gone()) return;
      setError(String(e));
      // oturum kapanmış olabilir
      scan(true);
    } finally {
      if (!gone()) setRunning(null);
    }
  };

  return (
    <aside aria-label={t.asTitle} className={`z-10 w-[320px] shrink-0 flex-col border-l border-line bg-panel ${open ? "flex" : "hidden"}`}>
      <div className="flex items-center gap-1 border-b border-line py-1.5 pr-1.5 pl-3">
        <h3 className="flex-1 font-semibold">{t.asTitle}</h3>
        <IconButton icon={Trash2} size={15} label={t.asClear} disabled={!chat.length || !!running} onClick={async () => (await sure(t.asClear, t.asTitle)) && (setChat([]), setError(""))} />
        <IconButton icon={X} size={16} label={t.close} onClick={close} />
      </div>

      <div ref={list} className="min-h-0 flex-1 space-y-3 overflow-y-auto p-3 text-[13px]" aria-live="polite">
        {cur?.state === "login" && (
          <div className="space-y-2 rounded border border-line bg-panel2 p-2.5">
            <p>{fmt(t.asLogin, { a: cur.name })}</p>
            <div className="flex items-center gap-2">
              <Button primary icon={LogIn} onClick={signIn}>
                {t.asSignIn}
              </Button>
              {signing && <Spinner size={14} />}
            </div>
            {signing && <Hint>{t.asSigning}</Hint>}
          </div>
        )}
        {agents && !cur && (
          <div className="space-y-2">
            <p>{t.asNone}</p>
            <Button icon={RefreshCw} onClick={() => scan()}>
              {t.asRescan}
            </Button>
          </div>
        )}
        {ready && !chat.length && (
          <>
            <p>{t.asIntro}</p>
            <div className="space-y-1.5">
              <div className="text-[11px] font-semibold uppercase tracking-wider text-muted">{t.asExamples}</div>
              {[t.asEx1, t.asEx2, t.asEx3, t.asEx4, t.asEx5].map((x) => (
                <button key={x} type="button" onClick={() => (setInput(x), box.current?.focus())} className="block w-full rounded border border-line bg-panel2 px-2.5 py-1.5 text-left text-[12.5px] hover:border-accent/60">
                  {x}
                </button>
              ))}
            </div>
            <Hint>{t.asPrivacy}</Hint>
          </>
        )}
        {chat.map((m, i) =>
          m.who === "result" ? null : m.who === "user" ? (
            <div key={i} className="ml-8 rounded-lg bg-accent/15 px-3 py-2 break-words whitespace-pre-wrap select-text">
              {m.text}
            </div>
          ) : (
            <div key={i} className="space-y-1.5">
              {m.text && <div className="break-words whitespace-pre-wrap select-text">{m.text}</div>}
              {!!m.steps?.length && (
                <ul className="space-y-1 rounded border border-line bg-panel2 px-2.5 py-2">
                  {m.steps.map((s, k) => (
                    <StepRow key={k} step={s} />
                  ))}
                </ul>
              )}
            </div>
          )
        )}
        {running && (
          <div className="flex items-center gap-2 text-[12px] text-muted">
            {running === "think" && <Spinner size={14} />}
            {running === "think" ? t.asThinking : ask ? t.asWaiting : ""}
          </div>
        )}
        {error && <p className="break-words text-[12.5px] text-bad select-text">{error}</p>}
      </div>

      <form
        className="space-y-2 border-t border-line p-3"
        onSubmit={(e) => {
          e.preventDefault();
          send(input);
        }}
      >
        <textarea
          ref={box}
          aria-label={t.asInput}
          placeholder={t.asInput}
          value={input}
          rows={3}
          maxLength={2000}
          disabled={!ready}
          onChange={(e) => setInput(e.target.value)}
          onKeyDown={(e) => {
            if (e.key !== "Enter" || e.shiftKey || e.nativeEvent.isComposing) return;
            e.preventDefault();
            send(input);
          }}
          className="w-full resize-none rounded border border-line bg-panel2 px-2.5 py-1.5 text-[13px] text-fg outline-none placeholder:text-muted focus:border-accent"
        />
        <div className="flex items-center gap-2">
          <select
            aria-label={t.asAgent}
            title={t.asAgent}
            className={`${SELECT} min-w-0 flex-1`}
            value={agent}
            disabled={!cur || !!running}
            onChange={(e) => {
              setAgent(e.target.value);
              setSigning(false);
              setError("");
              localStorage.setItem("assistantAgent", e.target.value);
            }}
          >
            {!agents && <option value={agent}>{t.loading}</option>}
            {agents?.map((a) => (
              <option key={a.id} value={a.id} disabled={a.state === "app"}>
                {a.name}
                {a.state === "login" ? ` (${t.asNeedLogin})` : a.state === "app" ? ` (${t.asOnlyApp})` : ""}
              </option>
            ))}
          </select>
          <IconButton icon={RefreshCw} size={14} label={t.asRescan} disabled={!agents || !!running} onClick={() => scan()} />
          {running ? (
            <Button icon={Square} onClick={stop}>
              {t.asStop}
            </Button>
          ) : (
            <Button primary icon={Send} disabled={!ready || !input.trim()} onClick={() => send(input)}>
              {t.asSend}
            </Button>
          )}
        </div>
        <label className="flex items-center gap-2 text-[12px]" title={t.asAskTip}>
          <input
            type="checkbox"
            checked={ask}
            onChange={(e) => {
              setAsk(e.target.checked);
              localStorage.setItem("assistantAsk", e.target.checked ? "1" : "0");
            }}
          />
          {t.asAsk}
        </label>
      </form>
    </aside>
  );
}
