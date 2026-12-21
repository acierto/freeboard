import { useLayoutEffect, useRef } from "react";
import type { TLine } from "../lib/types";

const CLASS = { info: "s", say: "t", cmd: "c", out: "o" } as const;

/** Follows the end while the reader is at the end. The browser skips drawing
 * lines that are out of view (content-visibility), so long ones stay quick. */
export function Transcript({ lines, live, empty }: { lines: TLine[]; live?: boolean; empty?: string }) {
  const box = useRef<HTMLDivElement>(null);
  const atEnd = useRef(live);
  useLayoutEffect(() => {
    if (atEnd.current && box.current) box.current.scrollTop = box.current.scrollHeight;
  }, [lines]);
  return (
    <div
      className="term" ref={box} tabIndex={0} role="log" aria-live="off"
      onScroll={(e) => {
        const b = e.currentTarget;
        atEnd.current = live && b.scrollHeight - b.scrollTop - b.clientHeight < 40;
      }}
    >
      {lines.map((l, i) => <div key={i} className={l.gb ? "d" : CLASS[l.kind]}>{l.text}</div>)}
      {!lines.length && empty && <div className="s">{empty}</div>}
      {live && <div className="s">▍</div>}
    </div>
  );
}
