import type { AgentKind, Core, Patch, RunRecord, Settings, TLine, Update } from "./types";

/** Every command the core answers, with its arguments and result. */
export interface Commands {
  get_snapshot: [void, Core];
  set_autopilot: [{ patch: Patch }, Settings];
  detect_agents: [void, null];
  render_prompt: [{ template: string | null }, string];
  accept_yolo: [{ agent: AgentKind; flag: string }, null];
  revoke_yolo: [void, null];
  run_now: [void, string];
  reply_run: [{ id: string; text: string }, string];
  stop_run: [void, null];
  snooze: [{ hours: number }, null];
  cancel_snooze: [void, null];
  dismiss_pending: [void, null];
  get_run: [{ id: string; from: number }, { run: RunRecord; lines: TLine[]; next: number | null }];
  open_main: [{ view: string }, null];
  /** The view a notification or the popover asked for, once. */
  take_view: [void, string | null];
  close_popover: [void, null];
  fit_popover: [{ height: number }, null];
  get_update: [void, Update];
  check_for_update: [void, Update];
  download_update: [void, Update];
  restart_to_update: [void, Update];
}
export interface Backend {
  invoke(cmd: string, args?: unknown): Promise<unknown>;
  listen(event: string, f: (payload: unknown) => void): void;
}

let backend: Backend;
export const setBackend = (b: Backend) => void (backend = b);

type Args<K extends keyof Commands> = Commands[K][0] extends void ? [] : [Commands[K][0]];
export const call = <K extends keyof Commands>(cmd: K, ...args: Args<K>): Promise<Commands[K][1]> => backend.invoke(cmd, args[0]) as Promise<Commands[K][1]>;
/** For clicks where a failure has nothing useful to show. */
export const send = <K extends keyof Commands>(cmd: K, ...args: Args<K>): void => void call(cmd, ...args).catch((e) => console.error(cmd, e));
export const listen = (event: string, f: (payload: unknown) => void) => backend.listen(event, f);
