//! Runs one agent: starts it, reads what it prints, and ends it with every
//! process it started on Stop, on the time limit and when Freeboard quits.

use std::ffi::OsString;
use std::io::Write;
use std::path::PathBuf;
use std::process::Stdio;
use std::time::Duration;

use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncRead, BufReader};
use tokio::sync::{mpsc, oneshot};
use tokio::time::Instant;

use crate::agent::parse::Parser;
use crate::agent::presets::Output;
use crate::agent::Feed;
use crate::model::{Exit, LineKind, TranscriptLine};
use crate::proc::{self, Tree};

/// One printed line (a JSON event can be long); the rest of it is dropped.
const MAX_LINE: usize = 4 * 1024 * 1024;
pub const MAX_TRANSCRIPT: u64 = 5 * 1024 * 1024;
const BATCH: Duration = Duration::from_millis(100);
/// Time to end by itself after a polite stop.
const GRACE: Duration = Duration::from_secs(5);

pub struct Spec {
    pub program: PathBuf,
    pub args: Vec<OsString>,
    pub feed: Feed,
    pub prompt_file: PathBuf,
    pub transcript: PathBuf,
    pub cwd: PathBuf,
    /// The person's reply, first in the transcript.
    pub intro: Option<String>,
    pub env: Vec<(OsString, OsString)>,
    pub output: Output,
    pub limit: Duration,
    /// Give up when nothing at all was printed for this long after the start:
    /// the agent is waiting for a login. Only for agents that report at once,
    /// and never later on, when silence can be a long deletion.
    pub first_output: Option<Duration>,
}

#[derive(Debug)]
pub enum Out {
    Lines(Vec<TranscriptLine>),
    Ended { exit: Exit, code: Option<i32>, error: Option<String>, session: Option<String> },
}

pub struct Handle {
    pub pid: u32,
    pub pid_started: Option<u64>,
    stop: Option<oneshot::Sender<Exit>>,
}

impl Handle {
    /// End it; `Ended` follows once every process is gone.
    pub fn stop(&mut self, why: Exit) {
        if let Some(s) = self.stop.take() {
            let _ = s.send(why);
        }
    }
}

/// Reads one line up to `MAX_LINE`; false at the end.
async fn read_line(r: &mut (impl AsyncBufRead + Unpin), buf: &mut Vec<u8>) -> std::io::Result<bool> {
    buf.clear();
    let mut any = false;
    loop {
        let chunk = r.fill_buf().await?;
        if chunk.is_empty() {
            return Ok(any);
        }
        any = true;
        let (n, end) = match chunk.iter().position(|b| *b == b'\n') {
            Some(i) => (i + 1, true),
            None => (chunk.len(), false),
        };
        let room = MAX_LINE.saturating_sub(buf.len()).min(n);
        buf.extend_from_slice(&chunk[..room]);
        r.consume(n);
        if end {
            return Ok(true);
        }
    }
}

fn reader(src: impl AsyncRead + Unpin + Send + 'static, tx: mpsc::Sender<(bool, String)>, err: bool) {
    tokio::spawn(async move {
        let mut r = BufReader::new(src);
        let mut buf = Vec::new();
        while let Ok(true) = read_line(&mut r, &mut buf).await {
            if tx.send((err, String::from_utf8_lossy(&buf).trim_end_matches(['\n', '\r']).to_string())).await.is_err() {
                return;
            }
        }
    });
}

/// Colour codes some CLIs print even with NO_COLOR.
fn strip_ansi(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        if c == '\u{1b}' {
            if it.next_if_eq(&'[').is_some() {
                while it.next().is_some_and(|c| !('@'..='~').contains(&c)) {}
            }
        } else if c == '\t' || !c.is_control() {
            out.push(c);
        }
    }
    out
}

struct Transcript {
    file: std::fs::File,
    written: u64,
    dropped: u64,
}

impl Transcript {
    fn add(&mut self, l: &TranscriptLine) {
        let mut j = serde_json::to_string(l).unwrap_or_default();
        j.push('\n');
        if self.written + j.len() as u64 > MAX_TRANSCRIPT {
            self.dropped += 1;
        } else if self.file.write_all(j.as_bytes()).is_ok() {
            self.written += j.len() as u64;
        }
    }
}

pub fn start(spec: Spec, tx: mpsc::UnboundedSender<Out>) -> std::io::Result<Handle> {
    let mut cmd = tokio::process::Command::new(&spec.program);
    cmd.args(&spec.args).current_dir(&spec.cwd).envs(spec.env.iter().map(|(k, v)| (k, v))).stdout(Stdio::piped()).stderr(Stdio::piped()).kill_on_drop(true);
    cmd.stdin(match spec.feed {
        Feed::Args => Stdio::null(),
        Feed::Stdin => std::fs::File::open(&spec.prompt_file)?.into(),
    });
    proc::prepare(&mut cmd);
    let file = crate::store::create_private(&spec.transcript)?;
    let mut child = cmd.spawn()?;
    let mut tree = match Tree::adopt(&child) {
        Ok(t) => t,
        Err(e) => {
            let _ = child.start_kill();
            return Err(e);
        }
    };
    let (ltx, mut lines) = mpsc::channel(256);
    reader(child.stdout.take().expect("piped"), ltx.clone(), false);
    reader(child.stderr.take().expect("piped"), ltx, true);
    let (stop, mut stopped) = oneshot::channel();
    let handle = Handle { pid: tree.pid(), pid_started: tree.started(), stop: Some(stop) };

    tokio::spawn(async move {
        let begin = Instant::now();
        let mut parser = Parser::new(spec.output);
        let mut log = Transcript { file, written: 0, dropped: 0 };
        let mut batch: Vec<TranscriptLine> = spec.intro.map(|i| TranscriptLine::new(LineKind::Info, format!("› {i}"))).into_iter().collect();
        batch.iter().for_each(|l| log.add(l));
        // Its own last words, and its stderr's: the two pipes race.
        let (mut last, mut last_err) = (None, None);
        let mut flush = tokio::time::interval(BATCH);
        flush.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        let mut look = tokio::time::interval(Duration::from_secs(1));
        look.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        let mut silent = spec.first_output;
        let mut open = true;
        let mut take = |err: bool, line: String, batch: &mut Vec<TranscriptLine>, log: &mut Transcript| {
            let line = strip_ansi(&line);
            let parsed = if err { vec![TranscriptLine::new(LineKind::Info, crate::agent::parse::cut(&line))] } else { parser.parse(&line) };
            for mut l in parsed.into_iter().filter(|l| !l.text.trim().is_empty()) {
                l.t = begin.elapsed().as_secs() as u32;
                log.add(&l);
                *if err { &mut last_err } else { &mut last } = Some(l.text.clone());
                batch.push(l);
            }
        };
        // Wait for the first of: its own end, Stop, a limit.
        let (exit, status) = loop {
            tokio::select! {
                l = lines.recv(), if open => match l {
                    Some((err, l)) => { silent = None; take(err, l, &mut batch, &mut log) }
                    None => open = false,
                },
                s = child.wait() => break (None, s.ok()),
                why = &mut stopped => break (Some(why.unwrap_or(Exit::KilledOnQuit)), None),
                _ = tokio::time::sleep_until(begin + spec.limit) => break (Some(Exit::Timeout), None),
                _ = tokio::time::sleep_until(begin + silent.unwrap_or(spec.limit)), if silent.is_some() => break (Some(Exit::WaitingInput), None),
                _ = flush.tick() => if !batch.is_empty() { let _ = tx.send(Out::Lines(std::mem::take(&mut batch))); },
                _ = look.tick() => tree.refresh(),
            }
        };
        let code = status.and_then(|s| s.code());
        if exit.is_some() {
            tree.terminate();
            let until = Instant::now() + GRACE;
            // wait() also collects the agent, or it would count as alive.
            while Instant::now() < until && { let _ = tokio::time::timeout(Duration::from_millis(100), child.wait()).await; tree.alive() } {
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
            if tree.alive() {
                tree.kill();
                let _ = tokio::time::timeout(Duration::from_secs(2), child.wait()).await;
            }
        } else {
            tree.sweep();
        }
        // What was still in the pipes. A process that left the group may keep
        // one open, so this does not wait for the end.
        while let Ok(Some((err, l))) = tokio::time::timeout(Duration::from_millis(300), lines.recv()).await {
            take(err, l, &mut batch, &mut log);
        }
        if log.dropped > 0 {
            let l = TranscriptLine::new(LineKind::Info, format!("(+{} lines, not kept)", log.dropped));
            log.written = 0; // This one line may go over the cap.
            log.add(&l);
            batch.push(l);
        }
        if !batch.is_empty() {
            let _ = tx.send(Out::Lines(batch));
        }
        let exit = exit.unwrap_or(if status.is_some_and(|s| s.success()) { Exit::Done } else { Exit::Failed });
        let error = (exit == Exit::Failed).then_some(last.or(last_err)).flatten().map(|l| l.lines().last().unwrap_or("").chars().take(300).collect());
        let _ = tx.send(Out::Ended { exit, code, error, session: parser.session });
    });
    Ok(handle)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn long_lines_are_cut_and_the_next_one_is_intact() {
        let data = [vec![b'x'; MAX_LINE + 10], b"\nnext\n".to_vec()].concat();
        let mut r = BufReader::new(&data[..]);
        let mut b = Vec::new();
        assert!(read_line(&mut r, &mut b).await.unwrap());
        assert_eq!(b.len(), MAX_LINE);
        assert!(read_line(&mut r, &mut b).await.unwrap());
        assert_eq!(b, b"next\n");
        assert!(!read_line(&mut r, &mut b).await.unwrap());
    }

    #[test]
    fn colours_are_removed() {
        assert_eq!(strip_ansi("\u{1b}[1;31mred\u{1b}[0m\tok\u{7}"), "red\tok");
    }
}
