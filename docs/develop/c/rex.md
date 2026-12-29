# 40. Evaluating REX

<!-- nav -->
[← 39. The monitor and jobs](monitor-and-jobs.md) · [Contents](../../README.md) · [41. RMP in C →](rmp.md)
<!-- /nav -->

[REX](../../rex/README.md) is the expression language of rata's config
templates. A C program can evaluate it too: compute a value from an
expression a user wrote, or render a TOML template, with the same code as
`rata install`. This chapter builds `rex`, which does both and shows an
error. It is the C side of [Embedding REX](../rust/embedding-rex.md).

The program is [dev/examples/c/rex.c](../../../dev/examples/c/rex.c).
Build it as [Getting started](getting-started.md#building) shows:

```sh
cc rex.c $(pkg-config --cflags --libs rata_static) -o rex
```

## An environment

A `rata_rex` is an environment: the built-in functions, and the names a
program gives it:

<!-- example: dev/examples/c/rex.c#env -->
```c
rata_rex *rex = rata_rex_new();
/* A name the program sets, from JSON, and a definition kept for later. */
rata_rex_set(rex, "region", "\"eu\"", &err);
rata_rex_define(rex, "const base = 8080;", "defs", &err);
```

- **`rata_rex_set`** gives a name a value, written as JSON: `"\"eu\""` is
  the string `eu`, `"[1, 2]"` an array. Expressions can read it, as
  templates read `rata` ([Predefined
  names](../../rex/templates.md#predefined-names)).
- **`rata_rex_define`** evaluates a program and keeps the names it
  defines at its top level (its `const`s) for later programs. Defining a
  name twice is the error `rex.name.duplicate`.

An environment is used by one thread at a time; make one per thread, or
guard it. Release it with `rata_rex_free`.

## Evaluating an expression

`rata_rex_eval` evaluates a program and returns its value as compact JSON
text, which the caller releases with `rata_string_free`:

<!-- example: dev/examples/c/rex.c#eval -->
```c
/* One expression; its value comes back as JSON text. */
char *json = rata_rex_eval(rex, "{\"name\": \"web-\" + region, \"port\": base + 1}", "expr", &err);
if (json) puts(json);
rata_string_free(json);
```

REX values map to JSON as you would expect: `null`, `true`, numbers,
strings, arrays, and objects, whose keys keep their order. A function,
which JSON can't hold, is the error `rex.value.json`. The evaluation
keeps nothing: the program's own `const`s are gone when it returns.

The third argument names the text in errors, as a file name would
(`expr` if NULL).

## Rendering a template

`rata_rex_render` renders a [TOML template](../../rex/templates.md), with
its `{{ }}` substitutions and `{% %}` blocks, and returns the TOML:

<!-- example: dev/examples/c/rex.c#render -->
```c
/* A TOML template, as `rata install` renders the config. */
const char *template_text = "[[service]]\n"
                            "name = \"WEB_{{ upper(region) }}\"\n"
                            "port = {{ base + 1 }}\n";
char *toml = rata_rex_render(rex, template_text, "service.toml", &err);
if (toml) fputs(toml, stdout);
rata_string_free(toml);
```

A template that includes files needs a file root (below).

## Errors

A call that fails returns NULL (or -1) and fills in the `rata_error`:
the REX code, such as `rex.type.operand` (every code is in [REX error
codes](../../reference/rex-errors.md)), the message, with a hint when
there is one, and where the error is: the source's name, line, and
column.

<!-- example: dev/examples/c/rex.c#fail -->
```c
/* An error: NULL, with the error filled in. */
if (!rata_rex_eval(rex, "base + \"x\"", "bad", &err)) print_error(&err);
```

<!-- example: dev/examples/c/rex.c#error -->
```c
/* A REX error: where it is, what is wrong, and its code. */
static void print_error(const rata_error *err) {
    if (err->line > 0) printf("%s:%u:%u: ", err->source, (unsigned)err->line, (unsigned)err->column);
    printf("%s (%s)\n", err->message, err->code);
}
```

Codes never change; messages may be reworded, so test the code.

## Files, system functions, and limits

- **File access is off** until `rata_rex_set_file_root(rex, root, &err)`
  turns it on, with relative paths starting from `root`, an absolute
  folder; `rata install` uses the install's root. Without it, `glob()`
  and a template's `include` fail with `rex.io.disabled`. NULL turns it
  off again.
- **The system functions** `env`, `os`, `arch`, `hostname`, and `cpus`
  are on by default. `rata_rex_set_system_functions(rex, 0)` removes
  them, for expressions that must give the same value on every machine.
- **Limits** keep a program from running away:
  `rata_rex_set_limit(rex, RATA_REX_LIMIT_STEPS, n)` and the other
  `rata_rex_limit`s (depth, nesting, steps, string bytes, entries, regex
  bytes, include depth). Reaching one is an ordinary `rex.limit.*`
  error. Evaluation runs on a thread of its own with a large stack, so
  deeply nested code reaches a limit rather than overflowing the
  caller's stack.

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
$ ./rex '1 +'
expr:1:4: expected an expression, found the end (rex.syntax.token)
```

## API summary

| | |
|---|---|
| `rata_rex_new()`, `rata_rex_free(r)` | An environment |
| `rata_rex_set(r, name, json, err)` | Give a name a value, from JSON |
| `rata_rex_define(r, text, source, err)` | Evaluate, keeping its top-level names |
| `rata_rex_eval(r, text, source, err)` | Evaluate: the value as JSON text |
| `rata_rex_render(r, text, source, err)` | Render a TOML template |
| `rata_rex_set_file_root(r, root, err)` | Turn file access on (or off, with NULL) |
| `rata_rex_set_system_functions(r, on)` | Keep or remove `env`, `os`, `arch`, `hostname`, `cpus` |
| `rata_rex_set_limit(r, RATA_REX_LIMIT_…, value)` | Change a limit |
| `rata_error` (`code`, `message`, `source`, `line`, `column`) | A REX error |
| `rata_string_free(s)` | Release a result |

<!-- nav -->
[← 39. The monitor and jobs](monitor-and-jobs.md) · [Contents](../../README.md) · [41. RMP in C →](rmp.md)
<!-- /nav -->
