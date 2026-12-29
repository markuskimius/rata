package io.github.markuskimius.rata;

import java.nio.file.Path;
import java.util.List;
import java.util.Optional;

/**
 * What happened to one service in a start, stop, or restart.
 *
 * @param action {@code start} or {@code stop} ({@code restart} only for a
 *     service a restart skipped)
 * @param name the service's name
 * @param outcome {@code started}, {@code already_running}, {@code unmatched},
 *     {@code start_failed}, {@code stopped}, {@code not_running},
 *     {@code stop_failed}, {@code skipped}, or {@code held}
 * @param message what happened, in one line, as rata's commands say it
 * @param pids the processes (the started one first, for a start)
 * @param log a start's new log file
 */
public record ReportEntry(String action, String name, String outcome, String message, List<Long> pids, Optional<Path> log) {
    public ReportEntry {
        pids = List.copyOf(pids);
    }

    /** Whether it went as asked: not {@code unmatched}, {@code start_failed},
     * or {@code stop_failed}. */
    public boolean ok() {
        return !outcome.equals("unmatched") && !outcome.equals("start_failed") && !outcome.equals("stop_failed");
    }
}
