package io.github.markuskimius.rata.rmp;

/** Answers the {@code status} topic. An exception, or a null status,
 * becomes a {@code handler_failed} reply. It may run on several threads at
 * once. */
@FunctionalInterface
public interface StatusHandler {
    ServiceStatus status() throws Exception;
}
