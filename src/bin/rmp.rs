//! `rmp`: tools for RMP, the rata messaging protocol.
//!
//! `rmp test SERVICE TOPIC [CONTENT]` sends one request and prints the
//! reply. Exit codes follow rata's: 0 the reply is `ok`, 1 `warn`, 2
//! `error`, 3 the request couldn't be made.

use clap::{Parser, Subcommand};
use rata::config::Config;
use rata::env::Rata;
use rata::rmp::client::{Client, ClientOptions};
use rata::rmp::msg::Status;
use rata::rmp::setup;
use std::io::Read;
use std::process::ExitCode;
use std::time::{Duration, Instant};

const AFTER_HELP: &str = "\
SERVICE is a service in $RATA/work/cfg/service.toml: a remote one (no start),
or a local one with a port. Its host, port, TLS, and secret come from there.
It can also be HOST:PORT, which connects with TLS (trusting the operating
system's authorities and this install's own), or with --plain without.

CONTENT is JSON, such as '{\"host\":false}', or - to read it from standard
input.

Exit codes:
  0  The reply's status is ok
  1  The reply's status is warn: the request was not carried out; send it
     again with --ignore CODE for each warning to go ahead
  2  The reply's status is error
  3  The request couldn't be made: connecting, TLS, the secret, a timeout,
     or the server aborted

The rata book explains RMP in docs/rmp/README.md, and writing programs
that use it in docs/develop/README.md.";

#[derive(Parser)]
#[command(
    name = "rmp",
    // Always `rmp` in usage lines, never `rmp.exe`: clap would name the
    // program after the file run.
    bin_name = "rmp",
    version,
    about = "Tools for RMP, the rata messaging protocol"
)]
struct Cli {
    #[command(subcommand)]
    command: Cmd,
}

const CONFORMANCE_HELP: &str = "\
Plays the scripted exchanges in dev/conformance/cases against a server
under test, which must offer the conformance topics (echo, warn, slow, fail)
with the conformance settings; see dev/conformance/README.md. ADDR is the
server that accepts no secret; --secret-addr is one that requires the
conformance secret (its cases are skipped without it).

Exit codes: 0 every case passed, 2 a case failed, 3 the cases couldn't run.";

const SERVER_HELP: &str = "\
Serves the conformance topics on two ports of this machine: PORT accepts no
secret, and PORT+1 requires the conformance secret (the test vector in
docs/reference/rmp-protocol.md). Client libraries are tested against it.
Runs until stopped.";

#[derive(Subcommand)]
enum Cmd {
    /// Run the conformance suite against a server
    #[command(after_help = CONFORMANCE_HELP)]
    Conformance {
        /// The server that accepts no secret, as HOST:PORT
        addr: String,
        /// The server that requires the conformance secret, as HOST:PORT
        #[arg(long, value_name = "ADDR")]
        secret_addr: Option<String>,
        /// Only cases whose name contains this
        #[arg(long, value_name = "TEXT")]
        case: Option<String>,
    },

    /// Serve the conformance topics, for testing clients
    #[command(name = "conformance-server", after_help = SERVER_HELP)]
    ConformanceServer {
        /// The port that accepts no secret (PORT+1 requires one)
        #[arg(long, default_value_t = 7780)]
        port: u16,
    },

    /// Send one request and print the reply
    #[command(after_help = AFTER_HELP)]
    Test {
        /// The service, by name or as HOST:PORT
        service: String,
        /// The topic
        topic: String,
        /// The request's content, as JSON (- reads standard input)
        content: Option<String>,
        /// Warning codes to ignore (repeat for several)
        #[arg(long, value_name = "CODE")]
        ignore: Vec<String>,
        /// Seconds to wait for the reply
        #[arg(long, value_name = "SECS")]
        timeout: Option<u64>,
        /// The partition letter for the generated id
        #[arg(long, value_name = "LETTER")]
        partition: Option<char>,
        /// Use this secret file instead of the service's
        #[arg(long, value_name = "FILE")]
        secret: Option<String>,
        /// Trust only this authority certificate instead of the service's
        #[arg(long, value_name = "FILE", conflicts_with = "plain")]
        cert: Option<String>,
        /// Connect without TLS
        #[arg(long)]
        plain: bool,
        /// In a cluster: which node's copy (primary, local, or any)
        #[arg(long, value_name = "WHICH")]
        want: Option<String>,
        /// Print the reply on one line
        #[arg(long)]
        json: bool,
        /// Also show the connection and timing
        #[arg(short, long)]
        verbose: bool,
    },
}

fn main() -> ExitCode {
    let cli = match Cli::try_parse() {
        Ok(c) => c,
        Err(e) => {
            let _ = e.print();
            return ExitCode::from(if e.exit_code() == 0 { 0 } else { 3 });
        }
    };
    match cli.command {
        Cmd::Conformance {
            addr,
            secret_addr,
            case,
        } => ExitCode::from(conformance(&addr, secret_addr.as_deref(), case.as_deref())),
        Cmd::ConformanceServer { port } => ExitCode::from(conformance_server(port)),
        Cmd::Test {
            service,
            topic,
            content,
            ignore,
            timeout,
            partition,
            secret,
            cert,
            plain,
            want,
            json,
            verbose,
        } => {
            match test(
                &service, &topic, content, &ignore, timeout, partition, secret, cert, plain, want,
                json, verbose,
            ) {
                Ok(code) => ExitCode::from(code),
                Err(e) => {
                    eprintln!("error: {e}");
                    ExitCode::from(3)
                }
            }
        }
    }
}

/// Resolve a file option: a bare name is looked up in `dir`.
fn in_dir(dir: &std::path::Path, name: &str) -> std::path::PathBuf {
    if name.contains(['/', '\\']) {
        name.into()
    } else {
        dir.join(name)
    }
}

#[allow(clippy::too_many_arguments)]
fn test(
    service: &str,
    topic: &str,
    content: Option<String>,
    ignore: &[String],
    timeout: Option<u64>,
    partition: Option<char>,
    secret: Option<String>,
    cert: Option<String>,
    plain: bool,
    want: Option<String>,
    json: bool,
    verbose: bool,
) -> Result<u8, String> {
    let rata = Rata::from_env().ok();
    let (private, public) = rata
        .as_ref()
        .map(rata::rmp::keys::paths)
        .unwrap_or_else(|| (".".into(), ".".into()));
    let direct = service
        .rsplit_once(':')
        .and_then(|(h, p)| p.parse::<u16>().ok().map(|p| (h, p)));
    let mut opts = match (direct, &rata) {
        (Some((host, port)), _) => {
            let mut o = ClientOptions::new(host.trim_matches(['[', ']']), port);
            o.tls = setup::client_tls(setup::Trust::Default(&public)).map(Some)?;
            o
        }
        (None, Some(r)) => {
            let cfg = Config::load(r).map_err(|e| e.to_string())?;
            setup::client_options(r, &cfg, service)?
        }
        (None, None) => return Err("RATA is not set; give the service as HOST:PORT".into()),
    };
    if plain {
        opts.tls = None;
    }
    if let Some(c) = &cert {
        opts.tls = Some(setup::client_tls(setup::Trust::File(&in_dir(&public, c)))?);
    }
    if let Some(s) = &secret {
        let path = in_dir(&private, s);
        let text =
            std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        opts.secret = Some(
            rata::rmp::auth::parse_secrets(s, &text)?
                .remove(0)
                .text()
                .to_string(),
        );
    }
    if let Some(t) = timeout {
        opts.request_timeout = Duration::from_secs(t.max(1));
    }
    opts.partition = partition;
    if let Some(w) = &want {
        let w = rata::rmp::node::Want::parse(w)
            .ok_or_else(|| format!("--want {w}: expected primary, local, or any"))?;
        if w == rata::rmp::node::Want::Local {
            opts = opts.local_only();
        }
        opts.want = Some(w);
    }
    let body: Option<serde_json::Value> = match content.as_deref() {
        None => None,
        Some("-") => {
            let mut s = String::new();
            std::io::stdin()
                .read_to_string(&mut s)
                .map_err(|e| e.to_string())?;
            Some(serde_json::from_str(&s).map_err(|e| format!("the content isn't JSON: {e}"))?)
        }
        Some(text) => {
            Some(serde_json::from_str(text).map_err(|e| format!("the content isn't JSON: {e}"))?)
        }
    };

    let has_secret = opts.secret.is_some();
    let t0 = Instant::now();
    let mut c = Client::connect(opts).map_err(|e| e.to_string())?;
    let connected = t0.elapsed();
    if verbose {
        let (host, port) = c.place();
        let addr = c
            .peer_addr()
            .map_or_else(String::new, |a| format!(" ({a})"));
        let tls = if c.is_tls() { "TLS" } else { "no TLS" };
        eprintln!(
            "connected  {host}:{port}{addr}  {tls}  {:.1} ms",
            connected.as_secs_f64() * 1e3
        );
        if let Some(n) = c.node() {
            eprintln!("node       {} {} (epoch {})", n.node, n.state, n.epoch);
        }
        eprintln!(
            "secret     {}",
            match (c.challenged(), has_secret) {
                (true, true) => "asked for; proved",
                (true, false) => "asked for; none to prove",
                (false, true) => "not asked for",
                (false, false) => "none",
            }
        );
    }
    let ignore: Vec<&str> = ignore.iter().map(String::as_str).collect();
    let t1 = Instant::now();
    let reply = c
        .request_ignoring(topic, &ignore, body.as_ref())
        .map_err(|e| e.to_string())?;
    if verbose {
        eprintln!(
            "reply      {} in {:.2} ms (id {})",
            reply.status.as_str(),
            t1.elapsed().as_secs_f64() * 1e3,
            reply.id.as_deref().unwrap_or("-")
        );
    }
    c.close();
    for i in &reply.error {
        let level = match i.level {
            rata::rmp::msg::Level::Warn => "warning",
            rata::rmp::msg::Level::Error => "error",
        };
        eprintln!("{level}: {} ({})", i.message, i.code);
    }
    if let Some(raw) = reply.content_raw() {
        if json {
            println!("{}", raw.get());
        } else {
            let v: serde_json::Value =
                serde_json::from_str(raw.get()).map_err(|e| e.to_string())?;
            println!(
                "{}",
                serde_json::to_string_pretty(&v).unwrap_or_else(|_| raw.get().to_string())
            );
        }
    }
    Ok(match reply.status {
        Status::Ok => 0,
        Status::Warn => 1,
        Status::Error => 2,
    })
}

fn resolve(addr: &str) -> Result<std::net::SocketAddr, String> {
    use std::net::ToSocketAddrs;
    addr.to_socket_addrs()
        .map_err(|e| format!("{addr}: {e}"))?
        .next()
        .ok_or_else(|| format!("{addr}: no address"))
}

fn conformance(addr: &str, secret: Option<&str>, case: Option<&str>) -> u8 {
    use rata::rmp::conformance::{self, Target};
    let target = match (resolve(addr), secret.map(resolve).transpose()) {
        (Ok(open), Ok(secret)) => Target { open, secret },
        (Err(e), _) | (_, Err(e)) => {
            eprintln!("error: {e}");
            return 3;
        }
    };
    let results = conformance::run(target, case);
    if results.is_empty() {
        eprintln!("error: no case matches");
        return 3;
    }
    let (mut passed, mut failed, mut skipped) = (0, 0, 0);
    for o in &results {
        match &o.result {
            Some(Ok(())) => {
                passed += 1;
                println!("ok    {}", o.name);
            }
            Some(Err(e)) => {
                failed += 1;
                println!("FAIL  {}\n      {}", o.name, e.replace('\n', "\n      "));
            }
            None => {
                skipped += 1;
                println!("skip  {} (needs --secret-addr)", o.name);
            }
        }
    }
    println!("{passed} passed, {failed} failed, {skipped} skipped");
    if failed > 0 { 2 } else { 0 }
}

fn conformance_server(port: u16) -> u8 {
    let ip = std::net::IpAddr::from([127, 0, 0, 1]);
    let (open, secret) = (
        std::net::SocketAddr::new(ip, port),
        std::net::SocketAddr::new(ip, port.wrapping_add(1)),
    );
    match rata::rmp::conformance::serve(open, secret) {
        Ok((a, b)) => {
            println!(
                "conformance server: open on {}, secret on {}",
                a.local_addrs()[0],
                b.local_addrs()[0]
            );
            loop {
                std::thread::sleep(Duration::from_secs(3600));
            }
        }
        Err(e) => {
            eprintln!(
                "error: cannot serve on ports {port} and {}: {e}",
                port.wrapping_add(1)
            );
            3
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::CommandFactory;

    #[test]
    fn usage_names_the_program_rmp_whatever_the_file_is_called() {
        for argv0 in ["rmp", "/usr/local/bin/rmp", r"C:\tools\rmp.exe", "rmp.exe"] {
            let e = Cli::command()
                .try_get_matches_from([argv0, "test", "--help"])
                .unwrap_err();
            let text = e.render().to_string();
            assert!(text.contains("Usage: rmp test "), "{argv0}: {text}");
            assert!(!text.contains("rmp.exe"), "{argv0}: {text}");
        }
    }
}
