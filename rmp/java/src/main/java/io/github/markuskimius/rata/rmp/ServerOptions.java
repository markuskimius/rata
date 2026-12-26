package io.github.markuskimius.rata.rmp;

import java.io.IOException;
import java.nio.file.Path;
import java.time.Duration;
import java.util.ArrayList;
import java.util.List;
import java.util.Map;
import javax.net.ssl.SSLContext;

/** How a {@link Server} runs. Setters return {@code this}. */
public final class ServerOptions {
    String service = "";
    String server = "rata-rmp " + Rmp.VERSION + " (java)";
    List<String> listen = new ArrayList<>(List.of("127.0.0.1:7767"));
    SSLContext tls;
    List<String[]> secrets = new ArrayList<>();
    long maxMessage = 1 << 20;
    int maxInflight = 64;
    Duration handshakeTimeout = Duration.ofSeconds(5);
    Duration ping = Duration.ofSeconds(30);
    int workers = 2;

    public ServerOptions() {}

    /** Options for a local service in a rata install's rmp.json; {@code rata}
     * null means {@code $RATA}. */
    public static ServerOptions forService(String name, String rata) {
        RmpJson cfg = RmpJson.find(name, rata);
        Map<String, Object> s = cfg.section("serve");
        if (s == null) throw new RmpException("invalid_argument", name + " is a remote service");
        ServerOptions o = new ServerOptions().service(name);
        o.listen = new ArrayList<>();
        for (Object a : (List<?>) s.get("listen")) o.listen.add((String) a);
        for (Object f : (List<?>) s.get("secrets")) {
            for (String t : RmpJson.readSecrets(cfg.privateDir(), (String) f)) o.secrets.add(new String[] {(String) f, t});
        }
        if (Boolean.TRUE.equals(s.get("tls"))) {
            try {
                o.tls = Tls.server(cfg.privateDir().resolve("host.crt"), cfg.privateDir().resolve("host.key"));
            } catch (IOException e) {
                throw new RmpException("invalid_argument", e.getMessage(), e);
            }
        }
        o.maxMessage = RmpJson.num(s, "max_message");
        o.maxInflight = (int) RmpJson.num(s, "max_inflight");
        o.handshakeTimeout = Duration.ofMillis(RmpJson.num(s, "handshake_timeout_ms"));
        o.ping = Duration.ofMillis(RmpJson.num(s, "ping_ms"));
        o.workers = Math.max(1, (int) RmpJson.num(s, "workers"));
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
     * library's: {@code "rata-rmp " + Rmp.VERSION + " (java)"}. */
    public ServerOptions server(String program) {
        this.server = java.util.Objects.requireNonNull(program);
        return this;
    }

    /** Addresses such as {@code 127.0.0.1:7767} or {@code [::1]:7767}. */
    public ServerOptions listen(String... addrs) {
        this.listen = new ArrayList<>(List.of(addrs));
        return this;
    }

    public ServerOptions tls(SSLContext ctx) {
        this.tls = ctx;
        return this;
    }

    /** TLS from a PEM certificate chain and private key. */
    public ServerOptions tls(Path cert, Path key) throws IOException {
        this.tls = Tls.server(cert, key);
        return this;
    }

    /** Accept this secret (any one of those added). */
    public ServerOptions secret(String name, String secret) {
        this.secrets.add(new String[] {name, secret});
        return this;
    }

    public ServerOptions maxMessage(long bytes) {
        this.maxMessage = bytes;
        return this;
    }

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
}
