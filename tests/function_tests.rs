//! Function tests. Every program runs on BOTH backends (compiler + VM and the AST interpreter)
//! and the helpers assert that output and result (error kind, message, line, column) are
//! identical, so each test is also a consistency test.

use argon::errors::ErrorKind;
use argon::{interpret_source_with_io, run_source_with_io, ArgonError};

type Outcome = (String, Result<(), ArgonError>);

fn on_vm(source: &str, input: &str) -> Outcome {
    let mut out = Vec::new();
    let result = run_source_with_io(source, &mut out, &mut input.as_bytes());
    (String::from_utf8(out).unwrap(), result)
}

fn on_interpreter(source: &str, input: &str) -> Outcome {
    let mut out = Vec::new();
    let result = interpret_source_with_io(source, &mut out, &mut input.as_bytes());
    (String::from_utf8(out).unwrap(), result)
}

/// Runs on both backends, asserts they agree completely, and returns the shared outcome.
fn both(source: &str, input: &str) -> Outcome {
    let vm = on_vm(source, input);
    let interpreter = on_interpreter(source, input);
    assert_eq!(vm.0, interpreter.0, "backends printed different output for:\n{source}");
    assert_eq!(vm.1, interpreter.1, "backends disagree on the result for:\n{source}");
    vm
}

fn run(source: &str) -> String {
    let (output, result) = both(source, "");
    result.unwrap_or_else(|e| panic!("program failed: {e}\n--- source ---\n{source}"));
    output
}

fn run_in(source: &str, input: &str) -> String {
    let (output, result) = both(source, input);
    result.unwrap_or_else(|e| panic!("program failed: {e}\n--- source ---\n{source}"));
    output
}

fn err(source: &str) -> ArgonError {
    let (_, result) = both(source, "");
    result.expect_err("program should fail")
}

/// `v` is an Int at run time but `Any` to the compiler.
const DYN_INT: &str = "let v = \"s\"\nlet n = 0\nwhile n < 1 {\n v = 5\n n = n + 1\n}\n";
const ADD: &str = "fn add(a: Int, b: Int) -> Int {\n    return a + b\n}\n";

// ---------------------------------------------------------------- declarations

#[test]
fn basic_function_declaration_and_call() {
    let source = "fn greet() {\n    outln(\"Hello, Argon!\")\n}\n\ngreet()\n";
    assert_eq!(run(source), "Hello, Argon!\n");
}

#[test]
fn functions_without_parameters() {
    assert_eq!(run("fn one() {\n return 1\n}\noutln(one(), one() + one())"), "1 2\n");
    assert_eq!(run("fn hello() {\n outln(\"a\")\n outln(\"b\")\n}\nhello()\nhello()"), "a\nb\na\nb\n");
}

#[test]
fn functions_can_be_called_before_their_declaration() {
    assert_eq!(run("outln(twice(4))\nfn twice(n: Int) -> Int {\n return n * 2\n}"), "8\n");
    assert_eq!(
        run("fn is_even(n) {\n if n == 0 {\n  return true\n }\n return is_odd(n - 1)\n}\nfn is_odd(n) {\n if n == 0 {\n  return false\n }\n return is_even(n - 1)\n}\noutln(is_even(10), is_odd(7), is_even(3))"),
        "true true false\n"
    );
}

#[test]
fn functions_declared_in_blocks_are_scoped_to_them() {
    assert_eq!(run("if true {\n fn inner() {\n  outln(\"inner\")\n }\n inner()\n}"), "inner\n");
    assert_eq!(err("if true {\n fn inner() {\n }\n}\ninner()").kind, ErrorKind::UndefinedFunction);
}

#[test]
fn nested_function_declarations() {
    let source = "fn outer(x: Int) -> Int {\n fn helper(y: Int) -> Int {\n  return y * 10\n }\n return helper(x) + 1\n}\noutln(outer(4))";
    assert_eq!(run(source), "41\n");
    // A nested function is only visible inside its parent.
    assert_eq!(err("fn outer() {\n fn helper() {\n }\n}\nhelper()").kind, ErrorKind::UndefinedFunction);
}

// ------------------------------------------------------------------ parameters

#[test]
fn single_and_multiple_parameters() {
    assert_eq!(run("fn greet(name: String) {\n outln(\"Hello, \" + name)\n}\ngreet(\"Jeck\")"), "Hello, Jeck\n");
    assert_eq!(run("fn add(a: Int, b: Int) {\n outln(a + b)\n}\nadd(10, 20)"), "30\n");
    assert_eq!(run("fn f(a, b, c, d) {\n outln(d, c, b, a)\n}\nf(1, \"two\", true, null)"), "null true two 1\n");
}

#[test]
fn untyped_parameters_are_dynamic() {
    assert_eq!(run("fn show(x) {\n outln(x)\n}\nshow(1)\nshow(\"s\")\nshow([1, 2])\nshow(null)"), "1\ns\n[1, 2]\nnull\n");
}

#[test]
fn each_call_gets_its_own_parameter_values() {
    assert_eq!(run("fn id(x) {\n return x\n}\noutln(id(1), id(2), id(id(3)))"), "1 2 3\n");
    assert_eq!(run("fn bump(n) {\n n = n + 1\n return n\n}\nlet a = 1\noutln(bump(a), bump(a), a)"), "2 2 1\n");
}

#[test]
fn arrays_are_passed_by_reference() {
    assert_eq!(run("fn add_item(items) {\n items.push(1)\n}\nlet a = []\nadd_item(a)\nadd_item(a)\noutln(a)"), "[1, 1]\n");
}

#[test]
fn typed_array_parameters_accept_literals_and_typed_arrays() {
    let source = "fn total(xs: Int[]) -> Int {\n let sum = 0\n let i = 0\n while i < xs.length {\n  sum = sum + xs[i]\n  i = i + 1\n }\n return sum\n}\nlet typed: Int[] = [4, 5]\noutln(total([1, 2, 3]), total(typed), total([]))";
    assert_eq!(run(source), "6 9 0\n");
    // An untyped array is not a typed one.
    let e = err("fn total(xs: Int[]) {\n}\nlet loose = [1, 2]\ntotal(loose)");
    assert_eq!(e.kind, ErrorKind::TypeMismatch);
    assert_eq!(err("fn total(xs: Int[]) {\n}\ntotal([\"a\"])").kind, ErrorKind::TypeMismatch);
}

// --------------------------------------------------------------- return values

#[test]
fn functions_return_values() {
    assert_eq!(run(&format!("{ADD}let result = add(10, 20)\noutln(result)")), "30\n");
    assert_eq!(run("fn f() {\n return [1, 2]\n}\nlet a = f()\na.push(3)\noutln(a, f())"), "[1, 2, 3] [1, 2]\n");
    assert_eq!(run("fn f() {\n return \"s\"\n}\noutln(f() + f())"), "ss\n");
}

#[test]
fn functions_without_return_value_return_null() {
    assert_eq!(run("fn nothing() {\n}\noutln(nothing())"), "null\n");
    assert_eq!(run("fn f() {\n outln(\"side effect\")\n}\nlet r = f()\noutln(r)"), "side effect\nnull\n");
    assert_eq!(run("fn f() {\n return\n}\noutln(f())"), "null\n");
    assert_eq!(run("fn f(x) {\n if x {\n  return\n }\n outln(\"not returned\")\n}\noutln(f(true))\noutln(f(false))"), "null\nnot returned\nnull\n");
}

#[test]
fn return_value_must_start_on_the_same_line() {
    // A newline ends `return`; the next line is a separate statement.
    assert_eq!(run("fn f() {\n return\n outln(\"after\")\n}\noutln(f())"), "null\n");
    assert_eq!(run("fn f() {\n return 1 +\n  2\n}\noutln(f())"), "3\n");
    // The unexpected statement is reported as such.
    assert_eq!(err("fn f() {\n return\n 5\n}").kind, ErrorKind::UnexpectedSyntax);
}

#[test]
fn return_terminates_the_invocation_immediately() {
    assert_eq!(run("fn f() {\n outln(1)\n return 5\n outln(2)\n}\noutln(f())"), "1\n5\n");
    assert_eq!(
        run("fn find(items, target) {\n let i = 0\n while i < items.length {\n  if items[i] == target {\n   return i\n  }\n  i = i + 1\n }\n return -1\n}\noutln(find([5, 6, 7], 6), find([5], 9))"),
        "1 -1\n"
    );
    assert_eq!(
        run("fn f(n) {\n while true {\n  if n > 3 {\n   return n\n  }\n  n = n + 1\n }\n}\noutln(f(0))"),
        "4\n"
    );
}

#[test]
fn return_values_reach_the_right_caller_in_nested_expressions() {
    let source = "fn f(x) {\n return x + 1\n}\nfn g(x) {\n return f(x) * 2\n}\nfn h(x) {\n return g(f(x)) + f(g(x))\n}\noutln(1 + g(2) * h(3), [f(1), g(1), h(1)])";
    // g(2) = 6; h(3) = g(4) + f(8) = 10 + 9 = 19; 1 + 6*19 = 115; h(1) = g(2) + f(4) = 6 + 5 = 11
    assert_eq!(run(source), "115 [2, 4, 11]\n");
}

#[test]
fn nested_calls_as_arguments() {
    assert_eq!(run(&format!("{ADD}outln(add(add(1, 2), add(3, add(4, 5))))")), "15\n");
}

#[test]
fn calls_work_as_statements_and_in_conditions() {
    assert_eq!(run("fn ok() {\n return true\n}\nif ok() && !ok() == false {\n outln(\"yes\")\n}"), "yes\n");
    assert_eq!(run("fn f() {\n outln(\"called\")\n}\nf()\nf()"), "called\ncalled\n");
}

// -------------------------------------------------------- return type checking

#[test]
fn explicit_return_types_are_validated_statically() {
    for source in [
        "fn f() -> Int {\n return \"x\"\n}",
        "fn f() -> String {\n return 1\n}",
        "fn f() -> Int {\n return null\n}",
        "fn f() -> Bool {\n return [1]\n}",
        "fn f() -> Int {\n return 1.5\n}",
        "fn f() -> Int {\n return\n}",
        "fn f() -> Int[] {\n return [\"a\"]\n}",
    ] {
        let e = err(source);
        assert_eq!(e.kind, ErrorKind::TypeMismatch, "{source}: {e}");
        assert!(e.line.is_some(), "{source}");
    }
    let e = err("fn f() -> Int {\n return \"x\"\n}");
    assert!(e.message.contains("String") && e.message.contains("Int") && e.message.contains("'f'"), "{e}");
    assert_eq!((e.line, e.column), (Some(2), Some(9)));
}

#[test]
fn missing_return_paths_are_rejected_for_non_nullable_types() {
    for source in [
        "fn f() -> Int {\n}",
        "fn f(x) -> Int {\n if x {\n  return 1\n }\n}",
        "fn f(x) -> Int {\n while x {\n  return 1\n }\n}",
        "fn f(x) -> Int {\n if x {\n  return 1\n } else {\n  outln(2)\n }\n}",
        "fn f() -> Int {\n while true {\n  break\n }\n}",
    ] {
        let e = err(source);
        assert_eq!(e.kind, ErrorKind::TypeMismatch, "{source}");
        assert!(e.message.contains("every path"), "{e}");
    }
    // These all return on every path.
    run("fn f(x) -> Int {\n if x {\n  return 1\n } else {\n  return 2\n }\n}");
    run("fn f() -> Int {\n while true {\n  return 1\n }\n}");
    run("fn f(x) -> Int {\n if x {\n  return 1\n }\n return 2\n}");
    // Nullable and Any results may fall off the end.
    assert_eq!(run("fn f() -> Int? {\n}\noutln(f())"), "null\n");
    assert_eq!(run("fn f() -> Any {\n}\noutln(f())"), "null\n");
}

#[test]
fn dynamic_return_values_are_checked_at_runtime() {
    let source = "fn pass(x) -> Int {\n return x\n}\noutln(pass(5))\noutln(pass(\"s\"))";
    let (output, result) = both(source, "");
    assert_eq!(output, "5\n");
    let e = result.unwrap_err();
    assert_eq!(e.kind, ErrorKind::TypeMismatch);
    assert!(e.message.contains("must return Int") && e.message.contains("String"), "{e}");
    assert_eq!(e.line, Some(2));
    // Nullable declared types accept null at runtime.
    assert_eq!(run("fn f(x) -> Int? {\n return x\n}\noutln(f(null), f(3))"), "null 3\n");
}

#[test]
fn explicit_return_types_support_every_annotation() {
    assert_eq!(run("fn a() -> Float {\n return 1.5\n}\nfn b() -> Bool {\n return true\n}\nfn c() -> Int[] {\n return [1]\n}\nfn d() -> Any[] {\n return [1, \"x\"]\n}\nfn e() -> Fn {\n return a\n}\noutln(a(), b(), c(), d(), e()())"), "1.5 true [1] [1, \"x\"] 1.5\n");
}

// ------------------------------------------------------------- return inference

#[test]
fn return_types_are_inferred() {
    // `multiply` has no annotation; its inferred type (Int) makes these static type errors.
    let base = "fn multiply(a: Int, b: Int) {\n return a * b\n}\n";
    assert_eq!(run(&format!("{base}outln(multiply(3, 4))")), "12\n");
    assert_eq!(err(&format!("{base}outln(multiply(3, 4) + \"x\")")).kind, ErrorKind::InvalidOperation);
    assert_eq!(err(&format!("{base}let s: String = multiply(3, 4)")).kind, ErrorKind::TypeMismatch);
    run(&format!("{base}let n: Int = multiply(3, 4)"));
}

#[test]
fn inferred_types_cover_multiple_return_paths() {
    let sign = "fn sign(n: Int) {\n if n < 0 {\n  return \"neg\"\n }\n if n == 0 {\n  return \"zero\"\n }\n return \"pos\"\n}\n";
    assert_eq!(run(&format!("{sign}outln(sign(-1) + sign(0) + sign(1))")), "negzeropos\n");
    assert_eq!(err(&format!("{sign}outln(1 + sign(1))")).kind, ErrorKind::InvalidOperation);
}

#[test]
fn incompatible_return_paths_are_reported() {
    for source in [
        "fn f(n: Int) {\n if n > 0 {\n  return 1\n }\n return \"x\"\n}",
        "fn f(n: Int) {\n if n > 0 {\n  return 1\n }\n return 1.5\n}",
        "fn f(n: Int) {\n if n > 0 {\n  return true\n }\n return [1]\n}",
        "fn f(n: Int) {\n if n > 0 {\n  return \"a\"\n }\n return 1\n}",
    ] {
        let e = err(source);
        assert_eq!(e.kind, ErrorKind::TypeMismatch, "{source}");
        assert!(e.message.contains("incompatible"), "{e}");
    }
    // Choosing a type with an annotation resolves the conflict (checked per return).
    assert_eq!(err("fn f(n: Int) -> Int {\n if n > 0 {\n  return 1\n }\n return \"x\"\n}").kind, ErrorKind::TypeMismatch);
    assert_eq!(run("fn f(n: Int) -> Any {\n if n > 0 {\n  return 1\n }\n return \"x\"\n}\noutln(f(1), f(0))"), "1 x\n");
}

#[test]
fn falling_off_the_end_makes_the_inferred_type_nullable() {
    let find = "fn find(n: Int) {\n if n > 0 {\n  return n\n }\n}\n";
    assert_eq!(run(&format!("{find}outln(find(5), find(0))")), "5 null\n");
    run(&format!("{find}let r: Int? = find(1)"));
    assert_eq!(err(&format!("{find}let r: Int = find(1)")).kind, ErrorKind::TypeMismatch);
    // The nullable result is checked like its base type, and fails when it is null.
    assert_eq!(run(&format!("{find}outln(find(1) + 1)")), "2\n");
    assert_eq!(err(&format!("{find}outln(find(0) + 1)")).kind, ErrorKind::InvalidOperation);
}

#[test]
fn recursive_functions_without_annotation_infer_any() {
    // The recursive call's type is not known while the body is analysed, so the result is dynamic.
    let source = "fn fact(n: Int) {\n if n <= 1 {\n  return 1\n }\n return n * fact(n - 1)\n}\noutln(fact(10))";
    assert_eq!(run(source), "3628800\n");
}

// -------------------------------------------------------------------- recursion

#[test]
fn recursion() {
    let factorial = "fn factorial(n: Int) -> Int {\n    if n <= 1 {\n        return 1\n    }\n\n    return n * factorial(n - 1)\n}\n\noutln(factorial(5))\n";
    assert_eq!(run(factorial), "120\n");
    assert_eq!(run("fn fib(n: Int) -> Int {\n if n < 2 {\n  return n\n }\n return fib(n - 1) + fib(n - 2)\n}\noutln(fib(15))"), "610\n");
    assert_eq!(run("fn sum(n) {\n if n == 0 {\n  return 0\n }\n return n + sum(n - 1)\n}\noutln(sum(5000))"), "12502500\n");
}

#[test]
fn recursive_invocations_have_independent_locals() {
    let source = "fn countdown(n: Int) {\n let local = n * 10\n if n > 0 {\n  countdown(n - 1)\n }\n outln(local)\n}\ncountdown(3)";
    assert_eq!(run(source), "0\n10\n20\n30\n");
    // Arguments are evaluated before the recursive frames, results return to the right caller.
    assert_eq!(
        run("fn pow(b: Int, e: Int) -> Int {\n if e == 0 {\n  return 1\n }\n let half = pow(b, e / 2)\n if e % 2 == 0 {\n  return half * half\n }\n return half * half * b\n}\noutln(pow(2, 10), pow(3, 5), pow(7, 0))"),
        "1024 243 1\n"
    );
}

#[test]
fn recursion_over_arrays() {
    let source = "fn flatten_sum(a) {\n let total = 0\n let i = 0\n while i < a.length {\n  let item = a[i]\n  if item == null {\n   i = i + 1\n   continue\n  }\n  total = total + item\n  i = i + 1\n }\n return total\n}\noutln(flatten_sum([1, 2, null, 3]))";
    assert_eq!(run(source), "6\n");
    assert_eq!(
        run("fn depth(a) {\n if a.length == 0 {\n  return 1\n }\n return 1 + depth(a[0])\n}\noutln(depth([[[[]]]]))"),
        "4\n"
    );
}

#[test]
fn runaway_recursion_is_a_clean_error() {
    let (output, result) = both("fn forever(n) {\n return forever(n + 1)\n}\noutln(\"start\")\nforever(0)", "");
    assert_eq!(output, "start\n");
    let e = result.unwrap_err();
    assert_eq!(e.kind, ErrorKind::StackOverflow);
    assert!(e.message.contains("call stack overflow"), "{e}");
    assert_eq!(e.line, Some(2));
    // Mutual recursion without end, and a function that calls itself from a loop.
    assert_eq!(err("fn a() {\n b()\n}\nfn b() {\n a()\n}\na()").kind, ErrorKind::StackOverflow);
}

#[test]
fn recursion_up_to_the_limit_succeeds() {
    assert_eq!(run("fn down(n) {\n if n == 0 {\n  return \"done\"\n }\n return down(n - 1)\n}\noutln(down(9000))"), "done\n");
}

// -------------------------------------------------------------- default values

#[test]
fn default_parameters() {
    let source = "fn greet(name: String, message: String = \"Welcome\") {\n outln(message + \", \" + name)\n}\n\ngreet(\"Jeck\")\ngreet(\"Jeck\", \"Hello\")\n";
    assert_eq!(run(source), "Welcome, Jeck\nHello, Jeck\n");
}

#[test]
fn default_parameter_forms() {
    assert_eq!(run("fn f(a = 1, b = -2, c = 1.5, d = true, e = null, f = \"s\", g = -0.5) {\n outln(a, b, c, d, e, f, g)\n}\nf()\nf(9)\nf(9, 8, 7, false, 6, 5, 4)"), "1 -2 1.5 true null s -0.5\n9 -2 1.5 true null s -0.5\n9 8 7 false 6 5 4\n");
    assert_eq!(run("fn f(x: Int? = null) {\n outln(x)\n}\nf()\nf(3)"), "null\n3\n");
    assert_eq!(run("fn f(a: Int, b: Int = 10, c: Int = 20) -> Int {\n return a + b + c\n}\noutln(f(1), f(1, 2), f(1, 2, 3))"), "31 23 6\n");
    // Defaults are fresh for every call and are values, not shared references.
    assert_eq!(run("fn f(n = 0) {\n n = n + 1\n return n\n}\noutln(f(), f(), f(5))"), "1 1 6\n");
}

#[test]
fn defaults_are_validated_against_parameter_types() {
    for source in [
        "fn f(a: Int = \"x\") {\n}",
        "fn f(a: String = 1) {\n}",
        "fn f(a: Int = null) {\n}",
        "fn f(a: Int = 1.5) {\n}",
        "fn f(a: Int[] = null) {\n}",
        "fn f(a: Bool = 0) {\n}",
    ] {
        let e = err(source);
        assert_eq!(e.kind, ErrorKind::TypeMismatch, "{source}");
        assert!(e.message.contains("default value"), "{e}");
    }
}

#[test]
fn required_parameters_must_come_first() {
    let e = err("fn f(a = 1, b) {\n}");
    assert_eq!(e.kind, ErrorKind::UnexpectedSyntax);
    assert!(e.message.contains("'b'") && e.message.contains("default"), "{e}");
}

#[test]
fn defaults_must_be_literals() {
    for source in ["fn f(a = 1 + 2) {\n}", "fn f(a = x) {\n}", "fn f(a = [1]) {\n}", "fn f(a = in(x)) {\n}", "fn f(a = fn() {\n}) {\n}"] {
        let e = err(source);
        assert_eq!(e.kind, ErrorKind::UnexpectedSyntax, "{source}");
        assert!(e.message.contains("literal"), "{e}");
    }
}

#[test]
fn argument_counts_respect_defaults() {
    let e = err("fn f(a, b = 1) {\n}\nf()");
    assert_eq!(e.kind, ErrorKind::InvalidCall);
    assert!(e.message.contains("1 to 2 arguments") && e.message.contains("found 0"), "{e}");
    assert_eq!(err("fn f(a, b = 1) {\n}\nf(1, 2, 3)").kind, ErrorKind::InvalidCall);
}

// ------------------------------------------------------------ functions as values

#[test]
fn functions_can_be_assigned_to_variables() {
    let source = "fn calculate(a: Int, b: Int) -> Int {\n    return a + b\n}\n\nlet operation = calculate\n\noutln(operation(10, 20))\n";
    assert_eq!(run(source), "30\n");
}

#[test]
fn function_references_are_not_calls() {
    assert_eq!(run(&format!("{ADD}let f = add\noutln(f)\nlet r = add(1, 2)\noutln(r)")), "<fn add>\n3\n");
    assert_eq!(run(&format!("{ADD}outln(add)\nlet g: Fn = add\noutln(g(2, 3))")), "<fn add>\n5\n");
}

#[test]
fn variables_holding_functions_preserve_the_target_and_can_be_reassigned() {
    let source = "fn double(x) {\n return x * 2\n}\nfn square(x) {\n return x * x\n}\nlet f = double\noutln(f(5))\nf = square\noutln(f(5))\nlet g = f\nf = double\noutln(g(5), f(5))";
    assert_eq!(run(source), "10\n25\n25 10\n");
}

#[test]
fn functions_can_be_passed_and_returned() {
    // Functions can be passed as arguments; returning a function that *uses* its creator's
    // variables would need closures, which Argon does not have yet (see the capture tests).
    let apply_only = "fn apply(f, x) {\n return f(x)\n}\nfn double(x) {\n return x * 2\n}\noutln(apply(double, 4), apply(fn(n) {\n return n + 1\n}, 4))";
    assert_eq!(run(apply_only), "8 5\n");
    assert_eq!(run("fn make() {\n return fn(x) {\n  return x + 1\n }\n}\nlet inc = make()\noutln(inc(1), make()(10))"), "2 11\n");
    assert_eq!(run("fn pick(first) {\n if first {\n  return fn() {\n   return \"a\"\n  }\n }\n return fn() {\n  return \"b\"\n }\n}\noutln(pick(true)(), pick(false)())"), "a b\n");
}

#[test]
fn functions_live_in_arrays() {
    assert_eq!(run("fn inc(x) {\n return x + 1\n}\nlet fs = [inc, fn(x) {\n return x * 2\n}]\noutln(fs[0](5), fs[1](5))\noutln(fs)"), "6 10\n[<fn inc>, <fn>]\n");
    assert_eq!(
        run("fn a() {\n return 1\n}\nfn b() {\n return 2\n}\nlet fs = [a, b, a]\nlet i = 0\nlet total = 0\nwhile i < fs.length {\n total = total + fs[i]()\n i = i + 1\n}\noutln(total)"),
        "4\n"
    );
}

#[test]
fn function_equality() {
    assert_eq!(run(&format!("{ADD}fn other() {{\n}}\nlet a = add\nlet b = add\noutln(a == b, a == other, add == add, a != other, a == 1)")), "true false true true false\n");
}

#[test]
fn typed_function_parameters() {
    assert_eq!(run("fn apply(f: Fn, x: Int) -> Int {\n return f(x)\n}\noutln(apply(fn(n: Int) -> Int {\n return n * 3\n}, 4))"), "12\n");
    let e = err("fn apply(f: Fn) {\n}\napply(5)");
    assert_eq!(e.kind, ErrorKind::TypeMismatch);
    assert!(e.message.contains("'f'") && e.message.contains("Fn"), "{e}");
    assert_eq!(err("let f: Fn = 5").kind, ErrorKind::TypeMismatch);
}

// -------------------------------------------------------------------- anonymous

#[test]
fn anonymous_functions() {
    let source = "let calculate = fn(a: Int, b: Int) -> Int {\n    return a + b\n}\n\noutln(calculate(5, 10))\n";
    assert_eq!(run(source), "15\n");
    assert_eq!(run("let hello = fn() {\n outln(\"hi\")\n}\nhello()\noutln(hello)"), "hi\n<fn>\n");
    assert_eq!(run("let f = fn(x, y = 2) {\n return x * y\n}\noutln(f(3), f(3, 4))"), "6 12\n");
    assert_eq!(run("outln(fn(x) {\n return x + 1\n}(4))"), "5\n");
}

#[test]
fn anonymous_functions_in_loops_are_independent_calls() {
    let source = "let i = 0\nwhile i < 3 {\n let f = fn(n) {\n  return n * 10\n }\n outln(f(i))\n i = i + 1\n}";
    assert_eq!(run(source), "0\n10\n20\n");
}

#[test]
fn anonymous_function_errors() {
    assert_eq!(err("let f = fn(a: Int) -> Int {\n return \"x\"\n}").kind, ErrorKind::TypeMismatch);
    let e = err("let f = fn(a: Int) {\n return a\n}\nf(\"s\")");
    assert_eq!(e.kind, ErrorKind::TypeMismatch);
    assert!(e.message.contains("anonymous function"), "{e}");
}

// ----------------------------------------------------------------- invalid calls

#[test]
fn invalid_argument_counts() {
    let e = err(&format!("{ADD}add(1)"));
    assert_eq!(e.kind, ErrorKind::InvalidCall);
    assert_eq!(e.category(), "Function");
    assert!(e.message.contains("function 'add' expects 2 arguments, found 1"), "{e}");
    assert_eq!((e.line, e.column), (Some(4), Some(4)));
    assert_eq!(err(&format!("{ADD}add(1, 2, 3)")).kind, ErrorKind::InvalidCall);
    assert_eq!(err(&format!("{ADD}add()")).kind, ErrorKind::InvalidCall);
    assert_eq!(err("fn none() {\n}\nnone(1)").message, "function 'none' expects 0 arguments, found 1");
    assert_eq!(err("fn one(a) {\n}\none()").message, "function 'one' expects 1 argument, found 0");
}

#[test]
fn argument_counts_are_checked_at_runtime_for_values() {
    let e = err(&format!("{ADD}let f = add\nf(1)"));
    assert_eq!(e.kind, ErrorKind::InvalidCall);
    assert!(e.message.contains("expects 2 arguments, found 1"), "{e}");
    let e = err("let f = fn(a) {\n}\nf(1, 2)");
    assert_eq!(e.kind, ErrorKind::InvalidCall);
    assert!(e.message.contains("anonymous function"), "{e}");
}

#[test]
fn invalid_argument_types() {
    let e = err(&format!("{ADD}add(\"a\", 1)"));
    assert_eq!(e.kind, ErrorKind::TypeMismatch);
    assert!(e.message.contains("argument 1 ('a') of function 'add' must be Int, found String"), "{e}");
    assert_eq!((e.line, e.column), (Some(4), Some(5)));
    let e = err(&format!("{ADD}add(1, true)"));
    assert!(e.message.contains("argument 2 ('b')"), "{e}");
    for source in [
        "fn f(a: String) {\n}\nf(1)",
        "fn f(a: Bool) {\n}\nf(null)",
        "fn f(a: Int?) {\n}\nf(\"x\")",
        "fn f(a: Int[]) {\n}\nf(5)",
        "fn f(a: Float) {\n}\nf(1)",
    ] {
        assert_eq!(err(source).kind, ErrorKind::TypeMismatch, "{source}");
    }
}

#[test]
fn argument_types_are_checked_at_runtime_for_dynamic_values() {
    let e = err(&format!("{ADD}{DYN_INT}let s = \"x\"\nlet t = 0\nwhile t < 1 {{\n s = \"y\"\n t = t + 1\n}}\nadd(v, s)"));
    assert_eq!(e.kind, ErrorKind::TypeMismatch);
    assert!(e.message.contains("argument 2 ('b')") && e.message.contains("found String"), "{e}");
    // Through a function value the same check happens at the call.
    let e = err(&format!("{ADD}let f = add\nf(\"a\", 1)"));
    assert_eq!(e.kind, ErrorKind::TypeMismatch);
    assert!(e.message.contains("argument 1 ('a') of function 'add' must be Int, found String"), "{e}");
    // Untyped parameters accept anything.
    run("fn f(a) {\n}\nf(1)\nf(\"s\")\nf(null)\nf(f)");
}

#[test]
fn invalid_return_types_at_runtime_through_values() {
    let source = "let f = fn(x) -> Int {\n return x\n}\noutln(f(1))\noutln(f(\"no\"))";
    let (output, result) = both(source, "");
    assert_eq!(output, "1\n");
    assert_eq!(result.unwrap_err().kind, ErrorKind::TypeMismatch);
}

#[test]
fn undefined_functions() {
    let e = err("foo()");
    assert_eq!(e.kind, ErrorKind::UndefinedFunction);
    assert_eq!(e.category(), "Name");
    assert!(e.message.contains("undefined function 'foo'"), "{e}");
    assert_eq!((e.line, e.column), (Some(1), Some(1)));
    assert_eq!(err("outln(foo(1))").kind, ErrorKind::UndefinedFunction);
    // Using the name as a value is an undefined *variable*.
    assert_eq!(err("outln(foo)").kind, ErrorKind::UndefinedVariable);
}

#[test]
fn calling_something_that_is_not_a_function() {
    let e = err("let x = 5\nx()");
    assert_eq!(e.kind, ErrorKind::InvalidCall);
    assert!(e.message.contains("cannot call a value of type Int"), "{e}");
    assert_eq!(err("outln(\"s\"())").kind, ErrorKind::InvalidCall);
    assert_eq!(err("let a = [1]\na[0]()").kind, ErrorKind::InvalidCall);
    let e = err(&format!("{DYN_INT}v()"));
    assert_eq!(e.kind, ErrorKind::InvalidCall);
    assert!(e.message.contains("not a function"), "{e}");
}

#[test]
fn return_outside_a_function_is_rejected() {
    let e = err("return 1");
    assert_eq!(e.kind, ErrorKind::UnexpectedSyntax);
    assert!(e.message.contains("outside of a function"), "{e}");
    assert_eq!(err("let i = 0\nwhile i < 1 {\n return\n}").kind, ErrorKind::UnexpectedSyntax);
    assert_eq!(err("if true {\n return 5\n}").line, Some(2));
}

#[test]
fn break_and_continue_cannot_escape_a_function() {
    assert_eq!(err("while true {\n fn f() {\n  break\n }\n}").kind, ErrorKind::UnexpectedSyntax);
    assert_eq!(err("fn f() {\n continue\n}").kind, ErrorKind::UnexpectedSyntax);
}

#[test]
fn invalid_declarations() {
    let e = err("fn f(a, a) {\n}");
    assert_eq!(e.kind, ErrorKind::DuplicateDeclaration);
    assert!(e.message.contains("duplicate parameter name 'a'"), "{e}");
    assert_eq!(err("fn f() {\n}\nfn f() {\n}").kind, ErrorKind::DuplicateDeclaration);
    assert_eq!(err("fn f() {\n}\nlet f = 1").kind, ErrorKind::DuplicateDeclaration);
    assert_eq!(err("let f = 1\nfn f() {\n}").kind, ErrorKind::DuplicateDeclaration);
    assert_eq!(err("fn f() {\n}\nf = 5").kind, ErrorKind::InvalidOperation);
    assert_eq!(err("fn f() {\n}\nin(f)").kind, ErrorKind::InvalidOperation);
    // A parameter may shadow an outer function; an inner block may shadow a function.
    assert_eq!(run("fn f() {\n return 1\n}\nfn g(f) {\n return f\n}\noutln(g(2))"), "2\n");
    assert_eq!(run("fn f() {\n return 1\n}\nif true {\n let f = 7\n outln(f)\n}\noutln(f())"), "7\n1\n");
}

#[test]
fn functions_see_variables_declared_before_them_and_nothing_else() {
    // Variables of the surrounding code are captured (see tests/closure_tests.rs) ...
    assert_eq!(run("let x = 1\nfn f() {\n return x\n}\noutln(f())"), "1\n");
    // ... but only those declared *before* the function, and names that exist nowhere are
    // plain undefined variables.
    let e = err("fn f() {\n return later\n}\nlet later = 1\nf()");
    assert_eq!(e.kind, ErrorKind::UndefinedVariable);
    assert_eq!(e.message, "undefined variable 'later'");
    assert_eq!(e.line, Some(2));
    let e = err("fn f() {\n return nothing\n}");
    assert_eq!(e.kind, ErrorKind::UndefinedVariable);
    assert_eq!(e.message, "undefined variable 'nothing'");
    // Passing values as parameters still works, and a parameter shadows the outer variable.
    assert_eq!(run("let x = 41\nfn f(x) {\n return x + 1\n}\noutln(f(x), x)"), "42 41\n");
}

#[test]
fn functions_can_call_functions_declared_around_them() {
    let source = "fn a() {\n return b() + 1\n}\nfn b() {\n return c() + 1\n}\nfn c() {\n return 1\n}\noutln(a())";
    assert_eq!(run(source), "3\n");
    assert_eq!(run("fn outer() {\n fn inner() {\n  return top()\n }\n return inner()\n}\nfn top() {\n return \"top\"\n}\noutln(outer())"), "top\n");
}

// ---------------------------------------------------------------- local isolation

#[test]
fn local_variables_are_isolated_per_invocation() {
    assert_eq!(
        run("fn f() {\n let x = 2\n return x\n}\nlet x = 1\nlet y = f()\noutln(x, y)"),
        "1 2\n"
    );
    // Locals do not outlive the call.
    assert_eq!(run("fn f() {\n let hidden = 1\n}\nf()\nlet hidden = 5\noutln(hidden)"), "5\n");
    assert_eq!(err("fn f() {\n let hidden = 1\n}\nf()\noutln(hidden)").kind, ErrorKind::UndefinedVariable);
    // Two calls see fresh locals (a counter does not persist).
    assert_eq!(run("fn count() {\n let n = 0\n n = n + 1\n return n\n}\noutln(count(), count(), count())"), "1 1 1\n");
}

#[test]
fn block_scoping_inside_functions() {
    assert_eq!(
        run("fn f(n) {\n let total = 0\n let i = 0\n while i < n {\n  let sq = i * i\n  total = total + sq\n  i = i + 1\n }\n return total\n}\noutln(f(4), f(3))"),
        "14 5\n"
    );
    assert_eq!(run("fn f() {\n let x = 1\n if true {\n  let x = 2\n  outln(x)\n }\n outln(x)\n}\nf()"), "2\n1\n");
}

#[test]
fn typed_locals_and_parameters_keep_their_types() {
    assert_eq!(err("fn f(n: Int) {\n n = \"s\"\n}").kind, ErrorKind::TypeMismatch);
    assert_eq!(err("fn f() {\n let a: Int[] = []\n a.push(\"x\")\n}").kind, ErrorKind::TypeMismatch);
    assert_eq!(run("fn f(n: Int) -> Int {\n n = n + 1\n return n\n}\noutln(f(1))"), "2\n");
}

#[test]
fn variables_in_functions_do_not_leak_into_callers_or_callees() {
    let source = "fn callee() {\n let shared = \"callee\"\n return shared\n}\nfn caller() {\n let shared = \"caller\"\n let r = callee()\n return shared + \"/\" + r\n}\nlet shared = \"main\"\noutln(caller(), shared)";
    assert_eq!(run(source), "caller/callee main\n");
}

// --------------------------------------------------------------------- misc / io

#[test]
fn input_inside_functions() {
    let source = "fn ask(prompt) {\n out(prompt)\n return in(answer)\n}\nlet name = ask(\"name? \")\noutln(\"hi \" + name)";
    assert_eq!(run_in(source, "Ada\n"), "name? hi Ada\n");
    assert_eq!(run_in("fn f() {\n let line = in()\n return line + \"!\"\n}\noutln(f(), f())", "a\nb\n"), "a! b!\n");
}

#[test]
fn errors_inside_functions_point_at_their_source() {
    let source = "fn divide(a: Int, b: Int) -> Int {\n return a / b\n}\noutln(divide(6, 3))\noutln(divide(1, 0))";
    let (output, result) = both(source, "");
    assert_eq!(output, "2\n");
    let e = result.unwrap_err();
    assert_eq!(e.kind, ErrorKind::DivisionByZero);
    assert_eq!((e.line, e.column), (Some(2), Some(11)));
}

#[test]
fn function_values_in_logical_and_arithmetic_contexts_are_rejected() {
    assert_eq!(err("fn f() {\n}\nif f {\n}").kind, ErrorKind::TypeMismatch);
    assert_eq!(err("fn f() {\n}\noutln(f + 1)").kind, ErrorKind::InvalidOperation);
    assert_eq!(err("fn f() {\n}\noutln(-f)").kind, ErrorKind::InvalidOperation);
    assert_eq!(err("fn f() {\n}\nlet a = [1]\noutln(a[f])").kind, ErrorKind::InvalidIndex);
}

#[test]
fn comments_and_formatting_around_functions() {
    let source = "// helper\nfn add(a: Int, b: Int) -> Int { // adds\n    return a + b // done\n}\n\n// use it\noutln(add(1, 2)) // 3\n";
    assert_eq!(run(source), "3\n");
    assert_eq!(run("fn f(\n a,\n b\n) {\n return a + b\n}\noutln(f(\n 1,\n 2\n))"), "3\n");
}

#[test]
fn earlier_features_still_work_inside_functions() {
    assert_eq!(run("fn f(xs) {\n xs.push(null)\n xs[0] = \"x\"\n return xs.length\n}\nlet a = [1]\noutln(f(a), a)"), "2 [\"x\", null]\n");
    assert_eq!(run("fn f(n: Int?) {\n return n\n}\noutln(f(null), f(4))"), "null 4\n");
}

// ------------------------------------------------- hand-assembled call frames

mod frames {
    use argon::ast::{Literal, Param, Type};
    use argon::compiler::bytecode::{Chunk, FunctionProto};
    use argon::compiler::{Constant, Instruction};
    use argon::errors::{ErrorKind, Position};
    use argon::run_chunk;

    fn param(name: &str, ty: Option<Type>, default: Option<Literal>) -> Param {
        Param {
            name: name.into(),
            ty,
            default,
            pos: Position::UNKNOWN,
        }
    }

    fn proto(name: &str, params: Vec<Param>, return_type: Option<Type>, local_count: u32, code: Vec<Instruction>) -> FunctionProto {
        FunctionProto {
            name: Some(name.into()),
            params,
            return_type,
            local_count,
            positions: (0..code.len()).map(|i| Position::new(100 + i, 1)).collect(),
            code,
            is_async: false,
        }
    }

    fn program(constants: &[Constant], locals: u32, functions: Vec<FunctionProto>, main: &[Instruction]) -> Chunk {
        let mut chunk = Chunk::new();
        for constant in constants {
            chunk.constants.add(constant.clone()).unwrap();
        }
        chunk.local_count = locals;
        chunk.functions = functions;
        for (index, instruction) in main.iter().enumerate() {
            chunk.emit(*instruction, Position::new(index + 1, 1));
        }
        chunk
    }

    fn run(chunk: &Chunk) -> (String, Result<(), argon::ArgonError>) {
        let mut out = Vec::new();
        let result = run_chunk(chunk, &mut out);
        (String::from_utf8(out).unwrap(), result)
    }

    /// `double(x) = x * 2` called as `double(21)`.
    fn double_program(main_tail: &[Instruction]) -> Chunk {
        let mut main = vec![
            Instruction::MakeFunction(0),
            Instruction::Constant(0),
            Instruction::Call(1),
        ];
        main.extend_from_slice(main_tail);
        program(
            &[Constant::Int(21), Constant::Int(2)],
            0,
            vec![proto(
                "double",
                vec![param("x", None, None)],
                None,
                1,
                vec![Instruction::LoadLocal(0), Instruction::Constant(1), Instruction::Mul, Instruction::Return],
            )],
            &main,
        )
    }

    #[test]
    fn call_and_return_transfer_the_result_to_the_caller() {
        let chunk = double_program(&[Instruction::PrintLine(1), Instruction::Halt]);
        assert_eq!(run(&chunk), ("42\n".to_string(), Ok(())));
    }

    #[test]
    fn return_discards_everything_the_callee_left_on_the_stack() {
        // The callee pushes three values and returns the top one; the caller must see exactly one.
        let chunk = program(
            &[Constant::Int(1), Constant::Int(2), Constant::Int(3)],
            0,
            vec![proto(
                "messy",
                vec![],
                None,
                0,
                vec![Instruction::Constant(0), Instruction::Constant(1), Instruction::Constant(2), Instruction::Return],
            )],
            &[
                Instruction::MakeFunction(0),
                Instruction::Call(0),
                Instruction::PrintLine(1),
                Instruction::Pop, // nothing may be left behind
                Instruction::Halt,
            ],
        );
        let (output, result) = run(&chunk);
        assert_eq!(output, "3\n");
        assert_eq!(result.unwrap_err().kind, ErrorKind::StackUnderflow);
    }

    #[test]
    fn caller_state_survives_a_call() {
        // main: local0 = 7; push 100 (stays on the stack under the call); call f(); print local0 + 100.
        let chunk = program(
            &[Constant::Int(7), Constant::Int(100), Constant::Int(5)],
            1,
            vec![proto(
                "f",
                vec![],
                None,
                3,
                vec![
                    Instruction::Constant(2),
                    Instruction::StoreLocal(0),
                    Instruction::Constant(2),
                    Instruction::StoreLocal(2),
                    Instruction::LoadLocal(0),
                    Instruction::Return,
                ],
            )],
            &[
                Instruction::Constant(0),
                Instruction::StoreLocal(0),
                Instruction::Constant(1),
                Instruction::MakeFunction(0),
                Instruction::Call(0),
                Instruction::Pop,
                Instruction::LoadLocal(0),
                Instruction::Add,
                Instruction::PrintLine(1),
                Instruction::Halt,
            ],
        );
        assert_eq!(run(&chunk), ("107\n".to_string(), Ok(())));
    }

    #[test]
    fn defaults_fill_omitted_arguments_and_types_are_checked() {
        let function = proto(
            "f",
            vec![param("a", Some(Type::Int), None), param("b", Some(Type::String), Some(Literal::Str("dflt".into())))],
            None,
            2,
            vec![Instruction::LoadLocal(0), Instruction::LoadLocal(1), Instruction::PrintLine(2), Instruction::Null, Instruction::Return],
        );
        let ok = program(
            &[Constant::Int(1)],
            0,
            vec![function.clone()],
            &[Instruction::MakeFunction(0), Instruction::Constant(0), Instruction::Call(1), Instruction::Pop, Instruction::Halt],
        );
        assert_eq!(run(&ok), ("1 dflt\n".to_string(), Ok(())));

        let wrong_type = program(
            &[Constant::Str("x".into())],
            0,
            vec![function.clone()],
            &[Instruction::MakeFunction(0), Instruction::Constant(0), Instruction::Call(1), Instruction::Pop, Instruction::Halt],
        );
        let (_, result) = run(&wrong_type);
        let error = result.unwrap_err();
        assert_eq!(error.kind, ErrorKind::TypeMismatch);
        assert_eq!(error.line, Some(3), "reported at the CALL, not inside the callee");

        let too_many = program(
            &[Constant::Int(1)],
            0,
            vec![function],
            &[
                Instruction::MakeFunction(0),
                Instruction::Constant(0),
                Instruction::Constant(0),
                Instruction::Constant(0),
                Instruction::Call(3),
                Instruction::Halt,
            ],
        );
        let error = run(&too_many).1.unwrap_err();
        assert_eq!(error.kind, ErrorKind::InvalidCall);
        assert!(error.message.contains("1 to 2 arguments, found 3"), "{error}");
    }

    #[test]
    fn calling_a_non_function_or_missing_arguments_is_an_error() {
        let chunk = program(&[Constant::Int(5)], 0, vec![], &[Instruction::Constant(0), Instruction::Call(0), Instruction::Halt]);
        let error = run(&chunk).1.unwrap_err();
        assert_eq!(error.kind, ErrorKind::InvalidCall);
        assert_eq!(error.line, Some(2));
        // CALL needs the callee and its arguments on the stack.
        let chunk = program(&[], 0, vec![], &[Instruction::Call(2), Instruction::Halt]);
        assert_eq!(run(&chunk).1.unwrap_err().kind, ErrorKind::StackUnderflow);
    }

    #[test]
    fn declared_return_types_are_enforced_by_return() {
        let function = proto(
            "f",
            vec![],
            Some(Type::Int),
            0,
            vec![Instruction::Constant(0), Instruction::Return, Instruction::Null, Instruction::Return],
        );
        let chunk = program(
            &[Constant::Str("oops".into())],
            0,
            vec![function],
            &[Instruction::MakeFunction(0), Instruction::Call(0), Instruction::Pop, Instruction::Halt],
        );
        let error = run(&chunk).1.unwrap_err();
        assert_eq!(error.kind, ErrorKind::TypeMismatch);
        assert!(error.message.contains("function 'f' must return Int, but returned String"), "{error}");
        assert_eq!(error.line, Some(101), "reported at the RETURN inside the callee");
    }

    #[test]
    fn unbounded_recursion_hits_the_call_depth_limit() {
        // f() { return f() }
        let function = proto(
            "f",
            vec![],
            None,
            0,
            vec![Instruction::MakeFunction(0), Instruction::Call(0), Instruction::Return, Instruction::Null, Instruction::Return],
        );
        let chunk = program(&[], 0, vec![function], &[Instruction::MakeFunction(0), Instruction::Call(0), Instruction::Pop, Instruction::Halt]);
        let error = run(&chunk).1.unwrap_err();
        assert_eq!(error.kind, ErrorKind::StackOverflow);
        assert_eq!(error.category(), "Runtime");
        assert_eq!(error.line, Some(101), "the failing CALL is the recursive one");
    }

    #[test]
    fn function_values_print_with_their_name() {
        let chunk = program(
            &[],
            0,
            vec![proto("named", vec![], None, 0, vec![Instruction::Null, Instruction::Return])],
            &[Instruction::MakeFunction(0), Instruction::PrintLine(1), Instruction::Halt],
        );
        assert_eq!(run(&chunk), ("<fn named>\n".to_string(), Ok(())));
    }

    #[test]
    fn invalid_chunks_are_rejected_before_any_frame_exists() {
        let mut chunk = double_program(&[Instruction::Halt]);
        chunk.functions[0].code.pop(); // no longer ends with RETURN
        chunk.functions[0].positions.pop();
        assert_eq!(run(&chunk).1.unwrap_err().kind, ErrorKind::InvalidBytecode);
    }
}
