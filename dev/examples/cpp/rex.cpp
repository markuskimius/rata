// The program of docs/develop/cpp/rex.md: evaluate REX, the rata
// expression language, in a program: an expression, a TOML template, and
// an error.
//
//     ./rex              the three, as the chapter shows them
//     ./rex EXPRESSION   evaluate one expression, print it as JSON
//
// Exit code: 0, or 1 if the expression has an error.
#include <iostream>
#include <string>

#include "rata.hpp"

int main(int argc, char** argv) {
    // [doc: env]
    rata::rex::Env rex;
    // A name the program sets, from JSON, and a definition kept for later.
    rex.set("region", "\"eu\"").define("const base = 8080;");
    // [/doc]

    if (argc == 2) {
        try {
            std::cout << rex.eval(argv[1]) << "\n";
        } catch (const rata::Error& e) {
            std::cout << e.what() << "\n";
            return 1;
        }
        return 0;
    }

    // [doc: eval]
    // One expression; its value comes back as JSON text.
    std::cout << rex.eval(R"({"name": "web-" + region, "port": base + 1})") << "\n";
    // [/doc]

    // [doc: render]
    // A TOML template, as `rata install` renders the config.
    std::string template_text = "[[service]]\n"
                                "name = \"WEB_{{ upper(region) }}\"\n"
                                "port = {{ base + 1 }}\n";
    std::cout << rex.render(template_text, "service.toml");
    // [/doc]

    // [doc: fail]
    // An error: a rata::Error with the REX code and where it is.
    try {
        rex.eval("base + \"x\"", "bad");
    } catch (const rata::Error& e) {
        std::cout << e.source() << ":" << e.line() << ":" << e.column() << ": " << e.message() << " (" << e.code()
                  << ")\n";
    }
    // [/doc]
    return 0;
}
