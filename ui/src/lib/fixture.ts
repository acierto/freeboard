// A made-up core for tests and screenshots: `?s=<state>` picks a situation,
// `lang`, `theme` and `free` adjust it. Commands are recorded on
// window.__CALLS__ and change the state the way the core would.
import de from "../../../crates/core/prompts/default.de.md?raw";
import en from "../../../crates/core/prompts/default.en.md?raw";
import es from "../../../crates/core/prompts/default.es.md?raw";
import fr from "../../../crates/core/prompts/default.fr.md?raw";
import nl from "../../../crates/core/prompts/default.nl.md?raw";
import type { Backend } from "./api";
import type { Agent, Core, Lang, Patch, RunRecord, TLine, Update } from "./types";

const GB = 1e9;
const NOW = Math.floor(Date.now() / 1000);
const DAY = 86400;
const PROMPTS = { en, nl, de, fr, es };

const agent = (a: Partial<Agent> & Pick<Agent, "id" | "name">): Agent => ({ bin: a.id, found: true, version: null, path: null, command: [], flag: null, install: null, ...a });
const AGENTS: Agent[] = [
  agent({ id: "claude", name: "Claude Code", version: "2.4.1", flag: "--dangerously-skip-permissions", command: ["claude", "-p", "--dangerously-skip-permissions", "--output-format", "stream-json", "--verbose", '"$PROMPT"'] }),
  agent({ id: "codex", name: "Codex", version: "0.179.0", flag: "--yolo", command: ["codex", "exec", "--yolo", "--skip-git-repo-check", "--json", '"$PROMPT"'] }),
  agent({ id: "gemini", name: "Gemini CLI", found: false, flag: "--yolo", command: ["gemini", "--yolo", "-p", '"$PROMPT"'], install: "npm i -g @google/gemini-cli" }),
  agent({ id: "deepseek", name: "DeepSeek", bin: "opencode", version: "1.3.0", command: ["opencode", "run", "-m", "deepseek/deepseek-chat", '"$PROMPT"'] }),
  agent({ id: "custom", name: "aider", bin: "", found: false }),
];
const L = (kind: TLine["kind"], text: string, gb?: number, cat?: TLine["cat"]): TLine => ({ t: 0, kind, text, gb, cat });
const LINES = [
  L("say", "I'll start with Docker since it is the largest item."), L("cmd", "$ docker system df"), L("out", "Images 38 (31 unused) 29.4GB · Build cache 9.8GB"),
  L("cmd", "$ docker builder prune -f"), L("out", "FREED 51 GB docker", 51, "docker"), L("say", "Next, Xcode DerivedData. It is all regenerable."),
  L("cmd", "$ rm -rf ~/Library/Developer/Xcode/DerivedData/*"), L("out", "FREED 18.2 GB xcode", 18.2, "xcode"), L("cmd", "$ pnpm store prune"), L("out", "FREED 7.1 GB caches", 7.1, "caches"),
];
const CATS = { docker: 51, xcode: 18.2, models: 12.6, caches: 7.1 };
const rec = (i: number, days: number, before: number, after: number, o: Partial<RunRecord> = {}): RunRecord => ({
  id: String(i).padStart(26, "0"), agent: "claude", agentName: "Claude Code", reason: "criticalAuto", startedAt: NOW - days * DAY, endedAt: NOW - days * DAY + 460,
  freeBefore: before * GB, freeAfter: after * GB, total: 494 * GB, exit: "done", code: 0, error: null, categories: CATS, session: "abc-1", lastWords: "**Free space is back at 151 GB.**\n\n| Removed | Freed | How it comes back |\n|---|---|---|\n| Docker build cache | 51 GB | rebuilt on the next build |\n| `DerivedData` | 18.2 GB | rebuilt by Xcode |\n| Hugging Face models, unused since March | 12.6 GB | downloads again on use |\n| Package caches | 7.1 GB | downloads again on install |\n\nThere is an old VM of 24 GB in ~/old-vm, last used in March. Shall I delete it?", ...o,
});

export function fixture(): Backend {
  const q = new URLSearchParams(location.search);
  const s = q.get("s") ?? "idle";
  if (q.get("theme")) document.documentElement.dataset.theme = q.get("theme")!;
  const lang = (q.get("lang") ?? "en") as Lang;
  const free = Number(q.get("free") ?? ({ low: 91.6, critical: 21.3, blocked: 21.3, cooldown: 21.3, running: 62.4, snoozed: 91.6, failed: 21.3 }[s] ?? 140)) * GB;
  const history: Core["history"] = [];
  const jumps: Record<number, [number, number]> = { 8: [31, 35], 18: [19.1, 32.9], 27: [4.5, 30.6] };
  let v = 33.5;
  for (let d = 0; d <= 30; d++) {
    const at = NOW - (30 - d) * DAY;
    if (jumps[d]) {
      history.push([at, jumps[d][0] * 4.94 * GB, 494 * GB]);
      v = jumps[d][1];
    }
    history.push([at + 1, v * 4.94 * GB, 494 * GB]);
    v -= 0.62;
  }
  const runs = s === "new" || s === "news" ? [] : [
    ...(s === "done" ? [rec(9, 0, 62.4, 151.3, { reason: "manual", startedAt: NOW - 470, endedAt: NOW - 5 })] : []),
    ...(s === "failed" ? [rec(8, 0.01, 21.4, 21.3, { exit: "failed", code: 1, error: "Not logged in · Please run /login", categories: {} })] : []),
    rec(3, 3, 22.1, 151),
    rec(2, 12, 94.3, 162.8, { agent: "codex", agentName: "Codex", reason: "lowAsked" }),
    rec(1, 22, 153, 173.4, { reason: "manual", exit: "timeout", endedAt: NOW - 22 * DAY + 1200 }),
  ];
  const consent = { agent: "claude" as const, flag: "--dangerously-skip-permissions", version: 1, at: NOW - 5 * DAY };
  let core: Core = {
    disk: s === "nodisk" ? null : { free, total: 494 * GB, at: NOW, onBattery: false }, diskError: s === "nodisk", volume: "Macintosh HD",
    trigger: {
      pending: s === "low" ? "low" : ["critical", "blocked", "cooldown", "failed"].includes(s) ? "critical" : null,
      note: s === "blocked" ? { kind: "noConsent" } : s === "cooldown" ? { kind: "cooldown", agoMin: 120, waitH: 6 } : s === "failed" ? { kind: "runFailed" } : null,
      snoozedUntil: s === "snoozed" ? NOW + 3000 : null, lastRunAt: null,
    },
    flash: s === "done" ? rec(9, 0, 0, 0).id : null,
    run: s === "running" ? { id: "R".repeat(26), agent: "claude", agentName: "Claude Code", reason: "criticalAuto", startedAt: NOW - 200, freeBefore: 21.3 * GB, limitMin: 20, phase: "running", categories: { docker: 51, xcode: 18.2, caches: 7.1 }, lines: LINES } : null,
    settings: {
      autopilot: { agent: "claude", customCommand: "aider --yes-always --message-file {prompt_file}", prompt: null, lowPct: 20, criticalPct: 5, targetPct: 30, lowMode: "ask", criticalMode: "run", limitMin: 20, cooldownH: 6, onlyOnPower: false, notify: true, consent: ["blocked", "new", "news"].includes(s) ? null : consent },
      language: "system", startAtLogin: true, menuBarFreeSpace: true, agentPaths: {}, protectedExtra: ["/Users/sam/vms"], migratedFromV1: s === "news",
    },
    lang, agentName: "Claude Code", consentFlag: consent.flag, agents: AGENTS, checking: false, runs,
    oldRuns: s === "new" ? [] : [[44, 190, 199], [44, 199, 198.5], [44, 198.5, 198.5], [46, 150, 189.2]].map(([d, a, b]) => ({ at: NOW - d * DAY, freeBefore: a * GB, freeAfter: b * GB })), history,
    defaultPrompt: PROMPTS[lang], version: "2.0.0", os: "macos", elevated: false,
  };
  let update: Update = { stage: "idle", current: "2.0.0", version: null, notes: null };
  const subs: Record<string, ((p: unknown) => void)[]> = {};
  const emit = (e: string, p: unknown) => {
    if (e !== "run:line" && e !== "run:progress") core = { ...core, ...(p as Partial<Core>) };
    subs[e]?.forEach((f) => f(p));
  };
  const setAuto = (o: object) => emit("settings:changed", { settings: { ...core.settings, autopilot: { ...core.settings.autopilot, ...o } } });
  const calls: { cmd: string; args: unknown }[] = [];
  Object.assign(window, { __CALLS__: calls, __EMIT__: emit });
  const doIt = (cmd: string, a: Record<string, never>): unknown => {
    switch (cmd) {
      case "get_snapshot": return core;
      case "set_autopilot": {
        const p = a.patch as Patch;
        const { language, startAtLogin, menuBarFreeSpace, agentPaths, protectedExtra, migratedFromV1, ...auto } = p;
        const top = Object.fromEntries(Object.entries({ language, startAtLogin, menuBarFreeSpace, agentPaths, protectedExtra, migratedFromV1 }).filter(([, x]) => x !== undefined));
        if (protectedExtra?.some((f) => f.includes("missing"))) throw "no_folder";
        const autopilot = { ...core.settings.autopilot, ...auto };
        const ag = AGENTS.find((x) => x.id === autopilot.agent)!;
        if (autopilot.consent && autopilot.consent.agent !== autopilot.agent) autopilot.consent = null;
        const l = language && language !== "system" ? language : core.lang;
        emit("settings:changed", { settings: { ...core.settings, ...top, autopilot }, agentName: ag.name, consentFlag: ag.flag ?? (ag.id === "custom" ? autopilot.customCommand : "opencode.json"), lang: l, defaultPrompt: PROMPTS[l] });
        return core.settings;
      }
      case "accept_yolo": return setAuto({ consent: { ...consent, ...a, at: NOW } }), null;
      case "revoke_yolo": return setAuto({ consent: null }), null;
      case "run_now":
        if (core.run) throw "busy";
        if (!core.settings.autopilot.consent) throw "no_consent";
        if (!AGENTS.find((x) => x.id === core.settings.autopilot.agent)!.found) throw "agent_missing";
        emit("run:started", { run: { id: "R".repeat(26), agent: "claude", agentName: "Claude Code", reason: "manual", startedAt: NOW, freeBefore: core.disk!.free, limitMin: 20, phase: "preparing", categories: {}, lines: [] } });
        return "R".repeat(26);
      case "reply_run":
        if (!core.settings.autopilot.consent) throw "no_consent";
        emit("run:started", { run: { id: "R".repeat(26), agent: "claude", agentName: "Claude Code", reason: "manual", replyTo: a.id, startedAt: NOW, freeBefore: core.disk!.free, limitMin: 20, phase: "running", categories: {}, lines: [L("info", `› ${a.text}`)] } });
        return "R".repeat(26);
      case "stop_run": {
        const r = rec(10, 0, 62.4, 80, { exit: "stopped", startedAt: NOW - 100, endedAt: NOW, id: "R".repeat(26) });
        return emit("run:ended", { run: null, runs: [r, ...core.runs], ended: r.id }), null;
      }
      case "snooze": return emit("trigger:changed", { trigger: { ...core.trigger, pending: null, snoozedUntil: NOW + 3600 }, flash: null }), null;
      case "cancel_snooze": return emit("trigger:changed", { trigger: { ...core.trigger, pending: "low", snoozedUntil: null }, flash: null }), null;
      case "dismiss_pending": return emit("trigger:changed", { trigger: { ...core.trigger, pending: null }, flash: null }), null;
      case "render_prompt": return ((a.template as string | null) ?? core.defaultPrompt).replaceAll("{free}", "140.0 GB (28%)").replaceAll("{total}", "494.0 GB");
      case "get_run": return { run: core.runs.find((r) => r.id === a.id), lines: Number(a.from) ? [L("info", "last page")] : LINES, next: Number(a.from) ? null : 500 };
      case "get_update": return update;
      case "check_for_update": return (update = { ...update, stage: "available", version: "2.0.1", notes: "Fixes" });
      default: return null;
    }
  };
  return {
    invoke: async (cmd, args) => {
      calls.push({ cmd, args });
      return structuredClone(doIt(cmd, (args ?? {}) as Record<string, never>));
    },
    listen: (e, f) => void (subs[e] ??= []).push(f),
  };
}
