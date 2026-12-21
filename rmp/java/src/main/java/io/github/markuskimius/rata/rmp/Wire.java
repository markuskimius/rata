package io.github.markuskimius.rata.rmp;

import java.io.ByteArrayOutputStream;
import java.io.EOFException;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.nio.charset.StandardCharsets;
import java.security.GeneralSecurityException;
import java.security.MessageDigest;
import java.security.SecureRandom;
import java.util.ArrayList;
import java.util.Base64;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import javax.crypto.Mac;
import javax.crypto.spec.SecretKeySpec;

/** WebSocket framing (RFC 6455, as RMP uses it: one complete message per
 * text frame; no fragments, no extensions), the upgrade, RMP messages, and
 * secrets. */
final class Wire {
    private Wire() {}

    static final String SUBPROTOCOL = "rmp.1+json";
    static final int OP_TEXT = 0x1, OP_BINARY = 0x2, OP_CLOSE = 0x8, OP_PING = 0x9, OP_PONG = 0xA;
    static final int CLOSE_NORMAL = 1000, CLOSE_GOING_AWAY = 1001, CLOSE_PROTOCOL = 1002, CLOSE_UNSUPPORTED = 1003,
            CLOSE_INVALID_DATA = 1007, CLOSE_POLICY = 1008, CLOSE_TOO_BIG = 1009, CLOSE_AUTH_FAILED = 4001,
            CLOSE_HANDSHAKE_TIMEOUT = 4002;
    static final int MAX_HEAD = 16 * 1024;
    private static final String GUID = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11";
    static final SecureRandom RANDOM = new SecureRandom();

    /** A frame RMP refuses; {@code close} is the close code to send. */
    static final class FrameException extends IOException {
        private static final long serialVersionUID = 1L;
        final int close;
        final long size;

        FrameException(int close, String message, long size) {
            super(message);
            this.close = close;
            this.size = size;
        }
    }

    static final class Frame {
        final int op;
        final byte[] payload;

        Frame(int op, byte[] payload) {
            this.op = op;
            this.payload = payload;
        }

        String text() {
            return new String(payload, StandardCharsets.UTF_8);
        }
    }

    static String b64url(byte[] b) {
        return Base64.getUrlEncoder().withoutPadding().encodeToString(b);
    }

    static String acceptKey(String key) {
        try {
            MessageDigest sha1 = MessageDigest.getInstance("SHA-1");
            return Base64.getEncoder().encodeToString(sha1.digest((key.trim() + GUID).getBytes(StandardCharsets.US_ASCII)));
        } catch (GeneralSecurityException e) {
            throw new IllegalStateException(e);
        }
    }

    // ------------------------------------------------------------ upgrade

    /** Read an HTTP head (through the blank line), byte by byte so nothing
     * after it is consumed. */
    static String readHead(InputStream in) throws IOException {
        ByteArrayOutputStream b = new ByteArrayOutputStream();
        int state = 0;
        while (state < 4) {
            int c = in.read();
            if (c < 0) throw new EOFException("the connection closed during the upgrade");
            b.write(c);
            if (b.size() > MAX_HEAD) throw new IOException("the upgrade head is too long");
            state = (c == '\r' && (state == 0 || state == 2)) || (c == '\n' && (state == 1 || state == 3)) ? state + 1 : (c == '\r' ? 1 : 0);
        }
        return b.toString(StandardCharsets.ISO_8859_1);
    }

    static Map<String, String> headers(String head) {
        Map<String, String> h = new LinkedHashMap<>();
        String[] lines = head.split("\r\n");
        for (int i = 1; i < lines.length; i++) {
            int c = lines[i].indexOf(':');
            if (c > 0) h.put(lines[i].substring(0, c).trim().toLowerCase(Locale.ROOT), lines[i].substring(c + 1).trim());
        }
        return h;
    }

    static boolean hasToken(String value, String token) {
        if (value == null) return false;
        for (String t : value.split(",")) if (t.trim().equalsIgnoreCase(token)) return true;
        return false;
    }

    /** The response to a client's upgrade request, and whether it accepts. */
    static Object[] accept(String head) {
        if (!head.startsWith("GET ")) return bad("405 Method Not Allowed", "RMP needs a WebSocket upgrade (GET)");
        Map<String, String> h = headers(head);
        if (!hasToken(h.get("upgrade"), "websocket") || !hasToken(h.get("connection"), "upgrade")) return bad("426 Upgrade Required", "RMP is a WebSocket protocol");
        if (!"13".equals(h.get("sec-websocket-version"))) return bad("426 Upgrade Required", "WebSocket version 13 is required");
        String key = h.get("sec-websocket-key");
        if (key == null || key.isEmpty()) return bad("400 Bad Request", "no Sec-WebSocket-Key");
        if (!hasToken(h.get("sec-websocket-protocol"), SUBPROTOCOL)) return bad("400 Bad Request", "the client must offer subprotocol rmp.1+json");
        String r = "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: " + acceptKey(key)
                + "\r\nSec-WebSocket-Protocol: " + SUBPROTOCOL + "\r\n\r\n";
        return new Object[] {true, r.getBytes(StandardCharsets.US_ASCII)};
    }

    private static Object[] bad(String status, String why) {
        byte[] body = why.getBytes(StandardCharsets.UTF_8);
        String r = "HTTP/1.1 " + status + "\r\nContent-Type: text/plain\r\nContent-Length: " + body.length + "\r\nConnection: close\r\n\r\n" + why;
        return new Object[] {false, r.getBytes(StandardCharsets.UTF_8)};
    }

    static byte[] request(String host, String key) {
        return ("GET / HTTP/1.1\r\nHost: " + host + "\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: " + key
                + "\r\nSec-WebSocket-Version: 13\r\nSec-WebSocket-Protocol: " + SUBPROTOCOL + "\r\n\r\n").getBytes(StandardCharsets.US_ASCII);
    }

    /** null if the server accepted the upgrade, else why not. */
    static String checkResponse(String head, String key) {
        String status = head.split("\r\n", 2)[0];
        if (!status.startsWith("HTTP/1.1 101")) return status;
        Map<String, String> h = headers(head);
        if (!acceptKey(key).equals(h.get("sec-websocket-accept"))) return "the server's Sec-WebSocket-Accept is wrong";
        if (!SUBPROTOCOL.equals(h.get("sec-websocket-protocol"))) return "the server didn't confirm subprotocol rmp.1+json";
        return null;
    }

    // ------------------------------------------------------------ frames

    /** A frame. Clients mask; servers don't. */
    static byte[] encode(int op, byte[] payload, boolean mask) {
        int n = payload.length;
        int head = n < 126 ? 2 : n <= 0xFFFF ? 4 : 10;
        byte[] out = new byte[head + (mask ? 4 : 0) + n];
        out[0] = (byte) (0x80 | op);
        int m = mask ? 0x80 : 0;
        if (n < 126) {
            out[1] = (byte) (m | n);
        } else if (n <= 0xFFFF) {
            out[1] = (byte) (m | 126);
            out[2] = (byte) (n >>> 8);
            out[3] = (byte) n;
        } else {
            out[1] = (byte) (m | 127);
            for (int i = 0; i < 8; i++) out[2 + i] = (byte) ((long) n >>> (56 - 8 * i));
        }
        if (!mask) {
            System.arraycopy(payload, 0, out, head, n);
        } else {
            byte[] key = new byte[4];
            RANDOM.nextBytes(key);
            System.arraycopy(key, 0, out, head, 4);
            for (int i = 0; i < n; i++) out[head + 4 + i] = (byte) (payload[i] ^ key[i & 3]);
        }
        return out;
    }

    static byte[] text(String s, boolean mask) {
        return encode(OP_TEXT, s.getBytes(StandardCharsets.UTF_8), mask);
    }

    private static void readFully(InputStream in, byte[] b, int len) throws IOException {
        readFully(in, b, 0, len);
    }

    private static void readFully(InputStream in, byte[] b, int off, int len) throws IOException {
        len += off;
        while (off < len) {
            int r = in.read(b, off, len - off);
            if (r < 0) throw new EOFException("the connection closed");
            off += r;
        }
    }

    /** Read one frame. EOFException if the connection closes before one. */
    static Frame read(InputStream in, boolean masked, long maxSize) throws IOException {
        return read(in, masked, maxSize, null);
    }

    /** Read one frame; a read timeout on {@code sock} applies only while
     * waiting for the frame to start (a stall inside one ends the
     * connection, since its bytes so far would be lost). */
    static Frame read(InputStream in, boolean masked, long maxSize, java.net.Socket sock) throws IOException {
        byte[] h = new byte[2];
        int first = in.read();
        if (first < 0) throw new EOFException("the connection closed");
        h[0] = (byte) first;
        if (sock == null) return frame(in, h, masked, maxSize);
        int was = sock.getSoTimeout();
        sock.setSoTimeout(INSIDE_FRAME_TIMEOUT_MS);
        try {
            return frame(in, h, masked, maxSize);
        } catch (java.net.SocketTimeoutException e) {
            throw new IOException("the peer stalled inside a frame", e);
        } finally {
            sock.setSoTimeout(was);
        }
    }

    static final int INSIDE_FRAME_TIMEOUT_MS = 60_000;

    private static Frame frame(InputStream in, byte[] h, boolean masked, long maxSize) throws IOException {
        readFully(in, h, 1, 1);
        int b0 = h[0] & 0xFF, b1 = h[1] & 0xFF;
        boolean fin = (b0 & 0x80) != 0;
        int op = b0 & 0x0F;
        if ((b0 & 0x70) != 0) throw new FrameException(CLOSE_PROTOCOL, "reserved bits set (extensions aren't used)", 0);
        if (op == 0 || ((op == OP_TEXT || op == OP_BINARY) && !fin)) throw new FrameException(CLOSE_PROTOCOL, "fragmented message", 0);
        if (op != OP_TEXT && op != OP_BINARY && op != OP_CLOSE && op != OP_PING && op != OP_PONG) throw new FrameException(CLOSE_PROTOCOL, "unknown opcode", 0);
        boolean control = (op & 0x08) != 0;
        if (control && !fin) throw new FrameException(CLOSE_PROTOCOL, "fragmented control frame", 0);
        if (((b1 & 0x80) != 0) != masked) throw new FrameException(CLOSE_PROTOCOL, masked ? "client frame not masked" : "server frame masked", 0);
        long n = b1 & 0x7F;
        if (n == 126) {
            byte[] e = new byte[2];
            readFully(in, e, 2);
            n = ((e[0] & 0xFF) << 8) | (e[1] & 0xFF);
        } else if (n == 127) {
            byte[] e = new byte[8];
            readFully(in, e, 8);
            n = 0;
            for (byte x : e) n = (n << 8) | (x & 0xFF);
            if (n < 0) throw new FrameException(CLOSE_TOO_BIG, "message too large", Long.MAX_VALUE);
        }
        if (control && n > 125) throw new FrameException(CLOSE_PROTOCOL, "control frame too long", n);
        if (n > maxSize) throw new FrameException(CLOSE_TOO_BIG, "message of " + n + " bytes exceeds " + maxSize, n);
        byte[] key = null;
        if (masked) {
            key = new byte[4];
            readFully(in, key, 4);
        }
        byte[] p = new byte[(int) n];
        readFully(in, p, p.length);
        if (key != null) for (int i = 0; i < p.length; i++) p[i] ^= key[i & 3];
        return new Frame(op, p);
    }

    static byte[] closePayload(int code, String reason) {
        byte[] r = reason.getBytes(StandardCharsets.UTF_8);
        int len = Math.min(r.length, 123);
        while (len > 0 && len < r.length && (r[len] & 0xC0) == 0x80) len--; // whole characters only
        byte[] out = new byte[2 + len];
        out[0] = (byte) (code >>> 8);
        out[1] = (byte) code;
        System.arraycopy(r, 0, out, 2, len);
        return out;
    }

    static int closeCode(byte[] p) {
        return p.length >= 2 ? ((p[0] & 0xFF) << 8) | (p[1] & 0xFF) : 0;
    }

    static void write(OutputStream out, byte[] data) throws IOException {
        out.write(data);
        out.flush();
    }

    // ------------------------------------------------------------ messages

    static String request(String topic, String id, List<String> ignore, String contentJson) {
        StringBuilder sb = new StringBuilder("{\"type\":\"request\",\"topic\":");
        Json.string(sb, topic);
        if (id != null) Json.string(sb.append(",\"id\":"), id);
        if (ignore != null && !ignore.isEmpty()) Json.write(sb.append(",\"ignore\":"), ignore);
        if (contentJson != null) sb.append(",\"content\":").append(contentJson);
        return sb.append('}').toString();
    }

    private static StringBuilder replyHead(String topic, String id) {
        StringBuilder sb = new StringBuilder("{\"type\":\"reply\"");
        if (topic != null) Json.string(sb.append(",\"topic\":"), topic);
        if (id != null) Json.string(sb.append(",\"id\":"), id);
        return sb;
    }

    static String replyOk(String topic, String id, String contentJson) {
        StringBuilder sb = replyHead(topic, id).append(",\"status\":\"ok\"");
        if (contentJson != null) sb.append(",\"content\":").append(contentJson);
        return sb.append('}').toString();
    }

    static String replyIssues(String topic, String id, List<Issue> issues) {
        Reply r = Reply.issues(issues);
        List<Object> list = new ArrayList<>();
        for (Issue i : r.error()) list.add(i.toJson());
        StringBuilder sb = replyHead(topic, id).append(",\"status\":\"").append(r.status()).append("\",\"error\":");
        Json.write(sb, list);
        return sb.append('}').toString();
    }

    static String abort(String code, String message) {
        Map<String, Object> a = new LinkedHashMap<>();
        a.put("code", code);
        a.put("message", message);
        Map<String, Object> m = new LinkedHashMap<>();
        m.put("type", "abort");
        m.put("abort", List.of(a));
        return Json.write(m);
    }

    static String challenge(String nonce) {
        return "{\"type\":\"challenge\",\"nonce\":" + Json.write(nonce) + "}";
    }

    static String response(String proof) {
        return "{\"type\":\"response\",\"proof\":" + Json.write(proof) + "}";
    }

    static boolean validTopic(String s) {
        return s != null && !s.isEmpty() && s.length() <= 128 && s.matches("[A-Za-z0-9_]+");
    }

    // ------------------------------------------------------------ secrets

    static String nonce() {
        byte[] b = new byte[16];
        RANDOM.nextBytes(b);
        return b64url(b);
    }

    static String newSecret() {
        byte[] b = new byte[32];
        RANDOM.nextBytes(b);
        return "rmp1_" + b64url(b);
    }

    static String proof(String secret, String nonce) {
        try {
            Mac mac = Mac.getInstance("HmacSHA256");
            mac.init(new SecretKeySpec(secret.getBytes(StandardCharsets.UTF_8), "HmacSHA256"));
            return b64url(mac.doFinal(nonce.getBytes(StandardCharsets.UTF_8)));
        } catch (GeneralSecurityException e) {
            throw new IllegalStateException(e);
        }
    }

    static boolean validSecret(String s) {
        return s.matches("rmp1_[A-Za-z0-9_-]{43}");
    }

    /** The secrets in a .secret file's text: one per line; # comments ignored. */
    static List<String> parseSecrets(String name, String text) {
        List<String> out = new ArrayList<>();
        String[] lines = text.split("\r?\n", -1);
        for (int i = 0; i < lines.length; i++) {
            String l = lines[i].trim();
            if (l.isEmpty() || l.startsWith("#")) continue;
            if (!validSecret(l)) throw new RmpException("invalid_argument", name + ":" + (i + 1) + ": not an RMP secret");
            out.add(l);
        }
        if (out.isEmpty()) throw new RmpException("invalid_argument", name + ": no secret in the file");
        return out;
    }

    /** The name of the secret ({name, text} pairs) whose proof matches, or null. */
    static String verify(List<String[]> secrets, String nonce, String given) {
        byte[] g = given.getBytes(StandardCharsets.UTF_8);
        String found = null;
        for (String[] s : secrets) {
            if (MessageDigest.isEqual(proof(s[1], nonce).getBytes(StandardCharsets.UTF_8), g) && found == null) found = s[0];
        }
        return found;
    }
}
