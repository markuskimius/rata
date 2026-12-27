package io.github.markuskimius.rata;

import io.github.markuskimius.rata.internal.Native;
import io.github.markuskimius.rata.internal.NativeLoader;

/** About this library: rata-dev for Java. */
public final class Rata {
    // scripts/set-version.sh sets this line; a test checks it matches pom.xml.
    private static final String VERSION_TEXT = "0.11.0";

    /** This library's version, such as {@code 1.2.3}. It is not a
     * compile-time constant, so a program reports the version it runs
     * with, not the one it was compiled against. The jar's manifest has it
     * too, as {@code Implementation-Version}. */
    public static final String VERSION = String.valueOf(VERSION_TEXT);

    private Rata() {}

    /** The version of the native library loaded, which must be
     * {@link #VERSION}; calling this loads it, so a program can check at
     * start that its platform is supported (it throws
     * {@link UnsatisfiedLinkError} if not). */
    public static String nativeVersion() {
        return Native.version();
    }

    /** Where the native library was loaded from: the jar's resource for
     * this platform (such as
     * {@code /io/github/markuskimius/rata/native/x86_64-unknown-linux-gnu/librata_dev_java.so}),
     * or the file {@code -Drata.dev.native} or {@code RATA_DEV_NATIVE}
     * named. Calling this loads it. */
    public static String nativeLibrary() {
        Native.init();
        return NativeLoader.loaded();
    }
}
