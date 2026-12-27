/**
 * rata-dev for Java: a rata install and its services, the monitor and jobs
 * ({@link io.github.markuskimius.rata.Install}), the rata datetime format
 * ({@link io.github.markuskimius.rata.RataTime}), REX
 * ({@link io.github.markuskimius.rata.rex.Env}), and RMP
 * ({@link io.github.markuskimius.rata.rmp.Client},
 * {@link io.github.markuskimius.rata.rmp.Server}), on rata's own code: a
 * native library, which the jar carries for Linux (glibc and musl), macOS,
 * and Windows, on x86-64 and ARM64.
 *
 * <p>It needs only {@code java.base}. The package
 * {@code io.github.markuskimius.rata.internal} (the native functions and
 * their loader) is not exported.
 */
module io.github.markuskimius.rata {
    exports io.github.markuskimius.rata;
    exports io.github.markuskimius.rata.rex;
    exports io.github.markuskimius.rata.rmp;
}
