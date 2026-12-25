//! A fuzzer for RMP, on stable Rust (no cargo-fuzz, which needs nightly).
//!
//! ```text
//! cargo run --release --example rmp-fuzz -- parsers [--seconds N] [--seed S]
//! cargo run --release --example rmp-fuzz -- server HOST:PORT [--secret-addr HOST:PORT] [--seconds N] [--seed S]
//! cargo run --release --example rmp-fuzz -- hostile [--port P] [--drive] [--seconds N] [--seed S]
//! ```
//!
//! `parsers` feeds mutated input straight into the Rust parsers (WebSocket
//! frames, the upgrade request and response, messages, secrets) and checks
//! that nothing panics and that results stay in bounds. `server` attacks a
//! running server over plain TCP (any implementation, such as one started
//! by `rmp conformance-server --port P`: P open, P+1 with the conformance
//! secret) and, after each attack, checks that a new client still gets an
//! answer, so crashes and hangs show up. `hostile` is a server that answers
//! every connection wrongly (garbage, mutated upgrades and frames, half
//! frames, impossible lengths, floods), for testing clients: `--drive` runs
//! the Rust client against it, and `rmp/fuzz/` has drivers for the
//! Python, JavaScript, and Java clients. Inputs that fail are saved under
//! `fuzz-failures/`. Exit status 0: nothing found; 1: something found.

use rata::rmp::{auth, client, conformance, msg, ws};
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::panic::{self, AssertUnwindSafe};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

// ------------------------------------------------------------ randomness

/// xorshift64*: small, fast, and reproducible from `--seed`.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
    fn chance(&mut self, one_in: usize) -> bool {
        self.below(one_in) == 0
    }
    fn bytes(&mut self, n: usize) -> Vec<u8> {
        (0..n).map(|_| self.next() as u8).collect()
    }
    fn pick<'a, T>(&mut self, v: &'a [T]) -> &'a T {
        &v[self.below(v.len())]
    }
}

const INTERESTING_BYTES: [u8; 12] = [
    0, 1, 0x7d, 0x7e, 0x7f, 0x80, 0x81, 0x88, 0x89, 0x8a, 0xfe, 0xff,
];
const INTERESTING_LENGTHS: [u64; 9] = [
    0,
    125,
    126,
    65535,
    65536,
    1 << 20,
    (1 << 20) + 1,
    i64::MAX as u64,
    u64::MAX,
];

/// Change `input` in 1 to 4 ways.
fn mutate(rng: &mut Rng, input: &[u8], seeds: &[Vec<u8>]) -> Vec<u8> {
    let mut v = input.to_vec();
    for _ in 0..1 + rng.below(4) {
        let len = v.len();
        match rng.below(10) {
            0 if len > 0 => {
                let i = rng.below(len);
                v[i] ^= 1 << rng.below(8);
            }
            1 if len > 0 => {
                let i = rng.below(len);
                v[i] = *rng.pick(&INTERESTING_BYTES);
            }
            2 => {
                let i = rng.below(len + 1);
                let n = rng.below(16) + 1;
                let b = rng.bytes(n);
                v.splice(i..i, b);
            }
            3 if len > 0 => {
                let i = rng.below(len);
                let n = rng.below(len - i) + 1;
                v.drain(i..i + n.min(len - i));
            }
            4 if len > 0 => {
                let i = rng.below(len);
                let n = (rng.below(len - i) + 1).min(64);
                let dup = v[i..i + n].to_vec();
                let at = rng.below(v.len() + 1);
                v.splice(at..at, dup);
            }
            5 => {
                // Splice in part of another seed.
                let other = rng.pick(seeds);
                if !other.is_empty() {
                    let i = rng.below(other.len());
                    let n = rng.below(other.len() - i) + 1;
                    let at = rng.below(v.len() + 1);
                    v.splice(at..at, other[i..i + n].iter().copied());
                }
            }
            6 if len > 0 => v.truncate(rng.below(len)),
            7 if len >= 10 => {
                // An extreme WebSocket length: 16-bit or 64-bit form.
                let n = *rng.pick(&INTERESTING_LENGTHS);
                if rng.chance(2) {
                    v[1] = (v[1] & 0x80) | 126;
                    v[2..4].copy_from_slice(&(n as u16).to_be_bytes());
                } else {
                    v[1] = (v[1] & 0x80) | 127;
                    v[2..10].copy_from_slice(&n.to_be_bytes());
                }
            }
            8 if len > 0 => {
                // Repeat the whole input (several frames in one buffer).
                let copy = v.clone();
                v.extend_from_slice(&copy);
            }
            _ => {
                let i = rng.below(len + 1);
                v.insert(i, *rng.pick(&INTERESTING_BYTES));
            }
        }
        if v.len() > 1 << 16 {
            v.truncate(1 << 16);
        }
    }
    v
}

// ------------------------------------------------------------ seeds

fn messages() -> Vec<Vec<u8>> {
    let mut v: Vec<Vec<u8>> = [
        r#"{"type":"request","topic":"echo","id":"a1","content":{"x":[1,2.5,"s",null,true]}}"#,
        r#"{"type":"request","topic":"ping"}"#,
        r#"{"type":"request","topic":"warn","id":"w","ignore":["w1"],"content":"error"}"#,
        r#"{"type":"response","proof":"yj2odqGAjsdLgKZfZRjqP9Wq8Hi4_op9yt6nxoWmO0Y"}"#,
        r#"{"type":"reply","topic":"echo","id":"a1","status":"ok","content":{"a":1}}"#,
        r#"{"type":"reply","topic":"warn","status":"warn","error":[{"level":"warn","code":"w1","message":"m","detail":{"k":"v"}}]}"#,
        r#"{"type":"challenge","nonce":"ZGVmZ2hpamtsbW5vcHFycw"}"#,
        r#"{"type":"abort","abort":[{"code":"auth_invalid","message":"no"}]}"#,
        r#"{"type":"request","topic":"slow","content":300}"#,
        r#"{"type":"request","topic":"\u00e9\ud83d\ude00","id":"\\\"","content":"\u0000"}"#,
        r#"[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[1]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]"#,
        r#"{"type":1,"topic":[],"id":{},"ignore":"x","content":1e999}"#,
    ]
    .iter()
    .map(|s| s.as_bytes().to_vec())
    .collect();
    // The conformance cases' files: more realistic JSON.
    v.extend(
        conformance::CASE_FILES
            .iter()
            .map(|(_, text)| text.as_bytes().to_vec()),
    );
    v
}

fn frames(msgs: &[Vec<u8>]) -> Vec<Vec<u8>> {
    let mut v = Vec::new();
    for m in msgs.iter().take(10) {
        for mask in [None, Some([1, 2, 3, 4])] {
            let mut f = Vec::new();
            ws::encode(&mut f, ws::op::TEXT, m, mask);
            v.push(f);
        }
    }
    for (op, payload) in [
        (ws::op::PING, b"hi".to_vec()),
        (ws::op::PONG, Vec::new()),
        (ws::op::CLOSE, ws::close_payload(1000, "bye")),
        (ws::op::BINARY, vec![0; 200]),
        (ws::op::TEXT, vec![b'x'; 70_000]),
    ] {
        let mut f = Vec::new();
        ws::encode(&mut f, op, &payload, Some([9, 8, 7, 6]));
        v.push(f);
    }
    v
}

fn upgrade_request() -> Vec<u8> {
    ws::request("127.0.0.1:7767", "dGhlIHNhbXBsZSBub25jZQ==")
}

fn heads() -> Vec<Vec<u8>> {
    vec![
        upgrade_request(),
        b"HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: s3pPLMBiTxaQ9kYGzzhZRbK+xOo=\r\nSec-WebSocket-Protocol: rmp.1+json\r\n\r\n".to_vec(),
        b"GET / HTTP/1.1\r\nHost: x\r\n\r\n".to_vec(),
        b"POST / HTTP/1.1\r\nContent-Length: 5\r\n\r\nhello".to_vec(),
    ]
}

// ------------------------------------------------------------ failures

struct Failures {
    dir: PathBuf,
    count: usize,
}

impl Failures {
    fn new() -> Failures {
        Failures {
            dir: PathBuf::from("fuzz-failures"),
            count: 0,
        }
    }
    fn record(&mut self, target: &str, what: &str, input: &[u8]) {
        self.count += 1;
        let _ = std::fs::create_dir_all(&self.dir);
        let path = self.dir.join(format!("{target}-{}.bin", self.count));
        let _ = std::fs::write(&path, input);
        eprintln!("FOUND {target}: {what} (input saved to {})", path.display());
    }
}

// ------------------------------------------------------------ parsers

fn fuzz_parsers(seconds: u64, rng: &mut Rng) -> usize {
    let msgs = messages();
    let frms = frames(&msgs);
    let hds = heads();
    let all: Vec<Vec<u8>> = msgs.iter().chain(&frms).chain(&hds).cloned().collect();
    let mut fail = Failures::new();
    let last_panic = Arc::new(Mutex::new(String::new()));
    {
        let last = last_panic.clone();
        panic::set_hook(Box::new(move |info| {
            *last.lock().unwrap() = info.to_string();
        }));
    }
    let end = Instant::now() + Duration::from_secs(seconds);
    let mut counts = [0u64; 7];
    let names = [
        "frames",
        "upgrade",
        "response",
        "messages",
        "secrets",
        "close",
        "roundtrip",
    ];
    while Instant::now() < end {
        for _ in 0..1000 {
            let t = rng.below(names.len());
            let input = match t {
                0 | 5 => mutate_from(rng, &frms, &all),
                1 | 2 => mutate_from(rng, &hds, &all),
                3 => mutate_from(rng, &msgs, &all),
                4 => mutate_from(rng, &all, &all),
                _ => {
                    let n = rng.below(300);
                    rng.bytes(n)
                }
            };
            let masked = rng.chance(2);
            let max = *rng.pick(&[0usize, 125, 126, 65535, 65536, 1 << 20, usize::MAX]);
            let check = || -> Result<(), String> { check_one(t, &input, masked, max) };
            counts[t] += 1;
            match panic::catch_unwind(AssertUnwindSafe(check)) {
                Ok(Ok(())) => {}
                Ok(Err(why)) => fail.record(names[t], &why, &input),
                Err(_) => {
                    let why = format!("panic: {}", last_panic.lock().unwrap());
                    fail.record(names[t], &why, &input);
                }
            }
            if fail.count >= 20 {
                break;
            }
        }
        if fail.count >= 20 {
            eprintln!("stopping after 20 findings");
            break;
        }
    }
    let _ = panic::take_hook();
    let total: u64 = counts.iter().sum();
    println!(
        "parsers: {total} inputs in {seconds} s, {} finding(s)",
        fail.count
    );
    for (n, c) in names.iter().zip(counts) {
        println!("  {n:<10} {c}");
    }
    fail.count
}

/// A mutation of a seed picked from `pool`.
fn mutate_from(rng: &mut Rng, pool: &[Vec<u8>], seeds: &[Vec<u8>]) -> Vec<u8> {
    let seed = rng.below(pool.len());
    mutate(rng, &pool[seed], seeds)
}

fn check_one(target: usize, input: &[u8], masked: bool, max: usize) -> Result<(), String> {
    match target {
        // Frames, including the same frame cut short.
        0 => {
            let mut buf = input.to_vec();
            if let Ok(Some(f)) = ws::decode(&mut buf, masked, max) {
                let control = f.op & 0x08 != 0;
                if f.len > input.len() || f.payload.end > f.len || f.payload.start > f.payload.end {
                    return Err(format!(
                        "frame out of bounds: {f:?} in {} bytes",
                        input.len()
                    ));
                }
                let n = f.payload.len();
                if (control && n > 125) || (!control && n > max) {
                    return Err(format!(
                        "payload of {n} bytes passed (max {max}, control {control})"
                    ));
                }
                for cut in [f.len - 1, f.len / 2, 2] {
                    if cut < f.len {
                        let mut short = input[..cut].to_vec();
                        if !matches!(ws::decode(&mut short, masked, max), Ok(None)) {
                            return Err(format!("{cut} of {} bytes wasn't 'incomplete'", f.len));
                        }
                    }
                }
            }
        }
        // The server's side of the upgrade.
        1 => {
            if let Some(end) = ws::head_end(input) {
                if end > input.len() {
                    return Err("head_end past the input".into());
                }
                if let Ok(resp) = ws::accept(&input[..end])
                    && !resp.starts_with(b"HTTP/1.1 101 ")
                {
                    return Err("accepted without a 101".into());
                }
            } else {
                let _ = ws::accept(input);
            }
        }
        // The client's side of the upgrade.
        2 => {
            let end = ws::head_end(input).unwrap_or(input.len());
            let _ = ws::check_response(&input[..end], &input[end..], "dGhlIHNhbXBsZSBub25jZQ==");
        }
        3 => {
            let _ = msg::parse(input);
        }
        4 => {
            let text = String::from_utf8_lossy(input);
            if let Ok(secrets) = auth::parse_secrets("fuzz.secret", &text) {
                for s in &secrets {
                    if !auth::valid_secret(s.text()) {
                        return Err(format!("accepted an invalid secret {:?}", s.text()));
                    }
                }
                let _ = auth::verify(&secrets, &text, &text);
            }
            let _ = auth::valid_secret(&text);
        }
        5 => {
            let _ = ws::close_code(input);
        }
        // encode then decode gives the payload back.
        _ => {
            for (mask, masked) in [(None, false), (Some([0xde, 0xad, 0xbe, 0xef]), true)] {
                let mut buf = Vec::new();
                ws::encode(&mut buf, ws::op::BINARY, input, mask);
                match ws::decode(&mut buf, masked, usize::MAX) {
                    Ok(Some(f)) if buf[f.payload.clone()] == *input && f.len == buf.len() => {}
                    other => return Err(format!("round trip failed: {other:?}")),
                }
            }
        }
    }
    Ok(())
}

// ------------------------------------------------------------ server

fn fuzz_server(
    addr: SocketAddr,
    secret_addr: Option<SocketAddr>,
    seconds: u64,
    rng: &mut Rng,
) -> usize {
    let msgs = messages();
    let frms = frames(&msgs);
    let hds = heads();
    let all: Vec<Vec<u8>> = msgs.iter().chain(&frms).chain(&hds).cloned().collect();
    let mut fail = Failures::new();
    let targets: Vec<(SocketAddr, Option<&str>)> = std::iter::once((addr, None))
        .chain(secret_addr.map(|a| (a, Some(conformance::SECRET))))
        .collect();
    if let Some(why) = targets.iter().find_map(|&(a, s)| alive(a, s).err()) {
        eprintln!("the server doesn't answer before fuzzing: {why}");
        return 1;
    }
    let end = Instant::now() + Duration::from_secs(seconds);
    let names = ["raw", "upgrade", "frames", "partial", "flood"];
    let mut counts = [0u64; 5];
    let mut rounds = 0u64;
    while Instant::now() < end && fail.count < 5 {
        let &(target, secret) = rng.pick(&targets);
        let kind = rng.below(names.len());
        counts[kind] += 1;
        rounds += 1;
        let sent = attack(target, kind, rng, &msgs, &frms, &hds, &all);
        // Every round on a small server would be slow; check every few, and
        // always after a large or slow attack.
        if (rounds.is_multiple_of(8) || kind >= 3)
            && let Err(why) = alive(target, secret).or_else(|_| {
                std::thread::sleep(Duration::from_millis(500));
                alive(target, secret)
            })
        {
            fail.record(
                names[kind],
                &format!("server {target} stopped answering: {why}"),
                &sent,
            );
            if alive(target, secret).is_err() {
                eprintln!("the server is down; stopping");
                break;
            }
        }
    }
    println!(
        "server: {rounds} attacks in {seconds} s, {} finding(s)",
        fail.count
    );
    for (n, c) in names.iter().zip(counts) {
        println!("  {n:<8} {c}");
    }
    fail.count
}

/// One attack; returns what was sent, for the record.
#[allow(clippy::too_many_arguments)]
fn attack(
    addr: SocketAddr,
    kind: usize,
    rng: &mut Rng,
    msgs: &[Vec<u8>],
    frms: &[Vec<u8>],
    hds: &[Vec<u8>],
    all: &[Vec<u8>],
) -> Vec<u8> {
    let Ok(mut s) = TcpStream::connect_timeout(&addr, Duration::from_secs(2)) else {
        return Vec::new();
    };
    let _ = s.set_read_timeout(Some(Duration::from_millis(50)));
    let _ = s.set_write_timeout(Some(Duration::from_secs(2)));
    let mut sent = Vec::new();
    let mut send = |s: &mut TcpStream, b: &[u8]| {
        sent.extend_from_slice(b);
        let _ = s.write_all(b);
    };
    let upgrade = |s: &mut TcpStream, send: &mut dyn FnMut(&mut TcpStream, &[u8])| {
        send(s, &upgrade_request());
        let mut buf = [0u8; 4096];
        let _ = s.read(&mut buf);
    };
    match kind {
        0 => {
            let n = rng.below(4096);
            let b = rng.bytes(n);
            send(&mut s, &b);
        }
        1 => {
            let h = mutate_from(rng, hds, all);
            send(&mut s, &h);
        }
        2 => {
            upgrade(&mut s, &mut send);
            for _ in 0..1 + rng.below(6) {
                let f = if rng.chance(3) {
                    // A well-formed frame around a mutated message.
                    let mut f = Vec::new();
                    ws::encode(
                        &mut f,
                        ws::op::TEXT,
                        &mutate_from(rng, msgs, all),
                        Some([1, 2, 3, 4]),
                    );
                    f
                } else {
                    mutate_from(rng, frms, all)
                };
                send(&mut s, &f);
            }
        }
        3 => {
            upgrade(&mut s, &mut send);
            let f = rng.pick(frms).clone();
            let cut = rng.below(f.len().max(1));
            send(&mut s, &f[..cut]);
            std::thread::sleep(Duration::from_millis(rng.below(300) as u64));
        }
        _ => {
            upgrade(&mut s, &mut send);
            let mut f = Vec::new();
            ws::encode(
                &mut f,
                ws::op::TEXT,
                br#"{"type":"request","topic":"ping"}"#,
                Some([5, 6, 7, 8]),
            );
            let many: Vec<u8> = f
                .iter()
                .copied()
                .cycle()
                .take(f.len() * (100 + rng.below(400)))
                .collect();
            send(&mut s, &many);
        }
    }
    // Read whatever comes back, briefly, then drop the connection.
    let mut buf = [0u8; 65536];
    let until = Instant::now() + Duration::from_millis(100);
    while Instant::now() < until {
        match s.read(&mut buf) {
            Ok(0) => break,
            Ok(_) => {}
            Err(_) => break,
        }
    }
    sent
}

/// Whether a new client can still connect and get an answer to `ping`.
fn alive(addr: SocketAddr, secret: Option<&str>) -> Result<(), String> {
    let mut o = client::ClientOptions::new(&addr.ip().to_string(), addr.port());
    o.secret = secret.map(str::to_string);
    o.connect_timeout = Duration::from_secs(5);
    o.request_timeout = Duration::from_secs(5);
    let mut c = client::Client::connect(o).map_err(|e| e.to_string())?;
    let r = c.request("ping", None::<&()>).map_err(|e| e.to_string())?;
    if r.status != msg::Status::Ok {
        return Err(format!("ping answered {:?}", r.status));
    }
    Ok(())
}

// ------------------------------------------------------------ hostile

/// Server-to-client frames (unmasked) around the seed messages, plus
/// control frames.
fn server_frames(msgs: &[Vec<u8>]) -> Vec<Vec<u8>> {
    let mut v: Vec<Vec<u8>> = msgs
        .iter()
        .take(10)
        .map(|m| {
            let mut f = Vec::new();
            ws::encode(&mut f, ws::op::TEXT, m, None);
            f
        })
        .collect();
    for (op, payload) in [
        (ws::op::PING, b"p".to_vec()),
        (ws::op::CLOSE, ws::close_payload(1008, "go away")),
        (ws::op::BINARY, vec![7; 50]),
    ] {
        let mut f = Vec::new();
        ws::encode(&mut f, op, &payload, None);
        v.push(f);
    }
    v
}

/// A server that answers every connection wrongly, for testing clients.
/// With `drive`, the Rust client is run against it too.
fn hostile(port: u16, seconds: u64, seed: u64, drive: bool) -> usize {
    let listener = match std::net::TcpListener::bind(("127.0.0.1", port)) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("cannot listen on {port}: {e}");
            return 1;
        }
    };
    let port = listener.local_addr().map_or(port, |a| a.port());
    println!("hostile server on 127.0.0.1:{port}");
    let counter = Arc::new(std::sync::atomic::AtomicU64::new(0));
    {
        let counter = counter.clone();
        std::thread::spawn(move || {
            for conn in listener.incoming().flatten() {
                let n = counter.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                std::thread::spawn(move || {
                    hostile_conn(
                        conn,
                        Rng(seed ^ (n.wrapping_mul(0x9E37_79B9_7F4A_7C15)) | 1),
                    )
                });
            }
        });
    }
    if !drive {
        std::thread::sleep(Duration::from_secs(seconds));
        println!(
            "hostile: {} connections",
            counter.load(std::sync::atomic::Ordering::Relaxed)
        );
        return 0;
    }
    // The Rust client: every attempt must end, with a reply or an Error.
    let end = Instant::now() + Duration::from_secs(seconds);
    let (mut attempts, mut codes) = (0u64, std::collections::BTreeMap::<String, u64>::new());
    let mut found = 0;
    while Instant::now() < end {
        attempts += 1;
        let secret = attempts % 3 == 0;
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let mut o = client::ClientOptions::new("127.0.0.1", port);
            o.connect_timeout = Duration::from_secs(2);
            o.request_timeout = Duration::from_secs(2);
            o.secret = secret.then(|| conformance::SECRET.to_string());
            let r = panic::catch_unwind(AssertUnwindSafe(|| {
                client::Client::connect(o).and_then(|mut c| c.request("echo", Some(&attempts)))
            }));
            let _ = tx.send(r.map(|r| r.map(|_| ()).map_err(|e| e.code)));
        });
        match rx.recv_timeout(Duration::from_secs(15)) {
            Ok(Ok(Ok(()))) => *codes.entry("reply".into()).or_default() += 1,
            Ok(Ok(Err(code))) => *codes.entry(code.to_string()).or_default() += 1,
            Ok(Err(_)) => {
                found += 1;
                eprintln!("FOUND rust client: panic on attempt {attempts}");
            }
            Err(_) => {
                found += 1;
                eprintln!("FOUND rust client: attempt {attempts} didn't end in 15 s");
            }
        }
    }
    println!("rust client: {attempts} attempts, {found} finding(s); outcomes: {codes:?}");
    found
}

fn hostile_conn(mut s: TcpStream, mut rng: Rng) {
    let rng = &mut rng;
    let _ = s.set_read_timeout(Some(Duration::from_secs(2)));
    let _ = s.set_write_timeout(Some(Duration::from_secs(2)));
    // Read the client's upgrade request (or whatever it sends).
    let mut head = Vec::new();
    let mut buf = [0u8; 4096];
    while ws::head_end(&head).is_none() && head.len() < 16384 {
        match s.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(n) => head.extend_from_slice(&buf[..n]),
        }
    }
    let end = ws::head_end(&head).unwrap_or(head.len());
    let ok = match ws::accept(&head[..end]) {
        Ok(r) => r,
        Err(r) => r,
    };
    let msgs = messages();
    let frms = server_frames(&msgs);
    let all: Vec<Vec<u8>> = msgs.iter().chain(&frms).cloned().collect();
    let mut out = Vec::new();
    match rng.below(8) {
        0 => {
            let n = rng.below(2048) + 1;
            out.extend(rng.bytes(n));
        }
        1 => out.extend(mutate(rng, &ok, &all)),
        2 => {
            out.extend(&ok);
            for _ in 0..1 + rng.below(6) {
                out.extend(mutate_from(rng, &frms, &all));
            }
        }
        3 => {
            out.extend(&ok);
            for _ in 0..1 + rng.below(4) {
                let m = mutate_from(rng, &msgs, &all);
                ws::encode(&mut out, ws::op::TEXT, &m, None);
            }
        }
        4 => {
            // Half a frame, then nothing for a while.
            out.extend(&ok);
            let f = rng.pick(&frms).clone();
            out.extend(&f[..rng.below(f.len())]);
            let _ = s.write_all(&out);
            std::thread::sleep(Duration::from_millis(rng.below(3000) as u64));
            return;
        }
        5 => {
            // A length far beyond what follows.
            out.extend(&ok);
            out.extend([0x81, 127]);
            out.extend(rng.pick(&INTERESTING_LENGTHS).to_be_bytes());
            out.extend(b"{\"type\":");
        }
        6 => {
            // A challenge with a strange nonce, then a reply.
            out.extend(&ok);
            let n = rng.below(40);
            let nonce = String::from_utf8_lossy(&rng.bytes(n)).into_owned();
            let mut c = Vec::new();
            msg::write_challenge(&mut c, &nonce);
            ws::encode(&mut out, ws::op::TEXT, &c, None);
            ws::encode(
                &mut out,
                ws::op::TEXT,
                br#"{"type":"reply","topic":"echo","status":"ok","content":1}"#,
                None,
            );
        }
        _ => {
            // A flood of replies with random ids.
            out.extend(&ok);
            for i in 0..200 + rng.below(800) {
                let r = format!(
                    r#"{{"type":"reply","topic":"echo","id":"{i}","status":"ok","content":{i}}}"#
                );
                ws::encode(&mut out, ws::op::TEXT, r.as_bytes(), None);
            }
        }
    }
    let _ = s.write_all(&out);
    // Let the client react, then close.
    let until = Instant::now() + Duration::from_millis(500);
    while Instant::now() < until {
        match s.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(_) => {}
        }
    }
}

// ------------------------------------------------------------ main

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let flag = |name: &str| {
        args.iter()
            .position(|a| a == name)
            .and_then(|i| args.get(i + 1))
            .cloned()
    };
    let seconds: u64 = flag("--seconds").and_then(|s| s.parse().ok()).unwrap_or(60);
    let seed: u64 = flag("--seed")
        .and_then(|s| s.parse().ok())
        .unwrap_or_else(|| {
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(1, |d| d.as_nanos() as u64)
                | 1
        });
    println!("seed {seed} (repeat a run with --seed {seed})");
    let mut rng = Rng(seed);
    let found = match args.first().map(String::as_str) {
        Some("parsers") => fuzz_parsers(seconds, &mut rng),
        Some("hostile") => {
            let port: u16 = flag("--port").and_then(|p| p.parse().ok()).unwrap_or(0);
            hostile(port, seconds, seed, args.iter().any(|a| a == "--drive"))
        }
        Some("server") => {
            let parse = |s: Option<&String>| s.and_then(|a| a.parse::<SocketAddr>().ok());
            let Some(addr) = parse(args.get(1)) else {
                eprintln!(
                    "usage: rmp-fuzz server HOST:PORT [--secret-addr HOST:PORT] [--seconds N]"
                );
                std::process::exit(2);
            };
            fuzz_server(
                addr,
                parse(flag("--secret-addr").as_ref()),
                seconds,
                &mut rng,
            )
        }
        _ => {
            eprintln!(
                "usage: rmp-fuzz parsers|server|hostile ... (see the comment at the top of examples/rmp-fuzz.rs)"
            );
            std::process::exit(2);
        }
    };
    std::process::exit(if found == 0 { 0 } else { 1 });
}
