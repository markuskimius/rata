// PRICES: an example RMP service that keeps a table of prices.
//
// docs/develop/java/rmp.md walks through it. Run it under rata (see "Running under
// rata" there), or by hand with RATA set to a rata install whose
// service.toml has a PRICES service with a port:
//
//     java -cp rata-dev.jar:. PricesServer

import io.github.markuskimius.rata.Json;
import io.github.markuskimius.rata.rmp.Checks;
import io.github.markuskimius.rata.rmp.Reply;
import io.github.markuskimius.rata.rmp.Server;
import io.github.markuskimius.rata.rmp.ServerOptions;
import io.github.markuskimius.rata.rmp.ServiceStatus;
import java.math.BigDecimal;
import java.math.MathContext;
import java.math.RoundingMode;
import java.time.Duration;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

public final class PricesServer {
    /** How long without a change before {@code status} warns. */
    static final Duration STALE_AFTER = Duration.ofSeconds(60);
    /** A change bigger than this (10%) needs confirming. */
    static final BigDecimal BIG_MOVE = new BigDecimal("0.10");

    private PricesServer() {}

    // [doc: state]
    /** The service's state. Handlers run on several threads at once, so
     * every use of it holds its lock: synchronized (prices). */
    static final class Prices {
        final Map<String, BigDecimal> table = new HashMap<>(Map.of(
                "AAPL", new BigDecimal("187.5"),
                "MSFT", new BigDecimal("410.25"),
                "NVDA", new BigDecimal("129.0")));
        long changed = System.nanoTime();
    }
    // [/doc]

    /** The PRICES server with its topics, not yet started. */
    static Server makeServer(ServerOptions options, Prices prices) {
        // [doc: server]
        Server server = new Server(options);
        // [/doc]

        // [doc: price]
        server.topic("price", req -> {
            if (!(req.content() instanceof String symbol)) {
                return Reply.error("invalid_content", "send a symbol, such as \"AAPL\"");
            }
            BigDecimal value;
            synchronized (prices) {
                value = prices.table.get(symbol);
            }
            if (value == null) {
                return Reply.error("unknown_symbol", "no price for " + symbol, Map.of("symbol", symbol)); // with a detail
            }
            return quote(symbol, value);
        });
        // [/doc]

        // [doc: set]
        server.topic("set", req -> {
            Map<String, Object> content = req.content() instanceof Map ? Json.object(req.content()) : Map.of();
            Object symbol = content.get("symbol");
            BigDecimal value = content.get("price") instanceof Number n ? new BigDecimal(n.toString()) : null;
            Checks checks = req.checks();
            if (!(symbol instanceof String) || value == null || value.signum() <= 0) {
                checks.error("invalid_content", "send {\"symbol\": ..., \"price\": ...} with a positive price");
                return checks.finish();
            }
            synchronized (prices) {
                BigDecimal old = prices.table.get(symbol);
                if (old == null) {
                    checks.warn("new_symbol", symbol + " has no price yet");
                } else {
                    BigDecimal move = value.subtract(old).abs().divide(old, MathContext.DECIMAL64);
                    if (move.compareTo(BIG_MOVE) > 0) {
                        long pct = move.movePointRight(2).setScale(0, RoundingMode.HALF_EVEN).longValue();
                        checks.warn("big_move", symbol + " moves " + pct + "%, from " + old + " to " + value);
                    }
                }
                Reply stop = checks.finish();
                if (stop != null) {
                    return stop; // errors, or warnings the client didn't ignore
                }
                prices.table.put((String) symbol, value);
                prices.changed = System.nanoTime();
            }
            return quote((String) symbol, value);
        });
        // [/doc]

        // [doc: primary-only]
        // In a cluster, only the primary's copy changes prices: on any other
        // node, `set` answers `not_primary`, and a client that follows the
        // primary connects to it. Outside a cluster, this changes nothing.
        server.primaryOnly("set");
        // [/doc]

        // [doc: report]
        server.slowTopic("report", req -> {
            Thread.sleep(200); // stands for slow work: a database, a file, another service
            List<BigDecimal> values;
            synchronized (prices) {
                values = new ArrayList<>(prices.table.values());
            }
            BigDecimal sum = values.stream().reduce(BigDecimal.ZERO, BigDecimal::add);
            Map<String, Object> out = new LinkedHashMap<>();
            out.put("count", values.size());
            out.put("average", sum.divide(BigDecimal.valueOf(values.size()), 2, RoundingMode.HALF_EVEN));
            return out;
        });
        // [/doc]

        // [doc: status]
        server.status(() -> {
            int count;
            double age;
            synchronized (prices) {
                count = prices.table.size();
                age = (System.nanoTime() - prices.changed) / 1e9;
            }
            ServiceStatus st = age > STALE_AFTER.toSeconds()
                    ? ServiceStatus.warn(String.format("prices stale: no change for %.0fs", age))
                    : ServiceStatus.ok(String.format("%d prices, changed %.0fs ago", count, age));
            return st.with("symbols", count).with("age_secs", Math.round(age));
        });
        // [/doc]

        return server;
    }

    /** A price as content: {"symbol": ..., "price": ...}, in that order. */
    static Map<String, Object> quote(String symbol, BigDecimal price) {
        Map<String, Object> m = new LinkedHashMap<>();
        m.put("symbol", symbol);
        m.put("price", price);
        return m;
    }

    // [doc: main]
    public static void main(String[] args) throws Exception {
        ServerOptions options = ServerOptions.forService("PRICES") // settings from $RATA
                .server("prices-example 1.0"); // the program and its version, which `info` reports
        Server server = makeServer(options, new Prices());

        // `rata stop` on Unix sends SIGTERM: the JVM runs its shutdown hooks, then exits.
        Runtime.getRuntime().addShutdownHook(new Thread(server::close)); // clients get an abort with `shutdown`

        server.start();
        System.out.println("PRICES serving on port " + server.port(0));
        Thread.currentThread().join(); // until the JVM exits
    }
    // [/doc]
}
