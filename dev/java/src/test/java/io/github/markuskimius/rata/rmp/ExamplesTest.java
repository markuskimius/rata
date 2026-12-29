package io.github.markuskimius.rata.rmp;

import static io.github.markuskimius.rata.TestKit.REPO;
import static io.github.markuskimius.rata.TestKit.WINDOWS;
import static io.github.markuskimius.rata.TestKit.check;
import static io.github.markuskimius.rata.TestKit.contains;
import static io.github.markuskimius.rata.TestKit.eq;
import static io.github.markuskimius.rata.TestKit.exec;
import static io.github.markuskimius.rata.TestKit.test;

import io.github.markuskimius.rata.Json;
import io.github.markuskimius.rata.Scratch;
import io.github.markuskimius.rata.TestKit;
import io.github.markuskimius.rata.internal.NativeLoader;
import java.io.File;
import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.Paths;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.concurrent.TimeUnit;
import java.util.regex.Pattern;
import java.util.spi.ToolProvider;

/**
 * The examples in dev/examples/java, which the book's Java chapters show:
 * the quick starts (the guide's and the README's); the PRICES service run
 * by rata in a scratch install from one jar (the library, its native
 * libraries, and the example), with the first program (MonitorStatus) and
 * the client run against it as programs; and the library chapters'
 * programs (Services, Jobs, Rex) against a scratch install with services,
 * a monitor, and jobs, and Node against one without a cluster. (The examples' own tests, PricesTest, run on their
 * own: see test.sh.)
 *
 * <p>{@code -Drata.examples} names a folder with the library's classes and
 * the examples' (test.sh builds it); {@code -Drata.natives} one with the
 * jar's native library resources.
 */
public final class ExamplesTest {
    static final Path EXAMPLES = Paths.get(System.getProperty("rata.examples", "build/examples")).toAbsolutePath().normalize();
    static final Path NATIVES = Paths.get(System.getProperty("rata.natives", "build/natives")).toAbsolutePath().normalize();
    static final Path JAVA = Paths.get(System.getProperty("java.home"), "bin", WINDOWS ? "java.exe" : "java");

    private ExamplesTest() {}

    /** An argument with quotes in it: on Windows, ProcessBuilder passes them
     * unescaped, and the program's command-line parsing would strip them. */
    static String quoted(String arg) {
        return WINDOWS ? arg.replace("\"", "\\\"") : arg;
    }

    /** java with the examples on the class path, and this JVM's native library. */
    static List<String> java(String... args) {
        List<String> cmd = new ArrayList<>(List.of(JAVA.toString(), "--enable-native-access=ALL-UNNAMED"));
        String own = System.getProperty(NativeLoader.PROPERTY);
        if (own != null) cmd.add("-D" + NativeLoader.PROPERTY + "=" + Paths.get(own).toAbsolutePath());
        cmd.addAll(List.of("-cp", EXAMPLES.toString()));
        cmd.addAll(List.of(args));
        return cmd;
    }

    /** Run an example's main class; it must exit {@code code}: its output. */
    static String example(Map<String, String> env, int code, String... args) throws Exception {
        List<String> cmd = java(args);
        Object[] r = exec(cmd, env);
        if ((int) r[0] != code) throw new AssertionError(cmd + " exited " + r[0] + ":\n" + r[1]);
        return (String) r[1];
    }

    static String example(Map<String, String> env, String... args) throws Exception {
        return example(env, 0, args);
    }

    static void quickstarts() {
        test("examples: the quick start", () -> {
            int port = TestKit.freePorts(1)[0];
            eq("ok hello, world\n", example(null, "Quickstart", String.valueOf(port)));
        });
        test("examples: the README's quick start", () -> {
            // The package's README (Maven Central links it) has its own copy.
            String readme = Files.readString(REPO.resolve("dev/java/README.md")).replace("\r\n", "\n");
            String code = readme.split("```java\n", 2)[1].split("```", 2)[0];
            int port = TestKit.freePorts(1)[0];
            Path tmp = Files.createTempDirectory("rata-dev-java-readme-");
            try {
                Path src = tmp.resolve("Hello.java");
                Files.writeString(src, code.replace("7771", String.valueOf(port)));
                eq("ok hello, world\n", example(null, src.toString())); // java runs a source file
            } finally {
                TestKit.deleteTree(tmp);
            }
        });
    }

    /** A TOML basic string. */
    static String toml(String s) {
        return "\"" + s.replace("\\", "\\\\").replace("\"", "\\\"") + "\"";
    }

    /** PRICES as a rata service, as "Running under rata" describes. */
    static void underRata(Path rata, Path rmp) throws Exception {
        Path tmp = Files.createTempDirectory("rata-dev-java-examples-");
        Path root = tmp.resolve("rata");
        Map<String, String> env = Map.of("RATA", root.toString());
        int port = TestKit.freePorts(1)[0];
        boolean[] started = {false};
        try {
            test("examples: PRICES starts under rata", () -> {
                TestKit.run(List.of(rata.toString(), "init", root.toString()), null);
                Files.createDirectories(root.resolve("bin"));
                // The guide's prices.jar: the library (with its native
                // libraries) and the example in one jar.
                ToolProvider jar = ToolProvider.findFirst("jar").orElseThrow();
                int code = jar.run(System.out, System.err, "--create", "--file", root.resolve("bin/prices.jar").toString(),
                        "--main-class", "PricesServer", "-C", EXAMPLES.toString(), ".", "-C", NATIVES.toString(), ".");
                eq(0, code);
                TestKit.run(List.of(rata.toString(), "secret", root.resolve("core/private/prices.secret").toString()), env);
                // The service.toml entry from docs/develop/java/rmp.md, with this JVM and a free port.
                String start = "[" + toml(JAVA.toString()) + (WINDOWS ? ", \"-Xrs\"" : "") + ", \"--enable-native-access=ALL-UNNAMED\", \"-jar\", \"${RATA}/bin/prices.jar\"]";
                Path cfg = root.resolve("core/cfg/service.toml");
                Files.writeString(cfg, Files.readString(cfg) + "\n[[service]]\nname   = \"PRICES\"\nstart  = " + start
                        + "\nport   = " + port + "\nsecret = \"prices.secret\"\n");
                TestKit.run(List.of(rata.toString(), "install"), env);
                started[0] = true;
                TestKit.run(List.of(rata.toString(), "start", "PRICES"), env);
                long deadline = System.nanoTime() + TimeUnit.SECONDS.toNanos(30);
                for (;;) {
                    Object[] r = exec(List.of(rmp.toString(), "test", "PRICES", "ping"), env);
                    if ((int) r[0] == 0) break;
                    if (System.nanoTime() > deadline) throw new AssertionError("PRICES never answered: " + r[1] + "\nlog:\n" + logs(root));
                    Thread.sleep(200);
                }
            });
            if (!started[0]) return;

            test("examples: the first program (MonitorStatus)", () -> {
                // getting-started.md's program, asking PRICES instead of RATA_MONITOR.
                String out = example(env, "MonitorStatus", "PRICES");
                check(Pattern.compile("^PRICES: ok  3 prices, changed \\d+s ago\n$").matcher(out).find(), out);
                // A name the install doesn't have: the message, and exit code 1.
                out = example(env, 1, "MonitorStatus", "NOPE");
                contains(out, "NOPE: unknown service \"NOPE\" (RMP services: ");
                contains(out, "(invalid_argument)");
            });

            test("examples: the client", () -> {
                // First: it changes nothing (the change isn't confirmed).
                String out = example(env, "PricesClient");
                check(out.startsWith("PRICES isn't in a cluster\nAAPL: 187.5\n"), out); // the install is no cluster
                contains(out, "AAPL: 187.5\n");
                contains(out, "XYZ: error: no price for XYZ (unknown_symbol)\n");
                contains(out, "AAPL: warn: AAPL moves 33%, from 187.5 to 250.0 (big_move)\n");
                check(!out.contains("set to"), "not confirmed, yet set:\n" + out);
                contains(out, "AAPL 187.5, MSFT 410.25, NVDA 129.0\n");
                contains(out, "report: {\"count\":3,\"average\":242.25}\n");
                contains(out, "status: ok 3 prices, changed ");
                contains(out, "{symbols=3, age_secs=");
            });

            test("examples: the client, confirmed, then direct", () -> {
                contains(example(env, "PricesClient", "--yes"), "AAPL: set to 250.0\n");
                String out = example(env, "PricesClient", "--direct", String.valueOf(port), "--yes");
                contains(out, "AAPL: 250.0\n"); // set by the run before
                contains(out, "AAPL: set to 250.0\n"); // no move, so no warning
                check(!out.contains("big_move"), out);
            });

            test("examples: rmp test and rata status -v", () -> {
                String out = TestKit.run(List.of(rmp.toString(), "test", "PRICES", "price", quoted("\"NVDA\"")), env);
                contains(out, "\"price\": 129.0");
                out = TestKit.run(List.of(rata.toString(), "status", "-v", "PRICES"), env);
                check(Pattern.compile("    status     OK +3 prices, changed").matcher(out).find(), out);
            });

            test("examples: info reports the program", () -> {
                try (Client c = Client.connectService("PRICES", root.toString())) {
                    Map<String, Object> info = Json.object(c.request("info").content());
                    eq("PRICES", info.get("service"));
                    eq("prices-example 1.0", info.get("server"));
                }
            });

            test("examples: a wrong secret is refused", () -> {
                ClientOptions o = new ClientOptions("localhost", port).trustDefault(root.resolve("work/public"))
                        .secret("rmp1_" + "A".repeat(43));
                eq("auth_invalid", TestKit.code(() -> {
                    try (Client c = Client.connect(o)) {
                        c.request("ping");
                    }
                }));
            });

            test("examples: rata stop stops PRICES cleanly", () -> {
                try (Client c = Client.connect(ClientOptions.forService("PRICES", root.toString()))) {
                    eq("ok", c.request("ping").status());
                    long t0 = System.nanoTime();
                    TestKit.run(List.of(rata.toString(), "stop", "PRICES"), env);
                    started[0] = false;
                    long ms = TimeUnit.NANOSECONDS.toMillis(System.nanoTime() - t0);
                    // Not killed after stop_timeout (10 s): it stopped on SIGTERM (CTRL_BREAK).
                    check(ms < 8000, "rata stop took " + ms + " ms\nlog:\n" + logs(root));
                    String code = TestKit.code(() -> c.request("ping"));
                    // On Unix the shutdown hook closes the server, which tells its
                    // clients; on Windows, -Xrs, the JVM just exits, and the client
                    // may see the connection closed or reset.
                    check(code.equals("shutdown")
                            || (WINDOWS && (code.equals("closed") || code.equals("connect_failed"))), code);
                }
            });
        } finally {
            if (started[0]) {
                try {
                    TestKit.run(List.of(rata.toString(), "stop", "PRICES"), env);
                } catch (Throwable t) {
                    System.out.println("rata stop PRICES: " + t);
                }
            }
            TestKit.deleteTree(tmp);
        }
    }

    static String logs(Path root) throws IOException {
        StringBuilder sb = new StringBuilder();
        File[] files = root.resolve("work/log").toFile().listFiles((d, n) -> n.startsWith("PRICES_"));
        if (files != null) for (File f : files) sb.append(new String(Files.readAllBytes(f.toPath()), StandardCharsets.UTF_8));
        return sb.toString();
    }

    /** Words joined by one space, ignoring how wide the columns are. */
    static String squeeze(String s) {
        return String.join(" ", s.trim().split("\\s+"));
    }

    /** Services, Jobs, and Rex, against a scratch install with WEB, IDLE
     * (only started by name), RATA_MONITOR (a copy of rata-monitor in
     * $RATA/bin), a remote service FAR, and jobs OK, FAIL (exit 3), and SLOW. */
    static void libraryChapters() throws Exception {
        try (Scratch sc = new Scratch("library")) {
            Path monitor = sc.monitorCopy();
            sc.write("service.toml", "[[service]]\nname = \"RATA_MONITOR\"\ndescription = \"rata Monitor\"\nstart = "
                    + Scratch.tomlArgs(List.of(monitor.toString())) + "\nexplicit_stop = true\n\n"
                    + "[[service]]\nname = \"WEB\"\ndescription = \"Web server\"\nstart = " + sc.svc("WEB") + "\n\n"
                    + "[[service]]\nname = \"IDLE\"\nstart = " + sc.svc("IDLE") + "\nexplicit_start = true\n\n"
                    + "[[service]]\nname = \"FAR\"\nhost = \"far.example.com\"\nport = 7767\n");
            sc.write("monitor.toml", "interval = 5\nsystem = false\n");
            sc.write("cron.toml", "[[job]]\nname = \"OK\"\ncommand = " + sc.svc("OK", "--exit-now", "0") + "\n\n"
                    + "[[job]]\nname = \"FAIL\"\ncommand = " + sc.svc("FAIL", "--exit-now", "3") + "\n\n"
                    + "[[job]]\nname = \"SLOW\"\ncommand = " + sc.svc("SLOW", "--exit-after", "60") + "\nstop_timeout = \"3s\"\n");
            sc.started.addAll(List.of("WEB", "IDLE", "RATA_MONITOR"));
            Map<String, String> env = new HashMap<>();
            env.put("RATA", sc.root.toString());
            env.put("RATA_LOCK_TIMEOUT", "10");
            env.put("PATH", TestKit.binary("rata-cron").getParent() + File.pathSeparator + System.getenv("PATH"));

            test("examples: Services and Jobs (the install, its services, the monitor, and jobs)", () -> {
                String out = squeeze(example(env, "Services"));
                for (String want : new String[] {"install " + sc.root + " ", "RATA_MONITOR rata Monitor ",
                        "WEB Web server IDLE [started only by name]", "FAR [remote, far.example.com:7767]",
                        "RATA_MONITOR stopped WEB stopped IDLE stopped"}) {
                    contains(out, want);
                }
                check(example(env, "Services", "start", "web").startsWith("start WEB: started, pid "), "start web");
                example(env, "Services", "start", "RATA_MONITOR");
                check(Pattern.compile("WEB running pid \\d+, up \\d+s").matcher(squeeze(example(env, "Services"))).find(), "running");
                out = example(env, 1, "Services", "stop", "NOPE");
                check(Pattern.compile("^NOPE: unknown service \"NOPE\" .*\\(unknown_service\\)\n$").matcher(out).find(), out);
                out = example(env, "Services", "restart", "WEB");
                check(Pattern.compile("^stop WEB: stopped, pid \\d+\nstart WEB: started, pid \\d+\n$").matcher(out).find(), out);

                // The monitor and jobs: wait for the monitor's first sample.
                long deadline = System.nanoTime() + TimeUnit.SECONDS.toNanos(40);
                for (;;) {
                    out = example(env, "Jobs");
                    if (out.startsWith("system: ok")) break;
                    check(System.nanoTime() < deadline, "the monitor reported no ok: " + out + "\n" + sc.logs());
                    Thread.sleep(500);
                }
                check(Pattern.compile(" ok\nsampled: \\d{4}-\\d\\d-\\d\\d .* \\(\\d+s ago\\)\njobs: ok  3 jobs, none running\n$").matcher(out).find(), out);
                eq("ok exited 0\n", example(env, "Jobs", "run", "ok"));
                eq("FAIL exited 3\n", example(env, 3, "Jobs", "run", "FAIL"));
                contains(example(env, "Jobs"), "jobs: error  job FAIL failed (exit 3)");
                eq("SLOW: not running\n", example(env, "Jobs", "stop", "SLOW"));
                check(example(env, 1, "Jobs", "run", "NOPE").endsWith("(unknown_job)\n"), "unknown_job");
            });

            test("examples: Rex", () -> {
                eq("{name=web-eu, port=8081}\n[[service]]\nname = \"WEB_EU\"\nport = 8081\n"
                        + "bad:1:1: cannot add int and string; hint: convert with str() (rex.type.operand)\n", example(env, "Rex"));
                eq("[8080,\"EU\"]\n", example(env, "Rex", "[base, upper(region)]"));
                eq("expr:1:4: expected an expression, found the end (rex.syntax.token)\n", example(env, 1, "Rex", "1 +"));
            });
        }
    }

    /** Node, in an install without a cluster: the standalone node, always
     * the primary (tests/cluster.rs runs Rust's in a real cluster). */
    static void nodeChapter() throws Exception {
        try (Scratch sc = new Scratch("node")) {
            sc.write("service.toml", "");
            Map<String, String> env = Map.of("RATA", sc.root.toString());
            test("examples: Node (the node in a cluster), without a cluster", () -> {
                String out = example(env, "Node");
                check(Pattern.compile("^\\S+ is PRIMARY \\(epoch 0, settled\\)\n$").matcher(out).find(), out);
                eq("not in a cluster\n", example(env, "Node", "where", "PRICES"));
                out = example(env, 1, "Node", "failover");
                check(out.endsWith("(not_in_cluster)\n"), out);
                check(example(env, 1, "Node", "fail", "PRICES", "disk gone").endsWith("(not_in_cluster)\n"), "fail");
                check(example(env, "Node", "nonsense").startsWith("usage: Node "), "usage");
            });
        }
    }

    public static void main(String[] args) throws Exception {
        quickstarts();
        nodeChapter();
        Path rata = TestKit.binary("rata");
        Path rmp = TestKit.binary("rmp");
        if (rata == null || rmp == null) TestKit.skip("examples: under rata", "needs the rata and rmp binaries");
        else underRata(rata, rmp);
        String needs = Scratch.needs();
        if (needs != null) TestKit.skip("examples: the library chapters", needs);
        else libraryChapters();
        TestKit.finish();
    }
}
