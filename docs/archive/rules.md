# 18. Archive rules

<!-- nav -->
[← Part V. Archiving](README.md) · [Contents](../README.md) · [19. Running rata archive →](running.md)
<!-- /nav -->

`rata archive` does what the rules in `archive.toml` say. You edit
`$RATA/core/cfg/archive.toml` and run `rata install`, which checks it and
renders `$RATA/work/cfg/archive.toml` (see
[Configuring services](../services/configuring.md)). `rata archive` reads
the rendered file each time it runs, so a change needs no restart.
Without the file, `rata archive` does nothing.

Every setting is listed in [`archive.toml`](../reference/archive-toml.md).

## A rule

```toml
version = 1

[[rule]]
path           = "work/log"
match          = ["*.log"]
compress_after = "3d"
delete_after   = "90d"
```

A rule handles the files in one directory: those whose names match, once
they reach an age. This one gzips service logs once they are 3 days old,
and deletes them, compressed or not, once they are 90 days old.

- **`path`**: the directory. Only the files directly in it are handled,
  not those in its subdirectories, so each directory needs its own rule.
  A relative path is inside `$RATA`, and `${RATA}` is replaced by the
  install's path. `work/cfg`, `work/run`, and config source directories
  (`*/cfg`) are not allowed: rata needs those files.
- **`match`**: file name patterns (see [Patterns](#patterns)). A pattern
  also matches the name with `.gz` added, so `"*.log"` covers both
  `x.log` and `x.log.gz`.
- **`exclude`** (optional): file name patterns to leave out even when
  `match` matches them (also with `.gz` added).

Then what to do, and when. A rule needs at least one of these:

- **`compress_after`**: gzip files this old, in place: `x.log` becomes
  `x.log.gz`.
- **`delete_after`**: delete files this old from `path`, compressed or not.
- **`move_after`** with **`move_to`**: move files this old to `move_to`,
  a permanent archive (see [Moving to an archive](#moving-to-an-archive)).

A file leaves `path` one way, so a rule sets `move_after` or
`delete_after`, not both.

## Ages

Ages count from when the file was **last modified**, which compressing
and moving keep. All but hours go by the calendar, in local time:

| Age | Meaning |
|---|---|
| `12h`, `12 hours` | 12 hours since the file was last modified |
| `3d`, `3 days` | 3 calendar days: a file last modified on the 24th is `3d` old on the 27th, whatever the time of day |
| `2w`, `2 weeks` | 14 calendar days |
| `6mo`, `6 months` | 6 calendar months: Mar 15 is `1mo` old on Apr 15, and Jan 31 on Feb 28 |
| `1y`, `1 year` | 1 calendar year |

There is no `m`, which could mean minutes or months: write `mo`.

Ages that can never come in order are config errors: a file must be able
to be compressed before it is deleted or moved, so `compress_after = "2mo"`
with `delete_after = "40d"` is rejected.

## Patterns

Patterns match the **whole file name**, and case matters:

| Pattern | Matches |
|---|---|
| `*` | any run of characters, including none |
| `?` | any one character |
| `[abc]`, `[a-z]` | one character from the set or range |
| `[!abc]`, `[^a-z]` | one character not in it |
| `{log,txt}` | any of the alternatives, which may hold patterns |
| `\*` | a literal `*` (or any other character after `\`) |

Patterns are file names, not paths: put the directory in `path`.

## Which rule handles a file

Each file is handled by the **first rule that matches it**, even if that
rule has nothing to do with it yet. So put a narrower rule above a broader
one for the same directory:

```toml
# WEB_API's logs go to the archive after a month, uncompressed.
[[rule]]
path       = "work/log"
match      = ["WEB_API_*.log"]
move_after = "1mo"
move_to    = "/mnt/archive/rata/{yyyy}"

# Every other log is compressed, then deleted.
[[rule]]
path           = "work/log"
match          = ["*.log"]
compress_after = "3d"
delete_after   = "90d"
```

Files that may still be written are never touched, whatever the rules
say: the current log of each running service and job, and today's monitor
and job-run files.

## Moving to an archive

To keep files instead of deleting them, move them to a permanent archive:

```toml
[[rule]]
path           = "work/log"
match          = ["*.log"]
compress_after = "3d"
move_after     = "30d"
move_to        = "${RATA}/archive/log/{yyyy}/{mm}"
```

`move_to` may use `{yyyy}`, `{mm}`, and `{dd}`, filled from the date the
file was last modified, so this files a log from November 2026 under
`archive/log/2026/11`. A relative `move_to` is inside `$RATA`, and
`${RATA}` is replaced. Directories are created as needed. (Write `{{` and
`}}` for literal braces.)

With `compress_after`, files are compressed first; without it, they are
moved as they are. Here `exclude` keeps the monitor's own log out:

```toml
[[rule]]
path       = "work/log"
match      = ["*.log"]
exclude    = ["RATA_MONITOR_*"]
move_after = "1mo"
move_to    = "/mnt/archive/rata/{yyyy}"
```

Every action applies only to files in a rule's `path`. **rata never
changes or deletes anything it moved**, so a file in `move_to` stays there
until you remove it; manage the archive's storage separately. That is also
why a rule cannot both move and delete.

A move never replaces a file. If `move_to` already has a different file
with the same name, the move fails, and the file stays where it is. (If
the file there is the same, as after an interrupted move, the move just
finishes.)

## The default rules

`rata init` writes this `archive.toml` (from
[`docs/init.archive.toml`](../init.archive.toml)), which compresses
service and job logs, monitor files, and job-run files after 3 days and
deletes them after 90:

```toml
version = 1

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

The job state files in `work/cron/state` are left alone, since rules do
not look in subdirectories. To keep more history, raise `delete_after`,
or replace it with `move_after` and `move_to`.

**Installs set up before rata 0.4** have no `archive.toml`. Copy
[`docs/init.archive.toml`](../init.archive.toml) to
`$RATA/core/cfg/archive.toml` and run `rata install`. Installs set up
before rata 0.6 need the last two rules, for job logs and job-run files,
added by hand.

## Checking the rules

`rata check` validates `archive.toml` and shows what each rule does:

```console
$ rata check
...
archive work/cfg/archive.toml OK (4 rules)
  work/log       *.log  compress after 3d, delete after 90d
  work/monitor   *.csv  compress after 3d, delete after 90d
  work/log/cron  *.log  compress after 3d, delete after 90d
  work/cron      *.csv  compress after 3d, delete after 90d
```

A rule whose directory does not exist is marked so. To see which files
the rules would handle now, use `rata archive --dry-run`
([Running rata archive](running.md)).

<!-- nav -->
[← Part V. Archiving](README.md) · [Contents](../README.md) · [19. Running rata archive →](running.md)
<!-- /nav -->
