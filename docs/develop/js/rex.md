# 54. Evaluating REX

<!-- nav -->
[← 53. The monitor and jobs](monitor-and-jobs.md) · [Contents](../../README.md) · [55. RMP in JavaScript →](rmp.md)
<!-- /nav -->

[REX](../../rex/README.md) is the expression language of rata's config
templates. A Node program can evaluate it too: compute a value from an
expression a user wrote, or render a TOML template, with the same code as
`rata install`. This chapter builds `rex.mjs`, which does both and shows
an error. It is the JavaScript side of [Embedding
REX](../rust/embedding-rex.md).

The program is
[dev/examples/js/rex.mjs](../../../dev/examples/js/rex.mjs):

```sh
node rex.mjs
node rex.mjs '[base, upper(region)]'
```

## An environment

A `rex.Env` is an environment: the built-in functions, and the names a
program gives it:

<!-- example: dev/examples/js/rex.mjs#env -->
```js
const env = new rex.Env();
// A name the program sets, from a JavaScript value, and a definition kept for later.
env.set('region', 'eu');
env.define('const base = 8080;');
```

- **`env.set(name, value)`** gives a name a value, any JSON value: null,
  a boolean, a number, a string, and arrays and plain objects of them.
  Expressions can read it, as templates read `rata` ([Predefined
  names](../../rex/templates.md#predefined-names)). The value goes
  through `JSON.stringify`, so what it can't write (`undefined`, a
  `BigInt`, a function) is the error `rex.value.json`.
- **`env.define(text)`** evaluates a program and keeps the names it
  defines at its top level (its `const`s) for later programs. Defining a
  name twice is the error `rex.name.duplicate`.

## Evaluating an expression

`env.eval` evaluates a program and returns its value as a JavaScript
value:

<!-- example: dev/examples/js/rex.mjs#eval -->
```js
// One expression; its value comes back as a JavaScript value.
const value = env.eval('{"name": "web-" + region, "port": base + 1}');
console.log(value); // { name: 'web-eu', port: 8081 }
```

REX values map to JavaScript as JSON does: `null` is null, then
booleans, numbers, strings, arrays, and objects. A function, which JSON
can't hold, is the error `rex.value.json`. `env.evalJson` returns the
same value as compact JSON text, which keeps what JavaScript's own values
can't: an integer past 2^53 exactly, and the order of keys that look
like numbers (a JavaScript object puts those first). The evaluation keeps
nothing: the program's own `const`s are gone when it returns.

The second argument names the text in errors, as a file name would
(`expr` by default).

**On the event loop, or off it.** `eval`, `evalJson`, `define`, and
`render` run on the calling thread, as `JSON.parse` does: REX is
computation, bounded by the `steps` limit (below), plus the files a
template's `include` and `glob()` read. For an expression that may run
long, such as one a user wrote, `await env.evalAsync(text)` and `await
env.renderAsync(text)` do the same on Node's thread pool, and the event
loop goes on meanwhile.

## Rendering a template

`env.render` renders a [TOML template](../../rex/templates.md), with its
`{{ }}` substitutions and `{% %}` blocks, and returns the TOML:

<!-- example: dev/examples/js/rex.mjs#render -->
```js
// A TOML template, as `rata install` renders the config.
const template = '[[service]]\nname = "WEB_{{ upper(region) }}"\nport = {{ base + 1 }}\n';
process.stdout.write(env.render(template, 'service.toml'));
```

A template that includes files needs a file root (below).

## Errors

A call that fails throws a `RataError`: the REX `code`, such as
`rex.type.operand` (every code is in [REX error
codes](../../reference/rex-errors.md)), and where the error is: `source`
(the name given with the text), `line`, and `column`. Its `detail` is
the message, with a hint when there is one, and its `message` the whole
line, `source:line:column: detail (code)`:

<!-- example: dev/examples/js/rex.mjs#fail -->
```js
// An error: a RataError, with its code and where it is.
try {
  env.eval('base + "x"', 'bad');
} catch (e) {
  printError(e);
}
```

<!-- example: dev/examples/js/rex.mjs#error -->
```js
/** A REX error: where it is, what is wrong, and its code. */
function printError(e) {
  if (!(e instanceof RataError)) throw e;
  console.log(e.message); // "source:line:column: text (code)"
}
```

Codes never change; messages may be reworded, so test the code.

## Files, system functions, and limits

- **File access is off** until `env.fileRoot` is set to an absolute
  folder (or `new rex.Env({ fileRoot })`), from which relative paths
  start; `rata install` uses the install's root. Without it, `glob()` and
  a template's `include` fail with `rex.io.disabled`. null turns it off
  again; a relative folder is `invalid_argument`.
- **The system functions** `env`, `os`, `arch`, `hostname`, and `cpus`
  are on by default. `env.systemFunctions = false` removes them, for
  expressions that must give the same value on every machine.
- **Limits** keep a program from running away: `env.setLimit('steps',
  n)` and the other limits in `rex.LIMIT_NAMES` (`depth`, `nesting`,
  `steps`, `stringBytes`, `entries`, `regexBytes`, `includeDepth`), or
  `new rex.Env({ limits: { steps: n } })`; `env.limits` lists them.
  Reaching one is an ordinary `rex.limit.*` error. Evaluation runs on a
  thread of its own with a large stack, so deeply nested code reaches a
  limit rather than overflowing a stack.

## The program

```text
$ node rex.mjs
{ name: 'web-eu', port: 8081 }
[[service]]
name = "WEB_EU"
port = 8081
bad:1:1: cannot add int and string; hint: convert with str() (rex.type.operand)
$ node rex.mjs '[base, upper(region)]'
[8080,"EU"]
$ node rex.mjs '1 +'
expr:1:4: expected an expression, found the end (rex.syntax.token)
```

## API summary

| | |
|---|---|
| `new rex.Env({ fileRoot, systemFunctions, limits })` | An environment |
| `env.set(name, value)` | Give a name a value, from a JSON value |
| `env.define(text, source = 'defs')` | Evaluate, keeping its top-level names |
| `env.eval(text, source = 'expr')`, `env.evalJson(…)` | Evaluate: the value, or its JSON text |
| `await env.evalAsync(…)`, `await env.renderAsync(…)` | The same on Node's thread pool |
| `env.render(text, source = 'template')` | Render a TOML template |
| `env.fileRoot` | Turn file access on (an absolute folder) or off (null) |
| `env.systemFunctions` | Keep or remove `env`, `os`, `arch`, `hostname`, `cpus` |
| `env.setLimit(name, value)`, `env.limits`, `rex.LIMIT_NAMES` | Change a limit; every limit |
| `RataError` (`code`, `message`, `detail`, `source`, `line`, `column`) | A REX error |

<!-- nav -->
[← 53. The monitor and jobs](monitor-and-jobs.md) · [Contents](../../README.md) · [55. RMP in JavaScript →](rmp.md)
<!-- /nav -->
