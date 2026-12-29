// The C++ wrapper: a server with lambda topics and a client, in one program.
#include "rata.hpp"

#include <cctype>
#include <cstdio>
#include <iostream>
#include <stdexcept>

using namespace rata::rmp;

static int failures = 0;
#define CHECK(cond)                                                              \
    do {                                                                         \
        if (!(cond)) {                                                           \
            std::cerr << __FILE__ << ":" << __LINE__ << ": failed: " #cond "\n"; \
            failures++;                                                          \
        }                                                                        \
    } while (0)

int main() {
    Server s(ServerOptions("CPP").listen("127.0.0.1:0").secret("test.secret",
                                                             "rmp1_AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8"));
    s.topic("upper", [](const Request& req, Response& res) {
        std::string c(req.content().value_or("\"\""));
        for (auto& ch : c) ch = static_cast<char>(std::toupper(static_cast<unsigned char>(ch)));
        res.ok(c);
    });
    s.topic("check", [](const Request& req, Response& res) {
        res.warn("big", "this is big");
        if (req.content() && *req.content() == "\"bad\"") res.error("bad", "this is bad", std::string("{\"why\":1}"));
        if (res.proceed()) res.ok("\"done\"");
    });
    s.topic("throws", [](const Request&, Response&) { throw std::runtime_error("oops"); });
    s.status([](StatusResponse& st) { st.set(Status::Error, "db down").field("tries", "3"); });
    s.start();

    // Status handlers that fail: a bad field, and an exception.
    Server bad(ServerOptions("CPP_BAD").listen("127.0.0.1:0"));
    bad.status([](StatusResponse& st) { st.field("x", "{not json"); });
    try {
        bad.status([](StatusResponse&) {});  // one status topic only
        CHECK(false);
    } catch (const Error& e) {
        CHECK(e.code() == "invalid_argument");
    }
    bad.start();
    Server thrower(ServerOptions("CPP_THROWS").listen("127.0.0.1:0"));
    thrower.status([](StatusResponse&) { throw std::runtime_error("no status"); }, true);
    thrower.start();
    try {
        s.topic("late", [](const Request&, Response&) {});  // after start
        CHECK(false);
    } catch (const Error& e) {
        CHECK(e.code() == "invalid_argument" && e.message().find("already started") != std::string::npos);
    }
    CHECK(s.port() != 0);

    auto c = Client::connect(ClientOptions("127.0.0.1", s.port())
                                 .secret("rmp1_AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8")
                                 .timeouts(5000, 10000));
    CHECK(c.challenged());
    Reply r = c.request("upper", std::string("\"hello\""));
    CHECK(r.status() == Status::Ok && r.content() == "\"HELLO\"");

    r = c.request("check");
    CHECK(r.status() == Status::Warn && r.issues().size() == 1 && r.issues()[0].code == "big");
    r = c.request("check", std::nullopt, {"big"});
    CHECK(r.status() == Status::Ok && r.content() == "\"done\"");
    r = c.request("check", std::string("\"bad\""), {"big"});
    auto issues = r.issues();
    CHECK(r.status() == Status::Error && issues.size() == 1 && issues[0].level == Level::Error &&
          issues[0].detail_json == std::optional<std::string>("{\"why\":1}"));

    r = c.request("throws");
    CHECK(r.status() == Status::Error && r.issues()[0].code == "handler_failed" && r.issues()[0].message == "oops");

    ServiceStatus st = c.status();
    CHECK(st.level == Status::Error && st.summary == "db down" && st.fields_json == "{\"tries\":3}");
    auto bt = Client::connect(ClientOptions("127.0.0.1", bad.port())).try_status();
    CHECK(!bt && bt.error->code() == "handler_failed");
    auto tt = Client::connect(ClientOptions("127.0.0.1", thrower.port())).try_status();
    CHECK(!tt && tt.error->code() == "handler_failed" && tt.error->message() == "no status");

    auto t = c.try_request("upper", std::string("{not json"));
    CHECK(!t && t.error->code() == "invalid_content");

    try {
        Client::connect(ClientOptions("127.0.0.1", s.port()).secret(
            "rmp1_BBECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8")).request("upper");
        CHECK(false);
    } catch (const Error& e) {
        CHECK(e.code() == "auth_invalid");
    }

    // A status field that isn't JSON throws in the handler.
    bool threw = false;
    Server fields(ServerOptions("CPP_FIELDS").listen("127.0.0.1:0"));
    fields.status([&threw](StatusResponse& st) {
        try {
            st.field("x", "{not json");
        } catch (const Error& e) {
            threw = e.code() == "invalid_content";
            throw;
        }
    });
    fields.start();
    auto ft = Client::connect(ClientOptions("127.0.0.1", fields.port())).try_status();
    CHECK(!ft && ft.error->code() == "handler_failed" && threw);

    // The program `info` reports, and stopping without destroying.
    Server named(ServerOptions("CPP_NAMED").listen("127.0.0.1:0").program("cpp-test 2.0"));
    named.start();
    auto nc = Client::connect(ClientOptions("127.0.0.1", named.port()));
    CHECK(nc.request("info").content().value_or("").find("\"server\":\"cpp-test 2.0\"") != std::string_view::npos);
    named.stop();
    CHECK(named.port() == 0);
    CHECK(!nc.try_request("ping"));
    named.stop();  // again: nothing to do
    try {
        named.start();
        CHECK(false);
    } catch (const Error& e) {
        CHECK(e.code() == "invalid_argument");
    }

    // In a cluster: primary-only topics, want, reconnecting, and the
    // server's node (none outside a cluster).
    Server prim(ServerOptions("CPP_PRIMARY").listen("127.0.0.1:0"));
    try {
        prim.primary_only("set");  // no such topic yet
        CHECK(false);
    } catch (const Error& e) {
        CHECK(e.code() == "invalid_argument");
    }
    prim.topic("set", [](const Request&, Response& res) { res.ok("true"); }).primary_only("set");
    prim.start();
    auto pc = Client::connect(ClientOptions("127.0.0.1", prim.port()).want("local").reconnect_timeout(1000));
    CHECK(!pc.node().has_value());
    CHECK(pc.request("set").content() == "true");  // outside a cluster, every node serves it
    try {
        ClientOptions("127.0.0.1", prim.port()).want("boss");
        CHECK(false);
    } catch (const Error& e) {
        CHECK(e.code() == "invalid_argument");
    }
    ClientOptions("127.0.0.1", prim.port()).want(std::nullopt).reconnect_timeout(0);

    CHECK(std::string(name(Status::Ok)) == "ok" && std::string(name(Status::Warn)) == "warn" &&
          std::string(name(Status::Error)) == "error");
    CHECK(std::string(name(Level::Warn)) == "warn" && std::string(name(Level::Error)) == "error");
    CHECK(std::string(rata::version()) == RATA_VERSION_STRING);

    if (failures) std::cerr << failures << " checks failed\n";
    else std::cout << "all checks passed\n";
    return failures ? 1 : 0;
}
