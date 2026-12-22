import { DiskGauge } from "../components/gauges";
import { Harbor } from "../components/Harbor";
import { Yolo } from "../components/controls";
import { rich, useI18n } from "../i18n";
import { lineBytes, mood } from "../lib/state";
import type { Line } from "../lib/types";
import { openDialog, openTab, runNow, useCore } from "../store";

const COLOR = { idle: "--good", low: "--warn", critical: "--crit", running: "--accent", done: "--good" };

export function Overview() {
  const core = useCore();
  const { t, gb, num, unit, pct, gain, when, exit } = useI18n();
  const a = core.settings.autopilot;
  const st = mood(core);
  const d = core.disk;
  const rule = (line: Line) => {
    const mode = line === "low" ? a.lowMode : a.criticalMode;
    const v = { line: pct(line === "low" ? a.lowPct : a.criticalPct), gb: gb(lineBytes(core, line), 0), agent: core.agentName };
    const key = mode === "ask" ? (line === "low" ? "rule.askLow" : "rule.askCritical") : mode === "off" ? "rule.off" : a.consent ? "rule.run" : "rule.runBlocked";
    return rich(t(key, v));
  };
  const last = core.runs[0];
  const off = a.lowMode === "off" && a.criticalMode === "off";
  return (
    <div className="home">
      <div className="harbor">
        <Harbor room={d ? d.free / (d.total * 0.4) : 1} mood={st} />
        <div className="free" id="h-free">
          <b>{d ? num(d.free / 1e9) : "–"}</b> <span className="muted">{d && t("home.freeOf", { unit, total: num(d.total / 1e9, 0) })}</span>
        </div>
        <span className="state" id="h-state" style={{ color: core.diskError ? "var(--crit)" : `var(${COLOR[st]})` }}>{t(core.diskError ? "state.error" : `state.${st}`)}</span>
      </div>
      <div className="rules">
        <h2>{core.run ? t("run.active", { agent: core.run.agentName }) : t(off ? "home.off" : "home.on", { agent: core.agentName })}</h2>
        {core.elevated && <p className="consent small">{t("home.elevated")}</p>}
        <div className="rule"><span className="dot y" /><p>{rule("low")}</p></div>
        <div className="rule"><span className="dot r" /><p>{rule("critical")}</p></div>
        <div className="row">
          {core.run ? <button className="btn primary" id="h-watch" onClick={() => openDialog({ kind: "live" })}>{t("act.watch")}</button> : <button className="btn primary" id="h-run" disabled={core.elevated} onClick={() => void runNow()}>{t("act.clean")}</button>}
          <button className="btn" onClick={() => openTab("auto")}>{t("act.edit")}</button>
        </div>
        {last ? (
          <button className="lastrun" id="h-last" onClick={() => openDialog({ kind: "run", id: last.id })}>
            <span><b>{t("home.last")}</b> <Yolo /><br /><span className="small muted">{when(last.startedAt)} · {last.agentName} · {exit(last.exit)}</span><br /><span className="open">{t("act.details")} ›</span></span>
            {last.freeAfter !== null && <b className="big">{gain(last.freeAfter - last.freeBefore)}</b>}
          </button>
        ) : <div className="lastrun small muted">{t("home.none")}</div>}
      </div>
      <DiskGauge core={core} />
    </div>
  );
}
