//! The `parse_*` built-in functions and the built-in modules `io`, `network`, `path`, `json`
//! and `encoding`. Every program runs on the VM && on the interpreter, which must agree on
//! the output && on the exact error.

use argon::{ArgonError, ErrorKind};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

fn run(source: &str) -> String {
    let vm = argon::run_source(source);
    let interpreted = argon::interpret_source(source);
    assert_eq!(vm, interpreted, "VM && interpreter disagree on:\n{source}");
    vm.unwrap_or_else(|e| panic!("program failed: {e}\n{source}")).trim_end().to_string()
}

fn fail(source: &str) -> ArgonError {
    let vm = argon::run_source(source).expect_err("expected an error");
    let interpreted = argon::interpret_source(source).expect_err("expected an error");
    assert_eq!(vm, interpreted, "VM && interpreter report different errors on:\n{source}");
    vm
}

fn lines(source: &str) -> Vec<String> {
    run(source).lines().map(str::to_string).collect()
}

/// Runs a program once per backend, each time on a fresh scratch directory.
fn run_in_scratch(build: impl Fn(&Scratch) -> String) -> String {
    let first = Scratch::new();
    let vm = argon::run_source(&build(&first));
    let second = Scratch::new();
    let interpreted = argon::interpret_source(&build(&second));
    assert_eq!(vm, interpreted, "VM and interpreter disagree");
    vm.unwrap_or_else(|e| panic!("program failed: {e}")).trim_end().to_string()
}

/// A failing program on one scratch directory for both backends (the messages name paths).
fn fail_in_scratch(build: impl Fn(&Scratch) -> String) -> ArgonError {
    let dir = Scratch::new();
    let source = build(&dir);
    fail(&source)
}

/// Like `fail`, but `127.0.0.1:12345` counts as `127.0.0.1:PORT`: every run gets new ports.
fn fail_masked(source: &str) -> ArgonError {
    fn mask(message: &str) -> String {
        let mut out = String::new();
        let mut rest = message;
        while let Some(index) = rest.find("127.0.0.1:") {
            let (head, tail) = rest.split_at(index + "127.0.0.1:".len());
            out.push_str(head);
            out.push_str("PORT");
            rest = tail.trim_start_matches(|c: char| c.is_ascii_digit());
        }
        out.push_str(rest);
        out
    }
    let mut vm = argon::run_source(source).expect_err("expected an error");
    let mut interpreted = argon::interpret_source(source).expect_err("expected an error");
    vm.message = mask(&vm.message);
    interpreted.message = mask(&interpreted.message);
    assert_eq!(vm, interpreted, "VM && interpreter report different errors on:\n{source}");
    vm
}

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Scratch {
        static COUNTER: AtomicUsize = AtomicUsize::new(0);
        let id = COUNTER.fetch_add(1, Ordering::SeqCst);
        let dir = std::env::temp_dir().join(format!("argon-stdlib-{}-{id}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Scratch(dir)
    }

    fn path(&self, name: &str) -> String {
        self.0.join(name).to_string_lossy().replace('\\', "/")
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

// ------------------------------------------------------------------ parse_int and friends

#[test]
fn parse_int_reads_decimal_text() {
    assert_eq!(
        lines("outln(parse_int(\"42\"), parse_int(\"  -7 \"), parse_int(\"+5\"), parse_int(\"1_000\"))\n"),
        ["42 -7 5 1000"]
    );
    assert_eq!(
        run("outln(parse_int(\"9223372036854775807\"), parse_int(\"-9223372036854775808\"))\n"),
        "9223372036854775807 -9223372036854775808"
    );
}

#[test]
fn parse_int_reads_other_bases() {
    assert_eq!(
        run("outln(parse_int(\"ff\", 16), parse_int(\"FF\", 16), parse_int(\"0xff\", 16), parse_int(\"-0x10\", 16))\n"),
        "255 255 255 -16"
    );
    assert_eq!(
        run("outln(parse_int(\"1010\", 2), parse_int(\"0b11\", 2), parse_int(\"0o17\", 8), parse_int(\"zz\", 36))\n"),
        "10 3 15 1295"
    );
}

#[test]
fn parse_int_rejects_bad_text_with_a_reason() {
    for (text, radix, fragment) in [
        ("", 10, "the text is empty"),
        ("   ", 10, "the text is empty"),
        ("12x", 10, "'x' is not a digit in base 10"),
        ("-", 10, "there are no digits"),
        ("1__0", 10, "'_' is only allowed between two digits"),
        ("_1", 10, "'_' is only allowed between two digits"),
        ("1.5", 10, "'.' is not a digit"),
        ("9223372036854775808", 10, "does not fit in an Int"),
        ("-9223372036854775809", 10, "does not fit in an Int"),
        ("1".repeat(60).leak(), 10, "does not fit in an Int"),
        ("8", 8, "'8' is not a digit in base 8"),
    ] {
        let e = fail(&format!("parse_int({text:?}, {radix})\n"));
        assert_eq!(e.kind, ErrorKind::InvalidConversion, "{text:?}");
        assert!(e.message.contains(fragment), "{text:?}: {e}");
    }
    let e = fail("parse_int(\"10\", 1)\n");
    assert_eq!(e.kind, ErrorKind::InvalidArgument);
    assert!(e.message.contains("between 2 and 36"), "{e}");
    let e = fail("parse_int(\"10\", 37)\n");
    assert_eq!(e.kind, ErrorKind::InvalidArgument);
}

#[test]
fn parse_float_reads_decimal_notation() {
    assert_eq!(
        run("outln(parse_float(\"3.5\"), parse_float(\" -0.25 \"), parse_float(\".5\"), parse_float(\"1e3\"), parse_float(\"2E-2\"), parse_float(\"7\"), parse_float(\"1_0.5\"))\n"),
        "3.5 -0.25 0.5 1000.0 0.02 7.0 10.5"
    );
    for (text, fragment) in [
        ("", "the text is empty"),
        ("abc", "not a decimal number"),
        ("nan", "'inf' and 'nan' are not accepted"),
        ("inf", "'inf' and 'nan' are not accepted"),
        ("-Infinity", "'inf' and 'nan' are not accepted"),
        ("1e999", "out of range"),
        ("1._5", "'_' is only allowed between two digits"),
        ("1,5", "not a decimal number"),
    ] {
        let e = fail(&format!("parse_float({text:?})\n"));
        assert_eq!(e.kind, ErrorKind::InvalidConversion, "{text:?}");
        assert!(e.message.contains(fragment), "{text:?}: {e}");
    }
}

#[test]
fn parse_bool_and_parse_number() {
    assert_eq!(
        run("outln(parse_bool(\"true\"), parse_bool(\" FALSE \"), parse_bool(\"Yes\"), parse_bool(\"off\"), parse_bool(\"1\"), parse_bool(\"0\"))\n"),
        "true false true false true false"
    );
    let e = fail("parse_bool(\"maybe\")\n");
    assert_eq!(e.kind, ErrorKind::InvalidConversion);
    assert!(e.message.contains("expected true, false"), "{e}");

    assert_eq!(
        run("outln(parse_number(\"12\"), parse_number(\"-3.5\"), parse_number(\"1e2\"), parse_number(\"99999999999999999999\"))\n"),
        "12 -3.5 100.0 1e20"
    );
    assert_eq!(
        run("outln(typeof(parse_number(\"12\")), typeof(parse_number(\"12.0\")))\n"),
        "Int Float"
    );
    let e = fail("parse_number(\"12abc\")\n");
    assert_eq!(e.kind, ErrorKind::InvalidConversion);
    assert!(e.message.contains("as a number"), "{e}");
}

#[test]
fn parse_results_have_static_types() {
    // `parse_int` is an Int, so it can be used where an Int is declared.
    assert_eq!(
        run("let a: Int = parse_int(\"4\")\nlet b: Float = parse_float(\"1.5\")\nlet c: Bool = parse_bool(\"yes\")\noutln(a + 1, b * 2, !c)\n"),
        "5 3.0 false"
    );
}

#[test]
fn parse_functions_check_their_calls() {
    let e = fail("parse_int(5)\n");
    assert_eq!(e.kind, ErrorKind::TypeMismatch);
    assert!(e.message.contains("argument 1 of 'parse_int' must be a String"), "{e}");
    let e = fail("parse_int(\"5\", \"x\")\n");
    assert!(e.message.contains("argument 2 of 'parse_int' must be an Int"), "{e}");
    let e = fail("parse_int(\"5\", 10, 3)\n");
    assert_eq!(e.kind, ErrorKind::InvalidCall);
    assert!(e.message.contains("1 to 2 arguments"), "{e}");
    let e = fail("parse_float()\n");
    assert_eq!(e.kind, ErrorKind::InvalidCall);
    // A value whose type is only known at run time is checked at run time.
    let e = fail("let x: Any = 5\nparse_bool(x)\n");
    assert_eq!(e.kind, ErrorKind::TypeMismatch);
}

#[test]
fn parse_errors_are_recoverable_and_names_can_be_shadowed() {
    assert_eq!(
        lines(
            "contain { parse_int(\"x\") } recover ValueError as e { outln(e.type, e.code) }\n\
             let parse_int = fn(s) { return 1 }\n\
             outln(parse_int(\"zzz\"))\n"
        ),
        ["ValueError INVALID_CONVERSION", "1"]
    );
}

// ------------------------------------------------------------------ path

#[test]
fn path_functions_split_and_join() {
    assert_eq!(
        lines(
            "import path\n\
             outln(path.join(\"a/b\", \"c.txt\"), path.join(\"a\", \"/abs\"), path.join_all([\"x\", \"y\", \"z.md\"]))\n\
             outln(path.basename(\"/x/y/z.tar.gz\"), path.dirname(\"/x/y/z.tar.gz\"), path.stem(\"z.tar.gz\"), path.extension(\"z.tar.gz\"))\n\
             outln(path.dirname(\"file\") == \"\", path.dirname(\"/\"), path.extension(\"Makefile\") == \"\", path.basename(\"/\") == \"\")\n\
             outln(path.with_extension(\"a/b.txt\", \"md\"), path.with_extension(\"a/b.txt\", \"\"), path.with_extension(\"a/b\", \".rs\"))\n\
             outln(path.split(\"/usr/lib/x\"), path.split(\"rel/p\"), path.is_absolute(\"/a\"), path.is_absolute(\"a\"))\n"
        ),
        [
            "a/b/c.txt /abs x/y/z.md",
            "z.tar.gz /x/y z.tar gz",
            "true / true true",
            "a/b.md a/b a/b.rs",
            "[\"/\", \"usr\", \"lib\", \"x\"] [\"rel\", \"p\"] true false"
        ]
    );
}

#[test]
fn path_normalize_and_absolute() {
    assert_eq!(
        lines(
            "from path import normalize, absolute, is_absolute\n\
             outln(normalize(\"a/./b/../../c/../d\"), normalize(\"/../a\"), normalize(\"../../a/b/..\"), normalize(\"./\"), normalize(\"a//b\"))\n\
             outln(is_absolute(absolute(\"x/../y\")), absolute(\"/a/./b/..\"))\n"
        ),
        ["d /a ../../a . a/b", "true /a"]
    );
    let e = fail("import path\npath.join_all([\"a\", 1])\n");
    assert_eq!(e.kind, ErrorKind::InvalidArgument);
    assert!(e.message.contains("element 1 must be a String"), "{e}");
    let e = fail("import path\npath.with_extension(\"a\", \"x/y\")\n");
    assert_eq!(e.kind, ErrorKind::InvalidArgument);
}

// ------------------------------------------------------------------ encoding

#[test]
fn encoding_text_round_trips() {
    assert_eq!(
        lines(
            "import encoding\n\
             outln(encoding.base64_encode(\"Hello, World!\"), encoding.base64_encode(\"\"), encoding.base64_encode(\"a\"), encoding.base64_encode(\"ab\"), encoding.base64_encode(\"é\"))\n\
             outln(encoding.base64_decode(\"SGVsbG8sIFdvcmxkIQ==\"), encoding.base64_decode(\" w6k= \"), encoding.base64_decode(\"YQ==\"))\n\
             outln(encoding.hex_encode(\"Hi é\"), encoding.hex_decode(\"4869\"), encoding.hex_decode(\"48 69\".replace(\" \", \"\")))\n\
             outln(encoding.url_encode(\"a b&c=d/é~-_.\"), encoding.url_decode(\"a%20b%26c%3Dd%2F%C3%A9+x\"))\n"
        ),
        [
            "SGVsbG8sIFdvcmxkIQ==  YQ== YWI= w6k=",
            "Hello, World! é a",
            "486920c3a9 Hi Hi",
            "a%20b%26c%3Dd%2F%C3%A9~-_. a b&c=d/é+x"
        ]
    );
}

#[test]
fn encoding_bytes_round_trip() {
    assert_eq!(
        lines(
            "import encoding\n\
             outln(encoding.to_bytes(\"Aé\"), encoding.from_bytes([72, 105]), encoding.bytes_to_hex([0, 255, 16]), encoding.hex_to_bytes(\"00FF10\"))\n\
             outln(encoding.bytes_to_base64([1, 2, 3, 4]), encoding.base64_to_bytes(\"AQIDBA==\"), encoding.bytes_to_base64([]))\n"
        ),
        ["[65, 195, 169] Hi 00ff10 [0, 255, 16]", "AQIDBA== [1, 2, 3, 4]"]
    );
}

#[test]
fn encoding_rejects_malformed_input() {
    for (call, fragment) in [
        ("base64_decode(\"abc\")", "not a multiple of 4"),
        ("base64_decode(\"ab!d\")", "'!' is not a base64 character"),
        ("base64_decode(\"=abc\")", "'=' is not a base64 character"),
        ("base64_decode(\"YQ==YQ==\")", "misplaced '='"),
        ("base64_decode(\"gA==\")", "not valid UTF-8"),
        ("hex_decode(\"abc\")", "is odd"),
        ("hex_decode(\"zz\")", "'z' is not a hex digit"),
        ("hex_decode(\"ff\")", "not valid UTF-8"),
        ("url_decode(\"%zz\")", "not followed by two hex digits"),
        ("url_decode(\"abc%4\")", "not followed by two hex digits"),
        ("url_decode(\"%FF\")", "not valid UTF-8"),
        ("from_bytes([300])", "not a byte"),
        ("from_bytes([-1])", "not a byte"),
        ("from_bytes([\"a\"])", "must be an Int from 0 to 255"),
    ] {
        let e = fail(&format!("import encoding\nencoding.{call}\n"));
        assert!(
            matches!(e.kind, ErrorKind::InvalidConversion | ErrorKind::InvalidArgument),
            "{call}: {e}"
        );
        assert!(e.message.contains(fragment), "{call}: {e}");
    }
}

// ------------------------------------------------------------------ json

#[test]
fn json_parse_builds_values() {
    assert_eq!(
        lines(
            "import json\n\
             let doc = json.parse(\"{\\\"name\\\": \\\"Ada\\\", \\\"age\\\": 36, \\\"pi\\\": 3.5, \\\"ok\\\": true, \\\"none\\\": null, \\\"tags\\\": [\\\"a\\\", 2], \\\"in\\\": {\\\"x\\\": -0}}\")\n\
             outln(doc[\"name\"], doc[\"age\"], doc[\"pi\"], doc[\"ok\"], doc[\"none\"], doc[\"tags\"], doc[\"in\"][\"x\"])\n\
             outln(typeof(doc[\"age\"]), typeof(doc[\"pi\"]), doc.length, doc.contains(\"ok\"), doc.keys())\n"
        ),
        [
            "Ada 36 3.5 true null [\"a\", 2] 0",
            "Int Float 7 true [\"name\", \"age\", \"pi\", \"ok\", \"none\", \"tags\", \"in\"]"
        ]
    );
}

#[test]
fn json_parse_numbers_strings_and_whitespace() {
    assert_eq!(
        lines(
            "import json\n\
             outln(json.parse(\" [ 1 , 2.0 , 1e2 , -5 , 12345678901234567890 ] \"))\n\
             outln(json.parse(\"\\\"a\\\\n\\\\t\\\\\\\"\\\\u00e9\\\\ud83d\\\\ude00\\\\/\\\"\"))\n\
             outln(json.parse(\"true\"), json.parse(\"null\"), json.parse(\"7\"))\n"
        ),
        ["[1, 2.0, 100.0, -5, 1.2345678901234567e19]", "a", "\t\"é😀/", "true null 7"]
    );
    // Repeated keys: the last one wins.
    assert_eq!(
        run("import json\nlet m = json.parse(\"{\\\"a\\\": 1, \\\"a\\\": 2}\")\noutln(m[\"a\"], m.length)\n"),
        "2 1"
    );
}

#[test]
fn json_parse_errors_have_positions() {
    for (text, fragment) in [
        ("", "line 1, column 1: unexpected end of the text"),
        ("{\"a\": 1,}", "line 1, column 9: unexpected character '}', expected a String key"),
        ("[1, 2", "line 1, column 6: unexpected end of the text, expected ',' or ']'"),
        ("[1,]", "line 1, column 4: unexpected character ']'"),
        ("[1]\nx", "line 2, column 1: unexpected character 'x' after the end of the value"),
        ("{\"a\" 1}", "expected ':'"),
        ("'a'", "unexpected character '\\''"),
        ("01", "after the end of the value"),
        ("1.", "a digit must follow the decimal point"),
        ("1e", "a digit must follow the exponent"),
        ("-", "a number needs a digit"),
        ("1e999", "out of range"),
        ("NaN", "unexpected character 'N'"),
        ("\"abc", "the String is not closed"),
        ("\"a\\q\"", "invalid escape sequence"),
        ("\"\\ud800\"", "high surrogate"),
        ("\"\\udc00\"", "low surrogate"),
        ("\"\\u12\"", "four hex digits"),
        ("\"a\nb\"", "control character"),
        ("tru", "unexpected character 't'"),
        ("[] // c", "after the end of the value"),
    ] {
        let source = format!("import json\njson.parse({text:?})\n");
        let e = fail(&source);
        assert_eq!(e.kind, ErrorKind::InvalidConversion, "{text:?}");
        assert!(e.message.contains(fragment), "{text:?}: {e}");
    }
    assert_eq!(run("import json\noutln(json.valid(\"[1]\"), json.valid(\"[1,]\"), json.valid(\"\"))\n"), "true false false");
}

#[test]
fn json_nesting_is_limited() {
    let deep = "[".repeat(300) + &"]".repeat(300);
    let e = fail(&format!("import json\njson.parse({deep:?})\n"));
    assert!(e.message.contains("deeper than 256"), "{e}");
    let ok = "[".repeat(200) + &"]".repeat(200);
    run(&format!("import json\njson.parse({ok:?})\n"));
    // A value that contains itself is stopped by the same limit.
    let e = fail("import json\nlet a = [1]\na.push(a)\njson.stringify(a)\n");
    assert!(e.message.contains("deeper than 256"), "{e}");
}

#[test]
fn json_stringify_and_pretty() {
    assert_eq!(
        lines(
            "import json\n\
             let m: Map of String, Int = { \"b\": 2, \"a\": 1 }\n\
             outln(json.stringify(m), json.stringify([1, 2.5, \"x\\\"y\\n\", true, null]))\n\
             outln(json.stringify(\"é\\t\\u{1}\"), json.stringify(3), json.stringify(2.0), json.stringify([]))\n\
             let k: Map of Int, Bool = { 1: true }\n\
             outln(json.stringify(k))\n\
             outln(json.pretty({ \"a\": [1, [2]], \"b\": { \"c\": null } }))\n\
             outln(json.pretty([1, 2], 4))\n\
             outln(json.pretty([1, 2], 0))\n"
        ),
        vec![
            "{\"b\":2,\"a\":1} [1,2.5,\"x\\\"y\\n\",true,null]",
            "\"é\\t\\u0001\" 3 2.0 []",
            "{\"1\":true}",
            "{",
            "  \"a\": [",
            "    1,",
            "    [",
            "      2",
            "    ]",
            "  ],",
            "  \"b\": {",
            "    \"c\": null",
            "  }",
            "}",
            "[",
            "    1,",
            "    2",
            "]",
            "[",
            "1,",
            "2",
            "]"
        ]
    );
}

#[test]
fn json_round_trips_and_handles_structs() {
    assert_eq!(
        lines(
            "import json\n\
             struct Point { x: Int, y: Float, label: String }\n\
             outln(json.stringify(Point(1, 2.5, \"p\")))\n\
             let text = \"{\\\"a\\\":[1,2,{\\\"b\\\":\\\"c\\\"}],\\\"d\\\":null}\"\n\
             outln(json.stringify(json.parse(text)) == text)\n"
        ),
        ["{\"x\":1,\"y\":2.5,\"label\":\"p\"}", "true"]
    );
}

#[test]
fn json_rejects_values_without_a_json_form() {
    for value in ["1.0 / 0.0", "fn(x) { return x }", "sqrt(2) * 1e308 * 1e308"] {
        let e = fail(&format!("import json\njson.stringify({value})\n"));
        assert!(
            matches!(e.kind, ErrorKind::DivisionByZero | ErrorKind::InvalidConversion),
            "{value}: {e}"
        );
    }
    let e = fail("import json\nenum Color { Red, Green }\njson.stringify(Color.Red)\n");
    assert_eq!(e.kind, ErrorKind::InvalidConversion);
    assert!(e.message.contains("enum value"), "{e}");
    let e = fail("import json\njson.pretty([1], 17)\n");
    assert_eq!(e.kind, ErrorKind::InvalidArgument);
    assert!(e.message.contains("between 0 and 16"), "{e}");
}

#[test]
fn json_load_and_save() {
    let output = run_in_scratch(|dir| {
        let file = dir.path("data.json");
        format!(
            "import json\n\
             let m: Map of String, Int = {{ \"n\": 5 }}\n\
             json.save({file:?}, [m, \"text\", 1.5])\n\
             let back = json.load({file:?})\n\
             outln(back[0][\"n\"], back[1], back[2])\n\
             outln(json.stringify(back))\n"
        )
    });
    assert_eq!(output, "5 text 1.5\n[{\"n\":5},\"text\",1.5]");

    let e = fail_in_scratch(|dir| {
        let file = dir.path("bad.json");
        std::fs::write(&file, "{\"a\": }").unwrap();
        format!("import json\njson.load({file:?})\n")
    });
    assert_eq!(e.kind, ErrorKind::InvalidConversion);
    assert!(e.message.contains("bad.json") && e.message.contains("line 1, column 7"), "{e}");
    let e = fail_in_scratch(|dir| format!("import json\njson.load({:?})\n", dir.path("missing.json")));
    assert_eq!(e.kind, ErrorKind::FileNotFound);
}

// ------------------------------------------------------------------ io

#[test]
fn io_handles_read_write_and_seek() {
    let output = run_in_scratch(|dir| {
        let file = dir.path("a.txt");
        format!(
            "import io\n\
             let w = io.open({file:?}, \"w\")\n\
             outln(io.write(w, \"héllo\\n\"), io.write_line(w, \"second\"), io.write_chunk(w, [51, 10]))\n\
             io.close(w)\n\
             let r = io.open({file:?})\n\
             outln(io.read(r, 2), io.tell(r), io.read_line(r), io.read_line(r), io.eof(r))\n\
             outln(io.read_line(r), io.read_line(r), io.eof(r))\n\
             outln(io.seek(r, 0), io.read_chunk(r, 3), io.seek(r, -2, \"end\"), io.seek(r, 1, \"current\"), io.read_all(r) == \"\")\n\
             outln(io.seek(r, 1), io.read(r, 1), io.size(r))\n\
             io.close(r)\n"
        )
    });
    assert_eq!(
        output,
        [
            "7 7 2",
            "hé 3 llo second false",
            "3 null true",
            "0 [104, 195, 169] 14 15 false",
            "1 é 16"
        ]
        .join("\n")
    );
}

#[test]
fn io_modes() {
    let output = run_in_scratch(|dir| {
        let file = dir.path("m.txt");
        format!(
            "import io\n\
             let a = io.open({file:?}, \"a\")\n\
             io.write(a, \"one\\n\")\n\
             io.close(a)\n\
             let b = io.open({file:?}, \"a+\")\n\
             io.write(b, \"two\\n\")\n\
             io.seek(b, 0)\n\
             outln(io.read_all(b) == \"one\\ntwo\\n\")\n\
             io.close(b)\n\
             let p = io.open({file:?}, \"r+\")\n\
             io.seek(p, 0, \"end\")\n\
             io.write(p, \"tail\\n\")\n\
             io.seek(p, 0)\n\
             outln(io.read_line(p))\n\
             io.write(p, \"X\")\n\
             io.close(p)\n\
             outln(io.read_lines({file:?}))\n\
             let t = io.open({file:?}, \"w+\")\n\
             outln(io.size(t), io.eof(t))\n\
             io.write(t, \"fresh\")\n\
             io.seek(t, 0)\n\
             outln(io.read_all(t))\n\
             io.close(t)\n"
        )
    });
    assert_eq!(output, "true\none\n[\"one\", \"Xwo\", \"tail\"]\n0 true\nfresh");
}

#[test]
fn io_handle_errors() {
    let e = fail_in_scratch(|dir| {
        let file = dir.path("r.txt");
        std::fs::write(&file, "x").unwrap();
        format!("import io\nlet h = io.open({file:?})\nio.write(h, \"y\")\n")
    });
    assert_eq!(e.kind, ErrorKind::FileError);
    assert!(e.message.contains("opened for reading only"), "{e}");
    let e = fail_in_scratch(|dir| {
        let file = dir.path("w.txt");
        format!("import io\nlet h = io.open({file:?}, \"w\")\nio.read_line(h)\n")
    });
    assert!(e.message.contains("opened for writing only"), "{e}");
    let e = fail_in_scratch(|dir| format!("import io\nio.open({:?})\n", dir.path("missing")));
    assert_eq!(e.kind, ErrorKind::FileNotFound);
    let e = fail_in_scratch(|dir| format!("import io\nio.open({:?})\n", dir.path("")));
    assert_eq!(e.kind, ErrorKind::FileError);
    assert!(e.message.contains("is a directory") || e.message.contains("Is a directory"), "{e}");
    let e = fail("import io\nio.open(\"x\", \"rw\")\n");
    assert_eq!(e.kind, ErrorKind::InvalidArgument);
    let e = fail("import io\nio.read(12, 1)\n");
    assert_eq!(e.kind, ErrorKind::InvalidArgument);
    assert!(e.message.contains("not an open file handle"), "{e}");
    let e = fail_in_scratch(|dir| {
        let file = dir.path("c.txt");
        format!("import io\nlet h = io.open({file:?}, \"w\")\nio.close(h)\nio.close(h)\n")
    });
    assert!(e.message.contains("already closed"), "{e}");
    let e = fail_in_scratch(|dir| {
        let file = dir.path("s.txt");
        format!("import io\nlet h = io.open({file:?}, \"w\")\nio.seek(h, -1)\n")
    });
    assert_eq!(e.kind, ErrorKind::InvalidArgument);
    let e = fail_in_scratch(|dir| {
        let file = dir.path("s.txt");
        std::fs::write(&file, [0xFFu8, 0xFE]).unwrap();
        format!("import io\nlet h = io.open({file:?})\nio.read_all(h)\n")
    });
    assert_eq!(e.kind, ErrorKind::FileError);
    assert!(e.message.contains("not valid UTF-8"), "{e}");
}

#[test]
fn io_whole_file_helpers() {
    let output = run_in_scratch(|dir| {
        let (b, c, e) = (dir.path("b.txt"), dir.path("c.bin"), dir.path("e.txt"));
        std::fs::write(dir.path("crlf.txt"), "one\r\ntwo\r\n\r\nlast").unwrap();
        let crlf = dir.path("crlf.txt");
        format!(
            "import io\n\
             io.write_lines({b:?}, [\"one\", \"two\"])\n\
             io.append_lines({b:?}, [\"three\"])\n\
             outln(io.read_lines({b:?}), io.read_lines({crlf:?}))\n\
             io.write_bytes({c:?}, [0, 1, 2, 255])\n\
             io.append_bytes({c:?}, [7])\n\
             outln(io.read_bytes({c:?}), io.copy({b:?}, {e:?}), io.read_lines({e:?}))\n\
             io.truncate({b:?}, 3)\n\
             outln(io.read_lines({b:?}), io.is_file({b:?}), io.is_dir({b:?}), io.is_file({b:?} + \"x\"), io.is_symlink({b:?}))\n\
             io.rename({e:?}, {e:?} + \".moved\")\n\
             outln(io.is_file({e:?}), io.is_file({e:?} + \".moved\"))\n\
             io.touch({e:?})\n\
             outln(io.size(io.open({e:?})), io.modified({e:?}) > 1.0e9)\n"
        )
    });
    assert_eq!(
        output,
        [
            "[\"one\", \"two\", \"three\"] [\"one\", \"two\", \"\", \"last\"]",
            "[0, 1, 2, 255, 7] 14 [\"one\", \"two\", \"three\"]",
            "[\"one\"] true false false false",
            "false true",
            "0 true"
        ]
        .join("\n")
    );
}

#[test]
fn io_walk_and_remove_tree() {
    let output = run_in_scratch(|dir| {
        let root = dir.path("");
        let (deep, top) = (dir.path("sub/deep"), dir.path("top.txt"));
        format!(
            "import io\nimport os\n\
             os.create_dir({deep:?})\n\
             io.write_lines({top:?}, [\"t\"])\n\
             io.write_lines({deep:?} + \"/z.txt\", [\"z\"])\n\
             io.write_lines({root:?} + \"/sub/s.txt\", [\"s\"])\n\
             outln(io.walk({root:?}))\n\
             io.remove_tree({root:?} + \"/sub\")\n\
             io.remove_tree({top:?})\n\
             outln(io.walk({root:?}), io.temp_dir() != \"\")\n"
        )
    });
    assert_eq!(
        output,
        "[\"sub/\", \"sub/deep/\", \"sub/deep/z.txt\", \"sub/s.txt\", \"top.txt\"]\n[] true"
    );
    let e = fail("import io\nio.remove_tree(\"\")\n");
    assert_eq!(e.kind, ErrorKind::InvalidArgument);
    let e = fail("import io\nio.remove_tree(\"/\")\n");
    assert!(e.message.contains("file system root"), "{e}");
    let e = fail_in_scratch(|dir| format!("import io\nio.walk({:?})\n", dir.path("nodir")));
    assert_eq!(e.kind, ErrorKind::FileNotFound);
    let e = fail_in_scratch(|dir| format!("import io\nio.remove_tree({:?})\n", dir.path("nothing")));
    assert_eq!(e.kind, ErrorKind::FileNotFound);
    let e = fail_in_scratch(|dir| format!("import io\nio.write_lines({:?}, [1])\n", dir.path("x")));
    assert_eq!(e.kind, ErrorKind::InvalidArgument);
}

// ------------------------------------------------------------------ network

/// A small HTTP server on a thread; it lives until the test process ends.
fn http_server() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            std::thread::spawn(move || {
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut request_line = String::new();
                if reader.read_line(&mut request_line).unwrap_or(0) == 0 {
                    return;
                }
                let mut length = 0usize;
                let mut content_type = String::new();
                loop {
                    let mut header = String::new();
                    reader.read_line(&mut header).unwrap();
                    if header.trim().is_empty() {
                        break;
                    }
                    let lower = header.to_ascii_lowercase();
                    if let Some(value) = lower.strip_prefix("content-length:") {
                        length = value.trim().parse().unwrap();
                    }
                    if lower.starts_with("content-type:") {
                        content_type = header["content-type:".len()..].trim().to_string();
                    }
                }
                let mut body = vec![0; length];
                reader.read_exact(&mut body).unwrap();
                let body = String::from_utf8(body).unwrap();
                let target = request_line.split(' ').nth(1).unwrap_or("/").to_string();
                let method = request_line.split(' ').next().unwrap_or("").to_string();
                let plain = |status: &str, text: &str| {
                    format!("HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{text}", text.len())
                };
                let response = match (method.as_str(), target.as_str()) {
                    ("GET", "/hello") => plain("200 OK", "héllo"),
                    ("GET", t) if t.starts_with("/echo?") => plain("200 OK", &t["/echo?".len()..]),
                    ("GET", "/redirect") => "HTTP/1.1 302 Found\r\nLocation: /hello\r\nContent-Length: 0\r\n\r\n".to_string(),
                    ("GET", "/loop") => "HTTP/1.1 302 Found\r\nLocation: /loop\r\nContent-Length: 0\r\n\r\n".to_string(),
                    ("GET", "/chunked") => "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n7\r\nHello, \r\n5\r\nworld\r\n0\r\n\r\n".to_string(),
                    ("GET", "/until-close") => "HTTP/1.1 200 OK\r\nConnection: close\r\n\r\nno length".to_string(),
                    ("GET", "/empty") => "HTTP/1.1 204 No Content\r\n\r\n".to_string(),
                    ("GET", "/short") => "HTTP/1.1 200 OK\r\nContent-Length: 50\r\n\r\ntoo short".to_string(),
                    ("GET", "/garbage") => "this is not http\r\n\r\n".to_string(),
                    ("POST", "/post") => plain("200 OK", &format!("{content_type}|{body}")),
                    _ => plain("404 Not Found", "missing"),
                };
                let _ = stream.write_all(response.as_bytes());
            });
        }
    });
    port
}

#[test]
fn network_http_requests() {
    let port = http_server();
    let base = format!("http://127.0.0.1:{port}");
    assert_eq!(
        lines(&format!(
            "import network\n\
             let base = {base:?}\n\
             outln(network.http_get(base + \"/hello\"))\n\
             outln(network.http_get(base + \"/echo?a=1&b=2\"), network.http_get(base + \"/redirect\"))\n\
             outln(network.http_get(base + \"/chunked\"), network.http_get(base + \"/until-close\", 5), network.http_get(base + \"/empty\") == \"\")\n\
             outln(network.http_post(base + \"/post\", \"x=1\", \"application/x-www-form-urlencoded\"))\n\
             outln(network.http_post(base + \"/post\", \"plain é\"))\n"
        )),
        [
            "héllo",
            "a=1&b=2 héllo",
            "Hello, world no length true",
            "application/x-www-form-urlencoded|x=1",
            "text/plain; charset=utf-8|plain é"
        ]
    );
}

#[test]
fn network_http_errors() {
    let port = http_server();
    let base = format!("http://127.0.0.1:{port}");
    let e = fail(&format!("import network\nnetwork.http_get({:?})\n", format!("{base}/nothing")));
    assert_eq!(e.kind, ErrorKind::NetworkError);
    assert!(e.message.starts_with("HTTP 404 Not Found: GET http://127.0.0.1:"), "{e}");
    let e = fail(&format!("import network\nnetwork.http_get({:?})\n", format!("{base}/loop")));
    assert_eq!(e.kind, ErrorKind::NetworkError);
    assert!(e.message.contains("more than 5 redirects"), "{e}");
    let e = fail(&format!("import network\nnetwork.http_get({:?})\n", format!("{base}/short")));
    assert!(e.message.contains("ended after 9 of 50 bytes"), "{e}");
    let e = fail(&format!("import network\nnetwork.http_get({:?})\n", format!("{base}/garbage")));
    assert!(e.message.contains("did not answer with HTTP"), "{e}");
    let e = fail("import network\nnetwork.http_get(\"https://example.com/\")\n");
    assert_eq!(e.kind, ErrorKind::NetworkError);
    assert!(e.message.contains("no TLS"), "{e}");
    for (url, kind) in [
        ("ftp://example.com", ErrorKind::InvalidArgument),
        ("example.com", ErrorKind::InvalidArgument),
        ("http://", ErrorKind::InvalidArgument),
        ("http://host:99999/", ErrorKind::InvalidArgument),
        ("http://user:pw@host/", ErrorKind::InvalidArgument),
    ] {
        let e = fail(&format!("import network\nnetwork.http_get({url:?})\n"));
        assert_eq!(e.kind, kind, "{url}: {e}");
    }
    // Nothing listens on this port: the connection is refused (not a hang).
    let closed = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let e = fail_masked(&format!("import network\nnetwork.http_get(\"http://127.0.0.1:{closed}/\")\n"));
    assert_eq!(e.kind, ErrorKind::NetworkError);
    assert!(e.message.contains("cannot connect to"), "{e}");
    let e = fail(&format!("import network\nnetwork.http_get(\"http://127.0.0.1:{closed}/\", 0)\n"));
    assert_eq!(e.kind, ErrorKind::InvalidArgument);
}

#[test]
fn network_tcp_loopback() {
    assert_eq!(
        lines(
            "import network\n\
             let server = network.tcp_listen(\"127.0.0.1\", 0)\n\
             let port = network.local_port(server)\n\
             let client = network.tcp_connect(\"127.0.0.1\", port)\n\
             let peer = network.tcp_accept(server)\n\
             outln(port > 0, network.peer_address(client) == \"127.0.0.1:\" + str(port))\n\
             outln(network.send(client, \"héllo\\nsecond\\r\\nrest\"))\n\
             outln(network.receive_line(peer), network.receive_line(peer), network.receive(peer, 4))\n\
             network.send(peer, \"é\")\n\
             outln(network.receive(client, 1))\n\
             network.send_bytes(client, [1, 2, 3])\n\
             outln(network.receive_bytes(peer, 10))\n\
             network.close(client)\n\
             outln(network.receive(peer) == \"\", network.receive_line(peer), network.receive_bytes(peer))\n\
             network.close(peer)\n\
             network.close(server)\n\
             outln(network.port_open(\"127.0.0.1\", port, 0.5))\n"
        ),
        [
            "true true",
            "19",
            "héllo second rest",
            "é",
            "[1, 2, 3]",
            "true null []",
            "false"
        ]
    );
}

#[test]
fn network_names_and_handles() {
    assert_eq!(
        run("import network\nlet found = network.resolve(\"127.0.0.1\")\noutln(found, network.resolve(\"localhost\").length > 0)\n"),
        "[\"127.0.0.1\"] true"
    );
    let e = fail("import network\nnetwork.resolve(\"no-such-host.invalid\")\n");
    assert_eq!(e.kind, ErrorKind::NetworkError);
    assert!(e.message.contains("cannot resolve"), "{e}");
    for (call, fragment) in [
        ("network.tcp_connect(\"127.0.0.1\", 0)", "between 1 and 65535"),
        ("network.tcp_connect(\"127.0.0.1\", 70000)", "between 1 and 65535"),
        ("network.tcp_connect(\"\", 80)", "not a valid host"),
        ("network.tcp_connect(\"127.0.0.1\", 80, -1)", "timeout must be"),
        ("network.send(99, \"x\")", "not an open socket handle"),
        ("network.close(99)", "not an open socket handle"),
        ("network.receive(1, 0)", "max must be between"),
    ] {
        let e = fail(&format!("import network\n{call}\n"));
        assert_eq!(e.kind, ErrorKind::InvalidArgument, "{call}: {e}");
        assert!(e.message.contains(fragment), "{call}: {e}");
    }
    let e = fail_masked("import network\nlet l = network.tcp_listen(\"127.0.0.1\", 0)\nnetwork.receive(l)\n");
    assert!(e.message.contains("listening socket"), "{e}");
    let e = fail_masked("import network\nlet l = network.tcp_listen(\"127.0.0.1\", 0)\nlet c = network.tcp_connect(\"127.0.0.1\", network.local_port(l))\nnetwork.tcp_accept(c)\n");
    assert!(e.message.contains("not a listening socket"), "{e}");
}

#[test]
fn network_timeouts_are_errors() {
    let e = fail_masked(
        "import network\n\
         let l = network.tcp_listen(\"127.0.0.1\", 0)\n\
         let c = network.tcp_connect(\"127.0.0.1\", network.local_port(l))\n\
         network.set_timeout(c, 0.2)\n\
         network.receive(c)\n",
    );
    assert_eq!(e.kind, ErrorKind::NetworkError);
    assert!(e.message.contains("timed out"), "{e}");
    assert_eq!(e.kind.type_and_code(), ("NetworkError", "NETWORK_ERROR"));
    // A NetworkError can be recovered by type.
    assert_eq!(
        run("import network\n\
             contain { network.tcp_connect(\"no-such-host.invalid\", 80, 1) } recover NetworkError as e { outln(e.type, e.code) }\n"),
        "NetworkError NETWORK_ERROR"
    );
}

// ------------------------------------------------------------------ imports

#[test]
fn new_modules_use_the_ordinary_import_forms() {
    assert_eq!(
        lines(
            "import json as j\n\
             from path import basename as name, extension\n\
             from encoding import *\n\
             outln(j.stringify([1]), name(\"a/b.txt\"), extension(\"b.txt\"), hex_encode(\"A\"))\n"
        ),
        ["[1] b.txt txt 41"]
    );
    let e = fail("import json\njson.missing(1)\n");
    assert!(e.message.contains("missing"), "{e}");
    let e = fail("from io import nothing\n");
    assert!(e.message.contains("nothing"), "{e}");
}
