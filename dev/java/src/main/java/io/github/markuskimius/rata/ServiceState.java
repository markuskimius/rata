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
 * @param running whether a process matches it
 * @param pids the processes that match it
 * @param uptime how long the first has been running (empty when stopped)
 * @param log its newest log file, if it has one
 */
public record ServiceState(String name, boolean running, List<Long> pids, Optional<Duration> uptime, Optional<Path> log) {
    public ServiceState {
        pids = List.copyOf(pids);
    }

    /** {@code running} or {@code stopped}. */
    public String state() {
        return running ? "running" : "stopped";
    }
}
