package io.github.markuskimius.rata;

import io.github.markuskimius.rata.internal.NativeLoader;

/** Print this JVM's Rust target, where the jar keeps its native library
 * (test.sh uses it). */
public final class Target {
    private Target() {}

    public static void main(String[] args) {
        String t = NativeLoader.target();
        if (t == null) {
            System.err.println("no native library target for " + System.getProperty("os.name") + " " + System.getProperty("os.arch"));
            System.exit(1);
        }
        System.out.println(t);
    }
}
