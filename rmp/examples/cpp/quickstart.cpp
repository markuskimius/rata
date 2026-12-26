// The quick start in docs/develop/languages/cpp.md: a service with one topic, and a
// client asking it, in one program.
//
//     ./quickstart [PORT]
#include <cstdlib>
#include <iostream>
#include <string>

// [doc: server]
#include "rata_rmp.hpp"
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
// [/doc]

int main(int argc, char** argv) {
    const uint16_t port = static_cast<uint16_t>(argc > 1 ? std::atoi(argv[1]) : 7771);
    try {
        Server server = serve(port);

        // [doc: client]
        Client client = Client::connect(ClientOptions("127.0.0.1", port));
        Reply reply = client.request("hello", "\"world\"");
        if (reply.status() == Status::Ok) std::cout << "ok " << *reply.content() << "\n";  // ok "hello, world"
        // [/doc]
    } catch (const Error& e) {
        std::cerr << e.what() << "\n";
        return 1;
    }
    return 0;
}
