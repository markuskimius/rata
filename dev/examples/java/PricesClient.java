// Ask the example PRICES service for prices, change one, and read its status.
//
// docs/develop/java/rmp.md walks through it. RATA must name the rata install that
// runs PRICES.
//
//     java -cp rata-dev.jar:. PricesClient                 # connect by name, from $RATA
//     java -cp rata-dev.jar:. PricesClient --yes           # also confirm warnings
//     java -cp rata-dev.jar:. PricesClient --direct PORT   # build the options by hand

import io.github.markuskimius.rata.Json;
import io.github.markuskimius.rata.rmp.Client;
import io.github.markuskimius.rata.rmp.ClientOptions;
import io.github.markuskimius.rata.rmp.Issue;
import io.github.markuskimius.rata.rmp.NodeInfo;
import io.github.markuskimius.rata.rmp.Reply;
import io.github.markuskimius.rata.rmp.RmpException;
import io.github.markuskimius.rata.rmp.Secrets;
import io.github.markuskimius.rata.rmp.ServiceStatus;
import java.io.IOException;
import java.math.BigDecimal;
import java.nio.file.Path;
import java.time.Duration;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Optional;
import java.util.StringJoiner;
import java.util.concurrent.CompletableFuture;
import java.util.concurrent.CompletionException;

public final class PricesClient {
    private PricesClient() {}

    // [doc: connect]
    /** Connect to PRICES with its settings from the rata install in $RATA:
     * host, port, TLS, and the secret to prove. */
    static Client connect() {
        return Client.connectService("PRICES");
    }
    // [/doc]

    // [doc: connect-direct]
    /** The same connection, with the options written out. */
    static Client connectDirect(int port) throws IOException {
        Path rata = Path.of(System.getenv("RATA"));
        Path secretFile = rata.resolve("work").resolve("private").resolve("prices.secret");
        ClientOptions opts = new ClientOptions("localhost", port)
                .trustDefault(rata.resolve("work").resolve("public")) // the system's authorities, plus this install's ca.crt
                .secret(Secrets.readFirst(secretFile)) // a client proves the first secret in the file
                .requestTimeout(Duration.ofSeconds(5));
        return Client.connect(opts);
    }
    // [/doc]

    // [doc: price]
    static void showPrice(Client client, String symbol) {
        Reply reply = client.request("price", symbol);
        if (reply.isOk()) {
            System.out.println(symbol + ": " + Json.object(reply.content()).get("price"));
        } else {
            printIssues(symbol, reply.error());
        }
    }

    static void printIssues(String what, List<Issue> issues) {
        for (Issue issue : issues) {
            System.out.println(what + ": " + issue.level() + ": " + issue.message() + " (" + issue.code() + ")");
        }
    }
    // [/doc]

    // [doc: set]
    static boolean setPrice(Client client, String symbol, BigDecimal price, boolean confirmed) {
        Map<String, Object> content = new LinkedHashMap<>();
        content.put("symbol", symbol);
        content.put("price", price);
        Reply reply = client.request("set", content);
        if (reply.status().equals("warn")) {
            // Not carried out. If the user agrees, send it again, ignoring the warnings.
            printIssues(symbol, reply.error());
            if (!confirmed) {
                return false;
            }
            reply = client.request("set", content, reply.warningCodes());
        }
        if (!reply.isOk()) {
            printIssues(symbol, reply.error());
            return false;
        }
        System.out.println(symbol + ": set to " + Json.object(reply.content()).get("price"));
        return true;
    }
    // [/doc]

    // [doc: pipeline]
    /** Send every request first, then wait for the replies. Each future
     * completes when its own reply arrives, in whatever order they come. */
    static void showPrices(Client client, List<String> symbols) {
        List<CompletableFuture<Reply>> pending = new ArrayList<>();
        for (String symbol : symbols) {
            pending.add(client.requestAsync("price", symbol, List.of()));
        }
        StringJoiner line = new StringJoiner(", ");
        for (int i = 0; i < symbols.size(); i++) {
            Reply reply = await(pending.get(i));
            line.add(symbols.get(i) + " " + (reply.isOk() ? Json.object(reply.content()).get("price") : null));
        }
        System.out.println(line);
    }

    /** A future's reply; a failure as the RmpException it is. */
    static <T> T await(CompletableFuture<T> future) {
        try {
            return future.join();
        } catch (CompletionException e) {
            throw e.getCause() instanceof RmpException r ? r : e;
        }
    }
    // [/doc]

    // [doc: status]
    static void showStatus(Client client) {
        ServiceStatus st;
        try {
            st = client.status();
        } catch (RmpException e) {
            if (!e.code().equals("unknown_topic")) {
                throw e;
            }
            System.out.println("PRICES has no status topic");
            return;
        }
        System.out.println("status: " + st.level() + " " + st.summary() + " " + st.fields());
    }
    // [/doc]

    // [doc: node]
    /** Which node's copy of PRICES answers, in a cluster. */
    static void showNode(Client client) {
        Optional<NodeInfo> node = client.node();
        if (node.isPresent()) {
            NodeInfo n = node.get();
            System.out.println("PRICES on " + n.node() + " (" + n.state() + ", epoch " + n.epoch() + ")");
        } else {
            System.out.println("PRICES isn't in a cluster");
        }
    }
    // [/doc]

    // [doc: main]
    public static void main(String[] args) throws IOException {
        List<String> argv = List.of(args);
        boolean direct = argv.contains("--direct");
        try (Client client = direct ? connectDirect(Integer.parseInt(argv.get(argv.indexOf("--direct") + 1))) : connect()) {
            showNode(client);
            showPrice(client, "AAPL");
            showPrice(client, "XYZ");
            setPrice(client, "AAPL", new BigDecimal("250.0"), argv.contains("--yes"));
            showPrices(client, List.of("AAPL", "MSFT", "NVDA"));
            System.out.println("report: " + client.request("report").contentJson());
            showStatus(client);
        } catch (RmpException e) {
            System.err.println("PRICES: " + e.getMessage()); // the message ends with the code
            System.exit(1);
        }
    }
    // [/doc]
}
