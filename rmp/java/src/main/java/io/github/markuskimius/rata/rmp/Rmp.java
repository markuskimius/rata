package io.github.markuskimius.rata.rmp;

/** About this library. */
public final class Rmp {
    // rmp/set-version.sh sets this line; a test checks it matches pom.xml.
    private static final String VERSION_TEXT = "0.0.6";

    /** This library's version, such as {@code 1.2.3}. It is not a
     * compile-time constant, so a program reports the version it runs
     * with, not the one it was compiled against. The jar's manifest has it
     * too, as {@code Implementation-Version}. */
    public static final String VERSION = String.valueOf(VERSION_TEXT);

    private Rmp() {}
}
