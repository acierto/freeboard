import type { Core, OldRun } from "./types";

/** The cleanups of version 1, added up per calendar day, in the order given. */
export function byDay(runs: OldRun[]): { at: number; n: number; gain: number }[] {
  const days = new Map<string, { at: number; n: number; gain: number }>();
  for (const r of runs) {
    const key = new Date(r.at * 1000).toDateString();
    const d = days.get(key) ?? { at: r.at, n: 0, gain: 0 };
    days.set(key, { ...d, n: d.n + 1, gain: d.gain + r.freeAfter - r.freeBefore });
  }
  return [...days.values()];
}

export type Mood = "idle" | "low" | "critical" | "running" | "done";

export const lineBytes = (c: Core, line: "low" | "critical") => ((c.disk?.total ?? 0) * c.settings.autopilot[line === "low" ? "lowPct" : "criticalPct"]) / 100;

/** What the boat shows. Unlike the tray dot, it stays honest after "Not now":
 * under a line the disk is low, asked about or not. */
export function mood(c: Core): Mood {
  if (c.run) return "running";
  if (c.flash) return "done";
  if (!c.disk) return "idle";
  return c.disk.free < lineBytes(c, "critical") ? "critical" : c.disk.free < lineBytes(c, "low") ? "low" : "idle";
}

/** Move one line; the other, and the target, make room. Mirrors `validate`. */
export function moveLine(a: { lowPct: number; criticalPct: number; targetPct: number }, line: "low" | "critical", pct: number) {
  const half = (v: number) => Math.round(v * 2) / 2;
  let { lowPct, criticalPct, targetPct } = a;
  if (line === "low") {
    lowPct = Math.min(50, Math.max(1, half(pct)));
    if (criticalPct >= lowPct) criticalPct = Math.max(0.5, half(lowPct / 2));
  } else {
    criticalPct = Math.min(49.5, Math.max(0.5, half(pct)));
    if (lowPct <= criticalPct) lowPct = Math.min(50, Math.max(criticalPct + 0.5, half(criticalPct * 2)));
  }
  if (targetPct <= lowPct) targetPct = Math.min(60, lowPct + 5);
  return { lowPct, criticalPct, targetPct };
}
