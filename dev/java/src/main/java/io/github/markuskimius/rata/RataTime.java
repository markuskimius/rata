package io.github.markuskimius.rata;

import io.github.markuskimius.rata.internal.Native;
import java.time.Instant;
import java.time.OffsetDateTime;
import java.time.ZoneOffset;
import java.util.Objects;

/**
 * A time in the rata datetime format, which rata uses for every timestamp it
 * writes: {@code 2026-11-26 14:30:00.000000000 -0400s}, local time with
 * nanoseconds, the UTC offset, and {@code s} when daylight saving time is in
 * effect (a space when it isn't). Immutable.
 *
 * <pre>{@code
 * RataTime t = RataTime.parse(text);
 * Duration ago = Duration.between(t.instant(), Instant.now());
 * String now = RataTime.now().toString();      // as rata writes it
 * }</pre>
 */
public final class RataTime {
    private final Instant instant;
    private final ZoneOffset offset;
    private final boolean dst;
    private final String text;

    private RataTime(Instant instant, ZoneOffset offset, boolean dst, String text) {
        this.instant = instant;
        this.offset = offset;
        this.dst = dst;
        this.text = text;
    }

    /** The time now, in this system's time zone, to the nanosecond where
     * the system's clock has them. */
    public static RataTime now() {
        return parse(Native.datetimeNow());
    }

    /** The instant, in this system's time zone. */
    public static RataTime of(Instant instant) {
        return parse(format(instant));
    }

    /** The instant's text in the rata datetime format, in this system's time
     * zone. */
    public static String format(Instant instant) {
        return Native.datetimeFormat(instant.getEpochSecond(), instant.getNano());
    }

    /** Read a rata datetime. Throws {@link RataException}
     * {@code invalid_datetime} for text that isn't one. */
    public static RataTime parse(String text) {
        long[] p = Native.datetimeParse(Objects.requireNonNull(text, "text"));
        return new RataTime(Instant.ofEpochSecond(p[0], p[1]), ZoneOffset.ofTotalSeconds((int) p[2]), p[3] != 0, text);
    }

    /** The instant, with every nanosecond. */
    public Instant instant() {
        return instant;
    }

    /** The UTC offset it was written with. */
    public ZoneOffset offset() {
        return offset;
    }

    /** Whether daylight saving time was in effect. */
    public boolean dst() {
        return dst;
    }

    /** The nanoseconds within the second. */
    public int nanosecond() {
        return instant.getNano();
    }

    /** The local time it shows, with its offset. */
    public OffsetDateTime toOffsetDateTime() {
        return OffsetDateTime.ofInstant(instant, offset);
    }

    /** The text, in the rata datetime format. */
    @Override
    public String toString() {
        return text;
    }

    @Override
    public boolean equals(Object o) {
        return o instanceof RataTime t && instant.equals(t.instant) && offset.equals(t.offset) && dst == t.dst;
    }

    @Override
    public int hashCode() {
        return Objects.hash(instant, offset, dst);
    }
}
