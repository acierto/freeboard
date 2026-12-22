import { Yolo } from "../components/controls";
import { RunsChart } from "../components/gauges";
import { useI18n } from "../i18n";
import { byDay } from "../lib/state";
import { openDialog, useCore } from "../store";

export function RunsView() {
  const core = useCore();
  const { t, when, weekday, gain, gb, dur, exit, why } = useI18n();
  const now = Date.now() / 1000;
  const days = byDay(core.oldRuns);
  const cls = (g: number) => `gain${g < 5e8 ? " zero" : ""}`;
  return (
    <>
      <RunsChart core={core} />
      <div className="runs">
        {core.run && (
          <button className="runrow" id="r-live" onClick={() => openDialog({ kind: "live" })}>
            <span><b>{t("run.active", { agent: core.run.agentName })}</b><br /><span className="small muted">{why(core.run)}</span></span>
            <span className="open">{t("act.watch")} ›</span>
          </button>
        )}
        {core.runs.map((r) => {
          const g = (r.freeAfter ?? r.freeBefore) - r.freeBefore;
          const old = r.startedAt < now - 30 * 86400;
          return (
            <button className="runrow" key={r.id} disabled={old} onClick={() => openDialog({ kind: "run", id: r.id })}>
              <span><b>{when(r.startedAt)}</b><br /><span className="small muted">{why(r)}</span></span>
              <span className={cls(g)}>{r.freeAfter === null ? "" : gain(g)}</span>
              <span className="meta"><Yolo />{[r.agentName, r.freeAfter !== null && `${gb(r.freeBefore)} → ${gb(r.freeAfter)}`, r.endedAt && dur(r.endedAt - r.startedAt), exit(r.exit)].filter(Boolean).join(" · ")}{!old && <span className="open">{t("act.details")} ›</span>}</span>
            </button>
          );
        })}
      </div>
      <p className="small muted foot">{t(core.runs.length ? "runs.kept" : "runs.none")}</p>
      {core.oldRuns.length > 0 && (
        <details className="prev">
          <summary>{t("runs.before", { gb: gain(days.reduce((sum, d) => sum + d.gain, 0)) })}</summary>
          <ul className="old">{days.map((d) => <li key={d.at}><span>{weekday(d.at)} · {t(d.n === 1 ? "runs.one" : "runs.many", { n: d.n })}</span><b>{gain(d.gain)}</b></li>)}</ul>
        </details>
      )}
    </>
  );
}
