# rmp-bench

A benchmark prototype for RMP, the rata messaging protocol. It measures
what the settled design costs before the real implementation is written:

- WebSocket framing and the upgrade handshake (subprotocol `rmp.1+json`),
  written by hand, as the real code will be.
- Envelope-first JSON: `type`, `topic`, `id`, `status` are read; `content`
  is kept as raw bytes. Replies are written straight into a buffer.
- Optional TLS 1.3 with rustls, on `aws-lc-rs` (default, the choice for
  rata) or `ring` (rustls marks it deprecated: no post-quantum key exchange).
- Two ways to wait: `sleep` (blocking sockets) or `busy` (non-blocking
  sockets, spinning).

It is a standalone package, not part of the rata build. The `RMP bench`
workflow (`.github/workflows/bench.yml`) runs it on Linux when this folder
changes on `main`, or when run by hand.

## Running

```sh
cargo build --release                                     # aws-lc-rs (needs cmake)
cargo build --release --no-default-features --features ring --target-dir target-ring

target/release/rmp-bench json        [--size B]
target/release/rmp-bench latency     [--mode sleep|busy] [--tls] [--size B] [--iters N]
target/release/rmp-bench throughput  [--mode sleep|busy] [--tls] [--size B] [--secs S] [--conns C] [--window W]

# between two machines (no TLS):
target/release/rmp-bench server --addr 0.0.0.0:7767        # on one
target/release/rmp-bench latency --addr host:7767          # on the other
```

`--size` is the reply's `content` size in bytes (default 100). `--window`
is how many requests each connection keeps waiting (default 64).

## Limits of the prototype

- The server uses a thread per connection with blocking or spinning reads,
  not the planned single event-loop thread. For one connection the waiting
  cost is the same kind (one system call and, in `sleep` mode, a wake-up).
- `latency` reports round trips; one way is roughly half.
- Both result sets below are from one machine talking to itself. The
  numbers that matter in the end come from two tuned Linux machines.

## Results: Apple M1 Pro, macOS, loopback, 2026-12-20

JSON only, per message (100 B reply content):

| Side | Work | Time |
|---|---|---|
| Server | parse request envelope, write reply | 119 ns |
| Client | make id, write request, parse reply envelope | 236 ns |

With 1000 B of reply content the client side takes 513 ns: even unparsed,
`content` is scanned once to find where it ends.

Round trip, one request at a time (100 B reply content):

| Mode | p50 | p99 | p99.9 | max |
|---|---|---|---|---|
| sleep, no TLS | 16.5 µs | 58.7 µs | 131 µs | 2.5 ms |
| sleep, TLS (ring) | 18.4 µs | 57.5 µs | 97 µs | 0.8 ms |
| sleep, TLS (aws-lc-rs) | 18.8 µs | 55.4 µs | 87 µs | 0.2 ms |
| busy, no TLS | 31.3 µs | 98.3 µs | 144 µs | 1.4 ms |

Throughput, replies per second (100 B reply content, `sleep`):

| Setup | No TLS | TLS (ring) | TLS (aws-lc-rs) |
|---|---|---|---|
| 1 connection, 1 waiting | 57 k | | |
| 1 connection, 16 waiting | 619 k | | |
| 1 connection, 64 waiting | 1.24 M | 1.02–1.18 M | 1.13–1.15 M |
| 1 connection, 256 waiting | 1.89 M | | |
| 4 connections, 64 waiting | 3.46 M | 3.20 M | |
| 1 connection, 64 waiting, 1000 B content | 884 k | 781 k | 733 k |

Busy polling was slower than sleeping on macOS (31 µs round trip, 777 k/s),
likely because each spin is a system call and the spinning threads compete
with the kernel's loopback work. It needs measuring on Linux with pinned
cores before drawing conclusions.

## Results: GitHub Actions, Linux, loopback, 2026-12-20

A shared 4-vCPU virtual machine (AMD EPYC 9V74, kernel 7.0, Azure), not
tuned. TLS uses aws-lc-rs.

JSON only, per message (100 B reply content): server 163 ns, client 332 ns
(566 ns with 1000 B content).

Round trip, one request at a time (100 B reply content):

| Mode | p50 | p99 | p99.9 | p99.99 | max |
|---|---|---|---|---|---|
| sleep, no TLS | 23.4 µs | 35.8 µs | 43.4 µs | 116 µs | 377 µs |
| sleep, TLS | 25.2 µs | 38.7 µs | 47.7 µs | 75 µs | 503 µs |
| busy, no TLS | 9.6 µs | 15.3 µs | 22.4 µs | 26.6 µs | 158 µs |
| busy, TLS | 11.3 µs | 17.6 µs | 24.1 µs | 30.1 µs | 168 µs |

Throughput, replies per second (100 B reply content):

| Setup | Replies/s |
|---|---|
| sleep, 1 connection, 1 waiting | 39 k |
| sleep, 1 connection, 16 waiting | 471 k |
| sleep, 1 connection, 64 waiting | 1.00 M |
| sleep, 1 connection, 256 waiting | 1.45 M |
| busy, 1 connection, 64 waiting | 1.30 M |
| sleep, 2 connections, 64 waiting | 1.73 M |
| sleep, 1 connection, 64 waiting, TLS | 884 k |
| sleep, 1 connection, 64 waiting, 1000 B content | 706 k |
| sleep, 1 connection, 64 waiting, 1000 B content, TLS | 637 k |

On Linux, unlike macOS, busy polling more than halves the round trip and
tightens the tail: p99.99 drops from 116 µs to 27 µs.
