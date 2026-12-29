# 45. Evaluating REX

<!-- nav -->
[← 44. The monitor and jobs](monitor-and-jobs.md) · [Contents](../../README.md) · [46. RMP in C++ →](rmp.md)
<!-- /nav -->

[REX](../../rex/README.md) is the expression language of rata's config
templates. A C++ program can evaluate it with `rata::rex::Env`: compute a
value from an expression a user wrote, or render a TOML template, with
the same code as `rata install`. This chapter builds `rex`, which does
both and shows an error. [The C chapter](../c/rex.md) has more on each
call.

The program is [dev/examples/cpp/rex.cpp](../../../dev/examples/cpp/rex.cpp).
Build it as [Getting started](getting-started.md#building) shows:

```sh
c++ -std=c++17 rex.cpp $(pkg-config --cflags --libs rata_static) -o rex
```

## An environment

A `rata::rex::Env` holds the built-in functions and the names a program
gives it:

<!-- example: dev/examples/cpp/rex.cpp#env -->
```cpp
rata::rex::Env rex;
// A name the program sets, from JSON, and a definition kept for later.
rex.set("region", "\"eu\"").define("const base = 8080;");
```

`set(name, json)` gives a name a value, written as JSON, and
`define(text)` evaluates a program and keeps its top-level `const`s for
later ones. Use an `Env` from one thread at a time.

## Evaluating an expression

`eval(text)` evaluates a program and returns its value as compact JSON
text:

<!-- example: dev/examples/cpp/rex.cpp#eval -->
```cpp
// One expression; its value comes back as JSON text.
std::cout << rex.eval(R"({"name": "web-" + region, "port": base + 1})") << "\n";
```

A function, which JSON can't hold, is the error `rex.value.json`. A
second argument names the text in errors (`expr` by default).

## Rendering a template

`render(text, name)` renders a [TOML template](../../rex/templates.md)
and returns the TOML:

<!-- example: dev/examples/cpp/rex.cpp#render -->
```cpp
// A TOML template, as `rata install` renders the config.
std::string template_text = "[[service]]\n"
                            "name = \"WEB_{{ upper(region) }}\"\n"
                            "port = {{ base + 1 }}\n";
std::cout << rex.render(template_text, "service.toml");
```

## Errors

Every failure throws `rata::Error`, with the REX code (such as
`rex.type.operand`; [REX error codes](../../reference/rex-errors.md)
lists them), the message, and where: `source()`, `line()`, and
`column()`. `what()` puts them together.

<!-- example: dev/examples/cpp/rex.cpp#fail -->
```cpp
// An error: a rata::Error with the REX code and where it is.
try {
    rex.eval("base + \"x\"", "bad");
} catch (const rata::Error& e) {
    std::cout << e.source() << ":" << e.line() << ":" << e.column() << ": " << e.message() << " (" << e.code()
              << ")\n";
}
```

## Files, system functions, and limits

- `file_root("/opt/rata")` turns on file access (`glob()`, a template's
  `include`), relative to that folder; `file_root(std::nullopt)` turns it
  off, as it is to start with.
- `system_functions(false)` removes `env`, `os`, `arch`, `hostname`, and
  `cpus`, for expressions that must give the same value everywhere.
- `limit(rata::rex::Limit::Steps, n)` and the other `Limit`s keep a
  program from running away; reaching one is a `rex.limit.*` error.

## The program

```text
$ ./rex
{"name":"web-eu","port":8081}
[[service]]
name = "WEB_EU"
port = 8081
bad:1:1: cannot add int and string; hint: convert with str() (rex.type.operand)
$ ./rex '[base, upper(region)]'
[8080,"EU"]
```

## API summary

| | |
|---|---|
| `rata::rex::Env env;` | An environment |
| `env.set(name, json)`, `env.define(text, source = "defs")` | Names: a value from JSON, or definitions |
| `env.eval(text, source = "expr")` | Evaluate: the value as JSON text |
| `env.render(text, source = "template")` | Render a TOML template |
| `env.file_root(root)`, `env.system_functions(on)`, `env.limit(which, value)` | Files, system functions, limits |
| `rata::Error` (`code()`, `message()`, `source()`, `line()`, `column()`) | A REX error |

<!-- nav -->
[← 44. The monitor and jobs](monitor-and-jobs.md) · [Contents](../../README.md) · [46. RMP in C++ →](rmp.md)
<!-- /nav -->
