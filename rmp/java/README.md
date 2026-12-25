# rata-rmp for Java

RMP, the rata messaging protocol, for Java 17 and later: a client and a
server, with no dependencies (its own small JSON reader and writer, and the
JDK's TLS). The protocol is described in
[docs/rmp.md](https://github.com/markuskimius/rata/blob/main/docs/rmp.md).

```xml
<dependency>
  <groupId>io.github.markuskimius</groupId>
  <artifactId>rata-rmp</artifactId>
  <version>0.0.6</version>
</dependency>
```

## Client

```java
import io.github.markuskimius.rata.rmp.*;

// By name, from the rata install in $RATA (host, port, TLS, secret):
try (Client c = Client.connectService("RATA_MONITOR")) {
    ServiceStatus st = c.status();              // see "Status" below
    System.out.println(st.level() + " " + st.summary());
}

// Or directly:
ClientOptions o = new ClientOptions("prod2.example.com", 7767)
        .trust(Path.of("/path/prod2.crt"))      // or .trustDefault(ownCaDir), or none for plain
        .secret("rmp1_...");
try (Client c = Client.connect(o)) {
    Reply r = c.request("history", Map.of("days", 400));
    if (r.status().equals("warn")) {            // not carried out: confirm and resend
        r = c.request("history", Map.of("days", 400), r.warningCodes());
    }
}
```

A `Client` can be shared between threads: each `request` gets its own
reply. `requestAsync` returns a `CompletableFuture<Reply>`; `send` and
`recv` give you the ids and the replies in arrival order. Failures throw
`RmpException`, whose `code()` comes from docs/rmp.md, such as
`connect_failed`, `untrusted_cert`, `auth_invalid`, or `timeout`.

Content is anything `Json.write` takes: maps, lists, strings, numbers,
booleans, and `Json.NULL`. `Reply.content()` parses with `Json.parse`:
objects are `Map<String, Object>` in order, numbers are `Long`,
`BigInteger`, or `BigDecimal`. `contentJson()` is the text as received.

## Server

```java
Server s = new Server(new ServerOptions().service("HELLO").listen("127.0.0.1:7768"));
s.topic("hello", req -> {
    Checks checks = req.checks();
    if (req.content() == null) checks.warn("empty", "no name given");
    Reply stop = checks.finish();             // errors, or warnings not ignored
    return stop != null ? stop : "hello, " + req.content();   // any JSON value, or a Reply
});
s.slowTopic("report", req -> buildReport(req));   // runs on a worker thread
s.start();
```

`ServerOptions.forService("NAME")` takes a service's listen addresses, TLS
(`host.crt` and `host.key`), secrets, and limits from the rata install in
`$RATA`. Handlers may run on several threads at once; an exception becomes
a `handler_failed` reply. A server with TLS also accepts plain
connections, but only from this machine.

## Status

By a rata convention (not a built-in topic), a service's `status` topic
returns an object with `level` (`ok`, `warn`, or `error`: how the service
judges its own health) and a one-line `summary`, next to fields of its own.
rata-monitor asks every local service with a port for it, so answering it
is how a service reports its health
([docs/rmp.md](https://github.com/markuskimius/rata/blob/main/docs/rmp.md#the-status-topic)).

```java
server.status(() -> lagMs() > 3000                // or slowStatus, on a worker thread
        ? ServiceStatus.warn("price feed " + lagMs() / 1000 + "s behind").with("lag_ms", lagMs())
        : ServiceStatus.ok("price feed current"));

ServiceStatus st = client.status();             // or statusAsync()
```

`ServiceStatus` is immutable: `with(name, value)` returns a copy with one
more field (`level` and `summary` are ignored); line breaks in a summary
become spaces. A status handler that throws or returns null gives a
`handler_failed` reply. `client.status()` throws `RmpException`:
`unknown_topic` when the service offers no `status`, `invalid_status` when
its answer has no valid `level`.

## Tests

```sh
cargo build                 # the rata and rmp binaries, from the repository root
rmp/java/test.sh            # plain javac and java
```

The tests run the conformance suite against a Java server, run the client
against `rmp conformance-server`, and use scratch installs made by
`rata init` for TLS and `connectService`. `mvn package` builds the jar,
with sources and javadoc.
