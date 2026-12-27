package io.github.markuskimius.rata;

import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardCopyOption;
import java.util.ArrayList;
import java.util.List;
import java.util.Map;
import java.util.stream.Stream;

/**
 * A scratch rata install for the tests: {@code work/cfg} written directly,
 * as rata's own tests do (no {@code rata init}, so no RATA_MONITOR or
 * RATA_CRON that could match a real one), running the testsvc example as
 * services and jobs. {@link #close} stops the services named in
 * {@link #started} (by name only: never a bare {@code rata stop}) and
 * removes it.
 */
public final class Scratch implements AutoCloseable {
    private static int made;
    public final Path root;
    public final String tag;
    public final List<String> started = new ArrayList<>();

    public Scratch(String name) throws IOException {
        synchronized (Scratch.class) {
            made++;
            tag = name + "-" + ProcessHandle.current().pid() + "-" + made + "-" + System.nanoTime();
        }
        root = Files.createTempDirectory("rata-dev-java-" + name + "-").toRealPath();
        Files.createDirectories(root.resolve("work").resolve("cfg"));
    }

    /** Why the install tests can't run, or null. */
    public static String needs() {
        for (String name : new String[] {"rata", "rata-cron", "rata-monitor", "testsvc"}) {
            if (TestKit.binary(name) == null) {
                return "needs " + name + " (cargo build --bin rata --bin rata-cron --bin rata-monitor --example testsvc)";
            }
        }
        return null;
    }

    /** Write a file of work/cfg. */
    public void write(String file, String text) throws IOException {
        Files.writeString(root.resolve("work").resolve("cfg").resolve(file), text);
    }

    /** A TOML array of the arguments, each in single quotes. */
    public static String tomlArgs(List<String> args) {
        List<String> q = new ArrayList<>();
        for (String a : args) q.add("'" + a + "'");
        return "[" + String.join(", ", q) + "]";
    }

    /** A TOML array that runs testsvc, tagged for this install and {@code svc}. */
    public String svc(String svc, String... extra) {
        List<String> args = new ArrayList<>(List.of(TestKit.binary("testsvc").toString(), "--tag", tag + "-" + svc));
        args.addAll(List.of(extra));
        return tomlArgs(args);
    }

    /** rata-monitor copied into $RATA/bin, so its command line is this
     * install's own. */
    public Path monitorCopy() throws IOException {
        Path src = TestKit.binary("rata-monitor");
        Path bin = Files.createDirectories(root.resolve("bin"));
        Path exe = bin.resolve(src.getFileName());
        Files.copy(src, exe, StandardCopyOption.REPLACE_EXISTING);
        exe.toFile().setExecutable(true);
        return exe;
    }

    /** Every log file, for failure messages. */
    public String logs() {
        StringBuilder sb = new StringBuilder();
        for (String d : new String[] {"work/log", "work/log/cron"}) {
            Path dir = root.resolve(d);
            if (!Files.isDirectory(dir)) continue;
            try (Stream<Path> files = Files.list(dir)) {
                for (Path p : files.sorted().toList()) {
                    if (Files.isRegularFile(p)) sb.append("== ").append(p).append('\n').append(Files.readString(p));
                }
            } catch (IOException e) {
                sb.append(e).append('\n');
            }
        }
        return sb.toString();
    }

    @Override
    public void close() throws IOException {
        if (!started.isEmpty()) {
            List<String> cmd = new ArrayList<>(List.of(TestKit.binary("rata").toString(), "stop"));
            cmd.addAll(started);
            try {
                TestKit.exec(cmd, Map.of("RATA", root.toString()));
            } catch (Exception e) {
                System.out.println("rata stop " + started + ": " + e);
            }
        }
        TestKit.deleteTree(root);
    }
}
