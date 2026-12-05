# rex: the rata expression language

Status: new in rata 0.7.0; template statements and `include` are new in
0.8.0. The design notes, with the reasons behind these rules, are in
[design/rex.md](design/rex.md).

rex is a small expression language. rata uses it in config templates:
`rata install` reads `$RATA/*/cfg/*.toml`, evaluates the rex in them, and
writes the result to `$RATA/work/cfg`. The same rex library is meant to be
callable from programs written in C, C++, Rust, Python, Java, and
JavaScript.

```toml
{%
  const base    = 8080;
  const workers = ["W1", "W2", "W3"];
  const port    = fn(i) { base + i };
%}
{% for [i, name] in enumerate(workers) %}
[[service]]
name    = "{{ name }}"
port    = {{ port(i) }}
command = "${RATA}/bin/worker --id {{ lower(name) }}"
{% end %}
```

In short:

- Everything is an expression, and every expression has a value.
- Names are constants (`const`); values never change.
- Values are JSON's, plus a separate int type and real `nan` and `inf`.
- Nothing is converted implicitly, and conditions must be `true` or `false`.
- Functions are values: `fn(x) { x * 2 }`.
- Every JSON document is a valid rex expression.

## Contents

- [Lexical rules](#lexical-rules)
- [Values](#values)
- [Grammar](#grammar)
- [Operators](#operators)
- [Constants and scope](#constants-and-scope)
- [Access](#access)
- [Functions](#functions)
- [Destructuring](#destructuring)
- [Spread](#spread)
- [Built-in functions](#built-in-functions)
- [TOML templates](#toml-templates)
- [Limits](#limits)
- [Errors](#errors)

## Lexical rules

| Item | Form |
|---|---|
| Whitespace | Spaces, tabs, and line breaks separate tokens and are otherwise ignored |
| Comments | `#` to the end of the line; `/* ... */`, which does not nest |
| Names | `[A-Za-z_][A-Za-z0-9_]*`, case-sensitive; `_` discards a value and cannot be read |
| Keywords | `null true false nan inf const fn if elif else for in end include` |
| Reserved for later | `var let global local while match import return break continue and or not then` |
| Integer | `42`, `1_000`, `0x1F`, `0o17`, `0b101`; signed 64-bit; no leading zeros |
| Float | `1.5`, `1e3`, `2.5e-3`; digits on both sides of `.`; a literal too large for a float is an error |
| String | `"..."` with JSON escapes plus `\u{1F600}`; `'...'` is raw: no escapes, and it cannot contain `'` |

`_` may appear between digits: `1_000_000`.

Both string forms may span lines. A line break inside a string is always
`\n`, whatever the file's line endings are, and indentation is kept as
written.

Keywords may be used after `.`: `o.if` is the key `"if"`.

## Values

| Type | `type(x)` | Notes |
|---|---|---|
| null | `"null"` | |
| bool | `"bool"` | `true`, `false` |
| int | `"int"` | Signed 64-bit. Overflow is an error |
| float | `"float"` | IEEE 754 binary64, including `nan`, `inf`, and `-inf` |
| string | `"string"` | Unicode. Positions and lengths count code points |
| array | `"array"` | Ordered list of values |
| object | `"object"` | String keys; keeps insertion order, but `==` ignores order |
| function | `"function"` | Made with `fn`, or a built-in |

Values never change. To get a changed object, build a new one:
`{...o, "port": 8081}`.

rex never converts a value implicitly. `"api-" + 1` is an error; write
`"api-" + str(1)`. Conditions must be bool; `truthy(x)` gives the loose
test when you want it.

## Grammar

```ebnf
program     = sequence ;
sequence    = value { ";" value } [ ";" ] ;

value       = const | conditional ;
const       = "const" pattern "=" value ;
conditional = coalesce [ "?" value ":" value ] ;
coalesce    = or       { "??" or } ;
or          = and      { "||" and } ;
and         = equality { "&&" equality } ;
equality    = relation [ ( "==" | "!=" ) relation ] ;
relation    = sum      [ ( "<" | "<=" | ">" | ">=" ) sum ] ;
sum         = product  { ( "+" | "-" ) product } ;
product     = unary    { ( "*" | "/" | "//" | "%" ) unary } ;
unary       = ( "-" | "!" ) unary | power ;
power       = postfix  [ "**" unary ] ;

postfix     = primary { "." KEY
                      | "?." KEY
                      | "[" value [ "," value ] "]"
                      | "?.[" value [ "," value ] "]"
                      | "(" [ args ] ")" } ;
primary     = "null" | "true" | "false" | "nan" | "inf"
            | INT | FLOAT | STRING | NAME
            | array | object | function | "(" sequence ")" ;
function    = "fn" "(" [ params ] ")" "{" sequence "}" ;

array       = "[" [ args ] "]" ;
args        = elem { "," elem } [ "," ] ;
elem        = value | "..." value ;
object      = "{" [ entry { "," entry } [ "," ] ] "}" ;
entry       = value ":" value | "..." value ;

params      = param { "," param } [ "," rest ] [ "," ] | rest ;
param       = pattern [ "=" value ] ;
rest        = "..." NAME ;

pattern     = NAME
            | "[" [ pitem  { "," pitem  } [ "," ] ] "]"
            | "{" [ pentry { "," pentry } [ "," ] ] "}" ;
pitem       = pattern [ "=" value ] | "..." [ NAME ] ;
pentry      = value ":" pattern [ "=" value ] | "..." [ NAME ] ;

KEY         = NAME or any keyword ;
```

Rules the grammar does not show:

- A `...` appears at most once in a pattern or parameter list, and last.
- A bare `...` (without a name) is not allowed in a parameter list.
- A parameter without a default cannot follow one with a default.
- A `const`, a conditional, or a sequence used as an operand needs
  parentheses: `1 + (const x = 2)`.

## Operators

From tightest to loosest:

| Operators | Associativity | Meaning |
|---|---|---|
| `.k` `?.k` `[i]` `[k, d]` `?.[i]` `?.[k, d]` `(...)` | left | Access and call; see [Access](#access) |
| `**` | right | Power; `-2 ** 2` is `-4`; `2 ** 3 ** 2` is `512` |
| `-` `!` | prefix | Negate; `!` takes a bool only |
| `*` `/` `//` `%` | left | Multiply, divide, floor divide, remainder |
| `+` `-` | left | Add and subtract; `+` also joins two strings or two arrays |
| `<` `<=` `>` `>=` | none | Two numbers or two strings; `a < b < c` is a syntax error |
| `==` `!=` | none | Deep comparison |
| `&&` | left | Bools only; skips the right side when the left is `false` |
| `\|\|` | left | Bools only; skips the right side when the left is `true` |
| `??` | left | The right side if the left is `null`, else the left (the right side is evaluated only if needed) |
| `? :` | right | `c ? a : b`; `c` must be bool; only the chosen side is evaluated |
| `const` | right | Defines a name; see [Constants and scope](#constants-and-scope) |
| `;` | left | Evaluates the left, then gives the right |

### Numbers

- int with int gives int, except `/`. Any float operand gives a float.
- `/` always gives a float: `7 / 2` is `3.5`, `6 / 2` is `3.0`.
- `//` rounds down: `7 // 2` is `3`, `-7 // 2` is `-4`, `7.5 // 2` is
  `3.0`.
- `%` matches `//`, so `a == (a // b) * b + a % b`: `-7 % 2` is `1`.
- `**` with two ints and a non-negative exponent gives an int; a negative
  int exponent is an error, `rex.value.argument` (write `2.0 ** -1`).
  Otherwise it gives a float.
- If both operands are ints, a zero divisor for `/`, `//`, or `%` is an
  error. If either is a float, IEEE rules apply: `1.0 / 0` is `inf`,
  `-1 / 0.0` is `-inf`, `0.0 / 0` is `nan`, `1.0 % 0` is `nan`.
- Int overflow is an error. Converting a large int to float may round it
  (floats are exact only up to 2^53).

### Comparison

- `==` and `!=` compare deeply: arrays element by element, objects by
  keys and values regardless of order.
- An int equals a float of the same exact value: `1 == 1.0`. Comparison
  is exact, so `9007199254740993 == 9007199254740992.0` is false.
- Values of different types are not equal (`1 != "1"`); this is not an
  error.
- `nan` equals nothing, not even itself. Use `is_nan(x)`.
- Comparing functions with `==` is an error.
- `<`, `<=`, `>`, `>=` take two numbers or two strings. Strings compare
  by code point. Any comparison with `nan` is false.

## Constants and scope

`const name = value` defines a name. The value of the whole `const`
expression is the name's value:

```
const a = 2; a * 3                      → 6
const a = 2                             → 2
```

- A name has one value. There is no assignment, and defining the same
  name twice in one scope is an error.
- A name belongs to its whole scope. Reading it before its `const` has
  run is an error. That is what lets a function call itself, or two
  functions call each other:

  ```
  const fact = fn(n) { n <= 1 ? 1 : n * fact(n - 1) }; fact(5)    → 120

  const even = fn(n) { n == 0 ? true : odd(n - 1) };
  const odd  = fn(n) { n == 0 ? false : even(n - 1) };
  even(10)                                                         → true
  ```

- These start a new scope: a program (one API call, or one `{{ }}` in a
  template), each call of a function, and each `{% if %}` branch and
  `{% for %}` pass in a template. All `{% %}` blocks in one template file
  share that file's scope.
- Parentheses only group; they do not start a scope:
  `(const t = 1) + t` is `2`.
- An inner scope may hide a name from an outer scope, including a
  built-in. So a new built-in in a later version never breaks existing
  code.
- Functions see the names around them where they are defined. Since
  nothing changes, a function always behaves the same.

## Access

| Form | Missing key or index | Left side is `null` |
|---|---|---|
| `o.k`, `o["k"]`, `xs[i]` | Error | Error |
| `o["k", d]`, `xs[i, d]` | `d` | Error |
| `o?.k`, `o?.["k"]`, `xs?.[i]` | `null` | `null` |
| `o?.["k", d]` | `d` | `null` |

- `.k` uses the literal key `"k"`. Inside `[...]`, the key is an
  expression: `o[k]` uses the value of `k`, `o["k"]` the key `"k"`.
- Array indexes are ints. `xs[-1]` is the last element.
- The default `d` is evaluated only when it is used.
- When the left side of `?.` is `null`, the rest of the chain is skipped:
  `a?.b.c` is `null` if `a` is `null`.
- `?.` never hides a type error: `5?.x` is an error.
- Strings cannot be indexed; use `slice(s, i, i + 1)` or `chars(s)`.
- `o["k", d]` tells a missing key apart from a key set to `null`:
  `{"k": null}["k", 1]` is `null`. To replace both, use
  `o?.["k"] ?? d`.

## Functions

```
const double  = fn(x) { x * 2 };
const connect = fn(host, port = 5432, ...options) { ... };
fn(x) { x + 1 }(2)                                          → 3
const add = fn(a) { fn(b) { a + b } }; add(1)(2)            → 3
```

- `fn(params) { body }` is the only way to write a function, named or
  not. Name one with `const`.
- The body is a sequence, and its value is the function's result:
  `fn(x) { const y = x * 2; y + 1 }`. There is no `return`; branch with
  `? :`. The body cannot be empty; write `fn() { null }`.
- **Defaults** (`port = 5432`) come after the parameters without one.
  A default is evaluated at each call that leaves the argument out, and
  may use earlier parameters: `fn(w, h = w)`. Only a missing argument
  uses the default; passing `null` passes `null`.
- **A rest parameter** (`...options`) comes last and collects the extra
  arguments into an array, possibly empty. It cannot have a default.
- Without a rest parameter, passing too many arguments, or too few for
  the parameters without defaults, is an error.
- A call may spread an array into its arguments: `f(...args)`.
- Built-in functions are values too: `map(xs, upper)`.

To fix a value once instead of at each call, compute it first:

```
const default_user = env("USER");
const connect = fn(host, user = default_user) { host + "@" + user };
```

## Destructuring

A pattern can take the place of a name in `const`, in a parameter, and
in a `{% for %}` tag:

```
const [host, port] = ["db", 5432];
const [first, ...rest] = [1, 2, 3];               # rest = [2, 3]
const [a, ...] = [1, 2, 3];                       # a = 1
const [_, second] = pair;
const {"host": h, "port": p = 5432, ...} = cfg.db;
const {"host": h, ...others} = cfg.db;            # others = the other keys
const [k, {"port": p}] = entry;
map(entries(o), fn([k, v]) { k + "=" + str(v) })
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

## Spread

```
[...a, 4, ...b]
{...defaults, "port": 8081}
f(...args)
```

- In an array or a call, each spread value must be an array.
- In an object, each spread value must be an object. A later entry may
  override a key that came from a spread; two keys written out
  explicitly are still an error.

## Built-in functions

Conventions:

- `x?` marks an optional argument.
- Built-ins return new values and never change their arguments.
- Arguments are never converted; a wrong type is an error.
- String positions and lengths count Unicode code points.
- Callbacks must take exactly the arguments shown.
- Any built-in can be passed as a value, and hidden by a `const`.

### Types and conversion

| Function | Result |
|---|---|
| `type(x)` | The type name: `"null"`, `"bool"`, `"int"`, `"float"`, `"string"`, `"array"`, `"object"`, `"function"` |
| `str(x, base?)` | `x` as a string. Works on null, bool, int, float, and string; arrays and objects need `to_json`. `base` (2 to 36) is for ints only: `str(255, 16)` → `"ff"` |
| `int(x, base?)` | An int from an int, a float (dropping the fraction: `int(-3.7)` → `-3`), or a string of digits with an optional sign: `int("ff", 16)` → `255`. `nan`, infinities, out-of-range values, and other strings are errors |
| `float(x)` | A float from an int, a float, or a string such as `"1.5"`, `"1e3"`, `"nan"`, `"inf"`, `"-inf"` |
| `bool(x)` | A bool from a bool, `"true"`, or `"false"`. Anything else is an error |
| `truthy(x)` | `false` for `null`, `false`, `0`, `0.0`, `nan`, `""`, `[]`, and `{}`; `true` for anything else |
| `fixed(x, digits)` | A number as a string with exactly `digits` decimals (0 to 20), rounding halves away from zero: `fixed(2, 3)` → `"2.000"` |
| `to_json(x)` | Compact JSON text. Floats always have a `.` or exponent. `nan`, infinities, and functions are errors |
| `from_json(s)` | The value of JSON text. Numbers with `.` or an exponent become floats, others ints |
| `is_nan(x)`, `is_inf(x)` | Whether a number is `nan`, or `inf` or `-inf` |

A float in `str` or `to_json` is the shortest text that reads back as the
same float, and always contains a `.` or an exponent: `str(3.0)` →
`"3.0"`, `str(1e300)` → `"1e300"`, `str(0.1)` → `"0.1"`.

### Math

| Function | Result |
|---|---|
| `abs(x)` | Absolute value, same type as `x` |
| `sign(x)` | `-1`, `0`, or `1` (an int); `nan` is an error |
| `min(a, b, ...)`, `max(a, b, ...)` | The smallest or largest of two or more numbers, returned unchanged. `nan` if any argument is `nan` |
| `clamp(x, low, high)` | `x` limited to `low..high` |
| `floor(x)`, `ceil(x)`, `trunc(x)` | An int: rounded down, up, or toward zero |
| `round(x, digits?)` | Without `digits`, an int, with halves rounded away from zero: `round(2.5)` → `3`, `round(-2.5)` → `-3`. With `digits` (0 to 15), a float: `round(3.14159, 2)` → `3.14` |
| `sqrt(x)`, `exp(x)`, `ln(x)`, `log2(x)`, `log10(x)` | A float, following IEEE: `sqrt(-1)` is `nan`, `ln(0)` is `-inf` |

`floor`, `ceil`, `trunc`, and `round` without `digits` give an error for
`nan`, an infinity, or a result outside the int range; given an int,
they return it unchanged. Use `**` for powers.

### Strings

| Function | Result |
|---|---|
| `upper(s)`, `lower(s)` | Upper or lower case (Unicode, independent of locale) |
| `trim(s)`, `trim_start(s)`, `trim_end(s)` | `s` without leading and/or trailing whitespace |
| `starts_with(s, part)`, `ends_with(s, part)` | Bool |
| `strip_prefix(s, part)`, `strip_suffix(s, part)` | `s` without `part` at the start or end; `s` unchanged if it is not there |
| `replace(s, from, to)` | Every occurrence of `from` replaced; an empty `from` is an error |
| `split(s, sep)` | The pieces between each `sep`; an empty `sep` is an error |
| `join(xs, sep)` | An array of strings joined with `sep` |
| `chars(s)` | An array of one-character strings |
| `repeat(s, n)` | `s` repeated `n` times (`n` ≥ 0) |
| `pad_left(s, width, fill?)`, `pad_right(s, width, fill?)` | `s` padded to `width` characters with `fill`, a one-character string (a space by default). Longer strings are unchanged |

### Strings and collections

| Function | Result |
|---|---|
| `len(x)` | The length of a string, array, or object |
| `contains(x, item)` | Whether string `x` contains the string `item`, or array `x` contains an element `== item` |
| `index_of(x, item)` | The first position of `item` in a string or array, or `null` |
| `slice(x, start, end?)` | Part of a string or array from `start` up to, not including, `end` (the end by default). Negative positions count from the end; positions out of range are clamped |

### Arrays

| Function | Result |
|---|---|
| `map(xs, f)` | `[f(x) for each x]` |
| `filter(xs, f)` | The elements for which `f(x)` is `true` |
| `reduce(xs, init, f)` | `f(...f(f(init, x0), x1)..., xn)` |
| `find(xs, f)` | The first element for which `f(x)` is `true`, or `null` |
| `any(xs, f)`, `all(xs, f)` | Whether `f(x)` is `true` for some or every element; they stop as soon as the answer is known. `any([])` is `false`, `all([])` is `true` |
| `sort(xs)` | Sorted, stable. Elements must be all numbers or all strings; `nan` sorts last |
| `sort_by(xs, f)` | Sorted, stable, by the key `f(x)`, with the same rules for keys |
| `reverse(xs)` | Reversed |
| `unique(xs)` | Each distinct element (by `==`) once, keeping the first |
| `flatten(xs)` | One level of nesting removed: `flatten([1, [2, [3]]])` → `[1, 2, [3]]` |
| `zip(a, b)` | `[[a0, b0], [a1, b1], ...]`, as long as the shorter array |
| `enumerate(xs)` | `[[0, x0], [1, x1], ...]` |
| `range(start, end, step?)` | Ints from `start` up to, not including, `end`; `step` is 1 by default, may be negative, and cannot be 0: `range(0, 10, 3)` → `[0, 3, 6, 9]` |
| `sum(xs)` | The sum of an array of numbers: an int if all are ints, else a float; `0` if empty |

Callbacks must return a bool where one is expected (`filter`, `find`,
`any`, `all`).

### Objects

| Function | Result |
|---|---|
| `keys(o)`, `values(o)` | The keys or values, in order |
| `entries(o)` | `[[key, value], ...]` |
| `from_entries(xs)` | An object from `[[key, value], ...]`; duplicate keys are an error |
| `has(o, key)` | Whether `o` has `key`, even if its value is `null` |
| `merge(a, b, ...)` | One object with the keys of all; later objects win. Top level only |
| `merge_deep(a, b, ...)` | Like `merge`, but merges nested objects too. Arrays and other values are replaced |
| `pick(o, keys)`, `omit(o, keys)` | Only the listed keys, or all but them. Missing keys are ignored |
| `map_values(o, f)` | The same keys, with each value `v` replaced by `f(v)` |

### Paths

Path functions work on the text of a path and never touch the disk. They
follow the rules of the operating system rex runs on. On Windows, both
`/` and `\` separate parts, and drive letters (`C:\`) and network paths
(`\\server\share`) are understood.

| Function | Result |
|---|---|
| `path_join(a, b, ...)` | The parts joined with the system's separator. A part after the first that is absolute is an error |
| `path_dir(p)` | The parent: `path_dir("/a/b.log")` → `"/a"`. `null` for a root such as `/` or `C:\`; `""` for a bare name |
| `path_base(p)` | The last part: `"/logs/app.log.gz"` → `"app.log.gz"` |
| `path_stem(p)` | The last part without its last extension: `"app.log"` |
| `path_ext(p)` | The last extension, without the dot: `"gz"`; `""` if there is none. A leading dot is not an extension: `path_ext(".bashrc")` → `""` |
| `path_is_absolute(p)` | Bool |
| `path_native(p)` | On Windows, `p` with every `/` changed to `\`. Elsewhere, `p` unchanged |

There is no `normalize`: removing `..` from the text gives the wrong
answer when a symbolic link is involved.

### Files

Files can be read only when the program using rex turns file access on
and gives a root directory. `rata install` does, with `$RATA` as the
root. Without file access, `glob` is a `rex.io.disabled` error.

| Function | Result |
|---|---|
| `glob(pattern)` | The files matching `pattern`, as an array of paths, sorted. `[]` if none match |

- A relative pattern starts from the root and gives relative paths:
  `glob("*/include/cron.toml")` → `["bar/include/cron.toml",
  "foo/include/cron.toml"]`. An absolute pattern (`/etc/*.toml`,
  `C:/x/*.toml`) gives absolute paths.
- `/` separates the parts of a pattern on every system, and the paths
  returned use `/`. `..` and `.` are allowed.
- In each part, `*` matches any run of characters (including a leading
  `.`) but never `/`, `?` matches one character, `[a-z]` and `[!a-z]`
  match one character in or not in a set, `{a,b}` matches either
  alternative, and `\` makes the next character literal.
- Only files are returned, not directories.
- A pattern without any of `* ? [ {` is a way to test whether a file
  exists: `glob("core/cfg/extra.toml")` is `[]` or the one path.

### Regex

Regexes use the syntax of Rust's `regex` crate: character classes,
repetition (`*`, `+`, `?`, `{m,n}`), groups, named groups
`(?<name>...)`, and the flags `(?i)`, `(?m)`, `(?s)`, `(?x)`. Matching
always takes time proportional to the text, so no pattern can hang. In
exchange, backreferences (`\1`) and lookaround (`(?=`, `(?<=`) are not
supported. Write patterns as raw strings: `'\d+'`. Note that `\d` and
`\w` match Unicode digits and letters; use `[0-9]` for ASCII digits.

| Function | Result |
|---|---|
| `re_test(s, pattern)` | Whether `pattern` matches anywhere in `s` |
| `re_match(s, pattern)` | The first match (below), or `null` |
| `re_match_all(s, pattern)` | An array of every non-overlapping match |
| `re_replace(s, pattern, with)` | Every match replaced by `with`, in which `$1` or `${1}` is a group, `${name}` a named group, and `$$` a `$` |
| `re_split(s, pattern)` | The pieces of `s` between matches |

A match is an object:

```
re_match("api-8081", '(?<name>[a-z]+)-(\d+)')
→ {"text": "api-8081", "start": 0, "groups": ["api", "8081"], "named": {"name": "api"}}
```

`text` is the whole match and `start` its position in code points.
`groups[0]` is the first group, and a group that did not take part is
`null`. Write `${1}a`, not `$1a`, when a group is followed by a letter or
digit.

### System

| Function | Result |
|---|---|
| `env(name, default?)` | The environment variable `name` as a string. If it is unset, `default`, or an error without one. A variable set to `""` is `""`. Names are case-insensitive on Windows |
| `os()` | `"linux"`, `"macos"`, `"windows"`, or another lowercase name |
| `arch()` | `"x86_64"`, `"aarch64"`, or another architecture name |
| `hostname()` | The host's name |
| `cpus()` | The number of CPUs available to rata |

These are the only built-ins whose results depend on the machine. A
program using rex may turn them off.

### Errors

| Function | Result |
|---|---|
| `error(message)` | Stops with the error `rex.user.error` and `message` |
| `assert(condition, message?)` | `true` if `condition` is `true`; otherwise stops with `rex.user.assert` |

```
env("DB", null) ?? error("set DB first")
const p = int(env("PORT")); assert(p > 1024, "PORT must be above 1024"); p
```

## TOML templates

`rata install` renders each `$RATA/*/cfg/*.toml` (other than `work/cfg`)
into `$RATA/work/cfg`. Two forms are recognized in a source file:

```ebnf
substitution = "{{" sequence "}}" ;
block        = "{%" item { item } "%}" ;
item         = statement | expressions ;
statement    = "if" value | "elif" value | "else"
             | "for" pattern "in" value | "end"
             | "include" value ;
expressions  = value { ";" value } [ ";" ] ;
```

Text inside a TOML comment is copied as it is, without looking for any
of these.

### Substitutions: `{{ ... }}`

A substitution is replaced by its value. Its `const`s are local to it.

```toml
port  = {{ base + 1 }}                     # port  = 8081
hosts = {{ split("a,b", ",") }}            # hosts = ["a", "b"]
db    = {{ {"host": "x", "port": 5432} }}  # db    = { host = "x", port = 5432 }
path  = "{{ rata.root }}/log"              # path  = "/opt/rata/log"
{{ "key-" + name }} = 1                    # key-W1 = 1
```

- **Outside a TOML string**, the value is written as TOML:

  | Value | Written as |
  |---|---|
  | int | `8081` |
  | float | `1.5`, `3.0`, `1e300`, `nan`, `inf`, `-inf` |
  | bool | `true`, `false` |
  | string | A basic string, escaped: `"a\"b\nc"` |
  | array | An inline array: `[1, "a"]` |
  | object | An inline table: `{ host = "x", port = 5432 }` |
  | `null`, function | Error |

  Everything is written on one line.

- **As a key** (before `=`, or inside `[...]` and `[[...]]` headers), the
  value must be a string. It is written bare if it is a valid bare key
  (`A-Za-z0-9_-`), and quoted otherwise.

- **Inside a TOML string**, the value must be a string, number, or bool,
  and is inserted as text. In a basic string (`"..."` or `"""..."""`) it
  is escaped as needed. In a literal string (`'...'` or `'''...'''`) it
  is inserted as it is, and a value that a literal string cannot hold
  without changing the line numbers (a `'`, a line break, or another
  control character) is an error.

- A substitution may span lines, except inside a TOML string. Its value
  is still written on one line, followed by enough blank lines to keep
  every later line on the same line number.

- A literal `{{` is written `{{ "{{" }}`. `}}` alone needs no escaping.

- The end of a substitution is found by parsing, so `{{ {"a": {"b": 1}} }}`
  works.

### Blocks: `{% ... %}`

A block holds rex expressions and statements. Expressions run for their
names; their values are ignored:

```toml
{%
  const base = 8080;          # comments work here
  const port = fn(n) { base + n };
%}
```

- A block starts at the beginning of a line (after any spaces), and
  nothing may follow its `%}` on the same line. It may span lines.
- Names defined by its expressions are visible in every later line of
  the file. All blocks in a file share one scope (except inside an `if`
  branch or a `for` pass), so a name cannot be defined twice in a file.
- In the output, each of its lines becomes a blank line, or a `#@`
  marker for a statement.

A statement starts with one of the words `if`, `elif`, `else`, `for`,
`end`, or `include`:

- The header of `if`, `elif`, `for`, and `include` ends at the end of
  its line, or at `%}`. A line break inside `()`, `[]`, or `{}`, or in a
  string, does not end it, so a long condition can be wrapped inside
  brackets.
- `else` and `end` stand alone.
- Expressions end at `%}` or at a statement. An expression followed by a
  statement needs a `;` between them; without one, the error is
  ``missing `;` before `if` ``.

### `if` and `for`

```toml
{% if os() == "windows" %}
[[service]]
name = "WINHELPER"
{% elif os() == "macos" %}
...
{% else %}
...
{% end %}

{% for [i, name] in enumerate(workers) %}
[[service]]
name = "{{ name }}"
port = {{ 8080 + i }}
{% end %}
```

- `if` and `elif` conditions must be bool. `for` needs an array
  (`rex.type.operand` otherwise); its pattern is matched against each
  element.
- The body of an `if` branch or a `for` loop is everything up to the
  next `elif`, `else`, or `end` at the same level: TOML lines, other
  blocks, and statements in the same block. So an `if` may open in one
  block and end in another, and a whole `if` may fit in one block:

  ```toml
  {%
    const win = os() == "windows";
    if win
      include "core/include/windows-jobs.toml"
    end
  %}
  ```

- Each branch and each pass of a loop has its own scope: names defined
  inside are not visible after its `end`.
- Statements can nest. Every `if` and `for` must end in the file it
  starts in.

### `include`

`include` renders other template files and writes them where the
statement is. It takes a path, or an array of paths:

```toml
{% include "core/include/extra-jobs.toml" %}
{% include glob("*/include/cron.toml") %}
```

- Relative paths start from the file root (`$RATA` for `rata install`),
  and `..` is allowed; absolute paths are used as they are. File access
  must be on (`rex.io.disabled` otherwise; see [Files](#files)).
- A single path must exist (`rex.template.include_missing`). An array
  may be empty, and then nothing is included; `glob()` returns `[]`
  when nothing matches, so `include glob(...)` is how to include a file
  only if it exists.
- Each file is a full template, rendered in a scope of its own: it
  cannot see the names of the file that includes it, and its names are
  not visible after the `include`. For `rata install`, its `rata.file`
  and `rata.package` describe the included file (see [Predefined
  names](#predefined-names)).
- An included file may include others. A file that includes itself,
  directly or not, is an error (`rex.template.include_cycle`), and so is
  nesting deeper than the limit (`rex.limit.include`).
- `include` may be used inside `if` and `for`.

TOML has no way to end a table, so a key after an `include` would belong
to the last table of the included file. Two checks prevent that, so a
mistake is found on every machine, not only where some file happens to be
included:

- In a file, after an `include` (even one that included nothing), a key
  may not come before the next table header. Blank lines, comments, and
  further includes are fine. Keep includes at the end of the file.
- An included file must start with a table header, not a key: it holds
  only tables such as `[[job]]` or `[[service]]`, and no `version`.

Both are `rex.template.after_include` errors.

### Line markers: `#@`

Statements become `#@` comments in the output, on their own line when
they can be. Each one ends with `[file:line]`, the source line of the next
output line, so the source of any output line is the nearest `#@` above
it plus the distance down from it. The last line of every output file is
a `#@` footer.

Source `core/cfg/service.toml`:

```toml
 1  {%
 2    const workers = ["W1", "W2", "W3"];
 3  %}
 4  {% if os() == "windows" %}
 5  [[service]]
 6  name = "WINHELPER"
 7  {% end %}
 8
 9  {% for name in workers %}
10  [[service]]
11  name = "{{ name }}"
12  {% end %}
13
14  [[service]]
15  name = "RATA_MONITOR"
```

Output `work/cfg/service.toml` on macOS:

```toml
 1
 2
 3
 4  #@ if os() == "windows" → false                       [core/cfg/service.toml:5]
 5
 6
 7  #@ end if                                             [core/cfg/service.toml:8]
 8
 9  #@ for name in workers: pass 1 of 3, name = "W1"      [core/cfg/service.toml:10]
10  [[service]]
11  name = "W1"
12  #@ for name in workers: pass 2 of 3, name = "W2"      [core/cfg/service.toml:10]
13  [[service]]
14  name = "W2"
15  #@ for name in workers: pass 3 of 3, name = "W3"      [core/cfg/service.toml:10]
16  [[service]]
17  name = "W3"
18  #@ end for                                            [core/cfg/service.toml:13]
19
20  [[service]]
21  name = "RATA_MONITOR"
22  #@ generated from core/cfg/service.toml by rata install 0.7.0 at 2026-12-01 10:15:00.000000000 -0500
```

- Without `for` loops and includes, every output line has the same
  number as its source line.
- A loop with no passes writes one marker: `#@ for name in workers: no
  passes`.
- Conditions and values in markers are shortened to about 60
  characters.

Each included file is written between a `begin` marker, which names every
file it was included through, and an `end` marker. Source
`core/cfg/cron.toml`:

```toml
 1  version = 1
 2
 3  [[job]]
 4  name = "ARCHIVE"
 5  {% include glob("*/include/cron.toml") %}
```

with `foo/include/cron.toml`:

```toml
 1  [[job]]
 2  name = "FOO_CLEANUP"
 3  {% include "foo/include/extra.toml" %}
```

and `foo/include/extra.toml`:

```toml
 1  [[job]]
 2  name = "FOO_EXTRA"
```

gives (markers shortened here):

```toml
 1  version = 1
 2
 3  [[job]]
 4  name = "ARCHIVE"
 5  #@ include glob("*/include/cron.toml")     [core/cfg/cron.toml:6]
 6  #@ begin foo/include/cron.toml, included from core/cfg/cron.toml:5 [foo/include/cron.toml:1]
 7  [[job]]
 8  name = "FOO_CLEANUP"
 9  #@ include "foo/include/extra.toml"        [foo/include/cron.toml:4]
10  #@ begin foo/include/extra.toml, included from foo/include/cron.toml:3 ← core/cfg/cron.toml:5 [foo/include/extra.toml:1]
11  [[job]]
12  name = "FOO_EXTRA"
13  #@ end foo/include/extra.toml              [foo/include/cron.toml:4]
14  #@ end foo/include/cron.toml               [core/cfg/cron.toml:6]
15  #@ generated from core/cfg/cron.toml by rata install 0.8.0 at 2026-12-05 10:15:00.000000000 -0500
```

When `rata install` reports an error in an included file, it names the
file and line, and each file it was included from:

```
error: work/cfg/cron.toml:12:1: unknown field `shedule` ...
  = source: foo/include/extra.toml:2
  = included from foo/include/cron.toml:3
  = included from core/cfg/cron.toml:5
```

### Predefined names

| Name | Value |
|---|---|
| `rata.root` | The `$RATA` directory |
| `rata.version` | The rata version, such as `"0.7.0"` |
| `rata.version_major`, `rata.version_minor`, `rata.version_patch` | Its parts as ints |
| `rata.file` | The source file, relative to `$RATA`: `"core/cfg/service.toml"`. In an included file, its path as the `include` gave it: `"foo/include/cron.toml"` |
| `rata.target` | The output file, relative to `$RATA`: `"work/cfg/service.toml"` (in an included file too) |
| `rata.package` | The directory the source is in: `"core"`. In an included file, the first part of its path under `$RATA` (`"foo"`), or `""` for a file outside `$RATA` |

`rata` cannot be changed, but a `const` in an inner scope may hide it.
`rata.root` is fixed when `rata install` runs; in `command` lines, keep
using `${RATA}`, which is replaced when the service starts.

## Limits

| Limit | Default | Error |
|---|---|---|
| Call depth | 256 | `rex.limit.depth` |
| Nesting while parsing | 256 | `rex.limit.nesting` |
| Steps (operations evaluated) | 10 million | `rex.limit.steps` |
| String length | 16 MiB | `rex.limit.size` |
| Array or object size | 1 million entries | `rex.limit.size` |
| Compiled regex size | 1 MiB | `rex.limit.regex` |
| Template `include` nesting | 16 | `rex.limit.include` |

A program using rex may change each limit.

## Errors

Every error has a code of the form `rex.<category>.<kind>`. The
categories below are fixed; new kinds may be added. Messages are for
people and may be reworded; codes do not change.

rex parses and checks a whole program before evaluating any of it, so
syntax errors and most name errors stop it before anything runs. It
reports the first error it finds.

```
error[rex.type.operand]: cannot add string and int
  --> core/cfg/service.toml:14:22
   |
14 | name = {{ "api-" + n }}
   |           ^^^^^^^^^^ string + int
   = hint: convert with str(n)
   = in fn worker_name, defined at core/cfg/service.toml:5:20
   = called from core/cfg/service.toml:14:12
   = in for pass 2 of 3 (name = "W2"), core/cfg/service.toml:9
```

### `rex.syntax`: the text is not valid rex

| Kind | Example |
|---|---|
| `.token` | `1 +`, `a < b < c`, `f(x = 1)`; a statement right after an expression without `;` |
| `.unclosed` | An unclosed string, comment, or bracket; reported where it opens |
| `.number` | `0x`, `012`, `1e400`, an int too big for 64 bits |
| `.escape` | `"\q"`, a `\u` escape of an unpaired surrogate |
| `.key` | Duplicate literal keys: `{"a": 1, "a": 2}` |
| `.pattern` | `[...a, ...b]`, a parameter without a default after one with a default |
| `.reserved` | A reserved word or keyword used as a name: `const local = 1`, `const include = 1` |

### `rex.name`: a problem with a name

| Kind | Example |
|---|---|
| `.unknown` | `prot + 1` (hint: did you mean `port`?). `{host: 1}` hints that the key may need quotes |
| `.duplicate` | `const a = 1; const a = 2` in one scope |
| `.uninitialized` | `const x = x + 1`; a name read before its `const` has run |

### `rex.type`: the wrong type of value

| Kind | Example |
|---|---|
| `.operand` | `"api-" + 1`, `-"x"`, `1 < "2"` |
| `.condition` | A condition that is not a bool, in `? :`, `&&`, `\|\|`, `!`, `if`, or a callback |
| `.call` | Calling something that is not a function: `5(1)` |
| `.arguments` | The wrong number of arguments, or a built-in given the wrong type: `upper(5)` |
| `.index` | `[1, 2]["a"]`, `{"a": 1}[0]`, `"abc"[0]`, `5?.x` |
| `.key` | An object key that is not a string: `{1: "x"}` |
| `.spread` | Spreading an object into an array, or a non-array into a call |
| `.pattern` | An array pattern given an object, or the reverse |

### `rex.value`: the right type, but a bad value

| Kind | Example |
|---|---|
| `.key` | A missing key: `{"a": 1}.b` |
| `.index` | An index out of range: `[1, 2][5]` |
| `.pattern` | A shape mismatch: `const [a, b] = [1, 2, 3]`, or an extra key without `...` |
| `.duplicate` | Computed keys that collide: `{k: 1, k: 2}` |
| `.overflow` | `9223372036854775807 + 1` |
| `.division` | An int divided by zero: `1 / 0`, `1 // 0`, `1 % 0` |
| `.convert` | `int("abc")`, `bool("yes")`, `int(nan)`, `floor(inf)` |
| `.argument` | A value a built-in or operator cannot use: `range(0, 5, 0)`, `split(s, "")`, `repeat(s, -1)`, `2 ** -1` |
| `.regex` | An invalid regex pattern |
| `.path` | An absolute part in `path_join`: `path_join("a", "/b")` |
| `.json` | Invalid JSON text, or `to_json(nan)` |
| `.env` | An unset environment variable with no default |

### `rex.limit`: a limit was reached

See [Limits](#limits): `.depth`, `.nesting`, `.steps`, `.size`, `.regex`,
`.include`.

### `rex.io`: reading files

| Kind | Example |
|---|---|
| `.disabled` | `glob()` or `include` when the program using rex has not turned file access on |
| `.read` | A file or directory that exists but cannot be read |

### `rex.user`: raised on purpose

| Kind | Example |
|---|---|
| `.error` | `error("set DB first")` |
| `.assert` | `assert(port > 1024)` |

### `rex.template`: a template problem

| Kind | Example |
|---|---|
| `.syntax` | An unclosed `{{` or `{%`; an `end` with nothing to end; an `if` or `for` without its `end`; `elif` or `else` without an `if`, or after `else`; a block that does not take up its whole lines |
| `.render` | A value that cannot be written: `null`, a function, an array or object inside a TOML string, a multi-line `{{ }}` inside a TOML string, a non-string key, or a character a literal TOML string cannot hold |
| `.include_missing` | `include "nope.toml"` when the file does not exist |
| `.include_cycle` | A file that includes itself, directly or through others |
| `.after_include` | A key after an `include`, before a table header; or an included file that starts with a key |

### Error fields

Programs using rex get each error as fields as well as text:

| Field | Meaning |
|---|---|
| `code` | For example `"rex.value.key"` |
| `message` | Text for people; may change between versions |
| `source`, `line`, `column`, `end_line`, `end_column` | Where the error is |
| `hint` | A likely fix, or empty |
| `trace` | The function calls, innermost first, each with a name (or "fn at 5:20") and a position |
| `template` | In a template, the `if` branch or `for` pass that was running |
| `included_from` | In an included template, where it was included from, nearest first (`core/cfg/cron.toml:5`) |
