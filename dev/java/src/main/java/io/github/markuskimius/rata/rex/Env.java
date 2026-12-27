package io.github.markuskimius.rata.rex;

import io.github.markuskimius.rata.Json;
import io.github.markuskimius.rata.RataException;
import io.github.markuskimius.rata.internal.Handle;
import io.github.markuskimius.rata.internal.Native;
import java.nio.file.Path;
import java.nio.file.Paths;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Optional;

/**
 * A REX environment: the built-in functions, and the names a program gives
 * it. REX is the expression language of rata's config templates; an
 * environment evaluates an expression, or renders a TOML template, with the
 * same code as {@code rata install}.
 *
 * <pre>{@code
 * try (Env env = new Env()) {
 *     env.set("region", "eu");
 *     Object v = env.eval("upper(region)");    // "EU"
 * }
 * }</pre>
 *
 * <p>Values cross as JSON ({@link Json}): {@code null} is {@link Json#NULL},
 * then {@code Boolean}, numbers ({@code Long}, {@code BigInteger}, or
 * {@code BigDecimal}), {@code String}, {@code List}, and {@code Map} (in
 * order). Calls run on the calling thread; threads may share an environment
 * (one call at a time runs). A failure is a {@link RataException} with the
 * REX code ({@code rex.type.operand}, …) and where it is: {@code source()},
 * {@code line()}, {@code column()}. {@link #close} releases the native state
 * (so does the garbage collector, once the environment is unreachable).
 */
public final class Env implements AutoCloseable {
    /** The limits {@link #limit(String, long)} takes. */
    public static final List<String> LIMIT_NAMES = List.of("depth", "nesting", "steps", "stringBytes", "entries", "regexBytes",
            "includeDepth");

    private final Handle handle;

    /** A new environment: the built-in functions, the system functions on,
     * file access off. */
    public Env() {
        this.handle = new Handle(Native.rexNew(), this, null);
    }

    private long id() {
        if (handle.isClosed()) throw new RataException("closed", "the REX environment was closed");
        return handle.id();
    }

    /** Give {@code name} a value: anything {@link Json#write} takes. A value
     * it can't write is the error {@code rex.value.json}. */
    public Env set(String name, Object value) {
        String json;
        try {
            json = Json.write(value);
        } catch (IllegalArgumentException e) {
            throw new RataException("rex.value.json", "the value of '" + name + "' can't be JSON: " + e.getMessage());
        }
        return setJson(name, json);
    }

    /** Give {@code name} the value of a JSON text. */
    public Env setJson(String name, String json) {
        Native.rexSetJson(id(), name, json);
        return this;
    }

    /** Evaluate a program and keep the names it defines at its top level
     * (its {@code const}s) for later programs; errors name it {@code defs}. */
    public Env define(String text) {
        return define(text, "defs");
    }

    /** {@link #define(String)}, naming the text {@code source} in errors. */
    public Env define(String text, String source) {
        Native.rexDefine(id(), text, source);
        return this;
    }

    /** Evaluate a program: its value (see the class's description); errors
     * name it {@code expr}. A function, which JSON can't hold, is the error
     * {@code rex.value.json}. */
    public Object eval(String text) {
        return eval(text, "expr");
    }

    /** {@link #eval(String)}, naming the text {@code source} in errors. */
    public Object eval(String text, String source) {
        return Json.parse(evalJson(text, source));
    }

    /** Evaluate a program: its value as compact JSON text. */
    public String evalJson(String text) {
        return evalJson(text, "expr");
    }

    /** {@link #evalJson(String)}, naming the text {@code source} in errors. */
    public String evalJson(String text, String source) {
        return Native.rexEvalJson(id(), text, source);
    }

    /** Render a TOML template, with its {@code {{ }}} substitutions and
     * {@code {% %}} blocks; errors name it {@code template}. */
    public String render(String text) {
        return render(text, "template");
    }

    /** {@link #render(String)}, naming the text {@code source} in errors. */
    public String render(String text, String source) {
        return Native.rexRender(id(), text, source);
    }

    /** Turn file access on, from {@code root} (an absolute folder, from
     * which relative paths start), or off with null. Without it,
     * {@code glob()} and a template's {@code include} fail with
     * {@code rex.io.disabled}. A relative folder is
     * {@code invalid_argument}. */
    public Env fileRoot(Path root) {
        Native.rexSetFileRoot(id(), root == null ? null : root.toString());
        return this;
    }

    /** The file root, if file access is on. */
    public Optional<Path> fileRoot() {
        String r = Native.rexFileRoot(id());
        return r == null ? Optional.empty() : Optional.of(Paths.get(r));
    }

    /** Keep (true, the default) or remove the system functions {@code env},
     * {@code os}, {@code arch}, {@code hostname}, and {@code cpus}. */
    public Env systemFunctions(boolean on) {
        Native.rexSetSystemFunctions(id(), on);
        return this;
    }

    /** Whether the system functions are on. */
    public boolean systemFunctions() {
        return Native.rexSystemFunctions(id());
    }

    /** Change a limit ({@link #LIMIT_NAMES}), such as {@code steps}.
     * Reaching one is an ordinary {@code rex.limit.*} error. */
    public Env limit(String name, long value) {
        if (!LIMIT_NAMES.contains(name)) {
            throw new RataException("invalid_argument", "no limit '" + name + "' (one of: " + String.join(", ", LIMIT_NAMES) + ")");
        }
        Native.rexSetLimit(id(), snake(name), value);
        return this;
    }

    /** Every limit, by name. */
    public Map<String, Long> limits() {
        Map<String, Object> m = Json.object(Json.parse(Native.rexLimits(id())));
        Map<String, Long> out = new LinkedHashMap<>();
        for (String n : LIMIT_NAMES) out.put(n, ((Number) m.get(snake(n))).longValue());
        return out;
    }

    private static String snake(String camel) {
        return camel.replaceAll("([A-Z])", "_$1").toLowerCase(java.util.Locale.ROOT);
    }

    /** Release the native state; later calls throw {@code closed}. */
    @Override
    public void close() {
        handle.close();
    }
}
