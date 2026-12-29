package io.github.markuskimius.rata.internal;

import io.github.markuskimius.rata.Rata;

/**
 * The native library's functions (dev/java/native, in Rust). Internal: the
 * library's classes call these; programs use those classes.
 *
 * <p>Native objects cross as {@code long} ids (see {@link Handle}); lists,
 * documents, and RMP content as JSON text. Failures are thrown as
 * {@code RataException} or {@code RmpException}.
 */
public final class Native {
    static {
        NativeLoader.load();
        String v = version();
        if (!v.equals(Rata.VERSION)) {
            throw new UnsatisfiedLinkError("rata-dev " + Rata.VERSION + " loaded a native library of version " + v + " ("
                    + NativeLoader.loaded() + "): they must match");
        }
    }

    private Native() {}

    /** Make sure the library is loaded (it is once this class is). */
    public static void init() {
        // The static initializer does the work.
    }

    public static native String version();

    public static native void release(long id);

    /** Throw a test failure: "rata", "rmp", "rex", or "panic". */
    public static native Object selfTest(String what);

    // ---------------------------------------------------------------- install

    public static native long installOpen(String root);

    public static native void installReload(long id);

    public static native String installRoot(long id);

    public static native String installPath(long id, String name);

    public static native String installServices(long id);

    public static native String installService(long id, String name);

    public static native String installRemotes(long id);

    public static native String installRemote(long id, String name);

    public static native String installStatus(long id, String[] names);

    public static native String installStatusDocument(long id, String[] names);

    public static native String installAct(long id, String action, String[] names, boolean all, double timeoutSeconds);

    public static native String installMonDocument(long id, String[] names);

    public static native String installJobDocument(long id, String[] names);

    public static native long installJobStart(long id, String name, boolean wait);

    public static native boolean installJobStop(long id, String name);

    // ---------------------------------------------------------------- the node

    public static native String installNodeState(long id);

    public static native String installNodeDocument(long id);

    /** {state, ack, deadline_ms}. */
    public static native String installNodeWait(long id, long after, String service, double timeoutSeconds);

    /** {@code warnings}: code, message, code, message, … */
    public static native void installNodeAck(long id, String service, long seq, String[] warnings);

    public static native String installReportFailure(long id, String service, String reason);

    public static native String installStartNode(long id, String role, boolean force);

    public static native String installStopNode(long id, boolean failover);

    public static native String installFailover(long id, boolean force, String reason);

    public static native String installPromote(long id, boolean force);

    /** {host, port}, or null. */
    public static native String installServiceOn(long id, String node, String service);

    // ---------------------------------------------------------------- rex

    public static native long rexNew();

    public static native void rexSetJson(long id, String name, String json);

    public static native void rexDefine(long id, String text, String source);

    public static native String rexEvalJson(long id, String text, String source);

    public static native String rexRender(long id, String text, String source);

    public static native void rexSetFileRoot(long id, String root);

    public static native String rexFileRoot(long id);

    public static native void rexSetSystemFunctions(long id, boolean on);

    public static native boolean rexSystemFunctions(long id);

    public static native void rexSetLimit(long id, String name, long value);

    public static native String rexLimits(long id);

    // ---------------------------------------------------------------- datetime

    public static native String datetimeNow();

    public static native String datetimeFormat(long seconds, int nanos);

    /** {seconds, nanos, offset seconds, dst (1 or 0)}. */
    public static native long[] datetimeParse(String text);

    // ---------------------------------------------------------------- rmp

    public static native String rmpNewSecret();

    public static native String rmpProof(String secret, String nonce);

    public static native boolean rmpValidSecret(String secret);

    public static native String[] rmpParseSecrets(String name, String text);

    public static native String rmpNextId(String prefix, String partition);

    public static native String rmpDefaultIdPrefix(String user, String topic);

    public static native String rmpEnvPartition();

    public static native String rmpDefaultServerName();

    public static native String rmpCheckTopic(String name);

    public static native void rmpCheckClientTls(String tls, String ownCaDir);

    public static native void rmpCheckServerTls(String certPem, String keyPem);

    public static native String rmpClientSettings(String root, String name);

    public static native long rmpServerSettings(String root, String name);

    public static native String rmpServerBaseView(long id);

    /** Returns the client's id. */
    public static native long clientConnect(String optionsJson);

    /** {status, topic, id, content, error}. */
    public static native String[] clientRequest(long id, String topic, String contentJson, String[] ignore);

    /** Returns the request's id; its reply comes from {@link #clientNextEvent}. */
    public static native String clientRequestAsync(long id, String topic, String contentJson, String[] ignore);

    /** {"reply", status, topic, id, content, error}, {"failed", code, message}, or null at the end. */
    public static native String[] clientNextEvent(long id);

    public static native void clientSend(long id, String topic, String requestId, String contentJson, String[] ignore);

    public static native String[] clientRecv(long id);

    public static native boolean clientCancel(long id, String requestId);

    public static native boolean clientChallenged(long id);

    public static native void clientClose(long id);

    /** {cluster, node, state, epoch, primary}, or null outside a cluster. */
    public static native String clientNode(long id);

    public static native boolean clientFollows(long id);

    /** Returns the server's id. */
    public static native long serverStart(String optionsJson, long baseId, String[] topics, String[] primaryOnly);

    /** {token, connection, topic, id, content, secret, peer, ignore...}, or null once stopped. */
    public static native String[] serverNext(long id);

    public static native void serverRespond(long id, long token, String contentJson);

    public static native void serverRespondIssues(long id, long token, String issuesJson);

    public static native String[] serverAddrs(long id);

    public static native void serverStop(long id);
}
