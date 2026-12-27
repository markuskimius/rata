package io.github.markuskimius.rata.rmp;

/** Answers a topic. Return a {@link Reply}, a value {@link Json#write}
 * takes (as ok content), or null (ok with no content). An exception becomes
 * a {@code handler_failed} reply. Handlers may run on several threads at
 * once. */
@FunctionalInterface
public interface Handler {
    Object handle(Request request) throws Exception;
}
