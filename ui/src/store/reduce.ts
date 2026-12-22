import type { Categories, Core, Run, TLine } from "../lib/types";

/** Events whose payload is simply the parts of the core state that changed. */
export const MERGED = ["disk:update", "trigger:changed", "run:started", "run:ended", "agents:changed", "settings:changed", "history:changed", "runs:changed"] as const;

const LIVE_LINES = 2000;

export function apply(s: Core, event: string, p: unknown): Core {
  if (event === "run:line") return s.run ? { ...s, run: { ...s.run, lines: [...s.run.lines, ...(p as TLine[])].slice(-LIVE_LINES) } } : s;
  if (event === "run:progress") return s.run ? { ...s, run: { ...s.run, ...(p as { phase: Run["phase"]; categories: Categories }) } } : s;
  return { ...s, ...(p as Partial<Core>) };
}
