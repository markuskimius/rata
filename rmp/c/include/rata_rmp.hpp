// rata_rmp.hpp: a C++17 wrapper over rata_rmp.h, the C interface to RMP,
// the rata messaging protocol (see docs/reference/rmp-protocol.md).
//
//   rata::rmp::Client c = rata::rmp::Client::connect(
//       rata::rmp::ClientOptions("localhost", 7767).trust_default());
//   rata::rmp::Reply r = c.request("status");
//   if (r.status() == rata::rmp::Status::Ok) std::cout << *r.content() << "\n";
//
// Errors throw rata::rmp::Error; the try_ functions return a Result
// instead, for code that avoids exceptions. Handlers may run on several
// threads at once: they must be thread-safe. An exception thrown by a
// handler becomes a handler_failed reply.

#ifndef RATA_RMP_HPP
#define RATA_RMP_HPP

#include "rata_rmp.h"

#include <functional>
#include <memory>
#include <optional>
#include <stdexcept>
#include <string>
#include <string_view>
#include <utility>
#include <vector>

namespace rata::rmp {

/// An error: a code from docs/reference/rmp-protocol.md and a message.
class Error : public std::runtime_error {
public:
    Error(std::string code, const std::string& message)
        : std::runtime_error(message + " (" + code + ")"), code_(std::move(code)), message_(message) {}
    explicit Error(const rmp_error& e) : Error(e.code, e.message) {}
    const std::string& code() const noexcept { return code_; }
    const std::string& message() const noexcept { return message_; }

private:
    std::string code_;
    std::string message_;
};

/// A value or an error, for the try_ functions.
template <typename T>
struct Result {
    std::optional<T> value;
    std::optional<Error> error;
    explicit operator bool() const noexcept { return value.has_value(); }
};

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

/// The library's version, such as "X.Y.Z" (RATA_RMP_VERSION_STRING is
/// the header's).
inline const char* version() noexcept { return rmp_version(); }

/// One issue of a reply.
struct Issue {
    Level level;
    std::string code;
    std::string message;
    std::optional<std::string> detail_json;
};

namespace detail {
inline rmp_error blank() {
    rmp_error e{};
    return e;
}
inline const char* c_str_or_null(const std::optional<std::string>& s) { return s ? s->c_str() : nullptr; }
inline std::optional<std::string_view> view(const char* p) {
    return p ? std::optional<std::string_view>(p) : std::nullopt;
}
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
inline void check(int rc, const rmp_error& e) {
    if (rc != 0) throw Error(e);
}
inline std::vector<const char*> ptrs(const std::vector<std::string>& v) {
    std::vector<const char*> out;
    out.reserve(v.size());
    for (const auto& s : v) out.push_back(s.c_str());
    return out;
}
}  // namespace detail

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
    /// default, "rata-rmp X.Y.Z (c)").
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

}  // namespace rata::rmp

#endif
