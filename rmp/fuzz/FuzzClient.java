// Fuzz the Java client against a hostile server.
//
//   rmp-fuzz hostile --port P --seconds N &     (examples/rmp-fuzz.rs)
//   (cd dev/java/native && cargo build)          (rata-dev's JNI library)
//   javac -d /tmp/fz $(find dev/java/src/main -name '*.java' ! -name module-info.java) rmp/fuzz/FuzzClient.java
//   java -Drata.dev.native=dev/java/native/target/debug/librata_dev_java.so -cp /tmp/fz FuzzClient P N
//
// Every attempt must end with a reply or an RmpException: any other
// exception, or an attempt that doesn't end within 15 s, is a finding
// (exit status 1).

import io.github.markuskimius.rata.rmp.Client;
import io.github.markuskimius.rata.rmp.ClientOptions;
import io.github.markuskimius.rata.rmp.RmpException;
import java.io.PrintWriter;
import java.io.StringWriter;
import java.time.Duration;
import java.util.List;
import java.util.Map;
import java.util.TreeMap;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.concurrent.Future;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.TimeoutException;

public final class FuzzClient {
    static final String SECRET = "rmp1_AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8";

    public static void main(String[] args) throws Exception {
        int port = Integer.parseInt(args[0]);
        long end = System.currentTimeMillis() + (long) (Double.parseDouble(args[1]) * 1000);
        Map<String, Integer> outcomes = new TreeMap<>();
        int found = 0;
        int n = 0;
        ExecutorService pool = Executors.newCachedThreadPool(r -> {
            Thread t = new Thread(r);
            t.setDaemon(true);
            return t;
        });
        while (System.currentTimeMillis() < end) {
            final int k = ++n;
            Future<String> f = pool.submit(() -> {
                ClientOptions o = new ClientOptions("127.0.0.1", port)
                        .connectTimeout(Duration.ofSeconds(2)).requestTimeout(Duration.ofSeconds(2));
                if (k % 3 == 0) o.secret(SECRET);
                try (Client c = Client.connect(o)) {
                    if (k % 4 == 0) return "reply " + c.requestAsync("echo", k, List.of()).get(5, TimeUnit.SECONDS).status();
                    return "reply " + c.request("echo", k).status();
                } catch (RmpException e) {
                    return e.code();
                } catch (java.util.concurrent.ExecutionException e) {
                    if (e.getCause() instanceof RmpException) return ((RmpException) e.getCause()).code();
                    throw e;
                }
            });
            String r;
            try {
                r = f.get(15, TimeUnit.SECONDS);
            } catch (TimeoutException e) {
                found++;
                System.err.println("FOUND java client: attempt " + k + " didn't end in 15 s");
                f.cancel(true);
                continue;
            } catch (java.util.concurrent.ExecutionException e) {
                found++;
                StringWriter w = new StringWriter();
                e.getCause().printStackTrace(new PrintWriter(w));
                System.err.println("FOUND java client, attempt " + k + ":\n" + w);
                continue;
            }
            outcomes.merge(r, 1, Integer::sum);
        }
        System.out.println("java client: " + n + " attempts, " + found + " finding(s); outcomes: " + outcomes);
        System.exit(found == 0 ? 0 : 1);
    }
}
