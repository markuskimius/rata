package io.github.markuskimius.rata.rmp;

import io.github.markuskimius.rata.internal.Native;
import java.io.IOException;
import java.net.InetAddress;
import java.net.InetSocketAddress;
import java.net.SocketAddress;
import java.net.UnknownHostException;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.concurrent.RejectedExecutionException;

/**
 * An RMP server: rata's own (the Rust code, through the native library).
 * Its network thread reads every connection and writes the replies; Java
 * handlers run on Java threads: a {@link #topic} handler on the server's
 * dispatch thread, one request at a time, in the order they arrive; a
 * {@link #slowTopic} handler on a pool of {@code workers} threads, so a
 * slow one holds up nothing else. A handler that waits (on a file, a
 * database, another service) should be slow. Every request on a topic
 * counts toward {@code maxInflight} on its connection from when the
 * network thread queues it until it is answered (waiting for the dispatch
 * thread or a worker, or running); beyond that, the network thread answers
 * {@code busy} itself, so neither queue grows without bound.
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
    private final Map<String, Topic> topics = new LinkedHashMap<>();
    private final List<String> primaryOnly = new ArrayList<>();
    private volatile long id;
    private volatile boolean stopped;
    private List<String> addrs = List.of();
    private ExecutorService pool;
    private Thread dispatcher;

    private static final class Topic {
        final Handler handler;
        final boolean slow;

        Topic(Handler handler, boolean slow) {
            this.handler = handler;
            this.slow = slow;
        }
    }

    public Server(ServerOptions opts) {
        this.opts = opts;
    }

    /** Answer {@code name} with {@code handler}, on the dispatch thread.
     * Throws {@link IllegalArgumentException} for a name that isn't valid
     * (letters, digits, and _), is built in, or is already defined, and
     * {@link IllegalStateException} once the server has started. */
    public Server topic(String name, Handler handler) {
        return add(name, handler, false);
    }

    /** Answer {@code name} on a worker thread, so a slow handler can't hold
     * up other requests. */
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

    /** In a cluster, answer {@code name} (added already) only while the
     * server's node is PRIMARY: on any other node the server answers
     * {@code not_primary} itself, and the handler isn't called; a client
     * that follows the primary then connects to it. Outside a cluster (a
     * server that follows no node, such as one with options written out),
     * this changes nothing. Throws {@link IllegalArgumentException} if
     * there is no such topic, and {@link IllegalStateException} once the
     * server has started. */
    public synchronized Server primaryOnly(String name) {
        if (id != 0 || stopped) throw new IllegalStateException("the server was already started; mark topics before start()");
        if (!topics.containsKey(name)) throw new IllegalArgumentException("no topic '" + name + "' to make primary-only");
        if (!primaryOnly.contains(name)) primaryOnly.add(name);
        return this;
    }

    private static Handler statusTopic(StatusHandler handler) {
        return req -> {
            ServiceStatus st = handler.status();
            if (st == null) throw new IllegalStateException("the status handler returned null");
            return st.toJson();
        };
    }

    private synchronized Server add(String name, Handler h, boolean isSlow) {
        if (id != 0 || stopped) throw new IllegalStateException("the server was already started; add topics before start()");
        String why = Native.rmpCheckTopic(name);
        if (why != null) throw new IllegalArgumentException(why);
        if (topics.containsKey(name)) throw new IllegalArgumentException("topic '" + name + "' is already defined");
        topics.put(name, new Topic(java.util.Objects.requireNonNull(h, "handler"), isSlow));
        return this;
    }

    /** Listen and serve, on background threads, until {@link #close}.
     * Throws {@link IOException} if it can't listen (an address in use). */
    public synchronized Server start() throws IOException {
        if (id != 0 || stopped) throw new IllegalStateException("the server was already started");
        long base = opts.base == null ? 0 : opts.base.id();
        try {
            id = Native.serverStart(opts.toJson(), base, topics.keySet().toArray(new String[0]), primaryOnly.toArray(new String[0]));
        } catch (RmpException e) {
            if (e.code().equals("io_error")) throw new IOException(e.detail(), e);
            throw e;
        }
        addrs = List.of(Native.serverAddrs(id));
        if (topics.values().stream().anyMatch(t -> t.slow)) {
            pool = Executors.newFixedThreadPool(Math.max(1, opts.workers), r -> {
                Thread t = new Thread(r, "rmp-worker");
                t.setDaemon(true);
                return t;
            });
        }
        // The dispatch thread holds this server, so a running server is
        // never collected, whoever holds it.
        dispatcher = new Thread(this::dispatch, "rmp-server" + (opts.service.isEmpty() ? "" : "-" + opts.service));
        dispatcher.setDaemon(true);
        dispatcher.start();
        return this;
    }

    /** The port of listen address {@code index} (useful with port 0). */
    public int port(int index) {
        String a = addrs.get(index);
        return Integer.parseInt(a.substring(a.lastIndexOf(':') + 1));
    }

    /** The addresses listened on, such as {@code 127.0.0.1:7767} or
     * {@code [::1]:7767}, with the ports chosen for port 0. */
    public List<String> addresses() {
        return addrs;
    }

    /** Stop: clients get an abort ({@code shutdown}), and connections
     * close. A handler still running can't reply. */
    @Override
    public void close() {
        long sid;
        synchronized (this) {
            if (stopped) return;
            stopped = true;
            sid = id;
        }
        if (sid == 0) return;
        Native.serverStop(sid);
        if (pool != null) pool.shutdownNow();
        if (dispatcher != null && dispatcher != Thread.currentThread()) {
            try {
                dispatcher.join(5000);
            } catch (InterruptedException e) {
                Thread.currentThread().interrupt();
            }
        }
        Native.release(sid);
    }

    private void dispatch() {
        long sid = id;
        for (;;) {
            String[] r = Native.serverNext(sid);
            if (r == null) return;
            long token = Long.parseLong(r[0]);
            long connection = Long.parseLong(r[1]);
            List<String> ignore = Arrays.asList(r).subList(7, r.length);
            Request req = new Request(r[2], r[3], r[4], ignore, r[5], peer(r[6]), connection);
            Topic t = topics.get(req.topic());
            if (t == null) {
                respond(sid, token, Reply.error("unknown_topic", "no topic '" + req.topic() + "'"));
            } else if (!t.slow) {
                respond(sid, token, run(req, t.handler));
            } else {
                slow(sid, token, req, t.handler);
            }
        }
    }

    /** On a worker. The network thread counts it toward maxInflight until
     * it is answered, so the pool's queue holds at most maxInflight per
     * connection. */
    private void slow(long sid, long token, Request req, Handler h) {
        try {
            pool.execute(() -> respond(sid, token, run(req, h)));
        } catch (RejectedExecutionException e) {
            // Stopping: the server drops the request.
        }
    }

    private static Reply run(Request req, Handler h) {
        try {
            Object out = h.handle(req);
            return out instanceof Reply ? (Reply) out : out == null ? Reply.ok() : Reply.ok(out);
        } catch (Throwable e) { // anything: the dispatch thread must go on
            String why = e.getMessage() != null ? e.getMessage() : "the '" + req.topic() + "' handler failed";
            return Reply.error("handler_failed", why);
        }
    }

    private static void respond(long sid, long token, Reply r) {
        if (r.isOk()) {
            Native.serverRespond(sid, token, r.contentJson());
        } else {
            List<Object> issues = new ArrayList<>();
            for (Issue i : r.error()) issues.add(i.toJson());
            Native.serverRespondIssues(sid, token, Json.write(issues));
        }
    }

    /** "127.0.0.1:51234" or "[::1]:51234" as an address (no name lookup). */
    private static SocketAddress peer(String text) {
        int c = text.lastIndexOf(':');
        String host = text.substring(0, c).replaceAll("^\\[|\\]$", "");
        try {
            return new InetSocketAddress(InetAddress.getByName(host), Integer.parseInt(text.substring(c + 1)));
        } catch (UnknownHostException | NumberFormatException e) {
            return InetSocketAddress.createUnresolved(text, 0);
        }
    }
}
