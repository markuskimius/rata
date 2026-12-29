// rata.hpp, against the scratch install in $RATA that tests/examples.rs
// sets up: services WEB, IDLE (explicit_start), and RATA_MONITOR, a remote
// service FAR, and jobs OK, FAIL, and SLOW. Exits 0 if every check passes.
#include "rata.hpp"

#include <cstdlib>
#include <iostream>
#include <string>

static int failures = 0;

#define CHECK(cond)                                                               \
    do {                                                                          \
        if (!(cond)) {                                                            \
            std::cerr << __FILE__ << ":" << __LINE__ << ": failed: " #cond "\n";  \
            failures++;                                                           \
        }                                                                         \
    } while (0)

// The code of the rata::Error that `f` throws, or "" if it throws none.
template <typename F>
std::string code_of(F f) {
    try {
        f();
    } catch (const rata::Error& e) {
        return e.code();
    }
    return "";
}

static bool contains(const std::string& s, const std::string& part) { return s.find(part) != std::string::npos; }

static void install() {
    CHECK(code_of([] { rata::Install::open("relative/path"); }) == "rata_invalid");
    rata::Install install = rata::Install::open();
    std::string root = std::getenv("RATA");
    CHECK(install.root() == root);
    CHECK(install.path(rata::Path::Log) == root + "/work/log");

    auto services = install.services();
    CHECK(services.size() == 3);
    rata::Service web = install.service("Web");
    CHECK(web.name == "WEB" && web.description == "Web server" && !web.start.empty());
    CHECK(code_of([&] { install.service("NOPE"); }) == "unknown_service");
    CHECK(code_of([&] { install.service("FAR"); }) == "remote_service");
    CHECK(install.remotes().size() == 1);
    CHECK(install.remote("far").has_value() && install.remote("far")->port == 7767);
    CHECK(!install.remote("WEB").has_value());

    rata::Report r = install.start({"idle"});
    CHECK(r.ok && r.entries.size() == 1 && r.entries[0].outcome == rata::Outcome::Started);
    CHECK(r.entries[0].pid > 0 && r.entries[0].log.has_value());
    auto st = install.status({"IDLE"});
    CHECK(st.size() == 1 && st[0].state == rata::State::Running && st[0].uptime_secs.has_value());
    CHECK(contains(install.status_document({"idle"}), "\"state\":\"running\""));
    r = install.restart({"idle"}, false, 5);
    CHECK(r.ok && r.entries.size() == 2 && r.entries[0].action == "stop" && r.entries[1].action == "start");
    r = install.stop({"idle"});
    CHECK(r.ok && r.entries[0].outcome == rata::Outcome::Stopped);
    CHECK(code_of([&] { install.start({"x"}); }) == "unknown_service");

    rata::Level level = install.mon_level();
    std::string doc = install.mon_document();
    CHECK(contains(doc, "\"version\":1"));
    CHECK(contains(doc, std::string("\"level\":\"") + rata::name(level) + "\""));
    CHECK(contains(install.job_document({"ok"}), "\"name\":\"OK\""));

    CHECK(!install.job_start("SLOW").has_value());
    CHECK(code_of([&] { install.job_start("slow"); }) == "job_running");
    CHECK(install.job_stop("slow"));
    CHECK(!install.job_stop("slow"));
    CHECK(install.job_start("OK", true) == 0);
    CHECK(code_of([&] { install.job_stop("NOPE"); }) == "unknown_job");
}

static void node() {
    rata::Install install = rata::Install::open();
    std::string st = install.node_state();
    CHECK(contains(st, "\"state\":\"PRIMARY\"") && contains(st, "\"epoch\":0"));
    CHECK(contains(install.node_document(), "\"nodes\":[]"));
    std::string w = install.node_wait(0, "WEB", 100);
    CHECK(contains(w, "\"ack\":false") && contains(w, "\"deadline_ms\":0"));
    CHECK(contains(install.node_wait(0), "\"state\":\"PRIMARY\""));
    CHECK(!install.node_service_on("NY1", "WEB").has_value());
    CHECK(code_of([&] { install.node_ack("WEB", 1, {{"replication_lag", "4 s behind"}}); }) == "not_in_cluster");
    CHECK(code_of([&] { install.node_report_failure("WEB", "disk gone"); }) == "not_in_cluster");
    CHECK(code_of([&] { install.node_start("primary", true); }) == "not_in_cluster");
    CHECK(code_of([&] { install.node_start("boss"); }) == "invalid_argument");
    CHECK(code_of([&] { install.node_stop(true); }) == "not_in_cluster");
    CHECK(code_of([&] { install.node_promote(); }) == "not_in_cluster");
    try {
        install.node_failover(true, "test");
        CHECK(false);
    } catch (const rata::Error& e) {
        CHECK(e.code() == "not_in_cluster" && !e.warning());
    }
    // Every state a status reports.
    for (rata::State s : {rata::State::Stopped, rata::State::Running, rata::State::Held, rata::State::Crashed}) {
        CHECK(static_cast<int>(s) >= RATA_STATE_STOPPED && static_cast<int>(s) <= RATA_STATE_CRASHED);
    }
}

static void rex() {
    rata::rex::Env env;
    env.set("xs", "[1, 2, 3]").define("const total = reduce(xs, 0, fn(a, x) { a + x });");
    CHECK(env.eval("total * 2") == "12");
    CHECK(env.render("n = {{ total }}\n") == "n = 6\n");
    try {
        env.eval("total +\n  \"x\"", "calc");
        CHECK(false);
    } catch (const rata::Error& e) {
        CHECK(e.code() == "rex.type.operand" && e.source() == "calc" && e.line() == 1 && e.column() == 1);
        CHECK(contains(e.what(), "calc:1:1: "));
    }
    env.system_functions(false);
    CHECK(code_of([&] { env.eval("os()"); }) == "rex.name.unknown");
    CHECK(code_of([&] { env.limit(rata::rex::Limit::Depth, 1ull << 40); }) == "invalid_argument");
}

static void datetimes() {
    std::string now = rata::datetime::now();
    CHECK(now.size() == RATA_DATETIME_LEN);
    rata::datetime::Parsed p = rata::datetime::parse(rata::datetime::format(1798000000, 7));
    CHECK(p.unix_secs == 1798000000 && p.nanos == 7);
    CHECK(code_of([] { rata::datetime::parse("noon"); }) == "invalid_datetime");
}

int main() {
    CHECK(std::string(rata::version()) == RATA_VERSION_STRING);
    CHECK(rata::abi_version() == RATA_ABI_VERSION);
    try {
        install();
        node();
        rex();
        datetimes();
    } catch (const rata::Error& e) {
        std::cerr << "unexpected: " << e.what() << "\n";
        return 1;
    }
    if (failures) std::cerr << failures << " failed checks\n";
    return failures ? 1 : 0;
}
