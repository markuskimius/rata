// The program of docs/develop/java/cluster.md: this node of a cluster, as a
// program sees it, in the rata install in $RATA.
//
//     java -cp rata-dev.jar:. Node                          this node's state, and every node's
//     java -cp rata-dev.jar:. Node where SERVICE            where SERVICE runs on each node
//     java -cp rata-dev.jar:. Node watch SERVICE [N]        print each change of state (N of them)
//     java -cp rata-dev.jar:. Node fail SERVICE REASON      report a failure only a failover fixes
//     java -cp rata-dev.jar:. Node failover [--force]       fail over, as `rata failover` does
//
// Exit code: 0, or 1 if the monitor refused or couldn't be reached.

// [doc: imports]
import io.github.markuskimius.rata.Install;
import io.github.markuskimius.rata.Json;
import io.github.markuskimius.rata.NodeChange;
import io.github.markuskimius.rata.RataException;
import io.github.markuskimius.rata.ServiceAddress;
import java.time.Duration;
import java.util.ArrayList;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.Optional;
// [/doc]

public final class Node {
    private Node() {}

    // [doc: state]
    /** This node's state, and every node of the cluster. */
    static void show(Install inst) {
        Map<String, Object> st = inst.nodeState();
        System.out.println(st.get("node") + " is " + st.get("state") + " (epoch " + st.get("epoch") + ", " + st.get("phase") + ")");
        // What `rata node --json` prints: this node, and a row per node.
        Map<String, Object> doc = inst.nodeDocument();
        for (Object row : (List<?>) doc.get("nodes")) {
            Map<String, Object> n = Json.object(row);
            String role = ((String) n.get("default_role")).toUpperCase(Locale.ROOT);
            System.out.println("  " + n.get("node") + " " + n.get("state") + " DEFAULT_" + role);
        }
    }
    // [/doc]

    // [doc: where]
    /** Where a service runs on each node: its host and port. */
    static void whereIs(Install inst, String service) {
        List<String> names = new ArrayList<>();
        for (Object row : (List<?>) inst.nodeDocument().get("nodes")) {
            names.add((String) Json.object(row).get("node"));
        }
        if (names.isEmpty()) {
            System.out.println("not in a cluster");
        }
        for (String name : names) {
            Optional<ServiceAddress> at = inst.serviceOn(name, service);
            if (at.isPresent()) {
                System.out.println(name + ": " + at.get().host() + ":" + at.get().port());
            } else {
                System.out.println(name + ": not there");
            }
        }
    }
    // [/doc]

    // [doc: watch]
    /** Print each new state of the node ({@code states} of them), as
     * {@code service}; a service with {@code state = "ack"} says it is
     * ready each time. */
    static void watch(Install inst, String service, long states) {
        long seq = 0;
        long seen = 0;
        Object last = null;
        while (seen < states) {
            // At once the first time (seq 0), then when the document changes;
            // after a minute without a change, the same document again.
            NodeChange change = inst.nodeWait(seq, service, Duration.ofSeconds(60));
            Map<String, Object> st = change.state();
            if (change.seq() == seq) {
                continue;
            }
            seq = change.seq();
            if (change.ack()) {
                inst.nodeAck(service, seq);
            }
            // The document also changes within a state (during a failover,
            // say): print only new states.
            if (!st.get("state").equals(last)) {
                last = st.get("state");
                seen++;
                Object role = st.get("role") instanceof String r ? r : "none";
                System.out.println(st.get("node") + " is " + st.get("state") + " (role " + role + "): " + st.get("reason"));
            }
        }
    }
    // [/doc]

    // [doc: fail]
    /** Report a failure that only a failover fixes, and say what the monitor
     * did: {@code failover} (the primary hands over to the secondary),
     * {@code alert} (a primary with no secondary to hand over to stays
     * PRIMARY), {@code failed} (any other node goes to FAILED), or
     * {@code none} (already stopped or failed). */
    static void fail(Install inst, String service, String reason) {
        Map<String, Object> done = inst.reportFailure(service, reason);
        System.out.println("reported: " + done.get("action"));
    }
    // [/doc]

    // [doc: failover]
    /** Fail over, as `rata failover [--force]`. A warning (such as a
     * secondary that isn't ready) stops it unless {@code force}. */
    static void failover(Install inst, boolean force) {
        try {
            Map<String, Object> doc = inst.failover(force, "node example");
            Object primary = doc.get("primary") instanceof String p ? p : "this node";
            System.out.println("the primary is " + primary);
        } catch (RataException e) {
            if (!e.warning()) {
                throw e;
            }
            System.out.println("stopped by a warning: " + e.detail() + "; --force goes ahead");
        }
    }
    // [/doc]

    static void run(Install inst, List<String> a) {
        if (a.isEmpty()) {
            show(inst);
        } else if (a.size() == 2 && a.get(0).equals("where")) {
            whereIs(inst, a.get(1));
        } else if (a.size() == 2 && a.get(0).equals("watch")) {
            watch(inst, a.get(1), Long.MAX_VALUE);
        } else if (a.size() == 3 && a.get(0).equals("watch")) {
            long n;
            try {
                n = Long.parseLong(a.get(2));
            } catch (NumberFormatException e) {
                n = 1;
            }
            watch(inst, a.get(1), n);
        } else if (a.size() == 3 && a.get(0).equals("fail")) {
            fail(inst, a.get(1), a.get(2));
        } else if (a.equals(List.of("failover"))) {
            failover(inst, false);
        } else if (a.equals(List.of("failover", "--force"))) {
            failover(inst, true);
        } else {
            System.err.println("usage: Node [where SERVICE | watch SERVICE [N] | fail SERVICE REASON | failover [--force]]");
        }
    }

    public static void main(String[] args) {
        int code = 0;
        try (Install inst = Install.open()) { // the install in $RATA
            run(inst, List.of(args));
        } catch (RataException e) {
            System.err.println(e.getMessage()); // the message ends with e.code()
            code = 1;
        }
        System.exit(code);
    }
}
