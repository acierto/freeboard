import { useEffect, useId, useRef, useState, type KeyboardEvent, type ReactNode } from "react";

export function Yolo({ children }: { children?: ReactNode }) {
  return <span className="yolo">{children ?? "YOLO"}</span>;
}

export function Switch({ on, set, children, id }: { on: boolean; set: (v: boolean) => void; children: ReactNode; id?: string }) {
  return (
    <button type="button" className="sw" role="switch" id={id} aria-checked={on} onClick={() => set(!on)}>
      <span className="k" />
      {children}
    </button>
  );
}

export function Seg<T extends string>({ value, options, set, label }: { value: T; options: [T, string][]; set: (v: T) => void; label: string }) {
  return (
    <div className="seg" role="group" aria-label={label}>
      {options.map(([v, l]) => (
        <button key={v} type="button" aria-pressed={v === value} onClick={() => set(v)}>
          {l}
        </button>
      ))}
    </div>
  );
}

export function Dropdown<T extends string | number>({ value, options, set, label, id }: { value: T; options: [T, string][]; set: (v: T) => void; label: string; id?: string }) {
  const [open, setOpen] = useState(false);
  const box = useRef<HTMLDivElement>(null);
  const btn = useRef<HTMLButtonElement>(null);
  const uid = useId();
  const items = () => [...(box.current?.querySelectorAll<HTMLButtonElement>("[role=option]") ?? [])];
  useEffect(() => {
    if (!open) return;
    (items().find((i) => i.getAttribute("aria-selected") === "true") ?? items()[0])?.focus();
    const away = (e: MouseEvent) => box.current?.contains(e.target as Node) || setOpen(false);
    document.addEventListener("mousedown", away);
    return () => document.removeEventListener("mousedown", away);
  }, [open]);
  const close = () => {
    setOpen(false);
    btn.current?.focus();
  };
  const key = (e: KeyboardEvent) => {
    const all = items();
    const i = all.indexOf(document.activeElement as HTMLButtonElement);
    const to = { ArrowDown: Math.min(i + 1, all.length - 1), ArrowUp: Math.max(i - 1, 0), Home: 0, End: all.length - 1 }[e.key];
    if (to !== undefined) {
      e.preventDefault();
      all[to]?.focus();
    } else if (e.key === "Escape") {
      e.stopPropagation();
      close();
    } else if (e.key === "Tab") setOpen(false);
  };
  return (
    <div className="dd" ref={box} id={id}>
      <button
        ref={btn} type="button" className="dd-btn" aria-haspopup="listbox" aria-expanded={open} aria-labelledby={`${uid}l ${uid}v`}
        onClick={() => setOpen(!open)}
        onKeyDown={(e) => {
          if (e.key === "ArrowDown" || e.key === "ArrowUp") {
            e.preventDefault();
            setOpen(true);
          }
        }}
      >
        <span id={`${uid}l`} hidden>{label}</span>
        <span id={`${uid}v`}>{options.find(([v]) => v === value)?.[1] ?? value}</span>
      </button>
      {open && (
        <div className="dd-list" role="listbox" aria-label={label} onKeyDown={key}>
          {options.map(([v, l]) => (
            <button key={v} type="button" role="option" tabIndex={-1} aria-selected={v === value} onClick={() => { set(v); close(); }}>
              {l}
            </button>
          ))}
        </div>
      )}
    </div>
  );
}

/** A number typed by hand: applied on Enter or when leaving the field. */
export function NumberField({ value, set, min, max, step, label, id }: { value: number; set: (v: number) => void; min: number; max: number; step: number; label: string; id?: string }) {
  const [text, setText] = useState<string | null>(null);
  const commit = () => {
    const v = Number(text);
    if (text !== null && text.trim() && Number.isFinite(v)) set(Math.min(max, Math.max(min, v)));
    setText(null);
  };
  return <input id={id} type="number" min={min} max={max} step={step} aria-label={label} value={text ?? value} onChange={(e) => setText(e.target.value)} onBlur={commit} onKeyDown={(e) => e.key === "Enter" && commit()} />;
}

/** A modal: focus stays inside, Escape closes, focus returns. */
export function Modal({ close, children, label = "dlg-h", big }: { close: () => void; children: ReactNode; label?: string; /** Fills the window. */ big?: boolean }) {
  const dlg = useRef<HTMLDivElement>(null);
  const shut = useRef(close);
  shut.current = close;
  useEffect(() => {
    const before = document.activeElement as HTMLElement | null;
    const inside = () => [...dlg.current!.querySelectorAll<HTMLElement>("button:not(:disabled),input,textarea,[tabindex='0']")];
    (inside()[0] ?? dlg.current)?.focus();
    const key = (e: globalThis.KeyboardEvent) => {
      if (e.key === "Escape") shut.current();
      if (e.key !== "Tab") return;
      const all = inside();
      const edge = e.shiftKey ? all[0] : all.at(-1);
      if (document.activeElement === edge || !dlg.current!.contains(document.activeElement)) {
        e.preventDefault();
        (e.shiftKey ? all.at(-1) : all[0])?.focus();
      }
    };
    document.addEventListener("keydown", key);
    return () => {
      document.removeEventListener("keydown", key);
      before?.focus?.();
    };
  }, []);
  return (
    <div className="ov" onMouseDown={(e) => e.target === e.currentTarget && close()}>
      <div className={big ? "dlg big" : "dlg"} ref={dlg} role="dialog" aria-modal="true" aria-labelledby={label} tabIndex={-1}>
        {children}
      </div>
    </div>
  );
}
