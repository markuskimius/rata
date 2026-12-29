// The program of docs/develop/java/install-and-services.md: list the services
// of the rata install in $RATA and whether each is running, or start, stop,
// or restart one, as rata's own commands do.
//
//     java -cp rata-dev.jar:. Services                  every service, and its state
//     java -cp rata-dev.jar:. Services start NAME       or stop, or restart
//
// Exit code: 0 if all went well; 1 if not.

// [doc: imports]
import io.github.markuskimius.rata.Install;
import io.github.markuskimius.rata.RataException;
import io.github.markuskimius.rata.Remote;
import io.github.markuskimius.rata.Report;
import io.github.markuskimius.rata.ReportEntry;
import io.github.markuskimius.rata.Service;
import io.github.markuskimius.rata.ServiceState;
// [/doc]

public final class Services {
    private Services() {}

    // [doc: list]
    /** The services in service.toml: the ones rata runs, then remote ones. */
    static void listServices(Install inst) {
        System.out.println("install " + inst.root());
        for (Service svc : inst.services()) {
            String notes = svc.port().isPresent() ? " [port " + svc.port().getAsInt() + "]" : "";
            if (svc.explicitStart()) {
                notes += " [started only by name]";
            }
            System.out.printf("  %-14s %s%s%n", svc.name(), svc.description().orElse(""), notes);
        }
        for (Remote remote : inst.remotes()) {
            System.out.printf("  %-14s [remote, %s:%d]%n", remote.name(), remote.host(), remote.port());
        }
    }
    // [/doc]

    // [doc: status]
    /** Whether each service is running: from the processes, as `rata status`. */
    static int status(Install inst) {
        for (ServiceState st : inst.status()) { // every service; or inst.status("WEB", "WORKER")
            if (st.running()) {
                long up = st.uptime().orElseThrow().toSeconds();
                System.out.printf("%-14s running  pid %d, up %ds%n", st.name(), st.pids().get(0), up);
            } else {
                System.out.printf("%-14s %s%n", st.name(), st.state()); // stopped, held, or crashed
            }
        }
        return 0;
    }
    // [/doc]

    // [doc: act]
    /** Start, stop, or restart one service, as `rata start NAME` does. */
    static int act(Install inst, String action, String name) {
        Report report;
        try {
            report = switch (action) {
                case "start" -> inst.start(name);
                case "stop" -> inst.stop(name); // no timeout: its stop_timeout
                default -> inst.restart(name);
            };
        } catch (RataException e) {
            System.err.println(name + ": " + e.getMessage()); // nothing was done: an unknown name, or the lock is busy
            return 1;
        }
        for (ReportEntry entry : report) {
            System.out.println(entry.action() + " " + entry.name() + ": " + entry.message());
        }
        return report.ok() ? 0 : 1;
    }
    // [/doc]

    // [doc: main]
    public static void main(String[] args) {
        int code;
        try (Install inst = Install.open()) { // the install in $RATA
            if (args.length == 2) {
                code = act(inst, args[0], args[1]);
            } else {
                listServices(inst);
                code = status(inst);
            }
        } catch (RataException e) {
            System.err.println(e.getMessage()); // the message ends with e.code()
            code = 1;
        }
        System.exit(code);
    }
    // [/doc]
}
