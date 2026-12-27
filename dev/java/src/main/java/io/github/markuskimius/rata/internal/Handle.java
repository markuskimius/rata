package io.github.markuskimius.rata.internal;

import java.lang.ref.Cleaner;
import java.util.function.LongConsumer;

/**
 * A native object's id, released by {@link #close}, or once the Java object
 * that owns it is unreachable. The native side keeps each object alive for
 * every call using it, so releasing while a call runs is safe. Internal.
 */
public final class Handle implements AutoCloseable {
    private static final Cleaner CLEANER = Cleaner.create();

    private final long id;
    private final Cleaner.Cleanable cleanable;
    private volatile boolean closed;

    /** Hold {@code id} for {@code owner}; {@code before}, if not null, runs
     * before the release (such as closing a connection). Neither may refer
     * to {@code owner}. */
    public Handle(long id, Object owner, LongConsumer before) {
        this.id = id;
        this.cleanable = CLEANER.register(owner, new Release(id, before));
    }

    public long id() {
        return id;
    }

    public boolean isClosed() {
        return closed;
    }

    /** Release the native object (once; later calls do nothing). */
    @Override
    public void close() {
        closed = true;
        cleanable.clean();
    }

    private static final class Release implements Runnable {
        private final long id;
        private final LongConsumer before;

        Release(long id, LongConsumer before) {
            this.id = id;
            this.before = before;
        }

        @Override
        public void run() {
            try {
                if (before != null) before.accept(id);
            } finally {
                Native.release(id);
            }
        }
    }
}
