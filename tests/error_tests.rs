//! Error handling: `contain`, `recover`, `raise`, `ensure`. Every program runs on both backends,
//! which must agree exactly.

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

// ------------------------------------------------------------------ containment

#[test]
fn a_failing_block_is_contained_and_the_program_continues() {
    assert_eq!(
        ok("contain {\n let result = 10 / 0\n outln(result)\n}\noutln(\"Program continues\")"),
        "Program continues\n"
    );
}

#[test]
fn a_successful_block_runs_completely() {
    assert_eq!(ok("contain {\n outln(\"a\")\n outln(\"b\")\n}\noutln(\"c\")"), "a\nb\nc\n");
}

#[test]
fn the_rest_of_a_failed_block_is_skipped() {
    assert_eq!(
        ok("contain {\n outln(\"1\")\n let x = 1 / 0\n outln(\"2\")\n}\noutln(\"3\")"),
        "1\n3\n"
    );
}

#[test]
fn invalid_operations_are_contained() {
    assert_eq!(
        ok("fn add(a, b) {\n return a + b\n}\ncontain {\n add(1, true)\n outln(\"no\")\n}\noutln(\"yes\")"),
        "yes\n"
    );
}

#[test]
fn errors_are_not_silently_turned_into_success() {
    // Without containment the same error ends the program, with its original message.
    let err = fails("let x = 1 / 0");
    assert_eq!(err.kind, ErrorKind::DivisionByZero);
    let err = fails("raise \"boom\"");
    assert_eq!(err.kind, ErrorKind::Raised);
    assert_eq!(err.message, "boom");
    assert_eq!(err.line, Some(1));
}

// ------------------------------------------------------------------ error binding

#[test]
fn binding_is_null_after_success_and_holds_the_error_after_failure() {
    assert_eq!(
        ok("contain as err {\n outln(\"fine\")\n}\noutln(err == null)\ncontain as bad {\n let x = 10 / 0\n}\noutln(bad == null)\noutln(bad.type, bad.code)"),
        "fine\ntrue\nfalse\nArithmeticError DIVISION_BY_ZERO\n"
    );
}

#[test]
fn error_fields() {
    assert_eq!(
        ok("contain as e {\n raise \"oops\"\n}\noutln(e.message, e.type, e.code, e.line)\noutln(e.location.startsWith(\"line 2\"), typeof(e), e)"),
        "oops RuntimeError RAISED 2\ntrue Error RuntimeError: oops\n"
    );
}

#[test]
fn error_categories_of_runtime_errors() {
    let program = |body: &str| format!("contain as e {{\n {body}\n}}\noutln(e.type, e.code)");
    assert_eq!(ok(&program("let a = [1]\n outln(a[5])")), "IndexError INDEX_OUT_OF_BOUNDS\n");
    assert_eq!(ok(&program("outln(int(\"x\"))")), "ValueError INVALID_CONVERSION\n");
    assert_eq!(ok(&program("outln(1 % 0)")), "ArithmeticError DIVISION_BY_ZERO\n");
    assert_eq!(
        ok("fn f(a, b) {\n return a + b\n}\ncontain as e {\n f(1, true)\n}\noutln(e.type)"),
        "TypeError\n"
    );
}

#[test]
fn binding_scope() {
    // The binding belongs to the scope that contains the statement, and nowhere else.
    assert_eq!(
        fails("if (true) {\n contain as inner {\n  raise \"x\"\n }\n}\noutln(inner)").kind,
        ErrorKind::UndefinedVariable
    );
    // It is declared by the statement, so it can be reused for a later contain.
    assert_eq!(
        ok("contain as err {\n raise \"first\"\n}\noutln(err.message)\ncontain as err {\n outln(\"fine\")\n}\noutln(err == null)"),
        "first\nfine\ntrue\n"
    );
}

#[test]
fn recover_bindings_do_not_leak() {
    assert_eq!(
        fails("contain {\n raise \"x\"\n}\nrecover err {\n outln(err.message)\n}\noutln(err)").kind,
        ErrorKind::UndefinedVariable
    );
}

// ------------------------------------------------------------------ Boolean trait

#[test]
fn contain_false_is_the_default() {
    assert_eq!(ok("contain(false) {\n raise \"x\"\n}\noutln(\"after\")"), "after\n");
}

#[test]
fn contain_true_propagates_to_the_enclosing_handler() {
    assert_eq!(
        ok("contain {\n contain(true) {\n  raise \"inner\"\n }\n outln(\"not reached\")\n}\noutln(\"after\")"),
        "after\n"
    );
    assert_eq!(
        ok("contain {\n contain(true) {\n  raise \"boom\"\n }\n}\nrecover e {\n outln(\"outer got \" + e.message)\n}"),
        "outer got boom\n"
    );
    // With no enclosing handler it is an ordinary uncaught error.
    assert_eq!(fails("contain(true) {\n raise \"x\"\n}").kind, ErrorKind::Raised);
}

// ------------------------------------------------------------------ recover

#[test]
fn general_recovery_runs_only_on_failure() {
    assert_eq!(
        ok("contain {\n let r = 10 / 0\n outln(r)\n}\nrecover error {\n outln(\"Operation failed\")\n outln(error.message.length > 0)\n}"),
        "Operation failed\ntrue\n"
    );
    assert_eq!(ok("contain {\n outln(\"fine\")\n}\nrecover error {\n outln(\"never\")\n}"), "fine\n");
}

#[test]
fn typed_recovery() {
    let program = |raise: &str| {
        format!(
            "fn connect() {{\n {raise}\n}}\ncontain {{\n connect()\n}}\nrecover NetworkError as err {{\n outln(\"Network failure: \" + err.message)\n}}\nrecover PermissionError as err {{\n outln(\"Permission denied\")\n}}\nrecover error {{\n outln(\"Unexpected error: \" + error.message)\n}}"
        )
    };
    assert_eq!(ok(&program("raise NetworkError(\"down\")")), "Network failure: down\n");
    assert_eq!(ok(&program("raise PermissionError(\"no\")")), "Permission denied\n");
    assert_eq!(ok(&program("raise \"plain\"")), "Unexpected error: plain\n");
    let text = ok(&program("let x = 1 / 0"));
    assert!(text.starts_with("Unexpected error: ") && text.ends_with('\n'), "{text}");
}

#[test]
fn runtime_errors_match_their_type() {
    assert_eq!(
        ok("contain {\n let x = 1 / 0\n}\nrecover ArithmeticError as e {\n outln(\"arith\", e.code)\n}\nrecover error {\n outln(\"other\")\n}"),
        "arith DIVISION_BY_ZERO\n"
    );
}

#[test]
fn custom_codes_and_default_codes() {
    assert_eq!(
        ok("contain as a {\n raise NetworkError(\"down\", \"E_NET\")\n}\ncontain as b {\n raise FileError(\"gone\")\n}\noutln(a.code, b.code, b.type)"),
        "E_NET FILE_ERROR FileError\n"
    );
}

#[test]
fn the_first_matching_handler_runs_and_only_it() {
    assert_eq!(
        ok("contain {\n raise NetworkError(\"x\")\n}\nrecover NetworkError as a {\n outln(\"typed\")\n}\nrecover b {\n outln(\"general\")\n}"),
        "typed\n"
    );
}

#[test]
fn unmatched_errors_propagate_unchanged() {
    assert_eq!(
        ok("contain {\n contain {\n  raise PermissionError(\"p\", \"C9\")\n }\n recover NetworkError as e {\n  outln(\"net\")\n }\n outln(\"not reached\")\n}\nrecover e {\n outln(\"outer: \" + e.type, e.code, e.message)\n}"),
        "outer: PermissionError C9 p\n"
    );
    let err = fails("contain {\n raise \"x\"\n}\nrecover NetworkError as e {\n outln(1)\n}");
    assert_eq!(err.kind, ErrorKind::Raised);
    assert_eq!(err.message, "x");
}

#[test]
fn an_error_value_can_be_raised_again_unchanged() {
    assert_eq!(
        ok("contain as first {\n raise NetworkError(\"a\", \"C1\")\n}\ncontain {\n raise first\n}\nrecover e {\n outln(e.type, e.code, e.message, e.line)\n}"),
        "NetworkError C1 a 2\n"
    );
}

#[test]
fn errors_raised_inside_recover_propagate() {
    assert_eq!(
        ok("contain {\n contain {\n  raise \"first\"\n }\n recover e {\n  raise \"second\"\n }\n}\nrecover e {\n outln(e.message)\n}"),
        "second\n"
    );
}

// ------------------------------------------------------------------ ensure

#[test]
fn ensure_runs_after_success() {
    assert_eq!(ok("contain {\n outln(\"body\")\n}\nensure {\n outln(\"cleanup\")\n}"), "body\ncleanup\n");
}

#[test]
fn ensure_runs_after_a_contained_error() {
    assert_eq!(
        ok("contain {\n raise \"x\"\n}\nensure {\n outln(\"cleanup\")\n}\noutln(\"after\")"),
        "cleanup\nafter\n"
    );
}

#[test]
fn ensure_runs_after_recovery() {
    assert_eq!(
        ok("contain {\n raise \"x\"\n}\nrecover e {\n outln(\"recovered\")\n}\nensure {\n outln(\"cleanup\")\n}"),
        "recovered\ncleanup\n"
    );
}

#[test]
fn ensure_runs_exactly_once_when_an_error_propagates() {
    assert_eq!(
        ok("contain {\n contain(true) {\n  raise \"x\"\n }\n ensure {\n  outln(\"cleanup\")\n }\n}\nrecover e {\n outln(\"outer \" + e.message)\n}"),
        "cleanup\nouter x\n"
    );
    assert_eq!(
        ok("contain {\n contain {\n  raise PermissionError(\"p\")\n }\n recover NetworkError as e {\n  outln(\"net\")\n }\n ensure {\n  outln(\"inner cleanup\")\n }\n}\nrecover e {\n outln(\"outer \" + e.type)\n}"),
        "inner cleanup\nouter PermissionError\n"
    );
    // Uncaught: the cleanup still ran before the program ended.
    let program = "contain {\n raise \"x\"\n}\nrecover NetworkError as e {\n}\nensure {\n outln(\"cleanup\")\n}";
    let err = fails(program);
    assert_eq!(err.message, "x");
}

#[test]
fn nested_ensure_order() {
    assert_eq!(
        ok("contain {\n contain {\n  outln(\"a\")\n  raise \"x\"\n }\n ensure {\n  outln(\"inner ensure\")\n }\n outln(\"b\")\n}\nensure {\n outln(\"outer ensure\")\n}"),
        "a\ninner ensure\nb\nouter ensure\n"
    );
    assert_eq!(
        ok("contain {\n contain(true) {\n  outln(\"a\")\n  raise \"x\"\n }\n ensure {\n  outln(\"inner ensure\")\n }\n}\nrecover e {\n outln(\"outer recover\")\n}\nensure {\n outln(\"outer ensure\")\n}"),
        "a\ninner ensure\nouter recover\nouter ensure\n"
    );
}

#[test]
fn a_failing_cleanup_keeps_the_original_error() {
    assert_eq!(
        ok("contain {\n contain(true) {\n  raise \"original\"\n }\n ensure {\n  raise \"cleanup failed\"\n }\n}\nrecover e {\n outln(e.message)\n outln(e.secondary.message)\n}"),
        "original\ncleanup failed\n"
    );
    // Without a pending error, the failing cleanup is the error.
    let err = fails("contain {\n outln(\"ok\")\n}\nensure {\n raise \"late\"\n}");
    assert_eq!(err.message, "late");
    // Uncaught: the diagnostic mentions both.
    let err = fails("contain(true) {\n raise \"original\"\n}\nensure {\n raise \"cleanup failed\"\n}");
    assert_eq!(err.message, "original");
    assert!(err.to_string().contains("cleanup"), "{err}");
}

#[test]
fn ensure_failure_is_not_attached_to_unrelated_errors() {
    assert_eq!(
        ok("contain as e {\n raise \"x\"\n}\nensure {\n outln(\"cleanup\")\n}\noutln(e.secondary == null)"),
        "cleanup\ntrue\n"
    );
}

// ------------------------------------------------------------------ control flow

#[test]
fn break_and_continue_leave_a_contain_cleanly() {
    assert_eq!(
        ok("for (i in 1..5) {\n contain {\n  if (i == 3) {\n   break\n  }\n  out(i)\n }\n}\noutln()\ncontain {\n raise \"still caught\"\n}\nrecover e {\n outln(e.message)\n}"),
        "12\nstill caught\n"
    );
    assert_eq!(ok("for (i in 1..3) {\n contain {\n  if (i == 2) {\n   continue\n  }\n  out(i)\n }\n}\noutln()"), "13\n");
}

#[test]
fn return_leaves_a_contain_cleanly() {
    assert_eq!(
        ok("fn f() {\n contain {\n  return \"from body\"\n }\n return \"after\"\n}\noutln(f())\ncontain {\n raise \"x\"\n}\nrecover e {\n outln(\"still works\")\n}"),
        "from body\nstill works\n"
    );
    assert_eq!(
        ok("fn g(n) {\n contain {\n  if (n == 0) {\n   raise \"zero\"\n  }\n  return n\n }\n recover e {\n  return -1\n }\n return 0\n}\noutln(g(5), g(0))"),
        "5 -1\n"
    );
}

#[test]
fn leaving_an_ensure_region_or_block_is_rejected() {
    for source in [
        "fn f() {\n contain {\n  return 1\n }\n ensure {\n  outln(1)\n }\n}",
        "fn f() {\n contain {\n }\n ensure {\n  return 1\n }\n}",
        "for (i in 1..2) {\n contain {\n  break\n }\n ensure {\n  outln(1)\n }\n}",
        "for (i in 1..2) {\n contain {\n }\n ensure {\n  continue\n }\n}",
    ] {
        assert_eq!(fails(source).kind, ErrorKind::InvalidErrorHandling, "{source}");
    }
    // A loop that lives entirely inside the ensure block may use break/continue.
    assert_eq!(
        ok("contain {\n}\nensure {\n for (i in 1..5) {\n  if (i == 3) {\n   break\n  }\n  out(i)\n }\n outln()\n}"),
        "12\n"
    );
}

#[test]
fn a_function_returning_from_every_path_of_a_contain() {
    assert_eq!(
        ok("fn f(n: Int) -> Int {\n contain {\n  return 10 / n\n }\n recover e {\n  return -1\n }\n}\noutln(f(2), f(0))"),
        "5 -1\n"
    );
}

// ------------------------------------------------------------------ nesting

#[test]
fn nested_containment() {
    assert_eq!(
        ok("contain as outer_error {\n outln(\"Outer execution started\")\n contain as inner_error {\n  let result = 10 / 0\n }\n outln(inner_error.type)\n outln(\"Outer execution continues\")\n}\noutln(\"Application continues\")\noutln(outer_error == null)"),
        "Outer execution started\nArithmeticError\nOuter execution continues\nApplication continues\ntrue\n"
    );
}

#[test]
fn nested_recovery_picks_the_nearest_handler() {
    assert_eq!(
        ok("contain {\n contain {\n  raise NetworkError(\"n\")\n }\n recover NetworkError as e {\n  outln(\"inner\")\n }\n}\nrecover NetworkError as e {\n outln(\"outer\")\n}"),
        "inner\n"
    );
}

#[test]
fn errors_unwind_partially_evaluated_expressions() {
    assert_eq!(
        ok("fn risky() {\n raise \"r\"\n}\nlet v = 5\ncontain {\n v = 1 + switch 1 {\n  case 1 => risky()\n  default => 0\n }\n}\nrecover e {\n outln(\"caught\")\n}\noutln(v)"),
        "caught\n5\n"
    );
    assert_eq!(
        ok("fn risky() {\n raise \"r\"\n}\ncontain {\n outln([1, 2, 3].length + risky())\n}\nrecover e {\n outln(\"caught\")\n}\noutln(\"ok\")"),
        "caught\nok\n"
    );
}

// ------------------------------------------------------------------ functions

#[test]
fn errors_propagate_out_of_functions() {
    assert_eq!(
        ok("fn calculate_price(price: Float, tax: Float) -> Float {\n if (price < 0.0) {\n  raise \"Price cannot be negative\"\n }\n return price + (price * tax)\n}\ncontain {\n let result = calculate_price(-100.0, 0.12)\n outln(result)\n}\nrecover error {\n outln(\"Calculation failed: \" + error.message)\n}\noutln(calculate_price(100.0, 0.5))"),
        "Calculation failed: Price cannot be negative\n150.0\n"
    );
    assert_eq!(
        ok("fn withdraw(balance: Float, amount: Float) -> Float {\n if (amount > balance) {\n  raise \"Insufficient balance\"\n }\n return balance - amount\n}\ncontain as e {\n withdraw(10.0, 20.0)\n}\noutln(e.message)\noutln(withdraw(20.0, 5.0))"),
        "Insufficient balance\n15.0\n"
    );
}

#[test]
fn errors_across_several_calls_and_their_stack_trace() {
    let program = "fn a(n) {\n return b(n) + 1\n}\nfn b(n) {\n return c(n) + 1\n}\nfn c(n) {\n if (n == 0) {\n  raise \"bottom\"\n }\n return n\n}\ncontain as e {\n outln(a(0))\n}\noutln(e.message, e.stack_trace.length)\noutln(e.stack_trace[0].startsWith(\"c\"), e.stack_trace[-1].startsWith(\"<main>\"))\noutln(a(5))";
    assert_eq!(ok(program), "bottom 4\ntrue true\n7\n");
}

#[test]
fn recursive_errors() {
    assert_eq!(
        ok("fn countdown(n) {\n if (n == 0) {\n  raise \"done\"\n }\n return countdown(n - 1)\n}\ncontain as e {\n countdown(50)\n}\noutln(e.message, e.stack_trace.length)"),
        "done 52\n"
    );
}

#[test]
fn normal_returns_are_unaffected_and_frames_do_not_leak() {
    assert_eq!(
        ok("fn fib(n) {\n if (n < 2) {\n  return n\n }\n return fib(n - 1) + fib(n - 2)\n}\ncontain {\n outln(fib(15))\n}\nrecover e {\n outln(\"no\")\n}"),
        "610\n"
    );
    // Thousands of failures from deep calls leave no frames, locals or stack entries behind.
    assert_eq!(
        ok("fn boom(n) {\n if (n > 0) {\n  return boom(n - 1)\n }\n raise \"x\"\n}\nlet count = 0\nfor (i in 1..2000) {\n contain {\n  boom(20)\n }\n recover e {\n  count++\n }\n}\noutln(count)\noutln(boom_ok())\nfn boom_ok() {\n return \"fine\"\n}"),
        "2000\nfine\n"
    );
}

// ------------------------------------------------------------------ diagnostics

#[test]
fn syntax_diagnostics() {
    for (source, kind) in [
        ("contain(1) {\n}", ErrorKind::UnexpectedSyntax),
        ("contain as {\n}", ErrorKind::UnexpectedSyntax),
        ("contain", ErrorKind::UnexpectedSyntax),
        ("contain {\n}\nrecover Foo as e {\n}", ErrorKind::UnexpectedSyntax),
        ("recover e {\n}", ErrorKind::UnexpectedSyntax),
        ("ensure {\n}", ErrorKind::UnexpectedSyntax),
        ("contain {\n}\nensure {\n}\nrecover e {\n}", ErrorKind::UnexpectedSyntax),
        ("contain {\n}\nensure {\n}\nensure {\n}", ErrorKind::UnexpectedSyntax),
        ("raise NetworkError()", ErrorKind::UnexpectedSyntax),
    ] {
        assert_eq!(fails(source).kind, kind, "{source}");
    }
}

#[test]
fn semantic_diagnostics() {
    for source in [
        "contain(true) as e {\n}",
        "contain(true) {\n}\nrecover e {\n}",
        "contain {\n}\nrecover NetworkError as a {\n}\nrecover NetworkError as b {\n}",
        "contain {\n}\nrecover e {\n}\nrecover NetworkError as b {\n}",
        "contain {\n}\nrecover a {\n}\nrecover b {\n}",
        "raise 5",
        "raise NetworkError(1)",
        "raise NetworkError(\"m\", 5)",
        "let n = 3\nraise n",
    ] {
        assert_eq!(fails(source).kind, ErrorKind::InvalidErrorHandling, "{source}");
    }
}

#[test]
fn error_values_have_a_type() {
    assert_eq!(fails("let e: Error = 5").kind, ErrorKind::TypeMismatch);
    assert_eq!(
        ok("fn show(e: Error) {\n outln(e.type)\n}\ncontain as err {\n raise NetworkError(\"x\")\n}\nshow(err)"),
        "NetworkError\n"
    );
    assert_eq!(fails("let s = \"x\"\noutln(s.message)").kind, ErrorKind::TypeMismatch);
}

#[test]
fn contextual_words_remain_usable_as_names() {
    assert_eq!(ok("let recover = 1\nlet ensure = 2\noutln(recover + ensure)"), "3\n");
}

#[test]
fn error_handling_survives_a_bytecode_round_trip() {
    let source = "fn f(n) {\n if (n == 0) {\n  raise NetworkError(\"zero\")\n }\n return n\n}\ncontain as e {\n f(0)\n}\nrecover NetworkError as err {\n outln(\"net:\", err.message)\n}\nensure {\n outln(\"done\")\n}";
    let chunk = compile_source(source).unwrap();
    let loaded = Chunk::from_bytes(&chunk.to_bytes()).unwrap();
    assert_eq!(chunk, loaded);
    let mut out = Vec::new();
    argon::run_chunk(&loaded, &mut out).unwrap();
    assert_eq!(String::from_utf8(out).unwrap(), "net: zero\ndone\n");
}

#[test]
fn malformed_boundaries_in_bytecode_are_rejected() {
    use argon::compiler::{Chunk as C, Instruction};
    let mut chunk = C::default();
    chunk.emit(Instruction::TryEnter(99), argon::errors::Position::UNKNOWN);
    chunk.emit(Instruction::Halt, argon::errors::Position::UNKNOWN);
    assert!(chunk.validate().is_err());
}
