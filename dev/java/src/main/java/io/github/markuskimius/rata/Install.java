package io.github.markuskimius.rata;

import io.github.markuskimius.rata.internal.Handle;
import io.github.markuskimius.rata.internal.Native;
import java.nio.file.Path;
import java.nio.file.Paths;
import java.time.Duration;
import java.util.ArrayList;
import java.util.Collection;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Optional;
import java.util.OptionalInt;
import java.util.OptionalLong;

/**
 * A rata install: its root folder and its service configuration
 * ({@code work/cfg/service.toml}), read when it is opened and by
 * {@link #reload}; its services, starting and stopping them, and the
 * monitor's and the scheduler's documents and jobs, with the same code as
 * rata's own commands.
 *
 * <pre>{@code
 * try (Install inst = Install.open()) {          // the install in $RATA
 *     for (ServiceState st : inst.status()) {
 *         System.out.println(st.name() + " " + st.state());
 *     }
 * }
 * }</pre>
 *
 * <p>Every call runs on the calling thread, and may wait: scanning the
 * processes, starting and stopping services (holding the install's lock),
 * asking services for their status, waiting for a job. An install may be
 * shared between threads. {@link #close} releases its native state (so does
 * the garbage collector, once the install is unreachable). Failures are
 * {@link RataException}s.
 */
public final class Install implements AutoCloseable {
    /** The names {@link #path} takes. */
    public static final List<String> PATH_NAMES = List.of("root", "core", "coreCfg", "work", "cfg", "log", "run", "monitor",
            "cron", "cronState", "cronLog", "cronRun", "serviceToml", "monitorToml", "archiveToml", "cronToml", "private",
            "public");
    /** The levels, best first. */
    public static final List<String> LEVELS = List.of("ok", "warn", "error");

    private final Handle handle;

    private Install(long id) {
        this.handle = new Handle(id, this, null);
    }

    /** Open the install that {@code $RATA} names. Throws
     * {@link RataException}: {@code rata_not_set}, {@code rata_invalid},
     * {@code config_not_found}, {@code config_invalid} (with its source,
     * line, and column), or {@code config_read}. */
    public static Install open() {
        return new Install(Native.installOpen(null));
    }

    /** Open the install at {@code root} (an absolute path); throws as
     * {@link #open()} does. */
    public static Install open(Path root) {
        return new Install(Native.installOpen(root.toString()));
    }

    private long id() {
        if (handle.isClosed()) throw new RataException("closed", "the install was closed");
        return handle.id();
    }

    /** Read the service configuration again, as after {@code rata install}.
     * On failure the install keeps what it had. */
    public void reload() {
        Native.installReload(id());
    }

    /** The root folder. */
    public Path root() {
        return Paths.get(Native.installRoot(id()));
    }

    /** A folder or file of the install (it may not exist yet): {@code log}
     * is {@code work/log}, {@code serviceToml} is
     * {@code work/cfg/service.toml}, and so on ({@link #PATH_NAMES}). Throws
     * {@code invalid_argument} for another name. */
    public Path path(String name) {
        String p = PATH_NAMES.contains(name) ? Native.installPath(id(), snake(name)) : null;
        if (p == null) throw new RataException("invalid_argument", "no path '" + name + "' (one of: " + String.join(", ", PATH_NAMES) + ")");
        return Paths.get(p);
    }

    private static String snake(String camel) {
        return camel.replaceAll("([A-Z])", "_$1").toLowerCase(java.util.Locale.ROOT);
    }

    /** The services rata runs, in the configuration's order. */
    public List<Service> services() {
        List<Service> out = new ArrayList<>();
        for (Object o : list(Native.installServices(id()))) out.add(service(o));
        return out;
    }

    /** The service {@code name}: an exact match, or else the only one
     * matching ignoring case. Throws {@code unknown_service},
     * {@code ambiguous_service}, or {@code remote_service}. */
    public Service service(String name) {
        return service(Json.parse(Native.installService(id(), name)));
    }

    /** The remote services, in the configuration's order. */
    public List<Remote> remotes() {
        List<Remote> out = new ArrayList<>();
        for (Object o : list(Native.installRemotes(id()))) out.add(remote(o));
        return out;
    }

    /** The remote service {@code name} (matched as {@link #service} matches). */
    public Optional<Remote> remote(String name) {
        String r = Native.installRemote(id(), name);
        return r == null ? Optional.empty() : Optional.of(remote(Json.parse(r)));
    }

    /** Which services are running (those named, or all), from the running
     * processes, as {@code rata status} shows them. */
    public List<ServiceState> status(String... names) {
        return status(List.of(names));
    }

    /** {@link #status(String...)} for a collection of names. */
    public List<ServiceState> status(Collection<String> names) {
        List<ServiceState> out = new ArrayList<>();
        for (Object o : list(Native.installStatus(id(), array(names)))) {
            Map<String, Object> m = Json.object(o);
            Object uptime = m.get("uptime");
            out.add(new ServiceState((String) m.get("name"), Boolean.TRUE.equals(m.get("running")), longs(m.get("pids")),
                    uptime instanceof Number n ? Optional.of(Duration.ofSeconds(n.longValue())) : Optional.empty(),
                    path(m.get("log"))));
        }
        return out;
    }

    /** The document {@code rata status --json} prints: each service's
     * state, processes, and log, and what each running service with a port
     * answered on RMP's {@code status} topic (waiting at most 3 seconds). */
    public Map<String, Object> statusDocument(String... names) {
        return Json.object(Json.parse(statusDocumentJson(names)));
    }

    /** {@link #statusDocument} as JSON text. */
    public String statusDocumentJson(String... names) {
        return Native.installStatusDocument(id(), names);
    }

    /** Start the services named, or every service except those that set
     * {@code explicit_start}, as {@code rata start} does, holding the
     * install's lock (waiting for it as the commands do). Throws only when
     * it did nothing (an unknown name, {@code lock_busy}); a service that
     * fails to start is in the report. */
    public Report start(String... names) {
        return act("start", List.of(names), false, null);
    }

    /** {@link #start(String...)}; with {@code all}, also the services that
     * set {@code explicit_start} when none is named ({@code --all}). */
    public Report start(Collection<String> names, boolean all) {
        return act("start", names, all, null);
    }

    /** Stop the services named, or every service except those that set
     * {@code explicit_stop}, in reverse order, as {@code rata stop} does:
     * gracefully, then by force after each service's {@code stop_timeout}. */
    public Report stop(String... names) {
        return act("stop", List.of(names), false, null);
    }

    /** {@link #stop(String...)}, with {@code --all}, and by force after
     * {@code timeout} (null: each service's {@code stop_timeout}). */
    public Report stop(Collection<String> names, boolean all, Duration timeout) {
        return act("stop", names, all, timeout);
    }

    /** Stop the services, then start the ones that stopped, as
     * {@code rata restart} does. */
    public Report restart(String... names) {
        return act("restart", List.of(names), false, null);
    }

    /** {@link #restart(String...)}, with {@code --all} and a stop timeout. */
    public Report restart(Collection<String> names, boolean all, Duration timeout) {
        return act("restart", names, all, timeout);
    }

    private Report act(String action, Collection<String> names, boolean all, Duration timeout) {
        double secs = timeout == null ? -1 : timeout.toNanos() / 1e9;
        List<ReportEntry> entries = new ArrayList<>();
        for (Object o : list(Native.installAct(id(), action, array(names), all, secs))) {
            Map<String, Object> m = Json.object(o);
            entries.add(new ReportEntry((String) m.get("action"), (String) m.get("name"), (String) m.get("outcome"),
                    (String) m.get("message"), longs(m.get("pids")), path(m.get("log"))));
        }
        return new Report(entries);
    }

    /** The document {@code rata mon --json} prints (and RATA_MONITOR serves
     * on its {@code status} topic): the system's level and summary, the
     * checks, the newest sample, the services (only those named, if any),
     * and the jobs. It reads the monitor's files, so it works when the
     * monitor is stopped (the level then says so). */
    public Map<String, Object> monDocument(String... names) {
        return Json.object(Json.parse(monDocumentJson(names)));
    }

    /** {@link #monDocument} as JSON text. */
    public String monDocumentJson(String... names) {
        return Native.installMonDocument(id(), names);
    }

    /** The system's level, as {@code rata mon} shows it: {@code ok},
     * {@code warn}, or {@code error} (the worst of the monitor's checks, or
     * {@code error} when its data is missing or out of date). */
    public String monLevel() {
        Object level = monDocument().get("level");
        return "ok".equals(level) || "warn".equals(level) ? (String) level : "error";
    }

    /** The document {@code rata job --json} prints (and RATA_CRON serves on
     * its {@code status} topic): the jobs' level and summary, and each job
     * (only those named, if any). Throws {@code unknown_job} or
     * {@code ambiguous_job}. */
    public Map<String, Object> jobDocument(String... names) {
        return Json.object(Json.parse(jobDocumentJson(names)));
    }

    /** {@link #jobDocument} as JSON text. */
    public String jobDocumentJson(String... names) {
        return Native.installJobDocument(id(), names);
    }

    /** Start a run of the job {@code name}, as {@code rata job start} does,
     * and return once it has started. */
    public void jobStart(String name) {
        Native.installJobStart(id(), name, false);
    }

    /** Start a run of the job, as {@code rata job start} does, through a
     * runner (the {@code rata-cron} program, next to {@code java} or on
     * {@code PATH}). With {@code wait}, return its exit code (128 + n for a
     * signal) when it ends; else empty, once it has started. Throws
     * {@code unknown_job}, {@code ambiguous_job}, {@code job_running},
     * {@code job_failed}, or {@code job_lost}. */
    public OptionalLong jobStart(String name, boolean wait) {
        long code = Native.installJobStart(id(), name, wait);
        return wait ? OptionalLong.of(code) : OptionalLong.empty();
    }

    /** Stop the job's run, if one is going, as {@code rata job stop} does,
     * and wait until its end is recorded: whether it stopped one. */
    public boolean jobStop(String name) {
        return Native.installJobStop(id(), name);
    }

    /** Release the native state; later calls throw {@code closed}. */
    @Override
    public void close() {
        handle.close();
    }

    @Override
    public String toString() {
        return handle.isClosed() ? "Install(closed)" : "Install(" + root() + ")";
    }

    // ---------------------------------------------------------------- JSON to values

    private static List<?> list(String json) {
        return (List<?>) Json.parse(json);
    }

    private static String[] array(Collection<String> names) {
        return names.toArray(new String[0]);
    }

    private static Optional<String> text(Object o) {
        return o instanceof String s ? Optional.of(s) : Optional.empty();
    }

    private static Optional<Path> path(Object o) {
        return o instanceof String s ? Optional.of(Paths.get(s)) : Optional.empty();
    }

    private static List<Long> longs(Object o) {
        List<Long> out = new ArrayList<>();
        if (o instanceof List<?> l) for (Object x : l) out.add(((Number) x).longValue());
        return out;
    }

    private static Service service(Object o) {
        Map<String, Object> m = Json.object(o);
        List<String> start = new ArrayList<>();
        if (m.get("start") instanceof List<?> l) for (Object a : l) start.add((String) a);
        Object port = m.get("port");
        return new Service((String) m.get("name"), text(m.get("description")), start,
                port instanceof Number n ? OptionalInt.of(n.intValue()) : OptionalInt.empty(),
                Boolean.TRUE.equals(m.get("explicitStart")), Boolean.TRUE.equals(m.get("explicitStop")));
    }

    private static Remote remote(Object o) {
        Map<String, Object> m = new LinkedHashMap<>(Json.object(o));
        return new Remote((String) m.get("name"), text(m.get("description")), (String) m.get("host"),
                ((Number) m.get("port")).intValue());
    }
}
