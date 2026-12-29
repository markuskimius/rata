package io.github.markuskimius.rata;

import java.time.Duration;
import java.util.Map;

/**
 * What {@link Install#nodeWait} gives: the node's state document, and
 * whether the service that asked must acknowledge it.
 *
 * @param state the node's state document now, as {@link Install#nodeState}
 *     gives it
 * @param ack whether the service has {@code state = "ack"}: the monitor
 *     waits for its {@link Install#nodeAck} of this state (by {@code deadline})
 * @param deadline how long the monitor waits for acknowledgements (the
 *     cluster's {@code transition_timeout}; zero outside a cluster)
 */
public record NodeChange(Map<String, Object> state, boolean ack, Duration deadline) {
    public NodeChange {
        state = java.util.Collections.unmodifiableMap(new java.util.LinkedHashMap<>(state));
    }

    /** The document's {@code seq}, which counts its changes. */
    public long seq() {
        return state.get("seq") instanceof Number n ? n.longValue() : 0;
    }
}
