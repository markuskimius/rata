# 23. Functions

<!-- nav -->
[← 22. Operators, names, and scope](operators-and-scope.md) · [Contents](../README.md) · [24. TOML templates →](templates.md)
<!-- /nav -->

## Writing a function

```rex
const double = fn(x) { x * 2 }; double(4)                   → 8
fn(x) { x + 1 }(2)                                          → 3
const add = fn(a) { fn(b) { a + b } }; add(1)(2)            → 3
```

- `fn(params) { body }` is the only way to write a function, named or
  not. Name one with `const`.
- The body is a sequence, and its value is the function's result:
  `fn(x) { const y = x * 2; y + 1 }`. There is no `return`; branch with
  `? :`. The body cannot be empty; write `fn() { null }`.
- Without a rest parameter, passing too many arguments, or too few for
  the parameters without defaults, is an error.

```rex
fn(x) { const y = x * 2; y + 1 }(1)                         → 3
fn(n) { n < 0 ? "negative" : "not negative" }(-5)           → "negative"
fn(x) { x }(1, 2)                                           → rex.type.arguments
fn() { }                                                    → rex.syntax.token
```

## Defaults and rest parameters

```rex
const connect = fn(host, port = 5432, ...options) { [host, port, options] };
connect("db")                                               → ["db", 5432, []]

const connect = fn(host, port = 5432, ...options) { [host, port, options] };
connect("db", 6432, "ssl", "ro")                            → ["db", 6432, ["ssl", "ro"]]
```

- **Defaults** (`port = 5432`) come after the parameters without one.
  A default is evaluated at each call that leaves the argument out, and
  may use earlier parameters: `fn(w, h = w)`. Only a missing argument
  uses the default; passing `null` passes `null`.
- **A rest parameter** (`...options`) comes last and collects the extra
  arguments into an array, possibly empty. It cannot have a default.

```rex
fn(w, h = w) { w * h }(3)                                   → 9
fn(host, port = 5432) { [host, port] }("db", null)          → ["db", null]
fn(a = 1, b) { a }                                          → rex.syntax.pattern
```

To fix a value once instead of at each call, compute it first:

```rex
const default_user = env("NO_SUCH_VARIABLE", "rata");
const connect = fn(host, user = default_user) { host + "@" + user };
connect("db")                                               → "db@rata"
```

## Destructuring

A pattern can take the place of a name in `const`, in a parameter, and
in a `{% for %}` tag:

```rex
const [host, port] = ["db", 5432]; port                     → 5432
const [first, ...rest] = [1, 2, 3]; rest                    → [2, 3]
const [a, ...] = [1, 2, 3]; a                               → 1
const [_, second] = ["x", "y"]; second                      → "y"
const [a, b = 0] = [1]; [a, b]                              → [1, 0]

const db = {"host": "x", "user": "u"};
const {"host": h, "port": p = 5432, ...} = db; [h, p]       → ["x", 5432]

const db = {"host": "x", "port": 1};
const {"host": h, ...others} = db; others                   → {"port": 1}

const entry = ["a", {"port": 1}];
const [k, {"port": p}] = entry; [k, p]                      → ["a", 1]

map(entries({"a": 1, "b": 2}), fn([k, v]) { k + "=" + str(v) })
→ ["a=1", "b=2"]
```

- Patterns are exact: extra elements or keys are an error. A bare `...`
  ignores the rest; `...name` captures the rest (an array for array
  patterns, an object for object patterns).
- A missing element or key is an error unless the pattern gives a
  default (`= value`), which is used only when the element or key is
  missing.
- Keys in object patterns are expressions, as in object literals, so
  literal keys are quoted.
- An array pattern given a non-array, or an object pattern given a
  non-object, is an error.

```rex
const [a, b] = [1, 2, 3]                                    → rex.value.pattern
const {"host": h} = {"host": "x", "port": 1}                → rex.value.pattern
const [a] = {}                                              → rex.type.pattern
```

## Spread

`...` spreads an array into an array or a call, or an object into an
object:

```rex
const a = [1]; const b = [3]; [...a, 2, ...b]               → [1, 2, 3]

const defaults = {"host": "x", "port": 1};
{...defaults, "port": 8081}                                 → {"host": "x", "port": 8081}

const args = [5, 3]; fn(a, b) { a - b }(...args)            → 2
```

- In an array or a call, each spread value must be an array.
- In an object, each spread value must be an object. A later entry may
  override a key that came from a spread; two keys written out
  explicitly are still an error.

```rex
{"a": 1, ...{"a": 2}}                                       → {"a": 2}
{"a": 1, "a": 2}                                            → rex.syntax.key
[...{}]                                                     → rex.type.spread
```

## Calling built-ins

REX comes with built-in functions for strings, arrays, objects, numbers,
paths, regexes, files, and the system they run on. They are listed in
[REX built-in functions](../reference/rex-functions.md). They follow
these rules:

- Built-ins return new values and never change their arguments.
- Arguments are never converted; a wrong type is an error.
- String positions and lengths count Unicode code points.
- Callbacks must take exactly the arguments shown, and return a bool
  where one is expected.
- Any built-in can be passed as a value, and hidden by a `const`.

```rex
map(["a", "b"], upper)                                      → ["A", "B"]
filter([1, 5, 10], fn(x) { x > 3 })                         → [5, 10]
upper(5)                                                    → rex.type.arguments
map([1], fn(a, b) { a })                                    → rex.type.arguments
```

A call may spread an array into its arguments: `max(...xs)`.

<!-- nav -->
[← 22. Operators, names, and scope](operators-and-scope.md) · [Contents](../README.md) · [24. TOML templates →](templates.md)
<!-- /nav -->
