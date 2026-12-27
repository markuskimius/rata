# 59. Evaluating REX

<!-- nav -->
[← 58. The monitor and jobs](monitor-and-jobs.md) · [Contents](../../README.md) · [60. RMP in Java →](rmp.md)
<!-- /nav -->

[REX](../../rex/README.md) is the expression language of rata's config
templates. A Java program can evaluate it too: compute a value from an
expression a user wrote, or render a TOML template, with the same code as
`rata install`. This chapter builds `Rex`, which does both and shows an
error. It is the Java side of [Embedding REX](../rust/embedding-rex.md).

The program is
[rmp/examples/java/Rex.java](../../../rmp/examples/java/Rex.java):

```sh
java --enable-native-access=ALL-UNNAMED -cp rata-dev-0.11.0.jar Rex.java
java --enable-native-access=ALL-UNNAMED -cp rata-dev-0.11.0.jar Rex.java '[base, upper(region)]'
```

<!-- example: rmp/examples/java/Rex.java#imports -->
```java
import io.github.markuskimius.rata.RataException;
import io.github.markuskimius.rata.rex.Env;
```

## An environment

A `rex.Env` is an environment: the built-in functions, and the names a
program gives it:

<!-- example: rmp/examples/java/Rex.java#env -->
```java
Env env = new Env(); // close() lets go of it (as the garbage collector would)
// A name the program sets, from a Java value, and a definition kept for later.
env.set("region", "eu");
env.define("const base = 8080;");
```

- **`env.set(name, value)`** gives a name a value, any value the
  library's [JSON writer](rmp.md#sending-requests) takes: `null` (or
  `Json.NULL`), a `Boolean`, a number, a `String`, and `List`s and `Map`s
  of them. Expressions can read it, as templates read `rata` ([Predefined
  names](../../rex/templates.md#predefined-names)). A value it can't
  write (another kind of object) is the error `rex.value.json`.
  `env.setJson(name, text)` takes JSON text instead.
- **`env.define(text)`** evaluates a program and keeps the names it
  defines at its top level (its `const`s) for later programs. Defining a
  name twice is the error `rex.name.duplicate`.

Each returns the environment, so calls can be chained. An `Env` is
`AutoCloseable`: `close()` lets go of its native state (as the garbage
collector does, once nothing holds it), and later calls throw `closed`.

## Evaluating an expression

`env.eval` evaluates a program and returns its value as a Java value:

<!-- example: rmp/examples/java/Rex.java#eval -->
```java
// One expression; its value comes back as a Java value.
Object value = env.eval("{\"name\": \"web-\" + region, \"port\": base + 1}");
System.out.println(value); // {name=web-eu, port=8081}
```

REX values map to Java as the library's JSON reader reads them: `null` is
`Json.NULL`, then `Boolean`, integers as `Long` (or `BigInteger` past 64
bits), other numbers as `BigDecimal`, `String`, `List`, and objects as a
`Map` that keeps the keys in order. A function, which JSON can't hold, is
the error `rex.value.json`. `env.evalJson` returns the same value as
compact JSON text. The evaluation keeps nothing: the program's own
`const`s are gone when it returns.

The second argument names the text in errors, as a file name would
(`expr` by default).

**On the calling thread.** `eval`, `evalJson`, `define`, and `render`
run on the thread that calls them: REX is computation, bounded by the
`steps` limit (below), plus the files a template's `include` and `glob()`
read. Threads may share an environment; one call at a time runs in it.

## Rendering a template

`env.render` renders a [TOML template](../../rex/templates.md), with its
`{{ }}` substitutions and `{% %}` blocks, and returns the TOML:

<!-- example: rmp/examples/java/Rex.java#render -->
```java
// A TOML template, as `rata install` renders the config.
String template = "[[service]]\nname = \"WEB_{{ upper(region) }}\"\nport = {{ base + 1 }}\n";
System.out.print(env.render(template, "service.toml"));
```

A template that includes files needs a file root (below).

## Errors

A call that fails throws a `RataException`: the REX `code()`, such as
`rex.type.operand` (every code is in [REX error
codes](../../reference/rex-errors.md)), and where the error is:
`source()` (the name given with the text), `line()`, and `column()`. Its
`detail()` is the message, with a hint when there is one, and its
`getMessage()` the whole line, `source:line:column: detail (code)`:

<!-- example: rmp/examples/java/Rex.java#fail -->
```java
// An error: a RataException, with its code and where it is.
try {
    env.eval("base + \"x\"", "bad");
} catch (RataException e) {
    printError(e);
}
```

<!-- example: rmp/examples/java/Rex.java#error -->
```java
/** A REX error: where it is, what is wrong, and its code. */
static void printError(RataException e) {
    System.out.println(e.getMessage()); // "source:line:column: text (code)"
}
```

Codes never change; messages may be reworded, so test the code.

## Files, system functions, and limits

- **File access is off** until `env.fileRoot(path)` names an absolute
  folder, from which relative paths start; `rata install` uses the
  install's root. Without it, `glob()` and a template's `include` fail
  with `rex.io.disabled`. `env.fileRoot(null)` turns it off again, and
  `env.fileRoot()` says what it is (an `Optional<Path>`); a relative
  folder is `invalid_argument`.
- **The system functions** `env`, `os`, `arch`, `hostname`, and `cpus`
  are on by default. `env.systemFunctions(false)` removes them, for
  expressions that must give the same value on every machine.
- **Limits** keep a program from running away: `env.limit("steps", n)`
  and the other limits in `Env.LIMIT_NAMES` (`depth`, `nesting`, `steps`,
  `stringBytes`, `entries`, `regexBytes`, `includeDepth`); `env.limits()`
  lists them. Reaching one is an ordinary `rex.limit.*` error. Evaluation
  runs on a thread of its own with a large stack, so deeply nested code
  reaches a limit rather than overflowing a stack.

## The program

```text
$ java --enable-native-access=ALL-UNNAMED -cp rata-dev-0.11.0.jar Rex.java
{name=web-eu, port=8081}
[[service]]
name = "WEB_EU"
port = 8081
bad:1:1: cannot add int and string; hint: convert with str() (rex.type.operand)
$ java --enable-native-access=ALL-UNNAMED -cp rata-dev-0.11.0.jar Rex.java '[base, upper(region)]'
[8080,"EU"]
$ java --enable-native-access=ALL-UNNAMED -cp rata-dev-0.11.0.jar Rex.java '1 +'
expr:1:4: expected an expression, found the end (rex.syntax.token)
```

## API summary

| | |
|---|---|
| `new Env()`, `env.close()` | An environment, and letting it go |
| `env.set(name, value)`, `env.setJson(name, text)` | Give a name a value, from a Java value or JSON text |
| `env.define(text[, source])` | Evaluate, keeping its top-level names (errors name it `defs`) |
| `env.eval(text[, source])`, `env.evalJson(…)` | Evaluate: the value, or its JSON text (errors name it `expr`) |
| `env.render(text[, source])` | Render a TOML template (errors name it `template`) |
| `env.fileRoot(path)`, `env.fileRoot()` | Turn file access on (an absolute folder) or off (null) |
| `env.systemFunctions(on)`, `env.systemFunctions()` | Keep or remove `env`, `os`, `arch`, `hostname`, `cpus` |
| `env.limit(name, value)`, `env.limits()`, `Env.LIMIT_NAMES` | Change a limit; every limit |
| `RataException` (`code`, `getMessage`, `detail`, `source`, `line`, `column`) | A REX error |

<!-- nav -->
[← 58. The monitor and jobs](monitor-and-jobs.md) · [Contents](../../README.md) · [60. RMP in Java →](rmp.md)
<!-- /nav -->
