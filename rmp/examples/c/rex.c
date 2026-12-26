/*
 * The program of docs/develop/c/rex.md: evaluate REX, the rata expression
 * language, in a program: an expression, a TOML template, and an error.
 *
 *     ./rex              the three, as the chapter shows them
 *     ./rex EXPRESSION   evaluate one expression, print it as JSON
 *
 * Exit code: 0, or 1 if the expression has an error.
 */
#include <stdio.h>

#include "rata.h"

// [doc: error]
/* A REX error: where it is, what is wrong, and its code. */
static void print_error(const rata_error *err) {
    if (err->line > 0) printf("%s:%u:%u: ", err->source, (unsigned)err->line, (unsigned)err->column);
    printf("%s (%s)\n", err->message, err->code);
}
// [/doc]

int main(int argc, char **argv) {
    rata_error err;

    // [doc: env]
    rata_rex *rex = rata_rex_new();
    /* A name the program sets, from JSON, and a definition kept for later. */
    rata_rex_set(rex, "region", "\"eu\"", &err);
    rata_rex_define(rex, "const base = 8080;", "defs", &err);
    // [/doc]

    if (argc == 2) {
        char *json = rata_rex_eval(rex, argv[1], "expr", &err);
        int rc = json ? 0 : 1;
        if (json) puts(json);
        else print_error(&err);
        rata_string_free(json);
        rata_rex_free(rex);
        return rc;
    }

    // [doc: eval]
    /* One expression; its value comes back as JSON text. */
    char *json = rata_rex_eval(rex, "{\"name\": \"web-\" + region, \"port\": base + 1}", "expr", &err);
    if (json) puts(json);
    rata_string_free(json);
    // [/doc]

    // [doc: render]
    /* A TOML template, as `rata install` renders the config. */
    const char *template_text = "[[service]]\n"
                                "name = \"WEB_{{ upper(region) }}\"\n"
                                "port = {{ base + 1 }}\n";
    char *toml = rata_rex_render(rex, template_text, "service.toml", &err);
    if (toml) fputs(toml, stdout);
    rata_string_free(toml);
    // [/doc]

    // [doc: fail]
    /* An error: NULL, with the error filled in. */
    if (!rata_rex_eval(rex, "base + \"x\"", "bad", &err)) print_error(&err);
    // [/doc]

    rata_rex_free(rex);
    return 0;
}
