//! `defer`. Every program runs on both backends, which must agree exactly.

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

#[test]
fn a_deferred_block_runs_when_the_scope_exits() {
    assert_eq!(
        ok("fn example() {\n defer {\n  outln(\"This executes last\")\n }\n outln(\"This executes first\")\n}\nexample()"),
        "This executes first\nThis executes last\n"
    );
}

#[test]
fn deferred_blocks_run_in_reverse_order() {
    assert_eq!(
        ok("fn example() {\n defer {\n  outln(\"First registered\")\n }\n defer {\n  outln(\"Second registered\")\n }\n defer {\n  outln(\"Third registered\")\n }\n outln(\"Main execution\")\n}\nexample()"),
        "Main execution\nThird registered\nSecond registered\nFirst registered\n"
    );
}

#[test]
fn defer_runs_before_the_function_returns_and_the_value_is_kept() {
    assert_eq!(
        ok("fn calculate() -> Int {\n defer {\n  outln(\"Cleaning up\")\n }\n return 100\n}\noutln(calculate())"),
        "Cleaning up\n100\n"
    );
    // The returned value is computed before the deferred block runs.
    assert_eq!(ok("fn g() -> Int {\n let n = 1\n defer {\n  n = 99\n }\n return n\n}\noutln(g())"), "1\n");
}

#[test]
fn a_defer_belongs_to_the_scope_it_was_written_in() {
    assert_eq!(
        ok("fn example() {\n outln(\"Outer start\")\n {\n  defer {\n   outln(\"Inner cleanup\")\n  }\n  outln(\"Inner execution\")\n }\n outln(\"Outer end\")\n}\nexample()"),
        "Outer start\nInner execution\nInner cleanup\nOuter end\n"
    );
    assert_eq!(ok("defer {\n outln(\"program end\")\n}\noutln(\"start\")"), "start\nprogram end\n");
    assert_eq!(
        ok("if (true) {\n defer {\n  outln(\"if cleanup\")\n }\n outln(\"in if\")\n}\noutln(\"after\")"),
        "in if\nif cleanup\nafter\n"
    );
}

#[test]
fn defer_in_loops_runs_for_every_iteration_and_every_exit() {
    assert_eq!(
        ok("let i = 0\nwhile i < 3 {\n i++\n defer {\n  outln(\"cleanup\", i)\n }\n if i == 2 {\n  continue\n }\n if i == 3 {\n  break\n }\n outln(\"run\", i)\n}"),
        "run 1\ncleanup 1\ncleanup 2\ncleanup 3\n"
    );
    // A defer that was never reached does not run.
    assert_eq!(
        ok("for (i in 1..3) {\n if i == 2 {\n  continue\n }\n defer {\n  outln(\"d\", i)\n }\n outln(\"body\", i)\n}"),
        "body 1\nd 1\nbody 3\nd 3\n"
    );
    assert_eq!(
        ok("for (i in 1..2) {\n defer {\n  outln(\"outer\")\n }\n {\n  defer {\n   outln(\"inner\")\n  }\n  break\n }\n}"),
        "inner\nouter\n"
    );
}

#[test]
fn defer_runs_when_a_return_leaves_nested_scopes() {
    assert_eq!(
        ok("fn f() {\n defer {\n  outln(\"f cleanup\")\n }\n contain {\n  return \"r\"\n }\n return \"after\"\n}\noutln(f())"),
        "f cleanup\nr\n"
    );
    assert_eq!(
        ok("fn f(n) {\n defer {\n  outln(\"outer\")\n }\n if n > 0 {\n  defer {\n   outln(\"inner\")\n  }\n  return n\n }\n return 0\n}\noutln(f(1))\noutln(f(0))"),
        "inner\nouter\n1\nouter\n0\n"
    );
}

#[test]
fn defer_and_raised_errors() {
    assert_eq!(
        ok("contain {\n defer {\n  outln(\"Cleanup executed\")\n }\n raise \"Something went wrong\"\n}\nrecover error {\n outln(error.message)\n}"),
        "Cleanup executed\nSomething went wrong\n"
    );
    assert_eq!(
        ok("contain {\n defer {\n  outln(\"c\")\n }\n let x = 1 / 0\n}\noutln(\"after\")"),
        "c\nafter\n"
    );
    // Exactly once, even when the error is recovered further out.
    assert_eq!(
        ok("contain {\n defer {\n  outln(\"once\")\n }\n raise \"x\"\n}\nrecover e {\n outln(\"recovered\")\n}"),
        "once\nrecovered\n"
    );
}

#[test]
fn errors_propagate_through_functions_with_defers() {
    assert_eq!(
        ok("fn inner() {\n defer {\n  outln(\"inner cleanup\")\n }\n raise \"boom\"\n}\nfn outer() {\n defer {\n  outln(\"outer cleanup\")\n }\n inner()\n outln(\"not reached\")\n}\ncontain {\n outer()\n}\nrecover e {\n outln(\"caught\", e.message)\n}"),
        "inner cleanup\nouter cleanup\ncaught boom\n"
    );
    // Uncaught: the cleanup ran, the error is reported unchanged.
    let err = fails("defer {\n outln(\"c\")\n}\nraise \"fatal\"");
    assert_eq!(err.message, "fatal");
}

#[test]
fn a_failing_cleanup_never_hides_the_original_error() {
    assert_eq!(
        ok("contain as e {\n defer {\n  raise \"cleanup failed\"\n }\n raise \"original\"\n}\noutln(e.message, e.secondary.message)"),
        "original cleanup failed\n"
    );
    // With no other error, the failing cleanup is the error.
    assert_eq!(
        ok("contain as e {\n defer {\n  raise \"only cleanup\"\n }\n outln(\"body\")\n}\noutln(e.message)"),
        "body\nonly cleanup\n"
    );
}

#[test]
fn every_deferred_block_runs_even_if_one_fails() {
    assert_eq!(
        ok("contain as e {\n defer {\n  outln(\"first registered\")\n }\n defer {\n  raise \"fail\"\n }\n}\noutln(e.message)"),
        "first registered\nfail\n"
    );
    // The first failure wins; later ones are attached to it.
    assert_eq!(
        ok("contain as e {\n defer {\n  raise \"A\"\n }\n defer {\n  raise \"B\"\n }\n}\noutln(e.message, e.secondary.message)"),
        "B A\n"
    );
}

#[test]
fn deferred_blocks_may_not_leave_their_scope() {
    assert_eq!(fails("fn f() {\n defer {\n  return 1\n }\n}").kind, ErrorKind::InvalidErrorHandling);
    assert_eq!(
        fails("for (i in 1..2) {\n defer {\n  break\n }\n}").kind,
        ErrorKind::InvalidErrorHandling
    );
    assert_eq!(
        fails("switch 1 {\n case 1 => defer {\n  outln(1)\n }\n}").kind,
        ErrorKind::InvalidErrorHandling
    );
    // A loop inside the deferred block may use break.
    assert_eq!(
        ok("defer {\n for (i in 1..5) {\n  if i == 3 {\n   break\n  }\n  out(i)\n }\n outln()\n}"),
        "12\n"
    );
}

#[test]
fn single_statement_defer_and_recursion() {
    assert_eq!(ok("fn f() {\n defer outln(\"bye\")\n outln(\"hi\")\n}\nf()"), "hi\nbye\n");
    assert_eq!(
        ok("fn r(n) {\n defer {\n  out(n, \"\")\n }\n if n > 0 {\n  r(n - 1)\n }\n}\nr(3)\noutln()"),
        "0 1 2 3 \n"
    );
}

#[test]
fn defer_survives_a_bytecode_round_trip() {
    let source = "fn f(n) {\n defer {\n  outln(\"cleanup\", n)\n }\n if n > 1 {\n  return \"big\"\n }\n raise \"small\"\n}\ncontain as e {\n outln(f(5))\n outln(f(0))\n}\noutln(e.message)";
    let chunk = compile_source(source).unwrap();
    let loaded = Chunk::from_bytes(&chunk.to_bytes()).unwrap();
    assert_eq!(chunk, loaded);
    let mut out = Vec::new();
    argon::run_chunk(&loaded, &mut out).unwrap();
    assert_eq!(String::from_utf8(out).unwrap(), "cleanup 5\nbig\ncleanup 0\nsmall\n");
}

#[test]
fn scopes_without_defer_are_unchanged() {
    // No hidden state, no boundaries: the bytecode has no error-boundary instructions.
    let chunk = compile_source("let a = 1\nif (a == 1) {\n outln(a)\n}\nfn f() {\n return 1\n}\nouttln(f())".replace("outtln", "outln").as_str()).unwrap();
    let text = format!("{:?}", chunk.code);
    assert!(!text.contains("TryEnter"), "{text}");
}
