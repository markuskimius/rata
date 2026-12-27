package io.github.markuskimius.rata.rmp;

import java.util.ArrayList;
import java.util.List;

/** Warnings and errors found while checking a request. Check everything
 * first, then call {@link #finish}, and act only if it returns null. */
public final class Checks {
    private final List<String> ignore;
    private final List<Issue> issues = new ArrayList<>();

    Checks(List<String> ignore) {
        this.ignore = ignore;
    }

    public Checks warn(String code, String message) {
        issues.add(Issue.warn(code, message));
        return this;
    }

    /** A warning with a {@code detail}: any value {@link Json#write} takes. */
    public Checks warn(String code, String message, Object detail) {
        issues.add(Issue.warn(code, message, detail));
        return this;
    }

    public Checks error(String code, String message) {
        issues.add(Issue.error(code, message));
        return this;
    }

    /** An error with a {@code detail}: any value {@link Json#write} takes. */
    public Checks error(String code, String message, Object detail) {
        issues.add(Issue.error(code, message, detail));
        return this;
    }

    public Checks add(Issue issue) {
        issues.add(issue);
        return this;
    }

    public List<Issue> issues() {
        return List.copyOf(issues);
    }

    /** null if the request may go ahead, else the reply to return: the
     * errors, and the warnings the client didn't ignore. */
    public Reply finish() {
        List<Issue> left = new ArrayList<>();
        for (Issue i : issues) if (i.isError() || !ignore.contains(i.code())) left.add(i);
        return left.isEmpty() ? null : Reply.issues(left);
    }
}
