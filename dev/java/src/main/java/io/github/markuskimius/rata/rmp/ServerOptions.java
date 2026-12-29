package io.github.markuskimius.rata.rmp;

import io.github.markuskimius.rata.Rata;
import io.github.markuskimius.rata.internal.Handle;
import io.github.markuskimius.rata.internal.Native;
import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.time.Duration;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

/** How a {@link Server} runs. Setters return {@code this}. */
public final class ServerOptions {
    String service = "";
    String server = "rata-dev " + Rata.VERSION + " (java)";
    List<String> listen = new ArrayList<>(List.of("127.0.0.1:7767"));
    /** PEM text, or null for no TLS. */
    String cert;
    String key;
    List<String[]> secrets = new ArrayList<>();
    long maxMessage = 1 << 20;
    int maxInflight = 64;
    Duration handshakeTimeout = Duration.ofSeconds(5);
    Duration ping = Duration.ofSeconds(30);
    int workers = 2;
    boolean busyPoll;
    /** From forService: the install's settings, which follow `rata
     * install`, for the TLS and secrets not set otherwise. */
    Handle base;
    /** Whether the base's TLS (or its lack) and secrets still apply. */
    boolean baseTls;
    boolean baseSecrets;

    public ServerOptions() {}

    /** Options for a local service in a rata install: where to listen, TLS,
     * secrets, and limits. {@code rata} null means {@code $RATA}. A server
     * started with them picks up new TLS settings and secrets from its next
     * connection after {@code rata install}, unless {@link #tls} or
     * {@link #secret} changed them. In a cluster install, the server
     * follows its node's state: it reports it to clients, refuses those
     * that want the primary while its node isn't PRIMARY, and answers
     * {@code not_primary} on its {@link Server#primaryOnly} topics. Throws
     * {@link RmpException}
     * {@code invalid_argument} if there is no such local service with a
     * port. */
    public static ServerOptions forService(String name, String rata) {
        long id = Native.rmpServerSettings(rata, name);
        ServerOptions o = new ServerOptions();
        o.base = new Handle(id, o, null);
        Map<String, Object> v = Json.object(Json.parse(Native.rmpServerBaseView(id)));
        o.service = (String) v.get("service");
        o.listen = new ArrayList<>();
        for (Object a : (List<?>) v.get("listen")) o.listen.add((String) a);
        for (Object p : (List<?>) v.get("secrets")) {
            List<?> pair = (List<?>) p;
            o.secrets.add(new String[] {(String) pair.get(0), (String) pair.get(1)});
        }
        o.baseTls = true;
        o.baseSecrets = true;
        o.maxMessage = ((Number) v.get("maxMessage")).longValue();
        o.maxInflight = ((Number) v.get("maxInflight")).intValue();
        o.handshakeTimeout = Duration.ofMillis(((Number) v.get("handshakeTimeout")).longValue());
        o.ping = Duration.ofMillis(((Number) v.get("ping")).longValue());
        o.workers = Math.max(1, ((Number) v.get("workers")).intValue());
        return o;
    }

    /** Options for a local service in the rata install in {@code $RATA}. */
    public static ServerOptions forService(String name) {
        return forService(name, null);
    }

    /** The service's name, for {@code info} and messages. */
    public ServerOptions service(String name) {
        this.service = name;
        return this;
    }

    /** The program and its version, which {@code info} reports as
     * {@code server}, such as {@code "prices 1.0"}. By default, this
     * library's: {@code "rata-dev " + Rata.VERSION + " (java)"}. */
    public ServerOptions server(String program) {
        this.server = java.util.Objects.requireNonNull(program);
        return this;
    }

    /** Addresses such as {@code 127.0.0.1:7767} or {@code [::1]:7767}
     * (port 0: a free port). */
    public ServerOptions listen(String... addrs) {
        this.listen = new ArrayList<>(List.of(addrs));
        return this;
    }

    /** No TLS (the default, unless {@link #forService} gave it). */
    public ServerOptions plain() {
        this.cert = null;
        this.key = null;
        this.baseTls = false;
        return this;
    }

    /** TLS from a PEM certificate chain and private key. Throws
     * {@link IOException} if they can't be read or aren't valid. */
    public ServerOptions tls(Path cert, Path key) throws IOException {
        String c = Files.readString(cert);
        String k = Files.readString(key);
        try {
            Native.rmpCheckServerTls(c, k);
        } catch (RmpException e) {
            throw new IOException(e.detail(), e);
        }
        this.cert = c;
        this.key = k;
        this.baseTls = false;
        return this;
    }

    /** Accept this secret (any one of those added); {@code name} is what
     * {@link Request#secret} reports. */
    public ServerOptions secret(String name, String secret) {
        this.secrets.add(new String[] {name, secret});
        this.baseSecrets = false;
        return this;
    }

    public ServerOptions maxMessage(long bytes) {
        this.maxMessage = bytes;
        return this;
    }

    /** Requests a connection may have handed to handlers and not yet
     * answered (waiting for the dispatch thread or a worker, or running);
     * more get {@code busy}. */
    public ServerOptions maxInflight(int n) {
        this.maxInflight = n;
        return this;
    }

    public ServerOptions handshakeTimeout(Duration d) {
        this.handshakeTimeout = d;
        return this;
    }

    /** Ping an idle client this often; zero for never. */
    public ServerOptions ping(Duration d) {
        this.ping = d;
        return this;
    }

    /** Threads for slow handlers. */
    public ServerOptions workers(int n) {
        this.workers = n;
        return this;
    }

    /** Spin instead of sleeping while the network thread waits (lower
     * latency, a CPU kept busy). */
    public ServerOptions busyPoll(boolean on) {
        this.busyPoll = on;
        return this;
    }

    String toJson() {
        Map<String, Object> m = new LinkedHashMap<>();
        m.put("service", service);
        m.put("server", server);
        m.put("listen", listen);
        if (base != null && baseTls) {
            m.put("tls", "base");
        } else if (cert != null) {
            Map<String, Object> t = new LinkedHashMap<>();
            t.put("cert", cert);
            t.put("key", key);
            m.put("tls", t);
        } else {
            m.put("tls", null);
        }
        if (base != null && baseSecrets) {
            m.put("secrets", "base");
        } else {
            List<Object> s = new ArrayList<>();
            for (String[] p : secrets) s.add(List.of(p[0], p[1]));
            m.put("secrets", s);
        }
        m.put("maxMessage", maxMessage);
        m.put("maxInflight", maxInflight);
        m.put("handshakeTimeout", handshakeTimeout.toMillis());
        m.put("ping", ping.toMillis());
        m.put("busyPoll", busyPoll);
        return Json.write(m);
    }
}
