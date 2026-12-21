import { useEffect, useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { Yolo } from "../components/controls";
import { useI18n, useNote } from "../i18n";
import { send } from "../lib/api";
import { lineBytes } from "../lib/state";
import { runFromPopover, useCore } from "../store";
import { UpdateChip } from "./UpdateChip";

const open = (view: string) => send("open_main", { view });

function Elapsed({ since, limit }: { since: number; limit: number }) {
  const { t, dur } = useI18n();
  const [, tick] = useState(0);
  useEffect(() => {
    const id = setInterval(() => tick((n) => n + 1), 1000);
    return () => clearInterval(id);
  }, []);
  return <>{t("pop.elapsed", { dur: dur(Math.floor(Date.now() / 1000 - since)), min: limit })}</>;
}

export function Popover() {
  const core = useCore();
  const { t, gb, gain, pct, time, dur, mode } = useI18n();
  const box = useRef<HTMLDivElement>(null);
  const { trigger: tr, run, disk, settings: { autopilot: a } } = core;
  const note = useNote(tr.note);
  useLayoutEffect(() => {
    const ro = new ResizeObserver(() => box.current && send("fit_popover", { height: box.current.offsetHeight }));
    ro.observe(box.current!);
    const esc = (e: KeyboardEvent) => e.key === "Escape" && send("close_popover");
    document.addEventListener("keydown", esc);
    return () => {
      ro.disconnect();
      document.removeEventListener("keydown", esc);
    };
  }, []);
  const flash = core.runs.find((r) => r.id === core.flash);
  const runBtn = (label: string, id = "p-run") => <button className="btn primary" id={id} disabled={core.elevated} onClick={() => void runFromPopover()}>{label}</button>;

  let body: ReactNode;
  if (run) {
    body = (
      <>
        <div className="alert plain">
          <b>{t("run.active", { agent: run.agentName })} <Yolo /></b>
          <span className="small">{t("pop.freed")} <b>{gain((disk?.free ?? run.freeBefore) - run.freeBefore)}</b> · <Elapsed since={run.startedAt} limit={run.limitMin} /></span>
        </div>
        <div className="btns">
          <button className="btn" id="p-watch" onClick={() => open("live")}>{t("act.watch")}</button>
          <button className="btn danger" id="p-stop" disabled={run.phase === "stopping"} onClick={() => send("stop_run")}>{t(run.phase === "stopping" ? "run.stopping" : "act.stop")}</button>
        </div>
      </>
    );
  } else if (tr.pending) {
    const c = tr.pending === "critical";
    const line = `${pct(c ? a.criticalPct : a.lowPct)} (${gb(lineBytes(core, tr.pending), 0)})`;
    body = (
      <div className={`alert ${c ? "r" : "y"}`}>
        <b>{t(c ? "ask.critical" : "ask.low")}</b>
        <span className="small">{t("pop.under", { free: gb(disk?.free ?? 0), line: t(`line.${tr.pending}`), at: line })} {note ?? t("ask.body", { agent: core.agentName })}</span>
        <div className="btns">
          {runBtn(t("act.runNow"))}
          <button className="btn" id="p-snooze" onClick={() => { send("snooze", { hours: 1 }); send("close_popover"); }}>{t("act.snooze")}</button>
          <button className="btn ghost" id="p-dismiss" onClick={() => { send("dismiss_pending"); send("close_popover"); }}>{t("act.notNow")}</button>
        </div>
      </div>
    );
  } else if (flash) {
    body = (
      <div className="alert g">
        <b>{t("nt.freed", { gb: gb(Math.max(0, (flash.freeAfter ?? 0) - flash.freeBefore)) })}</b>
        <span className="small">{t("pop.finished", { agent: flash.agentName, dur: dur((flash.endedAt ?? 0) - flash.startedAt) })}</span>
        <div className="btns"><button className="btn" onClick={() => open(`run:${flash.id}`)}>{t("pop.see")}</button></div>
      </div>
    );
  } else if (tr.snoozedUntil) {
    body = (
      <div className="alert plain">
        <b>{t("pop.snoozed", { time: time(tr.snoozedUntil) })}</b>
        <span className="small">{t("pop.snoozedNote")}</span>
        <div className="btns">{runBtn(t("pop.anyway"))}<button className="btn" id="p-unsnooze" onClick={() => send("cancel_snooze")}>{t("pop.unsnooze")}</button></div>
      </div>
    );
  } else {
    body = (
      <>
        <p className="small muted">{t("pop.idle", { agent: core.agentName, low: pct(a.lowPct), lowMode: mode(a.lowMode).toLowerCase(), critical: pct(a.criticalPct), criticalMode: mode(a.criticalMode).toLowerCase() })}</p>
        <div className="btns">{runBtn(t("act.clean"))}</div>
      </>
    );
  }
  return (
    <div className="pop" ref={box}>
      <div>
        <span className="small muted">{core.volume}{disk && ` · ${t("pop.free", { pct: pct(Math.round((disk.free / disk.total) * 100)) })}`}</span>
        <div className="gb">{disk ? gb(disk.free) : "–"} <span className="small muted">{t(core.diskError ? "state.error" : "pop.freeWord")}</span></div>
      </div>
      {body}
      <hr />
      <div className="links">
        <button id="p-open" onClick={() => open("home")}>{t("act.open")}</button>
        <button id="p-auto" onClick={() => open("auto")}>{t("act.settings")}</button>
        <UpdateChip />
      </div>
    </div>
  );
}
