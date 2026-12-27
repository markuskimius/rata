package io.github.markuskimius.rata.rmp;

import io.github.markuskimius.rata.RataException;

/** An RMP failure, with a code from docs/reference/rmp-errors.md, such as
 * {@code connect_failed}, {@code untrusted_cert}, {@code auth_invalid},
 * {@code timeout}, or {@code closed}. A {@link RataException}; unchecked. */
public class RmpException extends RataException {
    private static final long serialVersionUID = 1L;

    public RmpException(String code, String message) {
        super(code, message);
    }

    public RmpException(String code, String message, Throwable cause) {
        super(code, message, cause);
    }

    /** What the native library throws (an RMP failure is never in a text). */
    RmpException(String code, String message, String source, int line, int column) {
        super(code, message, source, line, column);
    }
}
