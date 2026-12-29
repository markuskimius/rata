// PRICES: an example RMP service that keeps a table of prices. Its topics;
// prices_server.cpp runs them. docs/develop/cpp/rmp.md walks through it.
#include "prices.hpp"

#include "json_lite.hpp"

#include <cmath>
#include <cstdio>
#include <thread>

using namespace rata::rmp;

namespace {

// {"symbol": ..., "price": ...}, the content of a reply.
std::string price_json(const std::string& symbol, double price) {
    return "{\"symbol\":" + json::quote(symbol) + ",\"price\":" + json::number_text(price) + "}";
}

}  // namespace

Server make_server(ServerOptions&& options, Prices& prices) {
    // [doc: server]
    options.program("prices-example 1.0");  // what `info` reports as the program
    Server server(options);                 // takes over the options
    // [/doc]

    // [doc: price]
    server.topic("price", [&prices](const Request& req, Response& res) {
        // The content is JSON text: here, a string such as "AAPL", quotes and all.
        std::optional<std::string> symbol = json::string(req.content());
        if (!symbol) {
            res.error("invalid_content", "send a symbol, such as \"AAPL\"");
            return;
        }
        std::optional<double> value;
        {
            std::lock_guard<std::mutex> hold(prices.lock);
            auto row = prices.table.find(*symbol);
            if (row != prices.table.end()) value = row->second;
        }
        if (!value) {
            res.error("unknown_symbol", "no price for " + *symbol, "{\"symbol\":" + json::quote(*symbol) + "}");
            return;
        }
        res.ok(price_json(*symbol, *value));
    });
    // [/doc]

    // [doc: set]
    server.topic("set", [&prices](const Request& req, Response& res) {
        std::optional<std::string> symbol = json::string(json::field(req.content(), "symbol"));
        std::optional<double> value = json::number(json::field(req.content(), "price"));
        if (!symbol || !value || !(*value > 0)) {
            res.error("invalid_content", "send {\"symbol\": ..., \"price\": ...} with a positive price");
            return;
        }
        std::lock_guard<std::mutex> hold(prices.lock);
        auto row = prices.table.find(*symbol);
        if (row == prices.table.end()) {
            res.warn("new_symbol", *symbol + " has no price yet");
        } else if (double old = row->second, move = std::abs(*value - old) / old; move > 0.10) {
            char message[256];
            std::snprintf(message, sizeof message, "%s moves %.0f%%, from %.15g to %.15g", symbol->c_str(),
                          move * 100, old, *value);
            res.warn("big_move", message);
        }
        if (!res.proceed()) return;  // errors, or warnings the client didn't ignore
        prices.table[*symbol] = *value;
        prices.changed = std::chrono::steady_clock::now();
        res.ok(price_json(*symbol, *value));
    });
    // [/doc]

    // [doc: primary-only]
    // In a cluster, only the primary's copy changes prices: on any other
    // node, `set` answers `not_primary`, and a client that follows the
    // primary connects to it. Outside a cluster, this changes nothing.
    server.primary_only("set");
    // [/doc]

    // [doc: report]
    server.topic(
        "report",
        [&prices](const Request&, Response& res) {
            std::this_thread::sleep_for(std::chrono::milliseconds(200));  // stands for slow work
            double sum = 0;
            size_t count;
            {
                std::lock_guard<std::mutex> hold(prices.lock);
                count = prices.table.size();
                for (const auto& [symbol, price] : prices.table) sum += price;
            }
            double average = count ? std::round(sum / static_cast<double>(count) * 100) / 100 : 0;
            res.ok("{\"count\":" + std::to_string(count) + ",\"average\":" + json::number_text(average) + "}");
        },
        true);  // slow: runs on a worker thread
    // [/doc]

    // [doc: status]
    server.status([&prices](StatusResponse& st) {
        size_t count;
        std::chrono::duration<double> age;
        {
            std::lock_guard<std::mutex> hold(prices.lock);
            count = prices.table.size();
            age = std::chrono::steady_clock::now() - prices.changed;
        }
        char summary[128];
        if (age > STALE_AFTER) {
            std::snprintf(summary, sizeof summary, "prices stale: no change for %.0fs", age.count());
            st.set(Status::Warn, summary);
        } else {
            std::snprintf(summary, sizeof summary, "%zu prices, changed %.0fs ago", count, age.count());
            st.set(Status::Ok, summary);
        }
        st.field("symbols", std::to_string(count));  // any JSON value
        st.field("age_secs", std::to_string(std::lround(age.count())));
    });
    // [/doc]

    return server;
}
