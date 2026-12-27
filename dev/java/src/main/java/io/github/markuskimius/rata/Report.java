package io.github.markuskimius.rata;

import java.util.Iterator;
import java.util.List;

/**
 * What a start, stop, or restart did: one entry per service and action, in
 * the order they were done (a restart's stops, then its starts), then the
 * services it skipped.
 */
public final class Report implements Iterable<ReportEntry> {
    private final List<ReportEntry> entries;

    Report(List<ReportEntry> entries) {
        this.entries = List.copyOf(entries);
    }

    public List<ReportEntry> entries() {
        return entries;
    }

    public int size() {
        return entries.size();
    }

    /** Whether no service failed to start or stop (the commands' exit 0). */
    public boolean ok() {
        return entries.stream().allMatch(ReportEntry::ok);
    }

    @Override
    public Iterator<ReportEntry> iterator() {
        return entries.iterator();
    }

    @Override
    public String toString() {
        return "Report" + entries;
    }
}
