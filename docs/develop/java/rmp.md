# 73. RMP in Java

<!-- nav -->
[← 72. Evaluating REX](rex.md) · [Contents](../../README.md) · [74. The PRICES example →](../rmp/prices.md)
<!-- /nav -->

RMP is one feature of rata's Java library, rata-dev, for Java 17 and
later: an RMP client and server, which are rata's own (the Rust code,
through the jar's native library), with TLS and secrets. [Getting
started with Java](getting-started.md) covers adding the library to a
project, and a first program.

This chapter builds the PRICES example service and its client; the chapters
of [RMP in depth](../rmp/prices.md) explain the ideas behind each
section, and each section here links to its chapter there.

The complete programs are in [dev/examples/java](../../../dev/examples/java):
`PricesServer.java`, `PricesClient.java`, `PricesTest.java`, and
`Quickstart.java`.

## A first service

A service with one topic, run by hand:

<!-- example: dev/examples/java/Quickstart.java#imports -->
```java
import io.github.markuskimius.rata.rmp.*;
```

<!-- example: dev/examples/java/Quickstart.java#server -->
```java
Server server = new Server(new ServerOptions().service("HELLO").listen("127.0.0.1:" + port));
server.topic("hello", req -> "hello, " + req.content());
server.start(); // serves on its own threads until server.close()
```

And a client for it:

<!-- example: dev/examples/java/Quickstart.java#client -->
```java
try (Client client = Client.connect(new ClientOptions("127.0.0.1", port))) {
    Reply reply = client.request("hello", "world");
    System.out.println(reply.status() + " " + reply.content()); // ok hello, world
}
```

The rest of this chapter builds something closer to a real service.

## Connecting

([The ideas](../rmp/connecting.md).) By name, with the settings `rata
install` wrote for PRICES:

<!-- example: dev/examples/java/PricesClient.java#connect -->
```java
/** Connect to PRICES with its settings from the rata install in $RATA:
 * host, port, TLS, and the secret to prove. */
static Client connect() {
    return Client.connectService("PRICES");
}
```

Directly, with the options written out. This connects to the same
service; the TLS and secret settings are what connecting by name would
have used:

<!-- example: dev/examples/java/PricesClient.java#connect-direct -->
```java
/** The same connection, with the options written out. */
static Client connectDirect(int port) throws IOException {
    Path rata = Path.of(System.getenv("RATA"));
    Path secretFile = rata.resolve("work").resolve("private").resolve("prices.secret");
    ClientOptions opts = new ClientOptions("localhost", port)
            .trustDefault(rata.resolve("work").resolve("public")) // the system's authorities, plus this install's ca.crt
            .secret(Secrets.readFirst(secretFile)) // a client proves the first secret in the file
            .requestTimeout(Duration.ofSeconds(5));
    return Client.connect(opts);
}
```

`Secrets.readFirst(file)` reads a `.secret` file's first secret, the one
a client proves (`Secrets.read(file)` returns them all). It throws
`IOException` if the file can't be read, and `RmpException`
`invalid_argument` if it holds no secret or a line that isn't one.

`new ClientOptions(host, port)` makes plain (no TLS) options; its setters
return the options: `trustDefault(ownCaDir)` (TLS, trusting the operating
system's authorities plus `ca.crt` in `ownCaDir`), `trust(caFile)` (TLS,
trusting only that PEM file's authorities), `plain()` (no TLS again),
`secret` (the secret's text, `rmp1_…`), `connectTimeout` (5 s),
`requestTimeout` (10 s), `maxMessage`, `partition` (for generated ids),
and `nodelay`. `trust` and `trustDefault` read the certificates at once,
and throw `IOException` if they can't.
`ClientOptions.forService(name)` gives the options connecting by name
uses, to change before `Client.connect`; `forService(name, rata)` reads
another install than `$RATA`, as `Client.connectService(name, rata)`
does.

`Client` is `AutoCloseable`; `close()` closes the connection, and the
garbage collector closes a client nothing holds. Unlike most languages'
clients, a Java `Client` may be shared between threads: rata's client
reads and writes the connection on a thread of its own and hands each
reply to the request it answers. `close()` still sends what was queued,
waiting at most 2 seconds in all for it to go out and for the service to
close its side.

## Sending requests

([The ideas](../rmp/sending-requests.md).) `request(topic, content,
ignore)` sends a request and waits for its reply; `request(topic,
content)` and `request(topic)` leave out the ignore list and the content.

<!-- example: dev/examples/java/PricesClient.java#price -->
```java
static void showPrice(Client client, String symbol) {
    Reply reply = client.request("price", symbol);
    if (reply.isOk()) {
        System.out.println(symbol + ": " + Json.object(reply.content()).get("price"));
    } else {
        printIssues(symbol, reply.error());
    }
}

static void printIssues(String what, List<Issue> issues) {
    for (Issue issue : issues) {
        System.out.println(what + ": " + issue.level() + ": " + issue.message() + " (" + issue.code() + ")");
    }
}
```

A `Reply` has `status()` (`"ok"`, `"warn"`, or `"error"`), `isOk()`,
`content()` (parsed; null if there is none), `contentJson()` (the text
received), `error()` (a list of `Issue`: `level()`, `code()`, `message()`,
`detail()`), `warningCodes()`, `topic()`, and `id()`.

Content is anything `Json.write` takes: maps, lists, strings, numbers,
booleans, and `Json.NULL` (Java null means no content). `Json.parse`, which
`content()` uses, gives `Map<String, Object>` for objects (in order),
`List<Object>`, `String`, `Long`, `BigInteger`, or `BigDecimal` for numbers
(`187.5` is a `BigDecimal`, `250` a `Long`), `Boolean`, and `Json.NULL`.
`Json.object(value)` casts an object. `Json` is
`io.github.markuskimius.rata.Json`, the library's own small reader and
writer, which reads its documents and REX values too;
`io.github.markuskimius.rata.rmp.Json` is the same class under its old
name.

To have several requests in flight, use `requestAsync`, which queues the
request and returns a `CompletableFuture<Reply>` at once (the client's
thread writes requests, in order, so no caller waits for a service that
is slow to read). Replies may come back in
any order; each future completes with its own:

<!-- example: dev/examples/java/PricesClient.java#pipeline -->
```java
/** Send every request first, then wait for the replies. Each future
 * completes when its own reply arrives, in whatever order they come. */
static void showPrices(Client client, List<String> symbols) {
    List<CompletableFuture<Reply>> pending = new ArrayList<>();
    for (String symbol : symbols) {
        pending.add(client.requestAsync("price", symbol, List.of()));
    }
    StringJoiner line = new StringJoiner(", ");
    for (int i = 0; i < symbols.size(); i++) {
        Reply reply = await(pending.get(i));
        line.add(symbols.get(i) + " " + (reply.isOk() ? Json.object(reply.content()).get("price") : null));
    }
    System.out.println(line);
}

/** A future's reply; a failure as the RmpException it is. */
static <T> T await(CompletableFuture<T> future) {
    try {
        return future.join();
    } catch (CompletionException e) {
        throw e.getCause() instanceof RmpException r ? r : e;
    }
}
```

`send(topic, id, content, ignore)` and `recv()` are the other way: give
each request an id of your own, and `recv` returns the replies no
`request` is waiting for, in the order they arrive.

Anything that keeps a request from getting a reply (no connection, a
wrong secret, a timeout, the service stopping) throws `RmpException`,
whose `code()` is one of those in [the
guide](../../reference/rmp-errors.md); its message ends with the code. A
future fails with it instead. After any failure but a `timeout`, the
connection is broken for good: every later call throws the same
`RmpException`, so connect again. Replies with status `warn` or `error` are
not exceptions: they are answers. The client's `main`:

<!-- example: dev/examples/java/PricesClient.java#main -->
```java
public static void main(String[] args) throws IOException {
    List<String> argv = List.of(args);
    boolean direct = argv.contains("--direct");
    try (Client client = direct ? connectDirect(Integer.parseInt(argv.get(argv.indexOf("--direct") + 1))) : connect()) {
        showNode(client);
        showPrice(client, "AAPL");
        showPrice(client, "XYZ");
        setPrice(client, "AAPL", new BigDecimal("250.0"), argv.contains("--yes"));
        showPrices(client, List.of("AAPL", "MSFT", "NVDA"));
        System.out.println("report: " + client.request("report").contentJson());
        showStatus(client);
    } catch (RmpException e) {
        System.err.println("PRICES: " + e.getMessage()); // the message ends with the code
        System.exit(1);
    }
}
```

## Serving topics

([The ideas](../rmp/serving-topics.md).) The service's state, which every
handler shares, is guarded by a lock, because handlers run on more than
one thread (see [Slow work](#slow-work)). Prices are `BigDecimal`s, so `187.5` stays `187.5`:

<!-- example: dev/examples/java/PricesServer.java#state -->
```java
/** The service's state. Handlers run on several threads at once, so
 * every use of it holds its lock: synchronized (prices). */
static final class Prices {
    final Map<String, BigDecimal> table = new HashMap<>(Map.of(
            "AAPL", new BigDecimal("187.5"),
            "MSFT", new BigDecimal("410.25"),
            "NVDA", new BigDecimal("129.0")));
    long changed = System.nanoTime();
}
```

A `Server` takes `ServerOptions`. In the service, they come from `rata
install`'s settings, by name (`ServerOptions.forService("PRICES")`, see
[Running under rata](#running-under-rata)); in tests, they are written out
(`new ServerOptions().service("PRICES").listen("127.0.0.1:0")`):

<!-- example: dev/examples/java/PricesServer.java#server -->
```java
Server server = new Server(options);
```

`server.topic(name, handler)` registers a handler, before `start()`. It
gets a `Request` (`content()`, `contentJson()`, `ignore()`, `secret()`:
the name of the secret file the client proved, or null; `peer()`; and
`connection()`, a number no other connection has had) and returns any value
`Json.write` takes, or null, for an `ok` reply; or a `Reply`.
`Reply.error(code, message)` is a reply with one error, and
`Reply.error(code, message, detail)` one with a `detail` (any value
`Json.write` takes); `Reply.issues(list)` is a reply with several:

<!-- example: dev/examples/java/PricesServer.java#price -->
```java
server.topic("price", req -> {
    if (!(req.content() instanceof String symbol)) {
        return Reply.error("invalid_content", "send a symbol, such as \"AAPL\"");
    }
    BigDecimal value;
    synchronized (prices) {
        value = prices.table.get(symbol);
    }
    if (value == null) {
        return Reply.error("unknown_symbol", "no price for " + symbol, Map.of("symbol", symbol)); // with a detail
    }
    return quote(symbol, value);
});
```

An exception in a handler becomes a `handler_failed` reply with the
exception's text, and the server goes on. `server.start()` listens and
returns, or throws `IOException` if it can't (a port in use); the server
runs on its own threads until `server.close()`, which gives its clients
an abort with `shutdown`. `server.port(0)` is the port of the first
listen address, useful with port 0, and `server.addresses()` lists them
all.

## Warnings and errors

([The ideas](../rmp/warnings-and-errors.md).) `req.checks()` collects
problems: `warn(code, message)` and `error(code, message)`, each with an
optional third argument, the `detail`. `finish()` returns null if the
request may go ahead, or the `Reply` to return: every error, and every
warning the client didn't ignore.

<!-- example: dev/examples/java/PricesServer.java#set -->
```java
server.topic("set", req -> {
    Map<String, Object> content = req.content() instanceof Map ? Json.object(req.content()) : Map.of();
    Object symbol = content.get("symbol");
    BigDecimal value = content.get("price") instanceof Number n ? new BigDecimal(n.toString()) : null;
    Checks checks = req.checks();
    if (!(symbol instanceof String) || value == null || value.signum() <= 0) {
        checks.error("invalid_content", "send {\"symbol\": ..., \"price\": ...} with a positive price");
        return checks.finish();
    }
    synchronized (prices) {
        BigDecimal old = prices.table.get(symbol);
        if (old == null) {
            checks.warn("new_symbol", symbol + " has no price yet");
        } else {
            BigDecimal move = value.subtract(old).abs().divide(old, MathContext.DECIMAL64);
            if (move.compareTo(BIG_MOVE) > 0) {
                long pct = move.movePointRight(2).setScale(0, RoundingMode.HALF_EVEN).longValue();
                checks.warn("big_move", symbol + " moves " + pct + "%, from " + old + " to " + value);
            }
        }
        Reply stop = checks.finish();
        if (stop != null) {
            return stop; // errors, or warnings the client didn't ignore
        }
        prices.table.put((String) symbol, value);
        prices.changed = System.nanoTime();
    }
    return quote((String) symbol, value);
});
```

The client shows the warnings and, if the user agrees, sends the request
again with their codes (`reply.warningCodes()`) as the ignore list:

<!-- example: dev/examples/java/PricesClient.java#set -->
```java
static boolean setPrice(Client client, String symbol, BigDecimal price, boolean confirmed) {
    Map<String, Object> content = new LinkedHashMap<>();
    content.put("symbol", symbol);
    content.put("price", price);
    Reply reply = client.request("set", content);
    if (reply.status().equals("warn")) {
        // Not carried out. If the user agrees, send it again, ignoring the warnings.
        printIssues(symbol, reply.error());
        if (!confirmed) {
            return false;
        }
        reply = client.request("set", content, reply.warningCodes());
    }
    if (!reply.isOk()) {
        printIssues(symbol, reply.error());
        return false;
    }
    System.out.println(symbol + ": set to " + Json.object(reply.content()).get("price"));
    return true;
}
```

## Slow work

([The ideas](../rmp/slow-work.md).) rata's network thread reads every
connection and writes the replies; handlers run on Java threads. A
`topic` handler runs on the server's dispatch thread, one request at a
time, in the order they arrive, so it should be quick: a handler that
waits holds up every client, not only its own. `slowTopic` handlers run
on a pool of `workers` threads (2 by default), so a slow `report` holds
up nothing else. A connection may have `maxInflight` requests (64 by
default) handed to Java and not yet answered, `topic` and `slowTopic`
alike: waiting for the dispatch thread or a worker, or running. More get
`busy` from rata's network thread, without reaching a handler, so a client
that sends faster than the handlers answer never piles up requests
without limit; a client that sends many at once should send at most
`maxInflight` before reading replies.

<!-- example: dev/examples/java/PricesServer.java#report -->
```java
server.slowTopic("report", req -> {
    Thread.sleep(200); // stands for slow work: a database, a file, another service
    List<BigDecimal> values;
    synchronized (prices) {
        values = new ArrayList<>(prices.table.values());
    }
    BigDecimal sum = values.stream().reduce(BigDecimal.ZERO, BigDecimal::add);
    Map<String, Object> out = new LinkedHashMap<>();
    out.put("count", values.size());
    out.put("average", sum.divide(BigDecimal.valueOf(values.size()), 2, RoundingMode.HALF_EVEN));
    return out;
});
```

## Status

([The ideas](../rmp/status.md).) `server.status(handler)` registers the
status handler, which takes no arguments and returns a `ServiceStatus`.
`ServiceStatus.ok`, `.warn`, and `.error` take the summary; `with(name,
value)` returns a copy with one more field of the service's own:

<!-- example: dev/examples/java/PricesServer.java#status -->
```java
server.status(() -> {
    int count;
    double age;
    synchronized (prices) {
        count = prices.table.size();
        age = (System.nanoTime() - prices.changed) / 1e9;
    }
    ServiceStatus st = age > STALE_AFTER.toSeconds()
            ? ServiceStatus.warn(String.format("prices stale: no change for %.0fs", age))
            : ServiceStatus.ok(String.format("%d prices, changed %.0fs ago", count, age));
    return st.with("symbols", count).with("age_secs", Math.round(age));
});
```

A status handler that throws, or returns null, gives `handler_failed`.
Use `server.slowStatus(handler)` for one that waits.

`client.status()` returns the `ServiceStatus` (`level()`, `summary()`,
`fields()`), or throws `RmpException`: `unknown_topic` if the service has
no `status` topic, `invalid_status` if its answer has no valid level.
`statusAsync()` returns a future.

<!-- example: dev/examples/java/PricesClient.java#status -->
```java
static void showStatus(Client client) {
    ServiceStatus st;
    try {
        st = client.status();
    } catch (RmpException e) {
        if (!e.code().equals("unknown_topic")) {
            throw e;
        }
        System.out.println("PRICES has no status topic");
        return;
    }
    System.out.println("status: " + st.level() + " " + st.summary() + " " + st.fields());
}
```

## TLS and secrets

([The ideas](../../rmp/tls-and-secrets.md).) By name, both come from `rata
install`'s settings, on both ends. Written out:

- Client: `trustDefault(ownCaDir)` trusts the operating system's
  authorities and `ca.crt` in `ownCaDir`; `trust(caFile)` trusts only
  that file's; no TLS setter (or `plain()`) means plain. `secret(text)`
  is the secret's text (the first one in the file:
  `Secrets.readFirst(file)`, under [Connecting](#connecting)).
- Server: `new ServerOptions().tls(certFile, keyFile).secret(name, text)`.
  `tls` reads PEM files (a certificate chain and its key) and checks them
  at once, throwing `IOException` if it can't; call `secret` once for
  each secret accepted; `name` is what `req.secret()` reports.
  `ServerOptions.forService(name)` gives both from the install, and a
  server started with them picks up new certificates and secrets from its
  next connection after `rata install`, unless `tls` or `secret` changed
  them.

## Testing

([The ideas](../rmp/testing.md).) `PricesTest.java` starts the server in
each test, on a free port with no TLS or secret, and checks each topic
through a client. It uses no test framework (a JUnit test would do the
same in `@BeforeEach` and `@AfterEach`):

<!-- example: dev/examples/java/PricesTest.java#test -->
```java
interface Body {
    void run(PricesServer.Prices prices, Client client) throws Exception;
}

/** Run one test against a server of its own. */
static void test(String name, Body body) {
    // Port 0: the system picks a free port. No TLS and no secret.
    PricesServer.Prices prices = new PricesServer.Prices();
    Server server = PricesServer.makeServer(new ServerOptions().service("PRICES").listen("127.0.0.1:0"), prices);
    try {
        server.start();
        try (Client client = Client.connect(new ClientOptions("127.0.0.1", server.port(0)))) {
            body.run(prices, client);
        }
        passed++;
        System.out.println("ok    " + name);
    } catch (Throwable t) {
        failed++;
        System.out.println("FAIL  " + name);
        t.printStackTrace(System.out);
    } finally {
        server.close();
    }
}

static void tests() {
    test("price", (prices, client) -> {
        Reply reply = client.request("price", "AAPL");
        eq("ok", reply.status());
        eq("{\"symbol\":\"AAPL\",\"price\":187.5}", reply.contentJson());
    });

    test("unknown symbol", (prices, client) -> {
        Reply reply = client.request("price", "XYZ");
        eq("error", reply.status());
        eq("unknown_symbol", reply.error().get(0).code());
    });

    test("a big move needs confirming", (prices, client) -> {
        Map<String, Object> change = Map.of("symbol", "AAPL", "price", 250);
        Reply reply = client.request("set", change);
        eq("warn", reply.status());
        eq(List.of("big_move"), reply.warningCodes());
        eq(new BigDecimal("187.5"), price(client, "AAPL")); // unchanged

        reply = client.request("set", change, List.of("big_move"));
        eq("ok", reply.status());
        eq(250L, price(client, "AAPL"));
    });

    test("status", (prices, client) -> {
        eq("ok", client.status().level());
        synchronized (prices) {
            prices.changed = System.nanoTime() - PricesServer.STALE_AFTER.plusSeconds(1).toNanos();
        }
        ServiceStatus st = client.status();
        eq("warn", st.level());
        check(st.summary().contains("stale"), st.summary());
    });
}
```

```sh
cd dev/examples/java
javac -cp rata-dev-0.13.0.jar -d classes *.java
java --enable-native-access=ALL-UNNAMED -cp rata-dev-0.13.0.jar:classes PricesTest     # on Windows, ; for :
```

`makeServer` builds the server without starting it or reading `$RATA`,
which is what lets the tests run it with their own options and state.

## Running under rata

([The ideas](../rmp/running-under-rata.md).) The program takes its settings
by name, starts the server, and waits for `rata stop`:

<!-- example: dev/examples/java/PricesServer.java#main -->
```java
public static void main(String[] args) throws Exception {
    ServerOptions options = ServerOptions.forService("PRICES") // settings from $RATA
            .server("prices-example 1.0"); // the program and its version, which `info` reports
    Server server = makeServer(options, new Prices());

    // `rata stop` on Unix sends SIGTERM: the JVM runs its shutdown hooks, then exits.
    Runtime.getRuntime().addShutdownHook(new Thread(server::close)); // clients get an abort with `shutdown`

    server.start();
    System.out.println("PRICES serving on port " + server.port(0));
    Thread.currentThread().join(); // until the JVM exits
}
```

`server(program)` names the program and its version, which the
built-in `info` topic reports as `server` (`rmp test PRICES info` shows
it); without it, `info` reports this library and its version.

rata runs one command, so put the program and the library in one jar
whose manifest names the main class: with Maven, the shade plugin (or the
assembly plugin's `jar-with-dependencies`); with Gradle, the Shadow
plugin. By hand:

```sh
javac -cp rata-dev-0.13.0.jar -d classes PricesServer.java
(cd classes && jar --extract --file ../rata-dev-0.13.0.jar)
jar --create --file $RATA/bin/prices.jar --main-class PricesServer -C classes .
```

The library's native libraries come along (they are resources of its
jar), so the one jar runs on every platform the library does. Keep
`io/github/markuskimius/rata/native/` when a plugin trims resources.

Then, in `$RATA/core/cfg/service.toml`:

```toml
[[service]]
name   = "PRICES"
start  = ["java", "--enable-native-access=ALL-UNNAMED", "-jar", "${RATA}/bin/prices.jar"]
port   = 7770
secret = "prices.secret"
```

- `java` must be on `PATH` for rata (or give its full path). The process
  shows the command line as `start` wrote it, so no `psline` is needed.
- **Windows: add `-Xrs`**, as in `["java", "-Xrs", "--enable-native-access=ALL-UNNAMED", "-jar",
  "${RATA}/bin/prices.jar"]`. `rata stop` sends CTRL_BREAK there, and a
  JVM's answer to CTRL_BREAK is to print a thread dump to the log and go
  on running, so without `-Xrs` the service is killed only after
  `stop_timeout`, and every stop leaves a thread dump in the log. With
  `-Xrs` the JVM leaves CTRL_BREAK alone and Windows ends the process at
  once. That exit runs no shutdown hooks: clients see `closed`, not
  `shutdown`. (Java code can't catch CTRL_BREAK itself.) On Linux and
  macOS, leave `-Xrs` out: it would stop SIGTERM from running the shutdown
  hook.
- **A launcher script** (such as the one Gradle's `application` plugin
  writes) runs `java` with a long class path, so the process doesn't match
  `start`, and `rata start` reports `FAILED`. Run `java` directly, or set
  `psline` to the process's exact command line (`rata check` shows it as a
  near miss).
- JVM options go in `start` like any argument (`["java", "-Xmx256m",
  "-jar", …]`). Options in `JDK_JAVA_OPTIONS` don't change the command
  line.

Then `rata secret $RATA/core/private/prices.secret`, `rata install`, and
`rata start PRICES`. `rmp test PRICES status` and `rata status -v PRICES`
show its status.

## In a cluster

In a [cluster](../rmp/following-the-primary.md), a client connected by
name to a service with a `run_in`, such as PRICES with `run_in =
["primary"]`, follows the primary: `ClientOptions.forService` sets
`want("primary")`, lists the service's other nodes as places to try, and
sets `reconnectTimeout`. `Client.connect` tries each place until one says
it is PRIMARY, and `client.node()` says which answered: a `NodeInfo`
(`cluster()`, `node()`, `state()`, `epoch()`, `primary()`), or empty when
the service isn't in a cluster:

<!-- example: dev/examples/java/PricesClient.java#node -->
```java
/** Which node's copy of PRICES answers, in a cluster. */
static void showNode(Client client) {
    Optional<NodeInfo> node = client.node();
    if (node.isPresent()) {
        NodeInfo n = node.get();
        System.out.println("PRICES on " + n.node() + " (" + n.state() + ", epoch " + n.epoch() + ")");
    } else {
        System.out.println("PRICES isn't in a cluster");
    }
}
```

A client that follows the primary (`client.follows()`) does so across
failovers: when its connection ends, or a reply says `not_primary`, it
connects again on a thread of its own; requests in flight fail and are
never sent again, and new ones wait up to the reconnect timeout (then
`no_primary`). Options written out choose for themselves:
`want("primary")`, `want("local")` (the copy connected to, whatever its
node's state), `want("any")`, or `want(null)` (say nothing, the
default); `reconnectTimeout(d)` to follow the primary, or null not to;
and `localOnly()`, this node's copy only, with no other places and no
reconnecting.

A server started with `ServerOptions.forService` in a cluster install
follows its node's state, reports it to clients, and refuses those that
want the primary while its node isn't. A topic that only the primary may
serve says so with `server.primaryOnly(name)`, after it is added and
before `start()`; on any other node, the network thread answers
`not_primary` itself, and the handler isn't called:

<!-- example: dev/examples/java/PricesServer.java#primary-only -->
```java
// In a cluster, only the primary's copy changes prices: on any other
// node, `set` answers `not_primary`, and a client that follows the
// primary connects to it. Outside a cluster, this changes nothing.
server.primaryOnly("set");
```

## API summary

| | |
|---|---|
| `Client.connect(opts)`, `Client.connectService(name[, rata])` | Connect directly, or by name from `$RATA` (or another install) |
| `client.request(topic, content, ignore)` (and shorter) | Send and wait: a `Reply` |
| `client.requestAsync(topic, content, ignore)` | Send now: a `CompletableFuture<Reply>` |
| `client.send(topic, id, content, ignore)`, `client.recv()` | Several in flight with ids of your own; replies in arrival order |
| `client.status()`, `client.statusAsync()` | The service's `ServiceStatus` |
| `client.challenged()`, `client.close()` | Whether it proved a secret; close (or use try-with-resources) |
| `new ClientOptions(host, port)` `.trustDefault(dir)` `.trust(ca)` `.plain()` `.secret(s)` `.requestTimeout(d)` …, `ClientOptions.forService(name[, rata])` | How to connect |
| `opts.want(w)`, `opts.reconnectTimeout(d)`, `opts.localOnly()`; `client.node()`, `client.follows()` | In a cluster: which node's copy, following the primary; which node answered (a `NodeInfo`) |
| `new Server(options)`, `server.start()`, `server.close()`, `server.port(i)`, `server.addresses()` | Run a server |
| `server.topic(name, handler)`, `server.slowTopic(name, handler)` | Register a handler: `Request` → value or `Reply` |
| `server.status(handler)`, `server.slowStatus(handler)` | Register the status handler: `() → ServiceStatus` |
| `server.primaryOnly(name)` | In a cluster: a topic only the primary serves |
| `new ServerOptions()` `.service(n)` `.server(program)` `.listen(addr…)` `.tls(cert, key)` `.secret(name, s)` `.workers(n)` `.maxInflight(n)` `.busyPoll(on)` …, `ServerOptions.forService(name[, rata])` | How to serve |
| `req.content()`, `req.contentJson()`, `req.ignore()`, `req.secret()`, `req.peer()`, `req.connection()`, `req.checks()` | The request, in a handler |
| `checks.warn(code, msg[, detail])`, `checks.error(code, msg[, detail])`, `checks.add(issue)`, `checks.finish()` | Collect problems; null or the reply |
| `Reply.ok(content)`, `Reply.raw(json)`, `Reply.error(code, msg[, detail])`, `Reply.issues(list)` | Replies a handler returns |
| `new Issue(level, code, msg, detail)`, `Issue.warn(code, msg[, detail])`, `Issue.error(…)` | A warning or an error |
| `ServiceStatus.ok/warn/error(summary)`, `.with(name, value)` | A status |
| `RmpException` (`code()`, `detail()`, `getMessage()`), a `RataException` | Every failure a client throws |
| `Json.parse(text)`, `Json.write(value)`, `Json.object(value)`, `Json.NULL` | JSON values |
| `Secrets.readFirst(file)`, `Secrets.read(file)`, `Secrets.newSecret()`, `Secrets.proof(secret, nonce)` | A `.secret` file's first secret (a client's), or all (a server's); a new secret; a proof |
| `new IdGen()`, `IdGen.defaultPrefix(user)`, `IdGen.split(id)` | Generated ids |
| `Rata.VERSION` (also `Rmp.VERSION`) | This library's version |

<!-- nav -->
[← 72. Evaluating REX](rex.md) · [Contents](../../README.md) · [74. The PRICES example →](../rmp/prices.md)
<!-- /nav -->
