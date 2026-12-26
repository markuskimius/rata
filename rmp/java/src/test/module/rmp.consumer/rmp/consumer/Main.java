package rmp.consumer;

import io.github.markuskimius.rata.rmp.Client;
import io.github.markuskimius.rata.rmp.ClientOptions;
import io.github.markuskimius.rata.rmp.Json;
import io.github.markuskimius.rata.rmp.Rmp;
import io.github.markuskimius.rata.rmp.Server;
import io.github.markuskimius.rata.rmp.ServerOptions;
import java.lang.module.ModuleDescriptor;
import java.util.Map;
import java.util.Set;
import java.util.TreeSet;

/** The library on the module path: its module is named, exports its
 * package, needs only java.base, and works (a server and a client). */
public final class Main {
    private Main() {}

    static void check(boolean ok, String what) {
        if (!ok) throw new AssertionError(what);
    }

    public static void main(String[] args) throws Exception {
        Module m = Server.class.getModule();
        check(m.isNamed(), "the library is not a named module");
        check(m.getName().equals("io.github.markuskimius.rata.rmp"), m.getName());
        ModuleDescriptor d = m.getDescriptor();
        check(!d.isAutomatic(), "an automatic module");
        Set<String> requires = new TreeSet<>();
        for (ModuleDescriptor.Requires r : d.requires()) requires.add(r.name());
        check(requires.equals(Set.of("java.base")), "requires " + requires);
        Set<String> exports = new TreeSet<>();
        for (ModuleDescriptor.Exports e : d.exports()) exports.add(e.source());
        check(exports.equals(Set.of("io.github.markuskimius.rata.rmp")), "exports " + exports);

        try (Server server = new Server(new ServerOptions().service("MODULE").server("rmp.consumer " + Rmp.VERSION).listen("127.0.0.1:0"))) {
            server.topic("hello", req -> "hello, " + req.content());
            server.start();
            try (Client client = Client.connect(new ClientOptions("127.0.0.1", server.port(0)))) {
                check("hello, module".equals(client.request("hello", "module").content()), "hello");
                Map<String, Object> info = Json.object(client.request("info").content());
                check(("rmp.consumer " + Rmp.VERSION).equals(info.get("server")), "info: " + info);
            }
        }
        System.out.println("ok    module: io.github.markuskimius.rata.rmp " + Rmp.VERSION + " on the module path");
    }
}
