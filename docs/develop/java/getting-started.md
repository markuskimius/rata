# 44. Getting started with Java

<!-- nav -->
[← 43. RMP in JavaScript](../js/rmp.md) · [Contents](../../README.md) · [45. RMP in Java →](rmp.md)
<!-- /nav -->

rata's Java library is `rata-rmp`, on Maven Central as
`io.github.markuskimius:rata-rmp`. Today it offers one thing: RMP, the rata
messaging protocol, with a client and a server. A later release will cover
more of rata, under a new name.

This chapter sets up a project that uses the library and runs a first
program, which asks a service of your rata install for its status.
[RMP in Java](rmp.md) then covers clients and services in full.

## What you need

- **Java 17 or later**, any JDK (`java -version` shows yours). The
  library has no other dependencies: it has its own small JSON reader and
  writer, and uses the JDK's TLS.
- **A rata install**, for the first program: rata installed
  ([Installing rata](../../intro/installing.md)), an install made with
  `rata init`, and its monitor, RATA_MONITOR, running (`rata start
  RATA_MONITOR`). [A tour of rata](../../intro/tour.md) does all three.

## Adding the library

The package is `io.github.markuskimius.rata.rmp`.

### Maven

In `pom.xml`:

```xml
<dependency>
  <groupId>io.github.markuskimius</groupId>
  <artifactId>rata-rmp</artifactId>
  <version>0.0.6</version>
</dependency>
```

### Gradle

In `build.gradle.kts` (Kotlin DSL):

```kotlin
dependencies {
    implementation("io.github.markuskimius:rata-rmp:0.0.6")
}
```

In `build.gradle` (Groovy DSL):

```groovy
dependencies {
    implementation "io.github.markuskimius:rata-rmp:0.0.6"
}
```

Either needs `mavenCentral()` in `repositories`, as most builds already
have.

### Without a build tool

The library is one jar. Download `rata-rmp-0.0.6.jar` from
[Maven Central](https://repo1.maven.org/maven2/io/github/markuskimius/rata-rmp/)
(the folder of the version you want) and put it on the class path:

```sh
javac -cp rata-rmp-0.0.6.jar -d classes MonitorStatus.java
java -cp rata-rmp-0.0.6.jar:classes MonitorStatus     # on Windows, ; for :
```

A program in one source file can also run without compiling it first:

```sh
java -cp rata-rmp-0.0.6.jar MonitorStatus.java
```

### Modules

The jar is a module, `io.github.markuskimius.rata.rmp`, which needs only
`java.base`. A program that is a module requires it:

<!-- example: rmp/examples/java/module/module-info.java#module -->
```java
module com.example.prices {
    requires io.github.markuskimius.rata.rmp;
}
```

On the class path, it works as any jar does. A runtime made with `jlink`
for Java 17 to 21 also needs `--add-modules jdk.crypto.ec` for TLS with a
rata install's certificates (from Java 22, that is part of `java.base`).

### Versions

`Rmp.VERSION` is the version of the library a program runs with; the
jar's manifest has it as `Implementation-Version`.

## In your IDE

IntelliJ IDEA, Eclipse, and VS Code (with the Extension Pack for Java)
each open a Maven or Gradle project as it is: open the folder with the
`pom.xml` or `build.gradle(.kts)`, or in Eclipse, import it (File →
Import → Existing Maven Projects, or Existing Gradle Project). The IDE
downloads the library from Maven Central, with its sources and Javadoc,
so completion and the documentation of each class work.

Set `RATA` (below) in the run configuration's environment variables, or
start the IDE from a shell that has it.

## RATA

A program connects to a service by name, such as RATA_MONITOR. The library
finds the service's settings in the install that `RATA` names: its host,
its port, whether it uses TLS, and the secret to prove. They are in
`$RATA/work/cfg/rmp.json`, which `rata install` writes.

```sh
export RATA=$HOME/rata            # sh, bash, zsh
$env:RATA = "$HOME\rata"          # PowerShell
```

To name the install in code instead, pass its path:
`Client.connectService("RATA_MONITOR", "/home/me/rata")`.

## A first program

`MonitorStatus` asks a service for its status and prints it. It asks
RATA_MONITOR unless given another name. The whole program is
[rmp/examples/java/MonitorStatus.java](../../../rmp/examples/java/MonitorStatus.java).

<!-- example: rmp/examples/java/MonitorStatus.java#imports -->
```java
import io.github.markuskimius.rata.rmp.Client;
import io.github.markuskimius.rata.rmp.RmpException;
import io.github.markuskimius.rata.rmp.ServiceStatus;
```

<!-- example: rmp/examples/java/MonitorStatus.java#main -->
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
  `$RATA`. The program names no host, port, certificate, or secret.
- `client.status()` asks the service's `status` topic. rata's own
  services answer it, and services you write can too
  ([Status](../../rmp/status.md)). The reply is a `ServiceStatus`: a
  `level()` (`ok`, `warn`, or `error`) and a one-line `summary()`.
- `try (…)` closes the connection at the end.
- Everything that can go wrong throws `RmpException`, which is unchecked.
  Its message ends with a code in parentheses, which `e.code()` returns.

Run it with `RATA` set and the monitor running:

```text
$ java -cp rata-rmp-0.0.6.jar MonitorStatus.java
RATA_MONITOR: ok  4 checks ok
$ java -cp rata-rmp-0.0.6.jar MonitorStatus.java RATA_CRON
RATA_CRON: ok  1 job, none running
```

The summary is the service's own: the monitor counts its health checks,
and the scheduler, RATA_CRON, counts its jobs. `rata status -v` shows the
same level and summary for each service with a port.

When it can't ask, it says why and exits with 1:

```text
RATA_MONITOR: RATA is not set (invalid_argument)
RATA_MONITOR: localhost:7767: Connection refused (connect_failed)
NOPE: no RMP service 'NOPE' in /home/me/rata (configured: RATA_CRON, RATA_MONITOR) (invalid_argument)
```

The second means the monitor isn't running; the third, that the install
has no service by that name with a port.

## Testing

The library's own tests use no framework, but yours can use any: JUnit
5, for one, is an ordinary test dependency (`org.junit.jupiter:junit-jupiter`
in Maven's `test` scope, or Gradle's `testImplementation` with
`useJUnitPlatform()`).

A test that needs a service doesn't need a rata install: it can start a
`Server` in the same JVM on a free port, and connect to it with
`Client.connect(new ClientOptions("127.0.0.1", port))`. [RMP in
Java](rmp.md#testing) shows how, for the PRICES example service.

## Where next

- [RMP in Java](rmp.md): writing a service, and clients of it.
- [Running under rata](rmp.md#running-under-rata): packaging a Java
  service as one jar, and the `service.toml` entry that runs it.

<!-- nav -->
[← 43. RMP in JavaScript](../js/rmp.md) · [Contents](../../README.md) · [45. RMP in Java →](rmp.md)
<!-- /nav -->
