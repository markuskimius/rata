# 2. Installing rata

<!-- nav -->
[← 1. What rata is](what-is-rata.md) · [Contents](../README.md) · [3. A tour of rata →](tour.md)
<!-- /nav -->

rata is four programs:

| Program | What it is |
|---|---|
| `rata` | The command you type: `rata start`, `rata status`, `rata mon`, and the rest |
| `rata-monitor` | The monitor, run by rata as the `RATA_MONITOR` service |
| `rata-cron` | The scheduler, run by rata as the `RATA_CRON` service |
| `rmp` | Sends RMP requests to services (`rmp test`), and tests RMP servers |

Install them together, in one directory on your `PATH`, by any of the
ways below. Then go on to [the tour](tour.md) to set up an install.

## With the installers

Prebuilt binaries for Linux, macOS, and Windows (x86_64 and ARM64) are on
[GitHub Releases](https://github.com/markuskimius/rata/releases). The
installers put the programs in `~/.cargo/bin` (on Windows,
`%USERPROFILE%\.cargo\bin`).

On Linux and macOS:

```sh
curl --proto '=https' --tlsv1.2 -LsSf https://github.com/markuskimius/rata/releases/latest/download/rata-installer.sh | sh
```

On Windows, in PowerShell:

```powershell
powershell -ExecutionPolicy Bypass -c "irm https://github.com/markuskimius/rata/releases/latest/download/rata-installer.ps1 | iex"
```

Each release also has an archive for each platform, such as
`rata-x86_64-unknown-linux-gnu.tar.xz` or
`rata-x86_64-pc-windows-msvc.zip`, if you would rather unpack the
programs yourself.

## With Homebrew

With [Homebrew](https://brew.sh), on macOS and Linux. Homebrew 7 and
later load a formula from a third-party tap only once you trust it, so
trust the formula first, then install it:

```sh
brew trust --formula markuskimius/tap/rata
brew install markuskimius/tap/rata
```

`brew upgrade rata` installs later versions.

## From source

Build from source with Rust 1.89 or newer:

```sh
cargo install rata
```

This builds the TLS library that RMP uses, aws-lc, from C, so it needs a
C compiler, and on some platforms CMake.

## Checking the install

```console
$ rata --version
rata 0.11.0
```

`rata help` lists the commands, and `rata help COMMAND` describes one
(`rata help job start` a subcommand).

On Windows, keep `rata-monitor.exe` and `rata-cron.exe` in the same
directory as `rata.exe`: that is where `rata start` looks for them (see
[Upgrading on Windows](../upgrading.md#upgrading-on-windows)).

To upgrade an existing install, install the new version the same way,
then read [Upgrading](../upgrading.md) for any steps it needs.

## RMP libraries

The libraries for programs in other languages are rata-dev, installed
separately: `librata` for C and C++ (archives on the same GitHub
release as rata's, and the Homebrew formula `rata-dev`), `rata-dev` for
Python (PyPI), `rata-dev` for JavaScript (npm), and `rata-dev` for Java
(Maven Central), which also offer the rest of rata (services, the
monitor, jobs, and REX; in JavaScript, on Node). rata-dev is released
with rata, with the same version (since 0.11.0). Each language's chapter
in [Part IV](../develop/README.md) says how to install it. Rust programs
use the `rata` crate itself (see [The rata
crate](../develop/rust/crate.md)).

<!-- nav -->
[← 1. What rata is](what-is-rata.md) · [Contents](../README.md) · [3. A tour of rata →](tour.md)
<!-- /nav -->
