//! The one owner of state. It reads messages from a single queue, asks the
//! trigger engine what to do, and tells the outside world through `Shell`.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::Serialize;
use serde_json::{json, Value};
use tokio::sync::{mpsc, oneshot};

use crate::agent::{self, parse::Tally, presets::{preset, Output}};
use crate::env::UserEnv;
use crate::i18n::{gb, resolve, tr};
use crate::model::*;
use crate::prompt;
use crate::runner::{self, Out, Spec};
use crate::snapshot;
use crate::store::{Point, Store, HISTORY_STEP, KEEP_DAYS, PAGE};
use crate::trigger::{self, reduce, Effect, Event};
use crate::watcher::{self, Source};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    Idle,
    Low,
    Critical,
    Running,
    Done,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Tray {
    pub icon: Icon,
    pub tooltip: String,
    /// Free space beside the icon, when wanted.
    pub title: Option<String>,
    pub lang: &'static str,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Notice {
    pub title: String,
    pub body: String,
    /// "Run now" and "Snooze 1 h" labels, on an ask.
    pub actions: Option<(String, String)>,
    /// A finished run to show; otherwise a click opens the popover.
    pub run: Option<String>,
}

/// The desktop side: windows, tray, notifications.
pub trait Shell: Send + Sync {
    fn emit(&self, event: &str, payload: Value);
    fn tray(&self, t: Tray);
    fn notify(&self, n: Notice);
    fn autostart(&self, on: bool);
}

pub enum Cmd {
    Snapshot,
    Set(Box<SettingsPatch>),
    Detect,
    RenderPrompt(Option<String>),
    AcceptYolo { agent: AgentKind, flag: String },
    RevokeYolo,
    RunNow,
    /// Continue the conversation of a finished run.
    Reply { id: String, text: String },
    Stop,
    Snooze { hours: u32 },
    CancelSnooze,
    Dismiss,
    GetRun { id: String, from: usize },
    /// End a run and answer once nothing is left of it.
    Quit,
}

type Reply = Result<Value, String>;

enum Msg {
    Cmd(Cmd, oneshot::Sender<Reply>),
    Sample(Option<DiskSample>),
    Env(UserEnv, Vec<DetectedAgent>),
    Measured(String),
    /// Runs whose conversation was found after all.
    Found(Vec<(String, String, Option<String>)>),
    Prepared { id: String, env: UserEnv, snapshot: Option<String> },
    Out(String, Out, Option<DiskSample>),
}

pub struct Config {
    pub store: Store,
    pub shell: Arc<dyn Shell>,
    pub disk: Source,
    pub home: PathBuf,
    /// One watcher step; 5 s, shorter in tests.
    pub step: Duration,
    /// None: the person's login shell decides.
    pub env: Option<UserEnv>,
    /// `env::elevated()`; with administrator rights no agent is started.
    pub elevated: bool,
    pub app_version: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
enum Phase {
    Preparing,
    Running,
    Stopping,
}

struct Run {
    rec: RunRecord,
    phase: Phase,
    handle: Option<runner::Handle>,
    lines: Vec<TranscriptLine>,
    tally: Tally,
    begun: Instant,
    limit_min: u32,
    last_run_before: Option<i64>,
    reply: Option<Answer>,
    _lock: std::fs::File,
}

struct Answer {
    to: String,
    session: String,
    text: String,
}

/// Lines kept for a window opened during the run; the file has them all.
const LIVE_LINES: usize = 2000;
const FLASH: Duration = Duration::from_secs(10);
const SNAPSHOT_AGE: Duration = Duration::from_secs(3600);

/// The agent process now running, for an exit that cannot wait for the queue.
static ACTIVE: Mutex<Option<(u32, u64)>> = Mutex::new(None);

/// Last resort when the app is going away: end the agent at once.
pub fn kill_active() {
    if let Some((pid, started)) = ACTIVE.lock().unwrap_or_else(|e| e.into_inner()).take() {
        crate::proc::kill_leftover(pid, started);
    }
}

#[derive(Clone)]
pub struct Orchestrator(mpsc::UnboundedSender<Msg>);

impl Orchestrator {
    /// Must be called inside a tokio runtime.
    pub fn spawn(cfg: Config) -> Orchestrator {
        let (tx, rx) = mpsc::unbounded_channel();
        let interval = Arc::new(AtomicU64::new(watcher::NORMAL));
        let core = Core::new(cfg, tx.clone(), interval.clone());
        let (t, src, step) = (tx.clone(), core.cfg.disk.clone(), core.cfg.step);
        tokio::spawn(watcher::watch(src, interval, step, move |s| t.send(Msg::Sample(s)).is_ok()));
        tokio::spawn(core.run(rx));
        Orchestrator(tx)
    }

    pub async fn call(&self, c: Cmd) -> Reply {
        let (tx, rx) = oneshot::channel();
        self.0.send(Msg::Cmd(c, tx)).map_err(|_| "closed")?;
        rx.await.map_err(|_| "closed".to_string())?
    }
}

struct Core {
    cfg: Config,
    tx: mpsc::UnboundedSender<Msg>,
    interval: Arc<AtomicU64>,
    settings: Settings,
    state: trigger::State,
    env: UserEnv,
    agents: Vec<DetectedAgent>,
    checking: bool,
    failed_reads: u32,
    run: Option<Run>,
    /// Handed to the run that `Event::RunNow` starts.
    reply: Option<Answer>,
    runs: Vec<RunRecord>,
    old_runs: Vec<OldRun>,
    history: Vec<Point>,
    snapshot: Option<(Instant, String)>,
    measuring: bool,
    flash: Option<(Instant, String)>,
    tray: Option<Tray>,
    volume: String,
    quitting: Vec<oneshot::Sender<Reply>>,
}

impl Core {
    fn new(cfg: Config, tx: mpsc::UnboundedSender<Msg>, interval: Arc<AtomicU64>) -> Core {
        let total = (cfg.disk)().map(|d| d.total);
        let settings = cfg.store.load_settings(total);
        let mut runs = cfg.store.runs();
        // Another copy may hold the lock and be running one of these.
        if let Some(_lock) = cfg.store.lock() {
            cfg.store.recover(&mut runs);
        }
        cfg.store.prune(&mut runs, watcher::now());
        let state = cfg.store.load_state();
        Core {
            interval,
            settings,
            state,
            env: cfg.env.clone().unwrap_or_default(),
            agents: vec![],
            checking: false,
            failed_reads: 0,
            run: None,
            reply: None,
            runs,
            old_runs: cfg.store.old_runs(),
            history: cfg.store.history(),
            snapshot: None,
            measuring: false,
            flash: None,
            tray: None,
            volume: crate::disk::volume_name(),
            quitting: vec![],
            tx,
            cfg,
        }
    }

    fn lang(&self) -> &'static str {
        resolve(self.settings.language)
    }
    fn auto(&self) -> &Autopilot {
        &self.settings.autopilot
    }
    fn agent_name(&self) -> String {
        agent::display_name(self.auto())
    }
    fn emit(&self, event: &str, payload: Value) {
        self.cfg.shell.emit(event, payload);
    }

    async fn run(mut self, mut rx: mpsc::UnboundedReceiver<Msg>) {
        self.cfg.shell.autostart(self.settings.start_at_login);
        self.detect();
        self.find_sessions();
        let mut tick = tokio::time::interval(Duration::from_secs(1).min(self.cfg.step));
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tokio::select! {
                m = rx.recv() => match m {
                    Some(m) => self.handle(m),
                    None => return,
                },
                _ = tick.tick() => {
                    if self.state.snoozed_until.is_some() { self.event(Event::Tick) }
                    if self.flash.as_ref().is_some_and(|(t, _)| t.elapsed() >= FLASH) {
                        self.flash = None;
                        self.changed();
                    }
                }
            }
        }
    }

    fn handle(&mut self, m: Msg) {
        match m {
            Msg::Cmd(Cmd::Quit, reply) => {
                if self.run.is_some() {
                    self.stop(Exit::KilledOnQuit);
                    self.quitting.push(reply);
                } else {
                    let _ = reply.send(Ok(Value::Null));
                }
            }
            Msg::Cmd(c, reply) => {
                let r = self.command(c);
                let _ = reply.send(r);
            }
            Msg::Sample(s) => self.sample(s),
            Msg::Env(env, agents) => {
                self.env = env;
                self.agents = agents;
                self.checking = false;
                self.emit("agents:changed", json!({ "agents": self.agents, "checking": false }));
                self.event(Event::SettingsChanged { lines: false });
            }
            Msg::Measured(s) => {
                self.snapshot = Some((Instant::now(), s));
                self.measuring = false;
                self.emit("snapshot:changed", json!({}));
            }
            Msg::Found(list) => {
                for (id, session, words) in list {
                    let Some(r) = self.runs.iter_mut().find(|r| r.id == id) else { continue };
                    r.session = Some(session);
                    r.last_words = r.last_words.take().or(words);
                    self.cfg.store.save_run(r);
                }
                self.emit("runs:changed", json!({ "runs": self.runs }));
            }
            Msg::Prepared { id, env, snapshot } => self.prepared(&id, env, snapshot),
            Msg::Out(id, o, sample) => self.output(&id, o, sample),
        }
    }

    fn command(&mut self, c: Cmd) -> Reply {
        match c {
            Cmd::Snapshot => return Ok(self.everything()),
            Cmd::Set(p) => {
                let next = self.settings.apply(*p)?;
                let old = std::mem::replace(&mut self.settings, next);
                let (a, b) = (&old.autopilot, &self.settings.autopilot);
                let lines = (a.low_pct, a.critical_pct) != (b.low_pct, b.critical_pct);
                if a.agent != b.agent || a.custom_command != b.custom_command || old.agent_paths != self.settings.agent_paths {
                    self.detect();
                }
                if old.start_at_login != self.settings.start_at_login {
                    self.cfg.shell.autostart(self.settings.start_at_login);
                }
                self.settings_changed(lines);
                return Ok(json!(self.settings));
            }
            Cmd::Detect => self.detect(),
            Cmd::RenderPrompt(t) => {
                if self.stale() {
                    self.measure();
                }
                return Ok(json!(self.render(t)));
            }
            Cmd::AcceptYolo { agent, flag } => {
                // Only what the dialog showed, in case it changed meanwhile.
                if agent != self.auto().agent || flag != agent::consent_flag(self.auto()) || flag.is_empty() {
                    return Err("changed".into());
                }
                self.settings.autopilot.consent = Some(agent::consent_for(self.auto(), watcher::now()));
                self.settings_changed(false);
            }
            Cmd::RevokeYolo => {
                self.settings.autopilot.consent = None;
                self.settings_changed(false);
            }
            Cmd::RunNow => return self.run_now(None),
            Cmd::Reply { id, text } => {
                let r = self.runs.iter().find(|r| r.id == id).ok_or("unknown run")?;
                let session = r.session.clone().ok_or("no_session")?;
                // Consent covers the chosen agent only.
                if r.agent != self.auto().agent {
                    return Err("other_agent".into());
                }
                let text = text.trim().to_string();
                if text.is_empty() || text.len() > MAX_PROMPT {
                    return Err("bad_reply".into());
                }
                return self.run_now(Some(Answer { to: id, session, text }));
            }
            Cmd::Stop => self.stop(Exit::Stopped),
            Cmd::Snooze { hours } => self.event(Event::Snooze(hours.clamp(1, 24) as i64 * 3600)),
            Cmd::CancelSnooze => self.event(Event::CancelSnooze),
            Cmd::Dismiss => self.event(Event::NotNow),
            Cmd::GetRun { id, from } => {
                let r = self.runs.iter().find(|r| r.id == id).ok_or("unknown run")?;
                let (lines, more) = self.cfg.store.transcript(&id, from);
                return Ok(json!({ "run": r, "lines": lines, "next": more.then_some(from + PAGE) }));
            }
            Cmd::Quit => unreachable!("handled above"),
        }
        Ok(Value::Null)
    }

    /// Started by the person: a cleanup, or a reply in an earlier one.
    fn run_now(&mut self, reply: Option<Answer>) -> Reply {
        if self.run.is_some() {
            return Err("busy".into());
        }
        if self.cfg.elevated {
            return Err("elevated".into());
        }
        if !agent::consent_ok(self.auto()) {
            return Err("no_consent".into());
        }
        if agent::find(&self.settings, &self.env, self.auto().agent).is_none() {
            self.detect();
            return Err("agent_missing".into());
        }
        self.reply = reply;
        self.event(Event::RunNow);
        self.reply = None;
        self.run.as_ref().map(|r| json!(r.rec.id)).ok_or("busy".into())
    }

    fn settings_changed(&mut self, lines: bool) {
        self.cfg.store.save_settings(&self.settings);
        self.emit("settings:changed", json!({ "settings": self.settings, "lang": self.lang(), "defaultPrompt": prompt::default_template(self.lang()), "consentFlag": agent::consent_flag(self.auto()), "agentName": self.agent_name() }));
        self.event(Event::SettingsChanged { lines });
        self.pace();
    }

    fn detect(&mut self) {
        self.checking = true;
        self.emit("agents:changed", json!({ "agents": self.agents, "checking": true }));
        let (tx, s, fixed) = (self.tx.clone(), self.settings.clone(), self.cfg.env.clone());
        tokio::spawn(async move {
            let env = match fixed {
                Some(e) => e,
                None => UserEnv::load().await,
            };
            let agents = agent::detect(&s, &env).await;
            let _ = tx.send(Msg::Env(env, agents));
        });
    }

    /// So that runs without a conversation on record can be answered too.
    fn find_sessions(&self) {
        let runs: Vec<_> = self.runs.iter().filter(|r| r.session.is_none()).map(|r| (r.id.clone(), r.agent, r.started_at)).collect();
        let (tx, store, home) = (self.tx.clone(), self.cfg.store.clone(), self.cfg.home.clone());
        tokio::task::spawn_blocking(move || {
            let found: Vec<_> = runs
                .into_iter()
                .filter_map(|(id, agent, at)| {
                    let prompt = std::fs::read_to_string(store.run_dir(&id).join("prompt.md")).ok()?;
                    let session = agent::sessions::find(&home, agent, &prompt, at)?;
                    Some((id.clone(), session, last_words(&store.whole_transcript(&id))))
                })
                .collect();
            if !found.is_empty() {
                let _ = tx.send(Msg::Found(found));
            }
        });
    }

    // ----- free space -----------------------------------------------------

    fn sample(&mut self, s: Option<DiskSample>) {
        let Some(d) = s else {
            self.failed_reads += 1;
            if self.failed_reads == 3 {
                self.emit("disk:update", json!({ "diskError": true }));
            }
            return;
        };
        self.failed_reads = 0;
        if self.history.last().is_none_or(|h| d.at - h.0 >= HISTORY_STEP || d.at < h.0) {
            self.remember(d);
        }
        self.event(Event::Sample(d));
        self.emit("disk:update", json!({ "disk": d, "diskError": false }));
        if let Some(r) = &self.run {
            self.emit("run:progress", json!({ "phase": r.phase, "categories": r.tally.get() }));
        }
        // Measure folders a little before they are needed.
        let near = d.free < self.auto().line_bytes(Line::Low, d.total) + d.total / 10;
        if near && self.stale() {
            self.measure();
        }
        self.pace();
    }

    fn remember(&mut self, d: DiskSample) {
        self.history.retain(|h| h.0 > d.at - KEEP_DAYS * 86400 && h.0 <= d.at);
        self.history.push((d.at, d.free, d.total));
        self.cfg.store.save_history(&self.history);
        self.emit("history:changed", json!({ "history": self.history }));
    }

    fn pace(&self) {
        let low = self.state.last_sample.is_some_and(|d| d.free < self.auto().line_bytes(Line::Low, d.total));
        let secs = if self.run.is_some() { watcher::RUNNING } else if low { watcher::UNDER_LOW } else { watcher::NORMAL };
        self.interval.store(secs, Ordering::Relaxed);
    }

    fn stale(&self) -> bool {
        !self.measuring && self.snapshot.as_ref().is_none_or(|(t, _)| t.elapsed() > SNAPSHOT_AGE)
    }

    fn scan_job(&self) -> impl FnOnce() -> String + Send + 'static {
        let (home, extra) = (self.cfg.home.clone(), self.settings.project_roots.clone());
        move || snapshot::scan(&home, &snapshot::roots(&home, &extra), snapshot::BUDGET, snapshot::MAX_FILES)
    }

    fn measure(&mut self) {
        self.measuring = true;
        let (tx, job) = (self.tx.clone(), self.scan_job());
        tokio::task::spawn_blocking(move || tx.send(Msg::Measured(job())));
    }

    fn render(&self, template: Option<String>) -> String {
        let lang = self.lang();
        let d = self.state.last_sample.unwrap_or(DiskSample { free: 0, total: 0, at: 0, on_battery: false });
        let snap = match &self.snapshot {
            Some((_, s)) => s.clone(),
            None => format!("  {}", tr(lang, "pr.measuring", &[])),
        };
        prompt::render(&template.unwrap_or_else(|| prompt::template(self.auto(), lang)), &prompt::Vars::new(&self.settings, d, &snap, lang))
    }

    // ----- decisions ------------------------------------------------------

    fn event(&mut self, ev: Event) {
        let a = trigger::Agent {
            consent: agent::consent_ok(self.auto()) && !self.cfg.elevated,
            // Not known yet right after the start: let the run find out.
            found: self.agents.is_empty() || self.agents.iter().any(|x| x.id == self.auto().agent && x.found),
        };
        let (next, effects) = reduce(&self.state, self.auto(), a, ev, watcher::now());
        let moved = next != self.state;
        let only_sample = moved && trigger::State { last_sample: self.state.last_sample, ..next.clone() } == self.state;
        self.state = next;
        for e in effects {
            match e {
                Effect::Ask(line, note) => self.ask(line, note),
                Effect::StartRun(reason) => self.start(reason),
            }
        }
        if moved && !only_sample {
            self.cfg.store.save_state(&self.state);
            self.changed();
        } else if moved {
            self.show_tray();
        }
    }

    /// The dot, the snooze or the green check changed.
    fn changed(&mut self) {
        self.emit("trigger:changed", json!({ "trigger": self.state, "flash": self.flash.as_ref().map(|f| &f.1) }));
        self.show_tray();
    }

    fn note_text(&self, n: Note) -> String {
        let (l, name) = (self.lang(), self.agent_name());
        match n {
            Note::NoConsent => tr(l, "note.noConsent", &[]),
            Note::AgentMissing => tr(l, "note.missing", &[("agent", &name)]),
            Note::Cooldown { ago_min, wait_h } => {
                let ago = if ago_min < 60 { tr(l, "t.min", &[("n", &ago_min.to_string())]) } else { tr(l, "t.h", &[("n", &((ago_min + 30) / 60).to_string())]) };
                tr(l, "note.cooldown", &[("ago", &ago), ("wait", &wait_h.to_string())])
            }
            Note::OnBattery => tr(l, "note.battery", &[]),
            Note::RunFailed => tr(l, "note.failed", &[]),
        }
    }

    fn ask(&mut self, line: Line, note: Option<Note>) {
        let l = self.lang();
        let free = gb(l, self.state.last_sample.map_or(0, |d| d.free));
        let why = match note {
            Some(n) => self.note_text(n),
            None => tr(l, "ask.body", &[("agent", &self.agent_name())]),
        };
        self.cfg.shell.notify(Notice {
            title: tr(l, if line == Line::Critical { "ask.critical" } else { "ask.low" }, &[]),
            body: format!("{} {why}", tr(l, "nt.free", &[("free", &free)])),
            actions: Some((tr(l, "act.runNow", &[]), tr(l, "act.snooze", &[]))),
            run: None,
        });
    }

    fn show_tray(&mut self) {
        let l = self.lang();
        let d = self.state.last_sample;
        let free = gb(l, d.map_or(0, |d| d.free));
        let pct = d.map_or(0.0, |d| d.free as f64 / d.total.max(1) as f64 * 100.0);
        let v = [("free", free.as_str())];
        let (icon, tooltip) = match (&self.run, &self.flash, self.state.pending) {
            (Some(r), _, _) => (Icon::Running, tr(l, "tray.running", &[("agent", &r.rec.agent_name)])),
            (_, _, Some(Line::Critical)) => (Icon::Critical, tr(l, "tray.critical", &v)),
            (_, _, Some(Line::Low)) => (Icon::Low, tr(l, "tray.low", &v)),
            (_, Some((_, id)), _) => {
                let freed = self.runs.iter().find(|r| r.id == *id).map_or(0, freed);
                (Icon::Done, tr(l, "nt.freed", &[("gb", &gb(l, freed.max(0) as u64))]))
            }
            _ => (Icon::Idle, tr(l, "tray.idle", &[("free", &free), ("pct", &format!("{pct:.0}"))])),
        };
        let t = Tray { icon, tooltip, title: (self.settings.menu_bar_free_space && d.is_some()).then_some(free), lang: l };
        if self.tray.as_ref() != Some(&t) {
            self.cfg.shell.tray(t.clone());
            self.tray = Some(t);
        }
    }

    // ----- runs -----------------------------------------------------------

    fn start(&mut self, reason: Reason) {
        if self.run.is_some() {
            return;
        }
        let Some(lock) = self.cfg.store.lock() else {
            tracing::warn!("another copy of Freeboard is running an agent");
            return;
        };
        let d = self.state.last_sample.unwrap_or(DiskSample { free: 0, total: 0, at: 0, on_battery: false });
        let id = ulid::Ulid::new().to_string();
        let rec = RunRecord {
            v: 1, id: id.clone(), agent: self.auto().agent, agent_name: self.agent_name(), reason,
            started_at: watcher::now(), ended_at: None, free_before: d.free, free_after: None, total: d.total,
            exit: None, code: None, error: None, categories: BTreeMap::new(), pid: None, pid_started: None,
            session: self.reply.as_ref().map(|r| r.session.clone()), last_words: None, reply_to: self.reply.as_ref().map(|r| r.to.clone()),
        };
        self.flash = None;
        let reply = self.reply.take();
        let answers = reply.is_some();
        self.run = Some(Run { rec, reply, phase: Phase::Preparing, handle: None, lines: vec![], tally: Tally::default(), begun: Instant::now(), limit_min: self.auto().limit_min, last_run_before: self.state.last_run_at, _lock: lock });
        self.event(Event::RunStarted);
        self.emit("run:started", json!({ "run": self.live() }));
        self.pace();
        // A fresh look at the PATH and the folders, away from the queue.
        let (tx, fixed) = (self.tx.clone(), self.cfg.env.clone());
        let job = (!answers && self.snapshot.as_ref().is_none_or(|(t, _)| t.elapsed() > SNAPSHOT_AGE)).then(|| self.scan_job());
        tokio::spawn(async move {
            let env = async {
                match fixed {
                    Some(e) => e,
                    None => UserEnv::load().await,
                }
            };
            let snap = async {
                match job {
                    Some(j) => tokio::task::spawn_blocking(j).await.ok(),
                    None => None,
                }
            };
            let (env, snapshot) = tokio::join!(env, snap);
            let _ = tx.send(Msg::Prepared { id, env, snapshot });
        });
    }

    fn prepared(&mut self, id: &str, env: UserEnv, snap: Option<String>) {
        self.env = env;
        if let Some(s) = snap {
            self.snapshot = Some((Instant::now(), s));
        }
        let Some(r) = self.run.as_ref().filter(|r| r.rec.id == id) else { return };
        if r.phase == Phase::Stopping {
            let why = r.rec.exit.unwrap_or(Exit::Stopped);
            return self.finish(why, None, None, None);
        }
        // Settings may have changed while folders were measured.
        if !agent::consent_ok(self.auto()) || r.rec.agent != self.auto().agent {
            return self.blocked(Note::NoConsent);
        }
        let (text, session) = match &r.reply {
            Some(a) => (a.text.clone(), Some(a.session.as_str())),
            None => (self.render(None), None),
        };
        let dir = match self.cfg.store.create_run(id, &text) {
            Ok(d) => d,
            Err(e) => return self.finish(Exit::Failed, None, Some(e.to_string()), None),
        };
        let prompt_file = dir.join("prompt.md");
        let Some(l) = agent::launch(&self.settings, &self.env, &text, &prompt_file, session) else { return self.blocked(Note::AgentMissing) };
        let output = preset(self.auto().agent).output;
        let gbs = |b: u64| format!("{:.1}", b as f64 / GB as f64).into();
        let d = self.state.last_sample;
        let spec = Spec {
            intro: session.is_some().then(|| text.clone()),
            env: vec![
                ("PATH".into(), self.env.path_for(&l.program)),
                ("FREEBOARD_RUN_ID".into(), id.into()),
                ("FREEBOARD_FREE_GB".into(), gbs(d.map_or(0, |d| d.free))),
                ("FREEBOARD_TARGET_GB".into(), gbs(d.map_or(0, |d| pct_bytes(self.auto().target_pct, d.total)))),
                ("NO_COLOR".into(), "1".into()),
                ("CI".into(), "1".into()),
            ],
            program: l.program,
            args: l.args,
            feed: l.feed,
            transcript: dir.join("transcript.jsonl"),
            prompt_file,
            cwd: self.cfg.home.clone(),
            output,
            limit: Duration::from_secs(r.limit_min as u64 * 60),
            first_output: (output != Output::Plain).then_some(Duration::from_secs(120)),
        };
        let (tx, mut rx) = mpsc::unbounded_channel();
        let handle = match runner::start(spec, tx) {
            Ok(h) => h,
            Err(e) => return self.finish(Exit::Failed, None, Some(e.to_string()), None),
        };
        let auto = matches!(r.rec.reason, Reason::LowAuto | Reason::CriticalAuto);
        *ACTIVE.lock().unwrap() = handle.pid_started.map(|t| (handle.pid, t));
        if let Some(r) = &mut self.run {
            (r.rec.pid, r.rec.pid_started) = (Some(handle.pid), handle.pid_started);
            r.handle = Some(handle);
            r.phase = Phase::Running;
            r.begun = Instant::now();
            self.cfg.store.save_run(&r.rec);
        }
        self.emit("run:started", json!({ "run": self.live() }));
        if auto && self.auto().notify {
            let (l, n) = (self.lang(), self.agent_name());
            self.cfg.shell.notify(Notice { title: tr(l, "nt.started", &[("agent", &n)]), body: tr(l, "nt.startedBody", &[]), actions: None, run: None });
        }
        let (out, id, disk) = (self.tx.clone(), id.to_string(), self.cfg.disk.clone());
        tokio::spawn(async move {
            while let Some(o) = rx.recv().await {
                let mut sample = None;
                if matches!(o, Out::Ended { .. }) {
                    // Freed space shows a moment after the files are gone.
                    tokio::time::sleep(Duration::from_secs(1)).await;
                    let d = disk.clone();
                    sample = tokio::task::spawn_blocking(move || d()).await.ok().flatten();
                }
                let _ = out.send(Msg::Out(id.clone(), o, sample));
            }
        });
    }

    /// The run turned out to be impossible; nothing was started.
    fn blocked(&mut self, note: Note) {
        let Some(r) = self.run.take() else { return };
        let _ = std::fs::remove_dir_all(self.cfg.store.run_dir(&r.rec.id));
        self.state.last_run_at = r.last_run_before;
        self.event(Event::RunBlocked(r.rec.reason, note));
        self.emit("run:ended", json!({ "run": null, "blocked": note }));
        self.detect();
        self.quit_done();
    }

    fn stop(&mut self, why: Exit) {
        let Some(r) = &mut self.run else { return };
        r.phase = Phase::Stopping;
        match &mut r.handle {
            Some(h) => h.stop(why),
            None => r.rec.exit = Some(why), // Still preparing: ends in `prepared`.
        }
        self.cfg.shell.emit("run:progress", json!({ "phase": Phase::Stopping, "categories": r.tally.get() }));
    }

    fn output(&mut self, id: &str, o: Out, sample: Option<DiskSample>) {
        let Some(r) = self.run.as_mut().filter(|r| r.rec.id == id) else { return };
        match o {
            Out::Lines(lines) => {
                let sized = lines.iter().any(|l| l.gb.is_some());
                lines.iter().for_each(|l| r.tally.add(l));
                self.cfg.shell.emit("run:line", json!(lines));
                if sized {
                    self.cfg.shell.emit("run:progress", json!({ "phase": r.phase, "categories": r.tally.get() }));
                }
                r.lines.extend(lines);
                let extra = r.lines.len().saturating_sub(LIVE_LINES);
                r.lines.drain(..extra);
            }
            Out::Ended { exit, code, error, session } => {
                r.rec.session = session.or(r.rec.session.take());
                self.finish(exit, code, error, sample)
            }
        }
    }

    fn finish(&mut self, exit: Exit, code: Option<i32>, error: Option<String>, sample: Option<DiskSample>) {
        ACTIVE.lock().unwrap().take();
        if let Some(d) = sample {
            self.event(Event::Sample(d));
            self.emit("disk:update", json!({ "disk": d, "diskError": false }));
        }
        let Some(mut r) = self.run.take() else { return };
        let _ = self.cfg.store.create_dir_for(&r.rec.id);
        r.rec.free_after = self.state.last_sample.map(|d| d.free);
        r.rec.ended_at = Some(watcher::now());
        (r.rec.exit, r.rec.code, r.rec.error, r.rec.categories) = (Some(exit), code, error, r.tally.get().clone());
        (r.rec.pid, r.rec.pid_started) = (None, None);
        r.rec.last_words = last_words(&r.lines);
        self.cfg.store.save_run(&r.rec);
        tracing::info!("run {} ended: {exit:?} after {:?}", r.rec.id, r.begun.elapsed());
        self.runs.insert(0, r.rec.clone());
        self.flash = (exit == Exit::Done).then(|| (Instant::now(), r.rec.id.clone()));
        self.event(Event::RunEnded { failed: matches!(exit, Exit::Failed | Exit::Timeout | Exit::WaitingInput) });
        // Both sides of the jump, for the chart.
        if let Some(d) = self.state.last_sample {
            self.history.push((r.rec.started_at, r.rec.free_before, r.rec.total));
            self.history.sort_by_key(|h| h.0);
            self.remember(DiskSample { at: r.rec.ended_at.unwrap_or(d.at).max(r.rec.started_at + 1), ..d });
        }
        self.emit("run:ended", json!({ "run": null, "runs": self.runs, "ended": r.rec.id }));
        self.changed();
        if self.auto().notify && !matches!(exit, Exit::Stopped | Exit::KilledOnQuit) {
            let l = self.lang();
            let n = r.rec.agent_name.as_str();
            let (title, body) = match exit {
                Exit::Done => (tr(l, "nt.freed", &[("gb", &gb(l, freed(&r.rec).max(0) as u64))]), tr(l, "nt.done", &[("agent", n)])),
                _ => (tr(l, "nt.stopped", &[]), tr(l, &format!("nt.{}", serde_json::to_value(exit).unwrap().as_str().unwrap_or("failed")), &[("agent", n)])),
            };
            self.cfg.shell.notify(Notice { title, body, actions: None, run: Some(r.rec.id.clone()) });
        }
        self.pace();
        self.quit_done();
    }

    fn quit_done(&mut self) {
        for q in self.quitting.drain(..) {
            let _ = q.send(Ok(Value::Null));
        }
    }

    // ----- the interface --------------------------------------------------

    fn live(&self) -> Value {
        let Some(r) = &self.run else { return Value::Null };
        json!({
            "id": r.rec.id, "agent": r.rec.agent, "agentName": r.rec.agent_name, "reason": r.rec.reason, "replyTo": r.rec.reply_to,
            "startedAt": r.rec.started_at, "freeBefore": r.rec.free_before, "limitMin": r.limit_min,
            "phase": r.phase, "categories": r.tally.get(), "lines": r.lines,
        })
    }

    fn everything(&self) -> Value {
        json!({
            "disk": self.state.last_sample, "diskError": self.failed_reads >= 3, "volume": self.volume,
            "trigger": self.state, "flash": self.flash.as_ref().map(|f| &f.1),
            "run": self.live(), "settings": self.settings, "lang": self.lang(),
            "agentName": self.agent_name(), "consentFlag": agent::consent_flag(self.auto()),
            "agents": self.agents, "checking": self.checking, "runs": self.runs, "oldRuns": self.old_runs,
            "history": self.history, "defaultPrompt": prompt::default_template(self.lang()),
            "version": self.cfg.app_version, "os": std::env::consts::OS, "elevated": self.cfg.elevated,
        })
    }
}

fn last_words(lines: &[TranscriptLine]) -> Option<String> {
    lines.iter().rfind(|l| l.kind == LineKind::Say).map(|l| l.text.trim().chars().take(4000).collect())
}

fn freed(r: &RunRecord) -> i64 {
    r.free_after.map_or(0, |a| a as i64 - r.free_before as i64)
}
