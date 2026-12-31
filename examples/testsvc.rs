//! TEST HELPER — not a usage example.
//!
//! A fake long-running service used by rata's end-to-end tests. It lives in
//! `examples/` because `cargo test` builds examples automatically, while
//! `cargo install rata` and release builds never ship them.
//!
//! Usage: testsvc [--tag <s>] [--ignore-term] [--exit-now <code>] [--exit-after <secs>]
//!        testsvc --sink <file>
//!        testsvc --node-sink <file>
//!
//! * `--tag <s>`        ignored; makes the command line unique per test
//! * `--ignore-term`    ignore SIGTERM (Unix) / CTRL_BREAK (Windows)
//! * `--exit-now <c>`   exit immediately with code `c`
//! * `--exit-after <s>` exit with code 0 after `s` seconds
//! * `--sink <file>`    a notifier: append the `RATA_ALERT_*` and
//!   `RATA_STATUS` variables and stdin to `file`, then exit
//! * `--node-sink <file>` an `on_state` hook: append a line
//!   `RATA_NODE_STATE RATA_NODE_PREVIOUS` to `file`, then exit
//! * `--rmp <service>`  serve RMP as `service` in `$RATA/work/cfg/service.toml`,
//!   with topics `echo` (returns its content), `big` (warns unless `big`
//!   is ignored), and `status` (level `ok`, or the level written in
//!   `$RATA/work/<service>.status`), until stopped

use std::io::Write;
use std::time::{Duration, Instant};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut exit_after = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--tag" => i += 1,
            "--rmp" => rmp(args.get(i + 1).expect("--rmp needs a service")),
            "--sink" => sink(args.get(i + 1).expect("--sink needs a file")),
            "--node-sink" => node_sink(args.get(i + 1).expect("--node-sink needs a file")),
            "--ignore-term" => ignore_term(),
            "--exit-now" => {
                let code = args.get(i + 1).and_then(|c| c.parse().ok()).unwrap_or(1);
                println!("testsvc exiting with code {code}");
                std::process::exit(code);
            }
            "--exit-after" => {
                exit_after = args.get(i + 1).and_then(|s| s.parse::<u64>().ok());
                i += 1;
            }
            other => {
                eprintln!("testsvc: unknown argument {other}");
                std::process::exit(64);
            }
        }
        i += 1;
    }
    println!("testsvc started pid {}", std::process::id());
    let _ = std::io::stdout().flush();
    let start = Instant::now();
    loop {
        std::thread::sleep(Duration::from_millis(100));
        if exit_after.is_some_and(|s| start.elapsed() >= Duration::from_secs(s)) {
            return;
        }
    }
}

fn sink(path: &str) -> ! {
    use std::io::Read;
    let mut input = String::new();
    let _ = std::io::stdin().read_to_string(&mut input);
    let mut vars: Vec<String> = std::env::vars()
        .filter(|(k, _)| k.starts_with("RATA_ALERT_") || k == "RATA_STATUS")
        .map(|(k, v)| format!("{k}={v}"))
        .collect();
    vars.sort();
    let mut f = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .expect("cannot open the sink file");
    let _ = write!(f, "---\n{}\n{input}\n", vars.join("\n"));
    std::process::exit(0);
}

fn node_sink(path: &str) -> ! {
    let var = |k: &str| std::env::var(k).unwrap_or_default();
    let mut f = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .expect("cannot open the sink file");
    let _ = writeln!(
        f,
        "{} {}",
        var("RATA_NODE_STATE"),
        var("RATA_NODE_PREVIOUS")
    );
    std::process::exit(0);
}

#[cfg(unix)]
fn ignore_term() {
    // SAFETY: installing SIG_IGN for SIGTERM.
    unsafe {
        libc::signal(libc::SIGTERM, libc::SIG_IGN);
    }
}

#[cfg(windows)]
fn ignore_term() {
    unsafe extern "system" fn handler(_ctrl: u32) -> windows_sys::core::BOOL {
        1
    }
    // SAFETY: registering a handler that ignores every console control event.
    unsafe {
        windows_sys::Win32::System::Console::SetConsoleCtrlHandler(Some(handler), 1);
    }
}

#[cfg(feature = "rmp")]
fn rmp(service: &str) -> ! {
    use rata::rmp::server::{self, Reply, Topics};
    let rata = rata::env::Rata::from_env().expect("RATA");
    let cfg = rata::config::Config::load(&rata).expect("service.toml");
    let svc = cfg.lookup(service).expect("service").clone();
    let mut opts =
        rata::rmp::setup::server_options(&rata, &cfg, &svc, "testsvc").expect("server options");
    rata::rmp::setup::follow_node(&rata, &mut opts);
    let mut topics = Topics::new();
    topics
        .add("echo", |req| match req.content_raw() {
            Some(c) => Reply::raw(c.get().as_bytes().to_vec()),
            None => Reply::ok(),
        })
        .unwrap();
    topics
        .add("big", |req| {
            let mut checks = req.checks();
            checks.warn("big", "this request is big");
            if let Err(r) = checks.finish() {
                return r;
            }
            Reply::json(&"done")
        })
        .unwrap();
    // Which node answered, and a topic only the primary serves.
    let view = opts.node.clone();
    topics
        .add("node", move |_| {
            Reply::json(&view.as_ref().and_then(|v| v.get()).map(|i| i.node))
        })
        .unwrap();
    topics.add("write", |_| Reply::json(&"written")).unwrap();
    topics.primary_only("write").unwrap();
    let file = rata.root().join("work").join(format!("{service}.status"));
    topics
        .add_status(move || {
            let text = std::fs::read_to_string(&file).unwrap_or_else(|_| "ok".into());
            let level = match text.trim() {
                "warn" => rata::rmp::status::Level::Warn,
                "error" => rata::rmp::status::Level::Error,
                _ => rata::rmp::status::Level::Ok,
            };
            rata::rmp::status::ServiceStatus::new(level, format!("testsvc says {level}"))
        })
        .unwrap();
    let handle = server::start(opts, topics).expect("serve");
    println!("testsvc serving RMP on {:?}", handle.local_addrs());
    let _ = std::io::stdout().flush();
    loop {
        std::thread::sleep(Duration::from_secs(3600));
    }
}

#[cfg(not(feature = "rmp"))]
fn rmp(_service: &str) -> ! {
    eprintln!("testsvc: built without the rmp feature");
    std::process::exit(64)
}
