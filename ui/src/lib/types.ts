// Mirrors crates/core/src/model.rs and orchestrator.rs.
export type Line = "low" | "critical";
export type Mode = "ask" | "run" | "off";
export type AgentKind = "claude" | "codex" | "gemini" | "deepseek" | "custom";
export type Language = "system" | "en" | "nl" | "de" | "fr" | "es";
export type Lang = Exclude<Language, "system">;
export type Reason = "manual" | "lowAsked" | "criticalAsked" | "lowAuto" | "criticalAuto";
export type Exit = "done" | "failed" | "stopped" | "timeout" | "waiting_input" | "killed_on_quit" | "interrupted";
export type Category = "docker" | "xcode" | "models" | "caches" | "projects" | "other";
export type Categories = Partial<Record<Category, number>>;
export type Note = { kind: "noConsent" | "agentMissing" | "onBattery" | "runFailed" } | { kind: "cooldown"; agoMin: number; waitH: number };

export interface Disk { free: number; total: number; at: number; onBattery: boolean }
export interface Trigger { pending: Line | null; note: Note | null; snoozedUntil: number | null; lastRunAt: number | null }
export interface TLine { t: number; kind: "info" | "say" | "cmd" | "out"; text: string; gb?: number; cat?: Category }
export interface Run {
  id: string; agent: AgentKind; agentName: string; reason: Reason; startedAt: number; freeBefore: number; replyTo?: string | null;
  limitMin: number; phase: "preparing" | "running" | "stopping"; categories: Categories; lines: TLine[];
}
export interface RunRecord {
  id: string; agent: AgentKind; agentName: string; reason: Reason; startedAt: number; endedAt: number | null;
  freeBefore: number; freeAfter: number | null; total: number; exit: Exit | null; code: number | null; error: string | null; categories: Categories;
  /** The agent's conversation, when a reply can continue it. */
  session?: string | null; lastWords?: string | null; replyTo?: string | null;
}
export interface OldRun { at: number; freeBefore: number; freeAfter: number }
export interface Consent { agent: AgentKind; flag: string; version: number; at: number }
export interface Autopilot {
  agent: AgentKind; customCommand: string; prompt: string | null; lowPct: number; criticalPct: number; targetPct: number;
  lowMode: Mode; criticalMode: Mode; limitMin: number; cooldownH: number; onlyOnPower: boolean; notify: boolean; consent: Consent | null;
}
export interface Settings {
  autopilot: Autopilot; language: Language; startAtLogin: boolean; menuBarFreeSpace: boolean;
  agentPaths: Partial<Record<AgentKind, string>>; protectedExtra: string[]; migratedFromV1: boolean;
}
export type Patch = Partial<Omit<Autopilot, "consent"> & Pick<Settings, "language" | "startAtLogin" | "menuBarFreeSpace" | "agentPaths" | "protectedExtra" | "migratedFromV1">>;
export interface Agent { id: AgentKind; name: string; bin: string; found: boolean; version: string | null; path: string | null; command: string[]; flag: string | null; install: string | null }

/** What the core sends: whole at start, then the parts that change. */
export interface Core {
  disk: Disk | null; diskError: boolean; volume: string; trigger: Trigger; flash: string | null; run: Run | null;
  settings: Settings; lang: Lang; agentName: string; consentFlag: string; agents: Agent[]; checking: boolean;
  runs: RunRecord[]; oldRuns: OldRun[]; history: [at: number, free: number, total: number][];
  defaultPrompt: string; version: string; os: string; elevated: boolean;
}

export type UpdateStage = "idle" | "checking" | "latest" | "available" | "downloading" | "ready" | "checkFailed" | "installFailed";
export interface Update { stage: UpdateStage; current: string; version: string | null; notes: string | null }
