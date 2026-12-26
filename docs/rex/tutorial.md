# 20. A first look at REX

<!-- nav -->
[← Part II. The Rata Expression Language (REX)](README.md) · [Contents](../README.md) · [21. Values and syntax →](values-and-syntax.md)
<!-- /nav -->

This chapter adds three worker services to a new rata install, first by
hand and then with REX, and follows them through `rata install`. Every
step works as shown on Linux and macOS; on Windows, use `set` or `$env:`
for the environment variable.

## A new install

Make an install and point `$RATA` at it:

```sh
export RATA=/opt/rata
rata init $RATA
```

`rata init` writes the config sources to `$RATA/core/cfg` and runs
`rata install`, which renders them into `$RATA/work/cfg`. rata reads only
`work/cfg`, and it is read-only: you edit `core/cfg`, then run
`rata install` again. ([A rata install](../intro/install-layout.md) has
the whole layout.)

Open `$RATA/core/cfg/service.toml`. It defines `RATA_MONITOR` and
`RATA_CRON`, then a commented-out example, and it ends with a line that is
not TOML:

<!-- toml: fragment -->
```toml
# Services provided by other packages, in $RATA/<package>/include/service.toml.
# Keep this at the end of the file: a key after it would belong to the last
# service of the last package. Run `rata install` after adding a package.
{% include glob("*/include/service.toml") %}
```

That is REX. We come back to it [below](#a-package).

## Three workers

Say you run three copies of a worker program, W1 to W3, each on its own
port. By hand, that is three tables that differ only in a name and a
number. With REX, write them once. Put this above the comment about
other packages:

<!-- toml: fragment -->
```toml
{%
  const workers = ["W1", "W2", "W3"];
  const base    = 9100;
%}
{% for [i, name] in enumerate(workers) %}
[[service]]
name  = "{{ name }}"
start = "${RATA}/bin/worker --id {{ lower(name) }} --port {{ base + i }}"
{% end %}
```

There are two forms here:

- `{% ... %}` is a **block**. The first one defines two constants,
  `workers` and `base`. The next one starts a `for` loop, and the last one
  ends it. A block takes up whole lines.
- `{{ ... }}` is a **substitution**: it is replaced by the value of the
  expression inside it.

`enumerate(workers)` gives `[[0, "W1"], [1, "W2"], [2, "W3"]]`, and
`[i, name]` takes each pair apart, so the loop runs three times with `i`
counting from 0. `lower` is one of REX's built-in functions. `${RATA}` is
not REX: rata replaces it when the service starts.

Run `rata install`:

```
$ rata install
Installed 4 files:
  core/cfg/archive.toml  ->  work/cfg/archive.toml
  core/cfg/cron.toml     ->  work/cfg/cron.toml
  core/cfg/monitor.toml  ->  work/cfg/monitor.toml
  core/cfg/service.toml  ->  work/cfg/service.toml
```

and look at that part of `$RATA/work/cfg/service.toml`:

```toml




#@ for [i, name] in enumerate(workers): pass 1 of 3, i = 0, name = "W1" [core/cfg/service.toml:50]
[[service]]
name  = "W1"
start = "${RATA}/bin/worker --id w1 --port 9100"
#@ for [i, name] in enumerate(workers): pass 2 of 3, i = 1, name = "W2" [core/cfg/service.toml:50]
[[service]]
name  = "W2"
start = "${RATA}/bin/worker --id w2 --port 9101"
#@ for [i, name] in enumerate(workers): pass 3 of 3, i = 2, name = "W3" [core/cfg/service.toml:50]
[[service]]
name  = "W3"
start = "${RATA}/bin/worker --id w3 --port 9102"
#@ end for                                           [core/cfg/service.toml:54]
```

The block's four lines became blank lines. Each pass of the loop starts
with a `#@` line, a TOML comment that says which pass it is and, in
brackets, the source line of the line below it. So when rata reports a
problem in `work/cfg`, it can name the line of `core/cfg` to fix.

`rata status` now lists W1, W2, and W3. To add a fourth worker, add
`"W4"` to the array and run `rata install` again.

## A condition

Some services belong on only some machines. An `if` keeps or drops part
of the file. Add this below the loop:

<!-- toml: fragment -->
```toml
{% if env("WITH_REPORTS", "no") == "yes" %}
[[service]]
name  = "REPORTS"
start = "${RATA}/bin/reports"
{% end %}
```

`env` reads an environment variable, here with `"no"` as the default
when it is not set. A plain `rata install` leaves REPORTS out:

```toml
#@ if env("WITH_REPORTS", "no") == "yes" → false     [core/cfg/service.toml:56]



#@ end if                                            [core/cfg/service.toml:60]
```

and `WITH_REPORTS=yes rata install` keeps it:

```toml
#@ if env("WITH_REPORTS", "no") == "yes" → true      [core/cfg/service.toml:56]
[[service]]
name  = "REPORTS"
start = "${RATA}/bin/reports"
#@ end if                                            [core/cfg/service.toml:60]
```

The value is fixed when `rata install` runs, not when rata reads the
file: `work/cfg` is plain TOML.

## A package

A package is a folder in `$RATA` that brings its own programs and config
([Packages](../services/packages.md)). Make one called `shop`, with
`$RATA/shop/include/service.toml`:

```toml
[[service]]
name  = "{{ upper(rata.package) }}_WEB"
start = "${RATA}/shop/bin/web"
```

`rata.package` is a name rata defines for every template: the package the
file is in, here `"shop"`. The last line of `core/cfg/service.toml`,
`include glob("*/include/service.toml")`, finds the file and renders it
in place. `rata install` now lists it under the file that includes it:

```
$ rata install
Installed 4 files:
  core/cfg/archive.toml  ->  work/cfg/archive.toml
  core/cfg/cron.toml     ->  work/cfg/cron.toml
  core/cfg/monitor.toml  ->  work/cfg/monitor.toml
  core/cfg/service.toml  ->  work/cfg/service.toml
    + shop/include/service.toml
```

and the end of `work/cfg/service.toml` is:

```toml
#@ include glob("*/include/service.toml")            [core/cfg/service.toml:65]
#@ begin shop/include/service.toml, included from core/cfg/service.toml:64 [shop/include/service.toml:1]
[[service]]
name  = "SHOP_WEB"
start = "${RATA}/shop/bin/web"
#@ end shop/include/service.toml                     [core/cfg/service.toml:65]
#@ generated from core/cfg/service.toml by rata install 0.10.1 at 2026-12-26 09:58:15.848100000 -0500
```

The last line marks the file as made by `rata install`.

## An error

Now make a typing mistake: change `lower(name)` to `lower(nme)` and run
`rata install`:

```
$ rata install
error[rex.name.unknown]: `nme` is not defined
  --> core/cfg/service.toml:52:43
   |
52 | start = "${RATA}/bin/worker --id {{ lower(nme) }} --port {{ base + i }}"
   |                                           ^^^
   = hint: did you mean `name`?
   = in for pass 1 of 3 (i = 0, name = "W1"), core/cfg/service.toml:49

error: 1 of 4 files failed; work/cfg is unchanged
```

The first line gives the error's code, `rex.name.unknown`, and what is
wrong. Below it are the file, line, and column, the line itself with the
mistake underlined, a hint, and the loop pass that was running. Nothing
was installed: `rata install` checks every file before it changes any,
and it exits with status 3. Fix the name and run it again.

[Errors](errors.md) explains the rest of what an error can say, including
errors in included files.

## Next

The rest of this part is the language in full. A good order is
[Values and syntax](values-and-syntax.md), then
[TOML templates](templates.md); look up a function in
[REX built-in functions](../reference/rex-functions.md).

<!-- nav -->
[← Part II. The Rata Expression Language (REX)](README.md) · [Contents](../README.md) · [21. Values and syntax →](values-and-syntax.md)
<!-- /nav -->
