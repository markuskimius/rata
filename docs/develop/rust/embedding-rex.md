# 42. Embedding REX

<!-- nav -->
[← 41. The node in a cluster](cluster.md) · [Contents](../../README.md) · [43. RMP in Rust →](rmp.md)
<!-- /nav -->

With the `rex` feature, a Rust program can evaluate [REX](../../rex/README.md)
itself: compute a value from an expression a user wrote, render a TOML
template, or give REX functions of its own. This is the code `rata
install` uses, in `rata::rex`.

```toml
[dependencies]
rata = { version = "0.13", default-features = false, features = ["rex"] }
```

## An example

This program sets a name, adds a function, keeps a definition, evaluates
an expression, renders a template, and shows an error:

```rust
use rata::rex::template::render_toml;
use rata::rex::{Env, Error, Source, Value};

fn main() -> Result<(), Error> {
    let mut env = Env::new();

    // Names the program sets, and a function of its own.
    env.set("region", Value::str("eu"));
    env.register("mypkg.double", |args| match args {
        [Value::Int(n)] => Ok(Value::Int(n * 2)),
        _ => Err(Error::new("mypkg.arguments", "double takes one int")),
    });

    // Definitions kept for later programs.
    env.define("const base = 8080;", "defs")?;

    // One expression.
    let v = env.eval("mypkg.double(base)", "expr")?;
    println!("{v}");

    // A TOML template.
    let src = Source::new(
        "service.toml",
        r#"[[service]]
name = "WEB_{{ upper(region) }}"
port = {{ base + 1 }}
"#,
    );
    print!("{}", render_toml(&env, &src)?);

    // An error: its code, and where it is.
    let err = env.eval("base + \"x\"", "bad").unwrap_err();
    println!("{}", err.code);
    println!("{err}");
    Ok(())
}
```

```console
$ cargo run
16160
[[service]]
name = "WEB_EU"
port = 8081
rex.type.operand
error[rex.type.operand]: cannot add int and string
 --> bad:1:1
  |
1 | base + "x"
  | ^^^^^^^^^^
  = hint: convert with str()
```

## The environment

An [`Env`](https://docs.rs/rata/latest/rata/rex/struct.Env.html) holds
the names a program can see: the built-in functions, and whatever the
program using REX adds.

- **`set(name, value)`** gives a name a value. Programs can read it, and
  may hide it with a `const` of their own. `rata install` sets `rata`
  this way (see [Predefined names](../../rex/templates.md#predefined-names)).
- **`register(name, f)`** adds a function written in Rust. It gets the
  arguments as a slice of `Value`s and returns a `Value` or an `Error`. A
  dotted name such as `mypkg.double` makes (or extends) an object
  `mypkg` holding the function.
- **`define(text, source_name)`** evaluates a program and keeps the names
  it defines at its top level, for later programs. Defining a name that
  an earlier `define` defined is the error `rex.name.duplicate`.
- **`eval(text, source_name)`** evaluates a program and keeps nothing: its
  `const`s are local to it.

The source name is what errors show as the file, such as `bad:1:1` above;
use a file path when the text came from a file.

To evaluate the same text many times, **`compile`** it once into a
`Program`, then **`run`** it. Every program is parsed and checked when it
is compiled, so syntax errors and unknown names are reported before any
of it runs. A name must therefore exist when the program is compiled; its
value can change between runs:

```rust,ignore
env.set("name", Value::str(""));
let p = env.compile("upper(name)", "expr")?;
for n in ["web", "db"] {
    env.set("name", Value::str(n));
    println!("{}", env.run(&p)?); // "WEB", then "DB"
}
```

## Values

A [`Value`](https://docs.rs/rata/latest/rata/rex/value/enum.Value.html) is
`Null`, `Bool`, `Int` (i64), `Float` (f64), `Str`, `Array`, `Object`, or
`Func`, the [REX values](../../rex/values-and-syntax.md). Values never
change, so cloning one is cheap, and clones can be shared between
threads. `Value::str`, `Value::array`, and `Value::object` build them;
an `Object` keeps its keys in insertion order. `Display` writes a value as
REX source, so a string prints with its quotes. `to_json()` writes a value
as compact JSON (a function can't be written: `rex.value.json`), and
`Value::from_json(text, max_depth)` reads JSON, as the functions
`to_json` and `from_json` do.

## Templates

`rata::rex::template::render_toml(&env, &source)` renders a TOML template,
with its `{{ }}` substitutions and `{% %}` blocks, and returns the text
([TOML templates](../../rex/templates.md)). `render_toml_full` also
returns every file the template included. A
[`Source`](https://docs.rs/rata/latest/rata/rex/source/struct.Source.html)
is the text with its name; `Source::new(name, text)` makes one.

## Files, system functions, and limits

- **File access is off** by default: `glob()` and the template statement
  `include` fail with `rex.io.disabled`. `env.set_file_root(Some(dir))`
  turns it on, with relative paths starting from `dir`. `rata install`
  uses `$RATA`.
- **The system functions** `env`, `os`, `arch`, `hostname`, and `cpus` are
  on by default. `env.set_system_functions(false)` removes them, for
  expressions that must give the same value on every machine; calling one
  is then the error `rex.name.unknown`.
- **Limits** keep a program from running away: how deep calls and
  expressions nest, how many steps a run takes, the longest string, the
  largest array or object, and how deep includes go. `env.limits_mut()`
  changes them; reaching one is an ordinary `rex.limit.*` error. Evaluation
  runs on a thread of its own with a large stack, so deeply nested code
  reaches a limit rather than overflowing the caller's stack.

## Errors

Every failure is a
[`rata::rex::Error`](https://docs.rs/rata/latest/rata/rex/error/struct.Error.html):

| Field | What it holds |
|---|---|
| `code` | A stable code, `rex.<category>.<kind>`, such as `rex.type.operand`, for programs to test. Codes never change |
| `message` | What went wrong, for people. It may be reworded |
| `hint` | A likely fix, if there is one |
| `location` | Where: the source name, line, column, and the line's text |
| `trace` | The function calls that led to the error, innermost first |
| `template` | In a template, the `if` branch or `for` pass that was running |

`Display` prints it with the line and a marker under the error, as
above. A function registered with `register`
returns its own errors with `Error::new(code, message)`; use a code of
your own, such as `mypkg.arguments`, not a `rex.` one.
[Errors](../../rex/errors.md) explains reading them, and [REX error
codes](../../reference/rex-errors.md) lists every code.

<!-- nav -->
[← 41. The node in a cluster](cluster.md) · [Contents](../../README.md) · [43. RMP in Rust →](rmp.md)
<!-- /nav -->
