// PRICES: an example RMP service that keeps a table of prices.
//
// docs/develop/languages/cpp.md walks through it. Run it under rata (see "Running under
// rata" there), or by hand with RATA set to a rata install whose
// service.toml has a PRICES service with a port:
//
//     ./prices_server
#include "prices.hpp"

#include <chrono>
#include <csignal>
#include <iostream>
#include <thread>

using namespace rata::rmp;

// [doc: main]
namespace {
volatile std::sig_atomic_t stopping = 0;
}

extern "C" void on_stop(int) { stopping = 1; }

int main() {
    std::signal(SIGTERM, on_stop);  // `rata stop` on Unix
    std::signal(SIGINT, on_stop);   // Ctrl-C
#ifdef SIGBREAK
    std::signal(SIGBREAK, on_stop);  // `rata stop` on Windows
#endif
    Prices prices;  // declared first, so it outlives the server
    try {
        Server server = make_server(ServerOptions::for_service("PRICES"), prices);  // settings from $RATA
        server.start();
        std::cout << "PRICES serving on port " << server.port() << std::endl;  // endl flushes: the log is a file
        while (!stopping) std::this_thread::sleep_for(std::chrono::milliseconds(200));
    } catch (const Error& e) {
        std::cerr << "PRICES: " << e.what() << "\n";
        return 1;
    }  // the server stops here: clients get an abort with `shutdown`
    std::cout << "PRICES stopped" << std::endl;
    return 0;
}
// [/doc]
