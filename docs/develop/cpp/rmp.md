# 55. RMP in C++

<!-- nav -->
[← 54. Evaluating REX](rex.md) · [Contents](../../README.md) · [56. Getting started with Python →](../python/getting-started.md)
<!-- /nav -->

RMP, the rata messaging protocol, is one of librata's features, and
`rata.hpp` gives it to C++, in `namespace rata::rmp`: a header-only C++17 wrapper over the C library ([the C
chapter](../c/rmp.md)), with RAII objects, lambdas for handlers, and
exceptions for errors. It has the same client and server, TLS, and
secrets as rata itself. [Getting started with C++](getting-started.md)
installs the library and builds a first program with it. This chapter
builds the PRICES example service and its client; the chapters of
[RMP in depth](../rmp/prices.md) explain the ideas behind each
section, and each section here links to its chapter there.

The complete programs are in [dev/examples/cpp](../../../dev/examples/cpp):
`quickstart.cpp`, `prices.cpp` (the service's topics),
`prices_server.cpp`, `prices_client.cpp`, and `test_prices.cpp`. To
build them, as [Getting started](getting-started.md#building) shows, with
`-pthread`:

```sh
cd dev/examples/cpp
export PKG_CONFIG_PATH=/opt/rata-dev/lib/pkgconfig
c++ -std=c++17 prices.cpp prices_server.cpp -pthread $(pkg-config --cflags --libs rata_static) -o prices_server
c++ -std=c++17 prices_client.cpp $(pkg-config --cflags --libs rata_static) -o prices_client
```

## A first service

A service with one topic, run by hand:

<!-- example: dev/examples/cpp/quickstart.cpp#server -->
```cpp
#include "rata.hpp"
using namespace rata::rmp;

// Content is JSON text. A name arrives as a string, "world" with its
// quotes, so the reply goes inside them: "hello, world".
Server serve(uint16_t port) {
    Server server(ServerOptions("HELLO").listen("127.0.0.1:" + std::to_string(port)));
    server.topic("hello", [](const Request& req, Response& res) {
        std::string_view name = req.content().value_or("");
        if (name.empty() || name[0] != '"') {
            res.error("invalid_content", "send a name");
            return;
        }
        res.ok("\"hello, " + std::string(name.substr(1)));
    });
    server.start();  // serves on its own threads until the server is destroyed
    return server;
}
```

And a client for it:

<!-- example: dev/examples/cpp/quickstart.cpp#client -->
```cpp
Client client = Client::connect(ClientOptions("127.0.0.1", port));
Reply reply = client.request("hello", "\"world\"");
if (reply.status() == Status::Ok) std::cout << "ok " << *reply.content() << "\n";  // ok "hello, world"
```

Content is **JSON text**, both ways: the client sends `"\"world\""`, a
JSON string, and the reply's content is `"hello, world"`, quotes and all.
The library checks that it is valid JSON, and leaves reading and writing
it to you, with whatever JSON library you like. The PRICES examples carry
a small reader, [json_lite.hpp](../../../dev/examples/cpp/json_lite.hpp), so
they need nothing else; it is not part of the library.

Everything is in `namespace rata::rmp`. A call that fails throws
`rata::rmp::Error`, with `code()` (one of the codes in [the
guide](../../reference/rmp-errors.md), or `invalid_argument`) and
`message()`. `try_connect`, `try_request`, and `try_status` return a
`Result` instead (`value` or `error`, and `true` if it has a value), for
code that avoids exceptions.

The rest of this chapter builds something closer to a real service.

## Connecting

([The ideas](../rmp/connecting.md).) By name, with the settings `rata
install` wrote for PRICES:

<!-- example: dev/examples/cpp/prices_client.cpp#connect -->
```cpp
// Connect to PRICES with its settings from the rata install in $RATA:
// host, port, TLS, and the secret to prove.
Client connect_by_name() { return Client::connect_service("PRICES"); }
```

Directly, with the options written out. This connects to the same
service; the TLS and secret settings are what connecting by name would
have used:

<!-- example: dev/examples/cpp/prices_client.cpp#connect-direct -->
```cpp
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
```

`ClientOptions(host, port)` starts with no TLS and no secret. Its setters
return the options, so they chain: `trust_default(own_dir)` (TLS,
trusting the system's authorities and `ca.crt` in `own_dir`, which may be
left out), `trust_file(ca_file)` (TLS, trusting only that file's
authorities), `plain()`, `secret(text)` (the secret's text, `rmp1_…`),
`timeouts(connect_ms, request_ms)` (5000 and 10000; 0 keeps a value), and
`partition(letter)` (for generated ids).

A `Client` closes its connection when it is destroyed; it can be moved,
not copied. Use a client from one thread at a time.

## Sending requests

([The ideas](../rmp/sending-requests.md).) `request(topic, content,
ignore)` sends a request and waits for its reply. `content` is JSON text
(leave it out to send none); `ignore` is a list of warning codes.

<!-- example: dev/examples/cpp/prices_client.cpp#price -->
```cpp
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
```

A `Reply` has `status()` (`Status::Ok`, `Warn`, or `Error`), `content()`
(the JSON text, as a `std::optional<std::string_view>`; empty if there is
none), `issues()` (a list of `Issue`: `level`, `code`, `message`,
`detail_json`), `topic()`, and `id()`. The views point into the reply:
copy what must outlive it.

To have several requests in flight, `send` them, then `recv` the replies,
which come back in any order. Each request gets an id of its own; here,
the symbol:

<!-- example: dev/examples/cpp/prices_client.cpp#pipeline -->
```cpp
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
```

Anything that keeps a request from getting a reply (no connection, a
wrong secret, a timeout, the service stopping) throws `Error`, whose
`code()` is one of those in [Errors a client sees](../../reference/rmp-errors.md).
Replies with status `warn` or `error` are not exceptions: they are
answers. The client's `main`:

<!-- example: dev/examples/cpp/prices_client.cpp#main -->
```cpp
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
```

## Serving topics

([The ideas](../rmp/serving-topics.md).) The service's state, which every
handler shares, has its own lock, because handlers run on several threads
at once:

<!-- example: dev/examples/cpp/prices.hpp#state -->
```cpp
// The service's state. Handlers run on several threads at once, so every
// use of it holds the lock.
struct Prices {
    std::mutex lock;
    std::map<std::string, double> table{{"AAPL", 187.5}, {"MSFT", 410.25}, {"NVDA", 129.0}};
    std::chrono::steady_clock::time_point changed = std::chrono::steady_clock::now();
};
```

A `Server` takes `ServerOptions`. In the service, they come from `rata
install`'s settings, by name (`ServerOptions::for_service("PRICES")`, see
[Running under rata](#running-under-rata)); in tests, they are written out
(`ServerOptions("PRICES")`, then `listen(addr)`). The server takes the
options over:

<!-- example: dev/examples/cpp/prices.cpp#server -->
```cpp
options.program("prices-example 1.0");  // what `info` reports as the program
Server server(options);                 // takes over the options
```

`server.topic(name, handler, slow)` registers a handler: any callable
taking a `const Request&` (`content()`, `id()`, `ignored(code)`,
`secret()`: the name of the secret file the client proved) and a
`Response&`, which it answers with `ok(json)` (or `ok()` for no content)
or `error(code, message, detail_json)`. A lambda capturing the state by
reference is the usual way; the state must outlive the server.

<!-- example: dev/examples/cpp/prices.cpp#price -->
```cpp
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
```

- A handler that answers nothing answers `ok` with no content.
- An exception in a handler becomes a `handler_failed` reply with the
  exception's `what()`, and the server goes on. So does content or a
  detail that isn't valid JSON.

`server.start()` listens and returns; the server runs on its own threads
until `server.stop()`, or until it is destroyed; either stops it and waits
for its handlers (a stopped server can't start again). Register every
topic before starting (afterwards, it throws `invalid_argument`).
`options.program("prices-example 1.0")` sets what `info` reports as the
program; by default it is `rata-dev X.Y.Z (c)`, the library's version.

## Warnings and errors

([The ideas](../rmp/warnings-and-errors.md).) The `Response` is the checks
helper: add each problem with `res.warn(code, message)` or
`res.error(code, message)`, then go ahead only if `res.proceed()` (no
errors, and the client ignored every warning). The library replies with
every error, and every warning the client didn't ignore.

<!-- example: dev/examples/cpp/prices.cpp#set -->
```cpp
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
```

The client shows the warnings and, if the user agrees, sends the request
again with their codes in `ignore`:

<!-- example: dev/examples/cpp/prices_client.cpp#set -->
```cpp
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
```

## Slow work

([The ideas](../rmp/slow-work.md).) One network thread reads every
connection, and runs a handler there unless it is registered slow
(`server.topic(name, handler, true)`); slow handlers run on a pool of
worker threads (2 by default; `ServerOptions::workers(n)` to change it).
A fast handler that waits holds up every client of the service, so
register anything that waits as slow:

<!-- example: dev/examples/cpp/prices.cpp#report -->
```cpp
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
```

## Status

([The ideas](../rmp/status.md).) `server.status(handler, slow)` registers
the status handler. It gets a `StatusResponse&`, which starts at
`Status::Ok` with an empty summary: `set(level, summary)` sets both, and
`field(name, json)` adds a field of the service's own, as JSON text. Both
return the response, so they chain.

<!-- example: dev/examples/cpp/prices.cpp#status -->
```cpp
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
```

`field` throws `Error` (`invalid_content`) for a value that isn't JSON,
and `set` (`invalid_argument`) for a summary that isn't UTF-8; uncaught,
like any exception in the handler, that gives the client
`handler_failed`.

`client.status()` returns the `ServiceStatus` (`level`, `summary`, and
`fields_json`, a JSON object), or throws `Error`: `unknown_topic` if the
service has no `status` topic, `invalid_status` if its answer has no
valid level. `try_status()` returns a `Result` instead. `name(level)`
gives a `Status`'s name (`ok`, `warn`, or `error`), and `name(issue.level)`
a `Level`'s:

<!-- example: dev/examples/cpp/prices_client.cpp#status -->
```cpp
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
```

## TLS and secrets

([The ideas](../../rmp/tls-and-secrets.md).) By name, both come from `rata
install`'s settings, on both ends. Written out:

- Client: `ClientOptions::trust_default(own_dir)` trusts the system's
  authorities and `ca.crt` in `own_dir`; `trust_file("/path/ca.crt")`
  trusts only that file's; with neither, or after `plain()`, there is no
  TLS. `secret(text)` takes the secret's text (the first one in the file;
  see `first_secret` under [Connecting](#connecting)).
- Server: `ServerOptions::tls_files(cert_file, key_file)` (PEM files) and
  `secret(name, text)`, once per secret accepted; `name` is what
  `req.secret()` reports.
- `rmp_new_secret(buf, len)`, from the C interface, writes a new secret's
  text (at least 49 bytes).

## Testing

([The ideas](../rmp/testing.md).) `test_prices.cpp` starts the server for
each test, on a free port with no TLS or secret, and checks each topic
through a client:

<!-- example: dev/examples/cpp/test_prices.cpp#test -->
```cpp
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
```

```sh
cd dev/examples/cpp
c++ -std=c++17 prices.cpp test_prices.cpp -pthread $(pkg-config --cflags --libs rata_static) -o test_prices
./test_prices
```

`make_server` builds the server without starting it or reading `$RATA`,
which is what lets the tests run it with their own options and state. A
`Fixture`'s members are destroyed in reverse: the client, then the server
(which waits for its handlers), then the state.

## Running under rata

([The ideas](../rmp/running-under-rata.md).) The program takes its settings
by name, starts the server, and waits for `rata stop`:

<!-- example: dev/examples/cpp/prices_server.cpp#main -->
```cpp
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
```

A signal handler may only set a flag, so the main thread checks it every
200 ms. Leaving the `try` block destroys the server, which stops it.

In `$RATA/core/cfg/service.toml`, with the program copied to
`$RATA/bin`:

```toml
[[service]]
name   = "PRICES"
start  = "${RATA}/bin/prices_server"
port   = 7770
secret = "prices.secret"
```

Then `rata secret $RATA/core/private/prices.secret`, `rata install`, and
`rata start PRICES`. `rmp test PRICES status` and `rata status -v PRICES`
show its status:

```text
$ rata status -v PRICES
PRICES  running  20125
    match      /home/me/rata/bin/prices_server
    pid 20125  /home/me/rata/bin/prices_server
    log        work/log/PRICES_20261225_223756.0.log
    rmp        port 7770 on localhost; TLS; secret prices.secret
    status     OK     3 prices, changed 1s ago
```

- **stdout is a file** under rata (the service's log), so it is buffered:
  end a line you want to see now with `std::endl`, or flush.
- **The shared library** must be found without your shell's environment;
  see [Getting started with C++](getting-started.md).

## In a cluster

In a [cluster](../rmp/following-the-primary.md), a client connected by
name to a service with a `run_in`, such as PRICES with `run_in =
["primary"]`, follows the primary: `Client::connect_service` wants the
copy on the PRIMARY node and tries each node the service is on until one
says it is PRIMARY. `client.node()` says which answered, a `NodeInfo`
(`cluster`, `node`, `state`, `epoch`), or nothing when the server isn't
in a cluster:

<!-- example: dev/examples/cpp/prices_client.cpp#node -->
```cpp
// Which node's copy of PRICES answers, in a cluster.
void show_node(const Client& client) {
    if (auto n = client.node()) {
        std::cout << "PRICES on " << n->node << " (" << n->state << ", epoch " << n->epoch << ")\n";
    } else {
        std::cout << "PRICES isn't in a cluster\n";
    }
}
```

When the connection ends, or a request gets `not_primary`, the client
connects again at its next request: requests in flight fail and are
never sent again, and the next one waits up to the service's
`reconnect_timeout` (then `no_primary`). With options built by hand,
`ClientOptions::want` says which copy to connect to (`"primary"`,
`"local"`, the copy on this node whatever its state, or `"any"`), and
`.reconnect_timeout(ms)` turns reconnecting on.

A server whose options come from `ServerOptions::for_service` in a
cluster install follows its node's state, reports it to clients, and
refuses those that want the primary while its node isn't. A topic that
only the primary may serve says so with `server.primary_only`, once the
topic is added and before the server starts:

<!-- example: dev/examples/cpp/prices.cpp#primary-only -->
```cpp
// In a cluster, only the primary's copy changes prices: on any other
// node, `set` answers `not_primary`, and a client that follows the
// primary connects to it. Outside a cluster, this changes nothing.
server.primary_only("set");
```

## API summary

| | |
|---|---|
| `Client::connect(opts)`, `Client::connect_service(name)`, `Client::try_connect(opts)` | Connect directly, or by name from `$RATA` |
| `client.request(topic, json, {ignore…})`, `try_request(…)` | Send and wait: a `Reply` |
| `client.send(topic, id, json, {ignore…})`, `client.recv()` | Several in flight; replies in any order |
| `client.status()`, `try_status()` | The service's `ServiceStatus` |
| `client.node()` | In a cluster: the server's node, a `NodeInfo` (`cluster`, `node`, `state`, `epoch`); nothing outside a cluster |
| `reply.status()`, `content()`, `issues()`, `id()`, `topic()` | A reply |
| `ClientOptions(host, port)`, `.trust_default(dir)`, `.trust_file(ca)`, `.plain()`, `.secret(text)`, `.timeouts(c, r)`, `.partition(p)` | How to connect |
| `.want("primary")`, `.reconnect_timeout(ms)` | In a cluster: which node's copy; follow the primary |
| `Server(options)`, `server.start()`, `server.port()`, `server.stop()` | Run a server; stop, or destroying it, stops it |
| `server.topic(name, handler, slow = false)` | Register a handler: `(const Request&, Response&)` |
| `server.status(handler, slow = false)` | Register the status handler: `(StatusResponse&)` |
| `server.primary_only(topic)` | In a cluster: a topic only the primary serves |
| `ServerOptions(service)`, `ServerOptions::for_service(name)`, `.listen(addr)`, `.program(name)`, `.tls_files(cert, key)`, `.secret(name, text)`, `.limits(…)`, `.workers(n)`, `.busy_poll(on)`, `.handshake_timeout(ms)` | How to serve |
| `req.content()`, `id()`, `topic()`, `secret()`, `ignored(code)` | The request, in a handler |
| `res.warn(code, msg, detail)`, `res.error(…)`, `res.proceed()`, `res.ok(json)` | Collect problems; answer |
| `st.set(level, summary)`, `st.field(name, json)` | A status, in its handler |
| `ServiceStatus` (`level`, `summary`, `fields_json`) | A status a client got |
| `Error` (`code()`, `message()`; the same class as `rata::Error`), `Result<T>` (`value`, `error`) | Every failure |
| `name(Status)`, `name(Level)` | `"ok"`, `"warn"`, `"error"` |
| `rata::version()`, `RATA_VERSION_STRING` | The library's version, and the header's |

<!-- nav -->
[← 54. Evaluating REX](rex.md) · [Contents](../../README.md) · [56. Getting started with Python →](../python/getting-started.md)
<!-- /nav -->
