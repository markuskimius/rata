package io.github.markuskimius.rata;

import java.nio.file.Path;
import java.time.Duration;
import java.util.List;
import java.util.Optional;

/**
 * Whether a service is running, from the running processes, as
 * {@code rata status} shows it.
 *
 * @param name the service's name
 * @param state {@code running} (a process matches it), {@code stopped},
 *     {@code held} (not running because the node's role keeps it stopped:
 *     its {@code run_in} leaves the role out; not an error), or
 *     {@code crashed} (not running, and rata started it and didn't stop it)
 * @param pids the processes that match it
 * @param uptime how long the first has been running (empty when not running)
 * @param log its newest log file, if it has one
 */
public record ServiceState(String name, String state, List<Long> pids, Optional<Duration> uptime, Optional<Path> log) {
    /** The states, as {@link #state} gives them. */
    public static final List<String> STATES = List.of("running", "stopped", "held", "crashed");

    public ServiceState {
        if (!STATES.contains(state)) throw new IllegalArgumentException("no state '" + state + "' (one of: " + String.join(", ", STATES) + ")");
        pids = List.copyOf(pids);
    }

    /** A service that is {@code running} or {@code stopped}. */
    public ServiceState(String name, boolean running, List<Long> pids, Optional<Duration> uptime, Optional<Path> log) {
        this(name, running ? "running" : "stopped", pids, uptime, log);
    }

    /** Whether a process matches it. */
    public boolean running() {
        return state.equals("running");
    }

    /** Whether this is as it should be: running, or held by the node's role. */
    public boolean ok() {
        return state.equals("running") || state.equals("held");
    }
}
