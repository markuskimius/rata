# 24. TOML templates

<!-- nav -->
[← 23. Functions](functions.md) · [Contents](../README.md) · [25. Errors →](errors.md)
<!-- /nav -->

`rata install` renders each `$RATA/*/cfg/*.toml` (other than `work/cfg`)
into `$RATA/work/cfg`. Each source is a TOML file with REX in it, in two
forms:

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
of these. A file with neither form is copied unchanged, apart from the
`#@` footer that `rata install` adds at the end.

## Substitutions

A substitution, `{{ ... }}`, is replaced by its value. Its `const`s are
local to it.

<!-- toml: fragment -->
```toml
{%
  const base = 8080;
  const name = "W1";
%}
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

## Blocks

A block, `{% ... %}`, holds REX expressions and statements. Expressions
run for their names; their values are ignored:

<!-- toml: fragment -->
```toml
{%
  const base = 8080;          # comments work here
  const port = fn(n) { base + n };
%}
port = {{ port(1) }}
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

## `if` and `for`

<!-- toml: fragment -->
```toml
{% const workers = ["W1", "W2"] %}
{% if os() == "windows" %}
[[service]]
name  = "WINHELPER"
start = "${RATA}/bin/winhelper"
{% elif os() == "macos" %}
[[service]]
name  = "MACHELPER"
start = "${RATA}/bin/machelper"
{% else %}
[[service]]
name  = "HELPER"
start = "${RATA}/bin/helper"
{% end %}

{% for [i, name] in enumerate(workers) %}
[[service]]
name  = "{{ name }}"
start = "${RATA}/bin/worker --port {{ 8080 + i }}"
{% end %}
```

- `if` and `elif` conditions must be bool. `for` needs an array
  (`rex.type.operand` otherwise); its pattern is matched against each
  element.
- The body of an `if` branch or a `for` loop is everything up to the
  next `elif`, `else`, or `end` at the same level: TOML lines, other
  blocks, and statements in the same block. So an `if` may open in one
  block and end in another, and a whole `if` may fit in one block:

  <!-- toml: fragment -->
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

## `include`

`include` renders other template files and writes them where the
statement is. It takes a path, or an array of paths:

<!-- toml: fragment -->
```toml
{% include "core/include/extra-jobs.toml" %}
{% include glob("*/include/cron.toml") %}
```

- Relative paths start from the file root (`$RATA` for `rata install`),
  and `..` is allowed; absolute paths are used as they are. File access
  must be on (`rex.io.disabled` otherwise; see `glob` in
  [REX built-in functions](../reference/rex-functions.md#files)).
- A single path must exist (`rex.template.include_missing`). An array
  may be empty, and then nothing is included; `glob()` returns `[]`
  when nothing matches, so `include glob(...)` is how to include a file
  only if it exists.
- Each file is a full template, rendered in a scope of its own: it
  cannot see the names of the file that includes it, and its names are
  not visible after the `include`. For `rata install`, its `rata.file`
  and `rata.package` describe the included file (see
  [Predefined names](#predefined-names)).
- An included file may include others. A file that includes itself,
  directly or not, is an error (`rex.template.include_cycle`), and so is
  nesting deeper than the limit (`rex.limit.include`).
- `include` may be used inside `if` and `for`.

This is how packages add services and jobs: the `service.toml` and
`cron.toml` that `rata init` writes end with an `include` of
`*/include/service.toml` and `*/include/cron.toml`; see
[Packages](../services/packages.md).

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

## Line markers

Statements become `#@` comments in the output, on their own line when
they can be. Each one ends with `[file:line]`, the source line of the next
output line, so the source of any output line is the nearest `#@` above
it plus the distance down from it. The last line of every output file is
a `#@` footer.

Source `core/cfg/service.toml`:

<!-- toml: fragment -->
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

<!-- toml: fragment -->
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
  passes`. An `include` that finds no files says so:
  `#@ include glob("*/include/service.toml"): no files`.
- Conditions and values in markers are shortened to about 60
  characters.

Each included file is written between a `begin` marker, which names every
file it was included through, and an `end` marker. Source
`core/cfg/cron.toml`:

<!-- toml: fragment -->
```toml
 1  version = 1
 2
 3  [[job]]
 4  name = "ARCHIVE"
 5  {% include glob("*/include/cron.toml") %}
```

with `foo/include/cron.toml`:

<!-- toml: fragment -->
```toml
 1  [[job]]
 2  name = "FOO_CLEANUP"
 3  {% include "foo/include/extra.toml" %}
```

and `foo/include/extra.toml`:

<!-- toml: fragment -->
```toml
 1  [[job]]
 2  name = "FOO_EXTRA"
```

gives (markers shortened here):

<!-- toml: fragment -->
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

`rata install` uses these markers to name the source of a problem it
finds in the output; see [Errors in included files](errors.md#errors-in-included-files).

## Predefined names

`rata install` defines one name, `rata`, an object:

| Name | Value |
|---|---|
| `rata.root` | The `$RATA` directory |
| `rata.version` | The rata version, such as `"0.7.0"` |
| `rata.version_major`, `rata.version_minor`, `rata.version_patch` | Its parts as ints |
| `rata.file` | The source file, relative to `$RATA`: `"core/cfg/service.toml"`. In an included file, its path as the `include` gave it: `"foo/include/cron.toml"` |
| `rata.target` | The output file, relative to `$RATA`: `"work/cfg/service.toml"` (in an included file too) |
| `rata.package` | The directory the source is in: `"core"`. In an included file, the first part of its path under `$RATA` (`"foo"`), or `""` for a file outside `$RATA` |
| `rata.cluster` | The cluster from `cluster.toml`: `{name, base_port, nodes}`, each node `{name, host, base_port, port, default_role}`; `null` without a cluster. Not in `cluster.toml` itself |
| `rata.node` | This node: `{name, host, base_port, port, default_role}`, its ports resolved. Without a cluster, `name` and `host` are the machine's host name and `default_role` is `"primary"`. Not in `cluster.toml` itself |
| `rata.services` | This node's services from the rendered `service.toml`, by name: `{port, port_offset, description, run_in}`. Not in `cluster.toml` or `service.toml` |

`rata install` renders `cluster.toml` first, then `service.toml`, then
every other file, so each can read what the files before it define. A
service's port can use them:

<!-- toml: fragment -->
```toml
[[service]]
name  = "PRICES"
start = "${RATA}/bin/prices --node {{ rata.node.name }}"
port  = {{ rata.node.base_port + 70 }}
```

In a cluster, `rata install` renders `service.toml` once for every node,
with `rata.node` set to that node, to learn each node's ports. These names
describe the configuration, not the node's current state, which changes
while it runs.

`rata` cannot be changed, but a `const` in an inner scope may hide it.
`rata.root` is fixed when `rata install` runs; in `start` lines, keep
using `${RATA}`, which is replaced when the service starts.

<!-- nav -->
[← 23. Functions](functions.md) · [Contents](../README.md) · [25. Errors →](errors.md)
<!-- /nav -->
