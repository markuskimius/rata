# 95. The RMP protocol

<!-- nav -->
[← 94. REX error codes](rex-errors.md) · [Contents](../README.md) · [96. RMP errors a client sees →](rmp-errors.md)
<!-- /nav -->

**Status: draft.** This describes protocol version 1, which rata and the
RMP libraries implement. Details may still change before rata 1.0.

This is the wire format, for people writing or debugging an RMP library.
What RMP is, without the wire details, is
[Part III](../rmp/README.md); to write programs that use RMP, start with
[Part IV](../develop/README.md).

RMP is a client-server protocol: JSON messages over WebSocket over TCP.
On top of one connection it can carry several application protocols.
Version 1 defines one, **request/reply**: a client sends a request on a
topic and the server answers it with a reply. A client may send many
requests over one connection without waiting, and the replies may come
back in any order.

Libraries for RMP exist for C, C++, Rust, Python, Java, and JavaScript. rata's own services, starting with the monitor, are RMP
servers, and the `rmp` command is a client. How a rata install configures
RMP (ports, certificates, secrets) is in
[`service.toml`](service-toml.md#rmp-settings).

Contents:

- [Connections](#connections)
- [Messages](#messages)
- [Authentication](#authentication)
- [Requests and replies](#requests-and-replies)
- [Issues](#issues)
- [Error codes](#error-codes)
- [Built-in topics](#built-in-topics)
- [The `status` topic](#the-status-topic)
- [Generated ids](#generated-ids)
- [Limits](#limits)
- [Reserved for later](#reserved-for-later)

## Connections

| | |
|---|---|
| Transport | TCP. The default port is **7767**. |
| Encryption | TLS 1.3, on by default. A service or client can turn it off (`cert = false`). |
| Framing | WebSocket (RFC 6455), path `/` |
| Subprotocol | `rmp.1+json`: RMP version 1, JSON encoding. The client must offer it, and the server confirms it. |
| Frames | Text frames only, one complete JSON message per frame. Compression (`permessage-deflate`) is not used. |
| Keeping alive | WebSocket ping and pong frames, every 30 seconds while idle. |

A binary frame is a protocol error: the server closes the connection with
WebSocket close code `1003`.

### Close codes

The standard WebSocket codes are used where they fit:

| Code | Meaning |
|---|---|
| 1000 | Normal close |
| 1001 | The server is stopping |
| 1002 | WebSocket protocol error |
| 1003 | Binary frame received |
| 1007 | A frame isn't valid UTF-8 or valid JSON |
| 1008 | Policy violation |
| 1009 | Message larger than `max_message` |
| 1011 | Internal server error |
| **4001** | Authentication failed |
| **4002** | Handshake timeout: a required `response` didn't arrive in time |
| **4003** | In a cluster: the node left PRIMARY, and the client wanted the primary |

When the server closes a connection because of a problem, it first sends
an [`abort`](#abort) message saying why.

### Nodes

In a [cluster](../design/cluster.md), a server that follows its node's
state says so in its upgrade response, and a client says which node's
copy of the service it wants in its upgrade request:

| Header | In | Value |
|---|---|---|
| `Rmp-Node` | the server's response (101 or 421) | `cluster=PRICES; node=NY1; state=PRIMARY; epoch=7`: the node's state and epoch |
| `Rmp-Node-Want` | the client's request | `primary`, `local`, or `any`. Without it, the server serves the client whatever its node's state |
| `Rmp-Primary` | a 421 response | The node that is PRIMARY, when the server knows it |

A server whose node isn't PRIMARY (or doesn't know its state yet)
answers a client that wants `primary` with `421 Misdirected Request`, the
reason in the body; any other value of `Rmp-Node-Want` than these three
gets `400 Bad Request`. A client that wants the primary also refuses a
server whose `Rmp-Node` says another state, or an epoch lower than one it
has seen (a stale primary), and tries the next place it knows. A server
that follows no node sends no `Rmp-Node` and ignores `Rmp-Node-Want`.

When its node leaves PRIMARY, such a server ends the connections of the
clients that wanted the primary: an `abort` with `not_primary`, then close
code 4003. Their libraries reconnect to the new primary.

## Messages

Every message is a JSON object with a `type` field. The type alone says
which protocol the message belongs to and which way it travels:

| Type | Direction | Purpose |
|---|---|---|
| [`challenge`](#challenge-and-response) | server → client | Asks the client to prove it holds a secret |
| [`response`](#challenge-and-response) | client → server | The proof |
| [`request`](#requests-and-replies) | client → server | Asks for something on a topic |
| [`reply`](#requests-and-replies) | server → client | The answer to a request |
| [`abort`](#abort) | server → client | A fatal problem; the connection closes next |

Rules for every message:

- **Field order.** Senders write `type` first, then `topic`, then `id`,
  then the type's other fields, and `content` last. Receivers must accept
  fields in any order.
- **Unknown fields are ignored**, so newer peers can talk to older ones.
- **An unknown `type`**, or one a client may not send, makes the server send
  an `abort` (`unknown_type`) and close with 1008.
- **The payload** of a message, whatever its type, is in `content`.

## Authentication

A service may require clients to prove they hold a **secret**, a shared
random value both ends have a copy of. The secret itself never travels
over the network, even inside TLS: the client proves it holds it by
answering a one-time challenge.

### Challenge and response

If, and only if, the service accepts secrets, the server's first message
on a connection is a `challenge`:

```json
{"type":"challenge","nonce":"ZGVmZ2hpamtsbW5vcHFycw"}
```

The client answers with a `response`:

```json
{"type":"response","proof":"yj2odqGAjsdLgKZfZRjqP9Wq8Hi4_op9yt6nxoWmO0Y"}
```

| Field | Value |
|---|---|
| `nonce` | 16 random bytes, base64url without padding (22 characters). New for every connection. |
| `proof` | HMAC-SHA256, keyed with the secret's text, of the nonce's text; base64url without padding (43 characters). |

The server sends the challenge together with its WebSocket upgrade
response. A client that has a secret waits up to one second for it; if none
comes, the service doesn't want a secret, and the client goes on without
one. A client without a secret doesn't wait.

The client may send its first requests right after the `response`, without
waiting. The server checks the response first and handles the requests
that follow only if it was valid.

- **Success is silent.** There is no acknowledgment.
- **A wrong proof**: the server sends `abort` with `auth_invalid` and
  closes the connection (code 4001).
- **No response**, when the service requires one: any request gets an
  `abort` with `auth_required` (code 4001). A connection that sends
  nothing within 5 seconds is closed with code 4002.
- **A service that accepts no secrets** sends no challenge, and clients
  send no response.

### Secrets

A secret is a line of text in a `.secret` file: `rmp1_` followed by 32
random bytes in base64url without padding. `rata secret FILE` creates one.

```
# created 2026-12-13 10:20:44 -0500
rmp1_AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8
```

- Blank lines and lines starting with `#` are ignored.
- A server accepts any secret in the file. A client proves the **first**
  one. That lets a secret be replaced without an outage: add the new one
  as the first line, copy the file everywhere, then remove the old one.

### Test vector

| | |
|---|---|
| Secret | `rmp1_AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8` |
| Nonce | `ZGVmZ2hpamtsbW5vcHFycw` |
| Proof | `yj2odqGAjsdLgKZfZRjqP9Wq8Hi4_op9yt6nxoWmO0Y` |

## Requests and replies

```json
→ {"type":"request","topic":"status","id":"MAST00000001A","content":{"host":false}}
← {"type":"reply","topic":"status","id":"MAST00000001A","status":"ok","content":{…}}
```

### `request`

| Field | | Meaning |
|---|---|---|
| `topic` | required | What is asked for. See [topic names](#topic-names). |
| `id` | optional | Any string up to 128 bytes, chosen by the client |
| `ignore` | optional | Warning codes to ignore. See [warnings](#warnings-and-ignore). |
| `content` | optional | The request's arguments: any JSON value |

### `reply`

| Field | | Meaning |
|---|---|---|
| `topic` | | Copied from the request. Missing only if the request had none. |
| `id` | | Copied from the request, if it had one |
| `status` | always | `ok`, `warn`, or `error` |
| `content` | only if `status` is `ok`; optional | The result: any JSON value |
| `error` | only if `status` is `warn` or `error`; required | A list of [issues](#issues), at least one |

`status` means:

| `status` | The request was… |
|---|---|
| `ok` | carried out |
| `warn` | **not** carried out, because of warnings. Sending it again with those warnings in `ignore` carries it out. |
| `error` | not carried out, and can't be overridden |

### Matching replies to requests

- Every request gets exactly one reply.
- Replies may arrive in any order.
- The server copies `topic` and `id` into the reply and gives `id` no other
  meaning. It doesn't check that ids are unique. Telling replies apart is
  the client's job: requests waiting at the same time need different
  topics or different ids.

### Warnings and `ignore`

A service can turn a request down with **warnings**: problems that a
client may decide to override, such as a query much larger than usual.
Warnings are only ever reported in a reply whose `status` is `warn` or
`error`; a reply with `status` `ok` never carries any.

```json
→ {"type":"request","topic":"history","id":"MAHI00000003A",
   "content":{"from":"2026-01-01","to":"2026-12-20","metric":"cpu.pct"}}
← {"type":"reply","topic":"history","id":"MAHI00000003A","status":"warn",
   "error":[{"level":"warn","code":"large_range","message":"range spans 354 days; the soft limit is 90"},
            {"level":"warn","code":"large_result","message":"about 1,020,000 samples; the soft limit is 100,000"}]}

→ {"type":"request","topic":"history","id":"MAHI00000004A","ignore":["large_range","large_result"],
   "content":{"from":"2026-01-01","to":"2026-12-20","metric":"cpu.pct"}}
← {"type":"reply","topic":"history","id":"MAHI00000004A","status":"ok","content":{"samples":[…]}}
```

- `ignore` names warning **codes**. It ignores every warning with that code.
- It has no effect on errors, and codes in it that don't come up are unused.
- The server keeps nothing between attempts. A resubmitted request is a
  new request, checked again from the start, so a new warning still stops
  it.
- The reply lists everything left after `ignore`: every error and every
  warning not ignored, errors first. A client sees all of it at once.

(`history` is an example topic, not one rata offers yet.)

### Topic names

Topic names are letters, digits, and `_`, case-sensitive, up to 128 bytes.
Topics belong to a service: two services can each have a `status` topic.
The [built-in topics](#built-in-topics) are reserved.

## Issues

The `error` list in a reply holds **issues**:

| Field | | Meaning |
|---|---|---|
| `level` | required | `warn` (can be ignored with `ignore`) or `error` (can't) |
| `code` | required | What went wrong, as a stable identifier. See [error codes](#error-codes). |
| `message` | required | A description for people. It may change between versions. |
| `detail` | optional | More information: any JSON value |

```json
← {"type":"reply","topic":"history","id":"MAHI00000005A","status":"error",
   "error":[{"level":"error","code":"invalid_content","message":"'to' is before 'from'","detail":{"field":"to"}},
            {"level":"warn","code":"large_range","message":"range spans 354 days; the soft limit is 90"}]}
```

### `abort`

A problem that isn't about any one request, or that ends the connection,
is sent as an `abort`. The server closes the connection right after it.
Nothing in an abort can be ignored.

```json
← {"type":"abort","abort":[{"code":"auth_invalid","message":"no secret matches the response"}]}
```

| Field | Meaning |
|---|---|
| `abort` | A list of `{code, message}` |

## Error codes

Codes are single identifiers and never change; messages are for people.
A service uses these codes only with these meanings, and chooses its own
codes for anything else.

Sent in a `reply`:

| Code | When |
|---|---|
| `invalid_message` | A required field is missing or has the wrong type, for example a request without `topic` |
| `unknown_topic` | The service has no such topic |
| `invalid_content` | `content` doesn't fit the topic |
| `busy` | More than `max_inflight` requests are waiting on this connection |
| `handler_failed` | The service failed unexpectedly while handling the request |
| `not_primary` | In a cluster: the topic is served only on the PRIMARY node, and this node isn't it |

Sent in an `abort`:

| Code | When |
|---|---|
| `auth_required` | The service requires a secret, and no `response` was sent |
| `auth_invalid` | The `response` matches no secret |
| `invalid_json` | A frame isn't valid JSON |
| `unknown_type` | A message has an unknown `type` |
| `too_large` | A message is larger than `max_message` |
| `shutdown` | The service is stopping |
| `not_primary` | In a cluster: the node left PRIMARY, and the client wanted the primary |

Reported by client libraries; never sent over the network:

| Code | When |
|---|---|
| `connect_failed` | The connection couldn't be made |
| `untrusted_cert` | The server's certificate isn't signed by a trusted authority |
| `cert_name` | The certificate doesn't name the host connected to |
| `timeout` | No reply within the request timeout |
| `tls_mismatch` | One end uses TLS and the other doesn't |
| `closed` | The server closed the connection without an `abort` |
| `invalid_status` | A `status` reply's content has no valid `level` (see [the `status` topic](#the-status-topic)) |
| `not_primary` | In a cluster: the server refused the upgrade (421), or said it isn't the primary or is a stale one |
| `no_primary` | In a cluster: no place serves the service as the primary, or no new primary was found within `reconnect_timeout` |

## Built-in topics

Every RMP service answers these. A service can't define its own topics
with these names, and new built-in topics are only added in a new protocol
version.

| Topic | `content` sent | `content` returned |
|---|---|---|
| `info` | none | `service`, `server` (program and version), `max_message`, `max_inflight`, `topics` |
| `ping` | none | none |

```json
→ {"type":"request","topic":"info"}
← {"type":"reply","topic":"info","status":"ok","content":{"service":"RATA_MONITOR",
     "server":"rata-monitor 0.10.0","max_message":1048576,"max_inflight":64,
     "topics":["info","ping","status"]}}
```

## The `status` topic

`status` is not a built-in topic: it is a rata convention that any service
may follow. A service that offers it takes no content and returns an
object with at least these fields, next to any of its own:

| Field | Value |
|---|---|
| `level` | `ok`, `warn`, or `error`: how the service judges its own health |
| `summary` | One line for people: what is wrong, worst first, or a short "all is well" |

```json
→ {"type":"request","topic":"status","id":"MAST00000001A"}
← {"type":"reply","topic":"status","id":"MAST00000001A","status":"ok",
     "content":{"level":"warn","summary":"price feed 4s behind","lag_ms":4120}}
```

The reply's `status` is `ok` whatever the `level`: the request was carried
out, and the service's health is in the content. rata-monitor asks every
local service with a port for its `status` at each sample (the
`service.status` check): a service that answers `unknown_topic` isn't
judged; one that can't be reached, or whose content has no valid `level`,
is an `error`.

Every RMP library has helpers for it: a server registers a handler that
returns a status (Rust `Topics::add_status`, C `rmp_server_status`, C++
`Server::status`, and `server.status` in Python, JavaScript, and Java), and
a client asks with `status()`, which fails with `unknown_topic` when the
service offers none and `invalid_status` when the content has no valid
`level`. The status type is `ServiceStatus` everywhere (C:
`rmp_service_status`), so it can't be confused with a reply's `status`.

`rata status -v` asks every running local service with a port, and every
remote service, for its `status` and shows the level and summary.

rata's own services offer it:

- The monitor (`RATA_MONITOR`): the same document as `rata mon --json`,
  for all services; `level` is the system status. The monitor builds it
  after each sample and brings its time-dependent parts (`age_secs`,
  `fresh`, `level`, `summary`) up to date once a second, so a reply costs
  no more than copying it.
- The scheduler (`RATA_CRON`): the same document as `rata job --json`, for
  every job in the `cron.toml` it loaded; `level` is the worst job level.
  It rebuilds it from the job state files once a second.

## Generated ids

The protocol accepts any `id`. The RMP libraries generate ids of this
shape by default:

| Part | Length | Default |
|---|---|---|
| prefix | 4 characters | The first two letters or digits of the user account and of the topic, in capitals, padded with `X` |
| counter | 8 or more digits | Counts from `00000001` each time the process starts; shared by all its connections. It grows past 8 digits instead of wrapping. |
| partition | 1 character | `A` by default. A backup instance that takes over uses `B`, a third `C`, and so on. Set by the program, by `rmp test --partition`, or by `RMP_PARTITION`. |

For example, user `mark` asking for `status`: `MAST00000001A`.

The prefix is a placeholder default and may change. Nothing should read
meaning from it.

## Limits

| Limit | Default | When exceeded |
|---|---|---|
| `max_message` | 1 MB | `abort` with `too_large`, close code 1009 |
| `max_inflight` | 64 requests waiting per connection | The extra request gets a reply with `busy` |
| Response wait | 5 seconds | Close code 4002 |

Services configure these in `service.toml`.

## Reserved for later

- **Binary encoding.** A future subprotocol `rmp.1+bin` may carry the same
  messages in binary. These numbers are reserved for the message types:
  `challenge` 1, `response` 2, `abort` 3, `request` 16, `reply` 17.
- **Tapping** (watching a service's traffic) will be its own protocol.

## Conformance

`dev/conformance/` holds scripted exchanges every server must pass, and
`rmp conformance` plays them against any server; see its README.

<!-- nav -->
[← 94. REX error codes](rex-errors.md) · [Contents](../README.md) · [96. RMP errors a client sees →](rmp-errors.md)
<!-- /nav -->
