package io.github.markuskimius.rata.rmp;

import io.github.markuskimius.rata.internal.Native;
import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.time.Duration;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Objects;

/** How a {@link Client} connects. Setters return {@code this}. */
public final class ClientOptions {
    String host;
    int port = 7767;
    /** null: plain; "default": the system's authorities plus ownCaDir's
     * ca.crt; else a PEM file of the only authorities trusted. */
    String tls;
    String ownCaDir;
    String secret;
    Duration connectTimeout = Duration.ofSeconds(5);
    Duration requestTimeout = Duration.ofSeconds(10);
    long maxMessage = 1 << 20;
    Character partition;
    boolean nodelay = true;
    /** TCP settings from a rata install's configuration (JSON), or null. */
    Object tuning;
    /** In a cluster: "primary", "local", "any", or null. */
    String want;
    /** In a cluster: the service's other places, as [host, port] lists. */
    List<Object> alternates = new ArrayList<>();
    long minEpoch;
    /** Follow the primary, waiting this long for one; null: don't. */
    Duration reconnectTimeout;

    public ClientOptions(String host, int port) {
        this.host = Objects.requireNonNull(host, "host");
        this.port = port;
    }

    /** Options for a service in a rata install: a remote service's host, or
     * localhost for a local one; its port, TLS, the secret to prove,
     * timeouts, and TCP settings; in a cluster, which node's copy it wants,
     * where else the service is, and its {@link #reconnectTimeout} (a
     * service with a {@code run_in} is followed on the primary). {@code rata}
     * null means {@code $RATA}.
     * Throws {@link RmpException} {@code invalid_argument} if there is no
     * such service, or it doesn't serve RMP. */
    public static ClientOptions forService(String name, String rata) {
        Map<String, Object> c = Json.object(Json.parse(Native.rmpClientSettings(rata, name)));
        ClientOptions o = new ClientOptions((String) c.get("host"), ((Number) c.get("port")).intValue());
        String tls = (String) c.get("tls");
        o.tls = "plain".equals(tls) ? null : tls;
        o.ownCaDir = (String) c.get("ownCaDir");
        if (c.get("secret") instanceof String s) o.secret = s;
        o.connectTimeout = Duration.ofMillis(((Number) c.get("connectTimeout")).longValue());
        o.requestTimeout = Duration.ofMillis(((Number) c.get("requestTimeout")).longValue());
        o.maxMessage = ((Number) c.get("maxMessage")).longValue();
        o.nodelay = Boolean.TRUE.equals(c.get("nodelay"));
        o.tuning = c.get("tuning");
        if (c.get("want") instanceof String w) o.want = w;
        if (c.get("alternates") instanceof List<?> l) o.alternates.addAll(l);
        if (c.get("minEpoch") instanceof Number n) o.minEpoch = n.longValue();
        if (c.get("reconnectTimeout") instanceof Number n) o.reconnectTimeout = Duration.ofMillis(n.longValue());
        return o;
    }

    /** Options for a service in the rata install in {@code $RATA}. */
    public static ClientOptions forService(String name) {
        return forService(name, null);
    }

    /** No TLS (the default). */
    public ClientOptions plain() {
        this.tls = null;
        return this;
    }

    /** TLS trusting only the authorities in a PEM file. Throws
     * {@link IOException} if it can't be read or holds no certificate. */
    public ClientOptions trust(Path caFile) throws IOException {
        String path = caFile.toAbsolutePath().toString();
        if (!Files.isReadable(caFile)) throw new java.nio.file.NoSuchFileException(path, null, "can't read the CA file");
        check(path, null);
        this.tls = path;
        return this;
    }

    /** TLS trusting the operating system's authorities, plus
     * {@code ca.crt} in {@code ownCaDir} (may be null). */
    public ClientOptions trustDefault(Path ownCaDir) throws IOException {
        String dir = ownCaDir == null ? null : ownCaDir.toAbsolutePath().toString();
        check("default", dir);
        this.tls = "default";
        this.ownCaDir = dir;
        return this;
    }

    private static void check(String tls, String dir) throws IOException {
        try {
            Native.rmpCheckClientTls(tls, dir);
        } catch (RmpException e) {
            throw new IOException(e.detail(), e);
        }
    }

    /** The secret to prove (its text, {@code rmp1_...}). */
    public ClientOptions secret(String secret) {
        this.secret = secret;
        return this;
    }

    public ClientOptions connectTimeout(Duration d) {
        this.connectTimeout = Objects.requireNonNull(d);
        return this;
    }

    public ClientOptions requestTimeout(Duration d) {
        this.requestTimeout = Objects.requireNonNull(d);
        return this;
    }

    public ClientOptions maxMessage(long bytes) {
        this.maxMessage = bytes;
        return this;
    }

    /** The partition letter in generated ids, A to Z (default
     * {@code $RMP_PARTITION}, or A). */
    public ClientOptions partition(char p) {
        if (p < 'A' || p > 'Z') throw new IllegalArgumentException("partition must be A to Z");
        this.partition = p;
        return this;
    }

    public ClientOptions nodelay(boolean on) {
        this.nodelay = on;
        return this;
    }

    /** In a cluster, which node's copy of the service to connect to:
     * {@code "primary"} (a server that says its node isn't PRIMARY is
     * refused), {@code "local"} (the one connected to, whatever its
     * node's state), {@code "any"}, or null (say nothing). Throws
     * {@link IllegalArgumentException} for another value. */
    public ClientOptions want(String want) {
        if (want != null && !List.of("primary", "local", "any").contains(want)) {
            throw new IllegalArgumentException("want must be primary, local, any, or null, not '" + want + "'");
        }
        this.want = want;
        return this;
    }

    /** Follow the primary: when the connection ends, or a reply says
     * {@code not_primary}, the client connects again to whichever place
     * serves as the primary, and new requests wait up to {@code d}
     * meanwhile (then fail with {@code no_primary}). Requests in flight
     * when it ended fail, and are never sent again. Null: no reconnecting
     * (the default; by name in a cluster, the service's setting). */
    public ClientOptions reconnectTimeout(Duration d) {
        this.reconnectTimeout = d;
        return this;
    }

    /** Only this place's copy of the service, whatever its node's state:
     * {@code want("local")}, no other places, no reconnecting. */
    public ClientOptions localOnly() {
        this.want = "local";
        this.alternates.clear();
        this.reconnectTimeout = null;
        return this;
    }

    String toJson() {
        Map<String, Object> m = new LinkedHashMap<>();
        m.put("host", host);
        m.put("port", port);
        m.put("tls", tls == null ? "plain" : tls);
        m.put("ownCaDir", ownCaDir);
        m.put("secret", secret);
        m.put("connectTimeout", connectTimeout.toMillis());
        m.put("requestTimeout", requestTimeout.toMillis());
        m.put("maxMessage", maxMessage);
        m.put("partition", partition == null ? null : String.valueOf(partition));
        m.put("nodelay", nodelay);
        m.put("tuning", tuning);
        m.put("want", want);
        m.put("alternates", alternates);
        m.put("minEpoch", minEpoch);
        m.put("reconnectTimeout", reconnectTimeout == null ? null : reconnectTimeout.toMillis());
        return Json.write(m);
    }
}
