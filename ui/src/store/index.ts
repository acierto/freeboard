import { create } from "zustand";
import { call, listen, send } from "../lib/api";
import type { Core, Patch, Update } from "../lib/types";
import { apply, MERGED } from "./reduce";

export type Tab = "home" | "auto" | "runs";
export type Dialog = { kind: "consent"; thenRun: boolean } | { kind: "live" } | { kind: "run"; id: string } | { kind: "news" } | null;

interface State {
  core: Core | null;
  tab: Tab;
  dialog: Dialog;
  update: Update | null;
  /** Bumped when the folder list was measured, so previews ask again. */
  measured: number;
}

export const useStore = create<State>(() => ({ core: null, tab: "home", dialog: null, update: null, measured: 0 }));
export const useCore = () => useStore((s) => s.core!);
const set = useStore.setState;

export const openTab = (tab: Tab) => set({ tab });
export const openDialog = (dialog: Dialog) => set({ dialog });

/** Where a notification, the popover or the tray sends the main window. */
export function go(view: string) {
  const [kind, id] = view.split(":");
  if (kind === "live") set({ tab: "home", dialog: useStore.getState().core?.run ? { kind: "live" } : null });
  else if (kind === "run" && id) set({ tab: "runs", dialog: { kind: "run", id } });
  else if (kind === "consent") set({ tab: "auto", dialog: { kind: "consent", thenRun: true } });
  else if (kind === "home" || kind === "auto" || kind === "runs") set({ tab: kind, dialog: null });
}

export async function connect() {
  const early: [string, unknown][] = [];
  const on = (e: string) =>
    listen(e, (p) => {
      const { core } = useStore.getState();
      if (core) set({ core: apply(core, e, p) });
      else early.push([e, p]);
    });
  for (const e of [...MERGED, "run:line", "run:progress"]) on(e);
  listen("run:ended", (p) => {
    // The live window turns into the finished run.
    const id = (p as { ended?: string }).ended;
    if (useStore.getState().dialog?.kind === "live") set({ dialog: id ? { kind: "run", id } : null });
  });
  listen("snapshot:changed", () => set((s) => ({ measured: s.measured + 1 })));
  const follow = async () => {
    const view = await call("take_view");
    if (view) go(view);
  };
  listen("navigate", () => void follow());
  listen("update:changed", (p) => set({ update: p as Update }));
  let core = await call("get_snapshot");
  // Events that overtook the answer. Lines are already in the snapshot or in
  // the transcript, and adding them twice would show them twice.
  for (const [e, p] of early) if (e !== "run:line") core = apply(core, e, p);
  set({ core, dialog: core.settings.migratedFromV1 ? { kind: "news" } : null });
  if (location.hash !== "#popover") await follow();
  set({ update: await call("get_update") });
}

/** Shown at once; the core's answer follows and wins. */
export function patch(p: Patch) {
  const { core } = useStore.getState();
  if (!core) return;
  const { language, startAtLogin, menuBarFreeSpace, agentPaths, protectedExtra, migratedFromV1, ...auto } = p;
  const top = Object.fromEntries(Object.entries({ language, startAtLogin, menuBarFreeSpace, agentPaths, protectedExtra, migratedFromV1 }).filter(([, v]) => v !== undefined));
  set({ core: { ...core, settings: { ...core.settings, ...top, autopilot: { ...core.settings.autopilot, ...auto } } } });
  call("set_autopilot", { patch: p }).catch(async (e) => {
    console.error("set_autopilot", e);
    set({ core: await call("get_snapshot") });
  });
}

/** Run now from the main window: whatever is in the way is shown instead. */
export async function runNow() {
  try {
    await call("run_now");
    openDialog({ kind: "live" });
  } catch (e) {
    if (e === "no_consent") openDialog({ kind: "consent", thenRun: true });
    else if (e === "agent_missing") set({ tab: "auto", dialog: null });
    else if (e === "busy") openDialog({ kind: "live" });
    else console.error("run_now", e);
  }
}
/** The same from the popover, which has no room for it. */
export async function runFromPopover() {
  try {
    await call("run_now");
  } catch (e) {
    send("open_main", { view: e === "no_consent" ? "consent" : e === "agent_missing" ? "auto" : "home" });
  }
}
