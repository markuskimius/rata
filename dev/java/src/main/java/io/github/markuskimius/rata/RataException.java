package io.github.markuskimius.rata;

/**
 * A failure: a {@link #code} a program can test (such as
 * {@code unknown_service}, {@code config_invalid}, {@code rex.type.operand},
 * or one of RMP's codes), the text for people ({@link #detail}), and, for an
 * error in a file or a text, where it is ({@link #source}, {@link #line},
 * {@link #column}). {@link #getMessage} has them all:
 * {@code source:line:column: text (code)}, with the location only when there
 * is one. Codes don't change; messages may be reworded, so test the code.
 *
 * <p>RMP's failures are {@link io.github.markuskimius.rata.rmp.RmpException},
 * a subclass. Like it, this is unchecked.
 */
public class RataException extends RuntimeException {
    private static final long serialVersionUID = 1L;
    private final String code;
    private final String detail;
    private final String source;
    private final int line;
    private final int column;

    public RataException(String code, String message) {
        this(code, message, null, 0, 0);
    }

    /** A failure at {@code source}, {@code line}, {@code column} (1-based;
     * {@code source} null and the others 0 when it isn't in a text). */
    public RataException(String code, String message, String source, int line, int column) {
        this(code, message, source, line, column, null);
    }

    /** The same, with a cause. */
    public RataException(String code, String message, Throwable cause) {
        this(code, message, null, 0, 0, cause);
    }

    private RataException(String code, String message, String source, int line, int column, Throwable cause) {
        super(where(source, line, column) + message + " (" + code + ")", cause);
        this.code = code;
        this.detail = message;
        this.source = source;
        this.line = line;
        this.column = column;
    }

    private static String where(String source, int line, int column) {
        return source != null && line > 0 ? source + ":" + line + ":" + column + ": " : "";
    }

    /** The code, such as {@code unknown_service}. */
    public String code() {
        return code;
    }

    /** The text alone, without the location and the code. */
    public String detail() {
        return detail;
    }

    /** The file or text the error is in (as named when it was given), or
     * null. */
    public String source() {
        return source;
    }

    /** The line, from 1; 0 when unknown. */
    public int line() {
        return line;
    }

    /** The column, from 1; 0 when unknown. */
    public int column() {
        return column;
    }
}
