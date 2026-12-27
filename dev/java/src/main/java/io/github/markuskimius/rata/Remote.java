package io.github.markuskimius.rata;

import java.util.Optional;

/**
 * A remote service, from {@code service.toml}: one rata doesn't run, reached
 * over RMP.
 *
 * @param name its name
 * @param description its description, if it has one
 * @param host its host
 * @param port its RMP port
 */
public record Remote(String name, Optional<String> description, String host, int port) {}
