//! Tests for the language and the built-ins. Most cases come from the
//! examples in the book: Part II (`docs/rex/`) and the References'
//! `docs/reference/rex-functions.md` and `rex-errors.md`. The book's
//! `rex` code blocks are run as they are (`book_rex_blocks`); its templates
//! and error messages are copied into the `book_` tests at the end.

use super::*;

/// Evaluate and show the value as rex text.
fn ev(src: &str) -> String {
    match Env::new().eval(src, "test") {
        Ok(v) => v.to_string(),
        Err(e) => panic!("{src}\n{e}"),
    }
}

/// Evaluate, expecting an error; return its code.
fn code(src: &str) -> String {
    match Env::new().eval(src, "test") {
        Ok(v) => panic!("{src}: expected an error, got {v}"),
        Err(e) => e.code.to_string(),
    }
}

fn check(cases: &[(&str, &str)]) {
    for (src, want) in cases {
        assert_eq!(ev(src), *want, "{src}");
    }
}

fn check_err(cases: &[(&str, &str)]) {
    for (src, want) in cases {
        assert_eq!(code(src), *want, "{src}");
    }
}

#[test]
fn literals() {
    check(&[
        ("42", "42"),
        ("1_000", "1000"),
        ("0x1F", "31"),
        ("0o17", "15"),
        ("0b101", "5"),
        ("1.5", "1.5"),
        ("1e3", "1000.0"),
        ("2.5e-3", "0.0025"),
        ("-9223372036854775808", "-9223372036854775808"),
        ("null", "null"),
        ("true", "true"),
        ("nan", "nan"),
        ("-inf", "-inf"),
        (r#""a\n\"b\"""#, r#""a\n\"b\"""#),
        (r#""\u00e9\u{1F600}\ud83d\ude00""#, "\"é😀😀\""),
        (r"'C:\logs'", r#""C:\\logs""#),
        ("\"a\r\nb\"", r#""a\nb""#),
        ("'a\r\nb'", r#""a\nb""#),
        ("[1, \"a\", null,]", r#"[1, "a", null]"#),
        (r#"{"a": 1, "b-c": 2}"#, r#"{"a": 1, "b-c": 2}"#),
        ("1 /* inline */ + # to the end\n 2", "3"),
        ("1e300", "1e300"),
        ("0.1", "0.1"),
        ("3.0", "3.0"),
    ]);
    check_err(&[
        ("012", "rex.syntax.number"),
        ("0x", "rex.syntax.number"),
        ("1e400", "rex.syntax.number"),
        ("9223372036854775808", "rex.syntax.number"),
        ("99999999999999999999", "rex.syntax.number"),
        ("1__0", "rex.syntax.number"),
        ("12abc", "rex.syntax.number"),
        (r#""\q""#, "rex.syntax.escape"),
        (r#""\ud800""#, "rex.syntax.escape"),
        (r#""abc"#, "rex.syntax.unclosed"),
        ("/* x", "rex.syntax.unclosed"),
        (r#"{"a": 1, "a": 2}"#, "rex.syntax.key"),
        ("1 +", "rex.syntax.token"),
        ("a < b < c", "rex.syntax.token"),
        ("const local = 1", "rex.syntax.reserved"),
        ("let x = 1; x", "rex.syntax.reserved"),
        ("1 & 2", "rex.syntax.token"),
    ]);
}

#[test]
fn json_is_rex() {
    let doc = r#"{"name": "x", "n": [1, 2.5, -3, 1E5, true, false, null],
                 "o": {"k\/": "\b\f\n\r\t\u0041"}}"#;
    assert_eq!(
        ev(doc),
        r#"{"name": "x", "n": [1, 2.5, -3, 100000.0, true, false, null], "o": {"k/": "\b\f\n\r\tA"}}"#
    );
}

#[test]
fn arithmetic() {
    check(&[
        ("1 + 2 * 3", "7"),
        ("7 / 2", "3.5"),
        ("6 / 2", "3.0"),
        ("7 // 2", "3"),
        ("-7 // 2", "-4"),
        ("7.5 // 2", "3.0"),
        ("-7 % 2", "1"),
        ("7 % -2", "-1"),
        ("-7.0 % 2", "1.0"),
        ("2 ** 3", "8"),
        ("-2 ** 2", "-4"),
        ("2 ** 3 ** 2", "512"),
        ("2.0 ** -1", "0.5"),
        ("1 + 1.5", "2.5"),
        ("1.0 / 0", "inf"),
        ("-1 / 0.0", "-inf"),
        ("0.0 / 0", "nan"),
        ("1.0 % 0", "nan"),
        ("1.0 // 0", "inf"),
        ("\"a\" + \"b\"", "\"ab\""),
        ("[1] + [2, 3]", "[1, 2, 3]"),
        ("(1 + 2) * 3", "9"),
        ("-(-3)", "3"),
        ("0 ** 0", "1"),
        ("(-1) ** 3", "-1"),
    ]);
    check_err(&[
        ("1 / 0", "rex.value.division"),
        ("1 // 0", "rex.value.division"),
        ("1 % 0", "rex.value.division"),
        ("0 / 0", "rex.value.division"),
        ("9223372036854775807 + 1", "rex.value.overflow"),
        ("-9223372036854775808 // -1", "rex.value.overflow"),
        ("2 ** 64", "rex.value.overflow"),
        ("2 ** -1", "rex.value.argument"),
        ("\"api-\" + 1", "rex.type.operand"),
        ("-\"x\"", "rex.type.operand"),
        ("1 < \"2\"", "rex.type.operand"),
    ]);
}

#[test]
fn comparison() {
    check(&[
        ("1 == 1.0", "true"),
        ("1 != \"1\"", "true"),
        ("[1, {\"a\": 2}] == [1.0, {\"a\": 2}]", "true"),
        ("{\"a\": 1, \"b\": 2} == {\"b\": 2, \"a\": 1}", "true"),
        ("nan == nan", "false"),
        ("nan < 1", "false"),
        ("9007199254740993 == 9007199254740992.0", "false"),
        ("9007199254740993 > 9007199254740992.0", "true"),
        ("\"a\" < \"b\"", "true"),
        ("2 <= 2.0", "true"),
        ("1 < 1.5", "true"),
        ("-1 > -1.5", "true"),
    ]);
    check_err(&[("upper == upper", "rex.type.operand")]);
}

#[test]
fn logic() {
    check(&[
        ("true && false", "false"),
        ("false && error(\"x\")", "false"),
        ("true || error(\"x\")", "true"),
        ("!true", "false"),
        ("null ?? 5", "5"),
        ("0 ?? 5", "0"),
        ("1 ?? error(\"x\")", "1"),
        ("true ? 1 : error(\"x\")", "1"),
        ("false ? 1 : 2", "2"),
        ("false ? 1 : true ? 2 : 3", "2"),
    ]);
    check_err(&[
        ("1 && true", "rex.type.condition"),
        ("!0", "rex.type.condition"),
        ("\"\" ? 1 : 2", "rex.type.condition"),
    ]);
}

#[test]
fn constants_and_scope() {
    check(&[
        ("const a = 2; a * 3", "6"),
        ("const a = 2", "2"),
        ("const a = 2;", "2"),
        ("1 + 2; 3 + 4", "7"),
        ("(const t = 1) + t", "2"),
        (
            "const fact = fn(n) { n <= 1 ? 1 : n * fact(n - 1) }; fact(5)",
            "120",
        ),
        (
            "const even = fn(n) { n == 0 ? true : odd(n - 1) };
             const odd = fn(n) { n == 0 ? false : even(n - 1) };
             even(10)",
            "true",
        ),
        (
            "const f = fn() { const a = 2; a }; const a = 1; [f(), a]",
            "[2, 1]",
        ),
        ("const upper = 5; upper", "5"),
        ("const f = fn(x, y) { x + y }; f(const a = 1, 2); a", "1"),
        ("const a = const b = 1; a + b", "2"),
    ]);
    check_err(&[
        ("const a = 1; const a = 2", "rex.name.duplicate"),
        ("const x = x + 1", "rex.name.uninitialized"),
        ("false ? (const x = 1) : 0; x", "rex.name.uninitialized"),
        ("prot", "rex.name.unknown"),
        ("{host: 1}", "rex.name.unknown"),
        ("_", "rex.name.unknown"),
        ("fn(x) { const x = 1 }", "rex.name.duplicate"),
    ]);
}

#[test]
fn unknown_name_hints() {
    let e = Env::new()
        .eval("const port = 1; prot + 1", "t")
        .unwrap_err();
    assert_eq!(e.hint.as_deref(), Some("did you mean `port`?"));
    let e = Env::new().eval("{host: 1}", "t").unwrap_err();
    assert!(e.hint.unwrap().contains("\"host\": ..."));
    let e = Env::new().eval("uper(\"x\")", "t").unwrap_err();
    assert_eq!(e.hint.as_deref(), Some("did you mean `upper`?"));
}

/// Swapping two adjacent letters is one edit, so `nmae` suggests `name`
/// rather than the built-in `max` (two edits away either way before).
#[test]
fn unknown_name_hint_counts_a_transposition_as_one_edit() {
    let e = Env::new()
        .eval("const name = \"W1\"; lower(nmae)", "t")
        .unwrap_err();
    assert_eq!(e.hint.as_deref(), Some("did you mean `name`?"));
    // The same inside a template's `for`, whose variable is a scope layer.
    let src = Source::new(
        "t.toml",
        "{% for name in [\"W1\"] %}\nx = \"{{ lower(nmae) }}\"\n{% end %}\n",
    );
    let e = template::render_toml(&Env::new(), &src).unwrap_err();
    assert_eq!(e.hint.as_deref(), Some("did you mean `name`?"));
}

/// On a tie, a name in scope wins over a built-in: `mux` is one edit from
/// both `max` and the constant, parameter, or loop variable `mix`.
#[test]
fn unknown_name_hint_prefers_names_in_scope() {
    let e = Env::new().eval("const mix = 1; mux", "t").unwrap_err();
    assert_eq!(e.hint.as_deref(), Some("did you mean `mix`?"));
    let e = Env::new().eval("fn(mix) { mux }", "t").unwrap_err();
    assert_eq!(e.hint.as_deref(), Some("did you mean `mix`?"));
    let mut env = Env::new();
    env.define("const mix = 1", "t").unwrap();
    let e = env.eval("mux", "t").unwrap_err();
    assert_eq!(e.hint.as_deref(), Some("did you mean `mix`?"));
    let src = Source::new("t.toml", "{% for mix in [1] %}\nx = {{ mux }}\n{% end %}\n");
    let e = template::render_toml(&Env::new(), &src).unwrap_err();
    assert_eq!(e.hint.as_deref(), Some("did you mean `mix`?"));
    // With no name in scope that close, the built-in is still suggested.
    let e = Env::new().eval("mux(1, 2)", "t").unwrap_err();
    assert_eq!(e.hint.as_deref(), Some("did you mean `max`?"));
}

#[test]
fn access() {
    check(&[
        (r#"const o = {"db": {"host": "x"}}; o.db.host"#, r#""x""#),
        (r#"const o = {"db": {"host": "x"}}; o.db?.port"#, "null"),
        (r#"const o = {"db": {"host": "x"}}; o?.cache?.size"#, "null"),
        (r#"const o = {"db": {"host": "x"}}; o?.cache.size"#, "null"),
        (r#"const o = {"db": {"host": "x"}}; o.db?.["port"]"#, "null"),
        (
            r#"const o = {"db": {"host": "x"}}; o.db?.port ?? 5432"#,
            "5432",
        ),
        (
            r#"const db = {"host": "x", "user": null}; db["port", 5432]"#,
            "5432",
        ),
        (
            r#"const db = {"host": "x", "user": null}; db["user", "admin"]"#,
            "null",
        ),
        ("[10, 20][5, 0]", "0"),
        ("[10, 20][-1]", "20"),
        ("null?.[\"k\", 1]", "null"),
        (r#"{}?.["k", 1]"#, "1"),
        (r#"{"k": null}?.["k", 1]"#, "null"),
        (r#"{"k": 5}?.["k", 1]"#, "5"),
        (r#"{"k": null}?.["k"] ?? 1"#, "1"),
        (r#"const k = "a"; {k: 1}"#, r#"{"a": 1}"#),
        (r#"const k = "a"; {k: 1}[k]"#, "1"),
        (r#"{"if": 1}.if"#, "1"),
        ("null?.a.b.c", "null"),
        ("[1, 2]?.[5]", "null"),
    ]);
    check_err(&[
        (r#"{"a": 1}.b"#, "rex.value.key"),
        ("[1, 2][5]", "rex.value.index"),
        (r#"[1, 2]["a"]"#, "rex.type.index"),
        (r#"{"a": 1}[0]"#, "rex.type.index"),
        (r#""abc"[0]"#, "rex.type.index"),
        ("5?.x", "rex.type.index"),
        ("null.x", "rex.type.index"),
        ("{1: \"x\"}", "rex.type.key"),
        (r#"const k = "a"; {k: 1, k: 2}"#, "rex.value.duplicate"),
    ]);
}

#[test]
fn functions() {
    check(&[
        ("const double = fn(x) { x * 2 }; double(4)", "8"),
        ("map([1, 2], fn(x) { x * 2 })", "[2, 4]"),
        ("map([1, 2], fn(x) { const y = x * 2; y + 1 })", "[3, 5]"),
        ("fn(x) { x + 1 }(2)", "3"),
        ("const add = fn(a) { fn(b) { a + b } }; add(1)(2)", "3"),
        ("fn(x) { const y = x * 2 }(3)", "6"),
        ("fn(x) { x + 1; }(1)", "2"),
        (
            "const c = fn(host, port = 5432, user = \"u\") { [host, port, user] }; c(\"db\")",
            r#"["db", 5432, "u"]"#,
        ),
        (
            "const c = fn(host, port = 5432) { [host, port] }; c(\"db\", null)",
            r#"["db", null]"#,
        ),
        ("fn(w, h = w) { w * h }(3)", "9"),
        (
            "const log = fn(level, ...parts) { level + \": \" + join(parts, \" \") }; log(\"warn\", \"disk\", \"90%\")",
            r#""warn: disk 90%""#,
        ),
        (
            "const log = fn(level, ...parts) { level + \": \" + join(parts, \" \") }; log(\"ok\")",
            r#""ok: ""#,
        ),
        ("fn(a, b) { a - b }(...[5, 3])", "2"),
        ("map([\"a\", \"b\"], upper)", r#"["A", "B"]"#),
        ("fn(...xs) { len(xs) }()", "0"),
        (
            "const base = 8080; const port = fn(n, start = base) { start + n }; port(1)",
            "8081",
        ),
    ]);
    check_err(&[
        ("fn(x) { x }()", "rex.type.arguments"),
        ("fn(x) { x }(1, 2)", "rex.type.arguments"),
        ("5(1)", "rex.type.call"),
        ("upper(5)", "rex.type.arguments"),
        ("upper()", "rex.type.arguments"),
        ("fn(a = 1, b) { a }", "rex.syntax.pattern"),
        ("fn(...) { 1 }", "rex.syntax.pattern"),
        ("fn(...a, b) { 1 }", "rex.syntax.pattern"),
        ("fn() { }", "rex.syntax.token"),
    ]);
}

#[test]
fn destructuring_and_spread() {
    check(&[
        ("const [host, port] = [\"db\", 5432]; port", "5432"),
        ("const [first, ...rest] = [1, 2, 3]; rest", "[2, 3]"),
        ("const [a, ...] = [1, 2, 3]; a", "1"),
        ("const [_, second] = [1, 2]; second", "2"),
        ("const [a, b = 0] = [1]; [a, b]", "[1, 0]"),
        (
            r#"const {"host": h, "port": p = 5432, ...} = {"host": "x", "user": "u"}; [h, p]"#,
            r#"["x", 5432]"#,
        ),
        (
            r#"const {"host": h, ...others} = {"host": "x", "port": 1}; others"#,
            r#"{"port": 1}"#,
        ),
        (
            r#"const [k, {"port": p}] = ["a", {"port": 1}]; [k, p]"#,
            r#"["a", 1]"#,
        ),
        (
            r#"map(entries({"a": 1}), fn([k, v]) { k + "=" + str(v) })"#,
            r#"["a=1"]"#,
        ),
        ("const a = [1]; const b = [3]; [...a, 2, ...b]", "[1, 2, 3]"),
        (
            r#"const d = {"host": "x", "port": 1}; {...d, "port": 8081}"#,
            r#"{"host": "x", "port": 8081}"#,
        ),
        (r#"{"a": 1, ...{"a": 2}}"#, r#"{"a": 2}"#),
    ]);
    check_err(&[
        ("const [a, b] = [1, 2, 3]", "rex.value.pattern"),
        ("const [a, b] = [1]", "rex.value.pattern"),
        (
            r#"const {"host": h} = {"host": "x", "port": 1}"#,
            "rex.value.pattern",
        ),
        (r#"const {"port": p} = {}"#, "rex.value.pattern"),
        ("const [a] = {}", "rex.type.pattern"),
        ("const {} = []", "rex.type.pattern"),
        ("[...{}]", "rex.type.spread"),
        ("{...[1]}", "rex.type.spread"),
        ("fn(x) { x }(...5)", "rex.type.spread"),
        ("const [...a, b] = [1]", "rex.syntax.pattern"),
    ]);
}

#[test]
fn types_and_conversion() {
    check(&[
        ("type(1)", r#""int""#),
        ("type(1.0)", r#""float""#),
        ("type(upper)", r#""function""#),
        ("str(255, 16)", r#""ff""#),
        ("str(-255, 2)", r#""-11111111""#),
        ("str(3.0)", r#""3.0""#),
        ("str(1e300)", r#""1e300""#),
        ("str(null)", r#""null""#),
        ("int(-3.7)", "-3"),
        ("int(3.7)", "3"),
        ("int(\"ff\", 16)", "255"),
        ("int(\"-42\")", "-42"),
        ("float(\"1e3\")", "1000.0"),
        ("float(\"-inf\")", "-inf"),
        ("float(2)", "2.0"),
        ("bool(\"true\")", "true"),
        ("truthy(0)", "false"),
        ("truthy(nan)", "false"),
        ("truthy({})", "false"),
        ("truthy(\"x\")", "true"),
        ("truthy(upper)", "true"),
        ("fixed(2, 3)", r#""2.000""#),
        ("fixed(2.5, 0)", r#""3""#),
        ("fixed(-2.5, 0)", r#""-3""#),
        ("fixed(0.125, 2)", r#""0.13""#),
        ("fixed(-0.001, 2)", r#""0.00""#),
        ("fixed(1.005, 2)", r#""1.00""#),
        ("fixed(999.5, 0)", r#""1000""#),
        (
            r#"to_json({"a": [1, 2.0, "x", null]})"#,
            r#""{\"a\":[1,2.0,\"x\",null]}""#,
        ),
        (
            r#"from_json("{\"a\": [1, 2.5, -3e2]}")"#,
            r#"{"a": [1, 2.5, -300.0]}"#,
        ),
        ("is_nan(nan)", "true"),
        ("is_inf(-inf)", "true"),
        ("is_inf(1)", "false"),
    ]);
    check_err(&[
        ("int(nan)", "rex.value.convert"),
        ("int(1e30)", "rex.value.convert"),
        ("int(\"abc\")", "rex.value.convert"),
        ("int(\"1_000\")", "rex.value.convert"),
        ("int(\" 1\")", "rex.value.convert"),
        ("bool(\"yes\")", "rex.value.convert"),
        ("float(\"1.\")", "rex.value.convert"),
        ("float(\"1e400\")", "rex.value.convert"),
        ("str([1])", "rex.type.arguments"),
        ("str(1.5, 16)", "rex.type.arguments"),
        ("to_json(nan)", "rex.value.json"),
        ("to_json(upper)", "rex.value.json"),
        (r#"from_json("{")"#, "rex.value.json"),
        (r#"from_json("01")"#, "rex.value.json"),
        (r#"from_json("{\"a\":1,\"a\":2}")"#, "rex.value.json"),
    ]);
}

#[test]
fn math() {
    check(&[
        ("abs(-3)", "3"),
        ("abs(-2.5)", "2.5"),
        ("sign(-2.5)", "-1"),
        ("sign(0)", "0"),
        ("min(3, 1, 2)", "1"),
        ("max(1, 2.5)", "2.5"),
        ("max(1, nan)", "nan"),
        ("clamp(5, 0, 3)", "3"),
        ("clamp(-1, 0, 3)", "0"),
        ("floor(-3.7)", "-4"),
        ("ceil(-3.7)", "-3"),
        ("trunc(-3.7)", "-3"),
        ("round(-3.7)", "-4"),
        ("round(-3.5)", "-4"),
        ("round(2.5)", "3"),
        ("round(-2.5)", "-3"),
        ("round(3.14159, 2)", "3.14"),
        ("round(2.675, 2)", "2.67"),
        ("round(2.5, 0)", "3.0"),
        ("round(5)", "5"),
        ("sqrt(4)", "2.0"),
        ("sqrt(-1)", "nan"),
        ("ln(0)", "-inf"),
        ("log10(1000)", "3.0"),
        ("log2(8)", "3.0"),
        ("max(1, cpus() // 2) >= 1", "true"),
    ]);
    check_err(&[
        ("abs(-9223372036854775808)", "rex.value.overflow"),
        ("floor(inf)", "rex.value.convert"),
        ("sign(nan)", "rex.value.convert"),
        ("min(1)", "rex.type.arguments"),
        ("clamp(1, 3, 0)", "rex.value.argument"),
        ("round(1.5, 16)", "rex.value.argument"),
    ]);
}

#[test]
fn strings() {
    check(&[
        ("upper(\"straße\")", r#""STRASSE""#),
        ("lower(\"ABC\")", r#""abc""#),
        ("trim(\"  a b \\n\")", r#""a b""#),
        ("trim_start(\"  a \")", r#""a ""#),
        ("trim_end(\"  a \")", r#""  a""#),
        ("starts_with(\"api-1\", \"api\")", "true"),
        ("ends_with(\"x.log\", \".log\")", "true"),
        ("strip_prefix(\"api-1\", \"api-\")", r#""1""#),
        ("strip_prefix(\"x\", \"api-\")", r#""x""#),
        ("strip_suffix(\"x.log\", \".log\")", r#""x""#),
        ("replace(\"a-b-c\", \"-\", \"+\")", r#""a+b+c""#),
        ("split(\"a,b,,c\", \",\")", r#"["a", "b", "", "c"]"#),
        ("join([\"a\", \"b\"], \",\")", r#""a,b""#),
        ("chars(\"hé\")", r#"["h", "é"]"#),
        ("repeat(\"ab\", 2)", r#""abab""#),
        ("pad_left(\"7\", 3, \"0\")", r#""007""#),
        ("pad_right(\"ab\", 4)", r#""ab  ""#),
        ("pad_left(\"abcd\", 2)", r#""abcd""#),
        ("len(\"hé\")", "2"),
        ("len([1, 2])", "2"),
        ("len({\"a\": 1})", "1"),
        ("contains(\"hello\", \"ell\")", "true"),
        ("contains([1, 2], 2.0)", "true"),
        ("index_of(\"héllo\", \"l\")", "2"),
        ("index_of([1, 2], 3)", "null"),
        ("slice(\"hello\", 1, 3)", r#""el""#),
        ("slice([1, 2, 3], -2)", "[2, 3]"),
        ("slice([1, 2, 3], 5)", "[]"),
        ("slice(\"hello\", 3, 1)", r#""""#),
    ]);
    check_err(&[
        ("split(\"a\", \"\")", "rex.value.argument"),
        ("replace(\"a\", \"\", \"b\")", "rex.value.argument"),
        ("repeat(\"a\", -1)", "rex.value.argument"),
        ("join([1], \",\")", "rex.type.arguments"),
        ("pad_left(\"a\", 3, \"xy\")", "rex.value.argument"),
        ("contains({}, \"a\")", "rex.type.arguments"),
    ]);
}

#[test]
fn arrays() {
    check(&[
        ("filter([1, 5, 10], fn(x) { x > 3 })", "[5, 10]"),
        ("all([1, 5, 10], fn(x) { x > 3 })", "false"),
        ("any([1, 5, 10], fn(x) { x > 3 })", "true"),
        ("all([], fn(x) { x > 3 })", "true"),
        ("any([], fn(x) { x > 3 })", "false"),
        ("all([1, \"x\"], fn(x) { x > 3 })", "false"),
        ("reduce([1, 2, 3], 0, fn(acc, x) { acc + x })", "6"),
        ("find([1, 5, 10], fn(x) { x > 3 })", "5"),
        ("find([1], fn(x) { x > 3 })", "null"),
        ("sort([3, 1.5, nan, 2])", "[1.5, 2, 3, nan]"),
        ("sort([\"b\", \"a\"])", r#"["a", "b"]"#),
        (
            "sort_by([\"ccc\", \"a\", \"bb\"], fn(s) { len(s) })",
            r#"["a", "bb", "ccc"]"#,
        ),
        ("reverse([1, 2])", "[2, 1]"),
        ("unique([1, 2, 1.0, 3])", "[1, 2, 3]"),
        ("flatten([1, [2, [3]]])", "[1, 2, [3]]"),
        ("zip([1, 2, 3], [\"a\", \"b\"])", r#"[[1, "a"], [2, "b"]]"#),
        ("enumerate([\"a\"])", r#"[[0, "a"]]"#),
        ("range(0, 10, 3)", "[0, 3, 6, 9]"),
        ("range(3, 0, -1)", "[3, 2, 1]"),
        ("range(5, 0)", "[]"),
        ("sum([1, 2, 3])", "6"),
        ("sum([1, 2.5])", "3.5"),
        ("sum([])", "0"),
        ("map(range(0, 3), fn(i) { 8080 + i })", "[8080, 8081, 8082]"),
        ("join(map([\"a\", \"b\"], upper), \",\")", r#""A,B""#),
    ]);
    check_err(&[
        ("filter([1], fn(x) { 1 })", "rex.type.condition"),
        ("sort([1, \"a\"])", "rex.type.arguments"),
        ("sort([[1]])", "rex.type.arguments"),
        ("range(0, 5, 0)", "rex.value.argument"),
        ("range(0, 100000000)", "rex.limit.size"),
        ("map([1], fn(a, b) { a })", "rex.type.arguments"),
        ("sum([1, \"a\"])", "rex.type.arguments"),
        ("sum([9223372036854775807, 1])", "rex.value.overflow"),
    ]);
}

#[test]
fn objects() {
    check(&[
        (r#"keys({"b": 1, "a": 2})"#, r#"["b", "a"]"#),
        (r#"values({"b": 1, "a": 2})"#, "[1, 2]"),
        (r#"entries({"a": 1})"#, r#"[["a", 1]]"#),
        (r#"from_entries([["a", 1]])"#, r#"{"a": 1}"#),
        (r#"has({"a": null}, "a")"#, "true"),
        (r#"has({}, "a")"#, "false"),
        (
            r#"merge({"a": 1, "b": 1}, {"b": 2})"#,
            r#"{"a": 1, "b": 2}"#,
        ),
        (
            r#"merge_deep({"a": {"x": 1, "y": [1]}}, {"a": {"y": [2]}})"#,
            r#"{"a": {"x": 1, "y": [2]}}"#,
        ),
        (r#"pick({"a": 1, "b": 2}, ["b", "c"])"#, r#"{"b": 2}"#),
        (r#"omit({"a": 1, "b": 2}, ["b"])"#, r#"{"a": 1}"#),
        (r#"map_values({"a": 1}, fn(v) { v * 10 })"#, r#"{"a": 10}"#),
    ]);
    check_err(&[
        (
            r#"from_entries([["a", 1], ["a", 2]])"#,
            "rex.value.duplicate",
        ),
        ("from_entries([[1, 1]])", "rex.type.key"),
        ("keys([])", "rex.type.arguments"),
    ]);
}

#[test]
fn paths() {
    check(&[
        ("path_base(\"/logs/app.log.gz\")", r#""app.log.gz""#),
        ("path_stem(\"/logs/app.log.gz\")", r#""app.log""#),
        ("path_ext(\"/logs/app.log.gz\")", r#""gz""#),
        ("path_ext(\".bashrc\")", r#""""#),
        ("path_ext(\"a\")", r#""""#),
        ("path_dir(\"a\")", r#""""#),
        ("path_is_absolute(\"relative\")", "false"),
    ]);
    if cfg!(windows) {
        check(&[
            (
                "path_join(\"C:\\\\rata\", \"log\", \"a.log\")",
                r#""C:\\rata\\log\\a.log""#,
            ),
            ("path_native(\"C:/rata/log\")", r#""C:\\rata\\log""#),
            ("path_dir(\"C:\\\\\")", "null"),
        ]);
        check_err(&[("path_join(\"a\", \"\\\\b\")", "rex.value.path")]);
    } else {
        check(&[
            (
                "path_join(\"/opt/rata\", \"log\", \"api.log\")",
                r#""/opt/rata/log/api.log""#,
            ),
            ("path_dir(\"/a/b.log\")", r#""/a""#),
            ("path_dir(\"/\")", "null"),
            ("path_native(\"a/b\")", r#""a/b""#),
            ("path_is_absolute(\"/a\")", "true"),
        ]);
        check_err(&[("path_join(\"a\", \"/b\")", "rex.value.path")]);
    }
}

#[test]
fn regexes() {
    check(&[
        (r"re_test('api-8081', '\d+')", "true"),
        (
            r"re_match('api-8081', '(?<name>[a-z]+)-(\d+)')",
            r#"{"text": "api-8081", "start": 0, "groups": ["api", "8081"], "named": {"name": "api"}}"#,
        ),
        (r"re_match('x', '\d')", "null"),
        (r"re_match('x1', '(a)?(\d)').groups", r#"[null, "1"]"#),
        (r"re_match('héllo1', '\d').start", "5"),
        (
            r"map(re_match_all('a1b22', '\d+'), fn(m) { m.text })",
            r#"["1", "22"]"#,
        ),
        (r"re_replace('a1b22', '\d+', '#')", r##""a#b#""##),
        (
            r#"re_replace("api-8081", '([a-z]+)-(\d+)', "$2-$1")"#,
            r#""8081-api""#,
        ),
        (r"re_split('a1b22c', '\d+')", r#"["a", "b", "c"]"#),
    ]);
    check_err(&[
        ("re_test(\"a\", \"(\")", "rex.value.regex"),
        (r"re_test('a', '(a)\1')", "rex.value.regex"),
        ("re_test(\"a\", \"\\\\w{1000}{1000}\")", "rex.limit.regex"),
    ]);
}

#[test]
fn system_and_errors() {
    check(&[
        ("env(\"REX_TEST_SURELY_UNSET\", \"d\")", r#""d""#),
        ("env(\"REX_TEST_SURELY_UNSET\", null) ?? \"x\"", r#""x""#),
        (
            "contains([\"linux\", \"macos\", \"windows\"], os()) || len(os()) > 0",
            "true",
        ),
        ("len(arch()) > 0", "true"),
        ("cpus() >= 1", "true"),
        ("assert(true)", "true"),
    ]);
    check_err(&[
        ("env(\"REX_TEST_SURELY_UNSET\")", "rex.value.env"),
        ("error(\"set DB first\")", "rex.user.error"),
        ("assert(1 > 2, \"no\")", "rex.user.assert"),
        ("assert(1)", "rex.type.condition"),
    ]);
    let e = Env::new()
        .eval(
            "env(\"REX_TEST_SURELY_UNSET\", null) ?? error(\"set DB first\")",
            "t",
        )
        .unwrap_err();
    assert_eq!(e.message, "set DB first");
}

#[test]
fn system_functions_can_be_turned_off() {
    let mut env = Env::new();
    env.set_system_functions(false);
    assert_eq!(env.eval("os()", "t").unwrap_err().code, "rex.name.unknown");
    assert!(env.eval("upper(\"a\")", "t").is_ok());
}

#[test]
fn limits() {
    check_err(&[
        ("const f = fn(n) { f(n + 1) }; f(0)", "rex.limit.depth"),
        ("repeat(\"x\", 100000000)", "rex.limit.size"),
    ]);
    let deep = format!("{}1{}", "(".repeat(300), ")".repeat(300));
    assert_eq!(code(&deep), "rex.limit.nesting");
    let deep = format!("{}1{}", "[".repeat(300), "]".repeat(300));
    assert_eq!(code(&deep), "rex.limit.nesting");
    let mut env = Env::new();
    env.limits_mut().steps = 1000;
    let e = env
        .eval("reduce(range(0, 10000), 0, fn(a, x) { a + x })", "t")
        .unwrap_err();
    assert_eq!(e.code, "rex.limit.steps");
    // Deep but allowed recursion does not overflow the stack.
    assert_eq!(
        ev("const f = fn(n) { n == 0 ? 0 : 1 + f(n - 1) }; f(250)"),
        "250"
    );
    let nested = format!("{}1{}", "[".repeat(250), "]".repeat(250));
    assert!(ev(&nested).starts_with("[[[["));
}

#[test]
fn define_and_host_functions() {
    let mut env = Env::new();
    env.define(
        "const base = 8080; const port = fn(n) { base + n };",
        "defs",
    )
    .unwrap();
    assert_eq!(env.eval("port(1)", "e").unwrap().to_string(), "8081");
    assert_eq!(
        env.define("const base = 1", "again").unwrap_err().code,
        "rex.name.duplicate"
    );
    assert_eq!(
        env.eval("const base = 1; base", "local")
            .unwrap()
            .to_string(),
        "1"
    );

    env.register("mypkg.double", |args| match args {
        [Value::Int(n)] => Ok(Value::Int(n * 2)),
        _ => Err(Error::new("mypkg.bad", "wants one int")),
    });
    env.register("mypkg.name", |_| Ok(Value::from("pkg")));
    assert_eq!(env.eval("mypkg.double(21)", "e").unwrap().to_string(), "42");
    assert_eq!(
        env.eval("mypkg.name()", "e").unwrap().to_string(),
        "\"pkg\""
    );
    let e = env.eval("mypkg.double(\"x\")", "e").unwrap_err();
    assert_eq!(e.code, "mypkg.bad");
    assert!(e.location.is_some());

    let mut o = Object::new();
    o.insert("root".into(), Value::from("/opt/rata"));
    env.set("rata", Value::object(o));
    assert_eq!(
        env.eval("rata.root", "e").unwrap().to_string(),
        "\"/opt/rata\""
    );
}

#[test]
fn error_display() {
    let mut env = Env::new();
    env.define(
        "const worker_name = fn(n) {\n  \"api-\" + n\n};",
        "core/cfg/service.toml",
    )
    .unwrap();
    let e = env.eval("worker_name(1)", "expr").unwrap_err();
    assert_eq!(e.code, "rex.type.operand");
    let loc = e.location.as_ref().unwrap();
    assert_eq!(
        (loc.source.as_str(), loc.line, loc.column),
        ("core/cfg/service.toml", 2, 3)
    );
    assert_eq!(e.trace.len(), 1);
    assert_eq!(e.trace[0].function, "fn worker_name");
    assert_eq!(e.trace[0].called_from, "expr:1:12");
    let text = e.to_string();
    assert!(
        text.starts_with("error[rex.type.operand]: cannot add string and int"),
        "{text}"
    );
    assert!(text.contains("--> core/cfg/service.toml:2:3"), "{text}");
    assert!(text.contains("2 |   \"api-\" + n"), "{text}");
    assert!(text.contains("  |   ^^^^^^^^^^"), "{text}");
    assert!(text.contains("= hint: convert with str()"), "{text}");
    assert!(
        text.contains("= in fn worker_name, defined at core/cfg/service.toml:1:21"),
        "{text}"
    );
}

/// The `=` lines line up with the `|` gutter, however wide the line
/// number is.
#[test]
fn error_notes_line_up_with_the_gutter() {
    for line in [1, 9, 10, 99, 123] {
        let text = format!("{}\"api-\" + 1", "\n".repeat(line - 1));
        let e = Env::new().eval(&text, "t").unwrap_err().to_string();
        let gutter = format!("{} |", " ".repeat(line.to_string().len()));
        let note = format!("{}= hint: convert with str()", " ".repeat(gutter.len() - 1));
        let lines: Vec<&str> = e.lines().collect();
        assert!(lines.contains(&gutter.as_str()), "line {line}:\n{e}");
        assert!(lines.contains(&note.as_str()), "line {line}:\n{e}");
    }
    // Every kind of `=` line, on line 2 of a function called from line 3.
    let mut env = Env::new();
    env.define("const f = fn(n) {\n  \"api-\" + n\n};", "t")
        .unwrap();
    let e = env.eval("\n\nf(1)", "u").unwrap_err().to_string();
    let notes: Vec<&str> = e.lines().filter(|l| l.contains(" = ")).collect();
    assert_eq!(
        notes,
        [
            "  = hint: convert with str()",
            "  = in fn f, defined at t:1:11",
            "  = called from u:3:2",
        ],
        "{e}"
    );
}

#[test]
fn values_are_thread_safe() {
    fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<Value>();
    assert_send_sync::<Env>();
    assert_send_sync::<Error>();
}

/// Render a template; lines are trimmed at the end so marker padding
/// does not matter.
fn render_lines(env: &Env, name: &str, text: &str) -> Vec<String> {
    let src = Source::new(name, text);
    match template::render_toml(env, &src) {
        Ok(out) => out
            .lines()
            .map(|l| match l.rfind(" [") {
                Some(i) if l.starts_with("#@") => {
                    format!("{} {}", l[..i].trim_end(), &l[i + 1..])
                }
                _ => l.to_string(),
            })
            .collect(),
        Err(e) => panic!("{text}\n{e}"),
    }
}

#[test]
fn template_markers_example() {
    if cfg!(windows) {
        return;
    }
    let src = concat!(
        "{%\n",
        "  const workers = [\"W1\", \"W2\", \"W3\"];\n",
        "%}\n",
        "{% if os() == \"windows\" %}\n",
        "[[service]]\n",
        "name = \"WINHELPER\"\n",
        "{% end %}\n",
        "\n",
        "{% for name in workers %}\n",
        "[[service]]\n",
        "name = \"{{ name }}\"\n",
        "{% end %}\n",
        "\n",
        "[[service]]\n",
        "name = \"RATA_MONITOR\"\n",
    );
    let lines = render_lines(&Env::new(), "core/cfg/service.toml", src);
    assert_eq!(
        lines,
        [
            "",
            "",
            "",
            "#@ if os() == \"windows\" → false [core/cfg/service.toml:5]",
            "",
            "",
            "#@ end if [core/cfg/service.toml:8]",
            "",
            "#@ for name in workers: pass 1 of 3, name = \"W1\" [core/cfg/service.toml:10]",
            "[[service]]",
            "name = \"W1\"",
            "#@ for name in workers: pass 2 of 3, name = \"W2\" [core/cfg/service.toml:10]",
            "[[service]]",
            "name = \"W2\"",
            "#@ for name in workers: pass 3 of 3, name = \"W3\" [core/cfg/service.toml:10]",
            "[[service]]",
            "name = \"W3\"",
            "#@ end for [core/cfg/service.toml:13]",
            "",
            "[[service]]",
            "name = \"RATA_MONITOR\"",
        ]
    );
}

#[test]
fn template_statements_and_includes() {
    let dir = tempfile::tempdir().unwrap();
    let write = |p: &str, t: &str| {
        let path = dir.path().join(p);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, t).unwrap();
    };
    write(
        "core/cfg/cron.toml",
        "version = 1\n\n[[job]]\nname = \"ARCHIVE\"\n{% include glob(\"*/include/cron.toml\") %}\n",
    );
    write(
        "foo/include/cron.toml",
        "[[job]]\nname = \"FOO_CLEANUP\"\n{% include \"foo/include/extra.toml\" %}\n",
    );
    write("foo/include/extra.toml", "[[job]]\nname = \"FOO_EXTRA\"\n");
    write("bar/include/cron.toml", "[[job]]\nname = \"BAR\"\n");
    let mut env = Env::new();
    env.set_file_root(Some(dir.path().to_path_buf()));

    // Files.
    assert_eq!(
        env.eval("glob(\"*/include/cron.toml\")", "t")
            .unwrap()
            .to_string(),
        r#"["bar/include/cron.toml", "foo/include/cron.toml"]"#
    );
    assert_eq!(
        env.eval("glob(\"core/cfg/extra.toml\")", "t")
            .unwrap()
            .to_string(),
        "[]"
    );

    // The include example, without bar.
    std::fs::remove_dir_all(dir.path().join("bar")).unwrap();
    let text = std::fs::read_to_string(dir.path().join("core/cfg/cron.toml")).unwrap();
    let lines = render_lines(&env, "core/cfg/cron.toml", &text);
    assert_eq!(
        lines,
        [
            "version = 1",
            "",
            "[[job]]",
            "name = \"ARCHIVE\"",
            "#@ include glob(\"*/include/cron.toml\") [core/cfg/cron.toml:6]",
            "#@ begin foo/include/cron.toml, included from core/cfg/cron.toml:5 [foo/include/cron.toml:1]",
            "[[job]]",
            "name = \"FOO_CLEANUP\"",
            "#@ include \"foo/include/extra.toml\" [foo/include/cron.toml:4]",
            "#@ begin foo/include/extra.toml, included from foo/include/cron.toml:3 ← core/cfg/cron.toml:5 [foo/include/extra.toml:1]",
            "[[job]]",
            "name = \"FOO_EXTRA\"",
            "#@ end foo/include/extra.toml [foo/include/cron.toml:4]",
            "#@ end foo/include/cron.toml [core/cfg/cron.toml:6]",
        ]
    );

    // A whole `if` in one block.
    let src = "{%\n  const win = os() == \"windows\";\n  if win\n    include \"core/include/windows-jobs.toml\"\n  end\n%}\n";
    if !cfg!(windows) {
        let lines = render_lines(&env, "t.toml", src);
        assert_eq!(lines[2], "#@ if win → false [t.toml:4]");
    }

    // A statement right after an expression needs a `;`.
    let e = template::render_toml(
        &env,
        &Source::new("t.toml", "{%\n  const a = 1\n  if true\n  end\n%}\n"),
    )
    .unwrap_err();
    assert_eq!(e.code, "rex.syntax.token");
    assert!(e.message.contains("missing `;` before `if`"));
}

// The book. Every REX example in Part II (docs/rex/) and in the
// Reference's REX chapters is tested here: the `rex` code blocks by
// `book_rex_blocks`, which reads the pages themselves, and the templates
// and error messages by the tests after it, which copy them.

/// The pages with ```rex blocks.
const BOOK_PAGES: &[(&str, &str)] = &[
    (
        "docs/rex/values-and-syntax.md",
        include_str!("../../docs/rex/values-and-syntax.md"),
    ),
    (
        "docs/rex/operators-and-scope.md",
        include_str!("../../docs/rex/operators-and-scope.md"),
    ),
    (
        "docs/rex/functions.md",
        include_str!("../../docs/rex/functions.md"),
    ),
    (
        "docs/rex/errors.md",
        include_str!("../../docs/rex/errors.md"),
    ),
    (
        "docs/reference/rex-functions.md",
        include_str!("../../docs/reference/rex-functions.md"),
    ),
];

/// The examples in a page's ```rex blocks: (line, program, what `→`
/// says). An example is the lines up to one with `→`; the program is
/// everything before the `→`, and what follows it is the value, written
/// as rex writes it, or an error code.
fn rex_examples(page: &str, text: &str) -> Vec<(usize, String, String)> {
    let mut out = Vec::new();
    let mut in_block = false;
    let mut code = String::new();
    let mut start = 0;
    for (n, line) in text.lines().enumerate() {
        let t = line.trim();
        if !in_block {
            in_block = t == "```rex";
            continue;
        }
        if t == "```" {
            assert!(
                code.trim().is_empty(),
                "{page}:{}: an example without `→`",
                start + 1
            );
            in_block = false;
            code.clear();
            continue;
        }
        if code.trim().is_empty() {
            start = n;
        }
        match line.split_once('→') {
            Some((before, after)) => {
                code.push_str(before);
                out.push((start + 1, code.trim().to_string(), after.trim().to_string()));
                code.clear();
            }
            None => {
                code.push_str(line);
                code.push('\n');
            }
        }
    }
    out
}

#[test]
fn book_rex_blocks() {
    let mut failures = Vec::new();
    let mut count = 0;
    for (page, text) in BOOK_PAGES {
        let examples = rex_examples(page, &text.replace("\r\n", "\n"));
        assert!(!examples.is_empty(), "{page} has no ```rex examples");
        for (line, src, want) in examples {
            count += 1;
            let got = match Env::new().eval(&src, "book") {
                Ok(v) => v.to_string(),
                Err(e) => e.code.to_string(),
            };
            if got != want {
                failures.push(format!("{page}:{line}: {src}\n  want {want}\n  got  {got}"));
            }
        }
    }
    assert!(failures.is_empty(), "\n{}", failures.join("\n"));
    assert!(count > 200, "only {count} examples");
}

#[test]
fn rex_examples_are_read_from_blocks() {
    let text = "```rex\n1 + 1  → 2\nconst a = 1;\na  → 1\n```\n```\n3 → 4\n```\n";
    assert_eq!(
        rex_examples("t", text),
        [
            (2, "1 + 1".to_string(), "2".to_string()),
            (3, "const a = 1;\na".to_string(), "1".to_string()),
        ]
    );
}

/// Each line, with the padding before a `#@` marker's `[file:line]`
/// collapsed to one space.
fn marker_lines(text: &str) -> Vec<String> {
    text.lines()
        .map(|l| match l.rfind(" [") {
            Some(i) if l.starts_with("#@") => format!("{} {}", l[..i].trim_end(), &l[i + 1..]),
            _ => l.trim_end().to_string(),
        })
        .collect()
}

/// Whether `got` is what the book shows: the same lines, where a line of
/// `want` ending in `...` stands for any line that starts with the rest.
fn as_shown(got: &str, want: &str) -> bool {
    // The book shows paths with `/`; on Windows, `work\cfg\...` is printed.
    let got = if cfg!(windows) {
        got.replace('\\', "/")
    } else {
        got.to_string()
    };
    let (got, want) = (marker_lines(&got), marker_lines(want));
    got.len() == want.len()
        && got
            .iter()
            .zip(&want)
            .all(|(g, w)| match w.strip_suffix("...") {
                Some(prefix) => g.starts_with(prefix),
                None => g == w,
            })
}

/// A scratch `$RATA` with these files.
fn scratch(files: &[(&str, &str)]) -> (tempfile::TempDir, crate::env::Rata) {
    let dir = tempfile::tempdir().unwrap();
    for (p, t) in files {
        let path = dir.path().join(p);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, t).unwrap();
    }
    std::fs::create_dir_all(dir.path().join("core/cfg")).unwrap();
    let rata = crate::env::Rata::from_path(dir.path()).unwrap();
    (dir, rata)
}

/// Render `$RATA/<rel>` as `rata install` does: the text, or the error
/// as printed.
fn install_render(rata: &crate::env::Rata, rel: &str) -> std::result::Result<String, String> {
    let srcs = crate::install::sources(rata).unwrap();
    let src = srcs.iter().find(|s| s.rel == rel).unwrap();
    crate::install::render(rata, src, "now")
}

/// docs/rex/tutorial.md: the workers, the condition, and the package
/// added to the service.toml that `rata init` writes.
const TUTORIAL_WORKERS: &str = r#"{%
  const workers = ["W1", "W2", "W3"];
  const base    = 9100;
%}
{% for [i, name] in enumerate(workers) %}
[[service]]
name  = "{{ name }}"
start = "${RATA}/bin/worker --id {{ lower(name) }} --port {{ base + i }}"
{% end %}
"#;

const TUTORIAL_REPORTS: &str = r#"{% if env("WITH_REPORTS", "no") == "yes" %}
[[service]]
name  = "REPORTS"
start = "${RATA}/bin/reports"
{% end %}
"#;

const TUTORIAL_SHOP: &str = r#"[[service]]
name  = "{{ upper(rata.package) }}_WEB"
start = "${RATA}/shop/bin/web"
"#;

fn tutorial_service_toml() -> String {
    let init = include_str!("../../docs/init.service.toml").replace("\r\n", "\n");
    let at = init
        .find("# Services provided by other packages")
        .expect("the include comment");
    format!(
        "{}{TUTORIAL_WORKERS}\n{TUTORIAL_REPORTS}\n{}",
        &init[..at],
        &init[at..]
    )
}

#[test]
fn book_tutorial() {
    let service = tutorial_service_toml();
    let (_dir, rata) = scratch(&[
        ("core/cfg/service.toml", &service),
        ("shop/include/service.toml", TUTORIAL_SHOP),
    ]);
    let out = install_render(&rata, "core/cfg/service.toml").unwrap();
    let lines = marker_lines(&out);

    // Three workers.
    let workers = r#"#@ for [i, name] in enumerate(workers): pass 1 of 3, i = 0, name = "W1" [core/cfg/service.toml:50]
[[service]]
name  = "W1"
start = "${RATA}/bin/worker --id w1 --port 9100"
#@ for [i, name] in enumerate(workers): pass 2 of 3, i = 1, name = "W2" [core/cfg/service.toml:50]
[[service]]
name  = "W2"
start = "${RATA}/bin/worker --id w2 --port 9101"
#@ for [i, name] in enumerate(workers): pass 3 of 3, i = 2, name = "W3" [core/cfg/service.toml:50]
[[service]]
name  = "W3"
start = "${RATA}/bin/worker --id w3 --port 9102"
#@ end for                                           [core/cfg/service.toml:54]"#;
    let at = lines.iter().position(|l| l.starts_with("#@ for")).unwrap();
    assert_eq!(lines[at - 4..at], ["", "", "", ""], "{out}");
    let want = marker_lines(workers);
    assert_eq!(lines[at..at + want.len()], want[..], "{out}");

    // A condition, false.
    let reports = r#"#@ if env("WITH_REPORTS", "no") == "yes" → false     [core/cfg/service.toml:56]



#@ end if                                            [core/cfg/service.toml:60]"#;
    let want = marker_lines(reports);
    let at = lines.iter().position(|l| l.starts_with("#@ if")).unwrap();
    assert_eq!(lines[at..at + want.len()], want[..], "{out}");

    // A package.
    let shop = r#"#@ include glob("*/include/service.toml")            [core/cfg/service.toml:65]
#@ begin shop/include/service.toml, included from core/cfg/service.toml:64 [shop/include/service.toml:1]
[[service]]
name  = "SHOP_WEB"
start = "${RATA}/shop/bin/web"
#@ end shop/include/service.toml                     [core/cfg/service.toml:65]"#;
    let want = marker_lines(shop);
    let at = lines
        .iter()
        .position(|l| l.starts_with("#@ include"))
        .unwrap();
    assert_eq!(lines[at..at + want.len()], want[..], "{out}");
    assert!(
        lines[at + want.len()]
            .starts_with("#@ generated from core/cfg/service.toml by rata install "),
        "{out}"
    );

    // A condition, true: `env` stands in for WITH_REPORTS=yes.
    let srcs = crate::install::sources(&rata).unwrap();
    let src = srcs
        .iter()
        .find(|s| s.rel == "core/cfg/service.toml")
        .unwrap();
    let mut env = crate::install::template_env(&rata, src);
    env.register("env", |_| Ok(Value::from("yes")));
    let out = template::render_toml(&env, &Source::new("core/cfg/service.toml", service.clone()))
        .unwrap();
    let lines = marker_lines(&out);
    let reports = r#"#@ if env("WITH_REPORTS", "no") == "yes" → true      [core/cfg/service.toml:56]
[[service]]
name  = "REPORTS"
start = "${RATA}/bin/reports"
#@ end if                                            [core/cfg/service.toml:60]"#;
    let want = marker_lines(reports);
    let at = lines.iter().position(|l| l.starts_with("#@ if")).unwrap();
    assert_eq!(lines[at..at + want.len()], want[..], "{out}");

    // An error.
    std::fs::write(
        rata.core_cfg_dir().join("service.toml"),
        service.replace("lower(name)", "lower(nme)"),
    )
    .unwrap();
    let e = install_render(&rata, "core/cfg/service.toml").unwrap_err();
    let want = r#"error[rex.name.unknown]: `nme` is not defined
  --> core/cfg/service.toml:52:43
   |
52 | start = "${RATA}/bin/worker --id {{ lower(nme) }} --port {{ base + i }}"
   |                                           ^^^
   = hint: did you mean `name`?
   = in for pass 1 of 3 (i = 0, name = "W1"), core/cfg/service.toml:49"#;
    assert!(as_shown(&e, want), "{e}");
}

/// docs/rex/errors.md: "Reading an error" and "Errors in included files".
#[test]
fn book_errors() {
    let source = r#"version = 1

{%
  const workers = ["W1", "W2", "W3"];
  const worker_name = fn(n) {
    "api-" + n
  };
%}
{% for [i, name] in enumerate(workers) %}
[[service]]
name  = "{{ worker_name(i + 1) }}"
start = "${RATA}/bin/worker --id {{ lower(name) }}"
{% end %}
"#;
    let (_dir, rata) = scratch(&[("core/cfg/service.toml", source)]);
    let e = install_render(&rata, "core/cfg/service.toml").unwrap_err();
    let want = r#"error[rex.type.operand]: cannot add string and int
 --> core/cfg/service.toml:6:5
  |
6 |     "api-" + n
  |     ^^^^^^^^^^
  = hint: convert with str()
  = in fn worker_name, defined at core/cfg/service.toml:5:23
  = called from core/cfg/service.toml:11:24
  = in for pass 1 of 3 (i = 0, name = "W1"), core/cfg/service.toml:9"#;
    assert!(as_shown(&e, want), "{e}");

    // In an included file, as the tutorial leaves it.
    let service = tutorial_service_toml();
    let (_dir, rata) = scratch(&[
        ("core/cfg/service.toml", &service),
        (
            "shop/include/service.toml",
            &TUTORIAL_SHOP.replace("rata.package", "rata.pkg"),
        ),
    ]);
    let e = install_render(&rata, "core/cfg/service.toml").unwrap_err();
    let want = r#"error[rex.value.key]: no key "pkg"
 --> shop/include/service.toml:2:23
  |
2 | name  = "{{ upper(rata.pkg) }}_WEB"
  |                       ^^^^
  = hint: use ["pkg", default] or ?. if it may be missing
  = included from core/cfg/service.toml:64"#;
    assert!(as_shown(&e, want), "{e}");

    std::fs::write(
        rata.root().join("shop/include/service.toml"),
        TUTORIAL_SHOP.replace("start", "strat"),
    )
    .unwrap();
    let e = install_render(&rata, "core/cfg/service.toml").unwrap_err();
    let want = r#"error: work/cfg/service.toml: TOML parse error at line 76, column 1
   |
76 | strat = "${RATA}/shop/bin/web"
   | ^^^^^
unknown field `strat`, expected one of `name`, `description`, `start`, ...
   = source: shop/include/service.toml:3
   = included from core/cfg/service.toml:64"#;
    assert!(as_shown(&e, want), "{e}");
}

/// docs/rex/errors.md: two levels of includes in cron.toml.
#[cfg(feature = "cron")]
#[test]
fn book_errors_through_two_includes() {
    let (_dir, rata) = scratch(&[
        (
            "core/cfg/cron.toml",
            "version = 1\n\n[[job]]\nname = \"ARCHIVE\"\nschedule = \"@daily\"\ncommand = \"rata archive\"\n{% include glob(\"*/include/cron.toml\") %}\n",
        ),
        (
            "foo/include/cron.toml",
            "[[job]]\nname = \"FOO_CLEANUP\"\nschedule = \"@daily\"\ncommand = \"x\"\n{% include \"foo/include/extra.toml\" %}\n",
        ),
        (
            "foo/include/extra.toml",
            "[[job]]\nname = \"FOO_EXTRA\"\nshedule = \"@daily\"\ncommand = \"y\"\n",
        ),
    ]);
    let e = install_render(&rata, "core/cfg/cron.toml").unwrap_err();
    let want = r#"error: work/cfg/cron.toml: TOML parse error at line 17, column 1
   |
17 | shedule = "@daily"
   | ^^^^^^^
unknown field `shedule`, expected one of `name`, `description`, `schedule`, ...
   = source: foo/include/extra.toml:3
   = included from foo/include/cron.toml:5
   = included from core/cfg/cron.toml:7"#;
    assert!(as_shown(&e, want), "{e}");
}

/// docs/rex/errors.md: "Raising an error", in a template.
#[test]
fn book_assert_in_a_template() {
    let text = "{%\n  const port = int(env(\"PORT\", \"8080\"));\n  assert(port > 1024, \"PORT must be above 1024\");\n%}\n";
    for (port, ok) in [("8080", true), ("80", false)] {
        let mut env = Env::new();
        env.register("env", move |_| Ok(Value::from(port)));
        let r = template::render_toml(&env, &Source::new("t.toml", text));
        match r {
            Ok(out) => assert!(ok, "{out}"),
            Err(e) => {
                assert!(!ok, "{e}");
                assert_eq!(e.code, "rex.user.assert");
                assert_eq!(e.message, "PORT must be above 1024");
            }
        }
    }
}

/// docs/rex/README.md: the example at the top.
#[test]
fn book_part_opener() {
    let text = r#"{%
  const base    = 9100;
  const workers = ["W1", "W2", "W3"];
  const port    = fn(i) { base + i };
%}
{% for [i, name] in enumerate(workers) %}
[[service]]
name  = "{{ name }}"
start = "${RATA}/bin/worker --id {{ lower(name) }} --port {{ port(i) }}"
{% end %}
"#;
    let out = template::render_toml(&Env::new(), &Source::new("t.toml", text)).unwrap();
    for (name, id, port) in [("W1", "w1", 9100), ("W2", "w2", 9101), ("W3", "w3", 9102)] {
        assert!(out.contains(&format!(
            "name  = \"{name}\"\nstart = \"${{RATA}}/bin/worker --id {id} --port {port}\"\n"
        )));
    }
    let c = crate::config::Config::parse(
        &format!("version = 1\n{out}"),
        std::path::Path::new("service.toml"),
    )
    .unwrap();
    assert_eq!(c.services.len(), 3);
}

/// docs/rex/templates.md: "Substitutions", whose comments say what each
/// line becomes, and "Blocks".
#[test]
fn book_substitutions_and_blocks() {
    let text = r#"{%
  const base = 8080;
  const name = "W1";
%}
port  = {{ base + 1 }}                     # port  = 8081
hosts = {{ split("a,b", ",") }}            # hosts = ["a", "b"]
db    = {{ {"host": "x", "port": 5432} }}  # db    = { host = "x", port = 5432 }
path  = "{{ rata.root }}/log"              # path  = "/opt/rata/log"
{{ "key-" + name }} = 1                    # key-W1 = 1
"#;
    let mut env = Env::new();
    let mut o = Object::new();
    o.insert("root".into(), Value::from("/opt/rata"));
    env.set("rata", Value::object(o));
    let out = template::render_toml(&env, &Source::new("t.toml", text)).unwrap();
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(lines[..4], ["", "", "", ""]);
    for l in &lines[4..] {
        let (value, comment) = l.rsplit_once(" # ").unwrap();
        assert_eq!(value.trim_end(), comment, "{out}");
    }

    let text = "{%\n  const base = 8080;          # comments work here\n  const port = fn(n) { base + n };\n%}\nport = {{ port(1) }}\n";
    let out = template::render_toml(&Env::new(), &Source::new("t.toml", text)).unwrap();
    assert_eq!(out, "\n\n\n\nport = 8081\n");
}

/// docs/rex/templates.md: "`if` and `for`".
#[test]
fn book_if_and_for() {
    let text = r#"{% const workers = ["W1", "W2"] %}
{% if os() == "windows" %}
[[service]]
name  = "WINHELPER"
start = "${RATA}/bin/winhelper"
{% elif os() == "macos" %}
[[service]]
name  = "MACHELPER"
start = "${RATA}/bin/machelper"
{% else %}
[[service]]
name  = "HELPER"
start = "${RATA}/bin/helper"
{% end %}

{% for [i, name] in enumerate(workers) %}
[[service]]
name  = "{{ name }}"
start = "${RATA}/bin/worker --port {{ 8080 + i }}"
{% end %}
"#;
    let out = template::render_toml(&Env::new(), &Source::new("t.toml", text)).unwrap();
    let c = crate::config::Config::parse(
        &format!("version = 1\n{out}"),
        std::path::Path::new("service.toml"),
    )
    .unwrap();
    let names: Vec<&str> = c.services.iter().map(|s| s.name.as_str()).collect();
    let helper = match std::env::consts::OS {
        "windows" => "WINHELPER",
        "macos" => "MACHELPER",
        _ => "HELPER",
    };
    assert_eq!(names, [helper, "W1", "W2"]);
    assert!(out.contains("start = \"${RATA}/bin/worker --port 8081\""));
}

/// The examples in the tables of docs/reference/rex-errors.md.
#[test]
fn book_error_code_tables() {
    check_err(&[
        // rex.syntax
        ("1 +", "rex.syntax.token"),
        ("a < b < c", "rex.syntax.token"),
        ("const f = fn(x) { x }; f(x = 1)", "rex.syntax.token"),
        ("\"abc", "rex.syntax.unclosed"),
        ("/* x", "rex.syntax.unclosed"),
        ("[1, 2", "rex.syntax.token"),
        ("0x", "rex.syntax.number"),
        ("012", "rex.syntax.number"),
        ("1e400", "rex.syntax.number"),
        (r#""\q""#, "rex.syntax.escape"),
        (r#"{"a": 1, "a": 2}"#, "rex.syntax.key"),
        ("const [...a, ...b] = [1]", "rex.syntax.pattern"),
        ("fn(a = 1, b) { a }", "rex.syntax.pattern"),
        ("const local = 1", "rex.syntax.reserved"),
        ("const include = 1", "rex.syntax.reserved"),
        // rex.name
        ("const port = 1; prot + 1", "rex.name.unknown"),
        ("{host: 1}", "rex.name.unknown"),
        ("const a = 1; const a = 2", "rex.name.duplicate"),
        ("const x = x + 1", "rex.name.uninitialized"),
        // rex.type
        ("\"api-\" + 1", "rex.type.operand"),
        ("-\"x\"", "rex.type.operand"),
        ("1 < \"2\"", "rex.type.operand"),
        ("1 ? 2 : 3", "rex.type.condition"),
        ("5(1)", "rex.type.call"),
        ("upper(5)", "rex.type.arguments"),
        (r#"[1, 2]["a"]"#, "rex.type.index"),
        (r#"{"a": 1}[0]"#, "rex.type.index"),
        (r#""abc"[0]"#, "rex.type.index"),
        ("5?.x", "rex.type.index"),
        ("{1: \"x\"}", "rex.type.key"),
        ("[...{}]", "rex.type.spread"),
        ("upper(...\"a\")", "rex.type.spread"),
        ("const [a] = {}", "rex.type.pattern"),
        ("const {} = []", "rex.type.pattern"),
        // rex.value
        (r#"{"a": 1}.b"#, "rex.value.key"),
        ("[1, 2][5]", "rex.value.index"),
        ("const [a, b] = [1, 2, 3]", "rex.value.pattern"),
        (r#"const {"a": x} = {"a": 1, "b": 2}"#, "rex.value.pattern"),
        (r#"const k = "a"; {k: 1, k: 2}"#, "rex.value.duplicate"),
        ("9223372036854775807 + 1", "rex.value.overflow"),
        ("1 / 0", "rex.value.division"),
        ("1 // 0", "rex.value.division"),
        ("1 % 0", "rex.value.division"),
        ("int(\"abc\")", "rex.value.convert"),
        ("bool(\"yes\")", "rex.value.convert"),
        ("int(nan)", "rex.value.convert"),
        ("floor(inf)", "rex.value.convert"),
        ("range(0, 5, 0)", "rex.value.argument"),
        ("split(\"s\", \"\")", "rex.value.argument"),
        ("repeat(\"s\", -1)", "rex.value.argument"),
        ("2 ** -1", "rex.value.argument"),
        ("re_test(\"a\", \"(\")", "rex.value.regex"),
        ("from_json(\"{\")", "rex.value.json"),
        ("to_json(nan)", "rex.value.json"),
        ("env(\"REX_TEST_SURELY_UNSET\")", "rex.value.env"),
        // rex.io
        ("glob(\"*.toml\")", "rex.io.disabled"),
        // rex.user
        ("error(\"set DB first\")", "rex.user.error"),
        ("const port = 80; assert(port > 1024)", "rex.user.assert"),
    ]);
    if !cfg!(windows) {
        check_err(&[("path_join(\"a\", \"/b\")", "rex.value.path")]);
    }
}
