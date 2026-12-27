package io.github.markuskimius.rata.rmp;

import java.util.LinkedHashMap;
import java.util.Map;
import java.util.Objects;

/** One problem with a request: a warning (which the client may ignore by
 * resending) or an error. */
public final class Issue {
    private final String level;
    private final String code;
    private final String message;
    private final Object detail;

    public Issue(String level, String code, String message, Object detail) {
        if (!"warn".equals(level) && !"error".equals(level)) throw new IllegalArgumentException("level must be warn or error");
        this.level = level;
        this.code = Objects.requireNonNull(code);
        this.message = Objects.requireNonNull(message);
        this.detail = detail;
    }

    public static Issue warn(String code, String message) {
        return new Issue("warn", code, message, null);
    }

    /** A warning with a {@code detail}: any value {@link Json#write} takes. */
    public static Issue warn(String code, String message, Object detail) {
        return new Issue("warn", code, message, detail);
    }

    public static Issue error(String code, String message) {
        return new Issue("error", code, message, null);
    }

    /** An error with a {@code detail}: any value {@link Json#write} takes. */
    public static Issue error(String code, String message, Object detail) {
        return new Issue("error", code, message, detail);
    }

    /** {@code warn} or {@code error}. */
    public String level() {
        return level;
    }

    public String code() {
        return code;
    }

    public String message() {
        return message;
    }

    /** Anything more, as parsed JSON; null if none. */
    public Object detail() {
        return detail;
    }

    public boolean isError() {
        return "error".equals(level);
    }

    Map<String, Object> toJson() {
        Map<String, Object> m = new LinkedHashMap<>();
        m.put("level", level);
        m.put("code", code);
        m.put("message", message);
        if (detail != null && detail != Json.NULL) m.put("detail", detail);
        return m;
    }

    static Issue fromJson(Object o) {
        Map<String, Object> m = Json.object(o);
        return new Issue(String.valueOf(m.get("level")), String.valueOf(m.get("code")), String.valueOf(m.get("message")), m.get("detail"));
    }

    @Override
    public String toString() {
        return level + " " + code + ": " + message;
    }
}
