// Tests for the example PRICES service, run in-process with no rata
// install. docs/develop/languages/cpp.md shows them under "Testing".
//
//     ./test_prices
#include "prices.hpp"

#include "json_lite.hpp"

#include <functional>
#include <iostream>
#include <string>
#include <vector>

using namespace rata::rmp;

namespace {

int failures = 0;

#define CHECK(cond)                                                              \
    do {                                                                         \
        if (!(cond)) {                                                           \
            std::cerr << __FILE__ << ":" << __LINE__ << ": failed: " #cond "\n"; \
            failures++;                                                          \
        }                                                                        \
    } while (0)

std::string first_code(const Reply& r) {
    auto issues = r.issues();
    return issues.empty() ? "" : issues[0].code;
}

// [doc: test]
// Port 0: the system picks a free port. No TLS and no secret.
Server started(Prices& prices) {
    ServerOptions options("PRICES");
    options.listen("127.0.0.1:0");
    Server server = make_server(std::move(options), prices);
    server.start();
    return server;
}

struct Fixture {
    Prices prices;
    Server server = started(prices);
    Client client = Client::connect(ClientOptions("127.0.0.1", server.port()));

    double price_of(const std::string& symbol) {
        return json::number(json::field(client.request("price", json::quote(symbol)).content(), "price"))
            .value_or(-1);
    }
};

void test_price(Fixture& f) {
    Reply reply = f.client.request("price", "\"AAPL\"");
    CHECK(reply.status() == Status::Ok);
    CHECK(reply.content() == "{\"symbol\":\"AAPL\",\"price\":187.5}");
}

void test_unknown_symbol(Fixture& f) {
    Reply reply = f.client.request("price", "\"XYZ\"");
    CHECK(reply.status() == Status::Error);
    CHECK(first_code(reply) == "unknown_symbol");
}

void test_big_move_needs_confirming(Fixture& f) {
    std::string change = R"({"symbol": "AAPL", "price": 250})";
    Reply reply = f.client.request("set", change);
    CHECK(reply.status() == Status::Warn);
    CHECK(first_code(reply) == "big_move");
    CHECK(f.price_of("AAPL") == 187.5);  // unchanged

    reply = f.client.request("set", change, {"big_move"});
    CHECK(reply.status() == Status::Ok);
    CHECK(f.price_of("AAPL") == 250);
}

void test_status(Fixture& f) {
    CHECK(f.client.status().level == Status::Ok);
    {
        std::lock_guard<std::mutex> hold(f.prices.lock);
        f.prices.changed -= STALE_AFTER + std::chrono::seconds(1);
    }
    ServiceStatus st = f.client.status();
    CHECK(st.level == Status::Warn);
    CHECK(st.summary.find("stale") != std::string::npos);
}
// [/doc]

void test_invalid_content(Fixture& f) {
    for (const char* bad : {R"({"symbol": "AAPL"})", R"({"symbol": "AAPL", "price": true})",
                            R"({"symbol": "AAPL", "price": -1})", "[1, 2]"}) {
        Reply reply = f.client.request("set", std::string(bad));
        CHECK(reply.status() == Status::Error);
        CHECK(first_code(reply) == "invalid_content");
    }
    CHECK(first_code(f.client.request("set")) == "invalid_content");
    CHECK(first_code(f.client.request("price", "42")) == "invalid_content");
}

void test_new_symbol_warns(Fixture& f) {
    std::string change = R"({"price": 300, "symbol": "TSLA"})";
    CHECK(first_code(f.client.request("set", change)) == "new_symbol");
    CHECK(f.client.request("set", change, {"new_symbol"}).status() == Status::Ok);
    CHECK(f.price_of("TSLA") == 300);
}

void test_escaped_symbol(Fixture& f) {
    // "A\"B" is a symbol with a quote in it: unknown, and named back in the message.
    auto issues = f.client.request("price", R"("A\"B")").issues();
    CHECK(!issues.empty() && issues[0].message == "no price for A\"B");
    CHECK(!issues.empty() && issues[0].detail_json == R"({"symbol":"A\"B"})");
}

void test_small_move_needs_no_confirming(Fixture& f) {
    CHECK(f.client.request("set", R"({"symbol": "MSFT", "price": 420})").status() == Status::Ok);
}

void test_report_and_info(Fixture& f) {
    CHECK(f.client.request("report").content() == R"({"count":3,"average":242.25})");
    std::string info(f.client.request("info").content().value_or(""));
    CHECK(info.find(R"(["info","ping","price","report","set","status"])") != std::string::npos);
    CHECK(info.find(R"("server":"prices-example 1.0")") != std::string::npos);
}

void test_stop_aborts_clients(Fixture& f) {
    f.server.stop();  // stops it without destroying it
    Result<Reply> reply = f.client.try_request("price", std::string("\"AAPL\""));
    // Usually the abort; on Windows a reset can arrive first and lose it.
    CHECK(!reply && (reply.error->code() == "shutdown" || reply.error->code() == "closed" ||
                     reply.error->code() == "connect_failed"));
}

void test_unknown_topic(Fixture& f) {
    Reply reply = f.client.request("nope");
    CHECK(reply.status() == Status::Error);
    CHECK(first_code(reply) == "unknown_topic");
}

void test_handler_exception_is_handler_failed(Fixture&) {
    ServerOptions options("THROWS");
    options.listen("127.0.0.1:0");
    Server server(options);
    server.topic("boom", [](const Request&, Response&) { throw std::runtime_error("no database"); });
    server.start();
    Client client = Client::connect(ClientOptions("127.0.0.1", server.port()));
    Reply reply = client.request("boom");
    CHECK(first_code(reply) == "handler_failed");
    CHECK(!reply.issues().empty() && reply.issues()[0].message == "no database");
}

}  // namespace

int main() {
    const std::vector<std::function<void(Fixture&)>> tests = {
        test_price,
        test_unknown_symbol,
        test_big_move_needs_confirming,
        test_status,
        test_invalid_content,
        test_new_symbol_warns,
        test_escaped_symbol,
        test_small_move_needs_no_confirming,
        test_report_and_info,
        test_unknown_topic,
        test_handler_exception_is_handler_failed,
        test_stop_aborts_clients,
    };
    try {
        for (const auto& test : tests) {
            Fixture f;
            test(f);
        }
    } catch (const Error& e) {
        std::cerr << "error: " << e.what() << "\n";
        return 1;
    }
    std::cout << tests.size() << " tests, " << failures << " failed checks\n";
    return failures ? 1 : 0;
}
