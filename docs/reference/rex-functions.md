# 56. REX built-in functions

<!-- nav -->
[← 55. Exit codes](exit-codes.md) · [Contents](../README.md) · [57. REX error codes →](rex-errors.md)
<!-- /nav -->

Every function [REX](../rex/README.md) has without defining it, by topic.
How to call them, and how to write your own, is in
[Functions](../rex/functions.md).

Conventions:

- `x?` marks an optional argument.
- Built-ins return new values and never change their arguments.
- Arguments are never converted; a wrong type is an error
  (`rex.type.arguments`).
- String positions and lengths count Unicode code points.
- Callbacks must take exactly the arguments shown.
- Any built-in can be passed as a value, and hidden by a `const`.

In the examples, `→` shows the value, or the code of the error.

## Types and conversion

| Function | Result |
|---|---|
| `type(x)` | The type name: `"null"`, `"bool"`, `"int"`, `"float"`, `"string"`, `"array"`, `"object"`, `"function"` |
| `str(x, base?)` | `x` as a string. Works on null, bool, int, float, and string; arrays and objects need `to_json`. `base` (2 to 36) is for ints only |
| `int(x, base?)` | An int from an int, a float (dropping the fraction), or a string of digits with an optional sign. `nan`, infinities, out-of-range values, and other strings are errors |
| `float(x)` | A float from an int, a float, or a string such as `"1.5"`, `"1e3"`, `"nan"`, `"inf"`, `"-inf"` |
| `bool(x)` | A bool from a bool, `"true"`, or `"false"`. Anything else is an error |
| `truthy(x)` | `false` for `null`, `false`, `0`, `0.0`, `nan`, `""`, `[]`, and `{}`; `true` for anything else |
| `fixed(x, digits)` | A number as a string with exactly `digits` decimals (0 to 20), rounding halves away from zero |
| `to_json(x)` | Compact JSON text. Floats always have a `.` or exponent. `nan`, infinities, and functions are errors |
| `from_json(s)` | The value of JSON text. Numbers with `.` or an exponent become floats, others ints |
| `is_nan(x)`, `is_inf(x)` | Whether a number is `nan`, or `inf` or `-inf` |

A float in `str` or `to_json` is the shortest text that reads back as the
same float, and always contains a `.` or an exponent.

```rex
type([])                  → "array"
str(255, 16)              → "ff"
str(3.0)                  → "3.0"
str(1e300)                → "1e300"
str(0.1)                  → "0.1"
str(null)                 → "null"
str([1])                  → rex.type.arguments
int(-3.7)                 → -3
int("ff", 16)             → 255
int("abc")                → rex.value.convert
float("1e3")              → 1000.0
float(2)                  → 2.0
bool("true")              → true
bool("yes")               → rex.value.convert
truthy([])                → false
truthy("x")               → true
fixed(2, 3)               → "2.000"
fixed(2.5, 0)             → "3"
to_json({"a": [1, 2.0, "x", null]})  → "{\"a\":[1,2.0,\"x\",null]}"
to_json(nan)              → rex.value.json
from_json("[1, 2.5]")     → [1, 2.5]
is_nan(nan)               → true
is_inf(-inf)              → true
```

## Math

| Function | Result |
|---|---|
| `abs(x)` | Absolute value, same type as `x` |
| `sign(x)` | `-1`, `0`, or `1` (an int); `nan` is an error |
| `min(a, b, ...)`, `max(a, b, ...)` | The smallest or largest of two or more numbers, returned unchanged. `nan` if any argument is `nan` |
| `clamp(x, low, high)` | `x` limited to `low..high` |
| `floor(x)`, `ceil(x)`, `trunc(x)` | An int: rounded down, up, or toward zero |
| `round(x, digits?)` | Without `digits`, an int, with halves rounded away from zero. With `digits` (0 to 15), a float |
| `sqrt(x)`, `exp(x)`, `ln(x)`, `log2(x)`, `log10(x)` | A float, following IEEE |

`floor`, `ceil`, `trunc`, and `round` without `digits` give an error for
`nan`, an infinity, or a result outside the int range; given an int,
they return it unchanged. Use `**` for powers.

```rex
abs(-2.5)                 → 2.5
sign(-2.5)                → -1
min(3, 1, 2)              → 1
max(1, 2.5)               → 2.5
max(1, nan)               → nan
clamp(5, 0, 3)            → 3
floor(-3.7)               → -4
ceil(-3.7)                → -3
trunc(-3.7)               → -3
floor(inf)                → rex.value.convert
round(2.5)                → 3
round(-2.5)               → -3
round(3.14159, 2)         → 3.14
round(5)                  → 5
sqrt(4)                   → 2.0
sqrt(-1)                  → nan
ln(0)                     → -inf
log10(1000)               → 3.0
exp(0)                    → 1.0
```

## Strings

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

```rex
upper("straße")           → "STRASSE"
lower("ABC")              → "abc"
trim("  a b \n")          → "a b"
trim_end("  a ")          → "  a"
starts_with("api-1", "api")       → true
ends_with("x.log", ".log")        → true
strip_prefix("api-1", "api-")     → "1"
strip_prefix("x", "api-")         → "x"
strip_suffix("x.log", ".log")     → "x"
replace("a-b-c", "-", "+")        → "a+b+c"
split("a,b,,c", ",")              → ["a", "b", "", "c"]
split("a", "")                    → rex.value.argument
join(["a", "b"], ",")             → "a,b"
chars("hé")                       → ["h", "é"]
repeat("ab", 2)                   → "abab"
pad_left("7", 3, "0")             → "007"
pad_right("ab", 4)                → "ab  "
pad_left("abcd", 2)               → "abcd"
```

## Strings and collections

| Function | Result |
|---|---|
| `len(x)` | The length of a string, array, or object |
| `contains(x, item)` | Whether string `x` contains the string `item`, or array `x` contains an element `== item` |
| `index_of(x, item)` | The first position of `item` in a string or array, or `null` |
| `slice(x, start, end?)` | Part of a string or array from `start` up to, not including, `end` (the end by default). Negative positions count from the end; positions out of range are clamped |

```rex
len("hé")                 → 2
len({"a": 1})             → 1
contains("hello", "ell")  → true
contains([1, 2], 2.0)     → true
index_of("héllo", "l")    → 2
index_of([1, 2], 3)       → null
slice("hello", 1, 3)      → "el"
slice([1, 2, 3], -2)      → [2, 3]
slice([1, 2, 3], 5)       → []
```

## Arrays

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
| `flatten(xs)` | One level of nesting removed |
| `zip(a, b)` | `[[a0, b0], [a1, b1], ...]`, as long as the shorter array |
| `enumerate(xs)` | `[[0, x0], [1, x1], ...]` |
| `range(start, end, step?)` | Ints from `start` up to, not including, `end`; `step` is 1 by default, may be negative, and cannot be 0 |
| `sum(xs)` | The sum of an array of numbers: an int if all are ints, else a float; `0` if empty |

Callbacks must return a bool where one is expected (`filter`, `find`,
`any`, `all`).

```rex
map(range(0, 3), fn(i) { 8080 + i })          → [8080, 8081, 8082]
filter([1, 5, 10], fn(x) { x > 3 })           → [5, 10]
filter([1], fn(x) { 1 })                      → rex.type.condition
reduce([1, 2, 3], 0, fn(acc, x) { acc + x })  → 6
find([1, 5, 10], fn(x) { x > 3 })             → 5
any([1, 5, 10], fn(x) { x > 3 })              → true
all([1, 5, 10], fn(x) { x > 3 })              → false
all([], fn(x) { x > 3 })                      → true
sort([3, 1.5, nan, 2])                        → [1.5, 2, 3, nan]
sort([1, "a"])                                → rex.type.arguments
sort_by(["ccc", "a", "bb"], fn(s) { len(s) }) → ["a", "bb", "ccc"]
reverse([1, 2])                               → [2, 1]
unique([1, 2, 1.0, 3])                        → [1, 2, 3]
flatten([1, [2, [3]]])                        → [1, 2, [3]]
zip([1, 2, 3], ["a", "b"])                    → [[1, "a"], [2, "b"]]
enumerate(["a", "b"])                         → [[0, "a"], [1, "b"]]
range(0, 10, 3)                               → [0, 3, 6, 9]
range(3, 0, -1)                               → [3, 2, 1]
range(0, 5, 0)                                → rex.value.argument
sum([1, 2.5])                                 → 3.5
sum([])                                       → 0
```

## Objects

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

```rex
keys({"b": 1, "a": 2})                        → ["b", "a"]
values({"b": 1, "a": 2})                      → [1, 2]
entries({"a": 1})                             → [["a", 1]]
from_entries([["a", 1]])                      → {"a": 1}
from_entries([["a", 1], ["a", 2]])            → rex.value.duplicate
has({"a": null}, "a")                         → true
merge({"a": 1, "b": 1}, {"b": 2})             → {"a": 1, "b": 2}
merge_deep({"a": {"x": 1, "y": [1]}}, {"a": {"y": [2]}})
→ {"a": {"x": 1, "y": [2]}}
pick({"a": 1, "b": 2}, ["b", "c"])            → {"b": 2}
omit({"a": 1, "b": 2}, ["b"])                 → {"a": 1}
map_values({"a": 1}, fn(v) { v * 10 })        → {"a": 10}
```

## Paths

Path functions work on the text of a path and never touch the disk. They
follow the rules of the operating system REX runs on. On Windows, both
`/` and `\` separate parts, and drive letters (`C:\`) and network paths
(`\\server\share`) are understood.

| Function | Result |
|---|---|
| `path_join(a, b, ...)` | The parts joined with the system's separator. A part after the first that is absolute is an error (`rex.value.path`) |
| `path_dir(p)` | The parent. `null` for a root such as `/` or `C:\`; `""` for a bare name |
| `path_base(p)` | The last part |
| `path_stem(p)` | The last part without its last extension |
| `path_ext(p)` | The last extension, without the dot; `""` if there is none. A leading dot is not an extension |
| `path_is_absolute(p)` | Bool |
| `path_native(p)` | On Windows, `p` with every `/` changed to `\`. Elsewhere, `p` unchanged |

There is no `normalize`: removing `..` from the text gives the wrong
answer when a symbolic link is involved.

```rex
path_base("/logs/app.log.gz")             → "app.log.gz"
path_stem("/logs/app.log.gz")             → "app.log"
path_ext("/logs/app.log.gz")              → "gz"
path_ext(".bashrc")                       → ""
path_dir("app.log")                       → ""
path_is_absolute("logs/app.log")          → false
```

On Linux and macOS:

```text
path_join("/opt/rata", "log", "api.log")  → "/opt/rata/log/api.log"
path_join("a", "/b")                      → rex.value.path
path_dir("/a/b.log")                      → "/a"
path_dir("/")                             → null
```

On Windows:

```text
path_join("C:\\rata", "log", "a.log")     → "C:\\rata\\log\\a.log"
path_native("C:/rata/log")                → "C:\\rata\\log"
path_dir("C:\\")                          → null
```

## Files

Files can be read only when the program using REX turns file access on
and gives a root directory. `rata install` does, with `$RATA` as the
root. Without file access, `glob` is a `rex.io.disabled` error.

| Function | Result |
|---|---|
| `glob(pattern)` | The files matching `pattern`, as an array of paths, sorted. `[]` if none match |

- A relative pattern starts from the root and gives relative paths. An
  absolute pattern (`/etc/*.toml`, `C:/x/*.toml`) gives absolute paths.
- `/` separates the parts of a pattern on every system, and the paths
  returned use `/`. `..` and `.` are allowed.
- In each part, `*` matches any run of characters (including a leading
  `.`) but never `/`, `?` matches one character, `[a-z]` and `[!a-z]`
  match one character in or not in a set, `{a,b}` matches either
  alternative, and `\` makes the next character literal.
- Only files are returned, not directories.
- A pattern without any of `* ? [ {` is a way to test whether a file
  exists: `glob("core/cfg/extra.toml")` is `[]` or the one path.

With packages `foo` and `bar` that each have `include/cron.toml`, and no
`core/cfg/extra.toml`:

```text
glob("*/include/cron.toml")   → ["bar/include/cron.toml", "foo/include/cron.toml"]
glob("core/cfg/extra.toml")   → []
```

## Regex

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

```rex
re_match("api-8081", '(?<name>[a-z]+)-(\d+)')
→ {"text": "api-8081", "start": 0, "groups": ["api", "8081"], "named": {"name": "api"}}
```

`text` is the whole match and `start` its position in code points.
`groups[0]` is the first group, and a group that did not take part is
`null`. Write `${1}a`, not `$1a`, when a group is followed by a letter or
digit.

```rex
re_test("api-8081", '\d+')                        → true
re_match("x", '\d')                               → null
re_match("x1", '(a)?(\d)').groups                 → [null, "1"]
map(re_match_all("a1b22", '\d+'), fn(m) { m.text }) → ["1", "22"]
re_replace("api-8081", '([a-z]+)-(\d+)', "$2-$1") → "8081-api"
re_replace("a1", '(\d)', "${1}b")                 → "a1b"
re_split("a1b22c", '\d+')                         → ["a", "b", "c"]
re_test("a", '(a)\1')                             → rex.value.regex
```

## System

| Function | Result |
|---|---|
| `env(name, default?)` | The environment variable `name` as a string. If it is unset, `default`, or an error (`rex.value.env`) without one. A variable set to `""` is `""`. Names are case-insensitive on Windows |
| `os()` | `"linux"`, `"macos"`, `"windows"`, or another lowercase name |
| `arch()` | `"x86_64"`, `"aarch64"`, or another architecture name |
| `hostname()` | The host's name |
| `cpus()` | The number of CPUs available to rata |

These are the only built-ins whose results depend on the machine. A
program using REX may turn them off.

```rex
env("NO_SUCH_VARIABLE", "default")        → "default"
env("NO_SUCH_VARIABLE", null) ?? "x"      → "x"
env("NO_SUCH_VARIABLE")                   → rex.value.env
type(hostname())                          → "string"
max(1, cpus() // 2) >= 1                  → true
```

## Errors

| Function | Result |
|---|---|
| `error(message)` | Stops with the error `rex.user.error` and `message` |
| `assert(condition, message?)` | `true` if `condition` is `true`; otherwise stops with `rex.user.assert` |

```rex
assert(1 < 2)                                          → true
assert(1 > 2, "no")                                    → rex.user.assert
env("NO_SUCH_VARIABLE", null) ?? error("set DB first") → rex.user.error
```

<!-- nav -->
[← 55. Exit codes](exit-codes.md) · [Contents](../README.md) · [57. REX error codes →](rex-errors.md)
<!-- /nav -->
