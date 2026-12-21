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
changes on the `rmp` branch.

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
- Results so far are from macOS, which is not the low-latency target.
  The numbers that matter come from a tuned Linux machine.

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
