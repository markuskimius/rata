package io.github.markuskimius.rata;

import io.github.markuskimius.rata.internal.NativeLoader;
import io.github.markuskimius.rata.rex.Env;
import io.github.markuskimius.rata.rmp.Client;
import io.github.markuskimius.rata.rmp.ClientOptions;
import io.github.markuskimius.rata.rmp.Server;
import io.github.markuskimius.rata.rmp.ServerOptions;

/**
 * A quick check that the library loads its native library and works: REX,
 * the datetime format, and an RMP round trip on loopback. The publish
 * workflow runs it on each platform, with the library laid out as the jar
 * carries it, so it also checks the loader picks this platform's.
 *
 * <pre>
 * java -cp CLASSES:NATIVES io.github.markuskimius.rata.Smoke [VERSION [TARGET]]
 * </pre>
 */
public final class Smoke {
    private Smoke() {}

    static void check(boolean ok, String what) {
        if (!ok) throw new AssertionError(what);
    }

    public static void main(String[] args) throws Exception {
        if (args.length > 0) check(Rata.VERSION.equals(args[0]) && Rata.nativeVersion().equals(args[0]), "version " + Rata.nativeVersion());
        if (args.length > 1) check(args[1].equals(NativeLoader.target()), "target " + NativeLoader.target());
        try (Env env = new Env()) {
            check(Long.valueOf(3).equals(env.eval("1 + 2")), "rex");
        }
        check(RataTime.parse(RataTime.now().toString()).toString().length() == 36, "datetime");
        try (Server server = new Server(new ServerOptions().listen("127.0.0.1:0"))) {
            server.topic("hello", req -> "hello, " + req.content());
            server.start();
            try (Client client = Client.connect(new ClientOptions("127.0.0.1", server.port(0)))) {
                check("hello, world".equals(client.request("hello", "world").content()), "rmp");
            }
        }
        System.out.println("rata-dev " + Rata.VERSION + " works on " + NativeLoader.target() + " (Java " + Runtime.version()
                + ", " + Rata.nativeLibrary() + ")");
    }
}
