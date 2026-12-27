package io.github.markuskimius.rata;

import java.io.IOException;
import java.net.ServerSocket;
import java.nio.charset.StandardCharsets;
import java.nio.file.FileVisitResult;
import java.nio.file.Files;
import java.nio.file.LinkOption;
import java.nio.file.Path;
import java.nio.file.Paths;
import java.nio.file.SimpleFileVisitor;
import java.nio.file.attribute.BasicFileAttributes;
import java.util.ArrayList;
import java.util.List;
import java.util.Map;
import java.util.concurrent.TimeUnit;

/**
 * What the tests share (plain java, no framework; see test.sh): running a
 * test and counting, checks, rata's binaries, free ports, programs, and
 * removing scratch folders.
 */
public final class TestKit {
    /** The repository, from -Drata.repo (test.sh sets it). */
    public static final Path REPO = Paths.get(System.getProperty("rata.repo", "../..")).toAbsolutePath().normalize();
    public static final boolean WINDOWS = System.getProperty("os.name").startsWith("Windows");
    public static int passed, failed, skipped;

    private TestKit() {}

    public interface Body {
        void run() throws Exception;
    }

    public static void test(String name, Body b) {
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

    public static void skip(String name, String why) {
        skipped++;
        System.out.println("skip  " + name + " (" + why + ")");
    }

    /** Print the counts and exit: 0 if nothing failed. */
    public static void finish() {
        System.out.println(passed + " passed, " + failed + " failed, " + skipped + " skipped");
        System.exit(failed == 0 ? 0 : 1);
    }

    public static void eq(Object want, Object got) {
        if (want == null ? got != null : !want.equals(got)) throw new AssertionError("expected <" + want + "> but got <" + got + ">");
    }

    public static void check(boolean ok, String what) {
        if (!ok) throw new AssertionError(what);
    }

    public static void contains(String text, String want) {
        check(text.contains(want), "no <" + want + "> in:\n" + text);
    }

    /** The code of the RataException {@code r} throws (an RmpException is one). */
    public static String code(Body r) {
        return thrown(r).code();
    }

    /** The RataException {@code r} throws. */
    public static RataException thrown(Body r) {
        try {
            r.run();
        } catch (RataException e) {
            return e;
        } catch (Exception e) {
            throw new AssertionError("threw " + e, e);
        }
        throw new AssertionError("no RataException");
    }

    /** Whether {@code r} throws {@code type}. */
    public static boolean throwsA(Class<? extends Throwable> type, Body r) {
        try {
            r.run();
            return false;
        } catch (Throwable t) {
            if (type.isInstance(t)) return true;
            throw new AssertionError("threw " + t + ", not " + type.getSimpleName(), t);
        }
    }

    /** One of rata's programs (rata, rmp, rata-cron, rata-monitor, or the
     * testsvc example): $RATA_BIN, $RMP_BIN, $RATA_CRON_BIN, ..., or
     * target/debug's; null if there is none. */
    public static Path binary(String name) {
        String env = System.getenv(name.toUpperCase().replace('-', '_') + "_BIN");
        if (env != null && !env.isEmpty()) return Paths.get(env);
        Path dir = REPO.resolve("target").resolve("debug");
        if (name.equals("testsvc")) dir = dir.resolve("examples");
        Path p = dir.resolve(name + (WINDOWS ? ".exe" : ""));
        return Files.isRegularFile(p) ? p : null;
    }

    /** {@code n} free ports in a row. */
    public static int[] freePorts(int n) throws IOException {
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

    /** Run a program to its end (at most 120 s): {exit code, output}. */
    public static Object[] exec(List<String> cmd, Map<String, String> env) throws Exception {
        Path out = Files.createTempFile("rata-dev-java-out-", ".txt");
        try {
            ProcessBuilder pb = new ProcessBuilder(cmd).redirectErrorStream(true).redirectOutput(out.toFile());
            if (env != null) pb.environment().putAll(env);
            Process p = pb.start();
            if (!p.waitFor(120, TimeUnit.SECONDS)) {
                p.destroyForcibly().waitFor();
                throw new AssertionError(cmd + " took over 120 s:\n" + Files.readString(out));
            }
            return new Object[] {p.exitValue(), new String(Files.readAllBytes(out), StandardCharsets.UTF_8).replace("\r\n", "\n")};
        } finally {
            Files.deleteIfExists(out);
        }
    }

    /** Run a program; it must exit 0: its output. */
    public static String run(List<String> cmd, Map<String, String> env) throws Exception {
        Object[] r = exec(cmd, env);
        if ((int) r[0] != 0) throw new AssertionError(cmd + " exited " + r[0] + ":\n" + r[1]);
        return (String) r[1];
    }

    /** Remove a scratch folder, including the read-only files rata install
     * writes. Links are removed, never followed. */
    public static void deleteTree(Path root) throws IOException {
        if (!Files.exists(root, LinkOption.NOFOLLOW_LINKS)) return;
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
}
