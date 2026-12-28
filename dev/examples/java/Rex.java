// The program of docs/develop/java/rex.md: evaluate REX, the rata expression
// language, in a program: an expression, a TOML template, and an error.
//
//     java -cp rata-dev.jar:. Rex              the three, as the chapter shows them
//     java -cp rata-dev.jar:. Rex EXPRESSION   evaluate one expression, print it as JSON
//
// Exit code: 0, or 1 if the expression has an error.

// [doc: imports]
import io.github.markuskimius.rata.RataException;
import io.github.markuskimius.rata.rex.Env;
// [/doc]

public final class Rex {
    private Rex() {}

    // [doc: error]
    /** A REX error: where it is, what is wrong, and its code. */
    static void printError(RataException e) {
        System.out.println(e.getMessage()); // "source:line:column: text (code)"
    }
    // [/doc]

    public static void main(String[] args) {
        // [doc: env]
        Env env = new Env(); // close() lets go of it (as the garbage collector would)
        // A name the program sets, from a Java value, and a definition kept for later.
        env.set("region", "eu");
        env.define("const base = 8080;");
        // [/doc]
        int code;
        try {
            code = run(env, args);
        } finally {
            env.close();
        }
        System.exit(code);
    }

    static int run(Env env, String[] args) {
        if (args.length == 1) {
            try {
                System.out.println(env.evalJson(args[0]));
            } catch (RataException e) {
                printError(e);
                return 1;
            }
            return 0;
        }

        // [doc: eval]
        // One expression; its value comes back as a Java value.
        Object value = env.eval("{\"name\": \"web-\" + region, \"port\": base + 1}");
        System.out.println(value); // {name=web-eu, port=8081}
        // [/doc]

        // [doc: render]
        // A TOML template, as `rata install` renders the config.
        String template = "[[service]]\nname = \"WEB_{{ upper(region) }}\"\nport = {{ base + 1 }}\n";
        System.out.print(env.render(template, "service.toml"));
        // [/doc]

        // [doc: fail]
        // An error: a RataException, with its code and where it is.
        try {
            env.eval("base + \"x\"", "bad");
        } catch (RataException e) {
            printError(e);
        }
        // [/doc]
        return 0;
    }
}
