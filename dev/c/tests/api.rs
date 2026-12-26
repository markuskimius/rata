//! The C interface called from Rust: what `info` reports as the program,
//! and stopping a server without freeing it.

use rata::*;
use rata_rs::rmp::client::{Client, ClientOptions};
use std::ffi::{CStr, c_int};
use std::ptr::{null, null_mut};

/// A server with no topics of its own on a free port, started.
unsafe fn serve(program: Option<&CStr>) -> *mut rmp_server {
    unsafe {
        let o = rmp_server_options_new(c"TEST".as_ptr());
        assert_eq!(
            rmp_server_options_listen(o, c"127.0.0.1:0".as_ptr(), null_mut()),
            0
        );
        if let Some(p) = program {
            assert_eq!(rmp_server_options_program(o, p.as_ptr(), null_mut()), 0);
        }
        let s = rmp_server_new(o);
        assert_eq!(rmp_server_start(s, null_mut()), 0);
        s
    }
}

fn info_server(port: u16) -> String {
    let mut c = Client::connect(ClientOptions::new("127.0.0.1", port)).unwrap();
    let r = c.request("info", None::<&()>).unwrap();
    let v: serde_json::Value = r.content().unwrap();
    v["server"].as_str().unwrap().to_string()
}

#[test]
fn info_reports_the_program() {
    unsafe {
        let s = serve(None);
        let want = format!("rata-dev {} (c)", env!("CARGO_PKG_VERSION"));
        assert_eq!(info_server(rmp_server_port(s, 0)), want);
        rmp_server_free(s);

        let s = serve(Some(c"prices-example 1.0"));
        assert_eq!(info_server(rmp_server_port(s, 0)), "prices-example 1.0");
        rmp_server_free(s);

        let o = rmp_server_options_new(c"TEST".as_ptr());
        let mut err: rmp_error = std::mem::zeroed();
        assert_eq!(rmp_server_options_program(o, null(), &mut err), -1);
        assert_eq!(
            CStr::from_ptr(err.code.as_ptr()).to_str().unwrap(),
            "invalid_argument"
        );
        rmp_server_options_free(o);
    }
}

#[test]
fn stop_without_freeing() {
    unsafe {
        let s = serve(None);
        let port = rmp_server_port(s, 0);
        let mut c = Client::connect(ClientOptions::new("127.0.0.1", port)).unwrap();
        assert_eq!(rmp_server_stop(s, null_mut()), 0);
        assert_eq!(rmp_server_port(s, 0), 0);
        let e = c.request("ping", None::<&()>).unwrap_err();
        // Usually the abort; on Windows a reset can arrive first and lose it.
        let codes = ["shutdown", "closed", "connect_failed"];
        assert!(codes.contains(&e.code.as_str()), "{}", e.code);
        assert_eq!(rmp_server_stop(s, null_mut()), 0); // again: nothing to do
        let mut err: rmp_error = std::mem::zeroed();
        assert_eq!(rmp_server_start(s, &mut err), -1); // can't start again
        assert_eq!(rmp_server_stop(null_mut(), null_mut()), -1);
        rmp_server_free(s);
    }
}

// ---------------------------------------------------------------- rata_*

#[path = "common/scratch.rs"]
mod scratch;

use scratch::Scratch;
use std::ffi::{CString, c_char};

fn s(p: *const c_char) -> Option<String> {
    (!p.is_null()).then(|| unsafe { CStr::from_ptr(p) }.to_str().unwrap().to_string())
}

/// A string the library returned as the caller's, freed.
fn take(p: *mut c_char) -> Option<String> {
    let out = s(p);
    unsafe { rata_string_free(p) };
    out
}

fn blank() -> rata_error {
    unsafe { std::mem::zeroed() }
}

fn code(e: &rata_error) -> String {
    s(e.code.as_ptr()).unwrap()
}

fn message(e: &rata_error) -> String {
    s(e.message.as_ptr()).unwrap()
}

fn cs(t: &str) -> CString {
    CString::new(t).unwrap()
}

/// Names for the C interface: the strings (kept alive), and the pointers
/// to them.
struct Names(#[allow(dead_code)] Vec<CString>, Vec<*const c_char>);

fn names(list: &[&str]) -> Names {
    let owned: Vec<CString> = list.iter().map(|n| cs(n)).collect();
    let ptrs = owned.iter().map(|c| c.as_ptr()).collect();
    Names(owned, ptrs)
}

fn open(root: &std::path::Path) -> *mut rata_install {
    let r = cs(root.to_str().unwrap());
    let mut err = blank();
    let i = unsafe { rata_install_open(r.as_ptr(), &mut err) };
    assert!(!i.is_null(), "{}: {}", code(&err), message(&err));
    i
}

/// A copy of rata-cron next to this test program, where rata_job_start
/// looks for it first.
fn cron_next_to_me() {
    static DONE: std::sync::Once = std::sync::Once::new();
    DONE.call_once(|| {
        let me = std::env::current_exe().unwrap();
        let name = format!("rata-cron{}", std::env::consts::EXE_SUFFIX);
        let tmp = me.with_file_name(format!("{name}.{}.tmp", std::process::id()));
        std::fs::copy(scratch::binary("rata-cron"), &tmp).unwrap();
        std::fs::rename(&tmp, me.with_file_name(name)).unwrap();
    });
}

#[test]
fn versions_and_levels() {
    let v = s(rata_version()).unwrap();
    assert_eq!(v, env!("CARGO_PKG_VERSION"));
    assert_eq!(rata_abi_version(), RATA_ABI_VERSION);
    assert_eq!(s(rata_level_name(1)).as_deref(), Some("warn"));
    assert_eq!(s(rata_level_name(3)), None);
    unsafe { rata_string_free(std::ptr::null_mut()) };
}

#[test]
fn opening_an_install_fails_clearly() {
    unsafe {
        let mut err = blank();
        let rel = cs("not/absolute");
        assert!(rata_install_open(rel.as_ptr(), &mut err).is_null());
        assert_eq!(code(&err), "rata_invalid");

        let sc = Scratch::new("open");
        let root = cs(sc.root.to_str().unwrap());
        assert!(rata_install_open(root.as_ptr(), &mut err).is_null());
        assert_eq!(code(&err), "config_not_found");

        sc.write(
            "service.toml",
            "[[service]]\nname = \"OK\"\nstart = \"x\"\n\n[[service]]\nname = \"9BAD\"\nstart = \"x\"\n",
        );
        assert!(rata_install_open(root.as_ptr(), &mut err).is_null());
        assert_eq!(code(&err), "config_invalid");
        assert_eq!((err.line, err.column), (6, 8), "{}", message(&err));
        assert!(s(err.source.as_ptr()).unwrap().ends_with("service.toml"));
        assert!(message(&err).contains("9BAD"), "{}", message(&err));

        // NULL errors are allowed.
        assert!(rata_install_open(root.as_ptr(), std::ptr::null_mut()).is_null());
    }
}

#[test]
fn an_install_and_its_configuration() {
    let sc = Scratch::new("config");
    sc.write(
        "service.toml",
        &format!(
            "[[service]]\nname = \"WEB\"\ndescription = \"Web server\"\nstart = \"${{RATA}}/bin/web --port 8080\"\nport = 9001\n\n\
             [[service]]\nname = \"IDLE\"\nstart = {}\nexplicit_start = true\nexplicit_stop = true\n\n\
             [[service]]\nname = \"FAR\"\nhost = \"far.example.com\"\nport = 7767\n",
            sc.svc("IDLE", &[])
        ),
    );
    unsafe {
        let i = open(&sc.root);
        let root = sc.root.to_str().unwrap();
        assert_eq!(s(rata_install_root(i)).unwrap(), root);
        let path = |p: rata_path| s(rata_install_path(i, p as c_int)).unwrap();
        let under = |parts: &[&str]| {
            let mut p = sc.root.clone();
            p.extend(parts);
            p.to_string_lossy().into_owned()
        };
        assert_eq!(path(rata_path::Root), root);
        assert_eq!(path(rata_path::Log), under(&["work", "log"]));
        assert_eq!(
            path(rata_path::CronState),
            under(&["work", "cron", "state"])
        );
        assert_eq!(
            path(rata_path::ServiceToml),
            under(&["work", "cfg", "service.toml"])
        );
        assert_eq!(path(rata_path::Public), under(&["work", "public"]));
        assert_eq!(s(rata_install_path(i, 18)), None);
        assert_eq!(s(rata_install_path(i, -1)), None);

        assert_eq!(rata_service_count(i), 2);
        let web = rata_service_at(i, 0);
        assert_eq!(s(rata_service_name(web)).unwrap(), "WEB");
        assert_eq!(s(rata_service_description(web)).unwrap(), "Web server");
        assert_eq!(rata_service_start_argc(web), 3);
        assert_eq!(
            s(rata_service_start_arg(web, 0)).unwrap(),
            format!("{root}/bin/web")
        );
        assert_eq!(s(rata_service_start_arg(web, 2)).unwrap(), "8080");
        assert_eq!(s(rata_service_start_arg(web, 3)), None);
        assert_eq!(rata_service_port(web), 9001);
        assert_eq!(rata_service_explicit_start(web), 0);
        let idle = rata_service_at(i, 1);
        assert_eq!(s(rata_service_description(idle)), None);
        assert_eq!(rata_service_port(idle), 0);
        assert_eq!(rata_service_explicit_start(idle), 1);
        assert_eq!(rata_service_explicit_stop(idle), 1);
        assert!(rata_service_at(i, 2).is_null());

        let mut err = blank();
        let find = |n: &str, err: &mut rata_error| rata_service_find(i, cs(n).as_ptr(), err);
        assert_eq!(find("web", &mut err), web);
        assert_eq!(find("IDLE", &mut err), idle);
        assert!(find("NOPE", &mut err).is_null());
        assert_eq!(code(&err), "unknown_service");
        assert!(message(&err).contains("configured: WEB, IDLE"));
        assert!(find("far", &mut err).is_null());
        assert_eq!(code(&err), "remote_service");

        assert_eq!(rata_remote_count(i), 1);
        let far = rata_remote_at(i, 0);
        assert_eq!(s(rata_remote_name(far)).unwrap(), "FAR");
        assert_eq!(s(rata_remote_host(far)).unwrap(), "far.example.com");
        assert_eq!(rata_remote_port(far), 7767);
        assert_eq!(s(rata_remote_description(far)), None);
        assert_eq!(rata_remote_find(i, cs("Far").as_ptr()), far);
        assert!(rata_remote_find(i, cs("WEB").as_ptr()).is_null());
        assert!(rata_remote_at(i, 1).is_null());

        // Reload after a change.
        sc.write(
            "service.toml",
            "[[service]]\nname = \"ONLY\"\nstart = \"x\"\n",
        );
        assert_eq!(rata_install_reload(i, &mut err), 0);
        assert_eq!(rata_service_count(i), 1);
        assert_eq!(rata_remote_count(i), 0);
        sc.write("service.toml", "[[service]]\nname = \"ONLY\"\n");
        assert_eq!(rata_install_reload(i, &mut err), -1);
        assert_eq!(code(&err), "config_invalid");
        assert_eq!(rata_service_count(i), 1); // as it was

        rata_install_free(i);
        rata_install_free(std::ptr::null_mut());
        // NULL handles are harmless.
        assert_eq!(rata_service_count(std::ptr::null()), 0);
        assert!(rata_service_name(std::ptr::null()).is_null());
    }
}

/// The entries of a report: (action, name, outcome, message).
unsafe fn entries(r: *mut rata_report) -> Vec<(String, String, rata_outcome, String)> {
    unsafe {
        (0..rata_report_count(r))
            .map(|k| {
                (
                    s(rata_report_action(r, k)).unwrap(),
                    s(rata_report_name(r, k)).unwrap(),
                    rata_report_outcome(r, k),
                    s(rata_report_message(r, k)).unwrap(),
                )
            })
            .collect()
    }
}

#[test]
fn services_start_status_and_stop() {
    let mut sc = Scratch::new("services");
    sc.write(
        "service.toml",
        &format!(
            "[[service]]\nname = \"WEB\"\nstart = {}\n\n\
             [[service]]\nname = \"IDLE\"\nstart = {}\nexplicit_start = true\n\n\
             [[service]]\nname = \"BROKEN\"\nstart = {}\nexplicit_start = true\n",
            sc.svc("WEB", &[]),
            sc.svc("IDLE", &[]),
            sc.svc("BROKEN", &["--exit-now", "3"]),
        ),
    );
    sc.started = vec!["WEB".into(), "IDLE".into()];
    unsafe {
        let i = open(&sc.root);
        let mut err = blank();

        // Without names, explicit_start services are skipped.
        let r = rata_start(i, std::ptr::null(), 0, 0, &mut err);
        assert!(!r.is_null(), "{}", message(&err));
        let e = entries(r);
        assert_eq!(e.len(), 3, "{e:?}");
        assert_eq!(
            (e[0].0.as_str(), e[0].1.as_str(), e[0].2),
            ("start", "WEB", rata_outcome::Started)
        );
        assert!(e[0].3.starts_with("started, pid "), "{}", e[0].3);
        assert!(rata_report_pid(r, 0) > 0);
        let log = std::path::PathBuf::from(s(rata_report_log(r, 0)).unwrap());
        assert_eq!(log.parent().unwrap(), sc.root.join("work").join("log"));
        assert!(
            log.file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("WEB_")
        );
        assert_eq!((e[1].1.as_str(), e[1].2), ("IDLE", rata_outcome::Skipped));
        assert!(e[1].3.contains("explicit_start"), "{}", e[1].3);
        assert_eq!(e[2].2, rata_outcome::Skipped);
        assert_eq!(rata_report_ok(r), 1);
        assert_eq!(rata_report_pid(r, 1), 0);
        assert!(rata_report_log(r, 1).is_null());
        assert!(rata_report_name(r, 3).is_null());
        rata_report_free(r);

        // A failing service: the report says so.
        let n = names(&["broken"]);
        let r = rata_start(i, n.1.as_ptr(), 1, 0, &mut err);
        let e = entries(r);
        assert_eq!(e[0].2, rata_outcome::StartFailed);
        assert!(e[0].3.contains("exited within"), "{}", e[0].3);
        assert_eq!(rata_report_ok(r), 0);
        rata_report_free(r);

        // Status: WEB running, the others stopped.
        let st = rata_status_get(i, std::ptr::null(), 0, &mut err);
        assert_eq!(rata_status_count(st), 3);
        assert_eq!(s(rata_status_name(st, 0)).unwrap(), "WEB");
        assert_eq!(rata_status_state(st, 0), rata_state::Running);
        assert_eq!(rata_status_process_count(st, 0), 1);
        assert!(rata_status_pid(st, 0, 0) > 0);
        assert_eq!(rata_status_pid(st, 0, 1), 0);
        assert!(rata_status_uptime(st, 0) >= 0);
        assert!(s(rata_status_log(st, 0)).is_some());
        assert_eq!(rata_status_state(st, 1), rata_state::Stopped);
        assert_eq!(rata_status_uptime(st, 1), -1);
        assert_eq!(rata_status_process_count(st, 1), 0);
        assert!(rata_status_log(st, 1).is_null());
        assert!(rata_status_name(st, 3).is_null());
        rata_status_free(st);

        // By name, and an unknown name.
        let n = names(&["idle", "web"]);
        let st = rata_status_get(i, n.1.as_ptr(), 2, &mut err);
        assert_eq!(rata_status_count(st), 2);
        assert_eq!(s(rata_status_name(st, 0)).unwrap(), "WEB"); // config order
        rata_status_free(st);
        let n = names(&["nope"]);
        assert!(rata_status_get(i, n.1.as_ptr(), 1, &mut err).is_null());
        assert_eq!(code(&err), "unknown_service");
        assert!(rata_status_get(i, std::ptr::null(), 1, &mut err).is_null());
        assert_eq!(code(&err), "invalid_argument");

        // The document `rata status --json` prints.
        let doc = take(rata_status_document(i, std::ptr::null(), 0, &mut err)).unwrap();
        let v: serde_json::Value = serde_json::from_str(&doc).unwrap();
        assert_eq!(v["version"], 1);
        assert_eq!(v["services"][0]["name"], "WEB");
        assert_eq!(v["services"][0]["state"], "running");
        assert_eq!(v["services"][1]["state"], "stopped");

        // Restart by name: stop, then start.
        let n = names(&["WEB"]);
        let r = rata_restart(i, n.1.as_ptr(), 1, 0, 5, &mut err);
        let e = entries(r);
        assert_eq!(e.len(), 2, "{e:?}");
        assert_eq!((e[0].0.as_str(), e[0].2), ("stop", rata_outcome::Stopped));
        assert_eq!((e[1].0.as_str(), e[1].2), ("start", rata_outcome::Started));
        rata_report_free(r);

        // Start what is running; stop all, then again.
        let r = rata_start(i, n.1.as_ptr(), 1, 0, &mut err);
        assert_eq!(entries(r)[0].2, rata_outcome::AlreadyRunning);
        rata_report_free(r);
        let r = rata_stop(i, std::ptr::null(), 0, 0, -1, &mut err);
        let e = entries(r);
        // Reverse order: BROKEN, IDLE, WEB.
        assert_eq!(
            e.iter().map(|x| x.1.as_str()).collect::<Vec<_>>(),
            ["BROKEN", "IDLE", "WEB"]
        );
        assert_eq!(e[2].2, rata_outcome::Stopped);
        assert_eq!(e[0].2, rata_outcome::NotRunning);
        assert_eq!(rata_report_ok(r), 1);
        rata_report_free(r);
        let r = rata_stop(i, n.1.as_ptr(), 1, 0, -1, &mut err);
        assert_eq!(entries(r)[0].2, rata_outcome::NotRunning);
        rata_report_free(r);

        rata_install_free(i);
    }
}

#[test]
fn starting_waits_for_the_lock() {
    let mut sc = Scratch::new("lock");
    sc.write(
        "service.toml",
        &format!(
            "[[service]]\nname = \"WEB\"\nstart = {}\n",
            sc.svc("WEB", &[])
        ),
    );
    sc.started = vec!["WEB".into()];
    let rata = rata_rs::Rata::from_path(&sc.root).unwrap();
    let held = rata_rs::lock::Lock::acquire(&rata, std::time::Duration::ZERO).unwrap();
    let release = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(800));
        drop(held);
    });
    unsafe {
        let i = open(&sc.root);
        let mut err = blank();
        let t = std::time::Instant::now();
        let r = rata_start(i, std::ptr::null(), 0, 0, &mut err);
        assert!(!r.is_null(), "{}", message(&err));
        assert!(t.elapsed() >= std::time::Duration::from_millis(700));
        assert_eq!(entries(r)[0].2, rata_outcome::Started);
        rata_report_free(r);
        let r = rata_stop(i, std::ptr::null(), 0, 0, -1, &mut err);
        assert_eq!(entries(r)[0].2, rata_outcome::Stopped);
        rata_report_free(r);
        rata_install_free(i);
    }
    release.join().unwrap();
}

#[test]
fn monitor_documents() {
    let sc = Scratch::new("mon");
    sc.write(
        "service.toml",
        &format!(
            "[[service]]\nname = \"WEB\"\nstart = {}\n",
            sc.svc("WEB", &[])
        ),
    );
    unsafe {
        let i = open(&sc.root);
        let mut err = blank();
        let doc = take(rata_mon_document(i, std::ptr::null(), 0, &mut err)).unwrap();
        let v: serde_json::Value = serde_json::from_str(&doc).unwrap();
        assert_eq!(v["version"], 1);
        assert_eq!(v["monitor"], "not configured");
        assert_eq!(v["level"], "error");
        assert!(v["summary"].as_str().unwrap().contains("rata-monitor"));
        let mut level = rata_level::Ok;
        assert_eq!(rata_mon_level(i, &mut level, &mut err), 0);
        assert_eq!(level, rata_level::Error);
        assert_eq!(rata_mon_level(i, std::ptr::null_mut(), &mut err), -1);
        let n = names(&["web"]);
        let doc = take(rata_mon_document(i, n.1.as_ptr(), 1, &mut err)).unwrap();
        let v: serde_json::Value = serde_json::from_str(&doc).unwrap();
        assert_eq!(v["services"][0]["name"], "WEB");
        let n = names(&["x"]);
        assert!(rata_mon_document(i, n.1.as_ptr(), 1, &mut err).is_null());
        assert_eq!(code(&err), "unknown_service");
        rata_install_free(i);
    }
}

#[test]
fn jobs_start_wait_and_stop() {
    cron_next_to_me();
    let sc = Scratch::new("jobs");
    sc.write("service.toml", "");
    sc.write(
        "cron.toml",
        &format!(
            "[[job]]\nname = \"OK\"\ncommand = {}\n\n\
             [[job]]\nname = \"FAIL\"\ncommand = {}\n\n\
             [[job]]\nname = \"SLOW\"\ncommand = {}\nstop_timeout = \"3s\"\n",
            sc.svc("OK", &["--exit-now", "0"]),
            sc.svc("FAIL", &["--exit-now", "4"]),
            sc.svc("SLOW", &["--exit-after", "60"]),
        ),
    );
    unsafe {
        let i = open(&sc.root);
        let mut err = blank();
        let doc = take(rata_job_document(i, std::ptr::null(), 0, &mut err)).unwrap();
        let v: serde_json::Value = serde_json::from_str(&doc).unwrap();
        assert_eq!(v["summary"], "3 jobs, none running", "{doc}");

        let mut exit = -1i64;
        assert_eq!(
            rata_job_start(i, cs("ok").as_ptr(), 1, &mut exit, &mut err),
            0,
            "{}",
            message(&err)
        );
        assert_eq!(exit, 0);
        assert_eq!(
            rata_job_start(i, cs("FAIL").as_ptr(), 1, &mut exit, &mut err),
            0
        );
        assert_eq!(exit, 4);
        assert_eq!(
            rata_job_start(i, cs("nope").as_ptr(), 0, &mut exit, &mut err),
            -1
        );
        assert_eq!(code(&err), "unknown_job");

        // A long run: started without waiting, refused a second time, stopped.
        assert_eq!(
            rata_job_start(i, cs("SLOW").as_ptr(), 0, std::ptr::null_mut(), &mut err),
            0
        );
        assert_eq!(
            rata_job_start(i, cs("SLOW").as_ptr(), 0, std::ptr::null_mut(), &mut err),
            -1
        );
        assert_eq!(code(&err), "job_running");
        let n = names(&["slow"]);
        let doc = take(rata_job_document(i, n.1.as_ptr(), 1, &mut err)).unwrap();
        let v: serde_json::Value = serde_json::from_str(&doc).unwrap();
        assert_eq!(v["jobs"][0]["running"], true, "{doc}");
        assert_eq!(
            rata_job_stop(i, cs("slow").as_ptr(), &mut err),
            1,
            "{}",
            message(&err)
        );
        assert_eq!(rata_job_stop(i, cs("slow").as_ptr(), &mut err), 0);
        assert_eq!(rata_job_stop(i, cs("x").as_ptr(), &mut err), -1);
        assert_eq!(code(&err), "unknown_job");

        let doc = take(rata_job_document(i, std::ptr::null(), 0, &mut err)).unwrap();
        let v: serde_json::Value = serde_json::from_str(&doc).unwrap();
        assert_eq!(v["level"], "error", "{doc}"); // FAIL failed; SLOW was stopped
        // An unknown name among the names asked for is an error.
        let n = names(&["slow", "nope"]);
        assert!(rata_job_document(i, n.1.as_ptr(), 2, &mut err).is_null());
        assert_eq!(code(&err), "unknown_job");
        rata_install_free(i);
    }
}

#[test]
fn rex_evaluates_and_renders() {
    unsafe {
        let r = rata_rex_new();
        let mut err = blank();
        let eval = |t: &str, err: &mut rata_error| {
            take(rata_rex_eval(r, cs(t).as_ptr(), std::ptr::null(), err))
        };
        assert_eq!(eval("1 + 2", &mut err).as_deref(), Some("3"));
        assert_eq!(
            eval("{\"a\": [1, 2.5, \"x\", null, true]}", &mut err).as_deref(),
            Some(r#"{"a":[1,2.5,"x",null,true]}"#),
            "{}: {}",
            code(&err),
            message(&err)
        );

        // Names set from JSON, and definitions kept.
        assert_eq!(
            rata_rex_set(r, cs("region").as_ptr(), cs("\"eu\"").as_ptr(), &mut err),
            0
        );
        assert_eq!(
            rata_rex_set(r, cs("n").as_ptr(), cs("{nope").as_ptr(), &mut err),
            -1
        );
        assert_eq!(code(&err), "rex.value.json");
        assert_eq!(
            rata_rex_define(
                r,
                cs("const base = 8080;").as_ptr(),
                std::ptr::null(),
                &mut err
            ),
            0
        );
        assert_eq!(
            eval("upper(region) + str(base + 1)", &mut err).as_deref(),
            Some("\"EU8081\"")
        );
        assert_eq!(
            rata_rex_define(
                r,
                cs("const base = 1;").as_ptr(),
                cs("again").as_ptr(),
                &mut err
            ),
            -1
        );
        assert_eq!(code(&err), "rex.name.duplicate");

        // Errors: the code, the message, and where.
        assert_eq!(eval("base + \"x\"", &mut err), None);
        assert_eq!(code(&err), "rex.type.operand");
        assert_eq!(s(err.source.as_ptr()).unwrap(), "expr");
        assert_eq!((err.line, err.column), (1, 1));
        assert!(
            message(&err).contains("cannot add int and string"),
            "{}",
            message(&err)
        );
        assert!(message(&err).contains("hint:"), "{}", message(&err));
        let t = cs("1 +\n  (2 *");
        assert!(rata_rex_eval(r, t.as_ptr(), cs("calc.rex").as_ptr(), &mut err).is_null());
        assert!(code(&err).starts_with("rex.syntax."), "{}", code(&err));
        assert_eq!(s(err.source.as_ptr()).unwrap(), "calc.rex");
        assert_eq!(err.line, 2);
        assert_eq!(eval("fn(x) { x }", &mut err), None);
        assert_eq!(code(&err), "rex.value.json");

        // A template.
        let t = cs("[[service]]\nname = \"WEB_{{ upper(region) }}\"\nport = {{ base + 1 }}\n");
        let out = take(rata_rex_render(
            r,
            t.as_ptr(),
            cs("service.toml").as_ptr(),
            &mut err,
        ));
        assert_eq!(
            out.as_deref(),
            Some("[[service]]\nname = \"WEB_EU\"\nport = 8081\n")
        );
        let t = cs("a = 1\nb = {{ nope }}\n");
        assert!(rata_rex_render(r, t.as_ptr(), std::ptr::null(), &mut err).is_null());
        assert_eq!(code(&err), "rex.name.unknown");
        assert_eq!(
            (s(err.source.as_ptr()).unwrap().as_str(), err.line),
            ("template", 2)
        );

        // Limits, system functions, and files.
        assert_eq!(rata_rex_set_limit(r, rata_rex_limit::Steps as c_int, 50), 0);
        assert_eq!(
            eval("reduce(range(0, 1000), 0, fn(a, x) { a + x })", &mut err),
            None
        );
        assert_eq!(code(&err), "rex.limit.steps");
        assert_eq!(
            rata_rex_set_limit(r, rata_rex_limit::Steps as c_int, 10_000_000),
            0
        );
        assert_eq!(rata_rex_set_limit(r, 99, 1), -1);
        assert_eq!(
            rata_rex_set_limit(r, rata_rex_limit::Depth as c_int, u64::MAX),
            -1
        );
        assert!(eval("os()", &mut err).is_some());
        rata_rex_set_system_functions(r, 0);
        assert_eq!(eval("os()", &mut err), None);
        assert_eq!(code(&err), "rex.name.unknown");
        assert_eq!(eval("glob(\"*\")", &mut err), None);
        assert_eq!(code(&err), "rex.io.disabled");
        let dir = Scratch::new("rex");
        std::fs::write(dir.root.join("a.toml"), "").unwrap();
        let root = cs(dir.root.to_str().unwrap());
        assert_eq!(rata_rex_set_file_root(r, root.as_ptr(), &mut err), 0);
        assert_eq!(
            eval("glob(\"*.toml\")", &mut err).as_deref(),
            Some("[\"a.toml\"]")
        );
        assert_eq!(rata_rex_set_file_root(r, cs("rel").as_ptr(), &mut err), -1);
        assert_eq!(code(&err), "invalid_argument");
        assert_eq!(rata_rex_set_file_root(r, std::ptr::null(), &mut err), 0);
        assert_eq!(eval("glob(\"*\")", &mut err), None);
        rata_rex_free(r);
        rata_rex_free(std::ptr::null_mut());
        assert!(
            rata_rex_eval(
                std::ptr::null(),
                cs("1").as_ptr(),
                std::ptr::null(),
                &mut err
            )
            .is_null()
        );
        assert_eq!(code(&err), "invalid_argument");
    }
}

#[test]
fn datetimes_round_trip() {
    unsafe {
        let mut buf = [0 as c_char; RATA_DATETIME_LEN + 1];
        assert_eq!(rata_datetime_now(buf.as_mut_ptr(), buf.len()), 0);
        let now = s(buf.as_ptr()).unwrap();
        assert_eq!(now.len(), RATA_DATETIME_LEN);
        assert_eq!(rata_datetime_now(buf.as_mut_ptr(), RATA_DATETIME_LEN), -1);

        for (secs, nanos) in [(0i64, 0u32), (1_798_000_000, 123_456_789), (-86_401, 5)] {
            assert_eq!(
                rata_datetime_format(secs, nanos, buf.as_mut_ptr(), buf.len()),
                0
            );
            let text = s(buf.as_ptr()).unwrap();
            let (mut got_s, mut got_n, mut off, mut dst) = (0i64, 0u32, 0i32, -1);
            let mut err = blank();
            let t = cs(&text);
            assert_eq!(
                rata_datetime_parse(
                    t.as_ptr(),
                    &mut got_s,
                    &mut got_n,
                    &mut off,
                    &mut dst,
                    &mut err
                ),
                0,
                "{text}"
            );
            assert_eq!((got_s, got_n), (secs, nanos), "{text}");
            assert!(dst == 0 || dst == 1);
            assert_eq!(off % 60, 0);
            // The same as Rust's.
            let ts = jiff::Timestamp::new(secs, nanos as i32).unwrap();
            assert_eq!(text, rata_rs::datetime::format(ts));
        }
        assert_eq!(
            rata_datetime_format(0, 1_000_000_000, buf.as_mut_ptr(), buf.len()),
            -1
        );

        let t = cs("2026-11-26 14:30:00.000000000 -0400s");
        let (mut secs, mut off, mut dst) = (0i64, 0i32, 0);
        let mut err = blank();
        assert_eq!(
            rata_datetime_parse(
                t.as_ptr(),
                &mut secs,
                std::ptr::null_mut(),
                &mut off,
                &mut dst,
                &mut err
            ),
            0
        );
        let want: jiff::Timestamp = "2026-11-26T18:30:00Z".parse().unwrap();
        assert_eq!((secs, off, dst), (want.as_second(), -4 * 3600, 1));
        let t = cs("yesterday");
        assert_eq!(
            rata_datetime_parse(
                t.as_ptr(),
                &mut secs,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                &mut err
            ),
            -1
        );
        assert_eq!(code(&err), "invalid_datetime");
    }
}
