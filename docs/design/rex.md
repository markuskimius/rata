# Appendix D. Design: rex and `rata install`

<!-- nav -->
[← Appendix C. Design: scheduled jobs (RATA_CRON)](cron.md) · [Contents](../README.md) · [Appendix E. Design: RMP, the rata messaging protocol →](rmp.md)
<!-- /nav -->

Status: built in rata 0.7.0 (2026-12-03). Steps 1 to 5 of the build order
are done; the bindings for other languages (step 6) are not. Template
statements and install-time includes were added in 0.8.0 (see
[Includes](#includes)).
[../rex.md](../rex.md) is the language reference; this file records the
design and the reasons for it.

Until now, `rata init` wrote the config files straight into
`$RATA/work/cfg`, and people edited them there. This design:

- moves the editable sources to `$RATA/<package>/cfg/*.toml` (`rata init`
  writes `core/cfg`);
- adds `rata install`, which renders every source into `$RATA/work/cfg`
  and makes the result read-only;
- adds **rex**, a small expression language, used in those sources and
  meant to be callable from any of the rata-supported programming
  languages: C, C++, Rust, Python, Java, and JavaScript.

## `rata install`

### Sources

- Every `$RATA/*/cfg/*.toml`, one directory level deep, except
  `$RATA/work/cfg`. `core` is written by `rata init`; add-on packages
  bring their own directory (`$RATA/<package>/cfg`).
- `<package>/cfg/<name>.toml` becomes `work/cfg/<name>.toml`.
- Two sources with the same file name in different packages are an
  error, for now. Later designs may define merging or overriding.
- Packages add entries to core's files with includes instead (see
  [Includes](#includes)): `$RATA/<package>/include/` is never read by
  itself, only through an `include` in a source.
- Sources are UTF-8.

### Steps

1. Take `work/run/rata.lock`, as other commands that change an install
   do.
2. Render every source into a new directory, `work/cfg.new`.
3. Validate the result: the files rata reads (`service.toml`,
   `monitor.toml`, `archive.toml`, `cron.toml`) get the same checks as
   `rata check`; every other file must be valid TOML.
4. If anything failed, report every file's first error, delete
   `work/cfg.new`, and exit 3. `work/cfg` is untouched.
5. Otherwise, make the new files read-only, then swap the directories:
   rename `work/cfg` to `work/cfg.old`, rename `work/cfg.new` to
   `work/cfg`, and delete `work/cfg.old`.
6. If `rata install` finds `work/cfg.old` and no `work/cfg` when it
   starts, an earlier run was interrupted between the two renames;
   it renames `work/cfg.old` back first.

Running services are not restarted. As now, a service reads its config
when it starts; `rata restart` picks up the new files.

### Read-only output

- Unix: files `0444`, `work/cfg` itself `0555`.
- Windows: the read-only attribute on each file. Windows ignores that
  attribute on directories, so only the files are protected. Deleting
  `work/cfg.old` clears the attribute first, since Windows will not
  delete read-only files.
- Nothing tracks hand edits: every install overwrites everything, and a
  file whose source was removed disappears.

### Options

- `rata install --check`: render and validate, report, change nothing.
- `rata install --print <name>`: render one file and print it.

### Reporting where a failure is

- rex errors (expression and template) point at the source file, line,
  and column, with the function calls and loop pass.
- Errors from validating the output are found in `work/cfg.new` first,
  then mapped back to the source through the line markers (below), so
  the message names both: `work/cfg/service.toml:21:5
  (core/cfg/service.toml:15:5)`.
- The same mapping works later: when `rata start` or `rata check` finds
  an error in `work/cfg`, it can read the markers and name the source.

### Line markers

Lines keep their numbers wherever possible:

- a `{% %}` block becomes blank lines;
- a multi-line `{{ }}` is written on one line followed by blank lines;
- a statement becomes a `#@` marker line, on the statement's own line
  when the output has not passed it;
- a skipped `if` branch becomes blank lines.

Only `for` loops (with other than one pass) and includes change the line
count. Every marker ends with `[file:line]`, the source line of the next
output line. Markers are written lazily: a statement queues its marker,
and the queue is written when the next text line comes, with blank lines
before each marker to reach its own line. So a marker never needs to
predict what comes after it.
The last line of each file is a footer naming the source, the rata
version, and the time (in the rata datetime format). The footer is last
so that it moves nothing.

The markers serve both people reading `work/cfg` (search for `#@`) and
rata mapping an error back to the source.

### Upgrading an existing install

A rata 0.6 install has hand-edited files in `work/cfg` and no `core/cfg`.
Running `rata install` there would replace those files with nothing.
So, chosen for review:

- `rata install` refuses to run when `work/cfg` holds a `.toml` file
  without a `#@ generated` footer, and says to run
  `rata install --adopt`.
- `rata install --adopt` moves each `work/cfg/*.toml` without a footer
  into `core/cfg` (refusing if the name already exists there), then
  installs.

### Other commands

- `rata init` writes `core/cfg/*.toml` (from the same templates as now)
  and then runs an install, so a new install works at once.
- `rata archive` already refuses rules on `work/cfg`; it should also
  refuse rules on `*/cfg`.
- `README.md`, `rata help`, and `CHANGELOG.md` change with the feature.

## rex

### Why a new language

These were considered:

| Candidate | Why not |
|---|---|
| Rhai | A whole scripting language with someone else's syntax and semantics; we could not freeze them |
| CEL | No user functions or real lambdas; separate implementations per language that differ at the edges |
| Starlark | Statement-based; awkward inside a TOML value |
| Jsonnet | Would replace TOML rather than fill it; poor errors |
| JSONata | The Rust port is incomplete; the reference implementation is JavaScript |
| MiniJinja | A template language, not an expression API |
| Lua | `nil` cannot be stored in a table, and arrays and maps are the same type |
| evalexpr | No objects or functions |

A small language of our own, like rata's own datetime format, glob
matcher, and cron parser, can be specified exactly and kept stable.

### Main decisions

| Decision | Reason |
|---|---|
| Expression-only; a sequence `a; b` has the value of `b` | Every construct has a value; fits inside `{{ }}` |
| `const` only; no assignment; values never change | A name means one thing everywhere it is visible; functions always behave the same; values can be shared across languages and threads without copying. Changeable variables were tried in the design and dropped. `var` is reserved if they are ever added |
| One function syntax, `fn(x) { ... }` | The body has a visible start and end, so `;` and `,` are never ambiguous; it is used for named functions and lambdas alike |
| A name belongs to its whole scope; reading it early is an error | Lets functions call themselves and each other without `let rec` |
| Parentheses only group | Adding parentheses never changes a result |
| Object keys are always evaluated (`{"a": 1}` vs `{a: 1}`) | No separate computed-key syntax, and JSON is valid rex |
| Strict types, bool conditions, no implicit conversion | Mistakes fail at once rather than producing a wrong config |
| Missing key is an error; `?.`, `[k, d]`, and `??` for the optional cases | Typos are caught; "missing" and "null" stay distinct |
| int (64-bit) and float (binary64) are separate | TOML distinguishes them, and so do the host languages. 64-bit ints and binary64 floats are the widest types every rata-supported language and TOML handle exactly |
| `/` always gives a float; `//` and `%` round down | The operator shows which division you get; the type of a variable cannot silently change it. Rounding down keeps `x % n` in `0..n-1` |
| Int division by zero is an error; float division follows IEEE | An int zero is exactly zero, so dividing by it is a mistake; `inf` is still available on purpose |
| `nan`, `inf`, `-inf` are real values | Requested; TOML has them |
| Built-ins can be hidden by `const` | Adding a built-in later never breaks existing code |
| Regex with the `regex` crate | Linear-time matching, so no pattern can hang a service. Backreferences were considered (`fancy-regex`) and dropped |
| Templates: `{{ }}`, `{% %}`, `#@` markers; line numbers kept | Errors in generated files map straight back to the source |

### Library

- `src/rex/` in the rata crate, behind a new feature `rex` (needs only
  `regex`); `cli` implies `rex`. Parts: `lex.rs`, `parse.rs` (a Pratt
  parser producing a checked tree with resolved names), `value.rs`,
  `eval.rs`, `builtins/`, `template.rs` (the TOML template engine),
  `error.rs`.
- Values are reference-counted and never change, so they can be shared
  freely between threads.
- Programs are parsed and checked once, then evaluated any number of
  times.

Rust API sketch:

```rust
let mut env = rex::Env::with_builtins();
env.limits_mut().steps = 1_000_000;
env.set_system_functions(false);
env.register("mypkg.lookup", |args: &[rex::Value]| -> Result<rex::Value, rex::Error> { ... });
env.define_str("const base = 8080;", "defs")?;          // names kept in env
let v = env.eval_str("base + 1", "expr")?;              // own scope
let toml = rex::template::render_toml(&source, "core/cfg/service.toml", &env)?;
```

`register("mypkg.lookup", ...)` makes an object `mypkg` holding the
function `lookup`, so add-on functions use dotted names without new
syntax.

### Other languages

One implementation, in Rust, is shared by all of them; no language gets
its own implementation, so results are identical everywhere.

- **C ABI**: a `cdylib` with a header generated by `cbindgen`. Values
  cross as typed handles (`rex_value_kind`, `rex_value_int`,
  `rex_value_float`, `rex_value_str`, `rex_value_len`, `rex_value_at`,
  `rex_value_get`, ...), not as JSON text, because JSON has no `nan` or
  infinities, and JavaScript's JSON loses large ints and the difference
  between `1` and `1.0`. JSON in and out is offered as a convenience.
  Host functions are callbacks:
  `rex_value *(*)(void *user, const rex_value *const *args, size_t n, rex_error **err)`.
  Errors are handles with the fields listed in the reference.
- **C++**: a header-only RAII wrapper over the C ABI.
- **Python**: a PyO3 module. int, float, str, list, dict, None, and
  callables map directly.
- **Java**: a JNI library over the crate (Java 17+; FFM would need Java
  22); values cross as JSON, read into `Long`, `BigDecimal`, `String`,
  `List`, `Map`, and `Json.NULL`.
- **JavaScript**: `napi-rs` for Node and a WebAssembly build for
  browsers. An int comes back as a `number` when it is within ±(2^53 − 1)
  and is an error beyond that unless the caller asks for `BigInt`.
- Bindings are separate packages (add-ons), so the rata crate stays one
  package.

## Includes

Added in 0.8.0, so that other packages can provide cron jobs and
services: `core/cfg/cron.toml` ends with
`{% include glob("*/include/cron.toml") %}`, and `service.toml` with the
same for `service.toml`.

### Install time, not run time

The 0.7 design put includes off until after rex, as run-time includes:
any TOML reader would follow an `include` key. They are done at install
time instead, as a template statement:

- the files rata reads stay plain TOML, so `rata-monitor`, `rata-cron`,
  `rata check`, and readers in other languages need no include logic;
- errors in a package's file are found by `rata install`, before
  anything changes, and named by file and line;
- the output in `work/cfg` shows everything that is in effect.

The cost is that adding or removing a package needs a `rata install`,
which already holds for every change to a source.

### One statement language

Tags (`{% if x %}`) and blocks (`{% const ... %}`) were separate forms.
To allow a whole `if` with an `include` in one multi-line block without
a `{% %}` on every line, they are one form now: a block holds items,
each a statement (`if`, `elif`, `else`, `for`, `end`, `include`) or rex
expressions, and `{% if x %}` is a block holding one statement.
Statements nest across blocks, so text between blocks can be a body.

- No braces: the bodies end with `end`, as tags did. A statement header
  ends at the end of its line (outside brackets) or at `%}`, so the
  parser needs no other marker.
- Rex expressions still end at `;`. A `;` is required between an
  expression and a statement that follows it. The parser could tell
  where the expression ends (statement words are keywords, and no
  expression can contain them), but the rule is kept simple, with a
  specific error.
- `if`, `elif`, `else`, `for`, `in`, and `end` were already keywords;
  `include` is new. Rex itself has no statements: `include` and the
  control flow exist only in templates, so rex expressions stay free of
  side effects.
- Considered: `include` as a rex function that writes text. Rejected:
  rex would gain a side effect that only works inside templates, and
  the order of output from several calls in one block would be unclear.

### Rules

- `include X`: a string (one file, which must exist) or an array of
  strings (each in order; `[]` includes nothing). Relative paths start
  from the host's file root (`$RATA`), `..` is allowed, absolute paths
  are used as they are.
- `glob(pattern)` uses the same rule and returns sorted paths, relative
  for a relative pattern, with `/`; `[]` if none match. Only files.
- File access is off unless the host turns it on
  (`Env::set_file_root`), since rex is embedded in other programs.
- An included file renders in a fresh scope, with `rata.file` and
  `rata.package` of its own (the host supplies them through
  `Env::set_include_env`). No values are passed in, for now.
- Includes nest, with a cycle check and a depth limit (16).
- TOML cannot end a table, so text spliced into a file can capture keys:
  a key after an include would join the included file's last table, and
  a key at the top of an included file would join the includer's last
  table. Both are `rex.template.after_include` errors, checked on the
  rendered text even when nothing was included, so the mistake shows on
  every machine, not just where a package is installed. Includes go at
  the end of the file.
- Markers: `#@ begin <file>, included from <file:line> ← ...` before an
  included file, naming the whole chain, and `#@ end <file>` after it.
  Errors in included files list the chain too (`= included from`).
- `rata install` lists the files each source included.

## Build order

1. `src/rex`: lexer, parser, checker, evaluator, values, errors, limits.
2. Built-ins, with a test for every example in the reference.
3. `rex::template`: TOML-aware scanning, rendering, markers.
4. `rata install` (`--check`, `--print`, `--adopt`), `rata init`
   writing `core/cfg`, marker-based error mapping in config errors.
5. README, `rata help`, CHANGELOG; release.
6. Bindings for the other languages, as add-on packages.

## Decided

- Sources in `*/cfg/*.toml`, output in a read-only `work/cfg`,
  overwritten on every install; duplicate source names are an error.
- A custom language named rex, with the syntax in the reference.
- Includes at install time, as the template statement `include`;
  `glob()` with file access the host turns on; no run-time includes.
- One statement language in `{% %}` blocks; `include` is a keyword.
- `const` only, values immutable; `var`, `let`, `global`, `local`,
  `while`, `match`, `import`, `return`, `break`, `continue`, `and`, `or`,
  `not`, `then` reserved.
- `&&`, `||`, `!`; `#` and `/* */` comments; multi-line strings; ASCII
  names.
- Strict types; `truthy()` for the loose test.
- `o[k, d]`, `o?.[k, d]`, `?.`, `??`.
- `fn(...) { ... }` with defaults (evaluated per call), rest parameters,
  destructuring (exact, with `...` and `...name`), and spread.
- Division rules as above; `int()` truncates, `trunc()` too; `round()`
  takes halves away from zero.
- 90 built-ins, including paths, regex (`regex` crate), and `glob`.
- Templates with `{{ }}` (multi-line outside strings, allowed as keys),
  `{% %}` blocks (blank lines in the output) holding expressions and the
  statements `if`/`elif`/`else`/`for`/`end`/`include`, `#@` markers with `[file:line]`, a footer, and `rata.*` names
  including the version parts.
- Limits and error codes as in the reference; template codes are
  `rex.template.*`.

## Chosen in this document, for review

- `**` with an int base and a negative int exponent is an error rather
  than a float.
- An extra error kind, `rex.value.argument`, for values a built-in
  cannot use (`range` step 0, empty `split` separator, negative
  `repeat`).
- `sign()` returns an int, and `round(x, digits)` accepts 0 to 15
  digits; `fixed` accepts 0 to 20.
- `flatten` removes one level and keeps elements that are not arrays.
- `path_dir` of a bare name is `""`; `path_native` changes nothing
  outside Windows.
- Floats are written as the shortest text that reads back the same,
  always with a `.` or an exponent.
- `rata install` validates the output with the `rata check` rules before
  replacing `work/cfg`, and swaps directories by renaming.
- `rata install --adopt` for upgrading a 0.6 install; `--check` and
  `--print`.
- `rata init` runs an install after writing `core/cfg`.
- `rata archive` refuses rules on `*/cfg`.
- The `rex` cargo feature, and bindings as separate packages.

## Known limits

- A recursive function keeps the frame it was defined in alive (the
  function is stored in that frame), so a recursive function that a host
  program keeps after evaluation is never freed. This does not matter for
  `rata install`, which exits; a long-running host should create a new
  `Env` from time to time if it defines many recursive functions.
- Each `eval`, `define`, `compile`, and template render runs on a new
  thread with a 256 MiB stack (reserved, not committed), so deep nesting
  reaches a limit error instead of overflowing the caller's stack. On
  WebAssembly, where there are no threads, it runs on the caller's thread.
- Names in one `{% %}` block can refer to each other in any order, but a
  block can only use names from blocks above it.
- Template expressions are parsed again for each `for` pass. This keeps
  name resolution simple, and is fast enough for config files.

## Later

- Passing values into an included file (`include X, {k: v}`).
- Changeable variables (`var`), loops in rex itself, named arguments.
- Trigonometry, date and time, bitwise operations, hashing and base64.
- A `rata eval` command for trying expressions.

<!-- nav -->
[← Appendix C. Design: scheduled jobs (RATA_CRON)](cron.md) · [Contents](../README.md) · [Appendix E. Design: RMP, the rata messaging protocol →](rmp.md)
<!-- /nav -->
