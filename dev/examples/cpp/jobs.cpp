// The program of docs/develop/cpp/monitor-and-jobs.md: show the health of
// the rata install in $RATA, as the monitor judges it, and its jobs; or run
// a job and wait for it, or stop one.
//
//     ./jobs                 the system's level, and the jobs'
//     ./jobs run NAME        run a job, wait, and exit with its exit code
//     ./jobs stop NAME       stop a job's run
//
// Exit code: as said, or 1 if something failed.
#include <ctime>
#include <iostream>
#include <string>

#include "json_lite.hpp"
#include "rata.hpp"

// [doc: monitor]
// The system's level, and the summary from the monitor's document.
void monitor(const rata::Install& install) {
    rata::Level level = install.mon_level();
    std::string doc = install.mon_document();  // `rata mon --json`
    std::cout << "system: " << rata::name(level) << "  " << json::string(json::field(doc, "summary")).value_or("")
              << "\n";

    // The newest sample's time, a rata datetime (null if there is none).
    if (auto when = json::string(json::field(doc, "time"))) {
        rata::datetime::Parsed t = rata::datetime::parse(*when);
        std::cout << "sampled: " << *when << " (" << std::time(nullptr) - t.unix_secs << "s ago)\n";
    }
}
// [/doc]

// [doc: jobs]
// The jobs' level and summary, from `rata job --json`'s document.
void jobs(const rata::Install& install) {
    std::string doc = install.job_document();
    std::cout << "jobs: " << json::string(json::field(doc, "level")).value_or("") << "  "
              << json::string(json::field(doc, "summary")).value_or("") << "\n";
}
// [/doc]

// [doc: run]
// Run a job, as `rata job start --wait` does, and exit with its exit code.
int run(rata::Install& install, const std::string& name) {
    int64_t exit_code = install.job_start(name, true).value_or(0);
    std::cout << name << " exited " << exit_code << "\n";
    return static_cast<int>(exit_code & 0xff);
}
// [/doc]

// [doc: stop]
// Stop a job's run, if one is going.
void stop(rata::Install& install, const std::string& name) {
    std::cout << name << ": " << (install.job_stop(name) ? "stopped" : "not running") << "\n";
}
// [/doc]

int main(int argc, char** argv) {
    try {
        rata::Install install = rata::Install::open();
        std::string what = argc == 3 ? argv[1] : "";
        if (what == "run") return run(install, argv[2]);
        if (what == "stop") {
            stop(install, argv[2]);
        } else {
            monitor(install);
            jobs(install);
        }
    } catch (const rata::Error& e) {
        std::cerr << e.what() << "\n";
        return 1;
    }
    return 0;
}
