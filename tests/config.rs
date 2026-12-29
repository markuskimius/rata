//! Config parsing and validation.

use std::path::Path;

use rata::{CommandSpec, Config, Error};

fn parse(text: &str) -> Result<Config, Error> {
    Config::parse(text, Path::new("service.toml"))
}

fn err(text: &str) -> String {
    parse(text).unwrap_err().to_string()
}

#[test]
fn full_example_parses() {
    let c = parse(
        r#"
version = 1

[[service]]
name = "WEB_API"
description = "Web API Server"
start = "${RATA}/bin/api --port 8080"

[[service]]
name = "_WORKER2"
start = ["java", "-jar", "worker.jar"]
psline = "java -jar worker.jar"
stop_timeout = 30
"#,
    )
    .unwrap();
    assert_eq!(c.version, 1);
    assert_eq!(c.services.len(), 2);
    let w = &c.services[1];
    assert_eq!(w.name, "_WORKER2");
    assert_eq!(
        w.start,
        CommandSpec::Args(vec!["java".into(), "-jar".into(), "worker.jar".into()])
    );
    assert_eq!(
        w.psline,
        Some(CommandSpec::Line("java -jar worker.jar".into()))
    );
    assert_eq!(w.stop_timeout().as_secs(), 30);
    assert_eq!(c.services[0].stop_timeout().as_secs(), 10);
}

#[test]
fn empty_config_is_valid() {
    assert!(parse("").unwrap().services.is_empty());
}

#[test]
fn names() {
    for bad in ["1abc", "a-b", "a b", "", "é"] {
        let e = err(&format!("[[service]]\nname = \"{bad}\"\nstart = \"x\"\n"));
        assert!(e.contains("invalid service name"), "{bad}: {e}");
    }
    let long = "A".repeat(65);
    assert!(
        err(&format!("[[service]]\nname = \"{long}\"\nstart = \"x\"\n")).contains("longer than 64")
    );
    assert!(
        parse(&format!(
            "[[service]]\nname = \"{}\"\nstart = \"x\"\n",
            "A".repeat(64)
        ))
        .is_ok()
    );
}

#[test]
fn duplicate_names_report_both_lines() {
    let e =
        err("[[service]]\nname = \"A\"\nstart = \"x\"\n[[service]]\nname = \"A\"\nstart = \"y\"\n");
    assert_eq!(
        e,
        "service.toml:5:8: duplicate service name \"A\" (first defined on line 2)"
    );
}

#[test]
fn field_errors() {
    assert!(
        err("[[service]]\nname = \"A\"\n")
            .contains("has no start; a remote service also needs host")
    );
    assert!(err("[[service]]\nname = \"A\"\nstart = \"\"\n").contains("start: command is empty"));
    assert!(err("[[service]]\nname = \"A\"\nstart = []\n").contains("start: command is empty"));
    assert!(
        err("[[service]]\nname = \"A\"\nstart = 5\n").contains("a string or an array of strings")
    );
    assert!(
        err("[[service]]\nname = \"A\"\nstart = \"x\"\npsline = \"\\\"oops\"\n")
            .contains("psline: missing closing quote")
    );
    assert!(
        err("[[service]]\nname = \"A\"\nstart = \"x\"\ndescription = \"two\\nlines\"\n")
            .contains("single line")
    );
    assert!(
        err("[[service]]\nname = \"A\"\nstart = \"x\"\nstop_timeout = 0\n")
            .contains("between 1 and 3600")
    );
    assert!(
        err("[[service]]\nname = \"A\"\nstart = \"x\"\nbogus = 1\n")
            .contains("unknown field `bogus`")
    );
    assert!(err("version = 2\n").contains("unsupported config version 2"));
    assert!(err("verison = 1\n").contains("unknown field `verison`"));
}

#[test]
fn select_keeps_config_order() {
    let c = parse(
        "[[service]]\nname = \"A\"\nstart = \"x\"\n[[service]]\nname = \"B\"\nstart = \"y\"\n",
    )
    .unwrap();
    let names = |v: Vec<&rata::Service>| v.iter().map(|s| s.name.clone()).collect::<Vec<_>>();
    assert_eq!(names(c.select(&[]).unwrap()), ["A", "B"]);
    assert_eq!(
        names(c.select(&["B".into(), "A".into()]).unwrap()),
        ["A", "B"]
    );
    assert!(matches!(
        c.select(&["z".into()]),
        Err(Error::UnknownService { .. })
    ));
}

#[test]
fn shipped_example_is_valid() {
    let c = parse(include_str!("../docs/service.example.toml")).unwrap();
    assert_eq!(c.services.len(), 4);
    assert_eq!(c.remotes.len(), 1);
}

#[test]
fn names_match_ignoring_case_when_unique() {
    let c = parse(
        "[[service]]\nname = \"WEB_API\"\nstart = \"x\"\n\
         [[service]]\nname = \"Cache\"\nstart = \"y\"\n\
         [[service]]\nname = \"CACHE\"\nstart = \"z\"\n",
    )
    .unwrap();
    assert_eq!(c.service("web_api").unwrap().name, "WEB_API");
    assert_eq!(c.service("Web_Api").unwrap().name, "WEB_API");
    // An exact match wins over case-insensitive ones.
    assert_eq!(c.service("Cache").unwrap().name, "Cache");
    assert_eq!(c.service("CACHE").unwrap().name, "CACHE");
    let e = c.select(&["cache".into()]).unwrap_err().to_string();
    assert_eq!(
        e,
        "service name \"cache\" is ambiguous: it matches Cache, CACHE (type the name exactly)"
    );
    // The same service named twice is selected once.
    assert_eq!(
        c.select(&["web_api".into(), "WEB_API".into()])
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn explicit_flags_and_selection() {
    use rata::config::{Action, SkipReason};
    let c = parse(
        "[[service]]\nname = \"MON\"\nstart = \"m\"\nexplicit_stop = true\n\
         [[service]]\nname = \"WEB\"\nstart = \"w\"\n\
         [[service]]\nname = \"BATCH\"\nstart = \"b\"\nexplicit_start = true\n",
    )
    .unwrap();
    assert!(c.services[0].explicit_stop && !c.services[0].explicit_start);
    assert!(c.services[2].explicit_start && !c.services[2].explicit_stop);

    let run = |action, names: &[&str], all| {
        let names: Vec<String> = names.iter().map(|s| s.to_string()).collect();
        let sel = c.select_for(action, &names, all).unwrap();
        let on: Vec<String> = sel.services.iter().map(|s| s.name.clone()).collect();
        let skipped: Vec<(String, SkipReason)> = sel
            .skipped
            .iter()
            .map(|s| (s.service.name.clone(), s.reason))
            .collect();
        (on, skipped)
    };
    assert_eq!(
        run(Action::Start, &[], false),
        (
            vec!["MON".into(), "WEB".into()],
            vec![("BATCH".into(), SkipReason::ExplicitStart)]
        )
    );
    assert_eq!(
        run(Action::Stop, &[], false),
        (
            vec!["WEB".into(), "BATCH".into()],
            vec![("MON".into(), SkipReason::ExplicitStop)]
        )
    );
    assert_eq!(
        run(Action::Restart, &[], false),
        (
            vec!["WEB".into()],
            vec![
                ("MON".into(), SkipReason::ExplicitStop),
                ("BATCH".into(), SkipReason::ExplicitStart)
            ]
        )
    );
    for action in [Action::Start, Action::Stop, Action::Restart] {
        assert_eq!(run(action, &[], true).0.len(), 3);
        assert!(run(action, &[], true).1.is_empty());
        assert_eq!(run(action, &["mon", "batch"], false).0, ["MON", "BATCH"]);
    }
    assert!(
        err("[[service]]\nname = \"A\"\nstart = \"x\"\nexplicit_stop = \"yes\"\n")
            .contains("invalid type")
    );
}

// ---------------------------------------------------------------- RMP

#[test]
fn rmp_settings_and_remote_services() {
    let c = parse(
        r#"
version = 1
host = ["0.0.0.0", "::"]
keepalive = "60s"
secret = "*.secret"
max_message = "2MB"

[[service]]
name = "RATA_MONITOR"
start = "rata-monitor"
port = 7767
busy_poll = true
workers = 0
cpu = [2, 3]
realtime = 50
lock_memory = true

[[service]]
name = "QUIET"
start = "x"

[[service]]
name = "ADMIN"
start = "y"
port = 7768
host = "10.0.0.5"
secret = false
cert = false

[[service]]
name = "PROD2_MONITOR"
description = "prod2's monitor"
host = "prod2.example.com"
port = 7767
secret = "monitoring.secret"
cert = "prod2.crt"
request_timeout = "2s"
"#,
    )
    .unwrap();
    assert_eq!(c.host, ["0.0.0.0", "::"]);
    assert_eq!(c.services.len(), 3);
    assert_eq!(c.remotes.len(), 1);

    let mon = &c.services[0];
    assert_eq!(mon.port, Some(7767));
    let eff = c.rmp_for(&mon.rmp);
    assert_eq!(eff.keepalive, Some(std::time::Duration::from_secs(60)));
    assert_eq!(eff.max_message, Some(2 << 20));
    assert_eq!(eff.busy_poll, Some(true));
    assert_eq!(eff.workers, Some(0));
    assert_eq!(eff.cpu, Some(vec![2, 3]));
    assert_eq!(eff.realtime, Some(50));
    assert_eq!(eff.lock_memory, Some(true));
    assert_eq!(
        eff.secret,
        Some(rata::config::SecretSetting::Files(vec!["*.secret".into()]))
    );
    assert_eq!(c.listen_hosts(mon), ["0.0.0.0", "::"]);

    assert_eq!(c.services[1].port, None);

    let admin = &c.services[2];
    assert_eq!(c.listen_hosts(admin), ["10.0.0.5"]);
    let eff = c.rmp_for(&admin.rmp);
    assert_eq!(eff.secret, Some(rata::config::SecretSetting::Off));
    assert_eq!(eff.cert, Some(rata::config::CertSetting::Off));

    let r = c.remote("prod2_monitor").unwrap();
    assert_eq!((r.host.as_str(), r.port), ("prod2.example.com", 7767));
    assert_eq!(
        r.rmp.cert,
        Some(rata::config::CertSetting::File("prod2.crt".into()))
    );
    assert_eq!(
        r.rmp.request_timeout,
        Some(std::time::Duration::from_secs(2))
    );

    // Process commands never see remote services.
    assert!(
        matches!(c.lookup("PROD2_MONITOR"), Err(Error::RemoteService(n)) if n == "PROD2_MONITOR")
    );
}

#[test]
fn rmp_defaults_when_unset() {
    let c = parse("[[service]]\nname = \"A\"\nstart = \"x\"\n").unwrap();
    assert_eq!(c.host, ["localhost"]);
    assert!(c.remotes.is_empty());
    assert_eq!(c.rmp, rata::config::RmpSettings::default());
}

/// A service rata runs always serves this install's own certificate, so
/// `cert = "x.crt"` on one is an error; `cert = false` turns TLS off, and
/// a top-level `cert` file is a default for remote services only.
#[test]
fn cert_file_is_only_for_remote_services() {
    let e = err("[[service]]\nname = \"A\"\nstart = \"x\"\nport = 7770\ncert = \"x.crt\"\n");
    assert!(e.contains("service.toml:5:8"), "{e}");
    assert!(
        e.contains("service \"A\": cert = \"x.crt\" is only for remote services"),
        "{e}"
    );
    assert!(e.contains("this install's own certificate"), "{e}");
    assert!(e.contains("set cert = false to turn TLS off"), "{e}");

    let c = parse(
        r#"cert = "prod2.crt"

[[service]]
name = "A"
start = "x"
port = 7770

[[service]]
name = "OFF"
start = "y"
port = 7771
cert = false

[[service]]
name = "R"
host = "prod2.example.com"
port = 7767
"#,
    )
    .unwrap();
    use rata::config::CertSetting;
    assert_eq!(c.rmp_for_service(&c.services[0]).cert, None);
    assert_eq!(
        c.rmp_for_service(&c.services[1]).cert,
        Some(CertSetting::Off)
    );
    let r = c.remote("R").unwrap();
    assert_eq!(
        c.rmp_for(&r.rmp).cert,
        Some(CertSetting::File("prod2.crt".into()))
    );
}

#[test]
fn rmp_errors() {
    let svc = |extra: &str| {
        err(&format!(
            "[[service]]\nname = \"A\"\nstart = \"x\"\n{extra}"
        ))
    };
    let remote = |extra: &str| {
        err(&format!(
            "[[service]]\nname = \"R\"\nhost = \"h\"\nport = 1\n{extra}"
        ))
    };
    for (got, want) in [
        (svc("port = 0\n"), "port must be from 1 to 65535"),
        (svc("port = 70000\n"), "port must be from 1 to 65535"),
        (svc("busy_poll = true\n"), "busy_poll needs port"),
        (svc("host = \"h\"\n"), "host needs port"),
        (
            svc("port = 1\nrequest_timeout = \"1s\"\n"),
            "request_timeout is only for remote services",
        ),
        (svc("port = 1\ncert = true\n"), "TLS is on by default"),
        (svc("port = 1\ncert = \"x.pem\"\n"), "ending in .crt"),
        (
            svc("port = 1\nsecret = \"dir/a.secret\"\n"),
            "ending in .secret",
        ),
        (svc("port = 1\nmax_message = \"1TB\"\n"), "is not a size"),
        (svc("port = 1\nping = \"5\"\n"), "is not a duration"),
        (svc("port = 1\ndscp = 64\n"), "from 0 to 63"),
        (
            svc("port = 1\nhandshake_timeout = \"0s\"\n"),
            "more than 0s",
        ),
        (svc("port = 1\nnodelay = 1\n"), "true or false"),
        (svc("port = 1\ncpu = []\n"), "a CPU number, or a list"),
        (svc("port = 1\ncpu = -1\n"), "from 0 to 1023"),
        (svc("port = 1\nrealtime = 100\n"), "from 1 to 99"),
        (svc("port = 1\nrealtime = true\n"), "1 to 99, or false"),
        (remote("cpu = 1\n"), "cpu is only for services rata runs"),
        (
            remote("lock_memory = true\n"),
            "lock_memory is only for services rata runs",
        ),
        (
            remote("workers = 2\n"),
            "workers is only for services rata runs",
        ),
        (
            remote("psline = \"x\"\n"),
            "psline is only for services rata runs",
        ),
        (
            remote("explicit_stop = true\n"),
            "explicit_stop is only for services rata runs",
        ),
        (
            err("[[service]]\nname = \"R\"\nhost = \"h\"\n"),
            "also needs port",
        ),
        (
            err("[[service]]\nname = \"R\"\nhost = [\"a\", \"b:x\"]\nport = 1\n"),
            "the port must be 1 to 65535",
        ),
        (err("host = \"\"\n"), "host can't be empty"),
        (err("bogus = 1\n"), "unknown field `bogus`"),
        (
            err(
                "[[service]]\nname = \"A\"\nstart = \"x\"\nport = 9\n[[service]]\nname = \"B\"\nstart = \"y\"\nport = 9\n",
            ),
            "port 9 is already used by A",
        ),
        (
            err(
                "[[service]]\nname = \"A\"\nstart = \"x\"\n[[service]]\nname = \"A\"\nhost = \"h\"\nport = 1\n",
            ),
            "duplicate service name \"A\"",
        ),
    ] {
        assert!(got.contains(want), "{got:?} should contain {want:?}");
    }
    // Errors point at the setting.
    assert!(svc("port = 1\ndscp = 99\n").starts_with("service.toml:5:8:"));
}

#[test]
fn relative_ports_use_the_base_port() {
    let c = parse("[[service]]\nname = \"A\"\nstart = \"a\"\nport = \"+70\"\n").unwrap();
    assert_eq!(c.services[0].port, Some(7770));
    assert_eq!(c.services[0].port_offset, Some(70));
    let bases = rata::config::BasePorts {
        this: 7800,
        nodes: [("NY2".to_string(), 7900)].into(),
    };
    let c = Config::parse_with(
        "[[service]]\nname = \"A\"\nstart = \"a\"\nport = \"+70\"\n\
         [[service]]\nname = \"B\"\nnode = \"NY2\"\nhost = \"ny2\"\nport = \"+70\"\n",
        Path::new("service.toml"),
        &bases,
    )
    .unwrap();
    assert_eq!(c.services[0].port, Some(7870));
    assert_eq!(c.remotes[0].port, 7970);
    assert_eq!(c.remotes[0].node.as_deref(), Some("NY2"));
    // A remote's relative port needs its node.
    let e = err("[[service]]\nname = \"B\"\nhost = \"h\"\nport = \"+70\"\n");
    assert!(e.contains("must name its node"), "{e}");
    let e = err("[[service]]\nname = \"B\"\nhost = \"h\"\nnode = \"X\"\nport = \"+70\"\n");
    assert!(e.contains("not in cluster.toml"), "{e}");
    let e = err("[[service]]\nname = \"A\"\nstart = \"a\"\nport = \"70\"\n");
    assert!(e.contains("+N"), "{e}");
    // Two services that resolve to one port.
    let e = err("[[service]]\nname = \"A\"\nstart = \"a\"\nport = \"+70\"\n\
         [[service]]\nname = \"B\"\nstart = \"b\"\nport = 7770\n");
    assert!(e.contains("already used by A"), "{e}");
}

#[test]
fn cluster_keys() {
    let c = parse(
        "[[service]]\nname = \"VIP\"\nstart = \"v\"\nrun_in = [\"primary\"]\n\
         on_state = \"hook\"\nstate = \"ack\"\nclose_on_role_change = false\n",
    )
    .unwrap();
    let s = &c.services[0];
    assert_eq!(s.run_in, Some(vec![rata::cluster::Role::Primary]));
    assert_eq!(s.state, rata::config::StateMode::Ack);
    assert!(!s.close_on_role_change);
    assert!(s.runs_in(Some(rata::cluster::Role::Primary)));
    assert!(!s.runs_in(Some(rata::cluster::Role::Secondary)));
    assert!(!s.runs_in(None));
    let d = &parse("[[service]]\nname = \"D\"\nstart = \"d\"\n")
        .unwrap()
        .services[0];
    assert!(d.runs_in(None) && d.close_on_role_change);
    let e = err("[[service]]\nname = \"V\"\nstart = \"v\"\nrun_in = [\"boss\"]\n");
    assert!(e.contains("run_in takes"), "{e}");
    let e = err("[[service]]\nname = \"V\"\nstart = \"v\"\nrun_in = []\n");
    assert!(e.contains("at least one role"), "{e}");
    let e = err("[[service]]\nname = \"V\"\nstart = \"v\"\nstate = \"loud\"\n");
    assert!(e.contains("\"none\", \"notify\", or \"ack\""), "{e}");
    let e = err("[[service]]\nname = \"R\"\nhost = \"h\"\nport = 1\nrun_in = [\"primary\"]\n");
    assert!(e.contains("only for services rata runs"), "{e}");
    let e = err("[[service]]\nname = \"L\"\nstart = \"l\"\nnode = \"NY1\"\n");
    assert!(e.contains("only for remote services"), "{e}");
}

#[test]
fn a_remote_service_can_have_several_hosts() {
    let cfg = parse(
        r#"
[[service]]
name = "PRICES"
host = ["ny1.example.com", "ny2.example.com:7870", "[::1]:7871", "::1"]
port = 7770
"#,
    )
    .unwrap();
    let r = &cfg.remotes[0];
    assert_eq!((r.host.as_str(), r.port), ("ny1.example.com", 7770));
    assert_eq!(
        r.places,
        vec![
            ("ny1.example.com".to_string(), 7770),
            ("ny2.example.com".to_string(), 7870),
            ("::1".to_string(), 7871),
            ("::1".to_string(), 7770),
        ]
    );
    let e = err(r#"
[[service]]
name = "PRICES"
host = ["ny1:0"]
port = 7770
"#);
    assert!(e.contains("the port must be 1 to 65535"), "{e}");
}
