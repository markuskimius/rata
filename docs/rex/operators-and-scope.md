# 22. Operators, names, and scope

<!-- nav -->
[← 21. Values and syntax](values-and-syntax.md) · [Contents](../README.md) · [23. Functions →](functions.md)
<!-- /nav -->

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
| `const` | right | Defines a name; see [Constants](#constants) |
| `;` | left | Evaluates the left, then gives the right |

```rex
-2 ** 2                   → -4
2 ** 3 ** 2               → 512
"a" + "b"                 → "ab"
[1] + [2, 3]              → [1, 2, 3]
a < b < c                 → rex.syntax.token
!0                        → rex.type.condition
false && error("x")       → false
null ?? 5                 → 5
0 ?? 5                    → 0
false ? 1 : true ? 2 : 3  → 2
1 + 2; 3 + 4              → 7
```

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

```rex
7 / 2                     → 3.5
6 / 2                     → 3.0
7 // 2                    → 3
-7 // 2                   → -4
7.5 // 2                  → 3.0
-7 % 2                    → 1
1 + 1.5                   → 2.5
2 ** -1                   → rex.value.argument
2.0 ** -1                 → 0.5
1 / 0                     → rex.value.division
1.0 / 0                   → inf
-1 / 0.0                  → -inf
0.0 / 0                   → nan
1.0 % 0                   → nan
9223372036854775807 + 1   → rex.value.overflow
```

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

```rex
1 == 1.0                                  → true
9007199254740993 == 9007199254740992.0    → false
1 != "1"                                  → true
{"a": 1, "b": 2} == {"b": 2, "a": 1}      → true
[1, {"a": 2}] == [1.0, {"a": 2}]          → true
nan == nan                                → false
is_nan(nan)                               → true
upper == upper                            → rex.type.operand
"a" < "b"                                 → true
1 < "2"                                   → rex.type.operand
```

## Constants

`const name = value` defines a name. The value of the whole `const`
expression is the name's value:

```rex
const a = 2; a * 3        → 6
const a = 2               → 2
```

- A name has one value. There is no assignment, and defining the same
  name twice in one scope is an error.
- A name belongs to its whole scope. Reading it before its `const` has
  run is an error. That is what lets a function call itself, or two
  functions call each other:

  ```rex
  const fact = fn(n) { n <= 1 ? 1 : n * fact(n - 1) }; fact(5)    → 120

  const even = fn(n) { n == 0 ? true : odd(n - 1) };
  const odd  = fn(n) { n == 0 ? false : even(n - 1) };
  even(10)                                                         → true
  ```

```rex
const a = 1; const a = 2  → rex.name.duplicate
const x = x + 1           → rex.name.uninitialized
```

A `const` may take a pattern instead of a name, to take an array or
object apart; see [Destructuring](functions.md#destructuring).

## Scope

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

```rex
(const t = 1) + t                                       → 2
const f = fn() { const a = 2; a }; const a = 1; [f(), a] → [2, 1]
const upper = 5; upper                                  → 5
```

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

```rex
const o = {"db": {"host": "x"}};
o.db.host                 → "x"

const o = {"db": {"host": "x"}};
o.db.port                 → rex.value.key

const o = {"db": {"host": "x"}};
o.db?.port ?? 5432        → 5432

const o = {"db": {"host": "x"}};
o?.cache.size             → null

null?.cache.size          → null
[10, 20][-1]              → 20
[10, 20][5, 0]            → 0
[1, 2][5]                 → rex.value.index
{"k": null}["k", 1]       → null
{"k": null}?.["k"] ?? 1   → 1
"abc"[0]                  → rex.type.index
5?.x                      → rex.type.index
```

<!-- nav -->
[← 21. Values and syntax](values-and-syntax.md) · [Contents](../README.md) · [23. Functions →](functions.md)
<!-- /nav -->
