//! rmp-bench: measures what RMP's JSON-over-WebSocket design costs.
//!
//!   rmp-bench json        [--size B] [--iters N]
//!   rmp-bench latency     [--mode sleep|busy] [--tls] [--size B] [--iters N] [--addr HOST:PORT]
//!   rmp-bench throughput  [--mode sleep|busy] [--tls] [--size B] [--secs S] [--conns C] [--window W] [--addr HOST:PORT]
//!   rmp-bench server      --addr HOST:PORT [--mode sleep|busy] [--size B]
//!
//! Without --addr, latency and throughput start a server in the same
//! process on 127.0.0.1. --tls only works with that local server.

mod conn;
mod msg;
mod ws;

use conn::{Conn, Mode, TlsSetup};
use hdrhistogram::Histogram;
use std::net::{TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

const MASK: [u8; 4] = [0x37, 0xfa, 0x21, 0x3d];

struct Opts {
    cmd: String,
    mode: Mode,
    tls: bool,
    size: usize,
    iters: u64,
    secs: u64,
    conns: usize,
    window: usize,
    addr: Option<String>,
}

fn opts() -> Opts {
    let mut a = std::env::args().skip(1);
    let mut o = Opts {
        cmd: a.next().unwrap_or_else(|| usage()),
        mode: Mode::Sleep,
        tls: false,
        size: 100,
        iters: 200_000,
        secs: 5,
        conns: 1,
        window: 64,
        addr: None,
    };
    while let Some(f) = a.next() {
        let mut v = || a.next().unwrap_or_else(|| usage());
        match f.as_str() {
            "--mode" => {
                o.mode = match v().as_str() {
                    "sleep" => Mode::Sleep,
                    "busy" => Mode::Busy,
                    _ => usage(),
                }
            }
            "--tls" => o.tls = true,
            "--size" => o.size = v().parse().unwrap_or_else(|_| usage()),
            "--iters" => o.iters = v().parse().unwrap_or_else(|_| usage()),
            "--secs" => o.secs = v().parse().unwrap_or_else(|_| usage()),
            "--conns" => o.conns = v().parse().unwrap_or_else(|_| usage()),
            "--window" => o.window = v().parse().unwrap_or_else(|_| usage()),
            "--addr" => o.addr = Some(v()),
            _ => usage(),
        }
    }
    o
}

fn usage() -> ! {
    eprintln!("usage: see the comment at the top of src/main.rs");
    std::process::exit(3)
}

fn main() {
    let o = opts();
    match o.cmd.as_str() {
        "json" => json(&o),
        "latency" => latency(&o),
        "throughput" => throughput(&o),
        "server" => {
            let addr = o.addr.clone().unwrap_or_else(|| usage());
            let l = TcpListener::bind(&addr).expect("bind");
            eprintln!("serving on {addr}");
            accept_loop(l, o.mode, None, Arc::new(msg::content_of_size(o.size)));
        }
        _ => usage(),
    }
}

// ---------------------------------------------------------------- server

fn accept_loop(l: TcpListener, mode: Mode, tls: Option<Arc<TlsSetup>>, content: Arc<Vec<u8>>) {
    for s in l.incoming() {
        let Ok(sock) = s else { continue };
        let (tls, content) = (tls.clone(), content.clone());
        std::thread::spawn(move || match serve(sock, mode, tls, content) {
            Err(e)
                if !matches!(
                    e.kind(),
                    std::io::ErrorKind::ConnectionReset | std::io::ErrorKind::BrokenPipe
                ) =>
            {
                eprintln!("server: {e}")
            }
            _ => {}
        });
    }
}

/// Answer every request with an `ok` reply carrying `content`. Replies to
/// all requests found in one read go out in one write.
fn serve(
    sock: TcpStream,
    mode: Mode,
    tls: Option<Arc<TlsSetup>>,
    content: Arc<Vec<u8>>,
) -> std::io::Result<()> {
    let mut conn = Conn::new(sock, tls.map(|t| t.server_conn()), mode)?;
    let mut rbuf = ws::accept(&mut conn)?;
    conn.start()?;
    let (mut wbuf, mut reply, mut chunk) = (
        Vec::with_capacity(65536),
        Vec::with_capacity(4096),
        vec![0u8; 65536],
    );
    let mut off = 0;
    loop {
        while let Some((used, s, e)) = ws::parse_frame(&mut rbuf[off..]) {
            let payload = &rbuf[off + s..off + e];
            let env = msg::parse(payload).map_err(std::io::Error::other)?;
            reply.clear();
            msg::write_reply(&mut reply, env.topic.unwrap_or(""), env.id, Some(&content));
            ws::write_frame(&mut wbuf, &reply, None);
            off += used;
        }
        rbuf.drain(..off);
        off = 0;
        if !wbuf.is_empty() {
            conn.send(&wbuf)?;
            wbuf.clear();
        }
        let n = conn.recv(&mut chunk)?;
        if n == 0 {
            return Ok(());
        }
        rbuf.extend_from_slice(&chunk[..n]);
    }
}

// ---------------------------------------------------------------- client

/// Connect to `--addr`, or to a server started here.
fn connect(o: &Opts) -> (Vec<Conn>, Vec<Vec<u8>>) {
    let tls = o.tls.then(|| Arc::new(TlsSetup::new()));
    let addr = match &o.addr {
        Some(a) => a.clone(),
        None => {
            let l = TcpListener::bind("127.0.0.1:0").unwrap();
            let a = l.local_addr().unwrap().to_string();
            let (mode, tls, content) =
                (o.mode, tls.clone(), Arc::new(msg::content_of_size(o.size)));
            std::thread::spawn(move || accept_loop(l, mode, tls, content));
            a
        }
    };
    let mut conns = Vec::new();
    let mut rests = Vec::new();
    for _ in 0..o.conns {
        let sock = TcpStream::connect(&addr).expect("connect");
        let mut c = Conn::new(sock, tls.as_ref().map(|t| t.client_conn()), o.mode).expect("tls");
        let rest = ws::connect(&mut c, "localhost").expect("upgrade");
        c.start().unwrap();
        conns.push(c);
        rests.push(rest);
    }
    (conns, rests)
}

struct Client {
    conn: Conn,
    rbuf: Vec<u8>,
    chunk: Vec<u8>,
    wbuf: Vec<u8>,
    req: Vec<u8>,
    id: String,
    counter: u64,
}

impl Client {
    fn new(conn: Conn, rest: Vec<u8>) -> Client {
        Client {
            conn,
            rbuf: rest,
            chunk: vec![0u8; 65536],
            wbuf: Vec::with_capacity(65536),
            req: Vec::with_capacity(256),
            id: String::with_capacity(32),
            counter: 0,
        }
    }

    /// Queue one request (generated id, as the libraries would).
    fn queue(&mut self) {
        self.counter += 1;
        msg::write_id(&mut self.id, "MAST", self.counter, 'A');
        self.req.clear();
        msg::write_request(&mut self.req, "status", &self.id, None);
        ws::write_frame(&mut self.wbuf, &self.req, Some(MASK));
    }

    fn flush(&mut self) {
        if !self.wbuf.is_empty() {
            self.conn.send(&self.wbuf).expect("send");
            self.wbuf.clear();
        }
    }

    /// Read until at least one reply is complete; parse every complete
    /// reply's envelope. Returns how many there were.
    fn replies(&mut self) -> usize {
        loop {
            let mut off = 0;
            let mut count = 0;
            while let Some((used, s, e)) = ws::parse_frame(&mut self.rbuf[off..]) {
                let env = msg::parse(&self.rbuf[off + s..off + e]).expect("reply");
                assert_eq!(env.kind, "reply");
                assert_eq!(env.status, Some("ok"));
                off += used;
                count += 1;
            }
            self.rbuf.drain(..off);
            if count > 0 {
                return count;
            }
            let n = self.conn.recv(&mut self.chunk).expect("recv");
            assert!(n > 0, "server closed");
            self.rbuf.extend_from_slice(&self.chunk[..n]);
        }
    }
}

fn describe(o: &Opts) -> String {
    let tls = if o.tls {
        format!("TLS 1.3 ({})", conn::provider_name())
    } else {
        "no TLS".into()
    };
    let at = o
        .addr
        .as_deref()
        .unwrap_or("in-process server on 127.0.0.1");
    format!("mode={:?}, {tls}, reply content {} B, {at}", o.mode, o.size)
}

fn latency(o: &Opts) {
    let (mut conns, mut rests) = connect(o);
    let mut c = Client::new(conns.remove(0), rests.remove(0));
    let mut h = Histogram::<u64>::new_with_bounds(1, 60_000_000_000, 3).unwrap();
    let warm = o.iters / 10;
    for i in 0..warm + o.iters {
        c.queue();
        let t = Instant::now();
        c.flush();
        let n = c.replies();
        let ns = t.elapsed().as_nanos() as u64;
        assert_eq!(n, 1);
        if i >= warm {
            h.record(ns.max(1)).unwrap();
        }
    }
    println!(
        "latency: round trip, one request at a time; {}",
        describe(o)
    );
    println!("  samples {}", h.len());
    for (label, q) in [
        ("p50", 0.5),
        ("p90", 0.9),
        ("p99", 0.99),
        ("p99.9", 0.999),
        ("p99.99", 0.9999),
    ] {
        println!(
            "  {label:<7} {:>9.2} µs",
            h.value_at_quantile(q) as f64 / 1000.0
        );
    }
    println!("  max     {:>9.2} µs", h.max() as f64 / 1000.0);
    println!("  mean    {:>9.2} µs", h.mean() / 1000.0);
}

fn throughput(o: &Opts) {
    let (conns, rests) = connect(o);
    let total = Arc::new(AtomicU64::new(0));
    let stop = Arc::new(AtomicBool::new(false));
    let mut threads = Vec::new();
    for (conn, rest) in conns.into_iter().zip(rests) {
        let (total, stop, window) = (total.clone(), stop.clone(), o.window);
        threads.push(std::thread::spawn(move || {
            let mut c = Client::new(conn, rest);
            for _ in 0..window {
                c.queue();
            }
            c.flush();
            let mut done = 0u64;
            while !stop.load(Ordering::Relaxed) {
                let n = c.replies();
                done += n as u64;
                for _ in 0..n {
                    c.queue();
                }
                c.flush();
            }
            total.fetch_add(done, Ordering::Relaxed);
        }));
    }
    let start = Instant::now();
    std::thread::sleep(Duration::from_secs(o.secs));
    stop.store(true, Ordering::Relaxed);
    for t in threads {
        let _ = t.join();
    }
    let secs = start.elapsed().as_secs_f64();
    let n = total.load(Ordering::Relaxed) as f64;
    println!(
        "throughput: {} connection(s), {} requests in flight each; {}",
        o.conns,
        o.window,
        describe(o)
    );
    println!(
        "  replies {:.0} in {secs:.2} s = {:.0} per second",
        n,
        n / secs
    );
}

// ---------------------------------------------------------------- JSON only

fn json(o: &Opts) {
    let content = msg::content_of_size(o.size);
    let mut req = Vec::new();
    msg::write_request(&mut req, "status", "MAST00000001A", None);
    let mut reply = Vec::new();
    msg::write_reply(&mut reply, "status", Some("MAST00000001A"), Some(&content));
    let n = o.iters.max(1_000_000);

    // Server: parse a request's envelope, write a reply.
    let mut out = Vec::with_capacity(4096);
    let t = Instant::now();
    for _ in 0..n {
        let env = msg::parse(std::hint::black_box(&req)).unwrap();
        out.clear();
        msg::write_reply(&mut out, env.topic.unwrap(), env.id, Some(&content));
        std::hint::black_box(&out);
    }
    let server = t.elapsed().as_nanos() as f64 / n as f64;

    // Client: make an id, write a request, parse a reply's envelope.
    let (mut id, mut out) = (String::with_capacity(32), Vec::with_capacity(256));
    let t = Instant::now();
    for i in 0..n {
        msg::write_id(&mut id, "MAST", i, 'A');
        out.clear();
        msg::write_request(&mut out, "status", &id, None);
        std::hint::black_box(&out);
        let env = msg::parse(std::hint::black_box(&reply)).unwrap();
        std::hint::black_box(env.content);
    }
    let client = t.elapsed().as_nanos() as f64 / n as f64;

    println!(
        "json: per message, reply content {} B (request {} B, reply {} B)",
        o.size,
        req.len(),
        reply.len()
    );
    println!("  server (parse request, write reply)        {server:>7.1} ns");
    println!("  client (make id, write request, parse reply) {client:>5.1} ns");
}
