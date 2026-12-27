package io.github.markuskimius.rata.rmp;

import io.github.markuskimius.rata.internal.Native;
import java.util.function.UnaryOperator;

/**
 * Makes request ids: a 4-character prefix, a counter of 8 or more digits
 * (one per process, from 1, which every client's generated ids share), and a
 * partition letter. Nothing should read meaning from a prefix.
 */
public final class IdGen {
    private final UnaryOperator<String> prefix;
    private final char partition;

    public IdGen(UnaryOperator<String> prefix, char partition) {
        if (partition < 'A' || partition > 'Z') throw new IllegalArgumentException("partition must be A to Z");
        this.prefix = prefix;
        this.partition = partition;
    }

    /** The default: the placeholder prefix for this process's user, and
     * {@code $RMP_PARTITION} or A. */
    public IdGen() {
        this(topic -> Native.rmpDefaultIdPrefix(null, topic), envPartition());
    }

    /** The next id. Throws {@link RmpException} {@code invalid_argument} if
     * the prefix isn't 4 ASCII letters or digits. */
    public String next(String topic) {
        return Native.rmpNextId(prefix.apply(topic), String.valueOf(partition));
    }

    /** The placeholder default prefix: two characters from the user account
     * (the part after a backslash) and two from the topic. */
    public static UnaryOperator<String> defaultPrefix(String user) {
        return topic -> Native.rmpDefaultIdPrefix(user, topic);
    }

    /** {@code $RMP_PARTITION} if it is one letter A to Z, else A. */
    public static char envPartition() {
        return Native.rmpEnvPartition().charAt(0);
    }

    /** {prefix, counter, partition} of an id this way, or null. */
    public static String[] split(String id) {
        if (id == null || !id.matches("[A-Za-z0-9]{4}[0-9]{8,}[A-Z]")) return null;
        return new String[] {id.substring(0, 4), id.substring(4, id.length() - 1), id.substring(id.length() - 1)};
    }
}
