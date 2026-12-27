package io.github.markuskimius.rata.internal;

import io.github.markuskimius.rata.Rata;
import java.io.IOException;
import java.io.InputStream;
import java.nio.charset.StandardCharsets;
import java.nio.file.AtomicMoveNotSupportedException;
import java.nio.file.FileAlreadyExistsException;
import java.nio.file.Files;
import java.nio.file.LinkOption;
import java.nio.file.Path;
import java.nio.file.Paths;
import java.nio.file.StandardCopyOption;
import java.security.MessageDigest;
import java.security.NoSuchAlgorithmException;
import java.util.List;
import java.util.Locale;
import java.util.regex.Pattern;
import java.util.stream.Stream;

/**
 * Finds and loads rata-dev's native library (Rust, through JNI).
 *
 * <p>The jar carries the library for eight platforms, as resources named
 * {@code io/github/markuskimius/rata/native/<target>/<file>}, where
 * {@code target} is the Rust target it was built for (such as
 * {@code x86_64-unknown-linux-gnu}) and {@code file} the library's own
 * name ({@code librata_dev_java.so}, {@code librata_dev_java.dylib}, or
 * {@code rata_dev_java.dll}). The loader picks this machine's (on Linux,
 * the musl one when the JVM runs on musl, as on Alpine), copies it out of
 * the jar, and loads it with {@link System#load}:
 *
 * <ul>
 * <li>On Linux and macOS, into a new folder only this user can read
 *     ({@link Files#createTempDirectory}), deleted again once loaded (the
 *     process keeps the library it loaded).
 * <li>On Windows, which can't delete a library in use, into a cache of this
 *     user's ({@code %LOCALAPPDATA%\rata-dev\native}), in a folder named by
 *     the library's version and checksum, and reused while it matches. Once
 *     loaded, the loader deletes the cache's other folders, older (or
 *     newer) versions' copies, as far as it can: a copy another JVM is
 *     using can't be deleted, and stays until a later load.
 * </ul>
 *
 * <p>To load another file instead, such as one built from source, name it
 * with the system property {@value #PROPERTY} or the environment variable
 * {@value #ENVIRONMENT} (the property wins). This class is internal: not
 * part of the library's API.
 */
public final class NativeLoader {
    /** The system property naming a native library to load instead of the jar's. */
    public static final String PROPERTY = "rata.dev.native";
    /** The environment variable naming a native library to load instead of the jar's. */
    public static final String ENVIRONMENT = "RATA_DEV_NATIVE";
    /** The Rust targets the jar carries a library for. */
    public static final List<String> TARGETS = List.of(
            "x86_64-unknown-linux-gnu",
            "aarch64-unknown-linux-gnu",
            "x86_64-unknown-linux-musl",
            "aarch64-unknown-linux-musl",
            "x86_64-apple-darwin",
            "aarch64-apple-darwin",
            "x86_64-pc-windows-msvc",
            "aarch64-pc-windows-msvc");
    /** Where the libraries are in the jar. */
    public static final String RESOURCES = "/io/github/markuskimius/rata/native/";

    /** A folder of the Windows cache: a version, then 16 hex digits of the
     * library's checksum. */
    private static final Pattern COPY = Pattern.compile("[0-9A-Za-z.+-]+-[0-9a-f]{16}");

    private static volatile String loaded;

    private NativeLoader() {}

    /** The file that was loaded, or the resource it came from. */
    public static String loaded() {
        return loaded;
    }

    /** This JVM's Rust target, such as {@code aarch64-apple-darwin}, or
     * null for a platform the jar has no library for. */
    public static String target() {
        String os = System.getProperty("os.name", "").toLowerCase(Locale.ROOT);
        String arch = arch(System.getProperty("os.arch", ""));
        if (arch == null) return null;
        if (os.startsWith("linux")) return arch + "-unknown-linux-" + (isMusl() ? "musl" : "gnu");
        if (os.startsWith("mac") || os.startsWith("darwin")) return arch + "-apple-darwin";
        if (os.startsWith("windows")) return arch + "-pc-windows-msvc";
        return null;
    }

    private static String arch(String a) {
        switch (a.toLowerCase(Locale.ROOT)) {
            case "amd64":
            case "x86_64":
            case "x64":
                return "x86_64";
            case "aarch64":
            case "arm64":
                return "aarch64";
            default:
                return null;
        }
    }

    /** The library's file name for a target. */
    public static String fileName(String target) {
        if (target.contains("windows")) return "rata_dev_java.dll";
        if (target.contains("apple")) return "librata_dev_java.dylib";
        return "librata_dev_java.so";
    }

    /** Whether this Linux JVM runs on musl (such as Alpine) rather than glibc. */
    static boolean isMusl() {
        // The process's own mappings: a JVM on musl has musl's loader mapped.
        try {
            String maps = new String(Files.readAllBytes(Paths.get("/proc/self/maps")), StandardCharsets.ISO_8859_1);
            if (maps.contains("ld-musl-") || maps.contains("libc.musl-")) return true;
            if (maps.contains("libc.so.6")) return false;
        } catch (IOException | RuntimeException e) {
            // No /proc: look for musl's loader instead.
        }
        for (String a : new String[] {"x86_64", "aarch64"}) {
            if (Files.exists(Paths.get("/lib/ld-musl-" + a + ".so.1"))) return true;
        }
        return false;
    }

    /** Load the library, once. Throws {@link UnsatisfiedLinkError} if it
     * can't, saying why. */
    static synchronized void load() {
        if (loaded != null) return;
        String own = System.getProperty(PROPERTY);
        if (own == null || own.isEmpty()) own = System.getenv(ENVIRONMENT);
        if (own != null && !own.isEmpty()) {
            String path = Paths.get(own).toAbsolutePath().toString();
            System.load(path);
            loaded = path;
            return;
        }
        String target = target();
        String os = System.getProperty("os.name") + " on " + System.getProperty("os.arch");
        if (target == null) {
            throw new UnsatisfiedLinkError("rata-dev has no native library for " + os + " (the jar has " + String.join(", ", TARGETS)
                    + "); build one from source with Rust (dev/java/native in the rata repository) and name it with -D"
                    + PROPERTY + " or " + ENVIRONMENT);
        }
        String resource = RESOURCES + target + "/" + fileName(target);
        byte[] bytes;
        try (InputStream in = NativeLoader.class.getResourceAsStream(resource)) {
            if (in == null) {
                throw new UnsatisfiedLinkError("rata-dev: the jar has no " + resource + " for " + os
                        + " (a jar built from a checkout holds no native libraries: set -D" + PROPERTY + " or " + ENVIRONMENT
                        + " to one built with cargo in dev/java/native)");
            }
            bytes = in.readAllBytes();
        } catch (IOException e) {
            throw link("rata-dev: cannot read " + resource, e);
        }
        Path file = target.contains("windows") ? cached(bytes, target) : extracted(bytes, target);
        try {
            System.load(file.toString());
            if (target.contains("windows")) removeOldCopies(file.getParent());
        } finally {
            if (!target.contains("windows")) {
                // Loaded (or not): the process holds what it mapped.
                try {
                    Files.deleteIfExists(file);
                    Files.deleteIfExists(file.getParent());
                } catch (IOException e) {
                    file.toFile().deleteOnExit();
                    file.getParent().toFile().deleteOnExit();
                }
            }
        }
        loaded = resource;
    }

    private static UnsatisfiedLinkError link(String message, Throwable cause) {
        UnsatisfiedLinkError e = new UnsatisfiedLinkError(message + ": " + cause);
        e.initCause(cause);
        return e;
    }

    /** A copy in a new folder that only this user can read. */
    private static Path extracted(byte[] bytes, String target) {
        try {
            Path dir = Files.createTempDirectory("rata-dev-");
            Path file = dir.resolve(fileName(target));
            Files.write(file, bytes);
            return file;
        } catch (IOException e) {
            throw link("rata-dev: cannot extract its native library to " + System.getProperty("java.io.tmpdir"), e);
        }
    }

    /** A copy in this user's cache, reused while its checksum matches. */
    private static Path cached(byte[] bytes, String target) {
        String sum = sha256(bytes);
        String base = System.getenv("LOCALAPPDATA");
        Path root = base != null && !base.isEmpty() ? Paths.get(base, "rata-dev", "native")
                : Paths.get(System.getProperty("java.io.tmpdir"), "rata-dev-" + System.getProperty("user.name", "user"));
        Path dir = root.resolve(Rata.VERSION + "-" + sum.substring(0, 16));
        Path file = dir.resolve(fileName(target));
        try {
            if (Files.isRegularFile(file) && sha256(Files.readAllBytes(file)).equals(sum)) return file;
            Files.createDirectories(dir);
            Path tmp = Files.createTempFile(dir, "rata-dev-", ".tmp");
            try {
                Files.write(tmp, bytes);
                try {
                    Files.move(tmp, file, StandardCopyOption.ATOMIC_MOVE, StandardCopyOption.REPLACE_EXISTING);
                } catch (AtomicMoveNotSupportedException | FileAlreadyExistsException e) {
                    Files.move(tmp, file, StandardCopyOption.REPLACE_EXISTING);
                }
            } catch (IOException e) {
                // Another JVM may have put it there (and be using it) meanwhile.
                if (!(Files.isRegularFile(file) && sha256(Files.readAllBytes(file)).equals(sum))) throw e;
            } finally {
                Files.deleteIfExists(tmp);
            }
            return file;
        } catch (IOException e) {
            throw link("rata-dev: cannot copy its native library to " + dir, e);
        }
    }

    /**
     * Delete the folders beside {@code keep} in the Windows cache that hold
     * other copies of the library (other versions or checksums), as far as
     * possible: a file that can't be deleted, such as a library another JVM
     * has loaded, is left with its folder, for a later load to try again.
     * Folders not named like a copy ({@code <version>-<16 hex digits>}) are
     * never touched. Returns how many folders were deleted. Internal; public
     * for the tests.
     */
    public static int removeOldCopies(Path keep) {
        Path root = keep.toAbsolutePath().getParent();
        if (root == null) return 0;
        String own = keep.getFileName().toString();
        int removed = 0;
        try (Stream<Path> dirs = Files.list(root)) {
            for (Path dir : (Iterable<Path>) dirs::iterator) {
                String name = dir.getFileName().toString();
                if (name.equals(own) || !COPY.matcher(name).matches() || !Files.isDirectory(dir, LinkOption.NOFOLLOW_LINKS)) continue;
                if (deleteTree(dir)) removed++;
            }
        } catch (IOException | RuntimeException e) {
            // Best effort: the cache is still usable.
        }
        return removed;
    }

    /** Delete a folder of the cache and the files in it; false if anything
     * stays. */
    private static boolean deleteTree(Path dir) {
        boolean ok = true;
        try (Stream<Path> files = Files.list(dir)) {
            for (Path f : (Iterable<Path>) files::iterator) {
                try {
                    if (Files.isDirectory(f, LinkOption.NOFOLLOW_LINKS)) {
                        ok &= deleteTree(f);
                    } else {
                        Files.deleteIfExists(f);
                    }
                } catch (IOException | RuntimeException e) {
                    ok = false;
                }
            }
        } catch (IOException | RuntimeException e) {
            return false;
        }
        if (!ok) return false;
        try {
            Files.deleteIfExists(dir);
            return true;
        } catch (IOException | RuntimeException e) {
            return false;
        }
    }

    private static String sha256(byte[] bytes) {
        try {
            StringBuilder sb = new StringBuilder();
            for (byte b : MessageDigest.getInstance("SHA-256").digest(bytes)) sb.append(String.format("%02x", b));
            return sb.toString();
        } catch (NoSuchAlgorithmException e) {
            throw new IllegalStateException(e);
        }
    }
}
