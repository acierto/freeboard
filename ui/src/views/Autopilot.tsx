import { useEffect, useRef, useState } from "react";
import { Dropdown, NumberField, Seg, Switch, Yolo } from "../components/controls";
import { LineGauge } from "../components/gauges";
import { PromptEditor, VARS } from "../components/PromptEditor";
import { rich, useI18n, type Key } from "../i18n";
import { call, send } from "../lib/api";
import { moveLine } from "../lib/state";
import type { AgentKind, Language, Line, Mode } from "../lib/types";
import { openDialog, patch, useCore, useStore } from "../store";
import { UpdateChip } from "./UpdateChip";

function Section({ title, note, children }: { title: Key; note: Key; children: React.ReactNode }) {
  const { t } = useI18n();
  return (
    <section className="sec" aria-label={t(title)}>
      <div><h3>{t(title)}</h3><p className="muted">{t(note)}</p></div>
      <div>{children}</div>
    </section>
  );
}

/** Text saved a moment after typing stops, and always when leaving. */
function useSaved(save: (v: string) => void) {
  const pending = useRef<{ v: string; timer: ReturnType<typeof setTimeout> } | null>(null);
  const fn = useRef(save);
  fn.current = save;
  const flush = () => {
    if (!pending.current) return;
    clearTimeout(pending.current.timer);
    fn.current(pending.current.v);
    pending.current = null;
  };
  useEffect(() => flush, []);
  return {
    flush,
    set: (v: string) => {
      if (pending.current) clearTimeout(pending.current.timer);
      pending.current = { v, timer: setTimeout(flush, 500) };
    },
    drop: () => {
      if (pending.current) clearTimeout(pending.current.timer);
      pending.current = null;
    },
  };
}

function Agents() {
  const core = useCore();
  const { t } = useI18n();
  const a = core.settings.autopilot;
  const cur = core.agents.find((x) => x.id === a.agent);
  const [cmd, setCmd] = useState(a.customCommand);
  const saved = useSaved((v) => patch({ customCommand: v }));
  const [path, setPath] = useState("");
  const arrows = (e: React.KeyboardEvent, i: number) => {
    const d = { ArrowRight: 1, ArrowDown: 1, ArrowLeft: -1, ArrowUp: -1 }[e.key];
    if (!d) return;
    e.preventDefault();
    const n = core.agents[(i + d + core.agents.length) % core.agents.length];
    patch({ agent: n.id });
    document.getElementById(`agent-${n.id}`)?.focus();
  };
  const words = a.agent === "custom" ? cmd.trim().split(/\s+/) : (cur?.command ?? []);
  return (
    <>
      <div className="agents" role="radiogroup" aria-label={t("sec.agent")}>
        {core.agents.map((x, i) => (
          <button key={x.id} id={`agent-${x.id}`} className="agent" role="radio" aria-checked={x.id === a.agent} tabIndex={x.id === a.agent ? 0 : -1} onClick={() => patch({ agent: x.id })} onKeyDown={(e) => arrows(e, i)}>
            <b>{x.id === "custom" ? t("agent.custom") : x.name}</b>
            <span className={`st ${x.found || x.id === "custom" ? "ok" : "no"}`}>{x.id === "custom" ? t("agent.any") : x.found ? [t("agent.found"), x.version].filter(Boolean).join(" · ") : t("agent.missing")}</span>
            {x.bin && <code className="small muted">{x.bin}</code>}
          </button>
        ))}
        {!core.agents.length && <p className="muted">{t("agent.checking")}</p>}
      </div>
      {a.agent === "custom" && (
        <div className="custom">
          <label htmlFor="custom-cmd" className="small">{rich(t("agent.customHint"))}</label>
          <input id="custom-cmd" value={cmd} spellCheck={false} onChange={(e) => { setCmd(e.target.value); saved.set(e.target.value); }} onBlur={saved.flush} />
        </div>
      )}
      <div className="cmd" id="cmd" role="group" aria-label={t("agent.command")} tabIndex={0}>
        {"$ "}
        {words.map((w, i) => <span key={i} className={w === cur?.flag || /yolo|dangerous|--yes/.test(w) ? "flag" : undefined}>{w}{" "}</span>)}
      </div>
      <div className="small muted note" id="cmd-note">
        {cur && !cur.found && a.agent !== "custom" ? (
          <>
            <p>{rich(t("agent.install", { agent: cur.name, cmd: cur.install ?? "" }))}</p>
            <div className="row">
              <button className="btn slim" disabled={core.checking} onClick={() => send("detect_agents")}>{t(core.checking ? "agent.checking" : "agent.check")}</button>
              <input className="path" value={path} spellCheck={false} placeholder={core.settings.agentPaths[a.agent] ?? `/path/to/${cur.bin}`} aria-label={t("agent.path")} onChange={(e) => setPath(e.target.value)} />
              <button className="btn slim" disabled={!path.trim()} onClick={() => patch({ agentPaths: { ...core.settings.agentPaths, [a.agent]: path.trim() } as Partial<Record<AgentKind, string>> })}>{t("agent.usePath")}</button>
            </div>
          </>
        ) : (
          <p>{t(a.agent === "custom" ? (cur && !cur.found ? "agent.customMissing" : "agent.customNote") : a.agent === "deepseek" ? "agent.deepseek" : "agent.pink")}</p>
        )}
      </div>
    </>
  );
}

function Prompt() {
  const core = useCore();
  const { t, gb } = useI18n();
  const a = core.settings.autopilot;
  const measured = useStore((s) => s.measured);
  const [base, setBase] = useState({ value: a.prompt ?? core.defaultPrompt });
  const [text, setText] = useState(base.value);
  const [open, setOpen] = useState(false);
  const [preview, setPreview] = useState("");
  const insert = useRef<(s: string) => void>(() => {});
  const saved = useSaved((v) => patch({ prompt: v === core.defaultPrompt ? null : v }));
  useEffect(() => {
    if (!open) return;
    const id = setTimeout(() => void call("render_prompt", { template: text }).then(setPreview), 150);
    return () => clearTimeout(id);
  }, [open, text, measured, core.disk?.free, a.targetPct]);
  return (
    <>
      <PromptEditor text={base} label={t("prompt.aria")} bind={(f) => (insert.current = f)} change={(v) => { setText(v); saved.set(v); }} />
      <div className="chips" role="group" aria-label={t("prompt.insert")}>
        {VARS.map((v) => <button key={v} type="button" onClick={() => insert.current(`{${v}}`)}>{`{${v}}`}</button>)}
      </div>
      <div className="row">
        <button className="btn ghost" id="reset-prompt" disabled={text === core.defaultPrompt} onClick={() => { saved.drop(); setBase({ value: core.defaultPrompt }); setText(core.defaultPrompt); patch({ prompt: null }); }}>{t("prompt.reset")}</button>
        <span className="small muted target">
          {t("prompt.target")} <NumberField id="target" value={a.targetPct} min={a.lowPct + 0.5} max={60} step={0.5} label={t("prompt.targetAria")} set={(v) => patch({ targetPct: v })} /> {t("prompt.targetFree", { gb: gb(((core.disk?.total ?? 0) * a.targetPct) / 100, 0) })}
        </span>
      </div>
      <details className="prev" onToggle={(e) => setOpen(e.currentTarget.open)}><summary>{t("prompt.preview")}</summary><pre id="rendered" tabIndex={0}>{preview}</pre></details>
    </>
  );
}

function Protected() {
  const core = useCore();
  const { t } = useI18n();
  const list = core.settings.protectedExtra;
  const [path, setPath] = useState("");
  const [missing, setMissing] = useState(false);
  const input = useRef<HTMLInputElement>(null);
  const add = (e: React.FormEvent) => {
    e.preventDefault();
    if (!path.trim()) return;
    call("set_autopilot", { patch: { protectedExtra: [...list, path.trim()] } }).then(() => { setPath(""); setMissing(false); }, () => setMissing(true));
  };
  return (
    <>
      {!(core.settings.autopilot.prompt ?? core.defaultPrompt).includes("{protected}") && <p className="warn" role="status">{rich(t("keep.unused"))}</p>}
      {list.length > 0 && (
        <ul className="old keep">
          {list.map((f) => (
            <li key={f}><code>{f}</code><button className="btn slim" aria-label={t("keep.removeAria", { folder: f })} onClick={() => { patch({ protectedExtra: list.filter((x) => x !== f) }); input.current?.focus(); }}>{t("keep.remove")}</button></li>
          ))}
        </ul>
      )}
      <form className="note" onSubmit={add}>
        <div className="row">
          <input ref={input} id="keep-path" className="path" value={path} spellCheck={false} placeholder="~/…" aria-label={t("keep.path")} aria-invalid={missing} aria-describedby={missing ? "keep-error" : undefined} onChange={(e) => { setPath(e.target.value); setMissing(false); }} />
          <button className="btn slim" id="keep-add" disabled={!path.trim()}>{t("keep.add")}</button>
        </div>
        {missing && <p className="small" id="keep-error" role="alert">{t("keep.missing")}</p>}
        <p className="small muted">{t("keep.always")}</p>
      </form>
    </>
  );
}

function When() {
  const core = useCore();
  const { t, gb, pct, num, unit } = useI18n();
  const [inGb, setInGb] = useState(false);
  const a = core.settings.autopilot;
  const total = (core.disk?.total ?? 0) / 1e9;
  const row = (line: Line) => {
    const p = line === "low" ? a.lowPct : a.criticalPct;
    const mode = line === "low" ? a.lowMode : a.criticalMode;
    const u = inGb ? unit : "%";
    const hint: Key = mode === "ask" ? (line === "low" ? "when.askLow" : "when.askCritical") : mode === "off" ? "when.off" : a.consent ? "when.run" : "when.runBlocked";
    return (
      <div className="trig" key={line}>
        <div className="nm">
          <span className={`dot ${line === "low" ? "y" : "r"}`} />
          {t("when.under", { line: t(`line.${line}`) })}
          <NumberField id={`th-${line}`} value={inGb ? Number(((p / 100) * total).toFixed(1)) : p} min={inGb ? 1 : 0.5} max={inGb ? total / 2 : 50} step={inGb ? 1 : 0.5} label={`${t(`line.${line}`)}, ${u}`} set={(v) => patch(moveLine(a, line, inGb ? (v / total) * 100 : v))} />
          {u} <span className="eq">{inGb ? t("when.ofDisk", { pct: pct(p) }) : gb((p / 100) * total * 1e9)}</span>
        </div>
        <Seg<Mode> label={t("when.action", { line: t(`line.${line}`) })} value={mode} options={(["ask", "run", "off"] as const).map((m) => [m, t(`mode.${m}`)])} set={(m) => patch(line === "low" ? { lowMode: m } : { criticalMode: m })} />
        <p className="hint">{t(hint, { agent: core.agentName, h: num(a.cooldownH, 0) })}</p>
      </div>
    );
  };
  return (
    <>
      <LineGauge core={core} set={patch} />
      <div className="unit">{t("when.units")} <Seg label={t("when.units")} value={inGb ? "gb" : "pct"} options={[["pct", t("when.pct")], ["gb", unit]]} set={(v) => setInGb(v === "gb")} /></div>
      {row("low")}
      {row("critical")}
    </>
  );
}

const LANGS: [Language, string][] = [["en", "English"], ["nl", "Nederlands"], ["de", "Deutsch"], ["fr", "Français"], ["es", "Español"]];

export function AutopilotView() {
  const core = useCore();
  const { t, when } = useI18n();
  const { settings: s, settings: { autopilot: a } } = core;
  const hours = [1, 2, 6, 12, 24].map((n): [number, string] => [n, t(n === 1 ? "g.hour" : "g.hours", { n })]);
  const mins = [10, 20, 30, 45].map((n): [number, string] => [n, t("g.minutes", { n })]);
  return (
    <div className="auto">
      <Section title="sec.agent" note="sec.agentNote"><Agents /></Section>
      {/* A new language brings its own default prompt. */}
      <Section title="sec.prompt" note="sec.promptNote"><Prompt key={core.lang} /></Section>
      <Section title="sec.keep" note="sec.keepNote"><Protected /></Section>
      <Section title="sec.when" note="sec.whenNote"><When /></Section>
      <Section title="sec.guards" note="sec.guardsNote">
        <div className="guards">
          <div className="gl"><span aria-hidden="true">{t("g.limit")}</span><Dropdown id="g-time" label={t("g.limit")} value={a.limitMin} options={[...mins, [60, t("g.hour", { n: 1 })]]} set={(v) => patch({ limitMin: v })} /></div>
          <div className="gl"><span aria-hidden="true">{t("g.wait")}</span><Dropdown id="g-cool" label={t("g.wait")} value={a.cooldownH} options={hours} set={(v) => patch({ cooldownH: v })} /></div>
          <div className="gl"><Switch id="g-power" on={a.onlyOnPower} set={(v) => patch({ onlyOnPower: v })}>{t("g.power")}</Switch></div>
          <div className="gl"><Switch id="g-notify" on={a.notify} set={(v) => patch({ notify: v })}>{t("g.notify")}</Switch></div>
        </div>
      </Section>
      <Section title="sec.yolo" note="sec.yoloNote">
        <div className="consent" id="consent-box">
          {a.consent ? (
            <>
              <Yolo>{t("yolo.allowed")}</Yolo>
              <span className="small grow">{t("yolo.on", { agent: core.agentName, when: when(a.consent.at) })}</span>
              <button className="btn" id="revoke" onClick={() => send("revoke_yolo")}>{t("yolo.turnOff")}</button>
            </>
          ) : (
            <>
              <span className="small grow">{rich(t("yolo.off"))}</span>
              <button className="btn primary" id="review" onClick={() => openDialog({ kind: "consent", thenRun: false })}>{t("yolo.review")}</button>
            </>
          )}
        </div>
      </Section>
      <Section title="sec.general" note="sec.generalNote">
        <div className="guards">
          <div className="gl"><span aria-hidden="true">{t("gen.language")}</span><Dropdown id="g-lang" label={t("gen.language")} value={s.language} options={[["system", t("gen.system")], ...LANGS]} set={(v) => patch({ language: v })} /></div>
          <div className="gl"><span>{t("gen.version")}</span><UpdateChip /></div>
          <div className="gl"><Switch id="g-login" on={s.startAtLogin} set={(v) => patch({ startAtLogin: v })}>{t("gen.login")}</Switch></div>
          {core.os !== "windows" && <div className="gl"><Switch id="g-bar" on={s.menuBarFreeSpace} set={(v) => patch({ menuBarFreeSpace: v })}>{t("gen.bar")}</Switch></div>}
        </div>
      </Section>
    </div>
  );
}
