# 25. Errors

<!-- nav -->
[← 24. TOML templates](templates.md) · [Contents](../README.md) · [Part III. The Rata Messaging Protocol (RMP) →](../rmp/README.md)
<!-- /nav -->

When REX cannot give a value, it stops with an error. In a template,
`rata install` prints the error, changes nothing in `work/cfg`, and exits
with status 3, so a mistake never reaches a running service.

## Reading an error

Here a function is called with an int where it expects a string. Source
`core/cfg/service.toml`:

<!-- toml: fragment -->
```toml
version = 1

{%
  const workers = ["W1", "W2", "W3"];
  const worker_name = fn(n) {
    "api-" + n
  };
%}
{% for [i, name] in enumerate(workers) %}
[[service]]
name  = "{{ worker_name(i + 1) }}"
start = "${RATA}/bin/worker --id {{ lower(name) }}"
{% end %}
```

`rata install` says:

```
error[rex.type.operand]: cannot add string and int
 --> core/cfg/service.toml:6:5
  |
6 |     "api-" + n
  |     ^^^^^^^^^^
  = hint: convert with str()
  = in fn worker_name, defined at core/cfg/service.toml:5:23
  = called from core/cfg/service.toml:11:24
  = in for pass 1 of 3 (i = 0, name = "W1"), core/cfg/service.toml:9

error: 1 of 1 files failed; work/cfg is unchanged
```

From the top:

- **The code and the message.** `rex.type.operand` is the error's code:
  the operands of `+` have the wrong types. The message says which. Codes
  are a stable API and never change; messages are for people and may be
  reworded.
- **Where.** The file, line, and column of the expression that failed,
  that line, and the expression underlined.
- **A hint**, when REX has a likely fix: here, convert with `str()`. For
  an unknown name, the hint suggests a name that is defined and spelled
  almost the same way: at most two letters added, dropped, changed, or
  swapped with their neighbour (`nmae` for `name` is one). Of two names
  as close, it suggests yours (a constant, parameter, or loop variable)
  before a built-in function.
- **The calls**, innermost first: the function that failed, where it is
  defined, and where it was called from.
- **The template**: the `if` branch or `for` pass that was running, with
  its names.

So the fix is `"api-" + str(n)`.

REX parses and checks a whole program before evaluating any of it, so
syntax errors and most name errors stop it before anything runs. It
reports the first error it finds.

## Errors in included files

An error in a file that another one includes names the file, and then
each file it was included through, nearest first. A REX error in
`$RATA/shop/include/service.toml`, included by the last line of
`core/cfg/service.toml`:

```
error[rex.value.key]: no key "pkg"
 --> shop/include/service.toml:2:23
  |
2 | name  = "{{ upper(rata.pkg) }}_WEB"
  |                       ^^^^
  = hint: use ["pkg", default] or ?. if it may be missing
  = included from core/cfg/service.toml:64
```

Some problems are found only after rendering, when `rata install` checks
the output as rata will read it. Such an error names a line of
`work/cfg`; `rata install` follows the [line markers](templates.md#line-markers)
back to the source line, and through every `include`:

```
error: work/cfg/service.toml: TOML parse error at line 76, column 1
   |
76 | strat = "${RATA}/shop/bin/web"
   | ^^^^^
unknown field `strat`, expected one of `name`, `description`, `start`, ...
   = source: shop/include/service.toml:3
   = included from core/cfg/service.toml:64
```

Fix the line named by `source`. Through two levels of includes, the
chain is longer. Here `core/cfg/cron.toml` includes
`foo/include/cron.toml` on its line 7, which includes
`foo/include/extra.toml` on its line 5, whose line 3 misspells
`schedule`:

```
error: work/cfg/cron.toml: TOML parse error at line 17, column 1
   |
17 | shedule = "@daily"
   | ^^^^^^^
unknown field `shedule`, expected one of `name`, `description`, `schedule`, ...
   = source: foo/include/extra.toml:3
   = included from foo/include/cron.toml:5
   = included from core/cfg/cron.toml:7
```

## Raising an error

`error(message)` stops with the code `rex.user.error` and your message;
`assert(condition, message)` stops with `rex.user.assert` unless the
condition is `true`. Use them to check a template's input:

```rex
env("NO_SUCH_VARIABLE", null) ?? error("set DB first")           → rex.user.error

const p = 80; assert(p > 1024, "PORT must be above 1024"); p     → rex.user.assert

const p = 8080; assert(p > 1024, "PORT must be above 1024"); p   → 8080
```

In a template:

<!-- toml: fragment -->
```toml
{%
  const port = int(env("PORT", "8080"));
  assert(port > 1024, "PORT must be above 1024");
%}
```

## Error codes

Every error has a code of the form `rex.<category>.<kind>`. The
categories are fixed; new kinds may be added.

| Category | Meaning |
|---|---|
| `rex.syntax` | The text is not valid REX |
| `rex.name` | A problem with a name: unknown, defined twice, or read too early |
| `rex.type` | The wrong type of value |
| `rex.value` | The right type, but a bad value |
| `rex.limit` | A [limit](#limits) was reached |
| `rex.io` | Reading files |
| `rex.user` | Raised on purpose, by `error` or `assert` |
| `rex.template` | A template problem |

Every code, with an example of each, and the fields a program using REX
gets for an error, are in [REX error codes](../reference/rex-errors.md).

## Limits

So that no template can run forever or use all memory, REX stops at
these limits:

| Limit | Default | Error |
|---|---|---|
| Call depth | 256 | `rex.limit.depth` |
| Nesting while parsing | 256 | `rex.limit.nesting` |
| Steps (operations evaluated) | 10 million | `rex.limit.steps` |
| String length | 16 MiB | `rex.limit.size` |
| Array or object size | 1 million entries | `rex.limit.size` |
| Compiled regex size | 1 MiB | `rex.limit.regex` |
| Template `include` nesting | 16 | `rex.limit.include` |

A program using REX may change each limit; `rata install` uses the
defaults.

```rex
const f = fn(n) { f(n + 1) }; f(0)     → rex.limit.depth
range(0, 100000000)                    → rex.limit.size
```

<!-- nav -->
[← 24. TOML templates](templates.md) · [Contents](../README.md) · [Part III. The Rata Messaging Protocol (RMP) →](../rmp/README.md)
<!-- /nav -->
