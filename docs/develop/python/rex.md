# 50. Evaluating REX

<!-- nav -->
[← 49. The monitor and jobs](monitor-and-jobs.md) · [Contents](../../README.md) · [51. RMP in Python →](rmp.md)
<!-- /nav -->

[REX](../../rex/README.md) is the expression language of rata's config
templates. A Python program can evaluate it too: compute a value from an
expression a user wrote, or render a TOML template, with the same code as
`rata install`. This chapter builds `rex.py`, which does both and shows
an error. It is the Python side of [Embedding
REX](../rust/embedding-rex.md).

The program is
[dev/examples/python/rex.py](../../../dev/examples/python/rex.py):

```sh
python rex.py
python rex.py '[base, upper(region)]'
```

## An environment

A `rata.rex.Env` is an environment: the built-in functions, and the names
a program gives it:

<!-- example: dev/examples/python/rex.py#env -->
```python
env = rata.rex.Env()
# A name the program sets, from a Python value, and a definition kept for later.
env.set("region", "eu")
env.define("const base = 8080;")
```

- **`env.set(name, value)`** gives a name a value, any JSON-compatible
  Python value: None, a bool, an int, a float, a str, and lists, tuples,
  and dicts (with str keys) of them. Expressions can read it, as
  templates read `rata` ([Predefined
  names](../../rex/templates.md#predefined-names)). Anything else (a set,
  NaN) is the error `rex.value.json`.
- **`env.define(text)`** evaluates a program and keeps the names it
  defines at its top level (its `const`s) for later programs. Defining a
  name twice is the error `rex.name.duplicate`.

Use an environment from one thread at a time (calls from several take
turns); make one per thread for work in parallel.

## Evaluating an expression

`env.eval` evaluates a program and returns its value as a Python value:

<!-- example: dev/examples/python/rex.py#eval -->
```python
# One expression; its value comes back as a Python value.
value = env.eval('{"name": "web-" + region, "port": base + 1}')
print(value)  # {'name': 'web-eu', 'port': 8081}
```

REX values map to Python as JSON does: `null` is None, then bools,
ints, floats, strs, lists, and dicts, whose keys keep their order. A
function, which JSON can't hold, is the error `rex.value.json`.
`env.eval_json` returns the same value as compact JSON text. The
evaluation keeps nothing: the program's own `const`s are gone when it
returns.

The second argument names the text in errors, as a file name would
(`expr` by default).

## Rendering a template

`env.render` renders a [TOML template](../../rex/templates.md), with its
`{{ }}` substitutions and `{% %}` blocks, and returns the TOML:

<!-- example: dev/examples/python/rex.py#render -->
```python
# A TOML template, as `rata install` renders the config.
template = '[[service]]\nname = "WEB_{{ upper(region) }}"\nport = {{ base + 1 }}\n'
print(env.render(template, "service.toml"), end="")
```

A template that includes files needs a file root (below).

## Errors

A call that fails raises `rata.Error`: the REX code, such as
`rex.type.operand` (every code is in [REX error
codes](../../reference/rex-errors.md)), the message, with a hint when
there is one, and where the error is: `source` (the name given with the
text), `line`, and `column`.

<!-- example: dev/examples/python/rex.py#fail -->
```python
# An error: rata.Error, with its code and where it is.
try:
    env.eval('base + "x"', "bad")
except rata.Error as e:
    print_error(e)
```

<!-- example: dev/examples/python/rex.py#error -->
```python
def print_error(e: rata.Error) -> None:
    """A REX error: where it is, what is wrong, and its code."""
    where = f"{e.source}:{e.line}:{e.column}: " if e.line else ""
    print(f"{where}{e.message} ({e.code})")
```

`str(e)` gives the same line. `e.detail` is the same text as
`e.message`, the message alone: `detail` is the name the JavaScript and
Java libraries use for it (their `message` is the whole line), so code
can use one name in every language. Codes never change; messages may be
reworded, so test the code.

## Files, system functions, and limits

- **File access is off** until `env.file_root` is set to an absolute
  folder (or `Env(file_root=...)`), from which relative paths start;
  `rata install` uses the install's root. Without it, `glob()` and a
  template's `include` fail with `rex.io.disabled`. None turns it off
  again; a relative folder is `invalid_argument`.
- **The system functions** `env`, `os`, `arch`, `hostname`, and `cpus`
  are on by default. `env.system_functions = False` removes them, for
  expressions that must give the same value on every machine.
- **Limits** keep a program from running away: `env.set_limit("steps",
  n)` and the other `rata.rex.Limit`s (`depth`, `nesting`, `steps`,
  `string_bytes`, `entries`, `regex_bytes`, `include_depth`), or
  `Env(steps=n)`; `env.limits` lists them. Reaching one is an ordinary
  `rex.limit.*` error. Evaluation runs on a thread of its own with a
  large stack, so deeply nested code reaches a limit rather than
  overflowing Python's stack, and it releases the GIL while it runs.

## The program

```text
$ python rex.py
{'name': 'web-eu', 'port': 8081}
[[service]]
name = "WEB_EU"
port = 8081
bad:1:1: cannot add int and string; hint: convert with str() (rex.type.operand)
$ python rex.py '[base, upper(region)]'
[8080, "EU"]
$ python rex.py '1 +'
expr:1:4: expected an expression, found the end (rex.syntax.token)
```

## API summary

| | |
|---|---|
| `rata.rex.Env(file_root=None, system_functions=True, **limits)` | An environment |
| `env.set(name, value)` | Give a name a value, from a JSON-compatible Python value |
| `env.define(text, source="defs")` | Evaluate, keeping its top-level names |
| `env.eval(text, source="expr")`, `env.eval_json(…)` | Evaluate: the value, or its JSON text |
| `env.render(text, source="template")` | Render a TOML template |
| `env.file_root` | Turn file access on (an absolute folder) or off (None) |
| `env.system_functions` | Keep or remove `env`, `os`, `arch`, `hostname`, `cpus` |
| `env.set_limit(name, value)`, `env.limits` | Change a limit; every limit |
| `rata.Error` (`code`, `message` and `detail`, `source`, `line`, `column`) | A REX error |

<!-- nav -->
[← 49. The monitor and jobs](monitor-and-jobs.md) · [Contents](../../README.md) · [51. RMP in Python →](rmp.md)
<!-- /nav -->
