//! Tests for `for` loops, `++`/`--`, compound assignment, literals, strings, the new array
//! methods and the built-in functions. Every program runs on both backends, which must agree.

use argon::errors::ErrorKind;
use argon::{interpret_source, run_source, ArgonError};

fn both(source: &str) -> Result<String, ArgonError> {
    let vm = run_source(source);
    let interpreted = interpret_source(source);
    assert_eq!(vm, interpreted, "backends differ for:\n{source}");
    vm
}

fn ok(source: &str) -> String {
    both(source).unwrap_or_else(|e| panic!("program failed: {e}\n--- source ---\n{source}"))
}

fn fails(source: &str) -> ArgonError {
    both(source).expect_err("program should fail")
}

// ------------------------------------------------------------------ for: ranges

#[test]
fn inclusive_range() {
    assert_eq!(ok("for (i in 1..5) {\n out(i)\n}"), "12345");
}

#[test]
fn exclusive_range_and_optional_parentheses() {
    assert_eq!(ok("for i in 0..<3 {\n out(i)\n}"), "012");
}

#[test]
fn empty_ranges_run_zero_times() {
    assert_eq!(ok("for (i in 5..1) {\n out(i)\n}\nfor (i in 3..<3) {\n out(i)\n}\nout(\"x\")"), "x");
}

#[test]
fn steps_count_up_and_down() {
    assert_eq!(ok("for (i in 0..10 step 4) {\n out(i, \"\")\n}"), "0 4 8 ");
    assert_eq!(ok("for (i in 10..1 step -3) {\n out(i, \"\")\n}"), "10 7 4 1 ");
    assert_eq!(ok("for (i in 3..<0 step -1) {\n out(i)\n}"), "321");
}

#[test]
fn bounds_may_be_expressions_and_are_evaluated_once() {
    assert_eq!(
        ok("let n = 3\nfor (i in n - 2..n * 2) {\n n = 100\n out(i)\n}"),
        "123456"
    );
}

#[test]
fn break_and_continue() {
    assert_eq!(
        ok("for (i in 1..10) {\n if i == 3 { continue }\n if i == 6 { break }\n out(i)\n}"),
        "1245"
    );
}

#[test]
fn nested_loops_and_loop_variable_scope() {
    assert_eq!(
        ok("for (i in 1..2) {\n for (j in 1..2) {\n  out(i * 10 + j, \"\")\n }\n}\nlet i = \"after\"\nout(i)"),
        "11 12 21 22 after"
    );
}

#[test]
fn loop_variable_is_read_only() {
    for source in [
        "for (i in 1..3) {\n i = 5\n}",
        "for (i in 1..3) {\n i++\n}",
        "for (x in [1]) {\n x += 1\n}",
        "for (i in 1..3) {\n in(i)\n}",
    ] {
        assert_eq!(fails(source).kind, ErrorKind::InvalidOperation, "{source}");
    }
}

#[test]
fn range_errors() {
    assert_eq!(fails("for (i in 1..5 step 0) {\n}").kind, ErrorKind::InvalidRange);
    assert_eq!(fails("for (i in 1.5..3) {\n}").kind, ErrorKind::TypeMismatch);
    assert_eq!(fails("for (i in \"a\"..3) {\n}").kind, ErrorKind::TypeMismatch);
    assert_eq!(
        fails("let v = 1\nlet k = 0\nwhile k < 1 {\n v = \"s\"\n k++\n}\nfor (i in v..3) {\n}").kind,
        ErrorKind::TypeMismatch
    );
}

#[test]
fn ranges_near_the_end_of_the_int_range_terminate() {
    assert_eq!(
        ok("for (i in 9223372036854775806..9223372036854775807) {\n out(i, \"\")\n}"),
        "9223372036854775806 9223372036854775807 "
    );
}

#[test]
fn return_inside_a_for_loop() {
    assert_eq!(
        ok("fn first_over(limit) {\n for (i in 1..100) {\n  if i * i > limit {\n   return i\n  }\n }\n return -1\n}\noutln(first_over(50))"),
        "8\n"
    );
}

// ------------------------------------------------------------------ for: collections

#[test]
fn for_over_arrays_and_strings() {
    assert_eq!(ok("for (x in [10, 20, 30]) {\n out(x, \"\")\n}"), "10 20 30 ");
    assert_eq!(ok("for (c in \"abc\") {\n out(c, \"-\")\n}"), "a -b -c -");
    assert_eq!(ok("for (i, x in [\"a\", \"b\"]) {\n out(i, x, \"\")\n}"), "0 a 1 b ");
}

#[test]
fn for_over_typed_arrays_gives_typed_elements() {
    assert_eq!(ok("let a: Int[] = [1, 2, 3]\nlet t = 0\nfor (x in a) {\n t += x\n}\noutln(t)"), "6\n");
}

#[test]
fn for_sees_changes_made_while_iterating() {
    assert_eq!(ok("let a = [1, 2]\nfor (x in a) {\n if x < 3 { a.push(x + 2) }\n out(x)\n}"), "1234");
}

#[test]
fn for_over_non_collections_is_rejected() {
    assert_eq!(fails("for (x in 5) {\n}").kind, ErrorKind::TypeMismatch);
    assert_eq!(fails("for (i, j in 1..3) {\n}").kind, ErrorKind::UnexpectedSyntax);
}

// ------------------------------------------------------------------ ++ -- and compound assignment

#[test]
fn increment_and_decrement() {
    assert_eq!(ok("let i = 5\ni++\ni++\ni--\noutln(i)\n++i\n--i\n--i\noutln(i)"), "6\n5\n");
}

#[test]
fn compound_assignment_operators() {
    assert_eq!(
        ok("let x = 10\nx += 5\nx -= 3\nx *= 2\nx /= 4\nx %= 4\noutln(x)\nlet s = \"a\"\ns += \"b\"\noutln(s)"),
        "2\nab\n"
    );
}

#[test]
fn compound_assignment_on_array_elements() {
    assert_eq!(ok("let a = [1, 2, 3]\nlet i = 1\na[i] += 10\na[i + 1]++\na[-1] *= 2\noutln(a)"), "[1, 12, 8]\n");
}

#[test]
fn compound_assignment_respects_static_types() {
    assert_eq!(fails("let x: Int = 1\nx += 1.5").kind, ErrorKind::TypeMismatch);
    assert_eq!(ok("let f: Float = 1.0\nf += 1\noutln(f)"), "2.0\n");
    assert_eq!(fails("let x = 1\nx /= 0").kind, ErrorKind::DivisionByZero);
}

#[test]
fn updating_targets_with_side_effects_is_rejected() {
    let err = fails("let a = [1]\nfn idx() {\n return 0\n}\na[idx()] += 1");
    assert_eq!(err.kind, ErrorKind::UnexpectedSyntax);
}

#[test]
fn double_minus_between_operands_is_still_subtraction_of_a_negative() {
    assert_eq!(ok("let a = 5\nlet b = 3\noutln(a --b, 5--3, a - -b)"), "8 8 8\n");
}

#[test]
fn increments_cannot_be_used_as_expressions() {
    assert_eq!(fails("let i = 1\nlet j = i++").kind, ErrorKind::UnexpectedSyntax);
}

// ------------------------------------------------------------------ literals and comments

#[test]
fn number_literal_forms() {
    assert_eq!(ok("outln(0xFF, 0b1010, 0o17, 1_000_000, 1e3, 2.5e-1, 0xff_ff)"), "255 10 15 1000000 1000.0 0.25 65535\n");
}

#[test]
fn smallest_int_can_be_written() {
    assert_eq!(ok("outln(-9223372036854775808)"), "-9223372036854775808\n");
    assert_eq!(fails("outln(9223372036854775808)").kind, ErrorKind::InvalidToken);
}

#[test]
fn block_comments_nest() {
    assert_eq!(ok("outln(1) /* a /* b */ still comment */ outln(2)"), "1\n2\n");
    assert_eq!(fails("outln(1) /* open").kind, ErrorKind::InvalidToken);
}

#[test]
fn more_string_escapes() {
    assert_eq!(ok("outln(\"\\x41\\u{42}\\u{1F600}\\'\")"), "AB\u{1F600}'\n");
}

// ------------------------------------------------------------------ strings

#[test]
fn string_length_and_indexing() {
    assert_eq!(ok("let s = \"héllo\"\noutln(s.length, s[0], s[1], s[-1])"), "5 h é o\n");
    assert_eq!(fails("outln(\"abc\"[3])").kind, ErrorKind::IndexOutOfBounds);
    assert_eq!(fails("let s = \"abc\"\ns[0] = \"x\"").kind, ErrorKind::TypeMismatch);
}

#[test]
fn string_methods() {
    assert_eq!(
        ok("let s = \"  Hello World  \"\noutln(s.trim().upper(), s.trim().lower(), s.contains(\"World\"))\noutln(\"abc\".startsWith(\"ab\"), \"abc\".endsWith(\"bc\"), \"hello\".indexOf(\"ll\"), \"hello\".indexOf(\"z\"))"),
        "HELLO WORLD hello world true\ntrue true 2 -1\n"
    );
    assert_eq!(
        ok("outln(\"hello\".substring(1, 3), \"hello\".substring(2), \"hello\".substring(-3, -1), \"ab\".repeat(3), \"abc\".reversed())"),
        "el llo ll ababab cba\n"
    );
    assert_eq!(
        ok("outln(\"a,b,c\".split(\",\"), \"abc\".chars(), \"a-b\".replace(\"-\", \"+\"), \"\".isEmpty())"),
        "[\"a\", \"b\", \"c\"] [\"a\", \"b\", \"c\"] a+b true\n"
    );
}

#[test]
fn string_method_errors() {
    assert_eq!(fails("outln(\"abc\".substring(2, 9))").kind, ErrorKind::IndexOutOfBounds);
    assert_eq!(fails("outln(\"abc\".contains(1))").kind, ErrorKind::TypeMismatch);
    assert_eq!(fails("outln(\"abc\".replace(\"\", \"x\"))").kind, ErrorKind::InvalidArgument);
    assert_eq!(fails("outln(\"abc\".nope())").kind, ErrorKind::InvalidOperation);
    assert_eq!(fails("let n = 5\noutln(n.upper())").kind, ErrorKind::TypeMismatch);
}

#[test]
fn string_methods_on_dynamic_values() {
    assert_eq!(
        ok("fn shout(s) {\n return s.upper() + \"!\"\n}\noutln(shout(\"hi\"))\nfn has(x, y) {\n return x.contains(y)\n}\noutln(has(\"abc\", \"b\"), has([1, 2], 2))"),
        "HI!\ntrue true\n"
    );
}

// ------------------------------------------------------------------ arrays

#[test]
fn new_array_methods() {
    assert_eq!(
        ok("let a = [3, 1, 2]\na.sort()\noutln(a)\na.reverse()\noutln(a)\na.insert(1, 99)\noutln(a)\noutln(a.indexOf(99), a.indexOf(7), a.first(), a.last(), a.isEmpty())"),
        "[1, 2, 3]\n[3, 2, 1]\n[3, 99, 2, 1]\n1 -1 3 1 false\n"
    );
    assert_eq!(
        ok("let a = [1, 2, 3, 4]\noutln(a.slice(1, 3), a.slice(2), a.slice(-2), a.join(\"-\"))\nlet e = []\noutln(e.first(), e.last(), e.isEmpty())"),
        "[2, 3] [3, 4] [3, 4] 1-2-3-4\nnull null true\n"
    );
    assert_eq!(ok("let w = [\"b\", \"a\"]\nw.sort()\noutln(w)\nlet m = [2, 1.5]\nm.sort()\noutln(m)"), "[\"a\", \"b\"]\n[1.5, 2]\n");
}

#[test]
fn array_method_errors() {
    assert_eq!(fails("let a = [1, \"x\"]\na.sort()").kind, ErrorKind::TypeMismatch);
    assert_eq!(fails("let a = [1]\na.insert(5, 0)").kind, ErrorKind::IndexOutOfBounds);
    assert_eq!(fails("let a: Int[] = [1]\na.insert(0, \"x\")").kind, ErrorKind::TypeMismatch);
    assert_eq!(fails("let a = [1]\na.slice(0, 5)").kind, ErrorKind::IndexOutOfBounds);
    assert_eq!(fails("let a = [1]\na.upper()").kind, ErrorKind::TypeMismatch);
}

#[test]
fn split_results_are_typed_string_arrays() {
    assert_eq!(fails("let p = \"a b\".split(\" \")\np.push(1)").kind, ErrorKind::TypeMismatch);
}

// ------------------------------------------------------------------ built-in functions

#[test]
fn conversions() {
    assert_eq!(
        ok("outln(int(\"42\") + 1, int(3.9), int(-3.9), float(\"2.5\") * 2, float(3), str(12) + \"!\", str([1, \"a\"]))"),
        "43 3 -3 5.0 3.0 12! [1, \"a\"]\n"
    );
    assert_eq!(ok("outln(tryInt(\"x\"), tryInt(\" 7 \"), tryFloat(\"1.5\"), tryFloat(\"abc\"), tryInt(null))"), "null 7 1.5 null null\n");
}

#[test]
fn conversion_errors() {
    assert_eq!(fails("outln(int(\"abc\"))").kind, ErrorKind::InvalidConversion);
    assert_eq!(fails("outln(float(\"nan\"))").kind, ErrorKind::InvalidConversion);
    assert_eq!(fails("outln(int(true))").kind, ErrorKind::TypeMismatch);
}

#[test]
fn input_can_be_converted() {
    let source = "let n = int(in())\noutln(n * 2)";
    let vm = argon::run_source_with_input(source, "21\n").unwrap();
    let interpreted = argon::interpret_source_with_input(source, "21\n").unwrap();
    assert_eq!(vm, "42\n");
    assert_eq!(vm, interpreted);
}

#[test]
fn math_and_misc_builtins() {
    assert_eq!(
        ok("outln(abs(-5), abs(-2.5), min(3, 1), max(2, 2.5), min(\"b\", \"a\"), pow(2, 10), pow(2, -1), sqrt(16), floor(2.7), ceil(2.1), round(2.5), floor(-2.5))"),
        "5 2.5 1 2.5 a 1024 0.5 4.0 2 3 3 -3\n"
    );
    assert_eq!(
        ok("outln(len(\"abc\"), len([1, 2]), typeof(1), typeof(\"s\"), typeof([1]), typeof(null), typeof(1.5), typeof(true), chr(65), ord(\"A\"))"),
        "3 2 Int String Array Null Float Bool A 65\n"
    );
}

#[test]
fn builtin_errors() {
    assert_eq!(fails("outln(sqrt(-1))").kind, ErrorKind::InvalidOperation);
    assert_eq!(fails("outln(pow(10, 30))").kind, ErrorKind::IntegerOverflow);
    assert_eq!(fails("outln(abs(\"x\"))").kind, ErrorKind::TypeMismatch);
    assert_eq!(fails("outln(max(1, \"a\"))").kind, ErrorKind::TypeMismatch);
    assert_eq!(fails("outln(len(5))").kind, ErrorKind::TypeMismatch);
    assert_eq!(fails("outln(int(1, 2))").kind, ErrorKind::InvalidCall);
}

#[test]
fn builtins_can_be_shadowed() {
    assert_eq!(ok("fn max(a, b) {\n return \"mine\"\n}\noutln(max(1, 2))"), "mine\n");
    assert_eq!(ok("let len = fn(x) {\n return 7\n}\noutln(len(\"abc\"))"), "7\n");
}

// ------------------------------------------------------------------ exactness

#[test]
fn int_float_equality_is_exact() {
    assert_eq!(ok("outln(1 == 1.0, 9007199254740993 == 9007199254740992.0, 0.5 == 0)"), "true false false\n");
}

#[test]
fn for_loops_survive_bytecode_round_trip() {
    let chunk = argon::compile_source("for (i in 1..3) {\n out(i)\n}\nfor (x in [1]) {\n out(x.str)\n}".replace("x.str", "x").as_str()).unwrap();
    let bytes = chunk.to_bytes();
    let loaded = argon::Chunk::from_bytes(&bytes).unwrap();
    assert_eq!(chunk, loaded);
    let mut out = Vec::new();
    argon::run_chunk(&loaded, &mut out).unwrap();
    assert_eq!(String::from_utf8(out).unwrap(), "1231");
}

// ------------------------------------------------------------------ flush

#[test]
fn flush_keeps_output_order() {
    assert_eq!(ok("out(\"a\")\nflush()\nout(\"b\")\nflush()"), "ab");
}

#[test]
fn flush_can_be_shadowed() {
    assert_eq!(ok("fn flush() {\n out(\"mine\")\n}\nflush()"), "mine");
}

#[test]
fn flush_takes_no_arguments() {
    assert!(run_source("flush(1)").is_err());
}
