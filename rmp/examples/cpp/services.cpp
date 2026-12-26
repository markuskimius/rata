// The program of docs/develop/cpp/install-and-services.md: list the
// services of the rata install in $RATA and whether each is running, or
// start, stop, or restart one, as rata's own commands do.
//
//     ./services                    every service, and its state
//     ./services start NAME         or stop, or restart
//
// Exit code: 0 if all went well; 1 if not.
#include <iomanip>
#include <iostream>
#include <string>

#include "rata.hpp"

// [doc: list]
// The services in service.toml: the ones rata runs, then remote ones.
void list(const rata::Install& install) {
    std::cout << "install " << install.root() << "\n";
    for (const rata::Service& svc : install.services()) {
        std::cout << "  " << std::left << std::setw(14) << svc.name << " " << svc.description.value_or("");
        if (svc.port > 0) std::cout << " [port " << svc.port << "]";
        if (svc.explicit_start) std::cout << " [started only by name]";
        std::cout << "\n";
    }
    for (const rata::Remote& r : install.remotes()) {
        std::cout << "  " << std::left << std::setw(14) << r.name << " [remote, " << r.host << ":" << r.port
                  << "]\n";
    }
}
// [/doc]

// [doc: status]
// Whether each service is running: from the processes, as `rata status`.
void status(const rata::Install& install) {
    for (const rata::ServiceState& s : install.status()) {  // every service
        std::cout << std::left << std::setw(14) << s.name << " ";
        if (s.state == rata::State::Running) {
            std::cout << "running  pid " << s.pids.front() << ", up " << s.uptime_secs.value_or(0) << "s\n";
        } else {
            std::cout << "stopped\n";
        }
    }
}
// [/doc]

// [doc: act]
// Start, stop, or restart one service, as `rata start NAME` does.
bool act(rata::Install& install, const std::string& action, const std::string& name) {
    rata::Report report = action == "start" ? install.start({name})
                          : action == "stop" ? install.stop({name})
                                             : install.restart({name});
    for (const rata::ReportEntry& e : report.entries) {
        std::cout << e.action << " " << e.name << ": " << e.message << "\n";
    }
    return report.ok;
}
// [/doc]

// [doc: main]
int main(int argc, char** argv) {
    try {
        rata::Install install = rata::Install::open();  // the install in $RATA
        if (argc == 3) return act(install, argv[1], argv[2]) ? 0 : 1;
        list(install);
        status(install);
    } catch (const rata::Error& e) {  // nothing was done
        std::cerr << e.what() << "\n";
        return 1;
    }
    return 0;
}
// [/doc]
