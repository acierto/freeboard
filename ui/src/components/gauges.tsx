import { useEffect, useRef, useState } from "react";
import { useI18n } from "../i18n";
import { moveLine } from "../lib/state";
import type { Autopilot, Categories, Core, OldRun, RunRecord } from "../lib/types";

/** The whole disk as a bar, with the two zones drawn on it. */
export function DiskGauge({ core }: { core: Core }) {
  const { t, gb, pct } = useI18n();
  const d = core.disk;
  const { lowPct, criticalPct } = core.settings.autopilot;
  if (!d) return null;
  const free = (d.free / d.total) * 100;
  return (
    <div className="dbar" role="img" aria-label={t("disk.aria", { free: gb(d.free), total: gb(d.total, 0), low: pct(lowPct), critical: pct(criticalPct) })}>
      <div className="shell">
        <div className="water" style={{ width: `${free}%` }} />
        <div className="zone y" style={{ width: `${lowPct}%` }} />
        <div className="zone r" style={{ width: `${criticalPct}%` }} />
        {free < 80 && <span className="used">{t("disk.used", { gb: gb(d.total - d.free, 0) })}</span>}
      </div>
      <i className="tick y" style={{ left: `${lowPct}%` }}><span>{t("line.low")} {pct(lowPct)}</span></i>
      <i className="tick r" style={{ left: `${criticalPct}%` }}><span>{t("line.critical")} {pct(criticalPct)}</span></i>
    </div>
  );
}

const TICKS = [0, 10, 20, 30, 40, 50];

/** Both lines on one scale from 0 to 50%, each with a marker to drag. */
export function LineGauge({ core, set }: { core: Core; set: (p: Pick<Autopilot, "lowPct" | "criticalPct" | "targetPct">) => void }) {
  const { t, gb, pct } = useI18n();
  const total = core.disk?.total ?? 0;
  const saved = core.settings.autopilot;
  const [drag, setDrag] = useState<ReturnType<typeof moveLine> | null>(null);
  const timer = useRef<ReturnType<typeof setTimeout>>(undefined);
  const a = drag ?? saved;
  useEffect(() => () => clearTimeout(timer.current), []);
  const move = (line: "low" | "critical", v: number) => {
    const next = moveLine(a, line, v);
    setDrag(next);
    // Saved once the marker rests, not at every step along the way.
    clearTimeout(timer.current);
    timer.current = setTimeout(() => {
      set(next);
      setDrag(null);
    }, 300);
  };
  const free = core.disk ? (core.disk.free / core.disk.total) * 100 : 100;
  const lab = (line: "low" | "critical", p: number) => (
    <span className={`plab ${line === "low" ? "y" : "r"}`} style={{ left: `${p * 2}%`, transform: `translateX(-${p * 2}%)` }}>
      {t(`line.${line}`)} {pct(p)} · {gb((p / 100) * total, 0)}
    </span>
  );
  const range = (line: "low" | "critical", p: number) => (
    <input type="range" className={`pr ${line === "low" ? "y" : "r"}`} id={`rg-${line}`} min={0} max={50} step={0.5} value={p} aria-label={t("line.aria", { line: t(`line.${line}`) })} aria-valuetext={`${pct(p)}, ${gb((p / 100) * total, 0)}`} onChange={(e) => move(line, Number(e.target.value))} />
  );
  return (
    <div className="plim">
      <div className="plabs">{lab("low", a.lowPct)}{lab("critical", a.criticalPct)}</div>
      <div className="ptrack">
        <div className="pz y" style={{ width: `${a.lowPct * 2}%` }} />
        <div className="pz r" style={{ width: `${a.criticalPct * 2}%` }} />
        {free <= 50 && <i className="pf" style={{ left: `${free * 2}%` }} title={t("line.now")} />}
      </div>
      {range("low", a.lowPct)}
      {range("critical", a.criticalPct)}
      <div className="pticks" aria-hidden="true">
        {TICKS.map((v) => (
          <span key={v} style={{ left: `${v * 2}%` }}>{v}%<small>{gb((v / 100) * total, 0)}</small></span>
        ))}
      </div>
    </div>
  );
}

const CATS = ["docker", "xcode", "models", "caches", "projects", "other"] as const;

export function CategoryBars({ of }: { of: Categories }) {
  const { t, gb } = useI18n();
  const rows = CATS.filter((c) => (of[c] ?? 0) > 0).sort((a, b) => of[b]! - of[a]!);
  if (!rows.length) return null;
  const max = of[rows[0]]!;
  return (
    <div className="cats">
      {rows.map((c) => (
        <div className="cat" key={c}><span>{t(`cat.${c}`)}</span><i style={{ width: `${Math.max(2, (of[c]! / max) * 100)}%` }} /><b>{gb(of[c]! * 1e9)}</b></div>
      ))}
    </div>
  );
}

const DAY = 86400;

/** Free space over 30 days; each run is a jump. */
export function RunsChart({ core }: { core: Core }) {
  const { t, pct, day } = useI18n();
  const box = useRef<SVGSVGElement>(null);
  const [w, setW] = useState(600);
  useEffect(() => {
    const ro = new ResizeObserver(([e]) => setW(Math.max(240, e.contentRect.width)));
    ro.observe(box.current!);
    return () => ro.disconnect();
  }, []);
  const now = core.disk?.at ?? Date.now() / 1000;
  const from = now - 30 * DAY;
  const pts = core.history.filter((h) => h[0] >= from && h[2] > 0).map(([at, f, tot]): [number, number] => [at, (f / tot) * 100]);
  if (core.disk) pts.push([now, (core.disk.free / core.disk.total) * 100]);
  const runs = core.runs.filter((r: RunRecord) => r.startedAt >= from && r.endedAt && r.freeAfter !== null && r.total > 0);
  const { lowPct, criticalPct } = core.settings.autopilot;
  const h = 190, pl = 44, pr = 10, pt = 10, pb = 24;
  const peak = Math.max(lowPct, ...pts.map((p) => p[1]), ...runs.map((r) => (r.freeAfter! / r.total) * 100));
  const top = Math.min(100, Math.max(40, Math.ceil(peak / 10) * 10));
  const X = (at: number) => pl + ((at - from) / (30 * DAY)) * (w - pl - pr);
  const Y = (p: number) => pt + (1 - Math.min(top, p) / top) * (h - pt - pb);
  const band = (a: number, b: number, c: string) => <rect x={pl} y={Y(b)} width={w - pl - pr} height={Math.max(0, Y(a) - Y(b))} fill={`color-mix(in srgb,var(${c}) 18%,transparent)`} />;
  const grid = [0, 1, 2, 3, 4].map((i) => (top / 4) * i);
  return (
    <figure className="chart">
      <figcaption><b>{t("chart.title")}</b><span className="small muted">{t(runs.length ? "chart.dots" : "chart.none")}</span></figcaption>
      <svg ref={box} viewBox={`0 0 ${w} ${h}`} role="img" aria-label={t("chart.aria", { n: runs.length })}>
        {band(0, criticalPct, "--dot-r")}
        {band(criticalPct, lowPct, "--dot-y")}
        {grid.map((p) => (
          <g key={p}>
            <text x={pl - 8} y={Y(p) + 4} textAnchor="end" className="ct mono">{pct(p)}</text>
            <line x1={pl} x2={w - pr} y1={Y(p)} y2={Y(p)} stroke="var(--line)" strokeDasharray={p ? "3 4" : undefined} />
          </g>
        ))}
        {pts.length > 1 && <path d={pts.map(([a, p], i) => `${i ? "L" : "M"}${X(a).toFixed(1)} ${Y(p).toFixed(1)}`).join(" ")} fill="none" stroke="var(--accent)" strokeWidth="2.5" strokeLinejoin="round" />}
        {runs.map((r) => {
          const [a, b] = [r.freeBefore, r.freeAfter!].map((f) => Y((f / r.total) * 100));
          return (
            <g key={r.id}>
              <line x1={X(r.startedAt)} x2={X(r.startedAt)} y1={a} y2={b} stroke="var(--good)" strokeWidth="3" />
              <circle cx={X(r.startedAt)} cy={b} r="5" fill="var(--good)" stroke="var(--card)" strokeWidth="2" />
            </g>
          );
        })}
        {core.disk && <circle cx={X(now)} cy={Y((core.disk.free / core.disk.total) * 100)} r="5" fill="var(--hull)" stroke="var(--card)" strokeWidth="2" />}
        <text x={X(from)} y={h - 6} className="ct">{day(from)}</text>
        <text x={X(from + 15 * DAY)} y={h - 6} textAnchor="middle" className="ct">{day(from + 15 * DAY)}</text>
        <text x={X(now)} y={h - 6} textAnchor="end" className="ct">{t("chart.today")}</text>
      </svg>
    </figure>
  );
}

export const oldGain = (r: OldRun) => r.freeAfter - r.freeBefore;
