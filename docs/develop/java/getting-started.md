# 56. Getting started with Java

<!-- nav -->
[← 55. RMP in JavaScript](../js/rmp.md) · [Contents](../../README.md) · [57. The install and its services →](install-and-services.md)
<!-- /nav -->

rata-dev for Java is rata's library for Java 17 and later, part of
rata-dev, rata's libraries for developers. It runs the Rust code that
rata itself runs, through JNI, so a program gets the same behavior as
rata's own commands. This chapter adds the library to a project, writes
and runs a first program, and covers the jar's native libraries, modules,
IDEs, and testing. The chapters after it cover what the library offers.

## The library

The library offers what the [rata crate](../rust/crate.md) offers Rust
programs, as `librata` does for C:

- **A rata install and its services** (`Install`): its folders and its
  `service.toml`, which services are running, and starting, stopping,
  and restarting them, as `rata status`, `rata start`, `rata stop`, and
  `rata restart` do ([The install and its
  services](install-and-services.md)).
- **The monitor and jobs**: the documents `rata mon --json` and `rata job
  --json` print, and starting and stopping jobs, as `rata job` does ([The
  monitor and jobs](monitor-and-jobs.md)).
- **REX** (`rex.Env`): evaluating an expression, and rendering a TOML
  template, as `rata install` does ([Evaluating REX](rex.md)). The [rata
  datetime format](../../intro/conventions.md#the-rata-datetime-format)
  too (`RataTime`).
- **[RMP](../../rmp/what-is-rmp.md)**, the rata messaging protocol: a
  client and a server, TLS and secrets, connecting to a service by its
  name in a rata install, and the [`status` topic](../../rmp/status.md)
  ([RMP in Java](rmp.md)).

The package is `io.github.markuskimius:rata-dev` on Maven Central; its
classes are in `io.github.markuskimius.rata` (the install, its services,
the datetime format, JSON, errors), `io.github.markuskimius.rata.rex`, and
`io.github.markuskimius.rata.rmp`. Every failure is a `RataException`,
which is unchecked, with a `code()` a program can test, a message for
people, and, for an error in a file or a text, where it is; RMP's are
`RmpException`, a subclass.

## Requirements

- **Java 17 or later**, any JDK (`java -version` shows yours), on Linux
  (x86-64 and ARM64, with glibc or musl), macOS 11 and later (Intel and
  Apple silicon), or Windows (x86-64 and ARM64). The library needs
  nothing but `java.base`: it reads and writes JSON itself.
- **A rata install**, for programs that work with one, as the first
  program here does, with `RATA` set to its folder (the one `rata init`
  made). The first program needs its monitor, RATA_MONITOR, running.
  [Installing rata](../../intro/installing.md) and [the
  tour](../../intro/tour.md) set one up. Tests that start their own
  server need no install.

## Adding the library

### Maven

In `pom.xml`:

```xml
<dependency>
  <groupId>io.github.markuskimius</groupId>
  <artifactId>rata-dev</artifactId>
  <version>0.11.0</version>
</dependency>
```

### Gradle

In `build.gradle.kts` (Kotlin DSL):

```kotlin
dependencies {
    implementation("io.github.markuskimius:rata-dev:0.11.0")
}
```

In `build.gradle` (Groovy DSL):

```groovy
dependencies {
    implementation "io.github.markuskimius:rata-dev:0.11.0"
}
```

Either needs `mavenCentral()` in `repositories`, as most builds already
have.

### Without a build tool

The library is one jar. Download `rata-dev-0.11.0.jar` from
[Maven Central](https://repo1.maven.org/maven2/io/github/markuskimius/rata-dev/)
(the folder of the version you want) and put it on the class path:

```sh
javac -cp rata-dev-0.11.0.jar -d classes MonitorStatus.java
java --enable-native-access=ALL-UNNAMED -cp rata-dev-0.11.0.jar:classes MonitorStatus     # on Windows, ; for :
```

A program in one source file can also run without compiling it first:

```sh
java --enable-native-access=ALL-UNNAMED -cp rata-dev-0.11.0.jar MonitorStatus.java
```

The library is young: before 1.0, any release may change its API. Pin
the version you test with, and read the [changelog](../../../CHANGELOG.md)
before moving to a newer one.

**Upgrading from `rata-rmp`.** Up to 0.0.6, the Java library was
`io.github.markuskimius:rata-rmp`, RMP only, in plain Java. Its API lives
on in `io.github.markuskimius.rata.rmp`, with the same names;
[Upgrading Java programs to
rata-dev](../../upgrading.md#upgrading-java-programs-to-rata-dev) lists
what changed.

## The native libraries

**The jar carries the native library for every platform it supports**:
Linux on x86-64 and ARM64, for glibc and for musl (Alpine); macOS on
Intel and Apple silicon; and Windows on x86-64 and ARM64. The first time
a program uses the library, it picks the one for the machine it runs on
(on Linux, the musl one when the JVM itself runs on musl), copies it out
of the jar, and loads it:

- On Linux and macOS, into a new folder of the temporary directory
  (`java.io.tmpdir`) that only your account can read, deleted again once
  loaded.
- On Windows, which can't delete a library in use, into your account's
  `%LOCALAPPDATA%\rata-dev\native`, in a folder named by its version and
  checksum, reused by later runs while it matches. Once it is loaded, the
  other folders there, copies of other versions, are deleted; a copy
  another program is still using can't be, and goes on a later run.

Nothing is downloaded or compiled, so the jar works the same offline,
from a mirror, and inside a single jar with your program (see [Running
under rata](rmp.md#running-under-rata)). The jar is larger than a plain
Java library's for it: every platform's library is in it.
`Rata.nativeLibrary()` says which one was loaded.

On a platform the jar has no library for (another operating system or
processor), the first call throws `UnsatisfiedLinkError`, saying so.

### Native access

Loading a native library is a *restricted* operation in Java. From Java
22, the JVM prints a warning to standard error when a program loads one
without being allowed to, and a later Java release is to refuse it. So
allow it when you start Java (the option exists from Java 17, so the
same command works on every version rata-dev supports):

```sh
java --enable-native-access=ALL-UNNAMED -cp rata-dev-0.11.0.jar:classes MyProgram
```

- On the class path, as above, the option names `ALL-UNNAMED`.
- On the module path, name the module instead:
  `--enable-native-access=io.github.markuskimius.rata`.
- An application started with `java -jar app.jar` can say it in its own
  manifest instead, from Java 22: `Enable-Native-Access: ALL-UNNAMED`.
- Build tools pass it like any JVM option: Gradle's `application` plugin
  takes `applicationDefaultJvmArgs = listOf("--enable-native-access=ALL-UNNAMED")`,
  and Maven's `exec:exec` takes it in its `arguments`.

The commands in this book include it.

### From source

To build the native library yourself, for another platform or to work on
the library, you need Rust 1.89 or later, and CMake and a C compiler for
the TLS library:

```sh
git clone https://github.com/markuskimius/rata
cd rata/dev/java/native
cargo build --release      # target/release/librata_dev_java.so (.dylib on macOS, rata_dev_java.dll on Windows)
```

Then name the file with the system property `rata.dev.native`, or the
environment variable `RATA_DEV_NATIVE`: the library loads that file
instead of the jar's (the property wins).

```sh
java --enable-native-access=ALL-UNNAMED -Drata.dev.native=$HOME/rata/dev/java/native/target/release/librata_dev_java.so -cp rata-dev-0.11.0.jar:classes MonitorStatus
```

The file must be built from the same version as the jar: the library
checks, and refuses one that isn't.

## RATA

A program connects to a service by name, such as RATA_MONITOR, and opens
an install with `Install.open()`. The library finds both in the install
that `RATA` names, reading its `work/cfg/service.toml` (and a service's
secret from `work/private`), as `rata` does.

```sh
export RATA=$HOME/rata            # sh, bash, zsh
$env:RATA = "$HOME\rata"          # PowerShell
```

To name the install in code instead, pass its path:
`Install.open(Path.of("/home/me/rata"))`, or
`Client.connectService("RATA_MONITOR", "/home/me/rata")`.

## A first program

`MonitorStatus` asks a service for its status and prints it. It asks
RATA_MONITOR unless given another name. The whole program is
[dev/examples/java/MonitorStatus.java](../../../dev/examples/java/MonitorStatus.java).

<!-- example: dev/examples/java/MonitorStatus.java#imports -->
```java
import io.github.markuskimius.rata.rmp.Client;
import io.github.markuskimius.rata.rmp.RmpException;
import io.github.markuskimius.rata.rmp.ServiceStatus;
```

<!-- example: dev/examples/java/MonitorStatus.java#main -->
```java
public static void main(String[] args) {
    String name = args.length > 0 ? args[0] : "RATA_MONITOR";

    // The service's host, port, TLS, and secret come from the rata install in $RATA.
    try (Client client = Client.connectService(name)) {
        ServiceStatus status = client.status(); // ok, warn, or error, and a summary
        System.out.println(name + ": " + status.level() + "  " + status.summary());
    } catch (RmpException e) {
        System.err.println(name + ": " + e.getMessage());
        System.exit(1);
    }
}
```

- `Client.connectService(name)` connects with the service's settings from
  `$RATA`. The program names no host, port, certificate, or secret. The
  name matches without regard to case when only one service has it.
- `client.status()` asks the service's `status` topic. rata's own
  services answer it, and services you write can too
  ([Status](../../rmp/status.md)). The reply is a `ServiceStatus`: a
  `level()` (`ok`, `warn`, or `error`) and a one-line `summary()`.
- `try (…)` closes the connection at the end.
- Everything that can go wrong throws `RmpException`, which is unchecked.
  Its message ends with a code in parentheses, which `e.code()` returns;
  `e.detail()` is the text alone. A `warn` or `error` level is not an
  error: it is the service's answer.

Run it with `RATA` set and the monitor running:

```text
$ java --enable-native-access=ALL-UNNAMED -cp rata-dev-0.11.0.jar MonitorStatus.java
RATA_MONITOR: ok  4 checks ok
$ java --enable-native-access=ALL-UNNAMED -cp rata-dev-0.11.0.jar MonitorStatus.java RATA_CRON
RATA_CRON: ok  1 job, none running
```

The summary is the service's own: the monitor counts its health checks,
and the scheduler, RATA_CRON, counts its jobs. `rata status -v` shows the
same level and summary for each service with a port.

When it can't ask, it says why and exits with 1:

```text
RATA_MONITOR: localhost:7767: Connection refused (os error 61) (connect_failed)
NOPE: unknown service "NOPE" (RMP services: RATA_MONITOR, RATA_CRON) (invalid_argument)
```

The first means the monitor isn't running; the second, that the install
has no service by that name with a port. Without `RATA`, it says how to
set it.

## Modules

The jar is a module, `io.github.markuskimius.rata`, which needs only
`java.base`. A program that is a module requires it:

<!-- example: dev/examples/java/module/module-info.java#module -->
```java
module com.example.prices {
    requires io.github.markuskimius.rata;
}
```

It exports `io.github.markuskimius.rata`, `io.github.markuskimius.rata.rex`,
and `io.github.markuskimius.rata.rmp`; its internal package, with the
native functions and their loader, is not exported. On the class path,
the jar works as any jar does. A runtime made with `jlink` needs only the
module (and `java.base`): the library does its TLS in the native library,
not with the JDK's.

### Versions

`Rata.VERSION` is the version of the library a program runs with (the
jar's manifest has it as `Implementation-Version`), and
`Rata.nativeVersion()` that of the native library, which is always the
same. Calling either loads nothing more than the library itself, so a
program can call `Rata.nativeVersion()` at start to fail early on a
platform the jar doesn't cover.

## In your IDE

IntelliJ IDEA, Eclipse, and VS Code (with the Extension Pack for Java)
each open a Maven or Gradle project as it is: open the folder with the
`pom.xml` or `build.gradle(.kts)`, or in Eclipse, import it (File →
Import → Existing Maven Projects, or Existing Gradle Project). The IDE
downloads the library from Maven Central, with its sources and Javadoc,
so completion and the documentation of each class work. The native
libraries need nothing from the IDE: they are in the jar.

Set `RATA` (above) in the run configuration's environment variables, or
start the IDE from a shell that has it.

## Testing

The library's own tests use no framework, but yours can use any: JUnit
5, for one, is an ordinary test dependency (`org.junit.jupiter:junit-jupiter`
in Maven's `test` scope, or Gradle's `testImplementation` with
`useJUnitPlatform()`).

A test that needs a service doesn't need a rata install: it can start a
`Server` in the same JVM on a free port, and connect to it with
`Client.connect(new ClientOptions("127.0.0.1", port))`. [RMP in
Java](rmp.md#testing) shows how, for the PRICES example service. A test
of a program that works with an install, like the first program here,
needs one: make a scratch install with `rata init` in a temporary folder
(or write its `work/cfg` files directly), start what it needs by name,
and set `RATA` for the program. The library's own tests do this for the
examples, in
[ExamplesTest.java](../../../dev/java/src/test/java/io/github/markuskimius/rata/rmp/ExamplesTest.java).

## Where next

- [The install and its services](install-and-services.md): an
  install's configuration, and its services' state.
- [The monitor and jobs](monitor-and-jobs.md): the system's health, and
  running jobs.
- [Evaluating REX](rex.md): expressions and templates in a program.
- [RMP in Java](rmp.md): a first service, then a complete one, PRICES,
  with its clients and tests.
- [RMP in depth](../rmp/prices.md): the ideas behind each part, for
  every language.

<!-- nav -->
[← 55. RMP in JavaScript](../js/rmp.md) · [Contents](../../README.md) · [57. The install and its services →](install-and-services.md)
<!-- /nav -->
