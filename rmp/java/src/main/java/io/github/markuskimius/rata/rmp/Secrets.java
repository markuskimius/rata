package io.github.markuskimius.rata.rmp;

import java.io.IOException;
import java.nio.charset.StandardCharsets;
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
        String text = new String(Files.readAllBytes(file), StandardCharsets.UTF_8);
        return Wire.parseSecrets(file.toString(), text);
    }

    /** The first secret in the file: the one a client proves. Throws as
     * {@link #read} does. */
    public static String readFirst(Path file) throws IOException {
        return read(file).get(0);
    }
}
