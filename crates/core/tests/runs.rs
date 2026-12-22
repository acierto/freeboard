//! Whole runs with real processes: watcher → trigger → agent → record. The
//! disk is fake, the agent is `crates/fake-agent`, everything lives in a
//! temporary folder.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use freeboard_core::env::UserEnv;
use freeboard_core::model::{DiskSample, SettingsPatch, GB};
use freeboard_core::orchestrator::{Cmd, Config, Icon, Notice, Orchestrator, Shell, Tray};
use freeboard_core::store::Store;
use serde_json::{json, Value};

fn fake_agent() -> PathBuf {
    static BIN: OnceLock<PathBuf> = OnceLock::new();
    BIN.get_or_init(|| {
        // Cargo says where it put the program; the folder differs by version.
        let out = std::process::Command::new(env!("CARGO")).args(["build", "-q", "-p", "fake-agent", "--message-format=json"]).output().unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        let msgs = String::from_utf8(out.stdout).unwrap();
        let exe = msgs.lines().filter_map(|l| serde_json::from_str::<Value>(l).ok()).find_map(|m| m["executable"].as_str().map(PathBuf::from));
        exe.expect("cargo names the program")
    })
    .clone()
}

#[derive(Default)]
struct Seen {
    events: Mutex<Vec<(String, Value)>>,
    notices: Mutex<Vec<Notice>>,
    icons: Mutex<Vec<Icon>>,
}
impl Shell for Seen {
    fn emit(&self, e: &str, p: Value) {
        self.events.lock().unwrap().push((e.into(), p));
    }
    fn tray(&self, t: Tray) {
        self.icons.lock().unwrap().push(t.icon);
    }
    fn notify(&self, n: Notice) {
        self.notices.lock().unwrap().push(n);
    }
    fn autostart(&self, _: bool) {}
}

struct App {
    o: Orchestrator,
    seen: Arc<Seen>,
    free: Arc<Mutex<Option<u64>>>,
    dir: tempfile::TempDir,
}

impl App {
    fn new(settings: Value) -> App {
        Self::at(tempfile::tempdir().unwrap(), settings)
    }
    fn at(dir: tempfile::TempDir, settings: Value) -> App {
        App::start(dir, settings, false)
    }
    fn start(dir: tempfile::TempDir, settings: Value, elevated: bool) -> App {
        let data = dir.path().join("data");
        let store = Store::open(data.clone()).unwrap();
        if !data.join("settings.json").exists() {
            std::fs::write(data.join("settings.json"), settings.to_string()).unwrap();
        }
        let free = Arc::new(Mutex::new(Some(200)));
        let (f, seen) = (free.clone(), Arc::new(Seen::default()));
        let o = Orchestrator::spawn(Config {
            store,
            shell: seen.clone(),
            disk: Arc::new(move || f.lock().unwrap().map(|g| DiskSample { free: g * GB, total: 500 * GB, at: freeboard_core::watcher::now(), on_battery: false })),
            home: dir.path().into(),
            step: Duration::from_millis(5),
            env: Some(UserEnv { dirs: vec![dir.path().into()] }),
            elevated,
            app_version: "2.0.0".into(),
        });
        App { o, seen, free, dir }
    }
    /// An app whose agent runs `script`, already allowed.
    async fn scripted(script: &str, more: Value) -> App {
        let mut a = json!({ "agent": "custom", "customCommand": format!("{} {{prompt_file}}", shell_words::quote(&fake_agent().to_string_lossy())), "prompt": script });
        a.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        let app = App::new(json!({ "autopilot": a }));
        app.allow().await;
        app.until("the agent to be found", |s| s["agents"].as_array().unwrap().iter().any(|a| a["id"] == "custom" && a["found"] == true)).await;
        app
    }
    async fn allow(&self) {
        let s = self.state().await;
        let agent = serde_json::from_value(s["settings"]["autopilot"]["agent"].clone()).unwrap();
        self.o.call(Cmd::AcceptYolo { agent, flag: s["consentFlag"].as_str().unwrap().into() }).await.unwrap();
    }
    async fn state(&self) -> Value {
        self.o.call(Cmd::Snapshot).await.unwrap()
    }
    async fn until(&self, what: &str, f: impl Fn(&Value) -> bool) -> Value {
        let t = Instant::now();
        loop {
            let s = self.state().await;
            if f(&s) {
                return s;
            }
            assert!(t.elapsed() < Duration::from_secs(20), "waited for {what}: {s:#}");
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }
    fn set_free(&self, gb: u64) {
        *self.free.lock().unwrap() = Some(gb);
    }
    async fn ended(&self) -> Value {
        self.until("the run to end", |s| s["run"].is_null() && s["runs"].as_array().is_some_and(|r| !r.is_empty())).await["runs"][0].clone()
    }
    async fn text(&self, run: &Value) -> String {
        let r = self.o.call(Cmd::GetRun { id: run["id"].as_str().unwrap().into(), from: 0 }).await.unwrap();
        r["lines"].as_array().unwrap().iter().map(|l| l["text"].as_str().unwrap()).collect::<Vec<_>>().join("\n")
    }
    fn beat(&self, n: &str) -> (PathBuf, String) {
        let p = self.dir.path().join(n);
        (p.clone(), p.to_string_lossy().into_owned())
    }
}

/// Whether the grandchild writing `p` is still alive.
async fn beating(p: &PathBuf) -> bool {
    let len = || std::fs::metadata(p).map(|m| m.len()).unwrap_or(0);
    let a = len();
    tokio::time::sleep(Duration::from_millis(400)).await;
    len() > a
}

#[tokio::test(flavor = "multi_thread")]
async fn crossing_critical_runs_records_and_reports() {
    let app = App::scripted("say hello from {os}\nenv FREEBOARD_TARGET_GB\nenv CI\nstdin\ncwd\nsay FREED 60 GB docker\nsleep 300", json!({ "criticalMode": "run" })).await;
    app.set_free(20);
    app.until("the run", |s| s["run"]["phase"] == "running").await;
    app.set_free(200);
    let r = app.ended().await;
    assert_eq!((&r["exit"], &r["reason"], &r["code"]), (&json!("done"), &json!("criticalAuto"), &json!(0)));
    assert_eq!((&r["freeBefore"], &r["freeAfter"]), (&json!(20 * GB), &json!(200 * GB)));
    assert_eq!(r["categories"], json!({ "docker": 60.0 }));
    let t = app.text(&r).await;
    assert!(t.contains("FREEBOARD_TARGET_GB=150.0") && t.contains("CI=1") && t.contains("stdin=0"), "{t}");
    let prompt = std::fs::read_to_string(app.dir.path().join("data/runs").join(r["id"].as_str().unwrap()).join("prompt.md")).unwrap();
    assert_eq!(prompt, app.o.call(Cmd::RenderPrompt(None)).await.unwrap().as_str().unwrap(), "the preview is what the agent got");
    let n = app.seen.notices.lock().unwrap().clone();
    assert_eq!(n.len(), 2, "started and ended: {n:?}");
    assert!(app.seen.icons.lock().unwrap().contains(&Icon::Running) && app.seen.icons.lock().unwrap().contains(&Icon::Done));
    assert_eq!(app.o.call(Cmd::RunNow).await.map(|_| ()), Ok(()), "a person may run again at once");
}

#[tokio::test(flavor = "multi_thread")]
async fn without_consent_nothing_starts() {
    let app = App::new(json!({ "autopilot": { "agent": "custom", "customCommand": fake_agent().to_string_lossy(), "criticalMode": "run" } }));
    assert_eq!(app.o.call(Cmd::RunNow).await, Err("no_consent".into()));
    app.set_free(20);
    let s = app.until("the red dot", |s| s["trigger"]["pending"] == "critical").await;
    assert_eq!(s["trigger"]["note"]["kind"], "noConsent");
    assert_eq!(app.o.call(Cmd::AcceptYolo { agent: freeboard_core::model::AgentKind::Claude, flag: "--dangerously-skip-permissions".into() }).await, Err("changed".into()));
    assert!(app.state().await["runs"].as_array().unwrap().is_empty());
    assert_eq!(app.seen.notices.lock().unwrap().len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_administrator_never_starts_an_agent() {
    let app = App::start(tempfile::tempdir().unwrap(), json!({ "autopilot": { "agent": "custom", "customCommand": fake_agent().to_string_lossy(), "criticalMode": "run" } }), true);
    app.allow().await;
    assert_eq!(app.o.call(Cmd::RunNow).await, Err("elevated".into()));
    app.set_free(20);
    app.until("the red dot", |s| s["trigger"]["pending"] == "critical").await;
    assert!(app.state().await["runs"].as_array().unwrap().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_missing_agent_is_never_replaced() {
    let app = App::new(json!({ "autopilot": { "agent": "gemini", "criticalMode": "run" } }));
    app.allow().await;
    app.until("detection", |s| s["checking"] == false).await;
    assert_eq!(app.o.call(Cmd::RunNow).await, Err("agent_missing".into()));
    app.set_free(20);
    app.until("the note", |s| s["trigger"]["note"]["kind"] == "agentMissing").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn stop_ends_every_process_even_stubborn_and_escaped_ones() {
    let app = App::scripted("", json!({})).await;
    let ((a, a_s), (b, b_s)) = (app.beat("child"), app.beat("escaped"));
    let p: SettingsPatch = serde_json::from_value(json!({ "prompt": format!("stubborn\nchild {a_s}\nescaped {b_s}\nsay ready\nsleep 60000") })).unwrap();
    app.o.call(Cmd::Set(Box::new(p))).await.unwrap();
    app.o.call(Cmd::RunNow).await.unwrap();
    assert_eq!(app.o.call(Cmd::RunNow).await, Err("busy".into()));
    app.until("the agent", |s| s["run"]["lines"].as_array().is_some_and(|l| l.iter().any(|l| l["text"] == "ready"))).await;
    assert!(beating(&a).await && beating(&b).await);
    app.o.call(Cmd::Stop).await.unwrap();
    assert_eq!(app.ended().await["exit"], "stopped");
    assert!(!beating(&a).await, "a child survived Stop");
    assert!(!beating(&b).await, "a child in its own session survived Stop");
    assert!(app.state().await["trigger"]["pending"].is_null());
}

#[tokio::test(flavor = "multi_thread")]
async fn quitting_waits_until_the_agent_is_gone() {
    let app = App::scripted("say ready\nsleep 60000", json!({})).await;
    app.o.call(Cmd::RunNow).await.unwrap();
    app.until("the agent", |s| s["run"]["phase"] == "running").await;
    app.o.call(Cmd::Quit).await.unwrap();
    assert_eq!(app.ended().await["exit"], "killed_on_quit");
}

#[tokio::test(flavor = "multi_thread")]
async fn stop_while_still_preparing_starts_nothing() {
    let app = App::scripted("say never", json!({})).await;
    app.o.call(Cmd::RunNow).await.unwrap();
    app.o.call(Cmd::Stop).await.unwrap();
    let r = app.ended().await;
    assert_eq!(r["exit"], "stopped");
    assert_eq!(app.text(&r).await, "");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_failure_keeps_the_dot_and_says_why() {
    let app = App::scripted("err warming up\nsay Not logged in\nexit 3", json!({ "criticalMode": "run" })).await;
    app.set_free(20);
    let r = app.ended().await;
    assert_eq!((&r["exit"], &r["code"], &r["error"]), (&json!("failed"), &json!(3), &json!("Not logged in")));
    let s = app.until("the dot", |s| s["trigger"]["note"]["kind"] == "runFailed").await;
    assert_eq!(s["trigger"]["pending"], "critical");
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(app.state().await["runs"].as_array().unwrap().len(), 1, "never retried by itself");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_chatty_agent_is_capped_on_disk() {
    let app = App::scripted("flood 7000\nsay end", json!({})).await;
    app.o.call(Cmd::RunNow).await.unwrap();
    let r = app.ended().await;
    assert_eq!(r["exit"], "done");
    let f = app.dir.path().join("data/runs").join(r["id"].as_str().unwrap()).join("transcript.jsonl");
    let len = std::fs::metadata(&f).unwrap().len();
    assert!(len > 4_000_000 && len < 5_300_000, "{len}");
    assert!(std::fs::read_to_string(&f).unwrap().lines().last().unwrap().contains("not kept"));
    let page = app.o.call(Cmd::GetRun { id: r["id"].as_str().unwrap().into(), from: 0 }).await.unwrap();
    assert_eq!((page["lines"].as_array().unwrap().len(), &page["next"]), (500, &json!(500)));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_run_cut_short_by_a_crash_is_ended_and_recorded() {
    let app = App::scripted("", json!({})).await;
    let (beat, _) = app.beat("orphan");
    // What a crashed Freeboard leaves: a record without an end, and its agent.
    let mut orphan = std::process::Command::new(fake_agent()).args(["beat", &beat.to_string_lossy()]).spawn().unwrap();
    let mut sys = freeboard_core_sys();
    sys.refresh_processes(sysinfo::ProcessesToUpdate::All, true);
    let started = sys.process(sysinfo::Pid::from_u32(orphan.id())).unwrap().start_time();
    let id = "0".repeat(26);
    let App { dir, o, .. } = app;
    drop(o);
    let run = dir.path().join("data/runs").join(&id);
    std::fs::create_dir_all(&run).unwrap();
    let rec = json!({ "v": 1, "id": id, "agent": "custom", "agentName": "x", "reason": "manual", "startedAt": freeboard_core::watcher::now(), "endedAt": null, "freeBefore": 1, "freeAfter": null, "total": 2, "exit": null, "code": null, "pid": orphan.id(), "pidStarted": started });
    std::fs::write(run.join("run.json"), rec.to_string()).unwrap();
    let app = App::at(dir, json!({}));
    assert_eq!(app.state().await["runs"][0]["exit"], "interrupted");
    if cfg!(unix) {
        // On Windows the job object has already ended it.
        assert!(!orphan.wait().unwrap().success());
        assert!(!beating(&beat).await);
    } else {
        orphan.kill().unwrap();
        orphan.wait().unwrap();
    }
}

fn freeboard_core_sys() -> sysinfo::System {
    sysinfo::System::new().unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn an_unreadable_disk_is_reported_and_never_fires() {
    let app = App::scripted("say no", json!({ "criticalMode": "run", "lowPct": 50, "targetPct": 60, "criticalPct": 45 })).await;
    *app.free.lock().unwrap() = None;
    app.until("the error", |s| s["diskError"] == true).await;
    assert!(app.state().await["runs"].as_array().unwrap().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_reply_continues_the_conversation() {
    let ask = r#"say {"type":"system","session_id":"abc-1"}
say {"type":"assistant","message":{"content":[{"type":"text","text":"Delete the old VM?"}]}}"#;
    let app = App::new(json!({ "agentPaths": { "claude": fake_agent() }, "autopilot": { "agent": "claude", "prompt": ask } }));
    app.until("detection", |s| s["checking"] == false).await;
    app.allow().await;
    app.o.call(Cmd::RunNow).await.unwrap();
    let first = app.ended().await;
    assert_eq!((&first["session"], &first["replyTo"]), (&json!("abc-1"), &Value::Null));
    assert_eq!(first["lastWords"], "Delete the old VM?");
    let id = first["id"].as_str().unwrap().to_string();
    let reply = |text: &str| app.o.call(Cmd::Reply { id: id.clone(), text: text.into() });
    assert_eq!(reply("  ").await, Err("bad_reply".into()));
    reply("args\nsay No, keep it").await.unwrap();
    assert_eq!(reply("again").await, Err("busy".into()));
    let r = app.until("the reply", |s| s["run"].is_null() && s["runs"].as_array().unwrap().len() == 2).await["runs"][0].clone();
    assert_eq!((&r["exit"], &r["session"], &r["replyTo"]), (&json!("done"), &json!("abc-1"), &json!(id)));
    let t = app.text(&r).await;
    assert!(t.starts_with("› args\nsay No, keep it\n") && t.contains("--dangerously-skip-permissions") && t.contains("--resume abc-1 --\nNo, keep it"), "{t}");

    app.o.call(Cmd::RevokeYolo).await.unwrap();
    assert_eq!(reply("hi").await, Err("no_consent".into()));
    let p: SettingsPatch = serde_json::from_value(json!({ "agent": "codex" })).unwrap();
    app.o.call(Cmd::Set(Box::new(p))).await.unwrap();
    app.allow().await;
    assert_eq!(reply("hi").await, Err("other_agent".into()), "another agent does not know the conversation");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_run_of_2_0_0_can_be_answered_too() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().to_path_buf();
    let name: String = home.to_string_lossy().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
    let id = "0".repeat(26);
    let run = home.join("data/runs").join(&id);
    std::fs::create_dir_all(&run).unwrap();
    std::fs::create_dir_all(home.join(".claude/projects").join(&name)).unwrap();
    let now = freeboard_core::watcher::now();
    let rec = json!({ "v": 1, "id": id, "agent": "claude", "agentName": "Claude Code", "reason": "manual", "startedAt": now, "endedAt": now, "freeBefore": 1, "freeAfter": 2, "total": 3, "exit": "done", "code": 0 });
    std::fs::write(run.join("run.json"), rec.to_string()).unwrap();
    std::fs::write(run.join("prompt.md"), "Free 5 GB").unwrap();
    std::fs::write(run.join("transcript.jsonl"), "{\"t\":1,\"kind\":\"say\",\"text\":\"Delete the VM?\"}\n{\"t\":2,\"kind\":\"info\",\"text\":\"x\"}\n").unwrap();
    std::fs::write(home.join(".claude/projects").join(&name).join("conv-1.jsonl"), json!({ "type": "user", "message": { "content": "Free 5 GB" } }).to_string()).unwrap();
    let app = App::at(dir, json!({ "agentPaths": { "claude": fake_agent() }, "autopilot": { "agent": "claude" } }));
    let s = app.until("the conversation", |s| s["runs"][0]["session"] == "conv-1").await;
    assert_eq!(s["runs"][0]["lastWords"], "Delete the VM?");
    app.until("detection", |s| s["checking"] == false).await;
    app.allow().await;
    app.o.call(Cmd::Reply { id: id.clone(), text: "args\nsay No".into() }).await.unwrap();
    let r = app.until("the reply", |s| s["run"].is_null() && s["runs"].as_array().unwrap().len() == 2).await["runs"][0].clone();
    assert!(app.text(&r).await.contains("--resume conv-1 --"));
}
