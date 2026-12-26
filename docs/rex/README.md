# Part II. The Rata Expression Language (REX)

<!-- nav -->
[← 19. Running rata archive](../archive/running.md) · [Contents](../README.md) · [20. A first look at REX →](tutorial.md)
<!-- /nav -->

**REX**, the rata expression language, is a small language for computing
values. rata uses it in its config files: `rata install` reads every
`$RATA/*/cfg/*.toml`, evaluates the REX in it, and writes the result to
`$RATA/work/cfg`, where rata reads it. So a config file can compute a
port, repeat a service for each worker, leave out a section on one
operating system, or pull in the services of every package installed. How
the folders of a rata install fit together is in
[A rata install](../intro/install-layout.md).

<!-- toml: fragment -->
```toml
{%
  const base    = 9100;
  const workers = ["W1", "W2", "W3"];
  const port    = fn(i) { base + i };
%}
{% for [i, name] in enumerate(workers) %}
[[service]]
name  = "{{ name }}"
start = "${RATA}/bin/worker --id {{ lower(name) }} --port {{ port(i) }}"
{% end %}
```

That template becomes three `[[service]]` tables, W1 to W3, on ports 9100
to 9102.

REX in short:

- Everything is an expression, and every expression has a value.
- Names are constants (`const`); values never change.
- Values are JSON's, plus a separate int type and real `nan` and `inf`.
- Nothing is converted implicitly, and conditions must be `true` or
  `false`.
- Functions are values: `fn(x) { x * 2 }`.
- Every JSON document is a valid REX expression.

REX is new in rata 0.7.0; template statements (`if`, `for`) and `include`
are new in 0.8.0. The language is a Rust library, `rata::rex`, which Rust programs can
embed ([Embedding REX](../develop/rust/embedding-rex.md)); it is meant
to be callable from programs in C, C++, Python, Java, and JavaScript
too.

## How this part is organized

[A first look at REX](tutorial.md) edits the config of a new rata install
and runs `rata install`: substitutions, a loop, a condition, a package's
include, and an error. The chapters after it are the language, one topic
each: [values and syntax](values-and-syntax.md),
[operators, names, and scope](operators-and-scope.md),
[functions](functions.md), [TOML templates](templates.md), and
[errors](errors.md).

Two chapters of the Reference list what these chapters only sample:
[REX built-in functions](../reference/rex-functions.md) and
[REX error codes](../reference/rex-errors.md). The reasons behind the
rules are in [Design: rex and `rata install`](../design/rex.md).

<!-- part-contents -->
- [20. A first look at REX](tutorial.md)
  <br>[A new install](tutorial.md#a-new-install) · [Three workers](tutorial.md#three-workers) · [A condition](tutorial.md#a-condition) · [A package](tutorial.md#a-package) · [An error](tutorial.md#an-error) · [Next](tutorial.md#next)
- [21. Values and syntax](values-and-syntax.md)
  <br>[Values](values-and-syntax.md#values) · [Every JSON document is REX](values-and-syntax.md#every-json-document-is-rex) · [Lexical rules](values-and-syntax.md#lexical-rules) · [Grammar](values-and-syntax.md#grammar)
- [22. Operators, names, and scope](operators-and-scope.md)
  <br>[Operators](operators-and-scope.md#operators) · [Constants](operators-and-scope.md#constants) · [Scope](operators-and-scope.md#scope) · [Access](operators-and-scope.md#access)
- [23. Functions](functions.md)
  <br>[Writing a function](functions.md#writing-a-function) · [Defaults and rest parameters](functions.md#defaults-and-rest-parameters) · [Destructuring](functions.md#destructuring) · [Spread](functions.md#spread) · [Calling built-ins](functions.md#calling-built-ins)
- [24. TOML templates](templates.md)
  <br>[Substitutions](templates.md#substitutions) · [Blocks](templates.md#blocks) · [`if` and `for`](templates.md#if-and-for) · [`include`](templates.md#include) · [Line markers](templates.md#line-markers) · [Predefined names](templates.md#predefined-names)
- [25. Errors](errors.md)
  <br>[Reading an error](errors.md#reading-an-error) · [Errors in included files](errors.md#errors-in-included-files) · [Raising an error](errors.md#raising-an-error) · [Error codes](errors.md#error-codes) · [Limits](errors.md#limits)
<!-- /part-contents -->

<!-- nav -->
[← 19. Running rata archive](../archive/running.md) · [Contents](../README.md) · [20. A first look at REX →](tutorial.md)
<!-- /nav -->
