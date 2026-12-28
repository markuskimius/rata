// The program of docs/develop/java/monitor-and-jobs.md: show the health of
// the rata install in $RATA, as the monitor judges it, and its jobs; or run
// a job and wait for it, or stop one.
//
//     java -cp rata-dev.jar:. Jobs                 the system's level, and the jobs'
//     java -cp rata-dev.jar:. Jobs run NAME        run a job, wait, and exit with its exit code
//     java -cp rata-dev.jar:. Jobs stop NAME       stop a job's run
//
// Exit code: as said, or 1 if something failed.

// [doc: imports]
import io.github.markuskimius.rata.Install;
import io.github.markuskimius.rata.RataException;
import io.github.markuskimius.rata.RataTime;
import java.time.Duration;
import java.time.Instant;
import java.util.Map;
// [/doc]

public final class Jobs {
    private Jobs() {}

    // [doc: monitor]
    /** The system's level, and the summary from the monitor's document. */
    static void monitor(Install inst) {
        String level = inst.monLevel();
        Map<String, Object> doc = inst.monDocument(); // what `rata mon --json` prints
        System.out.println("system: " + level + "  " + doc.get("summary"));

        // The newest sample's time, a rata datetime (absent if there is none).
        if (doc.get("time") instanceof String time) {
            RataTime sampled = RataTime.parse(time);
            long ago = Duration.between(sampled.instant(), Instant.now()).toSeconds();
            System.out.println("sampled: " + time + " (" + ago + "s ago)");
        }
    }
    // [/doc]

    // [doc: jobs]
    /** The jobs' level and summary, from `rata job --json`'s document. */
    static void jobs(Install inst) {
        Map<String, Object> doc = inst.jobDocument();
        System.out.println("jobs: " + doc.get("level") + "  " + doc.get("summary"));
    }
    // [/doc]

    // [doc: run]
    /** Run a job, as `rata job start --wait` does, and exit with its exit code. */
    static int run(Install inst, String name) {
        long exitCode;
        try {
            exitCode = inst.jobStart(name, true).getAsLong(); // wait: its exit code
        } catch (RataException e) {
            System.err.println(e.getMessage());
            return 1;
        }
        System.out.println(name + " exited " + exitCode);
        return (int) (exitCode & 0xff);
    }
    // [/doc]

    // [doc: stop]
    /** Stop a job's run, if one is going. */
    static int stop(Install inst, String name) {
        boolean stopped;
        try {
            stopped = inst.jobStop(name);
        } catch (RataException e) {
            System.err.println(e.getMessage());
            return 1;
        }
        System.out.println(name + ": " + (stopped ? "stopped" : "not running"));
        return 0;
    }
    // [/doc]

    public static void main(String[] args) {
        int code = 0;
        try (Install inst = Install.open()) {
            if (args.length == 2 && args[0].equals("run")) {
                code = run(inst, args[1]);
            } else if (args.length == 2 && args[0].equals("stop")) {
                code = stop(inst, args[1]);
            } else {
                monitor(inst);
                jobs(inst);
            }
        } catch (RataException e) {
            System.err.println(e.getMessage());
            code = 1;
        }
        System.exit(code);
    }
}
