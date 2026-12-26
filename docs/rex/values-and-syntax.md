# 21. Values and syntax

<!-- nav -->
[← 20. A first look at REX](tutorial.md) · [Contents](../README.md) · [22. Operators, names, and scope →](operators-and-scope.md)
<!-- /nav -->

A REX program is a sequence of expressions separated by `;`. Its value is
the value of the last one. There are no statements outside templates: a
`const`, a function, and an `a ? b : c` are expressions too, and each has
a value.

In the examples in this part, `→` shows the value an expression gives,
written as REX would write it, or the code of the error it stops with:

```rex
1 + 2 * 3                 → 7
"api-" + str(1)           → "api-1"
"api-" + 1                → rex.type.operand
```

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

```rex
type(1)                   → "int"
type(1.0)                 → "float"
type(upper)               → "function"
```

Values never change. To get a changed object, build a new one:

```rex
const o = {"host": "x", "port": 8080};
{...o, "port": 8081}      → {"host": "x", "port": 8081}
```

REX never converts a value implicitly. `"api-" + 1` is an error; write
`"api-" + str(1)`. Conditions must be bool; `truthy(x)` gives the loose
test when you want it:

```rex
truthy(0)                 → false
truthy("x")               → true
```

## Every JSON document is REX

JSON's literals, arrays, and objects are REX's, so any JSON text is a
REX expression with the same value. Numbers with a `.` or an exponent are
floats; others are ints:

```rex
{"name": "x", "n": [1, 2.5, 1E5, true, null]}
→ {"name": "x", "n": [1, 2.5, 100000.0, true, null]}
```

REX adds a trailing comma, comments, raw strings, and keys that are
expressions (see [Objects](#objects)).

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

```rex
0x1F                      → 31
0b101                     → 5
1_000                     → 1000
1e3                       → 1000.0
012                       → rex.syntax.number
1 /* inline */ + 2        → 3
```

A keyword or a reserved word cannot be a name:

```rex
const local = 1           → rex.syntax.reserved
```

### Strings

A `"..."` string takes JSON's escapes (`\"`, `\\`, `\n`, `\t`,
`\u00e9`, ...) and also `\u{1F600}` for any code point. A `'...'` string
is raw: a `\` in it is just a `\`, which suits Windows paths and regexes.
It cannot contain `'`.

```rex
"caf\u00e9 \u{1F600}"     → "café 😀"
'C:\logs'                 → "C:\\logs"
```

Both string forms may span lines. A line break inside a string is always
`\n`, whatever the file's line endings are, and indentation is kept as
written.

### Objects

Keys in an object literal are expressions, so a literal key is quoted,
as in JSON, and a name used as a key gives its value:

```rex
const k = "a"; {k: 1}     → {"a": 1}
```

Keywords may be used after `.`: `o.if` is the key `"if"`.

```rex
{"if": 1}.if              → 1
```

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

The operators are in [Operators, names, and scope](operators-and-scope.md),
functions and patterns in [Functions](functions.md).

<!-- nav -->
[← 20. A first look at REX](tutorial.md) · [Contents](../README.md) · [22. Operators, names, and scope →](operators-and-scope.md)
<!-- /nav -->
