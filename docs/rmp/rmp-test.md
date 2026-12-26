# 30. Trying services with rmp test

<!-- nav -->
[← 29. TLS and secrets](tls-and-secrets.md) · [Contents](../README.md) · [Part IV. Developing with Rata →](../develop/README.md)
<!-- /nav -->

`rmp` is a command that comes with rata. `rmp test` sends one request to
a service and prints the reply. It is the quickest way to see what a
service answers, to check that a service is reachable from a host, and to
ask a service something from a script.

```text
rmp test [OPTIONS] SERVICE TOPIC [CONTENT]
```

## Asking a service

Name the service and the topic. The content, if the topic takes any, is
JSON, so a string needs its quotes inside the shell's:

```console
$ rmp test PRICES price '"AAPL"'
{
  "price": 187.5,
  "symbol": "AAPL"
}
```

The reply's content is printed formatted, with keys in order. `--json`
prints it on one line instead, as received, for other programs to read:

```console
$ rmp test PRICES price '"MSFT"' --json
{"price":410.25,"symbol":"MSFT"}
```

`-` as the content reads it from standard input:

```console
$ echo '"NVDA"' | rmp test PRICES price -
```

Every service answers the [built-in topics](what-is-rmp.md#topics) `info`
and `ping`, so `rmp test SERVICE info` shows any service's topics, and
`rmp test SERVICE ping` whether it answers at all. Many answer
[`status`](status.md):

```console
$ rmp test RATA_MONITOR status
$ rmp test RATA_CRON status
```

## Warnings and errors

The reply's warnings and errors go to standard error, as `warning:
MESSAGE (CODE)` and `error: MESSAGE (CODE)`. A warning means the request
was not carried out; send it again with `--ignore CODE` for each warning
to go ahead:

```console
$ rmp test PRICES set '{"symbol":"AAPL","price":250}'
warning: AAPL moves 33%, from 187.5 to 250 (big_move)
$ rmp test PRICES set '{"symbol":"AAPL","price":250}' --ignore big_move
{
  "price": 250.0,
  "symbol": "AAPL"
}
$ rmp test PRICES price '"IBM"'
error: no price for IBM (unknown_symbol)
```

## Which service

`SERVICE` is a service in `service.toml`, by name: a remote one, or a
local one with a `port`. Its host, port, TLS, and secret come from there,
as for any client (see [RMP services in a rata install](services.md)).
Names are looked up in `$RATA`; a name that isn't there is an error that
lists the ones that are:

```console
$ rmp test NOPE status
error: unknown service "NOPE" (RMP services: RATA_MONITOR, PRICES)
```

`SERVICE` can also be `HOST:PORT` (`[::1]:7767` for IPv6), for a service
outside the install or not yet in `service.toml`. It connects with TLS,
trusting the operating system's authorities and this install's own, and
proves no secret unless given `--secret`. It works without `RATA`.

These options replace a setting from `service.toml`:

| Option | What it does |
|---|---|
| `--secret FILE` | Prove this secret file instead of the service's. A bare name is in `work/private`; a path is used as it is |
| `--cert FILE` | Trust only this authority certificate instead of the service's setting. A bare name is in `work/public`. Can't be used with `--plain` |
| `--plain` | Connect without TLS |
| `--timeout SECS` | Seconds to wait for the reply (at least 1). Default: the service's `request_timeout`, or 10 |
| `--partition LETTER` | The partition letter, `A` to `Z`, of the request's generated id. Default: `RMP_PARTITION`, or `A` |

## Seeing the connection

`-v` also prints, to standard error, the connection (address, TLS, and
time to connect), whether a secret was asked for and proved, and the
reply's status, time, and id:

```console
$ rmp test PRICES ping -v
connected  localhost:7770 (127.0.0.1:7770)  TLS  29.0 ms
secret     asked for; proved
reply      ok in 0.12 ms (id MAPI00000001A)
```

That makes it the first thing to try when a client can't reach a service.
A wrong secret, or none, fails before any request is sent:

```console
$ rmp test PRICES ping --secret ./other.secret
error: no secret matches the response (auth_invalid)
$ rmp test localhost:7770 ping
error: this service requires a secret (auth_required)
```

[Errors a client sees](../reference/rmp-errors.md) lists every error and
what to do about it.

## In scripts

The exit code says how the request went, so a script can use `rmp test`
directly:

| Exit code | Meaning |
|---|---|
| 0 | The reply's status is `ok` |
| 1 | The reply's status is `warn`: the request was not carried out |
| 2 | The reply's status is `error` |
| 3 | The request couldn't be made: connecting, TLS, the secret, a timeout, an abort, or content that isn't JSON |

```sh
if ! rmp test PRICES ping >/dev/null; then
    echo "PRICES does not answer"
fi
```

Every option is in [Commands](../reference/commands.md#rmp-test). The
`rmp` command also runs the conformance suite for RMP libraries
([`rmp conformance`](../reference/commands.md#rmp-conformance)).

<!-- nav -->
[← 29. TLS and secrets](tls-and-secrets.md) · [Contents](../README.md) · [Part IV. Developing with Rata →](../develop/README.md)
<!-- /nav -->
