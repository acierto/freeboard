//! Unix: the agent leads its own session and process group, and everything
//! below it can be ended.

use std::collections::{HashMap, HashSet};

use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System};

pub fn prepare(cmd: &mut tokio::process::Command) {
    // SAFETY: setsid is async-signal-safe and touches only the new process.
    unsafe {
        cmd.pre_exec(|| {
            if libc::setsid() == -1 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        });
    }
}

/// The agent and every process seen below it. Agents start shells in process
/// groups of their own, so killing the agent's group alone would leave an
/// `rm -rf` running.
pub struct Tree {
    root: u32,
    /// pid → start time, so a reused pid is never touched.
    seen: HashMap<u32, u64>,
    sys: System,
}

impl Tree {
    pub fn adopt(child: &tokio::process::Child) -> std::io::Result<Tree> {
        let root = child.id().ok_or_else(|| std::io::Error::other("the agent ended at once"))?;
        let mut t = Tree { root, seen: HashMap::new(), sys: System::new().map_err(std::io::Error::other)? };
        t.refresh();
        Ok(t)
    }

    pub fn pid(&self) -> u32 {
        self.root
    }

    pub fn started(&self) -> Option<u64> {
        self.seen.get(&self.root).copied()
    }

    /// Look for new descendants. Called while the agent runs, because a child
    /// whose parent has ended no longer shows where it came from.
    pub fn refresh(&mut self) {
        self.sys.refresh_processes_specifics(ProcessesToUpdate::All, true, ProcessRefreshKind::nothing().without_tasks());
        let procs = self.sys.processes();
        let start = |p: u32| procs.get(&Pid::from_u32(p)).map(|x| x.start_time());
        self.seen.retain(|p, t| start(*p) == Some(*t));
        let mut kids: HashMap<u32, Vec<u32>> = HashMap::new();
        for (pid, p) in procs {
            if let Some(pp) = p.parent() {
                kids.entry(pp.as_u32()).or_default().push(pid.as_u32());
            }
        }
        let mut todo: Vec<u32> = self.seen.keys().copied().chain(start(self.root).map(|_| self.root).filter(|_| self.seen.is_empty())).collect();
        let mut done = HashSet::new();
        while let Some(p) = todo.pop() {
            if !done.insert(p) {
                continue;
            }
            if let Some(t) = start(p) {
                self.seen.entry(p).or_insert(t);
            }
            todo.extend(kids.get(&p).into_iter().flatten());
        }
    }

    fn signal(&mut self, sig: i32) {
        self.refresh();
        // SAFETY: plain signals to our own child's group and its descendants.
        unsafe {
            libc::killpg(self.root as i32, sig);
            for p in self.seen.keys().filter(|p| **p > 1) {
                libc::kill(*p as i32, sig);
            }
        }
    }

    pub fn terminate(&mut self) {
        self.signal(libc::SIGTERM);
    }

    pub fn kill(&mut self) {
        // Twice: a process may have forked between the look and the signal.
        self.signal(libc::SIGKILL);
        self.signal(libc::SIGKILL);
    }

    pub fn alive(&mut self) -> bool {
        self.refresh();
        self.seen.keys().any(|p| self.sys.process(Pid::from_u32(*p)).is_some_and(|x| !matches!(x.status(), sysinfo::ProcessStatus::Zombie)))
    }

    /// After a normal end: only what is left in the agent's own group. A
    /// service it started on purpose (a Docker VM) has its own and stays.
    pub fn sweep(&mut self) {
        // SAFETY: as above; an empty group gives ESRCH.
        unsafe {
            libc::killpg(self.root as i32, libc::SIGTERM);
        }
    }
}

/// End an agent left behind by a Freeboard that crashed, if it is still the
/// same process.
pub fn kill_leftover(pid: u32, started: u64) -> bool {
    let Ok(sys) = System::new() else { return false };
    let mut t = Tree { root: pid, seen: HashMap::from([(pid, started)]), sys };
    t.refresh();
    if !t.seen.contains_key(&pid) {
        return false;
    }
    t.kill();
    true
}
