import { useEffect, useState } from "react";
import { Modal, Yolo } from "../components/controls";
import { CategoryBars } from "../components/gauges";
import { Message } from "../components/Message";
import { Transcript } from "../components/Transcript";
import { rich, useI18n, type Key } from "../i18n";
import { call, send } from "../lib/api";
import type { TLine } from "../lib/types";
import { openDialog, patch, runNow, useCore, useStore } from "../store";

const close = () => openDialog(null);

function Consent({ thenRun }: { thenRun: boolean }) {
  const core = useCore();
  const { t } = useI18n();
  const [ok, setOk] = useState(false);
  // Agree to exactly what is on screen, even if it changes elsewhere.
  const [shown] = useState({ agent: core.settings.autopilot.agent, flag: core.consentFlag, name: core.agentName });
  const allow = async () => {
    try {
      await call("accept_yolo", { agent: shown.agent, flag: shown.flag });
      close();
      if (thenRun) void runNow();
    } catch {
      close();
    }
  };
  return (
    <Modal close={close}>
      <h2 id="dlg-h">{t("cs.title")}</h2>
      <p>{rich(t(shown.agent === "deepseek" ? "cs.startsConfig" : "cs.starts", { agent: shown.name, flag: shown.flag }))}</p>
      <ul>{(["cs.1", "cs.2", "cs.3", "cs.4", "cs.5"] as const).map((k) => <li key={k}>{rich(t(k))}</li>)}</ul>
      <label className="ack"><input type="checkbox" id="ack" checked={ok} onChange={(e) => setOk(e.target.checked)} /><span>{t("cs.ack")}</span></label>
      <div className="row end">
        <button className="btn" onClick={close}>{t("act.cancel")}</button>
        <button className="btn danger" id="allow" disabled={!ok} onClick={() => void allow()}>{t(thenRun ? "cs.allowRun" : "cs.allow")}</button>
      </div>
    </Modal>
  );
}

function Meter({ before, after, now }: { before: number; after: number | null; now: boolean }) {
  const { t, gb, gain } = useI18n();
  return (
    <div className="meter">
      <div><span className="small muted">{t("run.before")}</span><b>{gb(before)}</b></div>
      <div><span className="small muted">{t(now ? "run.now" : "run.after")}</span><b>{after === null ? "–" : gb(after)}</b></div>
      <div><span className="small muted">{t("run.freed")}</span><b className={after !== null && after > before ? "up" : undefined}>{after === null ? "–" : gain(after - before)}</b></div>
    </div>
  );
}

const PROBLEM: Record<string, Key> = { no_consent: "reply.consent", other_agent: "reply.other", agent_missing: "reply.missing", busy: "reply.busy" };

/** A run ends when the agent stops talking, also when it asked something. The
 * answer starts a new run in the same conversation. */
function Reply({ id, agent }: { id: string; agent: string }) {
  const { t } = useI18n();
  const [text, setText] = useState("");
  const [problem, setProblem] = useState<Key | null>(null);
  const [sending, setSending] = useState(false);
  const submit = async () => {
    if (!text.trim() || sending) return;
    setSending(true);
    try {
      await call("reply_run", { id, text });
      openDialog({ kind: "live" });
    } catch (e) {
      setProblem(PROBLEM[String(e)] ?? "reply.failed");
      setSending(false);
    }
  };
  return (
    <form className="reply" onSubmit={(e) => { e.preventDefault(); void submit(); }}>
      <label htmlFor="reply" className="small">{t("reply.label", { agent })}</label>
      <div className="row">
        <textarea id="reply" rows={2} value={text} onChange={(e) => { setText(e.target.value); setProblem(null); }} onKeyDown={(e) => { if (e.key === "Enter" && !e.shiftKey && !e.nativeEvent.isComposing) { e.preventDefault(); void submit(); } }} />
        <button className="btn primary" id="reply-send" disabled={!text.trim() || sending}>{t("reply.send")}</button>
      </div>
      {problem && <p className="warn" id="reply-problem" role="alert">{t(problem, { agent })}</p>}
    </form>
  );
}

function Live() {
  const core = useCore();
  const { t, gb, why } = useI18n();
  const r = core.run;
  if (!r) return null;
  return (
    <Modal close={close} big>
      <div className="row between"><h2 id="dlg-h">{t("run.active", { agent: r.agentName })}</h2><Yolo>{t("yolo.mode")}</Yolo></div>
      <p className="small muted">{t("run.info", { why: why(r), free: gb(r.freeBefore), min: r.limitMin })}</p>
      <Meter before={r.freeBefore} after={core.disk?.free ?? null} now />
      <CategoryBars of={r.categories} />
      <Transcript lines={r.lines} live empty={t(r.phase === "preparing" ? "run.preparing" : "run.waiting")} />
      <div className="row end">
        <button className="btn" onClick={close}>{t("act.hide")}</button>
        <button className="btn danger" id="stop" disabled={r.phase === "stopping"} onClick={() => send("stop_run")}>{t(r.phase === "stopping" ? "run.stopping" : "act.stopAgent")}</button>
      </div>
    </Modal>
  );
}

function Detail({ id }: { id: string }) {
  const core = useCore();
  const { t, when, dur, exit, why } = useI18n();
  const r = core.runs.find((x) => x.id === id);
  const [lines, setLines] = useState<TLine[] | null>(null);
  const [next, setNext] = useState<number | null>(null);
  const [copied, setCopied] = useState(false);
  useEffect(() => {
    let on = true;
    void call("get_run", { id, from: 0 }).then((p) => on && (setLines(p.lines), setNext(p.next)), () => on && setLines([]));
    return () => void (on = false);
  }, [id]);
  if (!r) return null;
  const more = async () => {
    const p = await call("get_run", { id, from: next! });
    setLines([...(lines ?? []), ...p.lines]);
    setNext(p.next);
  };
  const copy = async () => {
    // Everything, not only the pages that were opened.
    let all = lines ?? [];
    for (let from = next; from !== null; ) {
      const p = await call("get_run", { id, from });
      all = [...all, ...p.lines];
      from = p.next;
    }
    await navigator.clipboard.writeText(all.map((l) => l.text).join("\n"));
    setCopied(true);
  };
  const fresh = Date.now() / 1000 - (r.endedAt ?? 0) < 60;
  return (
    <Modal close={close} big>
      <div className="row between"><h2 id="dlg-h">{fresh ? t(r.exit === "done" ? "run.finished" : "run.stoppedTitle") : when(r.startedAt)}</h2><Yolo>{t("yolo.mode")}</Yolo></div>
      <p className="small muted">{[r.agentName, why(r), r.endedAt && dur(r.endedAt - r.startedAt), exit(r.exit)].filter(Boolean).join(" · ")}</p>
      {r.error && <p className="consent small" id="run-error">{r.error}</p>}
      <Meter before={r.freeBefore} after={r.freeAfter} now={false} />
      <CategoryBars of={r.categories} />
      <Transcript lines={lines ?? []} empty={lines ? t("run.empty") : "…"} />
      {r.lastWords && <div className="words" id="last-words" tabIndex={0} role="group" aria-label={t("run.lastWords", { agent: r.agentName })}><b className="small">{t("run.lastWords", { agent: r.agentName })}</b><Message text={r.lastWords} /></div>}
      {r.session && !core.run && <Reply id={id} agent={r.agentName} />}
      <div className="row end">
        {next !== null && <button className="btn ghost" onClick={() => void more()}>{t("run.more")}</button>}
        <button className="btn" id="copy" disabled={!lines?.length} onClick={() => void copy()}>{t(copied ? "act.copied" : "act.copy")}</button>
        <button className="btn primary" onClick={close}>{t("act.close")}</button>
      </div>
    </Modal>
  );
}

function News() {
  const { t } = useI18n();
  const done = () => {
    patch({ migratedFromV1: false });
    close();
  };
  return (
    <Modal close={done}>
      <h2 id="dlg-h">{t("news.title")}</h2>
      <p>{t("news.intro")}</p>
      <ul>{(["news.1", "news.2", "news.3", "news.4"] as const).map((k) => <li key={k}>{rich(t(k))}</li>)}</ul>
      <div className="row end"><button className="btn primary" id="news-ok" onClick={() => { done(); useStore.setState({ tab: "auto" }); }}>{t("news.ok")}</button></div>
    </Modal>
  );
}

export function Dialogs() {
  const d = useStore((s) => s.dialog);
  switch (d?.kind) {
    case "consent": return <Consent thenRun={d.thenRun} />;
    case "live": return <Live />;
    case "run": return <Detail key={d.id} id={d.id} />;
    case "news": return <News />;
    default: return null;
  }
}
