// The first program in docs/develop/java/getting-started.md: ask a service of
// the rata install in $RATA for its status, by name.
//
//     java -cp rata-rmp.jar:. MonitorStatus [SERVICE]

// [doc: imports]
import io.github.markuskimius.rata.rmp.Client;
import io.github.markuskimius.rata.rmp.RmpException;
import io.github.markuskimius.rata.rmp.ServiceStatus;
// [/doc]

public final class MonitorStatus {
    private MonitorStatus() {}

    // [doc: main]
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
    // [/doc]
}
