# 47. archive.toml

<!-- nav -->
[← 46. cron.toml](cron-toml.md) · [Contents](../README.md) · [48. Files and directories →](files.md)
<!-- /nav -->

`$RATA/work/cfg/archive.toml` holds the rules `rata archive` applies to
old files: compress them, then delete them or move them to a permanent
archive. The file is optional; without it, `rata archive` does nothing.

Edit the source, `$RATA/core/cfg/archive.toml`, and run `rata install`
(see [TOML templates](../rex/templates.md)). `rata check` validates it.

The guides are [Archive rules](../archive/rules.md) and
[Running rata archive](../archive/running.md).

## Example

This is the file `rata init` writes, plus a rule that moves old logs to
an archive:

<!-- toml: archive -->
```toml
version = 1

[[rule]]
path           = "work/log"
match          = ["*.log"]
exclude        = ["RATA_MONITOR_*"]
compress_after = "3d"
move_after     = "30d"
move_to        = "${RATA}/archive/log/{yyyy}/{mm}"

[[rule]]
path           = "work/log"
match          = ["*.log"]
compress_after = "3d"
delete_after   = "90d"

[[rule]]
path           = "work/monitor"
match          = ["*.csv"]
compress_after = "3d"
delete_after   = "90d"

[[rule]]
path           = "work/log/cron"
match          = ["*.log"]
compress_after = "3d"
delete_after   = "90d"

[[rule]]
path           = "work/cron"
match          = ["*.csv"]
compress_after = "3d"
delete_after   = "90d"
```

## Top-level keys

| Key | Type | Default | Example | Meaning |
|---|---|---|---|---|
| `version` | integer | `1` | `1` | The format version. Only `1` is accepted |

## `[[rule]]`

| Key | Type | Default | Example | Meaning |
|---|---|---|---|---|
| `path` | string | required | `"work/log"` | The directory whose files the rule handles (not its subdirectories). A relative path is inside `$RATA`; `${RATA}` is replaced. Not `work/cfg`, `work/run`, or a package's `cfg` |
| `match` | array of strings | required | `["*.log"]` | File name [patterns](#patterns); at least one. A pattern also matches the name with `.gz` added, so `"*.log"` covers `x.log.gz` |
| `exclude` | array of strings | `[]` | `["RATA_MONITOR_*"]` | File name patterns to leave out even when `match` matches them (also with `.gz` added) |
| `compress_after` | age | none | `"3d"` | gzip files this old, in place: `x.log` becomes `x.log.gz` |
| `delete_after` | age | none | `"90d"` | Delete files this old, compressed or not |
| `move_after` | age | none | `"30d"` | Move files this old to `move_to`. With `compress_after`, files are compressed first; without it, they are moved as they are |
| `move_to` | string | none | `"${RATA}/archive/log/{yyyy}/{mm}"` | Where `move_after` moves files: a directory, relative to `$RATA` or absolute, other than `path`. `${RATA}` is replaced, and `{yyyy}`, `{mm}`, and `{dd}` are filled from the date the file was last modified; `{{` and `}}` are a literal `{` and `}` |

A rule needs at least one of `compress_after`, `move_after`, and
`delete_after`. `move_after` and `move_to` go together, and a rule can't
set both `move_after` and `delete_after`: a file leaves `path` one way,
and rata never changes or deletes anything it moved. `compress_after`
must be shorter than the age that follows it.

Each file is handled by the first rule whose `match` (and not `exclude`)
fits its name. A move never replaces a file: if `move_to` already holds a
different file of that name, the move fails and the file stays; an
identical one there means an earlier move got that far, and the move
completes. The current log of a running service or job, and today's
monitor and job-run files, are never touched, however old.

## Ages

Ages count from when the file was last modified, which compressing and
moving keep. All but hours go by the calendar, in local time.

| Age | Meaning |
|---|---|
| `12h`, `12 hours` | 12 hours since the file was last modified |
| `3d`, `3 days` | 3 calendar days: a file last modified on the 24th is `3d` old on the 27th |
| `2w`, `2 weeks` | 14 calendar days |
| `6mo`, `6 months` | 6 calendar months: Mar 15 is `1mo` old on Apr 15, and Jan 31 on Feb 28 |
| `1y`, `1 year` | 1 calendar year |

The units are `h`, `hour`, `hours`, `d`, `day`, `days`, `w`, `week`,
`weeks`, `mo`, `month`, `months`, `y`, `year`, and `years`, with or without
a space, ignoring case. The number is at least 1, and an age is at most
1000 years. There is no `m`, which could mean minutes or months: write
`mo`.

## Patterns

Patterns match the whole file name, not a path. Case matters.

| Pattern | Matches |
|---|---|
| `*` | any run of characters, including none |
| `?` | any one character |
| `[abc]`, `[a-z]` | one character from the set or range |
| `[!abc]`, `[^a-z]` | one character not in it |
| `{log,txt}` | any of the alternatives, which may hold patterns |
| `\*` | a literal `*` (or any other character after `\`) |

## Errors

An error names the file, line, and column: an unknown key, a value of
the wrong type, a `version` other than 1, an empty or forbidden `path`,
an empty `match`, a pattern that is empty, holds a `/`, or is invalid, an
invalid age, `move_after` without `move_to` or the other way round, both
`move_after` and `delete_after`, a `move_to` that is empty, equals
`path`, or has an unknown `{...}` token, a rule with nothing to do, and a
`compress_after` that is not shorter than the age that follows it.

<!-- nav -->
[← 46. cron.toml](cron-toml.md) · [Contents](../README.md) · [48. Files and directories →](files.md)
<!-- /nav -->
