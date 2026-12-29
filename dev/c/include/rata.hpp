// rata.hpp: a C++17 wrapper over rata.h, librata's C interface to rata
// (part of rata-dev): a rata install and its services, the monitor and
// jobs, the node in a cluster, REX, the rata datetime format, and RMP, the
// rata messaging protocol.
//
//   rata::Install install = rata::Install::open();   // $RATA
//   for (const rata::ServiceState& s : install.status())
//       std::cout << s.name << " " << (s.state == rata::State::Running ? "running" : "stopped") << "\n";
//
//   rata::rmp::Client c = rata::rmp::Client::connect_service("RATA_MONITOR");
//   rata::rmp::Reply r = c.request("status");
//
// Errors throw rata::Error (rata::rmp::Error is the same class); RMP's
// try_ functions return a Result instead, for code that avoids exceptions.
// RMP handlers may run on several threads at once: they must be
// thread-safe. An exception thrown by a handler becomes a handler_failed
// reply.

#ifndef RATA_HPP
#define RATA_HPP

#include "rata.h"

#include <cstdint>
#include <functional>
#include <memory>
#include <optional>
#include <stdexcept>
#include <string>
#include <string_view>
#include <utility>
#include <vector>

namespace rata {

/// An error: a code a program can test, a message for people, and, when
/// the error is in a text or a file (a REX error, an invalid config),
/// where it is.
class Error : public std::runtime_error {
public:
    Error(std::string code, const std::string& message)
        : std::runtime_error(message + " (" + code + ")"), code_(std::move(code)), message_(message) {}
    explicit Error(const rata_error& e, bool warning = false)
        : std::runtime_error(describe(e)), code_(e.code), message_(e.message), source_(e.source), line_(e.line),
          column_(e.column), warning_(warning) {}
    const std::string& code() const noexcept { return code_; }
    const std::string& message() const noexcept { return message_; }
    /// The name of the source the error is in, or "" if none.
    const std::string& source() const noexcept { return source_; }
    /// The line (1-based), or 0 if none.
    uint32_t line() const noexcept { return line_; }
    /// The column (1-based), or 0 if none.
    uint32_t column() const noexcept { return column_; }
    /// A node command's refusal was only a warning: nothing changed, and
    /// the command with `force` would go ahead.
    bool warning() const noexcept { return warning_; }

private:
    static std::string describe(const rata_error& e) {
        std::string where;
        if (e.line > 0) {
            where = std::string(e.source) + ":" + std::to_string(e.line) + ":" + std::to_string(e.column) + ": ";
        }
        return where + e.message + " (" + e.code + ")";
    }
    std::string code_;
    std::string message_;
    std::string source_;
    uint32_t line_ = 0;
    uint32_t column_ = 0;
    bool warning_ = false;
};

/// A value or an error, for the try_ functions.
template <typename T>
struct Result {
    std::optional<T> value;
    std::optional<Error> error;
    explicit operator bool() const noexcept { return value.has_value(); }
};

/// A level: how rata (or a service) judges health.
enum class Level { Ok = RATA_LEVEL_OK, Warn = RATA_LEVEL_WARN, Error = RATA_LEVEL_ERROR };

/// "ok", "warn", or "error".
inline const char* name(Level l) noexcept {
    const char* n = rata_level_name(static_cast<int>(l));
    return n ? n : "?";
}

/// The library's version, such as "X.Y.Z" (RATA_VERSION_STRING is the
/// header's).
inline const char* version() noexcept { return rata_version(); }

/// The library's interface version (RATA_ABI_VERSION is the header's).
inline uint32_t abi_version() noexcept { return rata_abi_version(); }

namespace detail {
inline rata_error blank() {
    rata_error e{};
    return e;
}
inline void check(int rc, const rata_error& e) {
    if (rc != 0) throw Error(e);
}
inline const char* c_str_or_null(const std::optional<std::string>& s) { return s ? s->c_str() : nullptr; }
inline std::optional<std::string_view> view(const char* p) {
    return p ? std::optional<std::string_view>(p) : std::nullopt;
}
inline std::optional<std::string> opt(const char* p) { return p ? std::optional<std::string>(p) : std::nullopt; }
inline std::string str(const char* p) { return p ? std::string(p) : std::string(); }
inline std::vector<const char*> ptrs(const std::vector<std::string>& v) {
    std::vector<const char*> out;
    out.reserve(v.size());
    for (const auto& s : v) out.push_back(s.c_str());
    return out;
}
/// A string the library returned as the caller's: copied, then freed.
inline std::string take(char* p, const rata_error& e) {
    if (!p) throw Error(e);
    std::string s(p);
    rata_string_free(p);
    return s;
}
struct InstallFree {
    void operator()(rata_install* i) const noexcept { rata_install_free(i); }
};
struct StatusFree {
    void operator()(rata_status* s) const noexcept { rata_status_free(s); }
};
struct ReportFree {
    void operator()(rata_report* r) const noexcept { rata_report_free(r); }
};
struct RexFree {
    void operator()(rata_rex* r) const noexcept { rata_rex_free(r); }
};
struct ReplyFree {
    void operator()(rmp_reply* r) const noexcept { rmp_reply_free(r); }
};
struct ClientClose {
    void operator()(rmp_client* c) const noexcept { rmp_client_close(c); }
};
struct ServerFree {
    void operator()(rmp_server* s) const noexcept { rmp_server_free(s); }
};
struct ClientOptionsFree {
    void operator()(rmp_client_options* o) const noexcept { rmp_client_options_free(o); }
};
struct ServerOptionsFree {
    void operator()(rmp_server_options* o) const noexcept { rmp_server_options_free(o); }
};
}  // namespace detail

// ---------------------------------------------------------------- install

/// A folder or file of an install (see rata_path).
enum class Path {
    Root = RATA_PATH_ROOT,
    Core = RATA_PATH_CORE,
    CoreCfg = RATA_PATH_CORE_CFG,
    Work = RATA_PATH_WORK,
    Cfg = RATA_PATH_CFG,
    Log = RATA_PATH_LOG,
    Run = RATA_PATH_RUN,
    Monitor = RATA_PATH_MONITOR,
    Cron = RATA_PATH_CRON,
    CronState = RATA_PATH_CRON_STATE,
    CronLog = RATA_PATH_CRON_LOG,
    CronRun = RATA_PATH_CRON_RUN,
    ServiceToml = RATA_PATH_SERVICE_TOML,
    MonitorToml = RATA_PATH_MONITOR_TOML,
    ArchiveToml = RATA_PATH_ARCHIVE_TOML,
    CronToml = RATA_PATH_CRON_TOML,
    Private = RATA_PATH_PRIVATE,
    Public = RATA_PATH_PUBLIC,
};

/// A configured service that rata runs.
struct Service {
    std::string name;
    std::optional<std::string> description;
    /// The start command, split, with ${RATA} expanded; the program first.
    std::vector<std::string> start;
    /// The port it serves RMP on, or 0.
    uint16_t port = 0;
    bool explicit_start = false;
    bool explicit_stop = false;
};

/// A remote service: one without start, reached over RMP.
struct Remote {
    std::string name;
    std::optional<std::string> description;
    std::string host;
    uint16_t port = 0;
};

/// Whether a service is running.
enum class State {
    Stopped = RATA_STATE_STOPPED,
    Running = RATA_STATE_RUNNING,
    /// Not running because the node's role keeps it stopped (its run_in).
    Held = RATA_STATE_HELD,
    /// Not running, and rata started it and didn't stop it.
    Crashed = RATA_STATE_CRASHED,
};

/// One service's status: its state, its processes, and its newest log.
struct ServiceState {
    std::string name;
    State state = State::Stopped;
    std::vector<uint32_t> pids;
    /// Seconds its first process has been running, if it is.
    std::optional<int64_t> uptime_secs;
    std::optional<std::string> log;
};

/// What happened to one service in a start, stop, or restart.
enum class Outcome {
    Started = RATA_OUTCOME_STARTED,
    AlreadyRunning = RATA_OUTCOME_ALREADY_RUNNING,
    Unmatched = RATA_OUTCOME_UNMATCHED,
    StartFailed = RATA_OUTCOME_START_FAILED,
    Stopped = RATA_OUTCOME_STOPPED,
    NotRunning = RATA_OUTCOME_NOT_RUNNING,
    StopFailed = RATA_OUTCOME_STOP_FAILED,
    Skipped = RATA_OUTCOME_SKIPPED,
    Held = RATA_OUTCOME_HELD,
};

/// One entry of a Report.
struct ReportEntry {
    std::string name;
    /// "start", "stop", or (a skipped service of a restart) "restart".
    std::string action;
    Outcome outcome = Outcome::Started;
    /// What happened, in one line for people.
    std::string message;
    /// The first PID, or 0.
    uint32_t pid = 0;
    /// A start's new log file.
    std::optional<std::string> log;
};

/// What a start, stop, or restart did.
struct Report {
    std::vector<ReportEntry> entries;
    /// No service failed to start or stop.
    bool ok = false;
};

/// Where a service runs on a node: its host and port.
struct Place {
    std::string host;
    uint16_t port = 0;
};

/// A warning a service gives when it acknowledges a state: a code and a
/// message.
struct Warning {
    std::string code;
    std::string message;
};

/// A rata install: its folders and its service configuration (read when
/// it is opened and by reload()), its services, the monitor, jobs, and the
/// node in a cluster.
class Install {
public:
    /// The install at `root` (an absolute path), or $RATA's.
    static Install open(const std::optional<std::string>& root = std::nullopt) {
        auto e = detail::blank();
        rata_install* i = rata_install_open(detail::c_str_or_null(root), &e);
        if (!i) throw Error(e);
        return Install(i);
    }
    /// Read the service configuration again (after `rata install`).
    void reload() {
        auto e = detail::blank();
        detail::check(rata_install_reload(i_.get(), &e), e);
    }
    std::string root() const { return rata_install_root(i_.get()); }
    std::string path(Path which) const { return detail::str(rata_install_path(i_.get(), static_cast<int>(which))); }

    /// The services rata runs, in the configuration's order.
    std::vector<Service> services() const {
        std::vector<Service> out;
        size_t n = rata_service_count(i_.get());
        for (size_t k = 0; k < n; k++) out.push_back(service_of(rata_service_at(i_.get(), k)));
        return out;
    }
    /// The service named `name` (exactly, or the only one matching
    /// ignoring case). Throws unknown_service, ambiguous_service, or
    /// remote_service.
    Service service(const std::string& name) const {
        auto e = detail::blank();
        const rata_service* s = rata_service_find(i_.get(), name.c_str(), &e);
        if (!s) throw Error(e);
        return service_of(s);
    }
    std::vector<Remote> remotes() const {
        std::vector<Remote> out;
        size_t n = rata_remote_count(i_.get());
        for (size_t k = 0; k < n; k++) out.push_back(remote_of(rata_remote_at(i_.get(), k)));
        return out;
    }
    std::optional<Remote> remote(const std::string& name) const {
        const rata_remote* r = rata_remote_find(i_.get(), name.c_str());
        if (!r) return std::nullopt;
        return remote_of(r);
    }

    /// The status of the named services (all if none are named), from the
    /// running processes.
    std::vector<ServiceState> status(const std::vector<std::string>& names = {}) const {
        auto e = detail::blank();
        auto p = detail::ptrs(names);
        std::unique_ptr<rata_status, detail::StatusFree> st(rata_status_get(i_.get(), p.data(), p.size(), &e));
        if (!st) throw Error(e);
        std::vector<ServiceState> out;
        size_t n = rata_status_count(st.get());
        for (size_t k = 0; k < n; k++) {
            ServiceState s;
            s.name = rata_status_name(st.get(), k);
            s.state = static_cast<State>(rata_status_state(st.get(), k));
            size_t np = rata_status_process_count(st.get(), k);
            for (size_t j = 0; j < np; j++) s.pids.push_back(rata_status_pid(st.get(), k, j));
            int64_t up = rata_status_uptime(st.get(), k);
            if (up >= 0) s.uptime_secs = up;
            s.log = detail::opt(rata_status_log(st.get(), k));
            out.push_back(std::move(s));
        }
        return out;
    }
    /// What `rata status --json` prints, as JSON text.
    std::string status_document(const std::vector<std::string>& names = {}) const {
        auto e = detail::blank();
        auto p = detail::ptrs(names);
        return detail::take(rata_status_document(i_.get(), p.data(), p.size(), &e), e);
    }

    /// Start services, as `rata start` does (without names, all but those
    /// that set explicit_start, unless `all`).
    Report start(const std::vector<std::string>& names = {}, bool all = false) {
        auto e = detail::blank();
        auto p = detail::ptrs(names);
        return report(rata_start(i_.get(), p.data(), p.size(), all ? 1 : 0, &e), e);
    }
    /// Stop services, as `rata stop` does; `timeout_secs` overrides each
    /// service's stop_timeout.
    Report stop(const std::vector<std::string>& names = {}, bool all = false,
                std::optional<int64_t> timeout_secs = std::nullopt) {
        auto e = detail::blank();
        auto p = detail::ptrs(names);
        return report(rata_stop(i_.get(), p.data(), p.size(), all ? 1 : 0, timeout_secs.value_or(-1), &e), e);
    }
    /// Stop, then start again, as `rata restart` does.
    Report restart(const std::vector<std::string>& names = {}, bool all = false,
                   std::optional<int64_t> timeout_secs = std::nullopt) {
        auto e = detail::blank();
        auto p = detail::ptrs(names);
        return report(rata_restart(i_.get(), p.data(), p.size(), all ? 1 : 0, timeout_secs.value_or(-1), &e), e);
    }

    /// What `rata mon --json` prints, as JSON text.
    std::string mon_document(const std::vector<std::string>& names = {}) const {
        auto e = detail::blank();
        auto p = detail::ptrs(names);
        return detail::take(rata_mon_document(i_.get(), p.data(), p.size(), &e), e);
    }
    /// The system level `rata mon` shows.
    Level mon_level() const {
        auto e = detail::blank();
        rata_level l = RATA_LEVEL_ERROR;
        detail::check(rata_mon_level(i_.get(), &l, &e), e);
        return static_cast<Level>(l);
    }

    /// What `rata job --json` prints, as JSON text.
    std::string job_document(const std::vector<std::string>& names = {}) const {
        auto e = detail::blank();
        auto p = detail::ptrs(names);
        return detail::take(rata_job_document(i_.get(), p.data(), p.size(), &e), e);
    }
    /// Start a run of a job, as `rata job start` does; with `wait`, wait
    /// for it to end and return its exit code.
    std::optional<int64_t> job_start(const std::string& name, bool wait = false) {
        auto e = detail::blank();
        int64_t code = -1;
        detail::check(rata_job_start(i_.get(), name.c_str(), wait ? 1 : 0, &code, &e), e);
        if (!wait) return std::nullopt;
        return code;
    }
    /// Stop a job's run, as `rata job stop` does: true if one was going.
    bool job_stop(const std::string& name) {
        auto e = detail::blank();
        int rc = rata_job_stop(i_.get(), name.c_str(), &e);
        if (rc < 0) throw Error(e);
        return rc == 1;
    }

    /// The node's state document, as JSON text: `node`, `state` (such as
    /// "PRIMARY"), `role`, `phase`, `epoch`, `seq`, `reason`, and more.
    std::string node_state() const {
        auto e = detail::blank();
        return detail::take(rata_node_state(i_.get(), &e), e);
    }
    /// What `rata node --json` prints, as JSON text: `node`, this node's
    /// state document, and `nodes`, a row per node (none without a
    /// cluster).
    std::string node_document() const {
        auto e = detail::blank();
        return detail::take(rata_node_document(i_.get(), &e), e);
    }
    /// Wait for the state document to change past `after` (its `seq`; 0
    /// answers at once), up to `timeout_ms`: the document, as JSON text,
    /// with `ack` (whether `service` must acknowledge it with node_ack)
    /// and `deadline_ms`.
    std::string node_wait(uint64_t after, const std::optional<std::string>& service = std::nullopt,
                          uint64_t timeout_ms = 60000) const {
        auto e = detail::blank();
        return detail::take(rata_node_wait(i_.get(), after, detail::c_str_or_null(service), timeout_ms, &e), e);
    }
    /// Acknowledge the state `seq` for `service` (one with state = "ack"),
    /// with warnings that say why a secondary shouldn't take over now.
    void node_ack(const std::string& service, uint64_t seq, const std::vector<Warning>& warnings = {}) {
        auto e = detail::blank();
        std::vector<rata_warning> list;
        list.reserve(warnings.size());
        for (const auto& w : warnings) list.push_back(rata_warning{w.code.c_str(), w.message.c_str()});
        detail::check(rata_node_ack(i_.get(), service.c_str(), seq, list.data(), list.size(), &e), e);
    }
    /// Report a failure of `service` that only a failover fixes: the
    /// monitor's answer, as JSON text, whose `action` says what it did.
    std::string node_report_failure(const std::string& service, const std::string& reason) {
        auto e = detail::blank();
        return detail::take(rata_node_report_failure(i_.get(), service.c_str(), reason.c_str(), &e), e);
    }
    /// Start the node, as `rata start` does in a cluster: in `role`
    /// ("primary", "secondary", or "tertiary"), with `force`. The node's
    /// state document, as JSON text. A refusal throws rata::Error with
    /// the monitor's code, and warning() set if it only warned.
    std::string node_start(const std::optional<std::string>& role = std::nullopt, bool force = false) {
        auto e = detail::blank();
        int warning = 0;
        return node_answer(rata_node_start(i_.get(), detail::c_str_or_null(role), force ? 1 : 0, &warning, &e), e,
                           warning);
    }
    /// Stop the node, as `rata stop` does in a cluster (`--failover` with
    /// `failover`).
    std::string node_stop(bool failover = false) {
        auto e = detail::blank();
        int warning = 0;
        return node_answer(rata_node_stop(i_.get(), failover ? 1 : 0, &warning, &e), e, warning);
    }
    /// Fail over, as `rata failover [--force] [--reason TEXT]` does.
    std::string node_failover(bool force = false, const std::optional<std::string>& reason = std::nullopt) {
        auto e = detail::blank();
        int warning = 0;
        return node_answer(
            rata_node_failover(i_.get(), force ? 1 : 0, detail::c_str_or_null(reason), &warning, &e), e, warning);
    }
    /// Make this TERTIARY the SECONDARY, as `rata promote [--force]` does.
    std::string node_promote(bool force = false) {
        auto e = detail::blank();
        int warning = 0;
        return node_answer(rata_node_promote(i_.get(), force ? 1 : 0, &warning, &e), e, warning);
    }
    /// Where `service` runs on the node `node`; nothing if it isn't there
    /// (or the install isn't in a cluster).
    std::optional<Place> node_service_on(const std::string& node, const std::string& service) const {
        auto e = detail::blank();
        char* host = nullptr;
        uint16_t port = 0;
        int rc = rata_node_service_on(i_.get(), node.c_str(), service.c_str(), &host, &port, &e);
        if (rc < 0) throw Error(e);
        if (rc == 0) return std::nullopt;
        return Place{detail::take(host, e), port};
    }

    const rata_install* get() const noexcept { return i_.get(); }

private:
    explicit Install(rata_install* i) : i_(i) {}
    static std::string node_answer(char* p, const rata_error& e, int warning) {
        if (!p) throw Error(e, warning != 0);
        return detail::take(p, e);
    }
    static Service service_of(const rata_service* s) {
        Service out;
        out.name = rata_service_name(s);
        out.description = detail::opt(rata_service_description(s));
        size_t n = rata_service_start_argc(s);
        for (size_t k = 0; k < n; k++) out.start.push_back(rata_service_start_arg(s, k));
        out.port = rata_service_port(s);
        out.explicit_start = rata_service_explicit_start(s) != 0;
        out.explicit_stop = rata_service_explicit_stop(s) != 0;
        return out;
    }
    static Remote remote_of(const rata_remote* r) {
        return Remote{rata_remote_name(r), detail::opt(rata_remote_description(r)), rata_remote_host(r),
                      rata_remote_port(r)};
    }
    static Report report(rata_report* raw, const rata_error& e) {
        std::unique_ptr<rata_report, detail::ReportFree> r(raw);
        if (!r) throw Error(e);
        Report out;
        size_t n = rata_report_count(r.get());
        for (size_t k = 0; k < n; k++) {
            out.entries.push_back(ReportEntry{rata_report_name(r.get(), k), rata_report_action(r.get(), k),
                                              static_cast<Outcome>(rata_report_outcome(r.get(), k)),
                                              rata_report_message(r.get(), k), rata_report_pid(r.get(), k),
                                              detail::opt(rata_report_log(r.get(), k))});
        }
        out.ok = rata_report_ok(r.get()) != 0;
        return out;
    }
    std::unique_ptr<rata_install, detail::InstallFree> i_;
};

// ---------------------------------------------------------------- REX

namespace rex {

/// A REX limit (see rata_rex_limit).
enum class Limit {
    Depth = RATA_REX_LIMIT_DEPTH,
    Nesting = RATA_REX_LIMIT_NESTING,
    Steps = RATA_REX_LIMIT_STEPS,
    StringBytes = RATA_REX_LIMIT_STRING_BYTES,
    Entries = RATA_REX_LIMIT_ENTRIES,
    RegexBytes = RATA_REX_LIMIT_REGEX_BYTES,
    IncludeDepth = RATA_REX_LIMIT_INCLUDE_DEPTH,
};

/// A REX environment: the built-ins, and the names a program sets or
/// defines. Errors throw rata::Error, with the REX code (such as
/// rex.type.operand) and where the error is. Use it from one thread at a
/// time.
class Env {
public:
    Env() : r_(rata_rex_new()) {
        if (!r_) throw Error("internal", "cannot make a REX environment");
    }
    /// Turn file access on, relative to `root` (absolute), or off.
    Env& file_root(const std::optional<std::string>& root) {
        auto e = detail::blank();
        detail::check(rata_rex_set_file_root(r_.get(), detail::c_str_or_null(root), &e), e);
        return *this;
    }
    /// Keep (the default) or remove the system functions.
    Env& system_functions(bool on) {
        rata_rex_set_system_functions(r_.get(), on ? 1 : 0);
        return *this;
    }
    Env& limit(Limit which, uint64_t value) {
        if (rata_rex_set_limit(r_.get(), static_cast<int>(which), value) != 0)
            throw Error("invalid_argument", "the value is too large for the limit");
        return *this;
    }
    /// Give `name` a value, from JSON text.
    Env& set(const std::string& name, const std::string& value_json) {
        auto e = detail::blank();
        detail::check(rata_rex_set(r_.get(), name.c_str(), value_json.c_str(), &e), e);
        return *this;
    }
    /// Evaluate a program and keep its top-level names.
    Env& define(const std::string& text, const std::string& source_name = "defs") {
        auto e = detail::blank();
        detail::check(rata_rex_define(r_.get(), text.c_str(), source_name.c_str(), &e), e);
        return *this;
    }
    /// Evaluate a program; its value as JSON text.
    std::string eval(const std::string& text, const std::string& source_name = "expr") const {
        auto e = detail::blank();
        return detail::take(rata_rex_eval(r_.get(), text.c_str(), source_name.c_str(), &e), e);
    }
    /// Render a TOML template.
    std::string render(const std::string& text, const std::string& source_name = "template") const {
        auto e = detail::blank();
        return detail::take(rata_rex_render(r_.get(), text.c_str(), source_name.c_str(), &e), e);
    }

private:
    std::unique_ptr<rata_rex, detail::RexFree> r_;
};

}  // namespace rex

// ---------------------------------------------------------------- datetime

namespace datetime {

/// A rata datetime, read.
struct Parsed {
    int64_t unix_secs = 0;
    uint32_t nanos = 0;
    int32_t offset_secs = 0;
    bool dst = false;
};

/// The time now, in the rata datetime format.
inline std::string now() {
    char buf[RATA_DATETIME_LEN + 1];
    if (rata_datetime_now(buf, sizeof buf) != 0) throw Error("internal", "cannot format the time");
    return buf;
}

/// An instant (seconds and nanoseconds since the Unix epoch) in the rata
/// datetime format, in the system's time zone.
inline std::string format(int64_t unix_secs, uint32_t nanos = 0) {
    char buf[RATA_DATETIME_LEN + 1];
    if (rata_datetime_format(unix_secs, nanos, buf, sizeof buf) != 0)
        throw Error("invalid_argument", "the instant is out of range");
    return buf;
}

/// Read a rata datetime; throws invalid_datetime.
inline Parsed parse(const std::string& text) {
    auto e = detail::blank();
    Parsed p;
    int dst = 0;
    detail::check(rata_datetime_parse(text.c_str(), &p.unix_secs, &p.nanos, &p.offset_secs, &dst, &e), e);
    p.dst = dst != 0;
    return p;
}

}  // namespace datetime

// ---------------------------------------------------------------- RMP

namespace rmp {

/// RMP's errors are rata::Error, with a code from docs/reference/rmp-errors.md.
using Error = rata::Error;
template <typename T>
using Result = rata::Result<T>;

enum class Status { Ok = RMP_STATUS_OK, Warn = RMP_STATUS_WARN, Error = RMP_STATUS_ERROR };
enum class Level { Warn = RMP_LEVEL_WARN, Error = RMP_LEVEL_ERROR };

/// "ok", "warn", or "error".
inline const char* name(Status s) noexcept {
    const char* n = rmp_status_name(static_cast<int>(s));
    return n ? n : "?";
}
/// "warn" or "error".
inline const char* name(Level l) noexcept {
    const char* n = rmp_level_name(static_cast<int>(l));
    return n ? n : "?";
}

/// One issue of a reply.
struct Issue {
    Level level;
    std::string code;
    std::string message;
    std::optional<std::string> detail_json;
};

/// A reply received by a client.
class Reply {
public:
    explicit Reply(rmp_reply* r) : r_(r) {}
    std::optional<std::string_view> topic() const { return detail::view(rmp_reply_topic(r_.get())); }
    std::optional<std::string_view> id() const { return detail::view(rmp_reply_id(r_.get())); }
    Status status() const { return static_cast<Status>(rmp_reply_status(r_.get())); }
    /// The content as JSON, if any.
    std::optional<std::string_view> content() const { return detail::view(rmp_reply_content(r_.get())); }
    std::vector<Issue> issues() const {
        std::vector<Issue> out;
        size_t n = rmp_reply_issue_count(r_.get());
        for (size_t i = 0; i < n; i++) {
            rmp_issue is{};
            if (rmp_reply_issue(r_.get(), i, &is) == 0) {
                out.push_back(Issue{static_cast<Level>(is.level), is.code, is.message,
                                    is.detail_json ? std::optional<std::string>(is.detail_json) : std::nullopt});
            }
        }
        return out;
    }

private:
    std::unique_ptr<rmp_reply, detail::ReplyFree> r_;
};

/// How a client connects.
class ClientOptions {
public:
    ClientOptions(const std::string& host, uint16_t port) : o_(rmp_client_options_new(host.c_str(), port)) {
        if (!o_) throw Error("invalid_argument", "bad host");
    }
    /// TLS, trusting only the authority certificates in this PEM file.
    ClientOptions& trust_file(const std::string& ca_file) {
        auto e = detail::blank();
        detail::check(rmp_client_options_trust_file(o_.get(), ca_file.c_str(), &e), e);
        return *this;
    }
    /// TLS, trusting the operating system's authorities, plus ca.crt in own_dir.
    ClientOptions& trust_default(const std::optional<std::string>& own_dir = std::nullopt) {
        auto e = detail::blank();
        detail::check(rmp_client_options_trust_default(o_.get(), detail::c_str_or_null(own_dir), &e), e);
        return *this;
    }
    ClientOptions& plain() {
        rmp_client_options_plain(o_.get());
        return *this;
    }
    ClientOptions& secret(const std::string& s) {
        auto e = detail::blank();
        detail::check(rmp_client_options_secret(o_.get(), s.c_str(), &e), e);
        return *this;
    }
    ClientOptions& timeouts(uint32_t connect_ms, uint32_t request_ms) {
        rmp_client_options_timeouts(o_.get(), connect_ms, request_ms);
        return *this;
    }
    ClientOptions& partition(char p) {
        rmp_client_options_partition(o_.get(), p);
        return *this;
    }
    /// In a cluster: which node's copy to connect to, "primary", "local",
    /// or "any" (nothing: say nothing).
    ClientOptions& want(const std::optional<std::string>& w) {
        auto e = detail::blank();
        detail::check(rmp_client_options_want(o_.get(), detail::c_str_or_null(w), &e), e);
        return *this;
    }
    /// Follow the primary: reconnect at the next request, waiting up to
    /// `ms` (0: no reconnecting).
    ClientOptions& reconnect_timeout(uint32_t ms) {
        rmp_client_options_reconnect_timeout(o_.get(), ms);
        return *this;
    }
    const rmp_client_options* get() const noexcept { return o_.get(); }

private:
    std::unique_ptr<rmp_client_options, detail::ClientOptionsFree> o_;
};

/// A service's status, by the `status` topic convention: its level (the
/// same three words as a reply's Status), a one-line summary, and its own
/// fields as a JSON object.
struct ServiceStatus {
    Status level;
    std::string summary;
    std::string fields_json;
};

/// The node of the server a client is connected to, in a cluster.
struct NodeInfo {
    std::string cluster;
    /// Its name, such as "NY1".
    std::string node;
    /// Its state, such as "PRIMARY".
    std::string state;
    uint64_t epoch = 0;
};

/// A connection to an RMP service.
class Client {
public:
    static Client connect(const ClientOptions& o) {
        auto r = try_connect(o);
        if (!r) throw *r.error;
        return std::move(*r.value);
    }
    static Result<Client> try_connect(const ClientOptions& o) noexcept {
        auto e = detail::blank();
        rmp_client* c = rmp_client_connect(o.get(), &e);
        if (!c) return {std::nullopt, Error(e)};
        return {Client(c), std::nullopt};
    }
    /// Connect to a service by name, from the rata install in $RATA.
    static Client connect_service(const std::string& name) {
        auto e = detail::blank();
        rmp_client* c = rmp_client_connect_service(name.c_str(), &e);
        if (!c) throw Error(e);
        return Client(c);
    }
    /// Send a request (content as JSON) and wait for its reply.
    Reply request(const std::string& topic, const std::optional<std::string>& content_json = std::nullopt,
                  const std::vector<std::string>& ignore = {}) {
        auto r = try_request(topic, content_json, ignore);
        if (!r) throw *r.error;
        return std::move(*r.value);
    }
    Result<Reply> try_request(const std::string& topic, const std::optional<std::string>& content_json = std::nullopt,
                              const std::vector<std::string>& ignore = {}) noexcept {
        auto e = detail::blank();
        auto p = detail::ptrs(ignore);
        rmp_reply* r = rmp_client_request(c_.get(), topic.c_str(), detail::c_str_or_null(content_json), p.data(),
                                          p.size(), &e);
        if (!r) return {std::nullopt, Error(e)};
        return {Reply(r), std::nullopt};
    }
    /// Send without waiting; get replies with recv().
    void send(const std::string& topic, const std::optional<std::string>& id = std::nullopt,
              const std::optional<std::string>& content_json = std::nullopt,
              const std::vector<std::string>& ignore = {}) {
        auto e = detail::blank();
        auto p = detail::ptrs(ignore);
        detail::check(rmp_client_send(c_.get(), topic.c_str(), detail::c_str_or_null(id),
                                      detail::c_str_or_null(content_json), p.data(), p.size(), &e),
                      e);
    }
    Reply recv() {
        auto e = detail::blank();
        rmp_reply* r = rmp_client_recv(c_.get(), &e);
        if (!r) throw Error(e);
        return Reply(r);
    }
    /// Ask for the service's status (the `status` topic convention).
    /// Throws unknown_topic if it offers none, invalid_status if its answer
    /// has no valid level.
    ServiceStatus status() {
        auto r = try_status();
        if (!r) throw *r.error;
        return std::move(*r.value);
    }
    Result<ServiceStatus> try_status() noexcept {
        auto e = detail::blank();
        rmp_service_status* st = rmp_client_status(c_.get(), &e);
        if (!st) return {std::nullopt, Error(e)};
        ServiceStatus out{static_cast<Status>(rmp_service_status_level(st)), rmp_service_status_summary(st),
                          rmp_service_status_fields(st)};
        rmp_service_status_free(st);
        return {std::move(out), std::nullopt};
    }
    bool challenged() const noexcept { return rmp_client_challenged(c_.get()) != 0; }
    /// The server's node, if it is in a cluster.
    std::optional<NodeInfo> node() const {
        rmp_node_info n{};
        if (rmp_client_node(c_.get(), &n) != 1) return std::nullopt;
        return NodeInfo{n.cluster, n.node, n.state, n.epoch};
    }

private:
    explicit Client(rmp_client* c) : c_(c) {}
    std::unique_ptr<rmp_client, detail::ClientClose> c_;
};

/// A request, as a handler sees it.
class Request {
public:
    explicit Request(const rmp_request* r) : r_(r) {}
    std::string_view topic() const { return rmp_request_topic(r_); }
    std::optional<std::string_view> id() const { return detail::view(rmp_request_id(r_)); }
    std::optional<std::string_view> content() const { return detail::view(rmp_request_content(r_)); }
    std::optional<std::string_view> secret() const { return detail::view(rmp_request_secret(r_)); }
    bool ignored(const std::string& code) const { return rmp_request_ignored(r_, code.c_str()) != 0; }

private:
    const rmp_request* r_;
};

/// What a handler answers. Add warnings and errors first; act only if
/// proceed() says so; then answer with ok().
class Response {
public:
    explicit Response(rmp_response* r) : r_(r) {}
    Response& warn(const std::string& code, const std::string& message,
                   const std::optional<std::string>& detail_json = std::nullopt) {
        rmp_response_warn(r_, code.c_str(), message.c_str(), detail::c_str_or_null(detail_json));
        return *this;
    }
    Response& error(const std::string& code, const std::string& message,
                    const std::optional<std::string>& detail_json = std::nullopt) {
        rmp_response_error(r_, code.c_str(), message.c_str(), detail::c_str_or_null(detail_json));
        return *this;
    }
    bool proceed() const { return rmp_response_proceed(r_) != 0; }
    /// Answer with this JSON content (or none).
    void ok(const std::optional<std::string>& content_json = std::nullopt) {
        rmp_response_ok(r_, detail::c_str_or_null(content_json));
    }

private:
    rmp_response* r_;
};

/// What a status handler answers: it starts at Status::Ok with an empty
/// summary.
class StatusResponse {
public:
    explicit StatusResponse(rmp_service_status* st) : st_(st) {}
    /// The level and the one-line summary. Throws invalid_argument if the
    /// summary isn't UTF-8.
    StatusResponse& set(Status level, const std::string& summary) {
        if (rmp_service_status_set(st_, static_cast<rmp_status>(level), summary.c_str()) != 0)
            throw Error("invalid_argument", "the status summary is not UTF-8");
        return *this;
    }
    /// A field of the service's own, as JSON (`level` and `summary` are
    /// ignored). Throws invalid_content if the value isn't JSON (uncaught,
    /// the client gets handler_failed).
    StatusResponse& field(const std::string& name, const std::string& value_json) {
        if (rmp_service_status_field(st_, name.c_str(), value_json.c_str()) != 0)
            throw Error("invalid_content", "status field '" + name + "' is not JSON");
        return *this;
    }

private:
    rmp_service_status* st_;
};

/// How a server runs.
class ServerOptions {
public:
    explicit ServerOptions(const std::string& service) : o_(rmp_server_options_new(service.c_str())) {
        if (!o_) throw Error("invalid_argument", "bad service name");
    }
    /// The options for a service in the rata install in $RATA.
    static ServerOptions for_service(const std::string& service) {
        auto e = detail::blank();
        rmp_server_options* o = rmp_server_options_for_service(service.c_str(), &e);
        if (!o) throw Error(e);
        return ServerOptions(o);
    }
    ServerOptions& listen(const std::string& addr) {
        auto e = detail::blank();
        detail::check(rmp_server_options_listen(o_.get(), addr.c_str(), &e), e);
        return *this;
    }
    ServerOptions& tls_files(const std::string& cert_file, const std::string& key_file) {
        auto e = detail::blank();
        detail::check(rmp_server_options_tls_files(o_.get(), cert_file.c_str(), key_file.c_str(), &e), e);
        return *this;
    }
    /// What `info` reports as the program, such as "prices 1.0" (by
    /// default, "rata-dev X.Y.Z (c)").
    ServerOptions& program(const std::string& name) {
        auto e = detail::blank();
        detail::check(rmp_server_options_program(o_.get(), name.c_str(), &e), e);
        return *this;
    }
    ServerOptions& secret(const std::string& name, const std::string& s) {
        auto e = detail::blank();
        detail::check(rmp_server_options_secret(o_.get(), name.c_str(), s.c_str(), &e), e);
        return *this;
    }
    ServerOptions& limits(size_t max_message, size_t max_inflight) {
        rmp_server_options_limits(o_.get(), max_message, max_inflight);
        return *this;
    }
    ServerOptions& handshake_timeout(uint32_t ms) {
        rmp_server_options_handshake_timeout(o_.get(), ms);
        return *this;
    }
    ServerOptions& busy_poll(bool on) {
        rmp_server_options_busy_poll(o_.get(), on ? 1 : 0);
        return *this;
    }
    ServerOptions& workers(size_t n) {
        rmp_server_options_workers(o_.get(), n);
        return *this;
    }
    rmp_server_options* release() noexcept { return o_.release(); }

private:
    explicit ServerOptions(rmp_server_options* o) : o_(o) {}
    std::unique_ptr<rmp_server_options, detail::ServerOptionsFree> o_;
};

/// A topic handler.
using Handler = std::function<void(const Request&, Response&)>;
/// A `status` handler.
using StatusHandler = std::function<void(StatusResponse&)>;

/// An RMP server. It stops when destroyed.
class Server {
public:
    /// Takes over the options, which can then no longer be used.
    explicit Server(ServerOptions& options) : s_(rmp_server_new(options.release())) {
        if (!s_) throw Error("invalid_argument", "bad options");
    }
    explicit Server(ServerOptions&& options) : Server(options) {}
    /// Answer `topic`; with `slow`, on a worker thread.
    Server& topic(const std::string& name, Handler h, bool slow = false) {
        handlers_.push_back(std::make_unique<Handler>(std::move(h)));
        auto e = detail::blank();
        detail::check(rmp_server_topic(s_.get(), name.c_str(), &trampoline, handlers_.back().get(), slow ? 1 : 0, &e),
                      e);
        return *this;
    }
    /// Answer the `status` topic; with `slow`, on a worker thread.
    Server& status(StatusHandler h, bool slow = false) {
        status_handlers_.push_back(std::make_unique<StatusHandler>(std::move(h)));
        auto e = detail::blank();
        detail::check(
            rmp_server_status(s_.get(), &status_trampoline, status_handlers_.back().get(), slow ? 1 : 0, &e), e);
        return *this;
    }
    /// In a cluster, answer `topic` (added already) only while the node is
    /// PRIMARY; elsewhere it gets `not_primary`.
    Server& primary_only(const std::string& topic) {
        auto e = detail::blank();
        detail::check(rmp_server_primary_only(s_.get(), topic.c_str(), &e), e);
        return *this;
    }
    void start() {
        auto e = detail::blank();
        detail::check(rmp_server_start(s_.get(), &e), e);
    }
    /// Stop, without destroying the server: every client gets an abort
    /// (`shutdown`), and no handler runs after this returns. A stopped
    /// server can't start again; destroying it stops it too.
    void stop() {
        auto e = detail::blank();
        detail::check(rmp_server_stop(s_.get(), &e), e);
    }
    /// The port of listen address `index`, while running (0 otherwise).
    uint16_t port(size_t index = 0) const { return rmp_server_port(s_.get(), index); }

private:
    static void trampoline(const rmp_request* req, rmp_response* res, void* user) {
        try {
            Request rq(req);
            Response rs(res);
            (*static_cast<Handler*>(user))(rq, rs);
        } catch (const std::exception& ex) {
            rmp_response_error(res, "handler_failed", ex.what(), nullptr);
        } catch (...) {
            rmp_response_error(res, "handler_failed", "the handler threw an exception", nullptr);
        }
    }
    static void status_trampoline(rmp_service_status* st, void* user) {
        try {
            StatusResponse rs(st);
            (*static_cast<StatusHandler*>(user))(rs);
        } catch (const std::exception& ex) {
            rmp_service_status_fail(st, ex.what());
        } catch (...) {
            rmp_service_status_fail(st, "the status handler threw an exception");
        }
    }
    // Declared first so the server (destroyed first) stops before the
    // handlers it calls are destroyed.
    std::vector<std::unique_ptr<Handler>> handlers_;
    std::vector<std::unique_ptr<StatusHandler>> status_handlers_;
    std::unique_ptr<rmp_server, detail::ServerFree> s_;
};

}  // namespace rmp

}  // namespace rata

#endif
