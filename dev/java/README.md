# rata-dev for Java

rata's library for Java 17 and later: a rata install and its services,
the monitor and jobs, the node in a cluster, REX, the rata datetime
format, and RMP (a client and a server), on the Rust code that rata itself runs, through JNI. The jar
carries the native library for Linux (x86-64 and ARM64, glibc and musl),
macOS (Intel and Apple silicon), and Windows (x86-64 and ARM64), and
loads the one for the machine it runs on; it has no other dependencies.
[Getting started with Java](https://github.com/markuskimius/rata/blob/main/docs/develop/java/getting-started.md)
sets up a project and a first program.

```xml
<dependency>
  <groupId>io.github.markuskimius</groupId>
  <artifactId>rata-dev</artifactId>
  <version>0.13.1</version>
</dependency>
```

Gradle: `implementation("io.github.markuskimius:rata-dev:0.13.1")`.

## Quick start

```java
import io.github.markuskimius.rata.rmp.*;

public class Hello {
    public static void main(String[] args) throws Exception {
        Server server = new Server(new ServerOptions().service("HELLO").listen("127.0.0.1:7771"));
        server.topic("hello", req -> "hello, " + req.content());
        server.start();

        try (Client client = Client.connect(new ClientOptions("127.0.0.1", 7771))) {
            Reply reply = client.request("hello", "world");
            System.out.println(reply.status() + " " + reply.content()); // ok hello, world
        }
        server.close();
    }
}
```

In a rata install, `Install.open()` opens the install that `$RATA` names
(its services, the monitor's and the jobs' documents), and RMP clients and
servers take their settings by name (`Client.connectService("PRICES")`,
`ServerOptions.forService("PRICES")`): host, port, TLS, and secrets.

The jar is a module, `io.github.markuskimius.rata`, which needs only
`java.base`; on the class path it works as any jar does. `Rata.VERSION` is
the library's version. Up to 0.0.6 the Java library was `rata-rmp`, RMP
only, in plain Java; its API lives on in the package
`io.github.markuskimius.rata.rmp`, and
[the upgrading appendix](https://github.com/markuskimius/rata/blob/main/docs/upgrading.md#upgrading-java-programs-to-rata-dev)
lists what changed.

## Documentation

- [Getting started with Java](https://github.com/markuskimius/rata/blob/main/docs/develop/java/getting-started.md),
  then [the install and its services](https://github.com/markuskimius/rata/blob/main/docs/develop/java/install-and-services.md),
  [the monitor and jobs](https://github.com/markuskimius/rata/blob/main/docs/develop/java/monitor-and-jobs.md),
  [the node in a cluster](https://github.com/markuskimius/rata/blob/main/docs/develop/java/cluster.md),
  [evaluating REX](https://github.com/markuskimius/rata/blob/main/docs/develop/java/rex.md), and
  [RMP in Java](https://github.com/markuskimius/rata/blob/main/docs/develop/java/rmp.md).
- [The RMP book](https://github.com/markuskimius/rata/blob/main/docs/rmp/README.md): the ideas, for every language.
- [The protocol](https://github.com/markuskimius/rata/blob/main/docs/reference/rmp-protocol.md): the wire format.

## Building and testing

The native library is Rust (`native/`, a JNI library over the rata
crate); building it needs Rust 1.89 or later, and CMake and a C compiler
for the TLS library.

```sh
cargo build --bin rata --bin rmp --bin rata-cron --bin rata-monitor --example testsvc   # from the repository root
dev/java/test.sh            # builds native/ with cargo, then plain javac and java
```

To use a native library built from source, name it with
`-Drata.dev.native=PATH` or `RATA_DEV_NATIVE=PATH`. The tests run the
conformance suite against a Java server, run the client against `rmp
conformance-server`, use scratch installs for TLS, services, the monitor,
and jobs, run the examples in `dev/examples/java` (which the book shows),
and check the library as a module, from a jar holding the native
library. `mvn package` builds the jar, with sources and javadoc; it
includes the native libraries found in `natives/` (the publish workflow
puts all eight there).
