//! Argon Unified Switch. Every program runs on both backends, which must agree exactly.

use argon::errors::ErrorKind;
use argon::{compile_source, interpret_source, run_source, ArgonError, Chunk};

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

// ------------------------------------------------------------------ static matching

#[test]
fn integer_cases_and_default() {
    let program = |option: i32| {
        format!(
            "let option: Int = {option}\nswitch option {{\n case 1 => outln(\"Start\")\n case 2 => outln(\"Settings\")\n case 3 => outln(\"Exit\")\n default => outln(\"Unknown option\")\n}}"
        )
    };
    assert_eq!(ok(&program(2)), "Settings\n");
    assert_eq!(ok(&program(1)), "Start\n");
    assert_eq!(ok(&program(9)), "Unknown option\n");
}

#[test]
fn float_string_and_bool_cases() {
    assert_eq!(ok("let f = 2.5\nswitch f {\n case 1.5 => outln(\"a\")\n case 2.5 => outln(\"b\")\n}"), "b\n");
    assert_eq!(ok("switch \"go\" {\n case \"stop\" => outln(1)\n case \"go\" => outln(2)\n}"), "2\n");
    assert_eq!(ok("let on = false\nswitch on {\n case true => outln(\"on\")\n case false => outln(\"off\")\n}"), "off\n");
    assert_eq!(ok("switch 2 {\n case 2.0 => outln(\"two\")\n default => outln(\"no\")\n}"), "two\n");
    assert_eq!(
        ok("fn name(v) {\n return switch v {\n  case 1.5 => \"half\"\n  case \"go\" => \"string\"\n  case true => \"bool\"\n  case null => \"null\"\n  default => \"other\"\n }\n}\noutln(name(1.5), name(\"go\"), name(true), name(null), name(7))"),
        "half string bool null other\n"
    );
}

#[test]
fn no_match_and_no_default_does_nothing() {
    assert_eq!(ok("switch 5 {\n case 1 => outln(\"one\")\n}\noutln(\"after\")"), "after\n");
}

#[test]
fn the_subject_is_evaluated_once() {
    assert_eq!(
        ok("let n = 0\nfn next() {\n out(\"e\")\n return 2\n}\nswitch next() {\n case 1 => outln(\"one\")\n case 2 => outln(\"two\")\n case 3 => outln(\"three\")\n default => outln(\"d\")\n}"),
        "etwo\n"
    );
}

#[test]
fn first_match_wins_and_there_is_no_fallthrough() {
    // Overlapping (but not provably duplicate) cases: the first one that matches runs, once.
    let program = |n: i32| format!("switch {n} {{\n case 1..10 as v when v > 5 => outln(\"a\")\n case 1..10 => outln(\"b\")\n}}");
    assert_eq!(ok(&program(8)), "a\n");
    assert_eq!(ok(&program(3)), "b\n");
}

#[test]
fn duplicate_cases_are_rejected() {
    for source in [
        "switch 1 {\n case 1 => outln(1)\n case 1 => outln(2)\n}",
        "switch 1 {\n case 1 | 2 | 1 => outln(1)\n}",
        "switch 1 {\n case 2 => outln(1)\n case 2.0 => outln(2)\n}",
        "switch \"a\" {\n case \"a\" => outln(1)\n case \"a\" => outln(2)\n}",
        "switch true {\n case true => outln(1)\n case true => outln(2)\n}",
    ] {
        assert_eq!(fails(source).kind, ErrorKind::InvalidSwitch, "{source}");
    }
}

// ------------------------------------------------------------------ alternatives

#[test]
fn alternatives() {
    let program = |day: i32| {
        format!(
            "let day = {day}\nswitch day {{\n case 1 | 2 | 3 | 4 | 5 => outln(\"Weekday\")\n case 6 | 7 => outln(\"Weekend\")\n default => outln(\"Invalid day\")\n}}"
        )
    };
    assert_eq!(ok(&program(3)), "Weekday\n");
    assert_eq!(ok(&program(5)), "Weekday\n");
    assert_eq!(ok(&program(7)), "Weekend\n");
    assert_eq!(ok(&program(9)), "Invalid day\n");
}

#[test]
fn alternatives_may_mix_values_ranges_and_types() {
    assert_eq!(
        ok("fn f(v) {\n return switch v {\n  case 1 | 10..20 | \"x\" => \"hit\"\n  case Bool | Float => \"typed\"\n  default => \"miss\"\n }\n}\noutln(f(1), f(15), f(\"x\"), f(true), f(2.5), f(99))"),
        "hit hit hit typed typed miss\n"
    );
}

#[test]
fn alternatives_are_not_logical_or() {
    // `|` is only a pattern separator; outside a case it is not an operator.
    assert_eq!(fails("outln(1 | 2)").kind, ErrorKind::UnexpectedSyntax);
}

// ------------------------------------------------------------------ ranges

#[test]
fn range_endpoints_are_inclusive() {
    assert_eq!(
        ok("fn classify(n) {\n return switch n {\n  case 1..25 => \"in\"\n  default => \"out\"\n }\n}\noutln(classify(0), classify(1), classify(23), classify(25), classify(26))"),
        "out in in in out\n"
    );
}

#[test]
fn ranges_compare_ints_and_floats_correctly() {
    assert_eq!(
        ok("fn classify(n) {\n return switch n {\n  case 1..25 => \"in\"\n  default => \"out\"\n }\n}\noutln(classify(1.0), classify(25.0), classify(25.5), classify(0.9))"),
        "in in out out\n"
    );
    assert_eq!(
        ok("let n = 5\nswitch n {\n case 0.5..5.5 => outln(\"in\")\n default => outln(\"out\")\n}"),
        "in\n"
    );
    assert_eq!(
        ok("fn c(n) {\n return switch n {\n  case 9007199254740992..9007199254740993 => \"in\"\n  default => \"out\"\n }\n}\noutln(c(9007199254740993), c(9007199254740994), c(9007199254740992.0))"),
        "in out in\n"
    );
}

#[test]
fn temperature_example_and_overlapping_ranges_use_first_match() {
    let program = |t: i32| {
        format!(
            "let temperature = {t}\nswitch temperature {{\n case 0..10 => outln(\"Cold\")\n case 11..25 => outln(\"Normal\")\n case 26..40 => outln(\"Hot\")\n default => outln(\"Extreme\")\n}}"
        )
    };
    assert_eq!(ok(&program(10)), "Cold\n");
    assert_eq!(ok(&program(11)), "Normal\n");
    assert_eq!(ok(&program(40)), "Hot\n");
    assert_eq!(ok(&program(41)), "Extreme\n");
    assert_eq!(ok(&program(-1)), "Extreme\n");
    assert_eq!(
        ok("fn f(n) {\n return switch n {\n  case 1..10 => \"a\"\n  case 5..15 => \"b\"\n  default => \"c\"\n }\n}\noutln(f(7), f(12), f(20))"),
        "a b c\n"
    );
}

#[test]
fn ranges_do_not_match_non_numbers_and_never_error_for_them() {
    assert_eq!(
        ok("fn f(v) {\n return switch v {\n  case 1..10 => \"num\"\n  default => \"other\"\n }\n}\noutln(f(\"text\"), f(null), f(true), f(5))"),
        "other other other num\n"
    );
}

#[test]
fn range_bounds_may_be_expressions() {
    assert_eq!(ok("let lo = 3\nlet hi = lo * 2\nswitch 6 {\n case lo..hi => outln(\"in\")\n default => outln(\"out\")\n}"), "in\n");
}

#[test]
fn invalid_and_unreachable_ranges_are_rejected() {
    assert_eq!(fails("switch 1 {\n case 10..1 => outln(1)\n}").kind, ErrorKind::InvalidSwitch);
    assert_eq!(fails("switch 1 {\n case 1..25 => outln(1)\n case 5..10 => outln(2)\n}").kind, ErrorKind::InvalidSwitch);
    assert_eq!(fails("switch 1 {\n case 1..25 => outln(1)\n case 7 => outln(2)\n}").kind, ErrorKind::InvalidSwitch);
    assert_eq!(fails("switch \"a\" {\n case 1..5 => outln(1)\n}").kind, ErrorKind::TypeMismatch);
    assert_eq!(fails("switch 1 {\n case \"a\"..\"z\" => outln(1)\n}").kind, ErrorKind::TypeMismatch);
    // `..<` is a case range that excludes its end; an empty one is rejected.
    assert_eq!(ok("switch 1 {\n case 1..<5 => outln(1)\n}"), "1\n");
    assert_eq!(fails("switch 1 {\n case 1..<1 => outln(1)\n}").kind, ErrorKind::InvalidSwitch);
}

#[test]
fn a_guarded_earlier_case_does_not_make_later_cases_unreachable() {
    assert_eq!(
        ok("fn f(n, flag) {\n return switch n {\n  case 1..25 when flag => \"guarded\"\n  case 5..10 => \"plain\"\n  default => \"d\"\n }\n}\noutln(f(7, true), f(7, false))"),
        "guarded plain\n"
    );
}

// ------------------------------------------------------------------ extraction

#[test]
fn range_extraction_binds_the_actual_value() {
    assert_eq!(ok("let number = 23\nswitch number {\n case 1..25 as matched =>\n  outln(matched)\n default =>\n  outln(\"Outside range\")\n}"), "23\n");
    // The binding keeps the type of the value: an Int stays an Int.
    assert_eq!(ok("let number = 23\nswitch number {\n case 1..25 as m => outln(m + 1)\n}"), "24\n");
    assert_eq!(ok("let x = 2.5\nswitch x {\n case 1..3 as m => outln(m * 2)\n}"), "5.0\n");
}

#[test]
fn range_extraction_with_concatenation() {
    let program = |t: i32| {
        format!(
            "let temperature = {t}\nswitch temperature {{\n case 0..10 as value =>\n  outln(\"Cold: \" + value)\n case 11..25 as value =>\n  outln(\"Normal: \" + value)\n case 26..40 as value =>\n  outln(\"Hot: \" + value)\n default =>\n  outln(\"Extreme\")\n}}"
        )
    };
    assert_eq!(ok(&program(18)), "Normal: 18\n");
    assert_eq!(ok(&program(10)), "Cold: 10\n");
    assert_eq!(ok(&program(99)), "Extreme\n");
}

#[test]
fn extraction_on_dynamic_values() {
    assert_eq!(
        ok("fn f(v) {\n switch v {\n  case 1..100 as n => outln(str(n) + \"!\")\n  default => outln(\"no\")\n }\n}\nf(42)\nf(\"s\")\nf(2.5)"),
        "42!\nno\n2.5!\n"
    );
}

#[test]
fn bindings_are_case_local() {
    assert_eq!(fails("switch 5 {\n case 1..9 as n => outln(n)\n}\noutln(n)").kind, ErrorKind::UndefinedVariable);
    assert_eq!(fails("switch 5 {\n case 1..3 as n => outln(n)\n case 4..9 => outln(n)\n}").kind, ErrorKind::UndefinedVariable);
    // The same name may be reused by several cases, and shadows an outer variable inside.
    assert_eq!(
        ok("let m = \"outer\"\nswitch 5 {\n case 1..3 as m => outln(\"no\")\n case 4..9 as m => outln(m)\n}\noutln(m)"),
        "5\nouter\n"
    );
}

#[test]
fn a_failed_match_never_binds() {
    assert_eq!(
        ok("let hit = 0\nswitch 50 {\n case 1..10 as n => hit = 1\n case 11..20 as n => hit = 2\n default => hit = 3\n}\noutln(hit)"),
        "3\n"
    );
}

#[test]
fn bindings_cannot_be_combined_with_alternatives_or_assigned() {
    assert_eq!(fails("switch 1 {\n case 1 | 2 as x => outln(x)\n}").kind, ErrorKind::UnexpectedSyntax);
    assert_eq!(fails("switch 5 {\n case 1..9 as n => n = 3\n}").kind, ErrorKind::InvalidOperation);
}

// ------------------------------------------------------------------ guards

#[test]
fn guards_refine_patterns() {
    let program = |speed: i32| {
        format!(
            "let speed = {speed}\nswitch speed {{\n case 0 => outln(\"Stopped\")\n case 1..20 when speed < 15 => outln(\"Slow\")\n case 1..20 => outln(\"Moderate\")\n case 21..100 => outln(\"Fast\")\n default => outln(\"Invalid\")\n}}"
        )
    };
    assert_eq!(ok(&program(0)), "Stopped\n");
    assert_eq!(ok(&program(10)), "Slow\n");
    assert_eq!(ok(&program(18)), "Moderate\n");
    assert_eq!(ok(&program(50)), "Fast\n");
    assert_eq!(ok(&program(500)), "Invalid\n");
}

#[test]
fn guards_see_the_binding() {
    let program = |speed: i32| {
        format!(
            "let speed = {speed}\nswitch speed {{\n case 1..100 as value when value > 50 =>\n  outln(\"High speed: \" + value)\n case 1..100 as value =>\n  outln(\"Normal speed: \" + value)\n default =>\n  outln(\"Invalid speed\")\n}}"
        )
    };
    assert_eq!(ok(&program(70)), "High speed: 70\n");
    assert_eq!(ok(&program(30)), "Normal speed: 30\n");
    assert_eq!(ok(&program(500)), "Invalid speed\n");
}

#[test]
fn a_guard_runs_only_after_its_pattern_matched() {
    let prelude = "fn probe() {\n out(\"g\")\n return true\n}\n";
    assert_eq!(ok(&format!("{prelude}switch 1 {{\n case 5 when probe() => outln(\"five\")\n default => outln(\"other\")\n}}")), "other\n");
    assert_eq!(ok(&format!("{prelude}switch 5 {{\n case 5 when probe() => outln(\"five\")\n default => outln(\"other\")\n}}")), "gfive\n");
}

#[test]
fn guards_must_be_bool() {
    assert_eq!(fails("switch 1 {\n case 1 when 5 => outln(1)\n}").kind, ErrorKind::TypeMismatch);
}

// ------------------------------------------------------------------ type matching

#[test]
fn runtime_type_matching() {
    let program = |literal: &str| {
        format!(
            "let value: Any = {literal}\nswitch value {{\n case Int as number => outln(\"Integer: \" + number)\n case Float as decimal => outln(\"Float: \" + decimal)\n case String as text => outln(\"String: \" + text)\n case Bool as flag => outln(\"Boolean: \" + flag)\n default => outln(\"Unknown type\")\n}}"
        )
    };
    assert_eq!(ok(&program("\"Hello Argon\"")), "String: Hello Argon\n");
    assert_eq!(ok(&program("7")), "Integer: 7\n");
    assert_eq!(ok(&program("2.5")), "Float: 2.5\n");
    assert_eq!(ok(&program("true")), "Boolean: true\n");
    assert_eq!(ok(&program("null")), "Unknown type\n");
    assert_eq!(ok(&program("[1]")), "Unknown type\n");
}

#[test]
fn type_matching_never_converts() {
    // An Int is not a Float, a Float is not an Int.
    assert_eq!(
        ok("fn f(v) {\n return switch v {\n  case Float => \"float\"\n  case Int => \"int\"\n  default => \"?\"\n }\n}\noutln(f(2), f(2.0))"),
        "int float\n"
    );
}

#[test]
fn types_with_guards() {
    let program = |literal: &str| {
        format!(
            "fn f(input) {{\n return switch input {{\n  case Int as number when number > 100 => \"Large integer\"\n  case Int as number => \"Regular integer\"\n  case String as text when text.length > 5 => \"Long text\"\n  case String as text => \"Short text\"\n  default => \"Unsupported input\"\n }}\n}}\noutln(f({literal}))"
        )
    };
    assert_eq!(ok(&program("500")), "Large integer\n");
    assert_eq!(ok(&program("5")), "Regular integer\n");
    assert_eq!(ok(&program("\"abcdefgh\"")), "Long text\n");
    assert_eq!(ok(&program("\"ab\"")), "Short text\n");
    assert_eq!(ok(&program("1.5")), "Unsupported input\n");
}

#[test]
fn array_and_function_type_patterns() {
    assert_eq!(
        ok("fn f(v) {\n return switch v {\n  case Int[] => \"ints\"\n  case Array => \"array\"\n  case Fn => \"fn\"\n  default => \"other\"\n }\n}\nlet typed: Int[] = [1]\noutln(f(typed), f([1, \"a\"]), f(f), f(1))"),
        "ints array fn other\n"
    );
}

#[test]
fn impossible_type_patterns_are_rejected() {
    assert_eq!(fails("let i: Int = 1\nswitch i {\n case String => outln(1)\n}").kind, ErrorKind::TypeMismatch);
    assert_eq!(fails("let i: Int = 1\nswitch i {\n case Float => outln(1)\n}").kind, ErrorKind::TypeMismatch);
    assert_eq!(fails("switch 1 {\n case \"a\" => outln(1)\n}").kind, ErrorKind::TypeMismatch);
    assert_eq!(fails("let s = \"a\"\nswitch s {\n case null => outln(1)\n}").kind, ErrorKind::TypeMismatch);
    assert_eq!(fails("fn f(v) {\n switch v {\n  case Int => outln(1)\n  case Int => outln(2)\n }\n}").kind, ErrorKind::InvalidSwitch);
    assert_eq!(fails("fn f(v) {\n switch v {\n  case Int => outln(1)\n  case 5 => outln(2)\n }\n}").kind, ErrorKind::InvalidSwitch);
}

#[test]
fn nullable_subjects() {
    assert_eq!(
        ok("let n: Int? = null\nswitch n {\n case null => outln(\"none\")\n case Int as v => outln(v)\n}\nlet m: Int? = 4\nswitch m {\n case null => outln(\"none\")\n case 1..9 as v => outln(v + 1)\n}"),
        "none\n5\n"
    );
}

// ------------------------------------------------------------------ AUPM

#[test]
fn component_patterns_report_the_missing_aupm_subsystem() {
    for source in [
        "let player = 1\nswitch player {\n case has Position, Velocity => outln(1)\n default => outln(2)\n}",
        "let player = 1\nswitch player {\n case has Position as pos, Velocity as vel => outln(1)\n}",
    ] {
        let err = fails(source);
        assert_eq!(err.kind, ErrorKind::InvalidSwitch);
        assert!(err.message.contains("AUPM"), "{err}");
    }
}

// ------------------------------------------------------------------ expressions

#[test]
fn switch_expressions() {
    let program = |score: i32| {
        format!(
            "let score = {score}\nlet rank = switch score {{\n case 90..100 => \"Excellent\"\n case 80..89 => \"Very Good\"\n case 70..79 => \"Good\"\n default => \"Needs Improvement\"\n}}\noutln(rank)"
        )
    };
    assert_eq!(ok(&program(95)), "Excellent\n");
    assert_eq!(ok(&program(80)), "Very Good\n");
    assert_eq!(ok(&program(70)), "Good\n");
    assert_eq!(ok(&program(10)), "Needs Improvement\n");
}

#[test]
fn switch_expressions_nest_and_work_everywhere() {
    assert_eq!(ok("let status = 2\noutln(switch status {\n case 1 => \"Online\"\n case 2 => \"Offline\"\n default => \"Unknown\"\n})"), "Offline\n");
    assert_eq!(
        ok("fn label(n) {\n return switch n {\n  case 0 => \"zero\"\n  default => switch n % 2 {\n   case 0 => \"even\"\n   default => \"odd\"\n  }\n }\n}\noutln(label(0), label(4), label(7))"),
        "zero even odd\n"
    );
    assert_eq!(ok("fn twice(x) {\n return x * 2\n}\noutln(twice(switch 3 {\n case 3 => 10\n default => 0\n}))"), "20\n");
    assert_eq!(ok("let x = 1 + switch 2 {\n case 2 => 40\n default => 0\n} + 1\noutln(x)"), "42\n");
}

#[test]
fn result_types_are_inferred_and_checked() {
    assert_eq!(ok("let r = switch 1 {\n case 1 => \"a\"\n default => \"b\"\n}\noutln(r.length)"), "1\n");
    assert_eq!(ok("let r = switch 1 {\n case 1 => 10\n default => 20\n}\noutln(r + 1)"), "11\n");
    assert_eq!(ok("let s: String = switch 1 {\n case 1 => \"a\"\n default => \"b\"\n}\noutln(s)"), "a\n");
    assert_eq!(fails("let n: Int = switch 1 {\n case 1 => \"a\"\n default => \"b\"\n}").kind, ErrorKind::TypeMismatch);
    assert_eq!(fails("let r = switch 1 {\n case 1 => \"a\"\n default => 2\n}").kind, ErrorKind::TypeMismatch);
    assert_eq!(ok("let r = switch 1 {\n case 1 => 5\n default => null\n}\noutln(r)"), "5\n");
}

#[test]
fn switch_expressions_need_a_value_on_every_path() {
    assert_eq!(fails("let x = switch 1 {\n case 1 => \"a\"\n}").kind, ErrorKind::InvalidSwitch);
    // A Bool switch covering true and false is complete without a default.
    assert_eq!(ok("let b = true\noutln(switch b {\n case true => \"T\"\n case false => \"F\"\n})"), "T\n");
    // Arms are values: an output statement or a block is not.
    let statement_arm = fails("let x = switch 1 {\n case 1 => outln(1)\n default => 2\n}").kind;
    assert!(matches!(statement_arm, ErrorKind::UnexpectedSyntax | ErrorKind::MissingExpression), "{statement_arm:?}");
    assert_eq!(fails("let x = switch 1 {\n case 1 => { 5 }\n default => 2\n}").kind, ErrorKind::UnexpectedSyntax);
}

#[test]
fn switch_expression_in_a_loop_leaves_the_stack_balanced() {
    assert_eq!(
        ok("let total = 0\nfor (i in 1..1000) {\n total += switch i % 3 {\n  case 0 => 1\n  case 1 => 2\n  default => 3\n }\n}\noutln(total)"),
        "2000\n"
    );
}

// ------------------------------------------------------------------ statements and syntax

#[test]
fn block_bodies() {
    assert_eq!(
        ok("let status = 1\nswitch status {\n case 1 => {\n  outln(\"Online\")\n  outln(\"System ready\")\n }\n case 2 => {\n  outln(\"Offline\")\n }\n default => {\n  outln(\"Unknown status\")\n }\n}"),
        "Online\nSystem ready\n"
    );
}

#[test]
fn statement_bodies_may_be_any_statement() {
    assert_eq!(
        ok("let x = 0\nswitch 2 {\n case 1 => x = 10\n case 2 => x += 5\n default => x = 99\n}\noutln(x)\nswitch 1 {\n case 1 => x++\n}\noutln(x)"),
        "5\n6\n"
    );
}

#[test]
fn greater_equal_and_fat_arrow_in_one_program() {
    assert_eq!(
        ok("let x = 5\nswitch x {\n case 5 => outln(x >= 5)\n case 6 => outln(x >= 6)\n}\nswitch x >= 5 {\n case true => outln(\"yes\")\n default => outln(\"no\")\n}"),
        "true\nyes\n"
    );
}

#[test]
fn case_default_when_has_as_remain_usable_as_names() {
    assert_eq!(ok("let case = 1\nlet default = 2\nlet when = 3\nlet has = 4\nlet as = 5\noutln(case + default + when + has + as)"), "15\n");
    assert_eq!(ok("let default = 7\nswitch default {\n case 7 => outln(\"seven\")\n}"), "seven\n");
}

#[test]
fn structure_errors() {
    for source in [
        "switch 1 {\n default => outln(1)\n default => outln(2)\n}",
        "switch 1 {\n default => outln(1)\n case 2 => outln(2)\n}",
        "switch 1 {\n outln(1)\n}",
        "switch 1 {\n case 1 outln(1)\n}",
        "switch 1 {\n case 1 => outln(1)\n",
    ] {
        assert_eq!(fails(source).kind, ErrorKind::UnexpectedSyntax, "{source}");
    }
}

#[test]
fn empty_switch_is_allowed_as_a_statement() {
    assert_eq!(ok("switch 1 {\n}\noutln(\"ok\")"), "ok\n");
}

// ------------------------------------------------------------------ interplay with the language

#[test]
fn nested_switches_and_recursion() {
    assert_eq!(
        ok("fn fib(n) {\n return switch n {\n  case 0 | 1 => n\n  default => fib(n - 1) + fib(n - 2)\n }\n}\noutln(fib(10))"),
        "55\n"
    );
    assert_eq!(
        ok("let a = 1\nlet b = 2\nswitch a {\n case 1 => switch b {\n  case 1 => outln(\"1,1\")\n  case 2 => outln(\"1,2\")\n }\n default => outln(\"?\")\n}"),
        "1,2\n"
    );
}

#[test]
fn switch_inside_loops_with_break_and_continue() {
    assert_eq!(
        ok("for (i in 1..5) {\n switch i {\n  case 2 => continue\n  case 4 => break\n  default => out(i)\n }\n}\noutln()"),
        "13\n"
    );
    assert_eq!(
        ok("let i = 0\nwhile true {\n i++\n switch i {\n  case 3 => break\n  default => out(i)\n }\n}\noutln()"),
        "12\n"
    );
}

#[test]
fn functions_inside_cases_and_returns_from_cases() {
    assert_eq!(ok("switch 1 {\n case 1 => {\n  fn sq(x) {\n   return x * x\n  }\n  outln(sq(4))\n }\n}"), "16\n");
    assert_eq!(
        ok("fn f(n) {\n switch n {\n  case 1 => return \"one\"\n  default => return \"many\"\n }\n}\noutln(f(1), f(5))"),
        "one many\n"
    );
    // Every arm returns, so the typed function cannot fall off its end.
    assert_eq!(
        ok("fn g(n: Int) -> String {\n switch n {\n  case 1 => return \"one\"\n  default => return \"many\"\n }\n}\noutln(g(1))"),
        "one\n"
    );
}

#[test]
fn local_variables_do_not_leak_out_of_a_case() {
    assert_eq!(fails("switch 1 {\n case 1 => {\n  let inner = 5\n }\n}\noutln(inner)").kind, ErrorKind::UndefinedVariable);
    assert_eq!(fails("switch 1 {\n case 1 => let inner = 5\n}\noutln(inner)").kind, ErrorKind::UndefinedVariable);
}

#[test]
fn runtime_errors_propagate() {
    assert_eq!(fails("switch \"abc\".substring(5) {\n default => outln(1)\n}").kind, ErrorKind::IndexOutOfBounds);
    assert_eq!(fails("switch 1 {\n case 1 => outln(1 / 0)\n}").kind, ErrorKind::DivisionByZero);
    assert_eq!(
        fails("let v = 1\nlet n = 0\nwhile n < 1 {\n v = \"s\"\n n++\n}\nswitch 5 {\n case 1..v => outln(1)\n}").kind,
        ErrorKind::InvalidOperation
    );
    assert_eq!(
        fails("let v = 1\nlet n = 0\nwhile n < 1 {\n v = 5\n n++\n}\nswitch 5 {\n case 5 when v => outln(1)\n}").kind,
        ErrorKind::TypeMismatch
    );
}

#[test]
fn string_plus_number_concatenation() {
    assert_eq!(ok("outln(\"n=\" + 7, \"f=\" + 2.5, \"b=\" + true)"), "n=7 f=2.5 b=true\n");
    assert_eq!(fails("outln(7 + \"x\")").kind, ErrorKind::InvalidOperation);
    assert_eq!(fails("outln(\"x\" + null)").kind, ErrorKind::InvalidOperation);
}

#[test]
fn compound_assignment_still_works() {
    assert_eq!(ok("let a = 10\na += 5\na -= 3\noutln(a)"), "12\n");
}

#[test]
fn switch_survives_bytecode_round_trip() {
    let source = "fn f(v) {\n return switch v {\n  case 1..9 as n when n > 4 => \"big\"\n  case Int | Float => \"num\"\n  default => \"other\"\n }\n}\noutln(f(7), f(2), f(\"x\"))";
    let chunk = compile_source(source).unwrap();
    let loaded = Chunk::from_bytes(&chunk.to_bytes()).unwrap();
    assert_eq!(chunk, loaded);
    let mut out = Vec::new();
    argon::run_chunk(&loaded, &mut out).unwrap();
    assert_eq!(String::from_utf8(out).unwrap(), "big num other\n");
}

// ------------------------------------------------------------------ half-open ranges

#[test]
fn half_open_ranges_exclude_their_end() {
    let grade = "fn grade(n) {\n return switch n {\n  case 0..<50 => \"low\"\n  case 50..<90 => \"mid\"\n  case 90..100 => \"high\"\n  default => \"n/a\"\n }\n}\n";
    assert_eq!(
        ok(&format!("{grade}outln(grade(0), grade(49), grade(49.9), grade(50), grade(89), grade(90), grade(100), grade(101), grade(-1))")),
        "low low low mid mid high high n/a n/a\n"
    );
    // `as` binds the value; non-numbers simply do not match.
    assert_eq!(ok("switch 10 {\n case 0..<10 => outln(\"no\")\n case 10..<20 as v => outln(\"in \" + v)\n}"), "in 10\n");
    assert_eq!(ok("let t: Any = \"x\"\nswitch t {\n case 0..<10 => outln(\"no\")\n default => outln(\"other\")\n}"), "other\n");
}

#[test]
fn empty_half_open_ranges_are_rejected() {
    for source in ["switch 1 {\n case 5..<5 => outln(1)\n}", "switch 1 {\n case 9..<2 => outln(1)\n}"] {
        assert_eq!(fails(source).kind, ErrorKind::InvalidSwitch, "{source}");
    }
}

#[test]
fn half_open_ranges_survive_a_bytecode_round_trip() {
    let chunk = compile_source("switch 3 {\n case 0..<3 => outln(\"a\")\n case 3..<6 => outln(\"b\")\n}").unwrap();
    let loaded = Chunk::from_bytes(&chunk.to_bytes()).unwrap();
    assert_eq!(chunk, loaded);
    assert!(loaded.disassemble().contains("MATCH_RANGE_EXCL"));
    let mut out = Vec::new();
    argon::run_chunk(&loaded, &mut out).unwrap();
    assert_eq!(String::from_utf8(out).unwrap(), "b\n");
}
