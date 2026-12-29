# RMP conformance suite

Scripted exchanges that every RMP server must pass, whatever language it is
written in. The protocol is in [`docs/reference/rmp-protocol.md`](../../docs/reference/rmp-protocol.md); where the
two disagree, the spec wins and the suite has a bug.

```sh
rmp conformance HOST:PORT --secret-addr HOST:PORT2    # test a server
rmp conformance-server --port 7780                     # serve 7780 and 7781, to test a client
```

`rmp conformance` exits 0 when every case passes, 2 when one fails, and 3
when it couldn't run. `--case TEXT` runs only the cases whose name contains
`TEXT`.

## Testing a server

Run two instances of the server under test, on this machine (the suite
connects without TLS, which servers allow from loopback):

| | Open server | Secret server |
|---|---|---|
| Secrets | none | accepts the conformance secret, below |
| `max_message` | 65536 | 65536 |
| `max_inflight` | 4 | 4 |
| Handshake timeout | (any) | 2 seconds |

Both offer these topics, besides the built-in `info` and `ping`:

| Topic | Behavior |
|---|---|
| `echo` | Replies `ok` with the request's `content`, or no content if there was none |
| `warn` | Warns `w1`; if the content is `"error"`, also errors `e1`. When nothing is left after `ignore`, replies `ok` with content `"done"` |
| `slow` | A slow handler (it must not hold up other requests): waits the content's number of milliseconds, then replies `ok` with that number. Only these count toward `max_inflight` in the Rust server; a server may count others too |
| `fail` | Fails unexpectedly (throws, panics), so the server replies `handler_failed` |

The conformance secret is the test vector in `docs/reference/rmp-protocol.md`:

```
rmp1_AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8
```

`rmp conformance-server` is the Rust reference server set up this way.

## Testing a client

Run `rmp conformance-server` and use the client against it: `echo` for
round trips, `slow` and `echo` together for replies out of order, `warn`
with and without `ignore`, `fail` for errors, and the secret port with the
conformance secret (and with a wrong one) for the challenge.

For a library's `status` helper, the open port also answers `status` (it
is not a conformance topic, and servers under test need not offer it):

```json
{"level": "warn", "summary": "conformance server status", "answer": 42}
```

The secret port doesn't offer it, so asking there gives `unknown_topic`.

## Case format

`cases/*.json` each hold a list of cases:

```json
{
  "name": "unknown_topic",
  "description": "An unknown topic is an error reply that repeats the topic.",
  "server": "open",
  "steps": [
    {"send": {"type": "request", "topic": "nope", "id": "1"}},
    {"expect": {"type": "reply", "topic": "nope", "id": "1", "status": "error",
                "error": [{"level": "error", "code": "unknown_topic", "message": "$string"}]}}
  ]
}
```

`server` is `open` or `secret`. A case with `upgrade` instead of `steps`
checks the HTTP answer to a special upgrade request: `{"subprotocol": null,
"expect_status": 400}` offers no subprotocol, and `{"plain_http": true,
"expect_status": 426}` sends a plain GET, and `"headers": ["Rmp-Node-Want:
primary"]` adds header lines. Otherwise the runner upgrades first
and then runs the steps in order:

| Step | Does |
|---|---|
| `{"send": MESSAGE}` | Send a JSON message as a text frame |
| `{"send_text": "TEXT"}` | Send text as is (to send malformed JSON) |
| `{"send_text_repeat": {"text": " ", "count": 70000}}` | Send a long text frame |
| `{"send_frame": {"opcode": 2, "payload": "x", "fin": true, "mask": true, "close_code": 1000}}` | Send any frame; every field but `opcode` is optional |
| `{"send_response": "right"}` | Answer the last challenge with the conformance secret's proof (`"wrong"`: with another secret's) |
| `{"expect": PATTERN}` | The next message matches `PATTERN` |
| `{"expect_any_order": [PATTERN, ...]}` | The next messages match these, in any order |
| `{"expect_pong": "TEXT"}` | The next frame is a pong carrying `TEXT` |
| `{"expect_close": CODE}` | The next frame is a close with `CODE` |

Pings from the server are skipped. A pattern matches a message when every
field of the pattern matches: objects field by field (other fields are
ignored), arrays entry by entry and of equal length, and these special
strings:

| Pattern | Matches |
|---|---|
| `"$absent"` | The field must be missing |
| `"$any"` | Anything |
| `"$string"` | Any string |
| `"$string22"` | A string of 22 characters (a nonce) |
| `"$array"` | Any array |

Every case must pass against the Rust server: `cargo test` runs them all
(`rata::rmp::conformance`).
