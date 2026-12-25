package io.github.markuskimius.rata.rmp;

import java.io.BufferedInputStream;
import java.io.BufferedOutputStream;
import java.io.ByteArrayInputStream;
import java.io.EOFException;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.net.InetAddress;
import java.net.InetSocketAddress;
import java.net.ServerSocket;
import java.net.Socket;
import java.net.SocketTimeoutException;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.TreeSet;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.concurrent.RejectedExecutionException;
import javax.net.ssl.SSLSocket;

/**
 * An RMP server: one thread per connection, and a pool for slow handlers.
 *
 * <pre>{@code
 * Server s = new Server(new ServerOptions().service("HELLO").listen("127.0.0.1:7768"));
 * s.topic("hello", req -> {
 *     Checks checks = req.checks();
 *     if (req.content() == null) checks.warn("empty", "no name given");
 *     Reply stop = checks.finish();
 *     return stop != null ? stop : "hello, " + req.content();
 * });
 * s.start();
 * }</pre>
 */
public final class Server implements AutoCloseable {
    /** Topics every server answers itself. */
    public static final List<String> BUILTIN_TOPICS = List.of("info", "ping");

    private final ServerOptions opts;
    private final Map<String, Handler> topics = new LinkedHashMap<>();
    private final Set<String> slow = new TreeSet<>();
    private final List<ServerSocket> listeners = new ArrayList<>();
    private final Set<Conn> conns = ConcurrentHashMap.newKeySet();
    private ExecutorService pool;
    private volatile boolean stopping;
    private String info = "{}";

    public Server(ServerOptions opts) {
        this.opts = opts;
    }

    /** Answer {@code name} with {@code handler}, on the connection's thread. */
    public Server topic(String name, Handler handler) {
        return add(name, handler, false);
    }

    /** Answer {@code name} on a worker thread, so a slow handler can't hold
     * up the client's other requests. */
    public Server slowTopic(String name, Handler handler) {
        return add(name, handler, true);
    }

    /** Answer the {@code status} topic with what {@code handler} returns. */
    public Server status(StatusHandler handler) {
        return add(ServiceStatus.TOPIC, statusTopic(handler), false);
    }

    /** {@link #status} on a worker thread, for a handler that may take a
     * while. */
    public Server slowStatus(StatusHandler handler) {
        return add(ServiceStatus.TOPIC, statusTopic(handler), true);
    }

    private static Handler statusTopic(StatusHandler handler) {
        return req -> {
            ServiceStatus st = handler.status();
            if (st == null) throw new IllegalStateException("the status handler returned null");
            return st.toJson();
        };
    }

    private Server add(String name, Handler h, boolean isSlow) {
        if (!Wire.validTopic(name)) throw new IllegalArgumentException("'" + name + "' is not a valid topic name (letters, digits, and _)");
        if (BUILTIN_TOPICS.contains(name)) throw new IllegalArgumentException("'" + name + "' is a built-in topic");
        if (topics.containsKey(name)) throw new IllegalArgumentException("topic '" + name + "' is already defined");
        topics.put(name, h);
        if (isSlow) slow.add(name);
        return this;
    }

    /** Listen and serve, on background threads. */
    public Server start() throws IOException {
        if (!slow.isEmpty()) {
            pool = Executors.newFixedThreadPool(Math.max(1, opts.workers), r -> {
                Thread t = new Thread(r, "rmp-worker");
                t.setDaemon(true);
                return t;
            });
        }
        Map<String, Object> i = new LinkedHashMap<>();
        i.put("service", opts.service);
        i.put("server", opts.server);
        i.put("max_message", opts.maxMessage);
        i.put("max_inflight", opts.maxInflight);
        Set<String> all = new TreeSet<>(topics.keySet());
        all.addAll(BUILTIN_TOPICS);
        i.put("topics", new ArrayList<>(all));
        info = Json.write(i);
        for (String a : opts.listen) {
            int c = a.lastIndexOf(':');
            String host = a.substring(0, c).replaceAll("^\\[|\\]$", "");
            int port = Integer.parseInt(a.substring(c + 1));
            ServerSocket ss = new ServerSocket();
            try {
                ss.bind(new InetSocketAddress(InetAddress.getByName(host), port), 128);
            } catch (IOException e) {
                ss.close();
                close();
                throw new IOException(a + ": " + e.getMessage(), e);
            }
            listeners.add(ss);
            Thread t = new Thread(() -> acceptLoop(ss), "rmp-accept-" + a);
            t.setDaemon(true);
            t.start();
        }
        return this;
    }

    /** The port of listen address {@code index} (useful with port 0). */
    public int port(int index) {
        return listeners.get(index).getLocalPort();
    }

    /** Stop: clients get an abort (shutdown), and connections close. */
    @Override
    public void close() {
        stopping = true;
        for (ServerSocket s : listeners) {
            try {
                s.close();
            } catch (IOException ignored) {
                // Closing anyway.
            }
        }
        String what = opts.service.isEmpty() ? "the service is stopping" : opts.service + " is stopping";
        for (Conn c : conns) {
            c.abort("shutdown", what, Wire.CLOSE_GOING_AWAY);
            c.closeSocket();
        }
        if (pool != null) pool.shutdownNow();
    }

    private void acceptLoop(ServerSocket ss) {
        while (!stopping) {
            Socket s;
            try {
                s = ss.accept();
            } catch (IOException e) {
                return;
            }
            Thread t = new Thread(() -> serve(s), "rmp-conn");
            t.setDaemon(true);
            t.start();
        }
    }

    private static boolean loopback(Socket s) {
        return s.getInetAddress() != null && s.getInetAddress().isLoopbackAddress();
    }

    private void serve(Socket raw) {
        Socket sock = raw;
        InputStream in;
        try {
            raw.setTcpNoDelay(true);
            raw.setSoTimeout((int) opts.handshakeTimeout.toMillis());
            InputStream rin = raw.getInputStream();
            int first = rin.read();
            if (first < 0) {
                raw.close();
                return;
            }
            if (first == 0x16) {
                if (opts.tls == null) {
                    raw.close(); // A TLS client: say so by closing.
                    return;
                }
                SSLSocket s = (SSLSocket) opts.tls.getSocketFactory().createSocket(raw, new ByteArrayInputStream(new byte[] {(byte) first}), true);
                s.setUseClientMode(false);
                sock = s;
                s.startHandshake();
                in = new BufferedInputStream(s.getInputStream());
            } else if (opts.tls != null && !loopback(raw)) {
                raw.close(); // Plain is only for clients on this machine.
                return;
            } else {
                in = new BufferedInputStream(new java.io.SequenceInputStream(new ByteArrayInputStream(new byte[] {(byte) first}), rin));
            }
        } catch (IOException e) {
            closeQuietly(raw);
            return;
        }
        Conn c;
        try {
            c = new Conn(sock, in, new BufferedOutputStream(sock.getOutputStream()));
        } catch (IOException e) {
            closeQuietly(sock);
            return;
        }
        conns.add(c);
        try {
            run(c);
            if (c.closing) drain(c);
        } catch (IOException e) {
            // The connection ended.
        } finally {
            conns.remove(c);
            c.closeSocket();
        }
    }

    private static void closeQuietly(Socket s) {
        try {
            s.close();
        } catch (IOException ignored) {
            // Already closing.
        }
    }

    /** After a close frame, read until the client closes (at most 2 s), so
     * input it was still sending doesn't reset the connection before it
     * reads the close. */
    private static void drain(Conn c) {
        long end = System.nanoTime() + 2_000_000_000L;
        byte[] buf = new byte[65536];
        try {
            while (System.nanoTime() < end) {
                c.sock.setSoTimeout((int) Math.max(1, (end - System.nanoTime()) / 1_000_000));
                if (c.in.read(buf) < 0) return;
            }
        } catch (IOException ignored) {
            // Done either way.
        }
    }

    private void run(Conn c) throws IOException {
        String head;
        try {
            head = Wire.readHead(c.in);
        } catch (EOFException | SocketTimeoutException e) {
            return;
        } catch (IOException e) {
            c.raw(("HTTP/1.1 431 Request Header Fields Too Large\r\nConnection: close\r\n\r\n").getBytes(StandardCharsets.US_ASCII));
            return;
        }
        Object[] accepted = Wire.accept(head);
        byte[] resp = (byte[]) accepted[1];
        if (!(Boolean) accepted[0]) {
            c.raw(resp);
            return;
        }
        long deadline = 0;
        if (!opts.secrets.isEmpty()) {
            c.pending = Wire.nonce();
            byte[] ch = Wire.text(Wire.challenge(c.pending), false);
            byte[] both = new byte[resp.length + ch.length];
            System.arraycopy(resp, 0, both, 0, resp.length);
            System.arraycopy(ch, 0, both, resp.length, ch.length);
            c.raw(both);
            deadline = System.nanoTime() + opts.handshakeTimeout.toNanos();
        } else {
            c.raw(resp);
        }
        boolean pinged = false;
        while (!c.closing && !stopping) {
            if (c.pending != null) {
                long left = (deadline - System.nanoTime()) / 1_000_000;
                if (left <= 0) {
                    c.close(Wire.CLOSE_HANDSHAKE_TIMEOUT, "no response to the challenge");
                    return;
                }
                c.sock.setSoTimeout((int) left);
            } else {
                c.sock.setSoTimeout((int) opts.ping.toMillis());
            }
            Wire.Frame f;
            try {
                f = Wire.read(c.in, true, opts.maxMessage, c.sock);
            } catch (SocketTimeoutException e) {
                if (c.pending == null && !opts.ping.isZero() && !pinged) {
                    c.frame(Wire.encode(Wire.OP_PING, new byte[0], false));
                    pinged = true;
                }
                continue;
            } catch (Wire.FrameException e) {
                if (e.close == Wire.CLOSE_TOO_BIG) c.abort("too_large", "message of " + e.size + " bytes exceeds " + opts.maxMessage, e.close);
                else c.close(e.close, e.getMessage());
                return;
            } catch (EOFException e) {
                return;
            }
            pinged = false;
            switch (f.op) {
                case Wire.OP_TEXT:
                    message(c, f.text());
                    break;
                case Wire.OP_PING:
                    c.frame(Wire.encode(Wire.OP_PONG, f.payload, false));
                    break;
                case Wire.OP_CLOSE:
                    int code = Wire.closeCode(f.payload);
                    c.close(code == 0 ? Wire.CLOSE_NORMAL : code, "");
                    return;
                case Wire.OP_BINARY:
                    c.close(Wire.CLOSE_UNSUPPORTED, "RMP uses text frames only");
                    return;
                default:
                    break;
            }
        }
    }

    private void message(Conn c, String text) {
        Object parsed;
        try {
            parsed = Json.parse(text);
        } catch (Json.ParseException e) {
            c.abort("invalid_json", e.getMessage(), Wire.CLOSE_INVALID_DATA);
            return;
        }
        Object type = parsed instanceof Map ? ((Map<?, ?>) parsed).get("type") : null;
        Map<String, Object> m = parsed instanceof Map ? Json.object(parsed) : Map.of();
        if ("response".equals(type)) {
            if (c.pending == null) return;
            Object p = m.get("proof");
            String name = p instanceof String ? Wire.verify(opts.secrets, c.pending, (String) p) : null;
            if (name == null) {
                c.abort("auth_invalid", "no secret matches the response", Wire.CLOSE_AUTH_FAILED);
                return;
            }
            c.pending = null;
            c.secret = name;
        } else if ("request".equals(type)) {
            if (c.pending != null) {
                c.abort("auth_required", "this service requires a secret", Wire.CLOSE_AUTH_FAILED);
                return;
            }
            request(c, m);
        } else {
            c.abort("unknown_type", type instanceof String ? "unknown message type '" + type + "'" : "a message without a string type", Wire.CLOSE_POLICY);
        }
    }

    private void request(Conn c, Map<String, Object> m) {
        Object topic = m.get("topic");
        Object id = m.get("id");
        Object ignore = m.getOrDefault("ignore", List.of());
        String rid = id instanceof String ? (String) id : null;
        String rtopic = topic instanceof String ? (String) topic : null;
        String bad = null;
        if (topic == null) bad = "'topic' is missing";
        else if (rtopic == null) bad = "'topic' must be a string";
        else if (id != null && rid == null) bad = "'id' must be a string";
        else if (!(ignore instanceof List) || !((List<?>) ignore).stream().allMatch(x -> x instanceof String)) bad = "'ignore' must be a list of strings";
        if (bad != null) {
            c.text(Wire.replyIssues(rtopic, rid, List.of(Issue.error("invalid_message", bad))));
            return;
        }
        if ("ping".equals(rtopic)) {
            c.text(Wire.replyOk(rtopic, rid, null));
            return;
        }
        if ("info".equals(rtopic)) {
            c.text(Wire.replyOk(rtopic, rid, info));
            return;
        }
        Handler h = topics.get(rtopic);
        if (h == null) {
            c.text(Wire.replyIssues(rtopic, rid, List.of(Issue.error("unknown_topic", "no topic '" + rtopic + "'"))));
            return;
        }
        List<String> ig = new ArrayList<>();
        for (Object o : (List<?>) ignore) ig.add((String) o);
        Request req = new Request(rtopic, rid, m.containsKey("content") ? Json.write(m.get("content")) : null, ig, c.secret, c.sock.getRemoteSocketAddress());
        if (!slow.contains(rtopic)) {
            reply(c, req, h);
            return;
        }
        synchronized (c) {
            if (c.inflight >= opts.maxInflight) {
                c.text(Wire.replyIssues(rtopic, rid, List.of(Issue.error("busy", opts.maxInflight + " requests already waiting"))));
                return;
            }
            c.inflight++;
        }
        try {
            pool.execute(() -> {
                try {
                    reply(c, req, h);
                } finally {
                    synchronized (c) {
                        c.inflight--;
                    }
                }
            });
        } catch (RejectedExecutionException e) {
            synchronized (c) {
                c.inflight--;
            }
        }
    }

    private static void reply(Conn c, Request req, Handler h) {
        Reply r;
        try {
            Object out = h.handle(req);
            r = out instanceof Reply ? (Reply) out : out == null ? Reply.ok() : Reply.ok(out);
        } catch (Exception e) {
            String why = e.getMessage() != null ? e.getMessage() : "the '" + req.topic() + "' handler failed";
            r = Reply.error("handler_failed", why);
        }
        c.text(r.isOk() ? Wire.replyOk(req.topic(), req.id(), r.contentJson()) : Wire.replyIssues(req.topic(), req.id(), r.error()));
    }

    private static final class Conn {
        final Socket sock;
        final InputStream in;
        final OutputStream out;
        volatile boolean closing;
        volatile String pending;
        volatile String secret;
        int inflight;

        Conn(Socket sock, InputStream in, OutputStream out) {
            this.sock = sock;
            this.in = in;
            this.out = out;
        }

        synchronized void raw(byte[] data) {
            if (closing) return;
            try {
                Wire.write(out, data);
            } catch (IOException e) {
                closing = true;
            }
        }

        void frame(byte[] f) {
            raw(f);
        }

        void text(String s) {
            raw(Wire.text(s, false));
        }

        synchronized void close(int code, String reason) {
            raw(Wire.encode(Wire.OP_CLOSE, Wire.closePayload(code, reason), false));
            closing = true;
        }

        synchronized void abort(String code, String message, int closeCode) {
            text(Wire.abort(code, message));
            close(closeCode, message);
        }

        void closeSocket() {
            closeQuietly(sock);
        }
    }
}
