//! The trigger engine: a pure reducer with no clock, disk or process access.
//! Each line (Low, Critical) fires once as free space drops past it, then
//! waits until free space climbs 1% of the disk back above it.

use serde::{Deserialize, Serialize};

use crate::model::{Autopilot, DiskSample, Line, Mode, Note, Reason};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct State {
    pub pending: Option<Line>,
    pub note: Option<Note>,
    pub armed_low: bool,
    pub armed_critical: bool,
    pub snoozed_until: Option<i64>,
    pub snoozed_line: Option<Line>,
    pub last_run_at: Option<i64>,
    pub last_sample: Option<DiskSample>,
    /// A run is active. Never loaded as true: no run survives a restart.
    #[serde(skip)]
    pub running: bool,
}

impl Default for State {
    fn default() -> Self {
        State { pending: None, note: None, armed_low: true, armed_critical: true, snoozed_until: None, snoozed_line: None, last_run_at: None, last_sample: None, running: false }
    }
}

/// What the reducer needs to know about the agent, checked by the caller.
#[derive(Debug, Clone, Copy)]
pub struct Agent {
    pub consent: bool,
    pub found: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Event {
    Sample(DiskSample),
    RunNow,
    /// Seconds.
    Snooze(i64),
    CancelSnooze,
    NotNow,
    RunStarted,
    /// The run could not start after all.
    RunBlocked(Reason, Note),
    /// `failed`: it ended by itself without finishing (not Stop, not done).
    RunEnded { failed: bool },
    Tick,
    /// `lines`: a line moved, so both are judged afresh from where space is now.
    SettingsChanged { lines: bool },
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Effect {
    /// Ask with a dot and one notification.
    Ask(Line, Option<Note>),
    StartRun(Reason),
}

impl State {
    fn armed(&self, l: Line) -> bool {
        match l {
            Line::Low => self.armed_low,
            Line::Critical => self.armed_critical,
        }
    }
    fn arm(&mut self, l: Line, v: bool) {
        match l {
            Line::Low => self.armed_low = v,
            Line::Critical => self.armed_critical = v,
        }
    }
    fn clear_ask(&mut self) {
        self.pending = None;
        self.note = None;
    }
    fn clear_snooze(&mut self) {
        self.snoozed_until = None;
        self.snoozed_line = None;
    }
    fn ask(&mut self, l: Line, note: Option<Note>, fx: &mut Vec<Effect>) {
        self.pending = Some(l);
        self.note = note;
        fx.push(Effect::Ask(l, note));
    }
    /// The deepest line free space is under and that is not switched off.
    fn under(&self, cfg: &Autopilot) -> Option<Line> {
        let d = self.last_sample?;
        [Line::Critical, Line::Low].into_iter().find(|&l| d.free < cfg.line_bytes(l, d.total) && cfg.mode(l) != Mode::Off)
    }
}

/// Checks for an automatic run, in the order they are explained.
fn blocked(s: &State, cfg: &Autopilot, a: Agent, d: DiskSample, now: i64) -> Option<Note> {
    if !a.consent {
        return Some(Note::NoConsent);
    }
    if !a.found {
        return Some(Note::AgentMissing);
    }
    if let Some(last) = s.last_run_at {
        // A clock set back must not lift the wait or stretch it for ever.
        let ago = (now - last).max(0);
        if ago < cfg.cooldown_h as i64 * 3600 {
            return Some(Note::Cooldown { ago_min: (ago / 60) as u32, wait_h: cfg.cooldown_h });
        }
    }
    (cfg.only_on_power && d.on_battery).then_some(Note::OnBattery)
}

pub fn reduce(s: &State, cfg: &Autopilot, a: Agent, ev: Event, now: i64) -> (State, Vec<Effect>) {
    let mut s = s.clone();
    let mut fx = Vec::new();
    match ev {
        Event::Sample(d) => {
            s.last_sample = Some(d);
            for l in [Line::Low, Line::Critical] {
                if d.free > cfg.line_bytes(l, d.total) + d.total / 100 {
                    s.arm(l, true);
                }
            }
            // The run is already dealing with it; the lines are judged when it ends.
            if s.running {
                return (s, fx);
            }
            let under = |l| d.free < cfg.line_bytes(l, d.total);
            // An ask follows free space back up.
            if let Some(p) = s.pending {
                if !under(Line::Low) {
                    s.clear_ask();
                } else if p == Line::Critical && !under(Line::Critical) {
                    if cfg.low_mode == Mode::Off { s.clear_ask() } else { s.pending = Some(Line::Low) }
                }
            }
            if s.snoozed_until.is_some() && !under(Line::Low) {
                s.clear_snooze();
            }
            let fired = [Line::Critical, Line::Low].map(|l| (l, under(l) && s.armed(l)));
            for (l, f) in fired {
                if f {
                    s.arm(l, false);
                }
            }
            for (l, f) in fired {
                if !f || cfg.mode(l) == Mode::Off {
                    continue;
                }
                if l == Line::Low && (s.snoozed_until.is_some() || s.pending == Some(Line::Critical)) {
                    continue;
                }
                s.clear_snooze(); // Critical interrupts a snooze.
                match cfg.mode(l) {
                    Mode::Run => match blocked(&s, cfg, a, d, now) {
                        None => fx.push(Effect::StartRun(if l == Line::Low { Reason::LowAuto } else { Reason::CriticalAuto })),
                        why => s.ask(l, why, &mut fx),
                    },
                    _ => s.ask(l, None, &mut fx),
                }
                break; // Critical beats Low when both fire on one sample.
            }
        }
        Event::RunNow if !s.running => fx.push(Effect::StartRun(match s.pending {
            Some(Line::Low) => Reason::LowAsked,
            Some(Line::Critical) => Reason::CriticalAsked,
            None => Reason::Manual,
        })),
        Event::RunNow => {}
        Event::Snooze(secs) => {
            if let Some(p) = s.pending {
                s.clear_ask();
                s.snoozed_until = Some(now + secs);
                s.snoozed_line = Some(p);
            }
        }
        Event::CancelSnooze => {
            let line = s.under(cfg).or(s.snoozed_line);
            if s.snoozed_until.is_some() {
                s.clear_snooze();
                s.pending = line;
            }
        }
        Event::NotNow => s.clear_ask(),
        Event::RunStarted => {
            s.running = true;
            s.last_run_at = Some(now);
            s.clear_ask();
            s.clear_snooze();
        }
        Event::RunBlocked(reason, note) => {
            s.running = false;
            let line = match reason {
                Reason::LowAuto | Reason::LowAsked => Line::Low,
                Reason::CriticalAuto | Reason::CriticalAsked => Line::Critical,
                Reason::Manual => return (s, fx), // The person is looking at the window.
            };
            s.ask(line, Some(note), &mut fx);
        }
        Event::RunEnded { failed } => {
            s.running = false;
            // Lines stay disarmed until free space is really back above them,
            // so a run that freed too little never starts another by itself.
            if let Some(d) = s.last_sample {
                for l in [Line::Low, Line::Critical] {
                    if d.free < cfg.line_bytes(l, d.total) {
                        s.arm(l, false);
                    }
                }
            }
            if failed {
                if let Some(l) = s.under(cfg) {
                    // The run's own notification already says it failed.
                    s.pending = Some(l);
                    s.note = Some(Note::RunFailed);
                }
            }
        }
        Event::Tick => {
            if s.snoozed_until.is_some_and(|t| now >= t) {
                s.clear_snooze();
                if !s.running {
                    if let Some(l) = s.under(cfg) {
                        s.ask(l, None, &mut fx);
                    }
                }
            }
        }
        Event::SettingsChanged { lines } => {
            if s.note == Some(Note::NoConsent) && a.consent || s.note == Some(Note::AgentMissing) && a.found {
                s.note = None;
            }
            if lines {
                if let Some(d) = s.last_sample {
                    // Moving a line past where space already is must not
                    // start a run while someone drags it.
                    for l in [Line::Low, Line::Critical] {
                        s.arm(l, d.free >= cfg.line_bytes(l, d.total));
                    }
                }
            }
            if s.pending.is_some() {
                s.pending = s.under(cfg);
                if s.pending.is_none() {
                    s.note = None;
                }
            }
        }
    }
    (s, fx)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::GB;
    use proptest::prelude::*;

    const OK: Agent = Agent { consent: true, found: true };
    const TOTAL: u64 = 500 * GB; // Low 20% = 100 GB, Critical 5% = 25 GB, 1% = 5 GB

    struct Sim {
        s: State,
        cfg: Autopilot,
        a: Agent,
        now: i64,
    }
    impl Sim {
        fn new() -> Sim {
            let mut m = Sim { s: State::default(), cfg: Autopilot::default(), a: OK, now: 1_000_000 };
            assert!(m.free(200).is_empty());
            m
        }
        fn ev(&mut self, e: Event) -> Vec<Effect> {
            let (s, fx) = reduce(&self.s, &self.cfg, self.a, e, self.now);
            self.s = s;
            fx
        }
        fn at(&mut self, free: u64, on_battery: bool) -> Vec<Effect> {
            self.now += 60;
            self.ev(Event::Sample(DiskSample { free: free * GB, total: TOTAL, at: self.now, on_battery }))
        }
        fn free(&mut self, gb: u64) -> Vec<Effect> {
            self.at(gb, false)
        }
    }

    #[test]
    fn low_asks_once_per_crossing() {
        let mut m = Sim::new();
        assert_eq!(m.free(99), [Effect::Ask(Line::Low, None)]);
        assert!(m.free(98).is_empty());
        assert!(m.free(102).is_empty(), "above the line: the dot goes");
        assert_eq!(m.s.pending, None);
        assert!(m.free(99).is_empty(), "not re-armed within 1%");
        m.free(106);
        assert_eq!(m.free(99), [Effect::Ask(Line::Low, None)]);
    }

    #[test]
    fn critical_beats_low_on_one_sample() {
        let mut m = Sim::new();
        assert_eq!(m.free(20), [Effect::StartRun(Reason::CriticalAuto)]);
        assert!(!m.s.armed_low && !m.s.armed_critical);
    }

    #[test]
    fn critical_off_still_lets_low_ask() {
        let mut m = Sim::new();
        m.cfg.critical_mode = Mode::Off;
        assert_eq!(m.free(20), [Effect::Ask(Line::Low, None)]);
    }

    #[test]
    fn an_open_low_ask_turns_critical_and_back() {
        let mut m = Sim::new();
        m.cfg.critical_mode = Mode::Ask;
        m.free(90);
        assert_eq!(m.free(20), [Effect::Ask(Line::Critical, None)]);
        assert!(m.free(40).is_empty());
        assert_eq!(m.s.pending, Some(Line::Low));
    }

    #[test]
    fn blocked_runs_become_asks_in_order() {
        let try_with = |f: &dyn Fn(&mut Sim), batt| {
            let mut m = Sim::new();
            f(&mut m);
            m.at(20, batt)
        };
        let ask = |n| vec![Effect::Ask(Line::Critical, Some(n))];
        assert_eq!(try_with(&|m| m.a = Agent { consent: false, found: false }, false), ask(Note::NoConsent));
        assert_eq!(try_with(&|m| m.a.found = false, false), ask(Note::AgentMissing));
        assert_eq!(try_with(&|m| m.s.last_run_at = Some(m.now - 7140), false), ask(Note::Cooldown { ago_min: 120, wait_h: 6 }));
        assert_eq!(try_with(&|m| m.cfg.only_on_power = true, true), ask(Note::OnBattery));
        assert_eq!(try_with(&|m| m.cfg.only_on_power = true, false), [Effect::StartRun(Reason::CriticalAuto)]);
    }

    #[test]
    fn snooze_hides_low_but_not_critical() {
        let mut m = Sim::new();
        m.free(90);
        m.ev(Event::Snooze(3600));
        assert_eq!(m.s.pending, None);
        assert!(m.ev(Event::Tick).is_empty());
        m.now += 3600;
        assert_eq!(m.ev(Event::Tick), [Effect::Ask(Line::Low, None)]);
        m.ev(Event::Snooze(3600));
        assert_eq!(m.free(20), [Effect::StartRun(Reason::CriticalAuto)]);
        assert_eq!(m.s.snoozed_until, None);
    }

    #[test]
    fn cancelling_a_snooze_brings_the_dot_back_quietly() {
        let mut m = Sim::new();
        m.free(90);
        m.ev(Event::Snooze(3600));
        assert!(m.ev(Event::CancelSnooze).is_empty());
        assert_eq!(m.s.pending, Some(Line::Low));
    }

    #[test]
    fn a_run_that_frees_too_little_does_not_start_another() {
        let mut m = Sim::new();
        m.free(20);
        m.ev(Event::RunStarted);
        assert!(m.free(19).is_empty());
        assert!(m.ev(Event::RunEnded { failed: false }).is_empty());
        m.now += 100 * 3600;
        assert!(m.free(18).is_empty(), "still disarmed after the wait");
        assert_eq!(m.s.pending, None);
    }

    #[test]
    fn a_failed_run_leaves_a_dot_never_a_retry() {
        let mut m = Sim::new();
        m.free(20);
        m.ev(Event::RunStarted);
        assert!(m.ev(Event::RunEnded { failed: true }).is_empty());
        assert_eq!((m.s.pending, m.s.note), (Some(Line::Critical), Some(Note::RunFailed)));
    }

    #[test]
    fn dragging_a_line_never_fires() {
        let mut m = Sim::new();
        m.free(110);
        m.cfg.low_pct = 40.0;
        m.cfg.low_mode = Mode::Run;
        assert!(m.ev(Event::SettingsChanged { lines: true }).is_empty());
        assert!(m.free(109).is_empty());
    }

    #[test]
    fn starting_below_a_line_asks_once_and_a_restart_does_not_repeat_it() {
        let mut m = Sim { s: State::default(), cfg: Autopilot::default(), a: OK, now: 0 };
        assert_eq!(m.free(90), [Effect::Ask(Line::Low, None)]);
        m.s = serde_json::from_str(&serde_json::to_string(&m.s).unwrap()).unwrap();
        assert!(m.free(89).is_empty());
        assert_eq!(m.s.pending, Some(Line::Low), "the dot survives a restart");
    }

    #[test]
    fn run_now_takes_its_reason_from_the_dot_and_refuses_a_second_run() {
        let mut m = Sim::new();
        assert_eq!(m.ev(Event::RunNow), [Effect::StartRun(Reason::Manual)]);
        m.free(90);
        assert_eq!(m.ev(Event::RunNow), [Effect::StartRun(Reason::LowAsked)]);
        m.ev(Event::RunStarted);
        assert!(m.ev(Event::RunNow).is_empty());
    }

    proptest! {
        /// Any sequence of samples and clicks: at most one run at a time, at
        /// most one automatic start per wait, and one firing per crossing.
        #[test]
        fn never_loops(steps in prop::collection::vec((0u8..10, 1u64..300), 1..300), low_run: bool) {
            let mut m = Sim::new();
            if low_run { m.cfg.low_mode = Mode::Run; }
            let mut last_auto: Option<i64> = None;
            let mut rearmed = [true, true];
            for (op, v) in steps {
                let fx = match op {
                    0..=5 => m.free(v),
                    6 => { m.now += v as i64 * 60; m.ev(Event::Tick) }
                    7 => m.ev(Event::Snooze(3600)),
                    8 => if m.s.running { m.ev(Event::RunEnded { failed: v % 2 == 0 }) } else { m.ev(Event::NotNow) },
                    _ => m.ev(Event::RunNow),
                };
                if op <= 5 {
                    if v > 105 { rearmed[0] = true }
                    if v > 30 { rearmed[1] = true }
                }
                prop_assert!(fx.len() <= 1);
                for f in fx {
                    if let Effect::StartRun(r) = f {
                        prop_assert!(!m.s.running);
                        if matches!(r, Reason::LowAuto | Reason::CriticalAuto) {
                            let i = (r == Reason::CriticalAuto) as usize;
                            prop_assert!(rearmed[i], "fired twice without climbing back");
                            rearmed[i] = false;
                            if let Some(t) = last_auto { prop_assert!(m.now - t >= 6 * 3600); }
                            last_auto = Some(m.now);
                        }
                        m.ev(Event::RunStarted);
                    }
                }
                prop_assert!(!(m.s.running && m.s.pending.is_some()));
            }
        }
    }
}
