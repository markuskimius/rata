// Ask the example PRICES service for prices, change one, and read its
// status. docs/develop/cpp/rmp.md walks through it. RATA must name the rata
// install that runs PRICES.
//
//     ./prices_client                  connect by name, from $RATA
//     ./prices_client --yes            also confirm warnings
//     ./prices_client --direct PORT    build the options by hand
#include "rata.hpp"

#include "json_lite.hpp"

#include <cstdlib>
#include <fstream>
#include <iostream>
#include <map>
#include <string>
#include <vector>

using namespace rata::rmp;

namespace {

// [doc: connect]
// Connect to PRICES with its settings from the rata install in $RATA:
// host, port, TLS, and the secret to prove.
Client connect_by_name() { return Client::connect_service("PRICES"); }
// [/doc]

// [doc: connect-direct]
// A client proves the first secret in a .secret file: its first line that
// isn't blank or a # comment.
std::string first_secret(const std::string& path) {
    std::ifstream f(path);
    for (std::string line; std::getline(f, line);) {
        size_t start = line.find_first_not_of(" \t\r");
        if (start == std::string::npos || line[start] == '#') continue;
        return line.substr(start, line.find_last_not_of(" \t\r") + 1 - start);
    }
    throw Error("invalid_argument", "no secret in " + path);
}

// The same connection, with the options written out.
Client connect_direct(uint16_t port) {
    const char* rata = std::getenv("RATA");
    if (!rata) throw Error("invalid_argument", "RATA is not set");
    std::string root = rata;
    ClientOptions opts("localhost", port);
    opts.trust_default(root + "/work/public")  // the OS's authorities, plus this install's ca.crt
        .secret(first_secret(root + "/work/private/prices.secret"))
        .timeouts(0, 5000);  // the reply timeout, in ms; 0 keeps the default
    return Client::connect(opts);
}
// [/doc]

// [doc: price]
void print_issues(const std::string& what, const std::vector<Issue>& issues) {
    for (const Issue& i : issues)
        std::cout << what << ": " << name(i.level) << ": " << i.message << " ("
                  << i.code << ")\n";
}

void show_price(Client& client, const std::string& symbol) {
    Reply reply = client.request("price", json::quote(symbol));  // AAPL as JSON: "AAPL"
    if (reply.status() == Status::Ok)
        std::cout << symbol << ": " << json::number_text(*json::number(json::field(reply.content(), "price")))
                  << "\n";
    else
        print_issues(symbol, reply.issues());
}
// [/doc]

// [doc: set]
bool set_price(Client& client, const std::string& symbol, double price, bool confirmed) {
    std::string content = "{\"symbol\":" + json::quote(symbol) + ",\"price\":" + json::number_text(price) + "}";
    Reply reply = client.request("set", content);
    if (reply.status() == Status::Warn) {
        // Not carried out. If the user agrees, send it again, ignoring the warnings.
        print_issues(symbol, reply.issues());
        if (!confirmed) return false;
        std::vector<std::string> ignore;
        for (const Issue& i : reply.issues()) ignore.push_back(i.code);
        reply = client.request("set", content, ignore);
    }
    if (reply.status() != Status::Ok) {
        print_issues(symbol, reply.issues());
        return false;
    }
    std::cout << symbol << ": set to " << json::number_text(*json::number(json::field(reply.content(), "price")))
              << "\n";
    return true;
}
// [/doc]

// [doc: pipeline]
// Send every request first, then read the replies. They may come back in
// any order, so each request gets its own id: the symbol.
void show_prices(Client& client, const std::vector<std::string>& symbols) {
    for (const std::string& symbol : symbols) client.send("price", symbol, json::quote(symbol));
    std::map<std::string, std::string> prices;
    for (size_t n = 0; n < symbols.size(); n++) {
        Reply reply = client.recv();
        std::optional<double> price = json::number(json::field(reply.content(), "price"));
        prices[std::string(reply.id().value_or(""))] = price ? json::number_text(*price) : "none";
    }
    for (size_t n = 0; n < symbols.size(); n++)
        std::cout << (n ? ", " : "") << symbols[n] << " " << prices[symbols[n]];
    std::cout << "\n";
}
// [/doc]

// [doc: status]
void show_status(Client& client) {
    Result<ServiceStatus> st = client.try_status();
    if (!st) {
        if (st.error->code() != "unknown_topic") throw *st.error;
        std::cout << "PRICES has no status topic\n";
        return;
    }
    std::cout << "status: " << name(st.value->level) << " " << st.value->summary << " "
              << st.value->fields_json << "\n";
}
// [/doc]

// [doc: node]
// Which node's copy of PRICES answers, in a cluster.
void show_node(const Client& client) {
    if (auto n = client.node()) {
        std::cout << "PRICES on " << n->node << " (" << n->state << ", epoch " << n->epoch << ")\n";
    } else {
        std::cout << "PRICES isn't in a cluster\n";
    }
}
// [/doc]

}  // namespace

// [doc: main]
int main(int argc, char** argv) {
    std::vector<std::string> args(argv + 1, argv + argc);
    bool confirmed = false;
    int direct = 0;
    for (size_t i = 0; i < args.size(); i++) {
        if (args[i] == "--yes") confirmed = true;
        if (args[i] == "--direct" && i + 1 < args.size()) direct = std::atoi(args[++i].c_str());
    }
    try {
        Client client = direct ? connect_direct(static_cast<uint16_t>(direct)) : connect_by_name();
        show_node(client);
        show_price(client, "AAPL");
        show_price(client, "XYZ");
        set_price(client, "AAPL", 250.0, confirmed);
        show_prices(client, {"AAPL", "MSFT", "NVDA"});
        std::cout << "report: " << client.request("report").content().value_or("") << "\n";
        show_status(client);
    } catch (const Error& e) {
        std::cerr << "PRICES: " << e.message() << " (" << e.code() << ")\n";
        return 1;
    }
    return 0;
}
// [/doc]
