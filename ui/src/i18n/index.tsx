import type { ReactNode } from "react";
import { useCore, useStore } from "../store";
import type { Exit, Lang, Mode, Note, Reason } from "../lib/types";
import de from "./de.json";
import en from "./en.json";
import es from "./es.json";
import fr from "./fr.json";
import nl from "./nl.json";

export type Key = keyof typeof en;
type Vars = Record<string, string | number>;
const ALL: Record<Lang, Record<string, string>> = { en, nl, de, fr, es };

export function translate(lang: Lang, key: Key, vars: Vars = {}): string {
  const s = ALL[lang][key] ?? en[key] ?? key;
  return s.replace(/\{(\w+)\}/g, (m, n) => (n in vars ? String(vars[n]) : m));
}

/** `**bold**` and `` `code` `` in a string, as elements. */
export function rich(s: string): ReactNode[] {
  return s.split(/(\*\*.+?\*\*|`.+?`)/).map((p, i) => (p.startsWith("**") ? <b key={i}>{p.slice(2, -2)}</b> : p.startsWith("`") ? <code key={i}>{p.slice(1, -1)}</code> : p));
}

export function formats(lang: Lang) {
  const unit = lang === "fr" ? "Go" : "GB";
  const num = (n: number, d = 1) => n.toLocaleString(lang, { minimumFractionDigits: d, maximumFractionDigits: d });
  const t = (key: Key, vars?: Vars) => translate(lang, key, vars);
  const date = (at: number, o: Intl.DateTimeFormatOptions) => new Date(at * 1000).toLocaleString(lang, o);
  return {
    lang, t, num, unit,
    /** 91.6 GB */
    gb: (bytes: number, d = 1) => `${num(bytes / 1e9, d)} ${unit}`,
    /** +88.9 GB */
    gain: (bytes: number) => Math.abs(bytes) < 5e7 ? `${num(0)} ${unit}` : `${bytes < 0 ? "−" : "+"}${num(Math.abs(bytes) / 1e9)} ${unit}`,
    /** 20% or 2.5% */
    pct: (p: number) => `${num(p, p % 1 ? 1 : 0)}%`,
    when: (at: number) => date(at, { weekday: "short", day: "numeric", month: "short", hour: "2-digit", minute: "2-digit" }),
    weekday: (at: number) => date(at, { weekday: "short", day: "numeric", month: "short" }),
    day: (at: number) => date(at, { day: "numeric", month: "short" }),
    time: (at: number) => date(at, { hour: "2-digit", minute: "2-digit" }),
    dur: (secs: number) => t("t.dur", { m: Math.floor(Math.max(0, secs) / 60), s: Math.max(0, secs) % 60 }),
    ago: (min: number) => (min < 60 ? t("t.min", { n: min }) : t("t.h", { n: Math.round(min / 60) })),
    mode: (m: Mode) => t(`mode.${m}`),
    why: (r: { reason: Reason; replyTo?: string | null }) => t(r.replyTo ? "why.reply" : `why.${r.reason}`),
    exit: (e: Exit | null) => t(`exit.${e ?? "interrupted"}`),
  };
}
export type Fmt = ReturnType<typeof formats>;
export const useI18n = (): Fmt => formats(useStore((s) => s.core?.lang ?? "en"));

export function useNote(n: Note | null): string | null {
  const { t, ago } = useI18n();
  const agent = useCore().agentName;
  if (!n) return null;
  if (n.kind === "cooldown") return t("note.cooldown", { ago: ago(n.agoMin), wait: n.waitH });
  return t(({ noConsent: "note.noConsent", agentMissing: "note.missing", onBattery: "note.battery", runFailed: "note.failed" } as const)[n.kind], { agent });
}
