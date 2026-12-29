package io.github.markuskimius.rata;

/**
 * Where a service runs on a node of a cluster ({@link Install#serviceOn}).
 *
 * @param host the node's host, as {@code cluster.toml} gives it
 * @param port the service's port there
 */
public record ServiceAddress(String host, int port) {}
