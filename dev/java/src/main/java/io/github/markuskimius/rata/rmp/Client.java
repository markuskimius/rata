package io.github.markuskimius.rata.rmp;

import io.github.markuskimius.rata.internal.Handle;
import io.github.markuskimius.rata.internal.Native;
import java.util.ArrayList;
import java.util.List;
import java.util.Map;
import java.util.Optional;
import java.util.concurrent.CompletableFuture;
import java.util.concurrent.CompletionException;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.TimeoutException;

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
 *
 * <p>It is rata's own client (the Rust code, through the native library):
 * its I/O thread hands each reply to the request it answers. A blocking
 * {@link #request} waits on the calling thread; {@link #requestAsync}'s
 * futures are completed on a thread of the client's own, started by the
 * first one. Once the connection breaks (anything but a {@code timeout}),
 * every later call fails with the same {@link RmpException}. A client
 * that follows the primary in a cluster ({@link ClientOptions#reconnectTimeout})
 * connects again instead: requests in flight fail, and new ones wait for
 * the new primary.
 */
public final class Client implements AutoCloseable {
    private final Handle handle;
    private final ClientOptions opts;
    private final Events events;

    private Client(long id, ClientOptions opts) {
        this.handle = new Handle(id, this, Native::clientClose);
        this.opts = opts;
        this.events = new Events(id);
    }

    /** Connect, upgrade, and answer the challenge if the service sends one. */
    public static Client connect(ClientOptions opts) {
        return new Client(Native.clientConnect(opts.toJson()), opts);
    }

    /** Connect to a service by name, with its settings from the rata
     * install in {@code $RATA}. */
    public static Client connectService(String name) {
        return connect(ClientOptions.forService(name));
    }

    /** Connect to a service by name, with its settings from the rata
     * install {@code rata} (null means {@code $RATA}). */
    public static Client connectService(String name, String rata) {
        return connect(ClientOptions.forService(name, rata));
    }

    private long id() {
        if (handle.isClosed()) throw new RmpException("closed", "the connection is closed");
        return handle.id();
    }

    /** Whether the service sent a challenge. */
    public boolean challenged() {
        return Native.clientChallenged(id());
    }

    /** In a cluster, the node of the server connected to (as of the
     * connection's upgrade; a client that follows the primary moves to
     * the new one); empty if the server isn't in a cluster. */
    public Optional<NodeInfo> node() {
        String n = Native.clientNode(id());
        if (n == null) return Optional.empty();
        Map<String, Object> m = Json.object(Json.parse(n));
        return Optional.of(new NodeInfo((String) m.get("cluster"), (String) m.get("node"), (String) m.get("state"),
                ((Number) m.get("epoch")).longValue(),
                m.get("primary") instanceof String p ? Optional.of(p) : Optional.empty()));
    }

    /** Whether the client follows the primary, connecting again as needed
     * ({@link ClientOptions#reconnectTimeout}). */
    public boolean follows() {
        return Native.clientFollows(id());
    }

    static String contentJson(Object content) {
        if (content == null) return null;
        try {
            return Json.write(content);
        } catch (IllegalArgumentException e) {
            throw new RmpException("invalid_content", "the content isn't JSON: " + e.getMessage());
        }
    }

    private static String[] array(List<String> ignore) {
        return ignore == null ? new String[0] : ignore.toArray(new String[0]);
    }

    /** A reply from the native library's {status, topic, id, content, error}. */
    static Reply reply(String[] r, int at) {
        List<Issue> issues = new ArrayList<>();
        String error = r[at + 4];
        if (error != null) for (Object i : (List<?>) Json.parse(error)) issues.add(Issue.fromJson(i));
        return new Reply(r[at], r[at + 1], r[at + 2], r[at + 3], issues);
    }

    /** Send a request without waiting for its reply (see {@link #recv}).
     * Content may be null (none) or anything {@link Json#write} takes. */
    public void send(String topic, String id, Object content, List<String> ignore) {
        Native.clientSend(id(), topic, id, contentJson(content), array(ignore));
    }

    /** The next reply no {@link #request} is waiting for, in arrival order,
     * waiting up to the request timeout. */
    public Reply recv() {
        return reply(Native.clientRecv(id()), 0);
    }

    /** Send a request with a generated id; its reply, when it arrives. The
     * future fails with an {@link RmpException} (such as {@code timeout}
     * after the request timeout) if no reply comes. */
    public CompletableFuture<Reply> requestAsync(String topic, Object content, List<String> ignore) {
        String rid;
        CompletableFuture<Reply> f = new CompletableFuture<>();
        try {
            long cid = id();
            String json = contentJson(content);
            events.start();
            // Under the lock, so the reply (which may come at once) finds the future.
            synchronized (events) {
                rid = Native.clientRequestAsync(cid, topic, json, array(ignore));
                events.byId.put(rid, f);
            }
        } catch (RmpException e) {
            return CompletableFuture.failedFuture(e);
        }
        long cid = handle.id();
        // A timeout fails the future with an RmpException ("timeout"), like
        // every other failure, not with the TimeoutException orTimeout uses.
        return f.orTimeout(opts.requestTimeout.toMillis(), TimeUnit.MILLISECONDS)
                .exceptionallyCompose(e -> {
                    Throwable c = e instanceof CompletionException && e.getCause() != null ? e.getCause() : e;
                    if (c instanceof TimeoutException) {
                        Native.clientCancel(cid, rid);
                        c = new RmpException("timeout", "timed out waiting for the reply to '" + topic + "'");
                    }
                    return CompletableFuture.failedFuture(c);
                })
                .whenComplete((r, e) -> events.byId.remove(rid));
    }

    /** Send a request with a generated id and wait for its reply, up to the
     * request timeout. */
    public Reply request(String topic, Object content, List<String> ignore) {
        return reply(Native.clientRequest(id(), topic, contentJson(content), array(ignore)), 0);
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

    /** Close the connection: waiting requests and futures fail with
     * {@code closed}, as does every later call. */
    @Override
    public void close() {
        if (!handle.isClosed()) Native.clientClose(handle.id());
        handle.close();
    }

    /** The async requests' futures, and the thread that completes them. It
     * holds no reference to its {@link Client}, so a client nobody holds is
     * closed by the garbage collector. */
    private static final class Events implements Runnable {
        private final long id;
        final Map<String, CompletableFuture<Reply>> byId = new ConcurrentHashMap<>();
        private Thread thread;

        Events(long id) {
            this.id = id;
        }

        synchronized void start() {
            if (thread != null) return;
            thread = new Thread(this, "rmp-client-events");
            thread.setDaemon(true);
            thread.start();
        }

        @Override
        public void run() {
            RmpException end = new RmpException("closed", "the connection is closed");
            for (;;) {
                String[] ev = Native.clientNextEvent(id);
                if (ev == null) break;
                if (ev[0].equals("reply")) {
                    Reply r = reply(ev, 1);
                    CompletableFuture<Reply> f;
                    synchronized (this) {
                        f = r.id() == null ? null : byId.remove(r.id());
                    }
                    if (f != null) f.complete(r);
                } else {
                    end = new RmpException(ev[1], ev[2]);
                    failAll(end);
                }
            }
            failAll(end);
        }

        private void failAll(RmpException e) {
            for (String k : List.copyOf(byId.keySet())) {
                CompletableFuture<Reply> f = byId.remove(k);
                if (f != null) f.completeExceptionally(e);
            }
        }
    }
}
