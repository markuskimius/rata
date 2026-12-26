// The quick start in docs/develop/languages/java.md: a service with one topic, and a
// client asking it, in one program.
//
//     java -cp rata-rmp.jar:. Quickstart [PORT]

// [doc: imports]
import io.github.markuskimius.rata.rmp.*;
// [/doc]

public final class Quickstart {
    private Quickstart() {}

    public static void main(String[] args) throws Exception {
        int port = args.length > 0 ? Integer.parseInt(args[0]) : 7771;

        // [doc: server]
        Server server = new Server(new ServerOptions().service("HELLO").listen("127.0.0.1:" + port));
        server.topic("hello", req -> "hello, " + req.content());
        server.start(); // serves on its own threads until server.close()
        // [/doc]

        // [doc: client]
        try (Client client = Client.connect(new ClientOptions("127.0.0.1", port))) {
            Reply reply = client.request("hello", "world");
            System.out.println(reply.status() + " " + reply.content()); // ok hello, world
        }
        // [/doc]

        server.close();
    }
}
