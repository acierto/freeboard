import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import "./styles/fonts.css";
import "./styles/prototype.css";
import "./styles/app.css";
import { useI18n, type Key } from "./i18n";
import { setBackend } from "./lib/api";
import { connect, openTab, useStore, type Tab } from "./store";
import { AutopilotView } from "./views/Autopilot";
import { Dialogs } from "./views/Dialogs";
import { Overview } from "./views/Overview";
import { Popover } from "./views/Popover";
import { RunsView } from "./views/Runs";

const TABS: [Tab, Key, () => React.ReactNode][] = [["home", "tab.home", Overview], ["auto", "tab.auto", AutopilotView], ["runs", "tab.runs", RunsView]];

function Main() {
  const tab = useStore((s) => s.tab);
  const { t, lang } = useI18n();
  document.documentElement.lang = lang;
  const arrow = (e: React.KeyboardEvent) => {
    const d = { ArrowRight: 1, ArrowLeft: -1 }[e.key];
    if (!d) return;
    const next = TABS[(TABS.findIndex(([x]) => x === tab) + d + TABS.length) % TABS.length][0];
    openTab(next);
    document.getElementById(`t-${next}`)?.focus();
  };
  const View = TABS.find(([x]) => x === tab)![2];
  return (
    <main className="app">
      <div className="tabs" role="tablist" aria-label="Freeboard" onKeyDown={arrow}>
        {TABS.map(([id, key]) => <button key={id} className="tab" role="tab" id={`t-${id}`} aria-selected={tab === id} aria-controls="view" tabIndex={tab === id ? 0 : -1} onClick={() => openTab(id)}>{t(key)}</button>)}
      </div>
      <div className="view" id="view" role="tabpanel" aria-labelledby={`t-${tab}`}><View /></div>
      <Dialogs />
    </main>
  );
}

async function start() {
  if (import.meta.env.MODE === "fixture") {
    // Tests and screenshots only; not part of the shipped bundle.
    setBackend((await import("./lib/fixture")).fixture());
  } else {
    const [{ invoke }, { listen }] = await Promise.all([import("@tauri-apps/api/core"), import("@tauri-apps/api/event")]);
    setBackend({ invoke: (c, a) => invoke(c, a as Record<string, unknown>), listen: (e, f) => void listen(e, (x) => f(x.payload)) });
  }
  const popover = location.hash === "#popover";
  document.documentElement.classList.toggle("popover", popover);
  await connect();
  createRoot(document.getElementById("root")!).render(<StrictMode>{popover ? <Popover /> : <Main />}</StrictMode>);
}
void start();
