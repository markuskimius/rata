package io.github.markuskimius.rata.rmp;

import static io.github.markuskimius.rata.TestKit.REPO;
import static io.github.markuskimius.rata.TestKit.binary;
import static io.github.markuskimius.rata.TestKit.check;
import static io.github.markuskimius.rata.TestKit.code;
import static io.github.markuskimius.rata.TestKit.deleteTree;
import static io.github.markuskimius.rata.TestKit.eq;
import static io.github.markuskimius.rata.TestKit.freePorts;
import static io.github.markuskimius.rata.TestKit.run;
import static io.github.markuskimius.rata.TestKit.skip;
import static io.github.markuskimius.rata.TestKit.test;

import io.github.markuskimius.rata.Rata;
import io.github.markuskimius.rata.RataException;
import io.github.markuskimius.rata.TestKit;
import java.io.IOException;
import java.io.UncheckedIOException;
import java.math.BigDecimal;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.time.Duration;
import java.util.ArrayList;
import java.util.List;
import java.util.Map;
import java.util.Optional;
import java.util.concurrent.CompletableFuture;
import java.util.concurrent.CountDownLatch;
import java.util.concurrent.ExecutionException;
import java.util.concurrent.TimeUnit;

/**
 * RMP's tests, run with plain java (see test.sh): the conformance suite
 * against a server with Java handlers, the client against {@code rmp
 * conformance-server}, handlers, secrets, status, and TLS and settings by
 * name in installs made by {@code rata init}. Some use the rata and rmp
 * binaries: set RATA_BIN and RMP_BIN, or build them (cargo build) so
 * target/debug has them.
 */
public final class RmpTest {
    static final String SECRET = "rmp1_AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8";

    private RmpTest() {}

    /** The conformance topics (dev/conformance/README.md) in Java. */
    static Server conformanceServer(int port, boolean secret) throws IOException {
        ServerOptions o = new ServerOptions().service(secret ? "JAVA_SECRET" : "JAVA").listen("127.0.0.1:" + port)
                .maxMessage(65536).maxInflight(4).handshakeTimeout(Duration.ofSeconds(2));
        if (secret) o.secret("conformance.secret", SECRET);
        Server s = new Server(o);
        s.topic("echo", req -> req.contentJson() == null ? null : Reply.raw(req.contentJson()));
        s.topic("warn", req -> {
            Checks checks = req.checks();
            if ("error".equals(req.content())) checks.error("e1", "error one");
            checks.warn("w1", "warning one");
            Reply stop = checks.finish();
            return stop != null ? stop : "done";
        });
        s.slowTopic("slow", req -> {
            Object c = req.content();
            long ms = c instanceof Number ? ((Number) c).longValue() : 0;
            Thread.sleep(Math.min(ms, 10_000));
            return ms;
        });
        s.topic("fail", req -> {
            throw new IllegalStateException("the fail topic always fails");
        });
        return s.start();
    }

    public static void main(String[] args) throws Exception {
        secretsAndIds();
        Path rmp = binary("rmp");
        status(rmp);
        handlers();
        if (rmp == null) {
            skip("conformance", "needs the rmp binary");
            skip("client", "needs the rmp binary");
        } else {
            test("conformance: the Java server passes", () -> {
                int[] ports = freePorts(2);
                try (Server a = conformanceServer(ports[0], false); Server b = conformanceServer(ports[1], true)) {
                    String out = run(List.of(rmp.toString(), "conformance", "127.0.0.1:" + ports[0], "--secret-addr", "127.0.0.1:" + ports[1]), null);
                    check(out.contains(" passed, 0 failed, 0 skipped"), out);
                }
            });
            client(rmp);
        }
        Path rata = binary("rata");
        if (rata == null) skip("install", "needs the rata binary");
        else install(rata);
        TestKit.finish();
    }

    static void secretsAndIds() {
        test("the spec test vector", () -> {
            eq("yj2odqGAjsdLgKZfZRjqP9Wq8Hi4_op9yt6nxoWmO0Y", Secrets.proof(SECRET, "ZGVmZ2hpamtsbW5vcHFycw"));
            String fresh = Secrets.newSecret();
            check(Secrets.valid(fresh) && fresh.startsWith("rmp1_"), fresh);
            check(!fresh.equals(Secrets.newSecret()), "new secrets differ");
            check(!Secrets.valid("hunter2"), "not a secret");
        });
        test("ids", () -> {
            var p = IdGen.defaultPrefix("CORP\\mark");
            eq("MAST", p.apply("status"));
            eq("QXXX", IdGen.defaultPrefix("q").apply("x"));
            IdGen g = new IdGen(p, 'B');
            String a = g.next("status");
            String b = g.next("status");
            check(!a.equals(b), "ids differ");
            eq("MAST", IdGen.split(a)[0]);
            eq("B", IdGen.split(a)[2]);
            // One counter, shared with every other IdGen (and client).
            check(Long.parseLong(IdGen.split(b)[1]) > Long.parseLong(IdGen.split(a)[1]), a + " " + b);
            String c = new IdGen().next("x");
            check(Long.parseLong(IdGen.split(c)[1]) > Long.parseLong(IdGen.split(b)[1]), c);
            eq(String.valueOf(IdGen.envPartition()), c.substring(c.length() - 1));
            eq("invalid_argument", code(() -> new IdGen(topic -> "x!", 'A').next("t")));
            check(TestKit.throwsA(IllegalArgumentException.class, () -> new IdGen(topic -> "ABCD", 'a')), "partition a");
            eq(null, IdGen.split("nope"));
        });
        test("messages", () -> {
            Reply r = Reply.issues(List.of(Issue.warn("w", "x"), Issue.error("e", "y")));
            eq("error", r.status());
            eq("e", r.error().get(0).code());
            check(TestKit.throwsA(IllegalArgumentException.class, () -> Reply.issues(List.of())), "no issues");
            check(TestKit.throwsA(IllegalArgumentException.class, () -> new Issue("info", "c", "m", null)), "a bad level");
            eq("{\"a\":1}", Reply.ok(Map.of("a", 1)).contentJson());
            eq(null, Reply.ok().contentJson());
        });
        test("issues with a detail", () -> {
            Reply r = Reply.error("e", "no", Map.of("n", 1));
            eq("error", r.status());
            eq(Map.of("n", 1), r.error().get(0).detail());
            eq(null, Reply.error("e", "no").error().get(0).detail());
            eq("warn", Issue.warn("w", "x", List.of(1)).level());
            Checks c = new Checks(List.of("w"));
            c.warn("w", "ignored", "d").warn("w2", "kept", "d2");
            Reply left = c.finish();
            eq("warn", left.status());
            eq(List.of("w2"), left.warningCodes());
            eq("d2", left.error().get(0).detail());
            c.error("e", "always", Map.of());
            eq("error", c.finish().status());
            eq(Map.of(), c.finish().error().get(0).detail());
        });
        test("an RmpException is a RataException", () -> {
            RmpException e = new RmpException("timeout", "too slow");
            check(e instanceof RataException, "a RataException");
            eq("too slow (timeout)", e.getMessage());
            eq("timeout", e.code());
            eq("too slow", e.detail());
            eq("rata-dev " + Rata.VERSION + " (java)", new ServerOptions().server);
        });
        test("secret files", () -> {
            Path tmp = Files.createTempFile("rata-dev-java-", ".secret");
            try {
                String other = Secrets.newSecret();
                Files.writeString(tmp, "# rata secret\r\n\n  " + SECRET + "  \r\n" + other + "\n");
                eq(List.of(SECRET, other), Secrets.read(tmp));
                eq(SECRET, Secrets.readFirst(tmp));
                Files.writeString(tmp, "# none\n");
                eq("invalid_argument", code(() -> Secrets.readFirst(tmp)));
                Files.writeString(tmp, SECRET + "\nnot a secret\n");
                RataException e = TestKit.thrown(() -> Secrets.read(tmp));
                check(e instanceof RmpException && e.code().equals("invalid_argument"), e.toString());
            } finally {
                Files.delete(tmp);
            }
            check(TestKit.throwsA(IOException.class, () -> Secrets.readFirst(tmp)), "read a missing file");
        });
    }

    static void status(Path rmp) {
        test("status: values", () -> {
            ServiceStatus st = ServiceStatus.warn("feed\n  behind ").with("lag_ms", 4120).with("level", "ok").with("summary", "x");
            eq("{\"level\":\"warn\",\"summary\":\"feed behind\",\"lag_ms\":4120}", Json.write(st.toJson()));
            eq("{\"level\":\"ok\",\"summary\":\"\"}", Json.write(ServiceStatus.ok(null).toJson()));
            eq("error", ServiceStatus.error("down").level());
            check(!st.equals(st.with("more", 1)), "with() returns a new status");
            try {
                new ServiceStatus("bad", "");
                throw new AssertionError("bad level accepted");
            } catch (IllegalArgumentException expected) {
                // ok
            }
            ServiceStatus p = ServiceStatus.parse(Json.parse("{\"level\":\"ok\",\"summary\":3,\"n\":1}"));
            eq("", p.summary());
            eq(Map.of("n", 1L), p.fields());
            for (String bad : new String[] {"null", "[1]", "\"x\"", "{\"summary\":\"x\"}", "{\"level\":\"fine\"}"}) {
                eq("invalid_status", code(() -> ServiceStatus.parse(Json.parse(bad))));
            }
        });
        test("status: server", () -> {
            int[] calls = {0};
            Server s = new Server(new ServerOptions().service("JAVASTATUS").listen("127.0.0.1:0"));
            Server named = new Server(new ServerOptions().service("JAVANAMED").server("status-test 2.1").listen("127.0.0.1:0"));
            s.status(() -> ServiceStatus.error("db down").with("tries", ++calls[0]));
            check(refused(() -> s.status(() -> ServiceStatus.ok(""))), "a second status topic is refused");
            Server slow = new Server(new ServerOptions().service("JAVASLOW").listen("127.0.0.1:0"));
            slow.slowStatus(() -> {
                Thread.sleep(20);
                return ServiceStatus.ok("later");
            });
            Server bad = new Server(new ServerOptions().service("JAVABAD").listen("127.0.0.1:0"));
            bad.status(() -> null);
            Server broken = new Server(new ServerOptions().service("JAVABROKEN").listen("127.0.0.1:0"));
            broken.topic("status", req -> Map.of("summary", "no level"));
            try (Server a = s.start(); Server b = slow.start(); Server c = bad.start(); Server d = broken.start(); Server e = named.start()) {
                try (Client cl = Client.connect(new ClientOptions("127.0.0.1", e.port(0)))) {
                    Map<String, Object> info = Json.object(cl.request("info").content());
                    eq("JAVANAMED", info.get("service"));
                    eq("status-test 2.1", info.get("server"));
                }
                try (Client cl = Client.connect(new ClientOptions("127.0.0.1", a.port(0)))) {
                    ServiceStatus st = cl.status();
                    eq("error", st.level());
                    eq("db down", st.summary());
                    eq(Map.of("tries", 1L), st.fields());
                    eq("{\"level\":\"error\",\"summary\":\"db down\",\"tries\":2}", cl.request("status").contentJson());
                    Map<String, Object> info = Json.object(cl.request("info").content());
                    check(Json.write(info.get("topics")).contains("\"status\""), "info lists status");
                    eq("rata-dev " + Rata.VERSION + " (java)", info.get("server"));
                }
                try (Client cl = Client.connect(new ClientOptions("127.0.0.1", b.port(0)))) {
                    eq("later", cl.status().summary());
                }
                try (Client cl = Client.connect(new ClientOptions("127.0.0.1", c.port(0)))) {
                    eq("handler_failed", code(cl::status));
                }
                try (Client cl = Client.connect(new ClientOptions("127.0.0.1", d.port(0)))) {
                    eq("invalid_status", code(cl::status));
                }
                // The Rust client reads the Java server's status.
                if (rmp != null) {
                    String out = run(List.of(rmp.toString(), "test", "127.0.0.1:" + a.port(0), "status", "--plain", "--json"), null);
                    check(out.contains("\"level\":\"error\""), out);
                }
            }
        });
    }

    static boolean refused(Runnable r) {
        try {
            r.run();
            return false;
        } catch (IllegalArgumentException e) {
            return true;
        }
    }

    static void handlers() {
        test("handlers: quick ones in order, requests beyond maxInflight busy per connection", () -> {
            CountDownLatch gate = new CountDownLatch(1);
            Server s = new Server(new ServerOptions().listen("127.0.0.1:0").maxInflight(2).workers(4));
            List<String> threads = java.util.Collections.synchronizedList(new ArrayList<>());
            s.topic("quick", req -> {
                threads.add(Thread.currentThread().getName());
                return req.content();
            });
            s.slowTopic("held", req -> {
                threads.add(Thread.currentThread().getName());
                check(gate.await(20, TimeUnit.SECONDS), "the gate opened");
                return "released";
            });
            s.topic("raw", req -> Reply.raw((String) req.content()));
            s.topic("throws", req -> {
                throw new IllegalStateException("it broke");
            });
            s.topic("unjson", req -> new Object());
            s.topic("overflow", req -> {
                throw new StackOverflowError();
            });
            s.topic("peer", req -> List.of(String.valueOf(req.peer()), req.secret() == null, req.id(), req.ignored("w"), req.topic(),
                    req.connection() > 0, req.ignore()));
            check(TestKit.throwsA(IllegalArgumentException.class, () -> s.topic("quick", req -> 1)), "a duplicate");
            check(TestKit.throwsA(IllegalArgumentException.class, () -> s.topic("ping", req -> 1)), "a built-in");
            check(TestKit.throwsA(IllegalArgumentException.class, () -> s.topic("a.b", req -> 1)), "a bad name");
            try (Server started = s.start()) {
                check(TestKit.throwsA(IllegalStateException.class, () -> s.topic("late", req -> 1)), "a topic after start");
                check(TestKit.throwsA(IllegalStateException.class, s::start), "started twice");
                eq(List.of("127.0.0.1:" + s.port(0)), s.addresses());
                try (Client c = Client.connect(new ClientOptions("127.0.0.1", s.port(0)));
                        Client other = Client.connect(new ClientOptions("127.0.0.1", s.port(0)))) {
                    // Far more pipelined requests than maxInflight, even quick ones: two at a
                    // time are handed to the dispatch thread; the rest of those sent before
                    // it answers get busy, without reaching a handler.
                    for (int i = 0; i < 300; i++) c.send("quick", "q" + i, i, List.of());
                    List<Long> answered = new ArrayList<>();
                    int busyCount = 0;
                    for (int i = 0; i < 300; i++) {
                        Reply r = c.recv();
                        if (r.isOk()) {
                            answered.add((Long) r.content());
                        } else {
                            eq(List.of("busy", "2 requests already waiting"), List.of(r.error().get(0).code(), r.error().get(0).message()));
                            busyCount++;
                        }
                    }
                    check(busyCount > 0, "some are busy");
                    eq(List.of(0L, 1L), answered.subList(0, 2)); // the first two always go
                    // Up to maxInflight at a time: all answered, in order.
                    for (int i = 0; i < 300; i += 2) {
                        c.send("quick", "r" + i, i, List.of());
                        c.send("quick", "r" + (i + 1), i + 1, List.of());
                        eq(List.of((long) i, (long) i + 1), List.of(c.recv().content(), c.recv().content()));
                    }
                    check(threads.stream().allMatch(n -> n.startsWith("rmp-server")), "quick handlers on the dispatch thread: " + threads);
                    // Two held on one connection: a third is busy, and so is a quick one; another
                    // connection has its own count.
                    List<CompletableFuture<Reply>> held = List.of(c.requestAsync("held", null, List.of()), c.requestAsync("held", null, List.of()));
                    Thread.sleep(200);
                    Reply busy = c.request("held");
                    eq(List.of("error", "busy"), List.of(busy.status(), busy.error().get(0).code()));
                    busy = c.request("quick", 1);
                    eq(List.of("error", "busy"), List.of(busy.status(), busy.error().get(0).code()));
                    eq("ok", c.request("ping").status()); // built-in topics still go
                    CompletableFuture<Reply> theirs = other.requestAsync("held", null, List.of());
                    Thread.sleep(200);
                    gate.countDown();
                    for (CompletableFuture<Reply> f : List.of(held.get(0), held.get(1), theirs)) eq("released", f.get(10, TimeUnit.SECONDS).content());
                    eq(1L, c.request("quick", 1).content()); // places freed
                    check(threads.contains("rmp-worker"), "slow handlers on workers: " + threads);

                    eq(Map.of("a", List.of(1L)), c.request("raw", "{\"a\": [1]}").content());
                    Reply r = c.request("raw", "{nope");
                    eq(List.of("error", "handler_failed"), List.of(r.status(), r.error().get(0).code()));
                    check(r.error().get(0).message().contains("not JSON"), r.error().get(0).message());
                    r = c.request("throws");
                    eq(List.of("handler_failed", "it broke"), List.of(r.error().get(0).code(), r.error().get(0).message()));
                    r = c.request("unjson");
                    eq("handler_failed", r.error().get(0).code());
                    check(r.error().get(0).message().contains("as JSON"), r.error().get(0).message());
                    eq("handler_failed", c.request("overflow").error().get(0).code());
                    eq(1L, c.request("quick", 1).content()); // the dispatch thread lives on
                    r = c.request("peer", null, List.of("w"));
                    List<?> got = (List<?>) r.content();
                    check(((String) got.get(0)).matches("/127\\.0\\.0\\.1:\\d+"), (String) got.get(0));
                    eq(List.of(true, r.id(), true, "peer", true, List.of("w")), got.subList(1, got.size()));
                }
            }
            s.close(); // again: nothing
        });
        test("handlers: stop, and a port in use", () -> {
            new Server(new ServerOptions()).close(); // never started
            Server s = new Server(new ServerOptions().service("STOPPING").listen("127.0.0.1:0"));
            s.topic("x", req -> 1);
            s.start();
            try (Server taken = new Server(new ServerOptions().listen("127.0.0.1:" + s.port(0)))) {
                check(TestKit.throwsA(IOException.class, taken::start), "a port in use");
            }
            try (Client c = Client.connect(new ClientOptions("127.0.0.1", s.port(0)))) {
                eq(1L, c.request("x").content());
                s.close();
                String why = code(() -> c.request("x"));
                check(why.equals("shutdown") || why.equals("closed"), why);
                eq(why, code(() -> c.request("x"))); // broken for good
            }
            check(TestKit.throwsA(IllegalStateException.class, s::start), "restarted");
        });
        test("cluster: options, node, and primary-only topics outside a cluster", () -> {
            Server s = new Server(new ServerOptions().service("PRICES").listen("127.0.0.1:0"));
            s.topic("set", req -> "set");
            check(TestKit.throwsA(IllegalArgumentException.class, () -> s.primaryOnly("nope")), "no such topic");
            s.primaryOnly("set").primaryOnly("set");
            try (Server started = s.start()) {
                check(TestKit.throwsA(IllegalStateException.class, () -> s.primaryOnly("set")), "after start");
                // A server that follows no node serves its primary-only topics.
                try (Client c = Client.connect(new ClientOptions("127.0.0.1", s.port(0)))) {
                    eq("set", c.request("set").content());
                    eq(Optional.empty(), c.node());
                    eq(false, c.follows());
                }
                // Wanting the primary of a server that says nothing of its node: served.
                ClientOptions o = new ClientOptions("127.0.0.1", s.port(0)).want("primary").reconnectTimeout(Duration.ofSeconds(2));
                eq(List.of("primary", 2000L), List.of(o.want, o.reconnectTimeout.toMillis()));
                check(o.toJson().contains("\"want\":\"primary\""), o.toJson());
                try (Client c = Client.connect(o)) {
                    eq("set", c.request("set").content());
                    eq(Optional.empty(), c.node());
                    eq(true, c.follows());
                }
                o.localOnly();
                eq(List.of("local", List.of()), List.of(o.want, o.alternates));
                check(o.reconnectTimeout == null, "no reconnecting");
                try (Client c = Client.connect(o.want("any"))) {
                    eq(false, c.follows());
                    eq("ok", c.request("ping").status());
                }
                o.want(null);
                check(TestKit.throwsA(IllegalArgumentException.class, () -> o.want("primary-ish")), "a want");
            }
            NodeInfo n = new NodeInfo("PRICES", "NY1", "PRIMARY", 7, Optional.empty());
            check(n.isPrimary() && !new NodeInfo("PRICES", "NY2", "SECONDARY", 7, Optional.of("NY1")).isPrimary(), "isPrimary");
        });
    }

    static void client(Path rmp) throws Exception {
        int[] ports = freePorts(2);
        Process proc = new ProcessBuilder(rmp.toString(), "conformance-server", "--port", String.valueOf(ports[0]))
                .redirectErrorStream(true).start();
        try {
            // Wait for it to say it is serving, then let its output drain.
            java.io.BufferedReader out = new java.io.BufferedReader(new java.io.InputStreamReader(proc.getInputStream(), StandardCharsets.UTF_8));
            String line = out.readLine();
            if (line == null || !line.startsWith("conformance server: open on")) throw new IOException("the conformance server didn't start: " + line);
            Thread drain = new Thread(() -> {
                try {
                    while (out.readLine() != null) {
                        // Discard.
                    }
                } catch (IOException ignored) {
                    // It exited.
                }
            });
            drain.setDaemon(true);
            drain.start();
            ClientOptions plain = new ClientOptions("127.0.0.1", ports[0]).partition('P');
            test("client: requests", () -> {
                try (Client c = Client.connect(plain)) {
                    Reply r = c.request("echo", Map.of("a", List.of(1, "two")));
                    eq("ok", r.status());
                    eq("echo", r.topic());
                    eq("{\"a\":[1,\"two\"]}", r.contentJson());
                    check(r.id().endsWith("P"), "partition in " + r.id());
                    r = c.request("warn");
                    eq("warn", r.status());
                    eq(null, r.contentJson());
                    eq(List.of("w1"), r.warningCodes());
                    eq("done", c.request("warn", null, List.of("w1")).content());
                    r = c.request("warn", "error", List.of("w1", "e1"));
                    eq(1, r.error().size());
                    eq("unknown_topic", c.request("nope").error().get(0).code());
                    eq("handler_failed", c.request("fail").error().get(0).code());
                    eq(4L, Json.object(c.request("info").content()).get("max_inflight"));
                    CompletableFuture<Reply> slow = c.requestAsync("slow", 300, List.of());
                    CompletableFuture<Reply> fast = c.requestAsync("echo", 1, List.of());
                    eq("1", fast.get().contentJson());
                    check(!slow.isDone(), "slow finished before echo");
                    eq("300", slow.get().contentJson());
                    c.send("slow", "a", 200, List.of());
                    c.send("echo", "b", 1, List.of());
                    eq("b", c.recv().id());
                    eq("a", c.recv().id());
                    eq("invalid_content", code(() -> c.request("echo", new Object())));
                }
            });
            test("client: many at once, from many threads", () -> {
                try (Client c = Client.connect(plain)) {
                    List<CompletableFuture<Reply>> all = new ArrayList<>();
                    for (int i = 0; i < 200; i++) all.add(c.requestAsync("echo", i, List.of()));
                    for (int i = 0; i < 200; i++) eq(String.valueOf(i), all.get(i).get(10, TimeUnit.SECONDS).contentJson());
                    List<Thread> threads = new ArrayList<>();
                    List<Object> got = java.util.Collections.synchronizedList(new ArrayList<>());
                    for (int t = 0; t < 8; t++) {
                        int k = t;
                        Thread th = new Thread(() -> {
                            for (int i = 0; i < 25; i++) got.add(c.request("echo", k * 100 + i).content());
                        });
                        threads.add(th);
                        th.start();
                    }
                    for (Thread th : threads) th.join();
                    eq(200, got.size());
                }
            });
            test("client: close and timeouts", () -> {
                Client c = Client.connect(new ClientOptions("127.0.0.1", ports[0]).requestTimeout(Duration.ofMillis(3000)));
                CompletableFuture<Reply> waiting = c.requestAsync("slow", 2000, List.of());
                Thread.sleep(100);
                c.close();
                try {
                    waiting.get(5, TimeUnit.SECONDS);
                    throw new AssertionError("no failure");
                } catch (ExecutionException e) {
                    eq("closed", ((RmpException) e.getCause()).code());
                }
                eq("closed", code(() -> c.request("ping")));
                eq("closed", code(() -> c.send("ping", null, null, List.of())));
                CompletableFuture<Reply> late = c.requestAsync("ping", null, List.of());
                check(late.isCompletedExceptionally(), "a future after close");
                eq("closed", code(() -> {
                    try {
                        late.get();
                    } catch (ExecutionException e) {
                        throw (RmpException) e.getCause();
                    }
                }));
                c.close(); // again: nothing
                try (Client d = Client.connect(new ClientOptions("127.0.0.1", ports[0]).requestTimeout(Duration.ofMillis(300)))) {
                    eq("timeout", code(() -> d.request("slow", 2000)));
                    eq("timeout", code(d::recv));
                    eq("ok", d.request("ping").status()); // the connection is still good
                }
            });
            test("client: an async timeout is an RmpException", () -> {
                // Found by dev/fuzz/FuzzClient.java: requestAsync used to fail
                // with java.util.concurrent.TimeoutException.
                try (Client c = Client.connect(new ClientOptions("127.0.0.1", ports[0]).requestTimeout(Duration.ofMillis(100)))) {
                    try {
                        c.requestAsync("slow", 2000, List.of()).get();
                        throw new AssertionError("no timeout");
                    } catch (java.util.concurrent.ExecutionException e) {
                        check(e.getCause() instanceof RmpException, "cause is " + e.getCause());
                        eq("timeout", ((RmpException) e.getCause()).code());
                    }
                    eq("timeout", code(() -> c.request("slow", 2000)));
                }
            });
            test("client: secrets", () -> {
                ClientOptions s = new ClientOptions("127.0.0.1", ports[1]).secret(SECRET);
                try (Client c = Client.connect(s)) {
                    check(c.challenged(), "challenged");
                    eq("ok", c.request("ping").status());
                }
                // The rejection can arrive while connect is still waiting
                // for the challenge (the I/O thread answers it), so it
                // may come from connect or from the first request.
                eq("auth_invalid", code(() -> {
                    try (Client wrong = Client.connect(new ClientOptions("127.0.0.1", ports[1]).secret(Secrets.newSecret()))) {
                        wrong.request("ping");
                    }
                }));
                eq("auth_required", code(() -> {
                    try (Client none = Client.connect(new ClientOptions("127.0.0.1", ports[1]))) {
                        none.request("ping");
                    }
                }));
            });
            test("client: status", () -> {
                try (Client c = Client.connect(plain)) {
                    ServiceStatus st = c.status();
                    eq("warn", st.level());
                    eq("conformance server status", st.summary());
                    eq(Map.of("answer", 42L), st.fields());
                    eq(st, c.statusAsync().get());
                }
                try (Client c = Client.connect(new ClientOptions("127.0.0.1", ports[1]).secret(SECRET))) {
                    eq("unknown_topic", code(c::status));
                }
            });
            test("client: errors", () -> {
                eq("connect_failed", code(() -> Client.connect(new ClientOptions("127.0.0.1", 1))));
                RataException e = TestKit.thrown(() -> Client.connect(new ClientOptions("localhost", 1)));
                check(e instanceof RmpException && e.code().equals("connect_failed") && !e.detail().isBlank(), e.toString());
                eq("tls_mismatch", code(() -> Client.connect(new ClientOptions("127.0.0.1", ports[0]).trustDefault(null))));
                eq("invalid_argument", code(() -> Client.connect(new ClientOptions("127.0.0.1", ports[0]).secret("hunter2"))));
                Path notPem = Files.createTempFile("rata-dev-java-", ".crt");
                try {
                    Files.writeString(notPem, "not a certificate\n");
                    check(TestKit.throwsA(IOException.class, () -> new ClientOptions("localhost", 1).trust(notPem)), "not PEM");
                } finally {
                    Files.delete(notPem);
                }
                check(TestKit.throwsA(IOException.class, () -> new ClientOptions("localhost", 1).trust(notPem)), "no file");
            });
        } finally {
            proc.destroy();
            proc.waitFor();
        }
    }

    static void install(Path rata) {
        test("install: TLS and connectService", () -> {
            int port = freePorts(1)[0];
            Path tmp = Files.createTempDirectory("rata-dev-java-tls-");
            try {
                Path root = init(rata, tmp, "a", port);
                Path other = init(rata, tmp, "b", port);
                eq("invalid_argument", code(() -> ServerOptions.forService("NOPE", root.toString())));
                RataException unknown = TestKit.thrown(() -> ClientOptions.forService("NOPE", root.toString()));
                check(unknown instanceof RmpException && unknown.getMessage().contains("unknown service \"NOPE\""), unknown.getMessage());
                try (Server s = new Server(ServerOptions.forService("rata_monitor", root.toString()).server("tls-test 1.0"))) {
                    s.topic("echo", Request::content);
                    s.start();
                    try (Client c = Client.connect(ClientOptions.forService("RATA_MONITOR", root.toString()))) {
                        eq("hi", c.request("echo", "hi").content());
                    }
                    try (Client c = Client.connectService("rata_monitor", root.toString())) {
                        eq("hi", c.request("echo", "hi").content());
                        Map<String, Object> info = Json.object(c.request("info").content());
                        eq(List.of("RATA_MONITOR", "tls-test 1.0"), List.of(info.get("service"), info.get("server")));
                    }
                    Path ca = root.resolve("work").resolve("public").resolve("ca.crt");
                    try (Client c = Client.connect(new ClientOptions("localhost", port).trust(ca))) {
                        eq("ok", c.request("ping").status());
                    }
                    try (Client c = Client.connect(new ClientOptions("127.0.0.1", port))) {
                        eq("ok", c.request("ping").status());
                    }
                    Path otherCa = other.resolve("work").resolve("public").resolve("ca.crt");
                    eq("untrusted_cert", code(() -> {
                        try {
                            Client.connect(new ClientOptions("localhost", port).trust(otherCa));
                        } catch (IOException e) {
                            throw new UncheckedIOException(e);
                        }
                    }));
                }
            } finally {
                deleteTree(tmp);
            }
        });
    }

    static Path init(Path rata, Path tmp, String name, int port) throws Exception {
        Path root = tmp.resolve(name);
        run(List.of(rata.toString(), "init", root.toString()), null);
        Path cfg = root.resolve("core").resolve("cfg").resolve("service.toml");
        // The monitor's port, relative to the base port ("+67") or not.
        Files.writeString(cfg, Files.readString(cfg).replace("port          = \"+67\"", "port          = " + port)
                .replace("port          = 7767", "port          = " + port));
        run(List.of(rata.toString(), "install"), Map.of("RATA", root.toString()));
        return root;
    }
}
