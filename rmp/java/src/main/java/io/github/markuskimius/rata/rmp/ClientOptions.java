package io.github.markuskimius.rata.rmp;

import java.io.IOException;
import java.nio.file.Path;
import java.time.Duration;
import java.util.Map;
import javax.net.ssl.SSLContext;

/** How a {@link Client} connects. Setters return {@code this}. */
public final class ClientOptions {
    String host;
    int port = 7767;
    SSLContext tls;
    String secret;
    Duration connectTimeout = Duration.ofSeconds(5);
    Duration requestTimeout = Duration.ofSeconds(10);
    long maxMessage = 1 << 20;
    char partition = IdGen.envPartition();
    boolean nodelay = true;

    public ClientOptions(String host, int port) {
        this.host = host;
        this.port = port;
    }

    /** Options for a service in a rata install's rmp.json; {@code rata}
     * null means {@code $RATA}. */
    public static ClientOptions forService(String name, String rata) {
        RmpJson cfg = RmpJson.find(name, rata);
        Map<String, Object> c = cfg.section("connect");
        ClientOptions o = new ClientOptions((String) c.get("host"), (int) RmpJson.num(c, "port"));
        String tls = (String) c.get("tls");
        try {
            if ("default".equals(tls)) o.tls = Tls.clientDefault(cfg.publicDir());
            else if (!"off".equals(tls)) o.tls = Tls.clientTrusting(cfg.publicDir().resolve((String) c.get("cert")));
        } catch (IOException e) {
            throw new RmpException("invalid_argument", e.getMessage(), e);
        }
        Object secret = c.get("secret");
        if (secret instanceof String) o.secret = RmpJson.readSecrets(cfg.privateDir(), (String) secret).get(0);
        o.connectTimeout = Duration.ofMillis(RmpJson.num(c, "connect_timeout_ms"));
        o.requestTimeout = Duration.ofMillis(RmpJson.num(c, "request_timeout_ms"));
        o.maxMessage = RmpJson.num(c, "max_message");
        Map<String, Object> tuning = cfg.section("tuning");
        if (tuning != null && tuning.get("nodelay") instanceof Boolean) o.nodelay = (Boolean) tuning.get("nodelay");
        return o;
    }

    /** Options for a service in the rata install in {@code $RATA}. */
    public static ClientOptions forService(String name) {
        return forService(name, null);
    }

    /** TLS with this context; null (the default) for none. */
    public ClientOptions tls(SSLContext ctx) {
        this.tls = ctx;
        return this;
    }

    /** TLS trusting only the authorities in a PEM file. */
    public ClientOptions trust(Path caFile) throws IOException {
        this.tls = Tls.clientTrusting(caFile);
        return this;
    }

    /** TLS trusting the JDK's authorities, plus ca.crt in {@code ownCaDir}
     * (may be null). */
    public ClientOptions trustDefault(Path ownCaDir) throws IOException {
        this.tls = Tls.clientDefault(ownCaDir);
        return this;
    }

    public ClientOptions secret(String secret) {
        this.secret = secret;
        return this;
    }

    public ClientOptions connectTimeout(Duration d) {
        this.connectTimeout = d;
        return this;
    }

    public ClientOptions requestTimeout(Duration d) {
        this.requestTimeout = d;
        return this;
    }

    public ClientOptions maxMessage(long bytes) {
        this.maxMessage = bytes;
        return this;
    }

    /** The partition letter in generated ids, A to Z. */
    public ClientOptions partition(char p) {
        if (p < 'A' || p > 'Z') throw new IllegalArgumentException("partition must be A to Z");
        this.partition = p;
        return this;
    }

    public ClientOptions nodelay(boolean on) {
        this.nodelay = on;
        return this;
    }
}
