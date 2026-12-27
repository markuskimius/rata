# 79. REX error codes

<!-- nav -->
[← 78. REX built-in functions](rex-functions.md) · [Contents](../README.md) · [80. The RMP protocol →](rmp-protocol.md)
<!-- /nav -->

Every [REX](../rex/README.md) error has a code of the form
`rex.<category>.<kind>`. The codes are a stable API: a code never
changes, and the categories below are fixed, though new kinds may be
added. Messages are for people and may be reworded. How to read an
error, through includes too, is in [Errors](../rex/errors.md).

As `rata install` prints one:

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
```

## `rex.syntax`: the text is not valid REX

| Kind | Example |
|---|---|
| `.token` | `1 +`, `a < b < c`, `f(x = 1)`; an unclosed bracket, `[1, 2`, reported at the end; a statement right after an expression without `;` |
| `.unclosed` | An unclosed string or comment; reported where it opens |
| `.number` | `0x`, `012`, `1e400`, an int too big for 64 bits |
| `.escape` | `"\q"`, a `\u` escape of an unpaired surrogate |
| `.key` | Duplicate literal keys: `{"a": 1, "a": 2}` |
| `.pattern` | `[...a, ...b]`, a parameter without a default after one with a default |
| `.reserved` | A reserved word or keyword used as a name: `const local = 1`, `const include = 1` |

## `rex.name`: a problem with a name

| Kind | Example |
|---|---|
| `.unknown` | `prot + 1` (hint: did you mean `port`?: the closest defined name, at most two edits away, a swap of neighbouring letters counting as one; on a tie, a name in scope before a built-in). `{host: 1}` hints that the key may need quotes |
| `.duplicate` | `const a = 1; const a = 2` in one scope |
| `.uninitialized` | `const x = x + 1`; a name read before its `const` has run |

## `rex.type`: the wrong type of value

| Kind | Example |
|---|---|
| `.operand` | `"api-" + 1`, `-"x"`, `1 < "2"`; a `for` over something that is not an array |
| `.condition` | A condition that is not a bool, in `? :`, `&&`, `\|\|`, `!`, `if`, or a callback |
| `.call` | Calling something that is not a function: `5(1)` |
| `.arguments` | The wrong number of arguments, or a built-in given the wrong type: `upper(5)` |
| `.index` | `[1, 2]["a"]`, `{"a": 1}[0]`, `"abc"[0]`, `5?.x` |
| `.key` | An object key that is not a string: `{1: "x"}` |
| `.spread` | Spreading an object into an array, or a non-array into a call |
| `.pattern` | An array pattern given an object, or the reverse |

## `rex.value`: the right type, but a bad value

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

## `rex.limit`: a limit was reached

The limits and their defaults are in [Limits](../rex/errors.md#limits).

| Kind | Limit |
|---|---|
| `.depth` | Call depth |
| `.nesting` | Nesting while parsing |
| `.steps` | Steps (operations evaluated) |
| `.size` | String length, or array or object size |
| `.regex` | Compiled regex size |
| `.include` | Template `include` nesting |

## `rex.io`: reading files

| Kind | Example |
|---|---|
| `.disabled` | `glob()` or `include` when the program using REX has not turned file access on |
| `.read` | A file or directory that exists but cannot be read |

## `rex.user`: raised on purpose

| Kind | Example |
|---|---|
| `.error` | `error("set DB first")` |
| `.assert` | `assert(port > 1024)` |

## `rex.template`: a template problem

| Kind | Example |
|---|---|
| `.syntax` | An unclosed `{{` or `{%`; an `end` with nothing to end; an `if` or `for` without its `end`; `elif` or `else` without an `if`, or after `else`; a block that does not take up its whole lines |
| `.render` | A value that cannot be written: `null`, a function, an array or object inside a TOML string, a multi-line `{{ }}` inside a TOML string, a non-string key, or a character a literal TOML string cannot hold |
| `.include_missing` | `include "nope.toml"` when the file does not exist |
| `.include_cycle` | A file that includes itself, directly or through others |
| `.after_include` | A key after an `include`, before a table header; or an included file that starts with a key |

## Error fields

Programs using REX get each error as fields as well as text. In the
Rust library, `rata::rex::Error`, the position and `included_from` are
in its `location`.

| Field | Meaning |
|---|---|
| `code` | For example `"rex.value.key"` |
| `message` | Text for people; may change between versions |
| `source`, `line`, `column`, `end_line`, `end_column` | Where the error is |
| `hint` | A likely fix, if REX has one |
| `trace` | The function calls, innermost first, each with a name (or "fn at 5:20") and a position |
| `template` | In a template, the `if` branches and `for` passes that were running |
| `included_from` | In an included template, where it was included from, nearest first (`core/cfg/cron.toml:5`) |

<!-- nav -->
[← 78. REX built-in functions](rex-functions.md) · [Contents](../README.md) · [80. The RMP protocol →](rmp-protocol.md)
<!-- /nav -->
