package io.github.markuskimius.rata.rmp;

import java.io.IOException;
import java.io.UncheckedIOException;
import java.math.BigDecimal;
import java.net.ServerSocket;
import java.nio.charset.StandardCharsets;
import java.nio.file.FileVisitResult;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.Paths;
import java.nio.file.SimpleFileVisitor;
import java.nio.file.attribute.BasicFileAttributes;
import java.time.Duration;
import java.util.ArrayList;
import java.util.List;
import java.util.Map;
import java.util.concurrent.CompletableFuture;

/**
 * Tests, run with plain java (see test.sh). Some use the rata and rmp
 * binaries: set RATA_BIN and RMP_BIN, or build them (cargo build) so
 * target/debug has them.
 */
public final class RmpTest {
    static final String SECRET = "rmp1_AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8";
    static final Path REPO = Paths.get(System.getProperty("rmp.repo", "../..")).toAbsolutePath().normalize();
    static int passed, failed, skipped;

    private RmpTest() {}

    interface Body {
        void run() throws Exception;
    }

    static void test(String name, Body b) {
        try {
            b.run();
            passed++;
            System.out.println("ok    " + name);
        } catch (Throwable t) {
            failed++;
            System.out.println("FAIL  " + name);
            t.printStackTrace(System.out);
        }
    }

    static void skip(String name, String why) {
        skipped++;
        System.out.println("skip  " + name + " (" + why + ")");
    }

    static void eq(Object want, Object got) {
        if (want == null ? got != null : !want.equals(got)) throw new AssertionError("expected <" + want + "> but got <" + got + ">");
    }

    static void check(boolean ok, String what) {
        if (!ok) throw new AssertionError(what);
    }

    static String code(Runnable r) {
        try {
            r.run();
        } catch (RmpException e) {
            return e.code();
        }
        throw new AssertionError("no RmpException");
    }

    static Path binary(String name) {
        String env = System.getenv(name.toUpperCase() + "_BIN");
        if (env != null && !env.isEmpty()) return Paths.get(env);
        boolean win = System.getProperty("os.name").startsWith("Windows");
        Path p = REPO.resolve("target").resolve("debug").resolve(name + (win ? ".exe" : ""));
        return Files.isRegularFile(p) ? p : null;
    }

    static int[] freePorts(int n) throws IOException {
        for (;;) {
            int base;
            try (ServerSocket s = new ServerSocket(0)) {
                base = s.getLocalPort();
            }
            if (base + n > 65535) continue;
            List<ServerSocket> held = new ArrayList<>();
            boolean ok = true;
            try {
                for (int p = base; p < base + n; p++) held.add(new ServerSocket(p));
            } catch (IOException e) {
                ok = false;
            } finally {
                for (ServerSocket s : held) s.close();
            }
            if (ok) {
                int[] out = new int[n];
                for (int i = 0; i < n; i++) out[i] = base + i;
                return out;
            }
        }
    }

    static String run(List<String> cmd, Map<String, String> env) throws Exception {
        ProcessBuilder pb = new ProcessBuilder(cmd).redirectErrorStream(true);
        if (env != null) pb.environment().putAll(env);
        Process p = pb.start();
        String out = new String(p.getInputStream().readAllBytes(), StandardCharsets.UTF_8);
        int code = p.waitFor();
        if (code != 0) throw new AssertionError(cmd + " exited " + code + ":\n" + out);
        return out;
    }

    /** The conformance topics (rmp/conformance/README.md) in Java. */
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

    static void deleteTree(Path root) throws IOException {
        Files.walkFileTree(root, new SimpleFileVisitor<Path>() {
            @Override
            public FileVisitResult visitFile(Path f, BasicFileAttributes a) throws IOException {
                f.toFile().setWritable(true);
                Files.delete(f);
                return FileVisitResult.CONTINUE;
            }

            @Override
            public FileVisitResult preVisitDirectory(Path d, BasicFileAttributes a) {
                d.toFile().setWritable(true);
                return FileVisitResult.CONTINUE;
            }

            @Override
            public FileVisitResult postVisitDirectory(Path d, IOException e) throws IOException {
                Files.delete(d);
                return FileVisitResult.CONTINUE;
            }
        });
    }

    public static void main(String[] args) throws Exception {
        wire();
        Path rmp = binary("rmp");
        status(rmp);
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
        System.out.println(passed + " passed, " + failed + " failed, " + skipped + " skipped");
        System.exit(failed == 0 ? 0 : 1);
    }

    static void wire() {
        test("the spec test vector", () -> {
            eq("yj2odqGAjsdLgKZfZRjqP9Wq8Hi4_op9yt6nxoWmO0Y", Wire.proof(SECRET, "ZGVmZ2hpamtsbW5vcHFycw"));
            eq("a", Wire.verify(List.<String[]>of(new String[] {"a", SECRET}), "ZGVmZ2hpamtsbW5vcHFycw", "yj2odqGAjsdLgKZfZRjqP9Wq8Hi4_op9yt6nxoWmO0Y"));
            check(Wire.validSecret(Wire.newSecret()), "new secret is valid");
            eq(List.of(SECRET), Wire.parseSecrets("x", "# c\n" + SECRET + "\n"));
        });
        test("accept key", () -> eq("s3pPLMBiTxaQ9kYGzzhZRbK+xOo=", Wire.acceptKey("dGhlIHNhbXBsZSBub25jZQ==")));
        test("frames", () -> {
            for (int n : new int[] {0, 5, 125, 126, 1000, 65535, 65536, 70000}) {
                byte[] p = new byte[n];
                for (int i = 0; i < n; i++) p[i] = (byte) (i % 251);
                for (boolean mask : new boolean[] {false, true}) {
                    Wire.Frame f = Wire.read(new java.io.ByteArrayInputStream(Wire.encode(Wire.OP_TEXT, p, mask)), mask, 1 << 20);
                    eq(Wire.OP_TEXT, f.op);
                    check(java.util.Arrays.equals(p, f.payload), "payload of " + n);
                }
            }
            try {
                Wire.read(new java.io.ByteArrayInputStream(new byte[] {0x01, (byte) 0x80, 0, 0, 0, 0}), true, 100);
                throw new AssertionError("a fragment was accepted");
            } catch (Wire.FrameException e) {
                eq(Wire.CLOSE_PROTOCOL, e.close);
            }
        });
        test("ids", () -> {
            var p = IdGen.defaultPrefix("CORP\\mark");
            eq("MAST", p.apply("status"));
            eq("QXXX", IdGen.defaultPrefix("q").apply("x"));
            IdGen g = new IdGen(p, 'B');
            String a = g.next("status");
            check(!a.equals(g.next("status")), "ids differ");
            eq("MAST", IdGen.split(a)[0]);
            eq("B", IdGen.split(a)[2]);
        });
        test("json", () -> {
            String text = "{\"a\":[1,-2.5e3,\"x\\n\\u00e9\",true,null,{}],\"b\":123456789012345678901234567890}";
            Object v = Json.parse(text);
            Map<String, Object> m = Json.object(v);
            eq(1L, ((List<?>) m.get("a")).get(0));
            eq(new BigDecimal("-2.5e3"), ((List<?>) m.get("a")).get(1));
            eq("x\né", ((List<?>) m.get("a")).get(2));
            eq(Json.NULL, ((List<?>) m.get("a")).get(4));
            eq(m, Json.parse(Json.write(v)));
            for (String badJson : new String[] {"", "{", "[1,]", "01", "\"\\x\"", "tru", "1 2", "{\"a\" 1}"}) {
                try {
                    Json.parse(badJson);
                    throw new AssertionError("accepted " + badJson);
                } catch (Json.ParseException expected) {
                    // Good.
                }
            }
        });
        test("messages", () -> {
            eq("{\"type\":\"request\",\"topic\":\"status\",\"id\":\"1\",\"content\":{\"host\":false}}", Wire.request("status", "1", List.of(), "{\"host\":false}"));
            eq("{\"type\":\"reply\",\"topic\":\"ping\",\"status\":\"ok\"}", Wire.replyOk("ping", null, null));
            Reply r = Reply.issues(List.of(Issue.warn("w", "x"), Issue.error("e", "y")));
            eq("error", r.status());
            eq("e", r.error().get(0).code());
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
        test("the version matches pom.xml", () -> {
            String pom = Files.readString(REPO.resolve("rmp/java/pom.xml"));
            // The project's own <version> is the first one indented by two spaces (as rmp/set-version.sh finds it).
            java.util.regex.Matcher m = java.util.regex.Pattern.compile("(?m)^  <version>([^<]+)</version>").matcher(pom);
            check(m.find(), "no version in pom.xml");
            eq(m.group(1), Rmp.VERSION);
            eq("rata-rmp " + Rmp.VERSION + " (java)", new ServerOptions().server);
        });
        test("secret files", () -> {
            Path tmp = Files.createTempFile("rmp-java-", ".secret");
            try {
                String other = Wire.newSecret();
                Files.writeString(tmp, "# rata secret\r\n\n  " + SECRET + "  \r\n" + other + "\n");
                eq(List.of(SECRET, other), Secrets.read(tmp));
                eq(SECRET, Secrets.readFirst(tmp));
                Files.writeString(tmp, "# none\n");
                eq("invalid_argument", code(() -> {
                    try {
                        Secrets.readFirst(tmp);
                    } catch (IOException e) {
                        throw new UncheckedIOException(e);
                    }
                }));
                Files.writeString(tmp, SECRET + "\nnot a secret\n");
                eq("invalid_argument", code(() -> {
                    try {
                        Secrets.read(tmp);
                    } catch (IOException e) {
                        throw new UncheckedIOException(e);
                    }
                }));
            } finally {
                Files.delete(tmp);
            }
            try {
                Secrets.readFirst(tmp);
                throw new AssertionError("read a missing file");
            } catch (IOException expected) {
                // Good.
            }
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
                    eq("rata-rmp " + Rmp.VERSION + " (java)", info.get("server"));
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
            test("client: an async timeout is an RmpException", () -> {
                // Found by rmp/fuzz/FuzzClient.java: requestAsync used to fail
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
                // for the challenge (the reader thread answers it), so it
                // may come from connect or from the first request.
                eq("auth_invalid", code(() -> {
                    try (Client wrong = Client.connect(new ClientOptions("127.0.0.1", ports[1]).secret(Wire.newSecret()))) {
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
                eq("tls_mismatch", code(() -> {
                    try {
                        Client.connect(new ClientOptions("127.0.0.1", ports[0]).trustDefault(null));
                    } catch (IOException e) {
                        throw new UncheckedIOException(e);
                    }
                }));
            });
        } finally {
            proc.destroy();
            proc.waitFor();
        }
    }

    static void install(Path rata) {
        test("install: TLS and connectService", () -> {
            int port = freePorts(1)[0];
            Path tmp = Files.createTempDirectory("rmp-java-");
            try {
                Path root = init(rata, tmp, "a", port);
                Path other = init(rata, tmp, "b", port);
                try (Server s = new Server(ServerOptions.forService("rata_monitor", root.toString()))) {
                    s.topic("echo", Request::content);
                    s.start();
                    try (Client c = Client.connect(ClientOptions.forService("RATA_MONITOR", root.toString()))) {
                        eq("hi", c.request("echo", "hi").content());
                    }
                    try (Client c = Client.connectService("rata_monitor", root.toString())) {
                        eq("hi", c.request("echo", "hi").content());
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
        Files.writeString(cfg, Files.readString(cfg).replace("port          = 7767", "port          = " + port));
        run(List.of(rata.toString(), "install"), Map.of("RATA", root.toString()));
        return root;
    }
}
