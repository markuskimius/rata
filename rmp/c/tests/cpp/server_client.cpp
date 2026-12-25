// The C++ wrapper: a server with lambda topics and a client, in one program.
#include "rata_rmp.hpp"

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

    if (failures) std::cerr << failures << " checks failed\n";
    else std::cout << "all checks passed\n";
    return failures ? 1 : 0;
}
