package rata.consumer;

import io.github.markuskimius.rata.Rata;
import io.github.markuskimius.rata.RataException;
import io.github.markuskimius.rata.RataTime;
import io.github.markuskimius.rata.rex.Env;
import io.github.markuskimius.rata.rmp.Client;
import io.github.markuskimius.rata.rmp.ClientOptions;
import io.github.markuskimius.rata.rmp.Json;
import io.github.markuskimius.rata.rmp.Server;
import io.github.markuskimius.rata.rmp.ServerOptions;
import java.lang.module.ModuleDescriptor;
import java.nio.file.Paths;
import java.util.Map;
import java.util.Set;
import java.util.TreeSet;

/** The library on the module path, from its jar: its module is named,
 * exports its three packages (not the internal one), needs only java.base,
 * loads the native library the jar carries, and works. */
public final class Main {
    private Main() {}

    static void check(boolean ok, String what) {
        if (!ok) throw new AssertionError(what);
    }

    public static void main(String[] args) throws Exception {
        Module m = Server.class.getModule();
        check(m.isNamed(), "the library is not a named module");
        check(m.getName().equals("io.github.markuskimius.rata"), m.getName());
        ModuleDescriptor d = m.getDescriptor();
        check(!d.isAutomatic(), "an automatic module");
        Set<String> requires = new TreeSet<>();
        for (ModuleDescriptor.Requires r : d.requires()) requires.add(r.name());
        check(requires.equals(Set.of("java.base")), "requires " + requires);
        Set<String> exports = new TreeSet<>();
        for (ModuleDescriptor.Exports e : d.exports()) exports.add(e.source());
        check(exports.equals(Set.of("io.github.markuskimius.rata", "io.github.markuskimius.rata.rex", "io.github.markuskimius.rata.rmp")),
                "exports " + exports);
        check(d.packages().contains("io.github.markuskimius.rata.internal"), "packages " + d.packages());
        check(!m.isExported("io.github.markuskimius.rata.internal"), "the internal package is exported");

        // The native library: the jar's own, unless told otherwise.
        check(Rata.VERSION.equals(Rata.nativeVersion()), Rata.nativeVersion());
        boolean own = System.getProperty("rata.dev.native") == null && System.getenv("RATA_DEV_NATIVE") == null;
        check(!own || Rata.nativeLibrary().startsWith("/io/github/markuskimius/rata/native/"), Rata.nativeLibrary());

        try (Server server = new Server(new ServerOptions().service("MODULE").server("rata.consumer " + Rata.VERSION).listen("127.0.0.1:0"))) {
            server.topic("hello", req -> "hello, " + req.content());
            server.start();
            try (Client client = Client.connect(new ClientOptions("127.0.0.1", server.port(0)))) {
                check("hello, module".equals(client.request("hello", "module").content()), "hello");
                Map<String, Object> info = Json.object(client.request("info").content());
                check(("rata.consumer " + Rata.VERSION).equals(info.get("server")), "info: " + info);
            }
        }
        try (Env env = new Env()) {
            check(Long.valueOf(42).equals(env.eval("6 * 7")), "rex");
        }
        RataTime.parse(RataTime.now().toString());
        try {
            io.github.markuskimius.rata.Install.open(Paths.get("relative"));
            throw new AssertionError("opened a relative install");
        } catch (RataException e) {
            check(e.code().equals("rata_invalid"), e.code());
        }
        System.out.println("ok    module: io.github.markuskimius.rata " + Rata.VERSION + " on the module path (native: " + Rata.nativeLibrary() + ")");
    }
}
