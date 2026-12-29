package io.github.markuskimius.rata.rmp;

import java.util.Optional;

/**
 * In a cluster, the node of the server a {@link Client} is connected to,
 * as the server said when the connection opened ({@link Client#node}).
 *
 * @param cluster the cluster's name
 * @param node the node's name, such as {@code NY1}
 * @param state its state, such as {@code PRIMARY}
 * @param epoch its epoch, which counts the cluster's failovers and starts
 * @param primary the node that is PRIMARY, as far as that node knows
 */
public record NodeInfo(String cluster, String node, String state, long epoch, Optional<String> primary) {
    /** Whether the node is PRIMARY. */
    public boolean isPrimary() {
        return state.equals("PRIMARY");
    }
}
