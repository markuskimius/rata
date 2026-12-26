// The PRICES example service: its state and its topics. prices_server.cpp
// runs it under rata; test_prices.cpp tests it in-process.
#ifndef PRICES_HPP
#define PRICES_HPP

#include "rata_rmp.hpp"

#include <chrono>
#include <map>
#include <mutex>
#include <string>

// Seconds without a change before `status` warns.
constexpr std::chrono::seconds STALE_AFTER{60};

// [doc: state]
// The service's state. Handlers run on several threads at once, so every
// use of it holds the lock.
struct Prices {
    std::mutex lock;
    std::map<std::string, double> table{{"AAPL", 187.5}, {"MSFT", 410.25}, {"NVDA", 129.0}};
    std::chrono::steady_clock::time_point changed = std::chrono::steady_clock::now();
};
// [/doc]

// The PRICES server with its topics, not yet started. `prices` must
// outlive it.
rata::rmp::Server make_server(rata::rmp::ServerOptions&& options, Prices& prices);

#endif
