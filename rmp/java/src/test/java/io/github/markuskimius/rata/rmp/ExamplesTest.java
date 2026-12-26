package io.github.markuskimius.rata.rmp;

import java.io.File;
import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.Paths;
import java.util.ArrayList;
import java.util.List;
import java.util.Map;
import java.util.concurrent.TimeUnit;
import java.util.regex.Pattern;
import java.util.spi.ToolProvider;

/**
 * The examples in rmp/examples/java, which docs/develop/java/getting-started.md
 * and rmp.md show: the quick starts (the guide's and the README's), then the
 * PRICES service run by rata in a scratch install, with the first program
 * (MonitorStatus) and the client run against it as programs. (The examples'
 * own tests, PricesTest, run on their own: see test.sh.)
 *
 * <p>{@code -Drmp.examples} names a folder with the library's classes and the
 * examples' (test.sh builds it).
 */
public final class ExamplesTest {
    static final Path EXAMPLES = Paths.get(System.getProperty("rmp.examples", "build/examples")).toAbsolutePath().normalize();
    static final boolean WINDOWS = System.getProperty("os.name").startsWith("Windows");
    static final Path JAVA = Paths.get(System.getProperty("java.home"), "bin", WINDOWS ? "java.exe" : "java");

    /** An argument with quotes in it: on Windows, ProcessBuilder passes them
     * unescaped, and the program's command-line parsing would strip them. */
    static String quoted(String arg) {
        return WINDOWS ? arg.replace("\"", "\\\"") : arg;
    }

    private ExamplesTest() {}

    /** Run a program to its end (at most 60 s): its exit code and output. */
    static Object[] exec(List<String> cmd, Map<String, String> env) throws Exception {
        Path out = Files.createTempFile("rmp-java-out-", ".txt");
        try {
            ProcessBuilder pb = new ProcessBuilder(cmd).redirectErrorStream(true).redirectOutput(out.toFile());
            if (env != null) pb.environment().putAll(env);
            Process p = pb.start();
            if (!p.waitFor(60, TimeUnit.SECONDS)) {
                p.destroyForcibly().waitFor();
                throw new AssertionError(cmd + " took over 60 s:\n" + Files.readString(out));
            }
            return new Object[] {p.exitValue(), Files.readString(out).replace("\r\n", "\n")};
        } finally {
            Files.deleteIfExists(out);
        }
    }

    /** Run an example's main class; it must exit 0. */
    static String example(Map<String, String> env, String... args) throws Exception {
        List<String> cmd = new ArrayList<>(List.of(JAVA.toString(), "-cp", EXAMPLES.toString()));
        cmd.addAll(List.of(args));
        Object[] r = exec(cmd, env);
        if ((int) r[0] != 0) throw new AssertionError(cmd + " exited " + r[0] + ":\n" + r[1]);
        return (String) r[1];
    }

    static void quickstarts() {
        RmpTest.test("examples: the quick start", () -> {
            int port = RmpTest.freePorts(1)[0];
            RmpTest.eq("ok hello, world\n", example(null, "Quickstart", String.valueOf(port)));
        });
        RmpTest.test("examples: the README's quick start", () -> {
            // The package's README (Maven Central links it) has its own copy.
            String readme = Files.readString(RmpTest.REPO.resolve("rmp/java/README.md")).replace("\r\n", "\n");
            String code = readme.split("```java\n", 2)[1].split("```", 2)[0];
            int port = RmpTest.freePorts(1)[0];
            Path tmp = Files.createTempDirectory("rmp-java-readme-");
            try {
                Path src = tmp.resolve("Hello.java");
                Files.writeString(src, code.replace("7771", String.valueOf(port)));
                RmpTest.eq("ok hello, world\n", example(null, src.toString())); // java runs a source file
            } finally {
                RmpTest.deleteTree(tmp);
            }
        });
    }

    /** A TOML basic string. */
    static String toml(String s) {
        return "\"" + s.replace("\\", "\\\\").replace("\"", "\\\"") + "\"";
    }

    /** PRICES as a rata service, as "Running under rata" describes. */
    static void underRata(Path rata, Path rmp) throws Exception {
        Path tmp = Files.createTempDirectory("rmp-java-examples-");
        Path root = tmp.resolve("rata");
        Map<String, String> env = Map.of("RATA", root.toString());
        int port = RmpTest.freePorts(1)[0];
        boolean[] started = {false};
        try {
            RmpTest.test("examples: PRICES starts under rata", () -> {
                RmpTest.run(List.of(rata.toString(), "init", root.toString()), null);
                Files.createDirectories(root.resolve("bin"));
                // The guide's prices.jar: the library and the example in one jar.
                ToolProvider jar = ToolProvider.findFirst("jar").orElseThrow();
                int code = jar.run(System.out, System.err, "--create", "--file", root.resolve("bin/prices.jar").toString(),
                        "--main-class", "PricesServer", "-C", EXAMPLES.toString(), ".");
                RmpTest.eq(0, code);
                RmpTest.run(List.of(rata.toString(), "secret", root.resolve("core/private/prices.secret").toString()), env);
                // The service.toml entry from docs/develop/java/rmp.md, with this JVM and a free port.
                String start = "[" + toml(JAVA.toString()) + (WINDOWS ? ", \"-Xrs\"" : "") + ", \"-jar\", \"${RATA}/bin/prices.jar\"]";
                Path cfg = root.resolve("core/cfg/service.toml");
                Files.writeString(cfg, Files.readString(cfg) + "\n[[service]]\nname   = \"PRICES\"\nstart  = " + start
                        + "\nport   = " + port + "\nsecret = \"prices.secret\"\n");
                RmpTest.run(List.of(rata.toString(), "install"), env);
                started[0] = true;
                RmpTest.run(List.of(rata.toString(), "start", "PRICES"), env);
                long deadline = System.nanoTime() + TimeUnit.SECONDS.toNanos(20);
                for (;;) {
                    Object[] r = exec(List.of(rmp.toString(), "test", "PRICES", "ping"), env);
                    if ((int) r[0] == 0) break;
                    if (System.nanoTime() > deadline) throw new AssertionError("PRICES never answered: " + r[1] + "\nlog:\n" + logs(root));
                    Thread.sleep(200);
                }
            });
            if (!started[0]) return;

            RmpTest.test("examples: the first program (MonitorStatus)", () -> {
                // getting-started.md's program, asking PRICES instead of RATA_MONITOR.
                String out = example(env, "MonitorStatus", "PRICES");
                RmpTest.check(Pattern.compile("^PRICES: ok  3 prices, changed \\d+s ago\n$").matcher(out).find(), out);
                // A name the install doesn't have: the message, and exit code 1.
                Object[] r = exec(List.of(JAVA.toString(), "-cp", EXAMPLES.toString(), "MonitorStatus", "NOPE"), env);
                RmpTest.eq(1, r[0]);
                contains((String) r[1], "NOPE: no RMP service 'NOPE'");
            });

            RmpTest.test("examples: the client", () -> {
                // First: it changes nothing (the change isn't confirmed).
                String out = example(env, "PricesClient");
                contains(out, "AAPL: 187.5\n");
                contains(out, "XYZ: error: no price for XYZ (unknown_symbol)\n");
                contains(out, "AAPL: warn: AAPL moves 33%, from 187.5 to 250.0 (big_move)\n");
                RmpTest.check(!out.contains("set to"), "not confirmed, yet set:\n" + out);
                contains(out, "AAPL 187.5, MSFT 410.25, NVDA 129.0\n");
                contains(out, "report: {\"count\":3,\"average\":242.25}\n");
                contains(out, "status: ok 3 prices, changed ");
                contains(out, "{symbols=3, age_secs=");
            });

            RmpTest.test("examples: the client, confirmed, then direct", () -> {
                contains(example(env, "PricesClient", "--yes"), "AAPL: set to 250.0\n");
                String out = example(env, "PricesClient", "--direct", String.valueOf(port), "--yes");
                contains(out, "AAPL: 250.0\n"); // set by the run before
                contains(out, "AAPL: set to 250.0\n"); // no move, so no warning
                RmpTest.check(!out.contains("big_move"), out);
            });

            RmpTest.test("examples: rmp test and rata status -v", () -> {
                String out = RmpTest.run(List.of(rmp.toString(), "test", "PRICES", "price", quoted("\"NVDA\"")), env);
                contains(out, "\"price\": 129.0");
                out = RmpTest.run(List.of(rata.toString(), "status", "-v", "PRICES"), env);
                RmpTest.check(Pattern.compile("    status     OK +3 prices, changed").matcher(out).find(), out);
            });

            RmpTest.test("examples: info reports the program", () -> {
                try (Client c = Client.connectService("PRICES", root.toString())) {
                    Map<String, Object> info = Json.object(c.request("info").content());
                    RmpTest.eq("PRICES", info.get("service"));
                    RmpTest.eq("prices-example 1.0", info.get("server"));
                }
            });

            RmpTest.test("examples: a wrong secret is refused", () -> {
                ClientOptions o = new ClientOptions("localhost", port).trustDefault(root.resolve("work/public"))
                        .secret("rmp1_" + "A".repeat(43));
                RmpTest.eq("auth_invalid", RmpTest.code(() -> {
                    try (Client c = Client.connect(o)) {
                        c.request("ping");
                    }
                }));
            });

            RmpTest.test("examples: rata stop stops PRICES cleanly", () -> {
                try (Client c = Client.connect(ClientOptions.forService("PRICES", root.toString()))) {
                    RmpTest.eq("ok", c.request("ping").status());
                    long t0 = System.nanoTime();
                    RmpTest.run(List.of(rata.toString(), "stop", "PRICES"), env);
                    started[0] = false;
                    long ms = TimeUnit.NANOSECONDS.toMillis(System.nanoTime() - t0);
                    // Not killed after stop_timeout (10 s): it stopped on SIGTERM (CTRL_BREAK).
                    RmpTest.check(ms < 8000, "rata stop took " + ms + " ms\nlog:\n" + logs(root));
                    String code = RmpTest.code(() -> c.request("ping"));
                    // On Unix the shutdown hook closes the server, which tells its
                    // clients; on Windows, -Xrs, the JVM just exits.
                    RmpTest.check(code.equals("shutdown") || (WINDOWS && code.equals("closed")), code);
                }
            });
        } finally {
            if (started[0]) {
                try {
                    RmpTest.run(List.of(rata.toString(), "stop", "PRICES"), env);
                } catch (Throwable t) {
                    System.out.println("rata stop PRICES: " + t);
                }
            }
            RmpTest.deleteTree(tmp);
        }
    }

    static void contains(String out, String want) {
        RmpTest.check(out.contains(want), "no <" + want + "> in:\n" + out);
    }

    static String logs(Path root) throws IOException {
        StringBuilder sb = new StringBuilder();
        File[] files = root.resolve("work/log").toFile().listFiles((d, n) -> n.startsWith("PRICES_"));
        if (files != null) for (File f : files) sb.append(new String(Files.readAllBytes(f.toPath()), StandardCharsets.UTF_8));
        return sb.toString();
    }

    public static void main(String[] args) throws Exception {
        quickstarts();
        Path rata = RmpTest.binary("rata");
        Path rmp = RmpTest.binary("rmp");
        if (rata == null || rmp == null) RmpTest.skip("examples: under rata", "needs the rata and rmp binaries");
        else underRata(rata, rmp);
        System.out.println(RmpTest.passed + " passed, " + RmpTest.failed + " failed, " + RmpTest.skipped + " skipped");
        System.exit(RmpTest.failed == 0 ? 0 : 1);
    }
}
