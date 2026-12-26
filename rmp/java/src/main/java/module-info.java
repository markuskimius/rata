/**
 * RMP, the rata messaging protocol: a {@link io.github.markuskimius.rata.rmp.Client}
 * and a {@link io.github.markuskimius.rata.rmp.Server}, with no dependencies.
 *
 * <p>Everything is in {@code java.base}. A runtime made by {@code jlink}
 * for Java 17 to 21 also needs {@code jdk.crypto.ec} for TLS with a rata
 * install's certificates (elliptic-curve keys); from Java 22 that is part
 * of {@code java.base}.
 */
module io.github.markuskimius.rata.rmp {
    exports io.github.markuskimius.rata.rmp;
}
