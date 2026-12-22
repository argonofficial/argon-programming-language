//! The long numeric types (`LongInt`, `Decimal`, `LongDecimal`, `LongFloat`) and their aliases
//! (`Double`, `LongDouble`): literals, arithmetic, conversions, typed containers, errors and the
//! `numeric` module. Every program runs on the VM and on the interpreter, which must agree.

use argon::{ArgonError, ErrorKind};

fn run(source: &str) -> String {
    let vm = argon::run_source(source);
    let interpreted = argon::interpret_source(source);
    assert_eq!(vm, interpreted, "VM and interpreter disagree on:\n{source}");
    vm.unwrap_or_else(|e| panic!("program failed: {e}\n{source}")).trim_end().to_string()
}

fn fail(source: &str) -> ArgonError {
    let vm = argon::run_source(source).expect_err("expected an error");
    let interpreted = argon::interpret_source(source).expect_err("expected an error");
    assert_eq!(vm, interpreted, "VM and interpreter report different errors on:\n{source}");
    vm
}

fn lines(source: &str) -> Vec<String> {
    run(source).lines().map(str::to_string).collect()
}

#[test]
fn literal_suffixes_give_each_type() {
    assert_eq!(
        lines("outln(typeof(5L))\noutln(typeof(1.5D))\noutln(typeof(1.5LD))\noutln(typeof(1.5LF))\noutln(typeof(1.5))\noutln(typeof(5))"),
        ["LongInt", "Decimal", "LongDecimal", "LongFloat", "Float", "Int"]
    );
    assert_eq!(run("outln(1_000L + 2D, 1e3D, 15e-1LD, 0.5LF)"), "1002 1000 1.5 0.5");
}

#[test]
fn type_names_and_aliases_are_accepted_in_any_case() {
    let source = "\
fn a(x: LONGINT) -> LONGINT { return x + 1L }\n\
fn b(x: LongFloat) -> LONGFLOAT { return x }\n\
fn c(x: DECIMAL) -> Decimal { return x }\n\
fn d(x: LONGDECIMAL) -> LongDecimal { return x }\n\
fn e(x: DOUBLE) -> Double { return x * 2.0 }\n\
fn f(x: LONGDOUBLE) -> LongDouble { return x }\n\
outln(a(1L), b(0.5LF), c(2.5D), d(3.5LD), e(1.25), f(1.5LF))\n\
outln(typeof(e(1.0)), typeof(f(1.0LF)))\n";
    assert_eq!(lines(source), ["2 0.5 2.5 3.5 2.5 1.5", "Float LongFloat"]);
}

#[test]
fn long_int_is_unbounded() {
    assert_eq!(
        lines("let a = 123456789012345678901234567890L\noutln(a * 2L + 1L)\noutln((a * 2L + 1L) / 3L)\noutln((a * 2L + 1L) % 7L)\noutln(-a)"),
        [
            "246913578024691357802469135781",
            "82304526008230452600823045260",
            "1",
            "-123456789012345678901234567890",
        ]
    );
    let factorial = "let n = 1L\nfor (i in 1..30) { n = n * longint(i) }\nout(n)";
    assert_eq!(run(factorial), "265252859812191058636308480000000");
    assert_eq!(run("outln(-7L / 2L, -7L % 2L, 7L / -2L)"), "-3 -1 -3");
    assert_eq!(run("outln(9223372036854775807L + 1L)"), "9223372036854775808");
}

#[test]
fn decimal_is_exact_base_ten() {
    assert_eq!(run("outln(0.1D + 0.2D, 0.1D + 0.2D == 0.3D)"), "0.3 true");
    assert_eq!(run("outln(1.10D + 1.20D, 2.50D * 2D, 10D - 0.01D)"), "2.30 5.00 9.99");
    assert_eq!(run("outln(1D / 4D, 100D / 4D, 1D / 3D)"), format!("0.25 25 0.{}", "3".repeat(34)));
    assert_eq!(run("outln(7.5D % 2D, -7.5D % 2D)"), "1.5 -1.5");
    assert_eq!(run("outln(1LD / 3LD)"), format!("0.{}", "3".repeat(100)));
}

#[test]
fn decimal_keeps_thirty_four_significant_digits() {
    let wide = "1.2345678901234567890123456789012345";
    assert_eq!(run(&format!("outln(decimal(\"{wide}9\") + 0D)")), "1.234567890123456789012345678901235");
    assert_eq!(run(&format!("outln(longdecimal(\"{wide}9\") + 0LD)")), format!("{wide}9"));
}

#[test]
fn long_float_has_about_thirty_digits() {
    assert_eq!(run("outln(1LF / 3LF)"), "0.333333333333333333333333333333");
    assert_eq!(run("outln(0.1LF + 0.2LF, 0.1LF + 0.2LF == 0.3LF)"), "0.3 false");
    assert_eq!(run("outln(abs(0.1LF + 0.2LF - 0.3LF) < 1e-30LF)"), "true");
    assert_eq!(run("outln(typeof(sqrt(2LF)), sqrt(2LF) == 1.4142135623730951)"), "Float true");
    assert_eq!(run("import numeric\noutln(numeric.sqrt(2LF))"), "1.41421356237309504880168872421");
    assert_eq!(run("outln(1.00000000000000000000000000001LF > 1LF)"), "true");
    assert_eq!(run("outln(3LF * 2LF, 2LF - 5LF, 7.5LF % 2LF)"), "6.0 -3.0 1.5");
}

#[test]
fn small_types_widen_into_the_long_ones() {
    assert_eq!(run("outln(1 + 2L, 2L * 3, 1.5 + 1LF, 2LF * 3, 5 - 0.5D, 10 / 4D)"), "3 6 2.5 6.0 4.5 2.5");
    assert_eq!(
        lines("outln(typeof(1 + 2L))\noutln(typeof(1.5 + 1LF))\noutln(typeof(1L + 1D))\noutln(typeof(1D + 1LD))\noutln(typeof(1 + 1D))"),
        ["LongInt", "LongFloat", "LongDecimal", "LongDecimal", "Decimal"]
    );
}

#[test]
fn exact_and_inexact_types_cannot_be_mixed() {
    for program in ["outln(5L + 1.5)", "outln(1.5D * 2.0)", "outln(1LF - 1L)", "outln(1LD + 1LF)"] {
        let error = fail(program);
        assert!(error.message.contains("convert one side explicitly"), "{program}: {error}");
    }
    let at_runtime = fail("let value: Any = 1.5\noutln(5L + value)");
    assert_eq!(at_runtime.kind, ErrorKind::InvalidOperation);
    assert!(at_runtime.message.contains("longfloat()"), "{at_runtime}");
    assert_eq!(fail("outln(\"a\" - 1L)").kind, ErrorKind::InvalidOperation);
}

#[test]
fn division_by_zero_is_an_error() {
    for program in ["outln(1L / 0L)", "outln(1D / 0D)", "outln(1LD % 0LD)", "outln(1LF / 0LF)"] {
        assert_eq!(fail(program).kind, ErrorKind::DivisionByZero, "{program}");
    }
    assert_eq!(fail("outln(1e300LF * 1e300LF)").kind, ErrorKind::IntegerOverflow);
}

#[test]
fn comparisons_are_exact_across_families() {
    assert_eq!(run("outln(5L == 5, 5 == 5L, 0.5 == 0.5D, 0.1 == 0.1D, 2.50D == 2.5D, 5L != 6)"), "true true true false true true");
    assert_eq!(run("outln(3L < 4D, 2LD >= 2L, 1LF <= 1, 9223372036854775808L > 9223372036854775807)"), "true true true true");
    assert_eq!(run("outln(1e30 > 99999999999999999999999999999L, 1.5 < 2D)"), "true true");
    assert_eq!(run("outln(5L == \"5\", 5L == null, 1D == true)"), "false false false");
}

#[test]
fn conversions_between_types() {
    assert_eq!(run("outln(longint(\"123456789012345678901234567890\"), longint(3.9), longint(-7.2), longint(2.9D))"), "123456789012345678901234567890 3 -7 2");
    assert_eq!(run("outln(decimal(0.1), decimal(5), decimal(\"2.50\"), longdecimal(1LF / 4LF))"), "0.1 5 2.50 0.25");
    assert_eq!(run("outln(longfloat(2), longfloat(\"0.1\"), longfloat(1D / 8D))"), "2.0 0.1 0.125");
    assert_eq!(run("outln(int(99L), int(7.9D), int(-2.5LF), float(3D), float(1LF / 4LF), double(\"1.5\"), longdouble(2))"), "99 7 -2 3.0 0.25 1.5 2.0");
    assert_eq!(run("outln(str(5L) + \"!\", \"n=\" + 1.5D, typeof(decimal(1)))"), "5! n=1.5 Decimal");
}

#[test]
fn conversion_errors_name_the_value() {
    assert_eq!(fail("longint(\"12.5\")").kind, ErrorKind::InvalidConversion);
    assert_eq!(fail("decimal(\"abc\")").kind, ErrorKind::InvalidConversion);
    assert_eq!(fail("longfloat(\"1e999\")").kind, ErrorKind::InvalidConversion);
    let too_big = fail("outln(int(100000000000000000000L))");
    assert_eq!(too_big.kind, ErrorKind::InvalidConversion);
    assert!(too_big.message.contains("Int"), "{too_big}");
    assert_eq!(fail("outln(float(1e400LD))").kind, ErrorKind::InvalidConversion);
}

#[test]
fn numeric_builtins_accept_long_numbers() {
    assert_eq!(run("outln(abs(-5L), abs(-2.50D), abs(-1LF), min(3L, 9L), max(2L, 3.5D), min(1, 2L))"), "5 2.50 1.0 3 3.5 1");
    assert_eq!(run("outln(pow(2L, 100), pow(1.5D, 3), pow(2D, -2), pow(2LF, 10), pow(0L, 0))"), "1267650600228229401496703205376 3.375 0.25 1024.0 1");
    assert_eq!(run("outln(floor(2.7D), ceil(2.1D), round(2.5D), round(-2.5LF), floor(-0.5D), sqrt(16L))"), "2 3 3 -3 -1 4.0");
    assert_eq!(fail("outln(pow(2L, -1))").kind, ErrorKind::InvalidOperation);
    assert_eq!(fail("outln(pow(2L, 100000000000))").kind, ErrorKind::InvalidOperation);
    assert_eq!(fail("outln(floor(100000000000000000000D))").kind, ErrorKind::InvalidConversion);
}

#[test]
fn typed_functions_arrays_nullables_and_maps() {
    let source = "\
fn find(items: LongInt[], target: LongInt) -> LongInt? {\n\
    for (i in 0..<len(items)) {\n\
        if items[i] == target { return items[i] }\n\
    }\n\
    return null\n\
}\n\
let ids: LongInt[] = [10000000000000000000000L, 5L, 7L]\n\
outln(find(ids, 5L), find(ids, 6L))\n\
let prices: Decimal[] = [1.10D, 2.20D, 3.30D]\n\
let total: Decimal = 0D\n\
for (p in prices) { total = total + p }\n\
outln(total, prices)\n\
let maybe: Decimal? = null\n\
outln(maybe == null)\n\
maybe = 2.5D\n\
outln(maybe + 1D)\n\
let wide: LongFloat[] = [1LF / 3LF]\n\
wide.push(2LF)\n\
outln(wide, len(wide))\n\
let m = {\"a\": 1.5D, \"b\": 2D}\n\
outln(m[\"a\"] + m[\"b\"], m.values())\n";
    assert_eq!(
        lines(source),
        [
            "5 null",
            "6.60 [1.10, 2.20, 3.30]",
            "true",
            "3.5",
            "[0.333333333333333333333333333333, 2.0] 2",
            "3.5 [1.5, 2]",
        ]
    );
}

#[test]
fn typed_containers_reject_other_types() {
    let element = fail("let ids: LongInt[] = [1L]\nlet other: Any = 5\nids.push(other)");
    assert_eq!(element.kind, ErrorKind::TypeMismatch);
    assert!(fail("let x: LongInt = 5").message.contains("LongInt"));
    assert!(fail("let ids: LongInt[] = [1L]\nids.push(5)").message.contains("LongInt[]"));
    assert_eq!(fail("fn f(x: Decimal) -> Decimal { return x }\nf(1.5)").kind, ErrorKind::TypeMismatch);
    assert_eq!(fail("fn f() -> LongInt { return 5 }\nf()").kind, ErrorKind::TypeMismatch);
}

#[test]
fn defaults_switch_and_negative_literals() {
    let source = "\
fn price(amount: Decimal = 9.99D, qty: LongInt = 3L) -> Decimal { return amount * decimal(qty) }\n\
outln(price(), price(2D), price(1D, 10L), price(-1.5D, 2L))\n\
fn neg(x: LongDecimal = -2.5LD) -> LongDecimal { return x }\n\
outln(neg())\n\
fn describe(x: Any) -> String {\n\
    return switch x {\n\
        case LongInt as n => \"longint \" + n\n\
        case Decimal as d => \"decimal \" + d\n\
        case LongFloat as f => \"longfloat \" + f\n\
        case Float as f => \"float \" + f\n\
        case Int as i => \"int \" + i\n\
        default => \"other\"\n\
    }\n\
}\n\
outln(describe(5L), describe(2.50D), describe(1LF), describe(1.5), describe(3), describe(\"x\"))\n";
    assert_eq!(
        lines(source),
        ["29.97 6 10 -3.0", "-2.5", "longint 5 decimal 2.50 longfloat 1.0 float 1.5 int 3 other"]
    );
}

#[test]
fn literal_errors_are_reported_by_the_lexer() {
    assert_eq!(fail("outln(1.5L)").kind, ErrorKind::InvalidToken);
    assert!(fail("outln(1.5L)").message.contains("whole number"));
    assert!(fail("outln(1.23456789012345678901234567890123456789D)").message.contains("34 significant digits"));
    assert_eq!(fail("outln(1e400LF)").kind, ErrorKind::InvalidToken);
    assert_eq!(fail("outln(5LX)").kind, ErrorKind::InvalidToken);
    assert_eq!(fail("outln(5Dx)").kind, ErrorKind::InvalidToken);
}

#[test]
fn long_numbers_are_not_map_keys_but_are_json_values() {
    let error = fail("let m = {5L: 1}\noutln(m)");
    assert!(!error.message.is_empty());
    assert_eq!(
        run("import json\nlet text = json.stringify([5L, 2.50D, 1LF])\nout(text)"),
        "[5,2.50,1.0]"
    );
}

#[test]
fn bytecode_round_trips_long_numbers() {
    let source = "\
fn f(x: LongInt = -7L) -> LongInt { return x * 2L }\n\
let a: LongInt[] = [1L, 2L]\n\
let b: Decimal? = 1.50D\n\
outln(f(), f(5L), a, b, 1LF / 4LF)\n";
    let chunk = argon::compile_source(source).unwrap();
    let again = argon::compiler::Chunk::from_bytes(&chunk.to_bytes()).unwrap();
    let mut out = Vec::new();
    argon::run_chunk(&again, &mut out).unwrap();
    assert_eq!(String::from_utf8(out).unwrap(), "-14 10 [1, 2] 1.50 0.25\n");
}

#[test]
fn numeric_module_rounds_and_does_number_theory() {
    let source = "\
import numeric\n\
outln(numeric.round(2.345D, 2), numeric.round(2.345D, 2, \"half_even\"), numeric.round(2.675, 2), numeric.round(7, 3))\n\
outln(numeric.round(2.5D, 3), numeric.round(-2.345D, 2, \"floor\"), numeric.round(2.341D, 2, \"up\"))\n\
outln(numeric.scale(2.50D), numeric.scale(7L), numeric.sign(-3.5D), numeric.sign(0), numeric.sign(4L))\n\
outln(numeric.isqrt(99999999999999999999L), numeric.gcd(48L, -18L), numeric.gcd(0, 5))\n\
outln(numeric.pow_mod(4L, 13L, 497L), numeric.pow_mod(2, 1000, 1000007), numeric.factorial(25), numeric.digits(12345L))\n";
    assert_eq!(
        lines(source),
        [
            "2.35 2.34 2.68 7",
            "2.500 -2.35 2.35",
            "2 0 -1 0 1",
            "9999999999 6 5",
            "445 783922 15511210043330985984000000 5",
        ]
    );
    assert_eq!(fail("import numeric\nnumeric.round(1.5D, 2, \"sideways\")").kind, ErrorKind::InvalidArgument);
    assert_eq!(fail("import numeric\nnumeric.round(1.5D, -1)").kind, ErrorKind::InvalidArgument);
    assert_eq!(fail("import numeric\nnumeric.isqrt(-4L)").kind, ErrorKind::InvalidArgument);
    assert_eq!(fail("import numeric\nnumeric.pow_mod(2, 3, 0)").kind, ErrorKind::InvalidArgument);
    assert_eq!(fail("import numeric\nnumeric.factorial(-1)").kind, ErrorKind::InvalidArgument);
}

#[test]
fn existing_math_functions_still_take_only_int_and_float() {
    let error = fail("from math import sqrt\nsqrt(4L)");
    assert_eq!(error.kind, ErrorKind::TypeMismatch);
}
