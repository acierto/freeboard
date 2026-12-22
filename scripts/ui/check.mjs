// Drives the fixture build in a real browser: every state, both themes, all
// languages, desktop and phone width, plus the flows that matter.
// `node scripts/ui/check.mjs [folder for screenshots]`
import { AxeBuilder } from "@axe-core/playwright";
import { chromium } from "@playwright/test";
import assert from "node:assert/strict";
import { mkdirSync, readFileSync } from "node:fs";
import { createServer } from "node:http";
import { extname, join, normalize } from "node:path";

const DIST = join(import.meta.dirname, "../../ui/dist-fixture");
const OUT = process.argv[2];
if (OUT) mkdirSync(OUT, { recursive: true });
const TYPES = { ".html": "text/html", ".js": "text/javascript", ".css": "text/css", ".woff2": "font/woff2" };
const server = createServer((q, r) => {
  const p = normalize(new URL(q.url, "http://x").pathname).replace(/^\/$/, "/index.html");
  try {
    const body = readFileSync(join(DIST, p));
    r.writeHead(200, { "content-type": TYPES[extname(p)] ?? "application/octet-stream" }).end(body);
  } catch {
    r.writeHead(p === "/favicon.ico" ? 204 : 404).end();
  }
});
await new Promise((ok) => server.listen(0, "127.0.0.1", ok));
const base = `http://127.0.0.1:${server.address().port}/`;
const browser = await chromium.launch();

const jobs = [];
const job = (name, opts, f = async () => {}) => jobs.push({ name, opts, f });
const DESK = { width: 1050, height: 820 }, PHONE = { width: 390, height: 800 }, POP = { width: 392, height: 420 };
const tab = (id) => (p) => p.click(`#t-${id}`);
const calls = (p, cmd) => p.evaluate((c) => window.__CALLS__.filter((x) => x.cmd === c).map((x) => x.args), cmd);
const text = (p, sel) => p.locator(sel).innerText();

for (const theme of ["light", "dark"]) {
  for (const s of ["idle", "low", "critical", "running", "done", "new", "nodisk"]) job(`home-${s}-${theme}`, { s, theme });
  for (const id of ["auto", "runs"]) job(`${id}-${theme}`, { theme }, tab(id));
  for (const s of ["idle", "low", "critical", "blocked", "cooldown", "running", "done", "snoozed", "failed"]) job(`pop-${s}-${theme}`, { s, theme, view: POP, hash: "#popover" });
  job(`news-${theme}`, { s: "news", theme }, (p) => p.waitForSelector(".dlg"));
  job(`consent-${theme}`, { s: "new", theme }, (p) => p.click("#h-run"));
  job(`live-${theme}`, { s: "running", theme }, (p) => p.click("#h-watch"));
  job(`detail-${theme}`, { s: "failed", theme }, async (p) => { await p.click("#h-last"); await p.waitForSelector("#run-error"); });
}
for (const lang of ["en", "nl", "de", "fr", "es"]) {
  for (const id of ["home", "auto", "runs"]) {
    job(`phone-${id}-${lang}`, { lang, view: PHONE }, tab(id));
    if (lang !== "en") job(`${id}-${lang}`, { lang }, tab(id));
  }
  job(`phone-consent-${lang}`, { lang, s: "new", view: PHONE }, (p) => p.click("#h-run"));
  if (lang !== "en") for (const s of ["cooldown", "running", "snoozed"]) job(`pop-${s}-${lang}`, { lang, s, view: POP, hash: "#popover" });
}

// Flows. These assert; the shots above are for looking at.
job("flow-consent", { s: "new", quick: true }, async (p) => {
  await p.click("#h-run");
  assert.ok(await p.locator("#allow").isDisabled(), "needs the tick first");
  await p.check("#ack");
  await p.click("#allow");
  await p.waitForSelector("#stop");
  assert.deepEqual(await calls(p, "accept_yolo"), [{ agent: "claude", flag: "--dangerously-skip-permissions" }]);
  assert.equal((await calls(p, "run_now")).length, 2);
  await p.click("#stop");
  await p.waitForSelector("#copy"); // The live window became the finished run.
});
job("flow-agent-change-blocks", { quick: true }, async (p) => {
  await p.click("#t-auto");
  await p.click("#agent-codex");
  await p.waitForSelector("#review");
  assert.match(await text(p, "#cmd"), /codex exec --yolo/);
  await p.click("#agent-gemini");
  assert.match(await text(p, "#cmd-note"), /npm i -g @google\/gemini-cli/);
  await p.click("#agent-custom");
  await p.fill("#custom-cmd", "mytool --go {prompt_file}");
  await p.click("#t-home"); // Leaving at once must still save it.
  assert.deepEqual((await calls(p, "set_autopilot")).at(-1), { patch: { customCommand: "mytool --go {prompt_file}" } });
});
job("flow-lines", { quick: true }, async (p) => {
  await p.click("#t-auto");
  await p.fill("#th-low", "40");
  await p.press("#th-low", "Enter");
  assert.deepEqual((await calls(p, "set_autopilot")).at(-1), { patch: { lowPct: 40, criticalPct: 5, targetPct: 45 } });
  await p.focus("#rg-critical");
  for (let i = 0; i < 4; i++) await p.keyboard.press("ArrowRight");
  await p.waitForTimeout(500);
  assert.deepEqual((await calls(p, "set_autopilot")).at(-1), { patch: { lowPct: 40, criticalPct: 7, targetPct: 45 } });
  await p.click(".unit .seg button:last-child");
  await p.fill("#th-critical", "49.4");
  await p.press("#th-critical", "Enter");
  assert.equal((await calls(p, "set_autopilot")).at(-1).patch.criticalPct, 10);
  // Both markers can be dragged with the mouse, though their tracks overlap.
  for (const [id, by] of [["low", -60], ["critical", 40]]) {
    const before = Number(await p.inputValue(`#rg-${id}`));
    const b = await p.locator(`#rg-${id}`).boundingBox();
    const x = b.x + 14 + (before / 50) * (b.width - 28), y = b.y + b.height / 2;
    await p.mouse.move(x, y);
    await p.mouse.down();
    await p.mouse.move(x + by, y, { steps: 5 });
    await p.mouse.up();
    assert.notEqual(Number(await p.inputValue(`#rg-${id}`)), before, `${id} marker moves`);
  }
});
job("flow-prompt", { quick: true }, async (p) => {
  await p.click("#t-auto");
  await p.click(".cm-content");
  await p.keyboard.press("ControlOrMeta+a");
  await p.keyboard.type("Free it. {nope} ");
  await p.click(".chips button >> nth=0");
  await p.waitForTimeout(700);
  assert.deepEqual((await calls(p, "set_autopilot")).at(-1), { patch: { prompt: "Free it. {nope} {free}" } });
  assert.equal(await p.locator(".pv.no").count(), 1);
  await p.click(".prev summary");
  await p.waitForFunction(() => document.querySelector("#rendered").textContent.includes("140.0 GB"));
  await p.click("#reset-prompt");
  assert.deepEqual((await calls(p, "set_autopilot")).at(-1), { patch: { prompt: null } });
  assert.match(await text(p, ".cm-content"), /\{target\}/);
});
job("flow-protected", { quick: true }, async (p) => {
  await p.click("#t-auto");
  await p.fill("#keep-path", "~/missing");
  await p.click("#keep-add");
  await p.waitForSelector("#keep-error");
  await p.fill("#keep-path", "~/work");
  await p.press("#keep-path", "Enter");
  await p.waitForFunction(() => document.querySelectorAll(".keep li").length === 2);
  assert.deepEqual((await calls(p, "set_autopilot")).at(-1), { patch: { protectedExtra: ["/Users/sam/vms", "~/work"] } });
  await p.click(".keep li:first-child button");
  assert.deepEqual((await calls(p, "set_autopilot")).at(-1), { patch: { protectedExtra: ["~/work"] } });
});
job("flow-reply", { quick: true }, async (p) => {
  await p.click("#h-last");
  assert.equal(await p.locator("#last-words tbody tr").count(), 4);
  const b = await p.locator("#reply-send").boundingBox();
  assert.ok(b.y + b.height <= 820, "the reply box is in view");
  await p.fill("#reply", "No, keep the VM");
  await p.press("#reply", "Enter");
  await p.waitForSelector("#stop");
  assert.deepEqual(await calls(p, "reply_run"), [{ id: "3".padStart(26, "0"), text: "No, keep the VM" }]);
  // Hidden, the run can be opened again from both pages.
  await p.keyboard.press("Escape");
  await p.click("#t-runs");
  await p.click("#r-live");
  await p.waitForSelector("#stop");
  // The window uses the room there is.
  const wide = async () => (await p.locator(".term").boundingBox()).width;
  const before = await wide();
  await p.setViewportSize({ width: 1600, height: 1000 });
  assert.ok((await wide()) > before + 400);
});
job("flow-reply-refused", { s: "blocked", quick: true }, async (p) => {
  await p.click("#h-last");
  await p.fill("#reply", "yes");
  await p.click("#reply-send");
  await p.waitForSelector("#reply-problem");
  assert.equal(await p.inputValue("#reply"), "yes");
});
job("flow-old-runs", { quick: true }, async (p) => {
  await p.click("#t-runs");
  assert.match(await text(p, ".prev summary"), /\+47\.7 GB/);
  await p.click(".prev summary");
  assert.equal(await p.locator(".old li").count(), 2);
  assert.match(await text(p, ".old li >> nth=0"), /3 cleanups\s+\+8\.5 GB/);
});
job("flow-dropdown-language", { quick: true }, async (p) => {
  await p.click("#t-auto");
  await p.focus("#g-lang .dd-btn");
  await p.keyboard.press("ArrowDown");
  await p.keyboard.press("End");
  await p.keyboard.press("Enter");
  await p.waitForFunction(() => document.documentElement.lang === "es");
  assert.equal(await p.evaluate(() => document.activeElement.className), "dd-btn");
});
job("flow-popover", { s: "low", view: POP, hash: "#popover", quick: true }, async (p) => {
  assert.ok((await calls(p, "fit_popover")).at(-1).height > 150);
  await p.click("#p-snooze");
  await p.waitForSelector("#p-unsnooze");
  assert.deepEqual(await calls(p, "snooze"), [{ hours: 1 }]);
  await p.click("#p-run");
  await p.waitForSelector("#p-stop");
  await p.keyboard.press("Escape");
  assert.ok((await calls(p, "close_popover")).length >= 1);
});
job("flow-popover-no-consent", { s: "blocked", view: POP, hash: "#popover", quick: true }, async (p) => {
  await p.click("#p-run");
  await p.waitForFunction(() => window.__CALLS__.some((c) => c.cmd === "open_main"));
  assert.deepEqual(await calls(p, "open_main"), [{ view: "consent" }]);
});
job("flow-dialog-keys", { s: "new", quick: true }, async (p) => {
  await p.click("#h-run");
  for (let i = 0; i < 6; i++) await p.keyboard.press("Tab");
  assert.ok(await p.evaluate(() => !!document.activeElement.closest(".dlg")), "focus stays inside");
  await p.keyboard.press("Escape");
  await p.waitForSelector(".dlg", { state: "detached" });
  assert.equal(await p.evaluate(() => document.activeElement.id), "h-run");
});
job("flow-transcript-pages", { quick: true }, async (p) => {
  await p.click("#h-last");
  await p.click(".dlg .btn.ghost");
  await p.waitForFunction(() => document.querySelector(".term").textContent.includes("last page"));
});

const failed = [];
async function one({ name, opts, f }) {
  const { s = "idle", theme = "light", lang = "en", view = DESK, hash = "", quick } = opts;
  const ctx = await browser.newContext({ viewport: view, colorScheme: theme, reducedMotion: "reduce", deviceScaleFactor: 1 });
  const p = await ctx.newPage();
  p.setDefaultTimeout(8000);
  const errors = [];
  p.on("pageerror", (e) => errors.push(String(e)));
  p.on("console", (m) => m.type() === "error" && errors.push(m.text()));
  try {
    await p.goto(`${base}?${new URLSearchParams({ s, theme, lang })}${hash}`);
    await p.waitForSelector(hash ? ".pop" : ".view");
    await p.evaluate(() => document.fonts.ready);
    await f(p);
    if (!quick) {
      const wide = await p.evaluate(() => {
        const out = [];
        if (document.documentElement.scrollWidth > innerWidth) out.push(`page ${document.documentElement.scrollWidth} > ${innerWidth}`);
        for (const e of document.querySelectorAll("button,p,h2,h3,.seg,.dlg,.meter,.gl,.cat,.free,.state")) if (e.scrollWidth > e.clientWidth + 1 && e.clientWidth) out.push(`${e.className || e.tagName} "${e.textContent.slice(0, 40)}"`);
        const raw = document.body.innerText.match(/\{\w+\}/g)?.filter((m) => !document.querySelector(".cm-content")) ?? [];
        return [...out, ...raw];
      });
      if (wide.length) errors.push(`overflow or raw text: ${wide.slice(0, 5).join("; ")}`);
      if (OUT) await p.screenshot({ path: join(OUT, `${name}.png`), fullPage: !(await p.locator(".dlg").count()), omitBackground: !!hash });
      const axe = await new AxeBuilder({ page: p }).withTags(["wcag2a", "wcag2aa", "wcag21aa"]).analyze();
      for (const v of axe.violations) errors.push(`${v.id}: ${v.nodes.slice(0, 3).map((n) => `${n.target} ${n.any[0]?.message ?? ""}`).join(" | ")}`);
    }
  } catch (e) {
    errors.push(String(e.message ?? e).split("\n").slice(0, 6).join(" "));
  }
  if (errors.length) failed.push(`${name}\n    ${errors.join("\n    ")}`);
  await ctx.close();
}
const t0 = Date.now();
const queue = [...jobs];
await Promise.all(Array.from({ length: 6 }, async () => { while (queue.length) await one(queue.shift()); }));
await browser.close();
server.close();
console.log(failed.map((f) => `✗ ${f}`).join("\n"));
console.log(`${jobs.length - failed.length} of ${jobs.length} passed in ${((Date.now() - t0) / 1000).toFixed(0)} s`);
process.exit(failed.length ? 1 : 0);
