// Tests for the example PRICES service, run in-process with no rata install.
// docs/develop/languages/java.md shows them under "Testing". Plain java, no test framework:
//
//     java -cp rata-rmp.jar:. PricesTest

import io.github.markuskimius.rata.rmp.Client;
import io.github.markuskimius.rata.rmp.ClientOptions;
import io.github.markuskimius.rata.rmp.Json;
import io.github.markuskimius.rata.rmp.Reply;
import io.github.markuskimius.rata.rmp.RmpException;
import io.github.markuskimius.rata.rmp.Server;
import io.github.markuskimius.rata.rmp.ServerOptions;
import io.github.markuskimius.rata.rmp.ServiceStatus;
import java.math.BigDecimal;
import java.util.List;
import java.util.Map;

public final class PricesTest {
    static int passed, failed;

    private PricesTest() {}

    // [doc: test]
    interface Body {
        void run(PricesServer.Prices prices, Client client) throws Exception;
    }

    /** Run one test against a server of its own. */
    static void test(String name, Body body) {
        // Port 0: the system picks a free port. No TLS and no secret.
        PricesServer.Prices prices = new PricesServer.Prices();
        Server server = PricesServer.makeServer(new ServerOptions().service("PRICES").listen("127.0.0.1:0"), prices);
        try {
            server.start();
            try (Client client = Client.connect(new ClientOptions("127.0.0.1", server.port(0)))) {
                body.run(prices, client);
            }
            passed++;
            System.out.println("ok    " + name);
        } catch (Throwable t) {
            failed++;
            System.out.println("FAIL  " + name);
            t.printStackTrace(System.out);
        } finally {
            server.close();
        }
    }

    static void tests() {
        test("price", (prices, client) -> {
            Reply reply = client.request("price", "AAPL");
            eq("ok", reply.status());
            eq("{\"symbol\":\"AAPL\",\"price\":187.5}", reply.contentJson());
        });

        test("unknown symbol", (prices, client) -> {
            Reply reply = client.request("price", "XYZ");
            eq("error", reply.status());
            eq("unknown_symbol", reply.error().get(0).code());
        });

        test("a big move needs confirming", (prices, client) -> {
            Map<String, Object> change = Map.of("symbol", "AAPL", "price", 250);
            Reply reply = client.request("set", change);
            eq("warn", reply.status());
            eq(List.of("big_move"), reply.warningCodes());
            eq(new BigDecimal("187.5"), price(client, "AAPL")); // unchanged

            reply = client.request("set", change, List.of("big_move"));
            eq("ok", reply.status());
            eq(250L, price(client, "AAPL"));
        });

        test("status", (prices, client) -> {
            eq("ok", client.status().level());
            synchronized (prices) {
                prices.changed = System.nanoTime() - PricesServer.STALE_AFTER.plusSeconds(1).toNanos();
            }
            ServiceStatus st = client.status();
            eq("warn", st.level());
            check(st.summary().contains("stale"), st.summary());
        });
    }
    // [/doc]

    static void moreTests() {
        test("invalid content", (prices, client) -> {
            List<Object> bad = List.of(Json.NULL, Map.of("symbol", "AAPL"), Map.of("symbol", "AAPL", "price", true),
                    Map.of("symbol", "AAPL", "price", -1));
            for (Object content : bad) {
                Reply reply = client.request("set", content);
                eq("error", reply.status());
                eq("invalid_content", reply.error().get(0).code());
            }
            Reply none = client.request("set");
            eq("invalid_content", none.error().get(0).code());
            eq("invalid_content", client.request("price", 42).error().get(0).code());
        });

        test("unknown symbol detail", (prices, client) -> {
            eq(Map.of("symbol", "XYZ"), client.request("price", "XYZ").error().get(0).detail());
        });

        test("a new symbol warns", (prices, client) -> {
            Map<String, Object> change = Map.of("symbol", "TSLA", "price", 300);
            eq("new_symbol", client.request("set", change).error().get(0).code());
            eq("ok", client.request("set", change, List.of("new_symbol")).status());
            eq(300L, price(client, "TSLA"));
        });

        test("a small move needs no confirming", (prices, client) -> {
            eq("ok", client.request("set", Map.of("symbol", "MSFT", "price", 420)).status());
        });

        test("the big_move message", (prices, client) -> {
            Reply reply = client.request("set", Map.of("symbol", "AAPL", "price", new BigDecimal("250.0")));
            eq("AAPL moves 33%, from 187.5 to 250.0", reply.error().get(0).message());
        });

        test("report and info", (prices, client) -> {
            eq("{\"count\":3,\"average\":242.25}", client.request("report").contentJson());
            Map<String, Object> info = Json.object(client.request("info").content());
            eq("PRICES", info.get("service"));
            eq(List.of("info", "ping", "price", "report", "set", "status"), info.get("topics"));
        });

        test("status fields", (prices, client) -> {
            ServiceStatus st = client.status();
            eq(3L, st.fields().get("symbols"));
            check(st.summary().startsWith("3 prices, changed "), st.summary());
        });

        test("unknown topic", (prices, client) -> {
            Reply reply = client.request("nope");
            eq("error", reply.status());
            eq("unknown_topic", reply.error().get(0).code());
        });

        test("stop aborts clients", (prices, client) -> {
            // The server the test made; test() closes it again, which does nothing.
            Server server = PricesServer.makeServer(new ServerOptions().service("PRICES").listen("127.0.0.1:0"), prices);
            server.start();
            try (Client c = Client.connect(new ClientOptions("127.0.0.1", server.port(0)))) {
                eq("ok", c.request("ping").status());
                server.close();
                try {
                    c.request("price", "AAPL");
                    throw new AssertionError("no RmpException");
                } catch (RmpException e) {
                    check(e.code().equals("shutdown") || e.code().equals("closed"), e.code());
                }
            }
        });
    }

    static Object price(Client client, String symbol) {
        return Json.object(client.request("price", symbol).content()).get("price");
    }

    static void eq(Object want, Object got) {
        if (want == null ? got != null : !want.equals(got)) {
            throw new AssertionError("expected <" + want + "> but got <" + got + ">");
        }
    }

    static void check(boolean ok, String what) {
        if (!ok) {
            throw new AssertionError(what);
        }
    }

    public static void main(String[] args) {
        tests();
        moreTests();
        System.out.println(passed + " passed, " + failed + " failed");
        System.exit(failed == 0 ? 0 : 1);
    }
}
