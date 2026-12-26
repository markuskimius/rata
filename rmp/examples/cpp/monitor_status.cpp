// The first program of docs/develop/cpp/getting-started.md: ask a service
// of the rata install in $RATA for its status, and print it.
//
//     ./monitor_status [SERVICE]    RATA_MONITOR if no service is named
//     ./monitor_status --version
//
// Exit code: 0 if the service answered, whatever its level; 1 if it
// couldn't ask (no RATA, an unknown name, no connection).
// [doc: main]
#include <iostream>
#include <string>

#include "rata_rmp.hpp"

using namespace rata::rmp;

int main(int argc, char** argv) {
    std::string service = argc > 1 ? argv[1] : "RATA_MONITOR";
    if (service == "--version") {
        // The header's version, which the program was built with, and the
        // library's, which it runs with.
        std::cout << "built with " << RATA_RMP_VERSION_STRING << ", running " << version() << "\n";
        return 0;
    }

    try {
        // Connect by name: the host, port, TLS, and secret come from the
        // settings `rata install` wrote in $RATA.
        Client client = Client::connect_service(service);
        // Ask for its status: a level (ok, warn, or error) and a summary.
        ServiceStatus st = client.status();
        std::cout << service << ": " << name(st.level) << "  " << st.summary << "\n";
    } catch (const Error& e) {
        std::cerr << service << ": " << e.message() << " (" << e.code() << ")\n";
        return 1;
    }
    return 0;
}
// [/doc]
