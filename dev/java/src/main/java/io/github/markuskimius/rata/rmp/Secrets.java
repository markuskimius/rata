package io.github.markuskimius.rata.rmp;

import io.github.markuskimius.rata.internal.Native;
import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.List;

/** {@code .secret} files, as {@code rata secret} writes them: one secret
 * ({@code rmp1_...}) a line, with blank lines and {@code #} comments
 * allowed. A service accepts every secret in its file; a client proves the
 * first. */
public final class Secrets {
    private Secrets() {}

    /** Every secret in the file, in order. Throws {@link IOException} if it
     * can't be read, and {@link RmpException} {@code invalid_argument} if a
     * line isn't a secret or there is none. */
    public static List<String> read(Path file) throws IOException {
        String text = Files.readString(file);
        Path name = file.getFileName();
        return List.of(Native.rmpParseSecrets(name == null ? file.toString() : name.toString(), text));
    }

    /** The first secret in the file: the one a client proves. Throws as
     * {@link #read} does. */
    public static String readFirst(Path file) throws IOException {
        return read(file).get(0);
    }

    /** A new secret's text ({@code rmp1_...}), as {@code rata secret} makes
     * one. */
    public static String newSecret() {
        return Native.rmpNewSecret();
    }

    /** Whether {@code text} is a secret's text. */
    public static boolean valid(String text) {
        return Native.rmpValidSecret(text);
    }

    /** The proof of {@code secret} for a challenge's {@code nonce}, as a
     * client sends it (docs/reference/rmp-protocol.md). */
    public static String proof(String secret, String nonce) {
        return Native.rmpProof(secret, nonce);
    }
}
