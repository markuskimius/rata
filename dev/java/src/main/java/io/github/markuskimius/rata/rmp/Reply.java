package io.github.markuskimius.rata.rmp;

import java.util.ArrayList;
import java.util.Collections;
import java.util.List;

/**
 * A reply: what a client receives, and what a handler may return.
 *
 * <p>The status is {@code ok} (with content or none), {@code warn} (the
 * request was not carried out; resend it ignoring the warnings to go ahead),
 * or {@code error}.
 */
public final class Reply {
    private final String status;
    private final String topic;
    private final String id;
    private final String contentJson;
    private final List<Issue> error;

    Reply(String status, String topic, String id, String contentJson, List<Issue> error) {
        this.status = status;
        this.topic = topic;
        this.id = id;
        this.contentJson = contentJson;
        this.error = Collections.unmodifiableList(error);
    }

    /** ok, with no content. */
    public static Reply ok() {
        return new Reply("ok", null, null, null, Collections.emptyList());
    }

    /** ok, with content: any value {@link Json#write} takes. */
    public static Reply ok(Object content) {
        return new Reply("ok", null, null, Json.write(content), Collections.emptyList());
    }

    /** ok, with content that is already JSON text. */
    public static Reply raw(String contentJson) {
        return new Reply("ok", null, null, contentJson, Collections.emptyList());
    }

    /** One error. */
    public static Reply error(String code, String message) {
        return issues(List.of(Issue.error(code, message)));
    }

    /** One error, with a {@code detail}: any value {@link Json#write} takes. */
    public static Reply error(String code, String message, Object detail) {
        return issues(List.of(Issue.error(code, message, detail)));
    }

    /** Warnings and errors (errors are sent first); the status is error if
     * any is an error, else warn. */
    public static Reply issues(List<Issue> issues) {
        if (issues.isEmpty()) throw new IllegalArgumentException("no issues");
        List<Issue> sorted = new ArrayList<>(issues);
        sorted.sort((a, b) -> Boolean.compare(!a.isError(), !b.isError()));
        return new Reply(sorted.get(0).isError() ? "error" : "warn", null, null, null, sorted);
    }

    /** {@code ok}, {@code warn}, or {@code error}. */
    public String status() {
        return status;
    }

    public boolean isOk() {
        return "ok".equals(status);
    }

    /** The topic the reply is for (null only for a request without one). */
    public String topic() {
        return topic;
    }

    /** The request's id, or null if it had none. */
    public String id() {
        return id;
    }

    /** The content as JSON text; null if there is none. */
    public String contentJson() {
        return contentJson;
    }

    /** The content, parsed (see {@link Json}); null if there is none. */
    public Object content() {
        return contentJson == null ? null : Json.parse(contentJson);
    }

    /** The warnings and errors, errors first; empty when ok. */
    public List<Issue> error() {
        return error;
    }

    /** The codes of the warnings, to resend with. */
    public List<String> warningCodes() {
        List<String> out = new ArrayList<>();
        for (Issue i : error) if (!i.isError()) out.add(i.code());
        return out;
    }

    @Override
    public String toString() {
        return "Reply[" + status + " " + topic + " " + id + (contentJson != null ? " " + contentJson : "") + (error.isEmpty() ? "" : " " + error) + "]";
    }
}
