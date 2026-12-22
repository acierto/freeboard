import assert from "node:assert/strict";
import { test } from "node:test";
import { byDay, mood, moveLine } from "../src/lib/state.ts";
import type { Core } from "../src/lib/types.ts";
import { apply } from "../src/store/reduce.ts";

const core = (free: number, extra: object = {}) => ({ disk: { free, total: 1000 }, settings: { autopilot: { lowPct: 20, criticalPct: 5 } }, run: null, flash: null, ...extra }) as unknown as Core;

test("lines keep their order, their range and the target above them", () => {
  for (let low = 1; low <= 50; low += 0.5)
    for (let to = 0; to <= 50; to += 0.5)
      for (const line of ["low", "critical"] as const) {
        const n = moveLine({ lowPct: low, criticalPct: Math.max(0.5, low / 2), targetPct: Math.min(60, low + 1) }, line, to);
        assert.ok(0.5 <= n.criticalPct && n.criticalPct < n.lowPct && n.lowPct <= 50 && n.targetPct > n.lowPct && n.targetPct <= 60, JSON.stringify({ low, to, line, n }));
      }
});

test("the boat stays honest after Not now", () => {
  assert.equal(mood(core(300)), "idle");
  assert.equal(mood(core(100)), "low");
  assert.equal(mood(core(10)), "critical");
  assert.equal(mood(core(10, { run: {} })), "running");
});

test("old cleanups are added up per day", () => {
  const at = (d: number, h: number) => new Date(2026, 10, d, h).getTime() / 1000;
  const days = byDay([{ at: at(8, 21), freeBefore: 5, freeAfter: 9 }, { at: at(8, 3), freeBefore: 9, freeAfter: 8 }, { at: at(7, 23), freeBefore: 1, freeAfter: 3 }]);
  assert.deepEqual(days.map((d) => [d.n, d.gain]), [[2, 3], [1, 2]]);
});

test("events update only their part", () => {
  const run = { lines: [{ t: 0, kind: "say", text: "a" }], phase: "running", categories: {} };
  const s = core(1, { run });
  assert.equal(apply(s, "run:line", [{ t: 1, kind: "say", text: "b" }]).run!.lines.length, 2);
  assert.equal(apply(s, "run:line", Array(5000).fill(run.lines[0])).run!.lines.length, 2000);
  assert.deepEqual(apply(s, "run:progress", { phase: "stopping", categories: { docker: 1 } }).run!.categories, { docker: 1 });
  assert.equal(apply(core(1), "run:line", []).run, null);
  assert.equal(apply(s, "disk:update", { disk: { free: 5, total: 9 } }).disk!.free, 5);
});
