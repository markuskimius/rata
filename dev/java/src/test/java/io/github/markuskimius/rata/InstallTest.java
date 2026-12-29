package io.github.markuskimius.rata;

import static io.github.markuskimius.rata.TestKit.check;
import static io.github.markuskimius.rata.TestKit.code;
import static io.github.markuskimius.rata.TestKit.eq;
import static io.github.markuskimius.rata.TestKit.test;
import static io.github.markuskimius.rata.TestKit.thrown;

import io.github.markuskimius.rata.internal.Native;
import io.github.markuskimius.rata.internal.NativeLoader;
import io.github.markuskimius.rata.rex.Env;
import io.github.markuskimius.rata.rmp.RmpException;
import java.math.BigDecimal;
import java.math.BigInteger;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.Paths;
import java.time.Duration;
import java.time.Instant;
import java.time.ZoneOffset;
import java.util.ArrayList;
import java.util.List;
import java.util.Map;
import java.util.Optional;
import java.util.OptionalInt;
import java.util.OptionalLong;

/**
 * Tests for everything outside RMP: Install (an install, its services, the
 * monitor's and the scheduler's documents, jobs, and the node) against scratch
 * installs running testsvc services and jobs, REX, RataTime, Json, the
 * errors, and the native library's loading. The install tests need the
 * rata, rata-cron, rata-monitor, and testsvc binaries ({@link Scratch}),
 * and rata-cron on PATH (test.sh puts target/debug there).
 */
public final class InstallTest {
    private InstallTest() {}

    /** A child JVM's command line, with this one's class path and native
     * library. */
    static List<String> java(String... args) {
        List<String> cmd = new ArrayList<>(List.of(Paths.get(System.getProperty("java.home"), "bin", "java").toString(),
                "--enable-native-access=ALL-UNNAMED"));
        String own = System.getProperty(NativeLoader.PROPERTY);
        if (own != null) cmd.add("-D" + NativeLoader.PROPERTY + "=" + own);
        cmd.addAll(List.of("-cp", System.getProperty("java.class.path")));
        cmd.addAll(List.of(args));
        return cmd;
    }

    /** Run in a child JVM: open the install in $RATA, and print its root
     * or the error's code. */
    public static final class OpenFromEnv {
        private OpenFromEnv() {}

        public static void main(String[] args) {
            try (Install inst = Install.open()) {
                System.out.println("root " + inst.root());
            } catch (RataException e) {
                System.out.println("code " + e.code());
            }
        }
    }

    public static void main(String[] args) throws Exception {
        String needs = Scratch.needs();
        basics();
        opening();
        node();
        if (needs != null) {
            for (String t : new String[] {"configuration", "services", "held and crashed services", "monitor", "jobs", "locking"}) {
                TestKit.skip("install: " + t, needs);
            }
        } else {
            configuration();
            services();
            heldAndCrashed();
            monitorAndJobs();
            locking();
        }
        rex();
        datetime();
        TestKit.finish();
    }

    static void basics() {
        test("version and the native library", () -> {
            eq(Rata.VERSION, Rata.nativeVersion());
            String pom = Files.readString(TestKit.REPO.resolve("dev/java/pom.xml"));
            // The project's own <version> is the first one indented by two spaces (as scripts/set-version.sh finds it).
            java.util.regex.Matcher m = java.util.regex.Pattern.compile("(?m)^  <version>([^<]+)</version>").matcher(pom);
            check(m.find(), "no version in pom.xml");
            eq(m.group(1), Rata.VERSION);
            // A Windows checkout may have CRLF line endings.
            String cargo = Files.readString(TestKit.REPO.resolve("dev/java/native/Cargo.toml")).replace("\r\n", "\n");
            check(cargo.contains("\nversion = \"" + Rata.VERSION + "\"\n"), "native/Cargo.toml's version");
            eq(Rata.VERSION, io.github.markuskimius.rata.rmp.Rmp.VERSION);
            eq("rata-dev " + Rata.VERSION + " (java)", Native.rmpDefaultServerName());
            check(NativeLoader.TARGETS.contains(NativeLoader.target()), "this platform: " + NativeLoader.target());
            check(NativeLoader.loaded() != null, "loaded");
        });
        test("the Windows cache keeps only this copy of the native library", () -> {
            // The loader runs this after loading from the jar on Windows (the
            // module test checks that); here, on a folder of our own.
            Path root = Files.createTempDirectory("rata-dev-cache-");
            try {
                Path keep = Files.createDirectories(root.resolve(Rata.VERSION + "-0123456789abcdef"));
                Files.writeString(keep.resolve("rata_dev_java.dll"), "this one");
                Path old = Files.createDirectories(root.resolve("0.10.1-fedcba9876543210"));
                Files.writeString(old.resolve("rata_dev_java.dll"), "an old one");
                Files.writeString(old.resolve("rata-dev-1.tmp"), "a leftover");
                Path sameVersion = Files.createDirectories(root.resolve(Rata.VERSION + "-aaaaaaaaaaaaaaaa"));
                Files.writeString(sameVersion.resolve("rata_dev_java.dll"), "another build");
                Path other = Files.createDirectories(root.resolve("notes"));
                Files.writeString(root.resolve("readme.txt"), "not a copy");
                eq(2, NativeLoader.removeOldCopies(keep));
                check(Files.isRegularFile(keep.resolve("rata_dev_java.dll")), "this copy was deleted");
                check(!Files.exists(old), "the old copy is still there");
                check(!Files.exists(sameVersion), "the other build is still there");
                check(Files.isDirectory(other) && Files.isRegularFile(root.resolve("readme.txt")), "deleted something not a copy");
                eq(0, NativeLoader.removeOldCopies(keep));
                // A copy that can't be deleted (as one in use on Windows) is
                // left, without an error.
                if (!System.getProperty("os.name", "").startsWith("Windows")) {
                    Path stuck = Files.createDirectories(root.resolve("0.9.0-1111111111111111"));
                    Files.writeString(stuck.resolve("rata_dev_java.dll"), "in use");
                    check(stuck.toFile().setWritable(false), "chmod");
                    try {
                        int n = NativeLoader.removeOldCopies(keep);
                        // Root can delete it anyway.
                        check(n == 0 || n == 1, "removed " + n);
                    } finally {
                        stuck.toFile().setWritable(true);
                    }
                }
            } finally {
                TestKit.deleteTree(root);
            }
        });
        test("errors cross from Rust", () -> {
            RataException e = thrown(() -> Native.selfTest("rata"));
            check(!(e instanceof RmpException), "a RataException");
            eq("test_code", e.code());
            eq("a test failure", e.detail());
            eq("a test failure (test_code)", e.getMessage());
            eq(null, e.source());
            eq(0, e.line());
            RataException r = thrown(() -> Native.selfTest("rmp"));
            check(r instanceof RmpException, "an RmpException");
            eq("a test failure (test_code)", r.getMessage());
            RataException x = thrown(() -> Native.selfTest("rex"));
            eq("test.rex:3:7: a test failure (rex.test.kind)", x.getMessage());
            eq(List.of("test.rex", 3, 7), List.of(x.source(), x.line(), x.column()));
            // A panic is caught, and is an internal error, not a crash.
            RataException p = thrown(() -> Native.selfTest("panic"));
            eq("internal", p.code());
            check(p.detail().contains("a test panic"), p.detail());
            eq(null, Native.selfTest("nothing"));
            // Released ids fail cleanly.
            Install closed = null;
            String needs = Scratch.needs();
            if (needs == null) {
                try (Scratch sc = new Scratch("closed")) {
                    sc.write("service.toml", "");
                    closed = Install.open(sc.root);
                    closed.close();
                    closed.close();
                }
                Install c = closed;
                eq("closed", code(c::services));
                eq("Install(closed)", c.toString());
            }
            Env env = new Env();
            env.close();
            eq("closed", code(() -> env.eval("1")));
        });
        test("json", () -> {
            String text = "{\"a\":[1,-2.5e3,\"x\\n\\u00e9\",true,null,{}],\"b\":123456789012345678901234567890}";
            Map<String, Object> m = Json.object(Json.parse(text));
            eq(1L, ((List<?>) m.get("a")).get(0));
            eq(new BigDecimal("-2.5e3"), ((List<?>) m.get("a")).get(1));
            eq("x\né", ((List<?>) m.get("a")).get(2));
            eq(Json.NULL, ((List<?>) m.get("a")).get(4));
            eq(new BigInteger("123456789012345678901234567890"), m.get("b"));
            eq(m, Json.parse(Json.write(m)));
            for (String bad : new String[] {"", "{", "[1,]", "01", "\"\\x\"", "tru", "1 2", "{\"a\" 1}"}) {
                check(TestKit.throwsA(Json.ParseException.class, () -> Json.parse(bad)), "accepted " + bad);
            }
            // The old name is the same class's.
            eq(Json.NULL, io.github.markuskimius.rata.rmp.Json.NULL);
            check(io.github.markuskimius.rata.rmp.Json.parse("[1]") instanceof List, "rmp.Json.parse");
        });
    }

    static void opening() {
        test("install: opening fails clearly", () -> {
            eq("rata_invalid", code(() -> Install.open(Paths.get("not/absolute"))));
            if (Scratch.needs() != null) return;
            try (Scratch sc = new Scratch("open")) {
                eq("config_not_found", code(() -> Install.open(sc.root)));
                sc.write("service.toml", "[[service]]\nname = \"OK\"\nstart = \"x\"\n\n[[service]]\nname = \"9BAD\"\nstart = \"x\"\n");
                RataException e = thrown(() -> Install.open(sc.root));
                eq(List.of("config_invalid", 6, 8), List.of(e.code(), e.line(), e.column()));
                check(e.source().endsWith("service.toml"), e.source());
                check(e.detail().contains("9BAD"), e.detail());
                check(e.getMessage().startsWith(e.source() + ":6:8: "), e.getMessage());
                check(e.getMessage().endsWith(" (config_invalid)"), e.getMessage());
                // $RATA, in a child JVM (Java can't change its own environment).
                sc.write("service.toml", "");
                Map<String, String> with = Map.of("RATA", sc.root.toString());
                eq("root " + sc.root + "\n", TestKit.run(java(OpenFromEnv.class.getName()), with));
                ProcessBuilder pb = new ProcessBuilder(java(OpenFromEnv.class.getName())).redirectErrorStream(true);
                pb.environment().remove("RATA");
                Process p = pb.start();
                String out = new String(p.getInputStream().readAllBytes()).replace("\r\n", "\n");
                p.waitFor();
                eq("code rata_not_set\n", out);
            }
        });
    }

    static void configuration() {
        test("install: an install and its configuration", () -> {
            try (Scratch sc = new Scratch("config")) {
                sc.write("service.toml", "[[service]]\nname = \"WEB\"\ndescription = \"Web server\"\nstart = \"${RATA}/bin/web --port 8080\"\nport = 9001\n\n"
                        + "[[service]]\nname = \"IDLE\"\nstart = " + sc.svc("IDLE") + "\nexplicit_start = true\nexplicit_stop = true\n\n"
                        + "[[service]]\nname = \"FAR\"\nhost = \"far.example.com\"\nport = 7767\n");
                try (Install inst = Install.open(sc.root)) {
                    eq(sc.root, inst.root());
                    eq(sc.root.resolve("work").resolve("log"), inst.path("log"));
                    eq(sc.root.resolve("work").resolve("cron").resolve("state"), inst.path("cronState"));
                    eq(sc.root.resolve("work").resolve("cfg").resolve("service.toml"), inst.path("serviceToml"));
                    eq(sc.root.resolve("work").resolve("public"), inst.path("public"));
                    eq(sc.root.resolve("core").resolve("cfg"), inst.path("coreCfg"));
                    eq(18, Install.PATH_NAMES.size());
                    for (String n : Install.PATH_NAMES) check(inst.path(n).startsWith(sc.root), n);
                    eq("invalid_argument", code(() -> inst.path("nope")));
                    eq("invalid_argument", code(() -> inst.path("core_cfg"))); // camelCase in Java

                    List<Service> services = inst.services();
                    eq(2, services.size());
                    Service web = services.get(0);
                    String bin = sc.root + "/bin/web"; // ${RATA} expanded, the rest as written
                    eq(new Service("WEB", Optional.of("Web server"), List.of(bin, "--port", "8080"), OptionalInt.of(9001), false, false), web);
                    Service idle = services.get(1);
                    eq(List.of(Optional.empty(), OptionalInt.empty(), true, true),
                            List.of(idle.description(), idle.port(), idle.explicitStart(), idle.explicitStop()));
                    eq(web, inst.service("web"));
                    RataException e = thrown(() -> inst.service("NOPE"));
                    eq("unknown_service", e.code());
                    check(e.getMessage().contains("configured: WEB, IDLE"), e.getMessage());
                    eq("remote_service", code(() -> inst.service("far")));
                    eq(List.of(new Remote("FAR", Optional.empty(), "far.example.com", 7767)), inst.remotes());
                    eq(Optional.of(inst.remotes().get(0)), inst.remote("Far"));
                    eq(Optional.empty(), inst.remote("WEB"));

                    // Reload after a change; a broken file leaves it as it was.
                    sc.write("service.toml", "[[service]]\nname = \"ONLY\"\nstart = \"x\"\n");
                    inst.reload();
                    eq("ONLY", inst.services().get(0).name());
                    eq(List.of(), inst.remotes());
                    sc.write("service.toml", "[[service]]\nname = \"ONLY\"\n");
                    eq("config_invalid", code(inst::reload));
                    eq(1, inst.services().size());
                    check(inst.toString().startsWith("Install("), inst.toString());
                }
            }
        });
    }

    static void services() {
        test("install: start, status, and stop", () -> {
            try (Scratch sc = new Scratch("services")) {
                sc.write("service.toml", "[[service]]\nname = \"WEB\"\nstart = " + sc.svc("WEB") + "\n\n"
                        + "[[service]]\nname = \"IDLE\"\nstart = " + sc.svc("IDLE") + "\nexplicit_start = true\n\n"
                        + "[[service]]\nname = \"BROKEN\"\nstart = " + sc.svc("BROKEN", "--exit-now", "3") + "\nexplicit_start = true\n");
                sc.started.addAll(List.of("WEB", "IDLE"));
                try (Install inst = Install.open(sc.root)) {
                    // Without names, explicit_start services are skipped.
                    Report r = inst.start();
                    eq(3, r.size());
                    ReportEntry first = r.entries().get(0);
                    ReportEntry second = r.entries().get(1);
                    eq(List.of("start", "WEB", "started"), List.of(first.action(), first.name(), first.outcome()));
                    check(first.message().startsWith("started, pid "), first.message());
                    check(first.pids().get(0) > 0, "a pid");
                    check(first.log().orElseThrow().getFileName().toString().startsWith("WEB_"), first.log().toString());
                    check(first.log().orElseThrow().startsWith(sc.root.resolve("work").resolve("log")), first.log().toString());
                    eq(List.of("IDLE", "skipped", List.of(), Optional.empty()), List.of(second.name(), second.outcome(), second.pids(), second.log()));
                    check(second.message().contains("explicit_start"), second.message());
                    eq("skipped", r.entries().get(2).outcome());
                    check(r.ok(), "ok");
                    int n = 0;
                    for (ReportEntry ignored : r) n++;
                    eq(3, n);

                    // A failing service: the report says so.
                    r = inst.start("broken");
                    eq("start_failed", r.entries().get(0).outcome());
                    check(r.entries().get(0).message().contains("exited within"), r.entries().get(0).message());
                    check(!r.ok() && !r.entries().get(0).ok(), "not ok");

                    // Status: WEB running, the others stopped.
                    List<ServiceState> st = inst.status();
                    ServiceState web = st.get(0);
                    ServiceState idle = st.get(1);
                    eq(List.of("WEB", true, "running", 1), List.of(web.name(), web.running(), web.state(), web.pids().size()));
                    check(web.uptime().orElseThrow().compareTo(Duration.ZERO) >= 0, "uptime");
                    check(web.log().isPresent(), "log");
                    eq(List.of(false, "stopped", List.of(), Optional.empty(), Optional.empty()),
                            List.of(idle.running(), idle.state(), idle.pids(), idle.uptime(), idle.log()));
                    eq(List.of("WEB", "IDLE"), inst.status("idle", "web").stream().map(ServiceState::name).toList());
                    eq("unknown_service", code(() -> inst.status("nope")));

                    // The document `rata status --json` prints.
                    Map<String, Object> doc = inst.statusDocument();
                    eq(1L, doc.get("version"));
                    Map<String, Object> s0 = Json.object(((List<?>) doc.get("services")).get(0));
                    eq(List.of("WEB", "running"), List.of(s0.get("name"), s0.get("state")));
                    check(inst.statusDocumentJson("WEB").startsWith("{"), "JSON text");

                    // Restart by name: stop, then start.
                    r = inst.restart(List.of("WEB"), false, Duration.ofSeconds(5));
                    eq(List.of("stop stopped", "start started"), r.entries().stream().map(e -> e.action() + " " + e.outcome()).toList());
                    // Start what is running; stop all (reverse order), then again.
                    eq("already_running", inst.start(List.of("WEB"), false).entries().get(0).outcome());
                    r = inst.stop();
                    eq(List.of("BROKEN", "IDLE", "WEB"), r.entries().stream().map(ReportEntry::name).toList());
                    eq(List.of("not_running", "stopped"), List.of(r.entries().get(0).outcome(), r.entries().get(2).outcome()));
                    check(r.ok(), "ok");
                    eq("not_running", inst.stop("WEB").entries().get(0).outcome());
                    eq("WEB", inst.start(List.of(), true).entries().get(0).name());
                    inst.stop(List.of(), true, null);
                    eq("unknown_service", code(() -> inst.start("nope")));
                }
            }
        });
    }

    /** The node in an install without a cluster: the standalone node,
     * always the primary; the cluster's commands refuse. (A real cluster
     * is tested in Rust, tests/cluster.rs.) */
    static void node() {
        test("install: the node, without a cluster", () -> {
            try (Scratch sc = new Scratch("node")) {
                sc.write("service.toml", "");
                try (Install inst = Install.open(sc.root)) {
                    Map<String, Object> st = inst.nodeState();
                    eq(List.of("PRIMARY", "primary", "settled", 0L, ""), List.of(st.get("state"), st.get("role"), st.get("phase"),
                            st.get("epoch"), st.get("cluster")));
                    check(st.get("node") instanceof String n && !n.isEmpty(), "a node name: " + st);
                    check(inst.nodeStateJson().startsWith("{"), "JSON text");
                    Map<String, Object> doc = inst.nodeDocument();
                    eq(List.of(), doc.get("nodes"));
                    eq("PRIMARY", Json.object(doc.get("node")).get("state"));
                    check(inst.nodeDocumentJson().startsWith("{"), "JSON text");
                    eq(Optional.empty(), inst.serviceOn(String.valueOf(st.get("node")), "PRICES"));

                    // A node nothing started yet: seq 1; a wait from 0 answers at once.
                    eq(1L, st.get("seq"));
                    NodeChange c = inst.nodeWait(0, "PRICES", Duration.ofMillis(100));
                    eq(List.of(false, Duration.ZERO, "PRIMARY", 1L), List.of(c.ack(), c.deadline(), c.state().get("state"), c.seq()));
                    // Once `rata start` saved the state, a wait from 0 answers at once;
                    // from the current seq, at the timeout.
                    Path saved = Files.createDirectories(sc.root.resolve("work").resolve("cluster")).resolve("state.json");
                    Files.writeString(saved, "{\"state\": \"PRIMARY\", \"seq\": 3, \"reason\": \"started (a test)\"}");
                    long t0 = System.nanoTime();
                    c = inst.nodeWait(0, "PRICES", Duration.ofSeconds(30));
                    check(System.nanoTime() - t0 < Duration.ofSeconds(5).toNanos(), "waited");
                    eq(List.of(false, Duration.ZERO, "PRIMARY", 3L, "started (a test)"),
                            List.of(c.ack(), c.deadline(), c.state().get("state"), c.seq(), c.state().get("reason")));
                    t0 = System.nanoTime();
                    c = inst.nodeWait(c.seq(), null, Duration.ofMillis(300));
                    check(System.nanoTime() - t0 >= Duration.ofMillis(250).toNanos(), "did not wait");
                    eq(3L, c.seq());

                    // The cluster's commands: not in a cluster.
                    RataException e = thrown(() -> inst.failover(false, "a test"));
                    eq(List.of("not_in_cluster", false), List.of(e.code(), e.warning()));
                    check(e.getMessage().endsWith("(not_in_cluster)"), e.getMessage());
                    eq("not_in_cluster", code(() -> inst.failover(true, null)));
                    eq("not_in_cluster", code(() -> inst.promote(false)));
                    eq("not_in_cluster", code(() -> inst.startNode()));
                    eq("not_in_cluster", code(() -> inst.startNode("secondary", true)));
                    eq("invalid_argument", code(() -> inst.startNode("boss", false)));
                    eq("not_in_cluster", code(() -> inst.stopNode(true)));
                    eq("not_in_cluster", code(() -> inst.reportFailure("PRICES", "a test")));
                    eq("not_in_cluster", code(() -> inst.nodeAck("PRICES", 1)));
                    eq("not_in_cluster", code(() -> inst.nodeAck("PRICES", 1, Map.of("replication_lag", "4 s behind"))));

                    // stop() and start() without names move the standalone node as
                    // rata stop and rata start do, even with no services.
                    check(inst.stop().ok(), "stopped");
                    Map<String, Object> now = inst.nodeState();
                    eq(List.of("STOPPED", "STOPPING_PRIMARY"), List.of(now.get("state"), now.get("previous")));
                    check(String.valueOf(now.get("reason")).startsWith("stopped (rata stop by"), "reason: " + now);
                    check(inst.start().ok(), "started");
                    now = inst.nodeState();
                    eq(List.of("PRIMARY", "STARTING_PRIMARY"), List.of(now.get("state"), now.get("previous")));
                    check(String.valueOf(now.get("reason")).startsWith("started (rata start by"), "reason: " + now);
                }
            }
        });
        test("install: service states", () -> {
            eq("running", new ServiceState("A", true, List.of(1L), Optional.empty(), Optional.empty()).state());
            eq("stopped", new ServiceState("A", false, List.of(), Optional.empty(), Optional.empty()).state());
            for (String state : ServiceState.STATES) {
                ServiceState st = new ServiceState("A", state, List.of(), Optional.empty(), Optional.empty());
                eq(List.of(state.equals("running"), state.equals("running") || state.equals("held")), List.of(st.running(), st.ok()));
            }
            eq(List.of("running", "stopped", "held", "crashed"), ServiceState.STATES);
            check(TestKit.throwsA(IllegalArgumentException.class,
                    () -> new ServiceState("A", "gone", List.of(), Optional.empty(), Optional.empty())), "an unknown state");
        });
    }

    static void heldAndCrashed() {
        test("install: held and crashed services", () -> {
            try (Scratch sc = new Scratch("crashed")) {
                sc.write("service.toml", "[[service]]\nname = \"WEB\"\nstart = " + sc.svc("WEB") + "\n\n"
                        + "[[service]]\nname = \"VIP\"\nstart = " + sc.svc("VIP") + "\nrun_in = [\"primary\"]\n");
                sc.started.add("WEB");
                try (Install inst = Install.open(sc.root)) {
                    eq("started", inst.start("WEB").entries().get(0).outcome());
                    // Killed from outside rata: crashed.
                    long pid = inst.status("WEB").get(0).pids().get(0);
                    ProcessHandle.of(pid).orElseThrow().destroyForcibly();
                    long end = System.nanoTime() + Duration.ofSeconds(10).toNanos();
                    while (inst.status("WEB").get(0).running() && System.nanoTime() < end) Thread.sleep(100);
                    ServiceState web = inst.status("WEB").get(0);
                    eq(List.of("crashed", false, false), List.of(web.state(), web.running(), web.ok()));
                    // A clean stop clears it.
                    inst.stop("WEB");
                    eq("stopped", inst.status("WEB").get(0).state());

                    // VIP runs only as the primary: on a secondary it is held, not an error.
                    eq("stopped", inst.status("VIP").get(0).state());
                    Path cluster = Files.createDirectories(sc.root.resolve("work").resolve("cluster"));
                    Files.writeString(cluster.resolve("state.json"), "{\"state\": \"SECONDARY\"}");
                    ServiceState vip = inst.status("VIP").get(0);
                    eq(List.of("held", false, true), List.of(vip.state(), vip.running(), vip.ok()));
                    eq("SECONDARY", inst.nodeState().get("state"));
                }
            }
        });
    }

    static void monitorAndJobs() {
        test("install: monitor documents", () -> {
            try (Scratch sc = new Scratch("mon")) {
                sc.write("service.toml", "[[service]]\nname = \"WEB\"\nstart = " + sc.svc("WEB") + "\n");
                try (Install inst = Install.open(sc.root)) {
                    Map<String, Object> doc = inst.monDocument();
                    eq(List.of(1L, "not configured", "error"), List.of(doc.get("version"), doc.get("monitor"), doc.get("level")));
                    check(((String) doc.get("summary")).contains("rata-monitor"), (String) doc.get("summary"));
                    eq("error", inst.monLevel());
                    Map<String, Object> web = Json.object(((List<?>) inst.monDocument("web").get("services")).get(0));
                    eq("WEB", web.get("name"));
                    eq("unknown_service", code(() -> inst.monDocument("x")));
                    check(inst.monDocumentJson().startsWith("{"), "JSON text");
                }
            }
        });
        test("install: a running monitor's level", () -> {
            try (Scratch sc = new Scratch("monrun")) {
                Path mon = sc.monitorCopy();
                sc.write("service.toml", "[[service]]\nname = \"RATA_MONITOR\"\nstart = " + Scratch.tomlArgs(List.of(mon.toString()))
                        + "\nexplicit_stop = true\n");
                sc.write("monitor.toml", "interval = 5\nsystem = false\n");
                sc.started.add("RATA_MONITOR");
                try (Install inst = Install.open(sc.root)) {
                    eq("started", inst.start("RATA_MONITOR").entries().get(0).outcome());
                    long end = System.nanoTime() + Duration.ofSeconds(40).toNanos();
                    String level = inst.monLevel();
                    while (!level.equals("ok") && System.nanoTime() < end) {
                        Thread.sleep(250);
                        level = inst.monLevel();
                    }
                    eq("ok", level);
                    check(inst.monDocument().get("time") instanceof String, "a sample's time");
                    RataTime.parse((String) inst.monDocument().get("time"));
                    eq("stopped", inst.stop("RATA_MONITOR").entries().get(0).outcome());
                }
            }
        });
        test("install: jobs: start, wait, and stop", () -> {
            try (Scratch sc = new Scratch("jobs")) {
                sc.write("service.toml", "");
                sc.write("cron.toml", "[[job]]\nname = \"OK\"\ncommand = " + sc.svc("OK", "--exit-now", "0") + "\n\n"
                        + "[[job]]\nname = \"FAIL\"\ncommand = " + sc.svc("FAIL", "--exit-now", "4") + "\n\n"
                        + "[[job]]\nname = \"SLOW\"\ncommand = " + sc.svc("SLOW", "--exit-after", "60") + "\nstop_timeout = \"3s\"\n");
                try (Install inst = Install.open(sc.root)) {
                    eq("3 jobs, none running", inst.jobDocument().get("summary"));
                    OptionalLong ok = inst.jobStart("ok", true);
                    check(ok.equals(OptionalLong.of(0)), ok + "\n" + sc.logs());
                    eq(OptionalLong.of(4), inst.jobStart("FAIL", true));
                    eq("unknown_job", code(() -> inst.jobStart("nope")));

                    // A long run: started without waiting, refused a second time, stopped.
                    eq(OptionalLong.empty(), inst.jobStart("SLOW", false));
                    eq("job_running", code(() -> inst.jobStart("SLOW")));
                    Map<String, Object> slow = Json.object(((List<?>) inst.jobDocument("slow").get("jobs")).get(0));
                    eq(true, slow.get("running"));
                    eq(true, inst.jobStop("slow"));
                    eq(false, inst.jobStop("slow"));
                    eq("unknown_job", code(() -> inst.jobStop("x")));
                    eq("error", inst.jobDocument().get("level")); // FAIL failed; SLOW was stopped
                    eq("unknown_job", code(() -> inst.jobDocument("slow", "nope")));
                    check(inst.jobDocumentJson().startsWith("{"), "JSON text");
                }
            }
        });
    }

    static void locking() {
        boolean python = false;
        try {
            python = !TestKit.WINDOWS && new ProcessBuilder("python3", "--version").start().waitFor() == 0;
        } catch (Exception e) {
            // No python3.
        }
        if (!python) {
            TestKit.skip("install: starting waits for the lock", TestKit.WINDOWS ? "Unix only" : "needs python3");
            return;
        }
        test("install: starting waits for the lock", () -> {
            // Hold rata's lock (flock, as rata takes it on Unix) from another process for a while.
            try (Scratch sc = new Scratch("lock")) {
                sc.write("service.toml", "[[service]]\nname = \"WEB\"\nstart = " + sc.svc("WEB") + "\n");
                sc.started.add("WEB");
                Path run = Files.createDirectories(sc.root.resolve("work").resolve("run"));
                Path lock = run.resolve("rata.lock");
                Files.writeString(lock, "");
                Process holder = new ProcessBuilder("python3", "-c",
                        "import fcntl,time,sys\nf=open(sys.argv[1],'a')\nfcntl.flock(f,fcntl.LOCK_EX)\nprint('held',flush=True)\ntime.sleep(0.8)",
                        lock.toString()).redirectError(ProcessBuilder.Redirect.INHERIT).start();
                eq('h', (char) holder.getInputStream().read());
                try (Install inst = Install.open(sc.root)) {
                    long t = System.nanoTime();
                    Report r = inst.start();
                    check(System.nanoTime() - t >= 500_000_000L, "it did not wait for the lock");
                    eq("started", r.entries().get(0).outcome());
                    eq("stopped", inst.stop().entries().get(0).outcome());
                }
                holder.waitFor();
            }
        });
    }

    static void rex() {
        test("rex: eval, set, define, and errors", () -> {
            try (Env env = new Env()) {
                eq(3L, env.eval("1 + 2"));
                Map<String, Object> a = Json.object(env.eval("{\"a\": [1, 2.5, \"x\", null, true]}"));
                eq(List.of(1L, new BigDecimal("2.5"), "x", Json.NULL, true), a.get("a"));
                eq("{\"b\":1,\"a\":2}", env.evalJson("{\"b\": 1, \"a\": 2}"));
                eq(List.of("b", "a"), new ArrayList<>(Json.object(env.eval("{\"b\": 1, \"a\": 2}")).keySet()));
                env.set("region", "eu").set("ports", List.of(80, 443)).set("cfg", Map.of("on", true));
                env.setJson("n", "null");
                eq("rex.value.json", code(() -> env.set("bad", new Object())));
                env.define("const base = 8080;");
                eq("EU8081", env.eval("upper(region) + str(base + 1)"));
                eq(443L, env.eval("ports[1]"));
                eq(true, env.eval("cfg.on"));
                eq(Json.NULL, env.eval("n"));
                eq("rex.name.duplicate", code(() -> env.define("const base = 1;", "again")));

                RataException err = thrown(() -> env.eval("base + \"x\""));
                check(!(err instanceof RmpException), "a RataException");
                eq(List.of("rex.type.operand", "expr", 1, 1), List.of(err.code(), err.source(), err.line(), err.column()));
                check(err.detail().contains("cannot add int and string"), err.detail());
                check(err.detail().contains("hint:"), err.detail());
                eq("expr:1:1: " + err.detail() + " (rex.type.operand)", err.getMessage());
                err = thrown(() -> env.eval("1 +\n  (2 *", "calc.rex"));
                check(err.code().startsWith("rex.syntax."), err.code());
                eq(List.of("calc.rex", 2), List.of(err.source(), err.line()));
                eq("rex.value.json", code(() -> env.eval("fn(x) { x }")));
                eq("rex.name.unknown", code(() -> env.eval("nope")));
            }
        });
        test("rex: render, limits, system functions, and files", () -> {
            try (Env env = new Env()) {
                env.set("region", "eu").define("const base = 8080;");
                eq("[[service]]\nname = \"WEB_EU\"\nport = 8081\n",
                        env.render("[[service]]\nname = \"WEB_{{ upper(region) }}\"\nport = {{ base + 1 }}\n", "service.toml"));
                RataException e = thrown(() -> env.render("a = 1\nb = {{ nope }}\n"));
                eq(List.of("rex.name.unknown", "template", 2), List.of(e.code(), e.source(), e.line()));

                env.limit("steps", 50);
                eq(50L, env.limits().get("steps"));
                eq("rex.limit.steps", code(() -> env.eval("reduce(range(0, 1000), 0, fn(a, x) { a + x })")));
                env.limit("steps", 10_000_000);
                eq("invalid_argument", code(() -> env.limit("nope", 1)));
                eq("invalid_argument", code(() -> env.limit("depth", 1L << 40)));
                eq("invalid_argument", code(() -> env.limit("depth", -1)));
                env.limit("stringBytes", 1 << 20);
                eq(1L << 20, env.limits().get("stringBytes"));
                eq(Env.LIMIT_NAMES, new ArrayList<>(env.limits().keySet()));

                check(env.eval("os()") instanceof String, "os()");
                check(env.systemFunctions(), "on by default");
                env.systemFunctions(false);
                eq(false, env.systemFunctions());
                eq("rex.name.unknown", code(() -> env.eval("os()")));
                eq("rex.io.disabled", code(() -> env.eval("glob(\"*\")")));
                eq(Optional.empty(), env.fileRoot());
                Path dir = Files.createTempDirectory("rata-dev-java-rex-");
                try {
                    Files.writeString(dir.resolve("a.toml"), "");
                    env.fileRoot(dir);
                    eq(Optional.of(dir), env.fileRoot());
                    eq(List.of("a.toml"), env.eval("glob(\"*.toml\")"));
                    eq("invalid_argument", code(() -> env.fileRoot(Paths.get("rel"))));
                    env.fileRoot(null);
                    eq("rex.io.disabled", code(() -> env.eval("glob(\"*\")")));
                } finally {
                    TestKit.deleteTree(dir);
                }
            }
        });
        test("rex: threads share an environment", () -> {
            try (Env env = new Env()) {
                env.define("const k = 2;");
                List<Thread> threads = new ArrayList<>();
                List<Object> got = java.util.Collections.synchronizedList(new ArrayList<>());
                for (int i = 0; i < 8; i++) {
                    long n = i;
                    Thread t = new Thread(() -> got.add(env.eval(n + " * k")));
                    threads.add(t);
                    t.start();
                }
                for (Thread t : threads) t.join();
                eq(8, got.size());
                eq(56L, got.stream().mapToLong(o -> (Long) o).sum());
            }
        });
    }

    static void datetime() {
        test("datetime: round trips", () -> {
            RataTime now = RataTime.now();
            eq(36, now.toString().length());
            for (Instant i : new Instant[] {Instant.EPOCH, Instant.ofEpochSecond(1_798_000_000L, 123_456_789), Instant.ofEpochSecond(-86_401, 5)}) {
                String text = RataTime.format(i);
                RataTime t = RataTime.parse(text);
                eq(i, t.instant());
                check(t.offset().getTotalSeconds() % 60 == 0, t.offset().toString());
                eq(text, t.toString());
                eq(i.getNano(), t.nanosecond());
                eq(t, RataTime.of(i));
                eq(i, t.toOffsetDateTime().toInstant());
                check(text.endsWith("s") == t.dst(), text);
            }
            RataTime t = RataTime.parse("2026-11-26 14:30:00.000000005 -0400s");
            eq(Instant.parse("2026-11-26T18:30:00.000000005Z"), t.instant());
            eq(ZoneOffset.ofHours(-4), t.offset());
            eq(true, t.dst());
            eq(5, t.nanosecond());
            eq("2026-11-26T14:30:00.000000005-04:00", t.toOffsetDateTime().toString());
            eq("invalid_datetime", code(() -> RataTime.parse("yesterday")));
            eq("invalid_datetime", code(() -> RataTime.format(Instant.MAX)));
        });
    }
}
