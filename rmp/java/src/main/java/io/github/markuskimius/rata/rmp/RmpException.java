package io.github.markuskimius.rata.rmp;

/** A failure with a code from docs/rmp/reference/protocol.md, such as {@code connect_failed},
 * {@code untrusted_cert}, {@code auth_invalid}, {@code timeout}, or
 * {@code closed}. */
public class RmpException extends RuntimeException {
    private static final long serialVersionUID = 1L;
    private final String code;

    public RmpException(String code, String message) {
        super(message + " (" + code + ")");
        this.code = code;
    }

    public RmpException(String code, String message, Throwable cause) {
        super(message + " (" + code + ")", cause);
        this.code = code;
    }

    /** The code, such as {@code timeout}. */
    public String code() {
        return code;
    }
}
