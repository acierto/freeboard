import { useEffect, useRef } from "react";
import type { Mood } from "../lib/state";

const wave = (y: number, amp: number, ph: number) => {
  let d = `M0 ${y}`;
  for (let x = 0; x <= 520; x += 20) d += ` L${x} ${(y + Math.sin(x / 38 + ph) * amp).toFixed(1)}`;
  return `${d} L520 280 L0 280Z`;
};
const MOUTH: Record<Mood, string> = { critical: "M-66 -22Q-57 -30 -48 -22", low: "M-66 -24H-48", idle: "M-66 -26Q-57 -16 -48 -26", running: "M-66 -26Q-57 -16 -48 -26", done: "M-66 -26Q-57 -16 -48 -26" };

/** The boat rides lower as the disk fills. `room`: 0 full … 1 plenty. */
export function Harbor({ room, mood }: { room: number; mood: Mood }) {
  const back = useRef<SVGPathElement>(null);
  const front = useRef<SVGPathElement>(null);
  const boat = useRef<SVGGElement>(null);
  const gear = useRef<SVGGElement>(null);
  useEffect(() => {
    const draw = (ph: number) => {
      const y = 196 + (1 - Math.min(1, Math.max(0, room))) * 22;
      back.current?.setAttribute("d", wave(y - 6, 4, ph));
      front.current?.setAttribute("d", wave(y + 8, 5, ph + 1.4));
      boat.current?.setAttribute("transform", `translate(250 ${y - 4 + Math.sin(ph * 1.3) * 2})`);
      gear.current?.setAttribute("transform", `rotate(${(ph * 60) % 360})`);
    };
    draw(0);
    if (matchMedia("(prefers-reduced-motion: reduce)").matches) return;
    // 20 frames a second is plenty for waves and easy on a battery; a hidden
    // window gets none.
    let raf = 0;
    let last = 0;
    const loop = (now: number) => {
      if (now - last > 48) {
        last = now;
        draw(now / 330);
      }
      raf = requestAnimationFrame(loop);
    };
    raf = requestAnimationFrame(loop);
    return () => cancelAnimationFrame(raf);
  }, [room]);
  return (
    <svg viewBox="0 0 520 280" preserveAspectRatio="xMidYMax slice" aria-hidden="true">
      <g style={{ opacity: "var(--star)" }} fill="#FFF3C4"><circle cx="60" cy="110" r="2" /><circle cx="330" cy="90" r="1.6" /><circle cx="460" cy="130" r="2" /></g>
      <circle cx="440" cy="92" r="26" fill="var(--sun)" />
      <path ref={back} fill="var(--sea-a)" />
      <g ref={boat}><g transform="scale(.8)">
        <path d="M-118 -6H134Q128 58 72 66H-78Q-112 58 -118 -6Z" fill="var(--hull)" />
        <path d="M-118 -6H134L131 8H-116Z" fill="var(--hull-dark)" />
        <rect x="-104" y="-82" width="94" height="78" rx="20" fill="var(--cabin)" stroke="var(--boat-ink)" strokeWidth="3" />
        <path d="M-114 -74Q-58 -104 0 -74Z" fill="var(--hull)" stroke="var(--boat-ink)" strokeWidth="3" strokeLinejoin="round" />
        <rect x="-34" y="-112" width="20" height="30" rx="5" fill="var(--hull-dark)" stroke="var(--boat-ink)" strokeWidth="3" />
        <circle cx="-74" cy="-44" r="5" fill="var(--boat-ink)" /><circle cx="-40" cy="-44" r="5" fill="var(--boat-ink)" />
        <path d={MOUTH[mood]} fill="none" stroke="var(--boat-ink)" strokeWidth="4" strokeLinecap="round" />
        {mood === "running" && (
          <g transform="translate(40 -22)">
            <g ref={gear}><circle r="16" fill="none" stroke="var(--boat-ink)" strokeWidth="4" strokeDasharray="20 10" /></g>
            <circle r="6" fill="var(--hull-dark)" />
          </g>
        )}
      </g></g>
      <path ref={front} fill="var(--sea-b)" fillOpacity=".92" />
    </svg>
  );
}
