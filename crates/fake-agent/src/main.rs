//! Behaves like a coding agent, well or badly, for the runner tests.
//! The prompt (last argument) holds one instruction per line.
use std::io::{Read, Write};
use std::process::{Command, Stdio};
use std::time::Duration;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("--version") {
        println!("9.8.7 (Fake)");
        return;
    }
    if args.first().map(String::as_str) == Some("beat") {
        // A grandchild: proves it is alive by growing a file.
        loop {
            let _ = std::fs::OpenOptions::new().append(true).create(true).open(&args[1]).and_then(|mut f| f.write_all(b"."));
            std::thread::sleep(Duration::from_millis(50));
        }
    }
    let last = args.last().cloned().unwrap_or_default();
    let script = match std::fs::read_to_string(&last) {
        Ok(s) => s,
        Err(_) => last,
    };
    for line in script.lines() {
        let (op, rest) = line.split_once(' ').unwrap_or((line, ""));
        match op {
            "say" => println!("{rest}"),
            "args" => println!("args={}", args[..args.len() - 1].join(" ")),
            "err" => eprintln!("{rest}"),
            "env" => println!("{rest}={}", std::env::var(rest).unwrap_or_default()),
            "cwd" => println!("cwd={}", std::env::current_dir().unwrap().display()),
            "stdin" => {
                let mut s = String::new();
                let _ = std::io::stdin().read_to_string(&mut s);
                println!("stdin={}", s.len());
            }
            "sleep" => std::thread::sleep(Duration::from_millis(rest.parse().unwrap())),
            "flood" => (0..rest.parse::<u32>().unwrap()).for_each(|i| println!("{i} {}", "x".repeat(1000))),
            "rm" => std::fs::remove_file(rest).unwrap(),
            "child" | "escaped" => {
                let mut c = Command::new(std::env::current_exe().unwrap());
                c.args(["beat", rest]).stdout(Stdio::null()).stderr(Stdio::null());
                #[cfg(unix)]
                if op == "escaped" {
                    // As coding agents start their shells: a session of its own.
                    unsafe { std::os::unix::process::CommandExt::pre_exec(&mut c, || { libc::setsid(); Ok(()) }) };
                }
                #[allow(clippy::zombie_processes)] // Being left behind is its job.
                c.spawn().unwrap();
            }
            #[cfg(unix)]
            "stubborn" => unsafe { libc::signal(libc::SIGTERM, libc::SIG_IGN); },
            "exit" => std::process::exit(rest.parse().unwrap()),
            _ => {}
        }
        let _ = std::io::stdout().flush();
    }
}
