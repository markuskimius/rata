package io.github.markuskimius.rata.rmp;

import java.net.SocketAddress;
import java.util.List;

/** A request, as a handler sees it. */
public final class Request {
    private final String topic;
    private final String id;
    private final String contentJson;
    private final List<String> ignore;
    private final String secret;
    private final SocketAddress peer;
    private final long connection;

    Request(String topic, String id, String contentJson, List<String> ignore, String secret, SocketAddress peer, long connection) {
        this.topic = topic;
        this.id = id;
        this.contentJson = contentJson;
        this.ignore = List.copyOf(ignore);
        this.secret = secret;
        this.peer = peer;
        this.connection = connection;
    }

    public String topic() {
        return topic;
    }

    /** The client's id for the request, or null. */
    public String id() {
        return id;
    }

    /** The content as JSON text; null if there is none (a request whose
     * content is JSON {@code null} has none). */
    public String contentJson() {
        return contentJson;
    }

    /** The content, parsed (see {@link Json}); null if there is none. */
    public Object content() {
        return contentJson == null ? null : Json.parse(contentJson);
    }

    /** The warning codes the client said to ignore. */
    public List<String> ignore() {
        return ignore;
    }

    public boolean ignored(String code) {
        return ignore.contains(code);
    }

    /** The name of the secret file the client proved, or null. */
    public String secret() {
        return secret;
    }

    /** The client's address and port. */
    public SocketAddress peer() {
        return peer;
    }

    /** The connection the request came on: a number no other connection
     * of this server has had. */
    public long connection() {
        return connection;
    }

    /** Start checking the request. */
    public Checks checks() {
        return new Checks(ignore);
    }
}
