# rata-rmp for Java

RMP, the rata messaging protocol, for Java 17 and later: a client and a
server, with no dependencies.
[Getting started with Java](https://github.com/markuskimius/rata/blob/main/docs/develop/java/getting-started.md)
walks through a complete example service and its clients; the protocol is
described in [the RMP book](https://github.com/markuskimius/rata/blob/main/docs/rmp/README.md).

```xml
<dependency>
  <groupId>io.github.markuskimius</groupId>
  <artifactId>rata-rmp</artifactId>
  <version>0.0.6</version>
</dependency>
```

Gradle: `implementation("io.github.markuskimius:rata-rmp:0.0.6")`.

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

In a rata install, clients and servers take their settings by name from
`$RATA` (`Client.connectService("PRICES")`,
`ServerOptions.forService("PRICES")`): host, port, TLS, and secrets.

The jar is a module, `io.github.markuskimius.rata.rmp`, which needs only
`java.base`: a modular program has `requires io.github.markuskimius.rata.rmp;`
in its `module-info.java`. On the class path it works as any jar does.
`Rmp.VERSION` is the library's version.

## Documentation

- [Getting started with Java](https://github.com/markuskimius/rata/blob/main/docs/develop/java/getting-started.md): installing, a project, a first program; then [RMP in Java](https://github.com/markuskimius/rata/blob/main/docs/develop/java/rmp.md): connecting, sending requests
  (and futures), serving topics, warnings and `ignore`, slow handlers, the
  `status` topic, TLS and secrets, testing, running under rata (and
  `rata stop` on Windows), and an API summary, with a complete example
  service.
- [The RMP book](https://github.com/markuskimius/rata/blob/main/docs/rmp/README.md): the ideas, for every language, with a glossary and an index.
- [The protocol](https://github.com/markuskimius/rata/blob/main/docs/reference/rmp-protocol.md): the wire format.

## Tests

```sh
cargo build                 # the rata and rmp binaries, from the repository root
rmp/java/test.sh            # plain javac and java
```

The tests run the conformance suite against a Java server, run the client
against `rmp conformance-server`, and use scratch installs made by
`rata init` for TLS and `connectService`. They also run the examples in
`rmp/examples/java`, which the guide shows: their own tests, the quick
starts, and the PRICES service started by `rata start`, with its client
run against it, and check the library as a module: a small program that
requires it (`src/test/module`) runs on the module path. `mvn package`
builds the jar, with sources and javadoc.
