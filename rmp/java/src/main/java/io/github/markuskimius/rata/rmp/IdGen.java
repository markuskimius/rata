package io.github.markuskimius.rata.rmp;

import java.util.concurrent.atomic.AtomicLong;
import java.util.function.UnaryOperator;

/**
 * Makes request ids: a 4-character prefix, a counter of 8 or more digits
 * (one per process, from 1), and a partition letter. Nothing should read
 * meaning from a prefix.
 */
public final class IdGen {
    private static final AtomicLong COUNTER = new AtomicLong();
    private final UnaryOperator<String> prefix;
    private final char partition;

    public IdGen(UnaryOperator<String> prefix, char partition) {
        if (partition < 'A' || partition > 'Z') throw new IllegalArgumentException("partition must be A to Z");
        this.prefix = prefix;
        this.partition = partition;
    }

    /** The default: the placeholder prefix for this user, and
     * {@code $RMP_PARTITION} or A. */
    public IdGen() {
        this(defaultPrefix(System.getProperty("user.name", "")), envPartition());
    }

    public String next(String topic) {
        return prefix.apply(topic) + String.format("%08d", COUNTER.incrementAndGet()) + partition;
    }

    static String two(String s) {
        StringBuilder sb = new StringBuilder();
        for (int i = 0; i < s.length() && sb.length() < 2; i++) {
            char c = s.charAt(i);
            if ((c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z') || (c >= '0' && c <= '9')) sb.append(Character.toUpperCase(c));
        }
        while (sb.length() < 2) sb.append('X');
        return sb.toString();
    }

    /** The placeholder default prefix: two characters from the user account
     * (the part after a backslash) and two from the topic. */
    public static UnaryOperator<String> defaultPrefix(String user) {
        String u = two(user.substring(user.lastIndexOf('\\') + 1));
        return topic -> u + two(topic);
    }

    /** {@code $RMP_PARTITION} if it is one letter A to Z, else A. */
    public static char envPartition() {
        String p = System.getenv("RMP_PARTITION");
        p = p == null ? "" : p.trim();
        return p.length() == 1 && p.charAt(0) >= 'A' && p.charAt(0) <= 'Z' ? p.charAt(0) : 'A';
    }

    /** {prefix, counter, partition} of an id this way, or null. */
    public static String[] split(String id) {
        if (id == null || !id.matches("[A-Za-z0-9]{4}[0-9]{8,}[A-Z]")) return null;
        return new String[] {id.substring(0, 4), id.substring(4, id.length() - 1), id.substring(id.length() - 1)};
    }
}
