// The program of docs/develop/cpp/cluster.md: this node of a cluster, as a
// program sees it, in the rata install in $RATA.
//
//     ./node                        this node's state, and every node's
//     ./node where SERVICE          where SERVICE runs on each node
//     ./node watch SERVICE [N]      print each change of state (N of them)
//     ./node fail SERVICE REASON    report a failure only a failover fixes
//     ./node failover [--force]     fail over, as `rata failover` does
//
// Exit code: 0, or 1 if the monitor refused or couldn't be reached.
#include <cctype>
#include <cstdint>
#include <iostream>
#include <limits>
#include <string>
#include <vector>

#include "json_lite.hpp"
#include "rata.hpp"

// [doc: state]
// The string at `key` in a JSON object ("" if none).
std::string text(std::optional<std::string_view> json, std::string_view key) {
    return json::string(json::field(json, key)).value_or("");
}

// This node's state, and every node of the cluster.
void show(const rata::Install& install) {
    std::string st = install.node_state();
    std::cout << text(st, "node") << " is " << text(st, "state") << " (epoch "
              << static_cast<uint64_t>(json::number(json::field(st, "epoch")).value_or(0)) << ", "
              << text(st, "phase") << ")\n";
    // What `rata node --json` prints: this node, and a row per node.
    std::string doc = install.node_document();
    auto nodes = json::field(doc, "nodes");
    for (size_t k = 0; auto row = json::item(nodes, k); k++) {
        std::string role = text(row, "default_role");
        for (char& c : role) c = static_cast<char>(std::toupper(static_cast<unsigned char>(c)));
        std::cout << "  " << text(row, "node") << " " << text(row, "state") << " DEFAULT_" << role << "\n";
    }
}
// [/doc]

// [doc: where]
// Where a service runs on each node: its host and port.
void where(const rata::Install& install, const std::string& service) {
    std::string doc = install.node_document();
    auto nodes = json::field(doc, "nodes");
    if (!json::item(nodes, 0)) std::cout << "not in a cluster\n";
    for (size_t k = 0; auto row = json::item(nodes, k); k++) {
        std::string name = text(row, "node");
        if (auto place = install.node_service_on(name, service)) {
            std::cout << name << ": " << place->host << ":" << place->port << "\n";
        } else {
            std::cout << name << ": not there\n";
        }
    }
}
// [/doc]

// [doc: watch]
// Print each new state of the node (`states` of them), as `service`; a
// service with `state = "ack"` says it is ready each time.
void watch(rata::Install& install, const std::string& service, uint64_t states) {
    uint64_t seq = 0, seen = 0;
    std::string last;
    while (seen < states) {
        // At once the first time (seq 0), then when the document changes;
        // after a minute without a change, the same document again.
        std::string doc = install.node_wait(seq, service, 60000);
        auto now = static_cast<uint64_t>(json::number(json::field(doc, "seq")).value_or(0));
        if (now == seq) continue;
        seq = now;
        if (json::field(doc, "ack") == "true") install.node_ack(service, seq);
        // The document also changes within a state (during a failover,
        // say): print only new states.
        std::string state = text(doc, "state");
        if (state != last) {
            last = state;
            seen++;
            std::string role = json::string(json::field(doc, "role")).value_or("none");  // null: none
            std::cout << text(doc, "node") << " is " << state << " (role " << role << "): " << text(doc, "reason")
                      << std::endl;
        }
    }
}
// [/doc]

// [doc: fail]
// Report a failure that only a failover fixes, and say what the monitor
// did: `failover` (the primary hands over to the secondary), `alert` (a
// primary with no secondary to hand over to stays PRIMARY), `failed` (any
// other node goes to FAILED), or `none` (already stopped or failed).
void fail(rata::Install& install, const std::string& service, const std::string& reason) {
    std::string done = install.node_report_failure(service, reason);
    std::cout << "reported: " << text(done, "action") << "\n";
}
// [/doc]

// [doc: failover]
// Fail over, as `rata failover [--force]`. A warning (such as a secondary
// that isn't ready) stops it unless `force`.
void failover(rata::Install& install, bool force) {
    try {
        std::string doc = install.node_failover(force, "node example");
        std::cout << "the primary is " << json::string(json::field(doc, "primary")).value_or("this node") << "\n";
    } catch (const rata::Error& e) {
        if (!e.warning()) throw;
        std::cout << "stopped by a warning: " << e.message() << "; --force goes ahead\n";
    }
}
// [/doc]

// N, as `watch` takes it: 1 if it isn't a number.
static uint64_t count(const std::string& text) {
    if (text.empty() || text.find_first_not_of("0123456789") != std::string::npos) return 1;
    return std::stoull(text);
}

int main(int argc, char** argv) {
    std::vector<std::string> a(argv + 1, argv + argc);
    try {
        rata::Install install = rata::Install::open();
        if (a.empty()) {
            show(install);
        } else if (a.size() == 2 && a[0] == "where") {
            where(install, a[1]);
        } else if ((a.size() == 2 || a.size() == 3) && a[0] == "watch") {
            watch(install, a[1], a.size() == 3 ? count(a[2]) : std::numeric_limits<uint64_t>::max());
        } else if (a.size() == 3 && a[0] == "fail") {
            fail(install, a[1], a[2]);
        } else if (a.size() == 1 && a[0] == "failover") {
            failover(install, false);
        } else if (a.size() == 2 && a[0] == "failover" && a[1] == "--force") {
            failover(install, true);
        } else {
            std::cerr << "usage: node [where SERVICE | watch SERVICE [N] | fail SERVICE REASON | failover [--force]]\n";
        }
    } catch (const rata::Error& e) {
        std::cerr << e.what() << "\n";
        return 1;
    }
    return 0;
}
