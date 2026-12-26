package io.github.markuskimius.rata.rmp;

import java.io.BufferedInputStream;
import java.io.BufferedOutputStream;
import java.io.EOFException;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.net.InetSocketAddress;
import java.net.Socket;
import java.net.SocketTimeoutException;
import java.util.ArrayList;
import java.util.List;
import java.util.Map;
import java.util.concurrent.CompletableFuture;
import java.util.concurrent.CompletionException;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.CountDownLatch;
import java.util.concurrent.ExecutionException;
import java.util.concurrent.LinkedBlockingQueue;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.TimeoutException;
import javax.net.ssl.SNIHostName;
import javax.net.ssl.SSLException;
import javax.net.ssl.SSLHandshakeException;
import javax.net.ssl.SSLParameters;
import javax.net.ssl.SSLSocket;

/**
 * A connection to an RMP service. Safe to share between threads: each
 * {@link #request} gets its own reply, in whatever order replies arrive.
 *
 * <pre>{@code
 * try (Client c = Client.connectService("RATA_MONITOR")) {
 *     Reply r = c.request("status");
 *     System.out.println(r.status() + " " + r.contentJson());
 * }
 * }</pre>
 */
public final class Client implements AutoCloseable {
    private final Socket sock;
    private final InputStream in;
    private final OutputStream out;
    private final ClientOptions opts;
    private final IdGen ids;
    private final Map<String, CompletableFuture<Reply>> byId = new ConcurrentHashMap<>();
    private final LinkedBlockingQueue<Object> unclaimed = new LinkedBlockingQueue<>();
    private final Object writeLock = new Object();
    private final CompletableFuture<Void> challengeSeen = new CompletableFuture<>();
    private volatile RmpException dead;
    /** Counted down once the reader has recorded why the connection ended. */
    private final CountDownLatch ended = new CountDownLatch(1);
    private volatile boolean challenged;

    private Client(Socket sock, InputStream in, OutputStream out, ClientOptions opts) {
        this.sock = sock;
        this.in = in;
        this.out = out;
        this.opts = opts;
        this.ids = new IdGen(IdGen.defaultPrefix(System.getProperty("user.name", "")), opts.partition);
    }

    /** Connect, upgrade, and answer the challenge if the service sends one. */
    public static Client connect(ClientOptions opts) {
        Socket raw = new Socket();
        try {
            raw.connect(new InetSocketAddress(opts.host, opts.port), (int) opts.connectTimeout.toMillis());
            raw.setTcpNoDelay(opts.nodelay);
        } catch (IOException e) {
            closeQuietly(raw);
            throw new RmpException("connect_failed", opts.host + ":" + opts.port + ": " + e.getMessage(), e);
        }
        Socket sock = raw;
        try {
            raw.setSoTimeout((int) opts.connectTimeout.toMillis());
            if (opts.tls != null) {
                SSLSocket s = (SSLSocket) opts.tls.getSocketFactory().createSocket(raw, opts.host, opts.port, true);
                SSLParameters p = s.getSSLParameters();
                p.setEndpointIdentificationAlgorithm("HTTPS");
                if (!opts.host.matches("[0-9.]+|.*:.*")) p.setServerNames(List.of(new SNIHostName(opts.host)));
                s.setSSLParameters(p);
                sock = s;
                s.startHandshake();
            }
            InputStream in = new BufferedInputStream(sock.getInputStream());
            OutputStream out = new BufferedOutputStream(sock.getOutputStream());
            String key = Wire.b64url(randomBytes(16)) + "==";
            Wire.write(out, Wire.request(opts.host + ":" + opts.port, key));
            String head;
            try {
                head = Wire.readHead(in);
            } catch (EOFException e) {
                throw new RmpException("tls_mismatch", "the server closed the connection while connecting; "
                        + (opts.tls == null ? "it may require TLS" : "it may not use TLS"));
            }
            String why = Wire.checkResponse(head, key);
            if (why != null) throw new RmpException("connect_failed", "the server refused the upgrade: " + why);
            sock.setSoTimeout(0);
            Client c = new Client(sock, in, out, opts);
            Thread t = new Thread(c::readLoop, "rmp-client-" + opts.host + ":" + opts.port);
            t.setDaemon(true);
            t.start();
            if (opts.secret != null) {
                // A service that accepts secrets sends its challenge with the
                // upgrade response; wait briefly for it.
                try {
                    c.challengeSeen.get(Math.min(1000, opts.connectTimeout.toMillis()), TimeUnit.MILLISECONDS);
                } catch (TimeoutException e) {
                    // No challenge: none needed.
                } catch (InterruptedException e) {
                    Thread.currentThread().interrupt();
                } catch (ExecutionException e) {
                    // Failure is recorded in dead.
                }
                if (c.dead != null) throw c.dead;
            }
            return c;
        } catch (RmpException e) {
            closeQuietly(sock);
            throw e;
        } catch (SSLHandshakeException e) {
            closeQuietly(sock);
            throw sslError(e);
        } catch (SSLException e) {
            closeQuietly(sock);
            throw new RmpException("tls_mismatch", "TLS failed (" + e.getMessage() + "); the server may not use TLS", e);
        } catch (SocketTimeoutException e) {
            closeQuietly(sock);
            throw new RmpException("timeout", "timed out connecting", e);
        } catch (IOException e) {
            closeQuietly(sock);
            throw new RmpException(opts.tls != null ? "tls_mismatch" : "connect_failed", "connecting: " + e.getMessage(), e);
        }
    }

    /** Connect to a service by name, with its settings from rmp.json in
     * {@code $RATA}. */
    public static Client connectService(String name) {
        return connect(ClientOptions.forService(name));
    }

    /** Connect to a service by name, with its settings from rmp.json in the
     * rata install {@code rata} (null means {@code $RATA}). */
    public static Client connectService(String name, String rata) {
        return connect(ClientOptions.forService(name, rata));
    }

    private static RmpException sslError(SSLHandshakeException e) {
        String all = "";
        for (Throwable t = e; t != null; t = t.getCause()) all += " " + t.getMessage();
        if (all.contains("No subject alternative") || all.contains("No name matching")) {
            return new RmpException("cert_name", "the server's certificate doesn't name this host: " + e.getMessage(), e);
        }
        if (all.contains("PKIX") || all.contains("certification path") || all.contains("unable to find valid")) {
            return new RmpException("untrusted_cert", "the server's certificate isn't trusted: " + e.getMessage(), e);
        }
        return new RmpException("tls_mismatch", "TLS failed (" + e.getMessage() + "); the server may not use TLS", e);
    }

    private static byte[] randomBytes(int n) {
        byte[] b = new byte[n];
        Wire.RANDOM.nextBytes(b);
        return b;
    }

    private static void closeQuietly(Socket s) {
        try {
            s.close();
        } catch (IOException ignored) {
            // Already closing.
        }
    }

    /** Whether the service sent a challenge. */
    public boolean challenged() {
        return challenged;
    }

    private void readLoop() {
        try {
            for (;;) {
                Wire.Frame f;
                try {
                    f = Wire.read(in, false, opts.maxMessage);
                } catch (Wire.FrameException e) {
                    fail(new RmpException(e.close == Wire.CLOSE_TOO_BIG ? "too_large" : "invalid_message", e.getMessage()));
                    return;
                }
                if (f.op == Wire.OP_PING) {
                    send(Wire.encode(Wire.OP_PONG, f.payload, true));
                } else if (f.op == Wire.OP_CLOSE) {
                    String reason = new String(f.payload, Math.min(2, f.payload.length), Math.max(0, f.payload.length - 2), java.nio.charset.StandardCharsets.UTF_8);
                    fail(new RmpException("closed", ("the server closed the connection (" + Wire.closeCode(f.payload) + ") " + reason).trim()));
                    return;
                } else if (f.op == Wire.OP_TEXT) {
                    message(f.text());
                } else if (f.op == Wire.OP_BINARY) {
                    fail(new RmpException("invalid_message", "the server sent a binary frame"));
                    return;
                }
            }
        } catch (RmpException e) {
            fail(e);
        } catch (IOException e) {
            fail(new RmpException(dead != null ? dead.code() : "closed", "the connection ended: " + e.getMessage(), e));
        }
    }

    private void message(String text) throws IOException {
        Map<String, Object> m;
        try {
            m = Json.object(Json.parse(text));
        } catch (RuntimeException e) {
            throw new RmpException("invalid_message", "not JSON from the server: " + e.getMessage());
        }
        Object type = m.get("type");
        if ("challenge".equals(type)) {
            challenged = true;
            if (opts.secret != null) send(Wire.text(Wire.response(Wire.proof(opts.secret, String.valueOf(m.get("nonce")))), true));
            challengeSeen.complete(null);
        } else if ("reply".equals(type)) {
            Reply r = parseReply(m);
            CompletableFuture<Reply> f = r.id() == null ? null : byId.remove(r.id());
            if (f != null) f.complete(r);
            else unclaimed.add(r);
        } else if ("abort".equals(type)) {
            Object a = m.get("abort");
            Map<String, Object> first = a instanceof List && !((List<?>) a).isEmpty() ? Json.object(((List<?>) a).get(0)) : Map.of();
            throw new RmpException(String.valueOf(first.getOrDefault("code", "closed")), String.valueOf(first.getOrDefault("message", "the server aborted the connection")));
        } else {
            throw new RmpException("invalid_message", "the server sent a '" + type + "' message");
        }
    }

    private static Reply parseReply(Map<String, Object> m) {
        Object status = m.get("status");
        if (!"ok".equals(status) && !"warn".equals(status) && !"error".equals(status)) {
            throw new RmpException("invalid_message", "a reply without a valid status");
        }
        List<Issue> issues = new ArrayList<>();
        Object e = m.get("error");
        if (e instanceof List) for (Object i : (List<?>) e) issues.add(Issue.fromJson(i));
        Object topic = m.get("topic");
        Object id = m.get("id");
        return new Reply((String) status, topic instanceof String ? (String) topic : null, id instanceof String ? (String) id : null,
                m.containsKey("content") ? Json.write(m.get("content")) : null, issues);
    }

    private void fail(RmpException e) {
        if (dead == null) dead = e;
        ended.countDown();
        challengeSeen.complete(null);
        for (CompletableFuture<Reply> f : byId.values()) f.completeExceptionally(dead);
        byId.clear();
        unclaimed.add(dead);
        closeQuietly(sock);
    }

    private void send(byte[] frame) throws IOException {
        synchronized (writeLock) {
            Wire.write(out, frame);
        }
    }

    private static String contentJson(Object content) {
        if (content == null) return null;
        try {
            return Json.write(content);
        } catch (IllegalArgumentException e) {
            throw new RmpException("invalid_content", "the content isn't JSON: " + e.getMessage());
        }
    }

    /** Send a request without waiting for its reply (see {@link #recv}).
     * Content may be null (none) or anything {@link Json#write} takes. */
    public void send(String topic, String id, Object content, List<String> ignore) {
        if (dead != null) throw dead;
        String msg = Wire.request(topic, id, ignore, contentJson(content));
        try {
            send(Wire.text(msg, true));
        } catch (IOException e) {
            // The server may have just ended the connection (an abort, such
            // as auth_invalid, then a close), and the reader may still be
            // reading why: report that reason, not the failed write.
            try {
                ended.await(1, TimeUnit.SECONDS);
            } catch (InterruptedException ie) {
                Thread.currentThread().interrupt();
            }
            if (dead != null) throw dead;
            throw new RmpException("connect_failed", "sending: " + e.getMessage(), e);
        }
    }

    /** The next reply no {@link #request} is waiting for, in arrival order. */
    public Reply recv() {
        try {
            Object o = unclaimed.poll(opts.requestTimeout.toMillis(), TimeUnit.MILLISECONDS);
            if (o == null) throw new RmpException("timeout", "timed out waiting for a reply");
            if (o instanceof RmpException) {
                unclaimed.add(o);
                throw (RmpException) o;
            }
            return (Reply) o;
        } catch (InterruptedException e) {
            Thread.currentThread().interrupt();
            throw new RmpException("closed", "interrupted");
        }
    }

    /** Send a request with a generated id; its reply, when it arrives. The
     * future fails with an {@link RmpException} (such as {@code timeout}
     * after the request timeout) if no reply comes. */
    public CompletableFuture<Reply> requestAsync(String topic, Object content, List<String> ignore) {
        if (dead != null) return CompletableFuture.failedFuture(dead);
        String id = ids.next(topic);
        CompletableFuture<Reply> f = new CompletableFuture<>();
        byId.put(id, f);
        try {
            send(topic, id, content, ignore);
        } catch (RmpException e) {
            byId.remove(id);
            return CompletableFuture.failedFuture(e);
        }
        if (dead != null && byId.remove(id) != null) f.completeExceptionally(dead);
        // A timeout fails the future with an RmpException ("timeout"), like
        // every other failure, not with the TimeoutException orTimeout uses.
        return f.orTimeout(opts.requestTimeout.toMillis(), TimeUnit.MILLISECONDS)
                .exceptionallyCompose(e -> {
                    Throwable c = e instanceof CompletionException && e.getCause() != null ? e.getCause() : e;
                    if (c instanceof TimeoutException) c = new RmpException("timeout", "timed out waiting for a reply");
                    return CompletableFuture.failedFuture(c);
                })
                .whenComplete((r, e) -> byId.remove(id));
    }

    /** Send a request with a generated id and wait for its reply. */
    public Reply request(String topic, Object content, List<String> ignore) {
        try {
            return requestAsync(topic, content, ignore).get();
        } catch (ExecutionException e) {
            Throwable c = e.getCause();
            if (c instanceof RmpException) throw (RmpException) c;
            if (c instanceof TimeoutException) throw new RmpException("timeout", "timed out waiting for a reply");
            throw new RmpException("closed", String.valueOf(c), c);
        } catch (InterruptedException e) {
            Thread.currentThread().interrupt();
            throw new RmpException("closed", "interrupted");
        }
    }

    public Reply request(String topic, Object content) {
        return request(topic, content, List.of());
    }

    public Reply request(String topic) {
        return request(topic, null, List.of());
    }

    /** Ask for the service's status (the {@code status} topic convention).
     * Throws {@link RmpException} {@code unknown_topic} if it offers none,
     * {@code invalid_status} if its answer has no valid level. */
    public ServiceStatus status() {
        return ServiceStatus.of(request(ServiceStatus.TOPIC));
    }

    /** {@link #status} without waiting. */
    public CompletableFuture<ServiceStatus> statusAsync() {
        return requestAsync(ServiceStatus.TOPIC, null, List.of()).thenApply(ServiceStatus::of);
    }

    @Override
    public void close() {
        if (dead == null) {
            dead = new RmpException("closed", "the connection is closed");
            try {
                send(Wire.encode(Wire.OP_CLOSE, Wire.closePayload(Wire.CLOSE_NORMAL, ""), true));
            } catch (IOException ignored) {
                // Closing anyway.
            }
        }
        closeQuietly(sock);
    }
}
