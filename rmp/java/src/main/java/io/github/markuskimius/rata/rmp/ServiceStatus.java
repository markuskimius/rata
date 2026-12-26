package io.github.markuskimius.rata.rmp;

import java.util.Collections;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

/** A service's status, by the {@code status} topic convention (a rata
 * convention, not a built-in topic; see docs/rmp/reference/protocol.md): its level
 * ({@code ok}, {@code warn}, or {@code error}), a one-line summary, and
 * its own fields (never {@code level} or {@code summary}). Immutable.
 *
 * <pre>
 * server.status(() -&gt; ServiceStatus.warn("price feed 4s behind").with("lag_ms", 4120));
 * ServiceStatus st = client.status();
 * </pre> */
public final class ServiceStatus {
    /** The topic's name. */
    public static final String TOPIC = "status";
    private static final List<String> LEVELS = List.of("ok", "warn", "error");

    private final String level;
    private final String summary;
    private final Map<String, Object> fields;

    /** A status at {@code level}; line breaks in {@code summary} become
     * spaces. */
    public ServiceStatus(String level, String summary) {
        this(level, summary, Map.of());
    }

    private ServiceStatus(String level, String summary, Map<String, Object> fields) {
        if (!LEVELS.contains(level)) {
            throw new IllegalArgumentException("level must be ok, warn, or error, not '" + level + "'");
        }
        this.level = level;
        this.summary = oneLine(summary == null ? "" : summary);
        Map<String, Object> f = new LinkedHashMap<>(fields);
        f.remove("level");
        f.remove("summary");
        this.fields = Collections.unmodifiableMap(f);
    }

    public static ServiceStatus ok(String summary) {
        return new ServiceStatus("ok", summary);
    }

    public static ServiceStatus warn(String summary) {
        return new ServiceStatus("warn", summary);
    }

    public static ServiceStatus error(String summary) {
        return new ServiceStatus("error", summary);
    }

    /** This status with one more field of the service's own, a value
     * {@link Json#write} takes. A {@code level} or {@code summary} field is
     * ignored. */
    public ServiceStatus with(String name, Object value) {
        Map<String, Object> f = new LinkedHashMap<>(fields);
        f.put(name, value == null ? Json.NULL : value);
        return new ServiceStatus(level, summary, f);
    }

    /** {@code ok}, {@code warn}, or {@code error}. */
    public String level() {
        return level;
    }

    public String summary() {
        return summary;
    }

    /** The service's own fields. */
    public Map<String, Object> fields() {
        return fields;
    }

    /** The object the {@code status} topic returns. */
    public Map<String, Object> toJson() {
        Map<String, Object> m = new LinkedHashMap<>();
        m.put("level", level);
        m.put("summary", summary);
        m.putAll(fields);
        return m;
    }

    /** Read a {@code status} reply's content (parsed). Throws
     * {@link RmpException} {@code invalid_status} without a valid level. */
    public static ServiceStatus parse(Object content) {
        if (!(content instanceof Map)) throw new RmpException("invalid_status", "the status reply is not a JSON object");
        Map<String, Object> m = Json.object(content);
        Object level = m.get("level");
        if (!(level instanceof String) || !LEVELS.contains(level)) {
            throw new RmpException("invalid_status", "the status reply has no level (ok, warn, or error)");
        }
        Object summary = m.get("summary");
        return new ServiceStatus((String) level, summary instanceof String ? (String) summary : "", m);
    }

    /** The status in a reply to {@code status}, or the {@link RmpException}
     * of its first issue ({@code unknown_topic} when the service offers
     * none). */
    public static ServiceStatus of(Reply reply) {
        if (!reply.isOk()) {
            if (reply.error().isEmpty()) throw new RmpException("handler_failed", "the status request failed");
            Issue first = reply.error().get(0);
            throw new RmpException(first.code(), first.message());
        }
        Object content;
        try {
            content = reply.content();
        } catch (RuntimeException e) {
            content = null;
        }
        return parse(content);
    }

    private static String oneLine(String s) {
        return String.join(" ", s.trim().split("\\s+")).trim();
    }

    @Override
    public boolean equals(Object o) {
        if (!(o instanceof ServiceStatus)) return false;
        ServiceStatus s = (ServiceStatus) o;
        return level.equals(s.level) && summary.equals(s.summary) && fields.equals(s.fields);
    }

    @Override
    public int hashCode() {
        return level.hashCode() * 31 + summary.hashCode();
    }

    @Override
    public String toString() {
        return Json.write(toJson());
    }
}
