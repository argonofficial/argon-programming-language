//! Interpreter / VM consistency: every program of a broad corpus runs on both backends and
//! must produce identical output and an identical result (including error kind, message and
//! source position).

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

fn assert_consistent(name: &str, source: &str, input: &str) -> Outcome {
    let vm = on_vm(source, input);
    let interpreter = on_interpreter(source, input);
    assert_eq!(vm.0, interpreter.0, "[{name}] output differs\n--- source ---\n{source}");
    assert_eq!(vm.1, interpreter.1, "[{name}] result differs\n--- source ---\n{source}");
    vm
}

/// (name, source, stdin)
const CORPUS: &[(&str, &str, &str)] = &[
    // ---- values, arithmetic, operators
    ("hello", "outln(\"Hello World\")\nout(1)\nout(2.5)\nout(true)\noutln(null)", ""),
    ("arithmetic", "let a = 10\nlet b = 5\noutln(a + b, a - b, a * b, a / b, a % b)\noutln(10 + 5 * 2, (10 + 5) * 2, -7 / 2, -7 % 3, 7 % -3)", ""),
    ("floats", "outln(1 + 2.0, 3 * 1.5, 5.5 % 2, 10 / 4.0, 1 == 1.0, 2 < 2.5)", ""),
    ("strings", "let s = \"ab\"\noutln(s + \"cd\", s < \"b\", s == \"ab\", s != \"x\")", ""),
    ("comparison", "let a = 10\nlet b = 20\noutln(a == b, a != b, a > b, a < b, a >= b, a <= b)", ""),
    ("logic", "outln(true && false, true || false, !true, true || false && false, !false && true)", ""),
    ("short_circuit", "let z = 0\noutln(z != 0 && 10 / z > 1, z == 0 || 10 / z > 1)", ""),
    ("short_circuit_runs_right", "let z = 0\noutln(z == 0 && 10 / z > 1)", ""),
    ("div_zero", "outln(\"before\")\noutln(1 / 0)", ""),
    ("mod_zero", "outln(5 % 0)", ""),
    ("float_div_zero", "outln(1.0 / 0.0)", ""),
    ("overflow", "outln(9223372036854775807 + 1)", ""),
    ("neg_overflow", "let m = -9223372036854775807 - 1\noutln(-m)", ""),
    ("bool_condition_error", "let v = 1\nlet n = 0\nwhile n < 1 {\n v = \"s\"\n n = n + 1\n}\nif v {\n outln(1)\n}", ""),
    ("logical_runtime_error_left", "let v = 1\nlet n = 0\nwhile n < 1 {\n v = 5\n n = n + 1\n}\noutln(v && true)", ""),
    ("logical_runtime_error_right", "let v = 1\nlet n = 0\nwhile n < 1 {\n v = 5\n n = n + 1\n}\noutln(true && v)", ""),
    ("logical_runtime_or_left", "let v = 1\nlet n = 0\nwhile n < 1 {\n v = 5\n n = n + 1\n}\noutln(v || true)", ""),
    ("logical_runtime_or_right", "let v = 1\nlet n = 0\nwhile n < 1 {\n v = 5\n n = n + 1\n}\noutln(false || v)", ""),
    // ---- variables, typing, null
    ("static_vars", "let age: Int = 14\nlet name: String = \"Argon\"\nlet t: Float = 36.5\nlet ok: Bool = true\noutln(age, name, t, ok)\nage = age + 1\noutln(age)", ""),
    ("dynamic_reassign", "let data = 100\noutln(data)\ndata = \"Hello\"\noutln(data)\ndata = true\noutln(data)", ""),
    ("static_mismatch", "let age: Int = 14\nage = \"Hello\"", ""),
    ("undefined_var", "outln(missing)", ""),
    ("null_vars", "let input\noutln(input)\ninput = 5\noutln(input)\nlet n: Int?\noutln(n)\nn = 3\nn = null\noutln(n)", ""),
    ("null_equality", "let v\noutln(v == null, v != null, null == 0, null == null)", ""),
    ("null_arith_runtime", "let v = 1\nlet n = 0\nwhile n < 1 {\n v = null\n n = n + 1\n}\noutln(\"a\" + v)", ""),
    ("typed_runtime_check", "let v = 1\nlet n = 0\nwhile n < 1 {\n v = \"s\"\n n = n + 1\n}\nlet t: Int = v", ""),
    ("nullable_runtime_check", "let v = 1\nlet n = 0\nwhile n < 1 {\n v = null\n n = n + 1\n}\nlet t: Int? = v\noutln(t)\nlet u: Int = v", ""),
    // ---- control flow
    ("if_else", "let age = 18\nif age >= 18 {\n outln(\"Adult\")\n} else {\n outln(\"Minor\")\n}\nif age < 10 {\n outln(1)\n} else if age < 20 {\n outln(2)\n} else {\n outln(3)\n}", ""),
    ("nested_if", "let a = 1\nlet b = -1\nif a > 0 {\n if b > 0 {\n  outln(\"both\")\n } else {\n  outln(\"a only\")\n }\n}", ""),
    ("while", "let count = 0\nwhile count < 3 {\n outln(count)\n count = count + 1\n}", ""),
    ("break_continue", "let i = 0\nwhile true {\n i = i + 1\n if i == 2 {\n  continue\n }\n if i > 4 {\n  break\n }\n outln(i)\n}", ""),
    ("nested_loops", "let i = 0\nwhile i < 3 {\n i = i + 1\n let j = 0\n while true {\n  j = j + 1\n  if j == 2 {\n   continue\n  }\n  if j > 3 {\n   break\n  }\n  outln(i, j)\n }\n}", ""),
    ("scoping", "let a = 1\nif true {\n let a = 2\n outln(a)\n a = 3\n}\noutln(a)", ""),
    ("scope_leak_error", "if true {\n let inner = 1\n}\noutln(inner)", ""),
    // ---- input / output
    ("input_basic", "let name\nout(\"Name: \")\nin(name)\noutln(\"Hello, \" + name)", "Ada\n"),
    ("input_expr", "outln(in(x) + \"!\")\nlet y = in()\noutln(y, x)", "a\nb\n"),
    ("input_eof", "out(\"p: \")\nin(x)\nin(y)", "one\n"),
    ("input_crlf", "in(x)\noutln(\"[\" + x + \"]\")", "abc\r\n"),
    ("input_loop", "let line\nlet total = 0\nwhile true {\n in(line)\n if line == \"q\" {\n  break\n }\n total = total + 1\n}\noutln(total)", "a\nb\nq\n"),
    ("input_skipped_by_short_circuit", "let ok = false && in(late) == \"x\"\noutln(late, ok)", ""),
    ("input_into_typed", "let s: String? = null\nin(s)\noutln(s)", "val\n"),
    // ---- arrays
    ("array_basics", "let a = [10, \"x\", true, null, 2.5, [1, 2]]\noutln(a, a.length, a[1], a[5][0])\na[0] = 99\na.push(7)\noutln(a)\noutln(a.pop(), a.remove(0), a)\na.clear()\noutln(a, a.pop())", ""),
    ("array_contains", "outln([1].contains(1.0), [\"a\"].contains(\"a\"), [[1]].contains([1]), [].contains(1))", ""),
    ("array_concat", "let a = [1, 2]\nlet b = a + [3]\nb.push(4)\nb[0] = 9\noutln(a, b, [] + [])", ""),
    ("array_alias", "let a = [1]\nlet b = a\nb.push(2)\noutln(a, b)", ""),
    ("array_oob", "let a = [1, 2, 3]\noutln(a)\noutln(a[3])", ""),
    ("array_empty_oob", "let a = []\noutln(a[0])", ""),
    ("array_negative", "outln([1][-1])", ""),
    ("array_set_oob", "let a = [1]\na[5] = 1", ""),
    ("array_remove_oob", "let a = [1]\na.remove(3)", ""),
    ("array_bad_index_type", "let v = 1\nlet n = 0\nwhile n < 1 {\n v = 1.5\n n = n + 1\n}\noutln([1][v])", ""),
    ("array_non_array", "let v = 1\nlet n = 0\nwhile n < 1 {\n v = 5\n n = n + 1\n}\nv.push(1)", ""),
    ("array_cycle", "let a = [1]\na.push(a)\noutln(a, a == a, a.contains(a))", ""),
    ("array_equality", "outln([1, 2] == [1, 2], [1] == [2], [[1]] == [[1]], [] == [])", ""),
    ("typed_arrays", "let n: Int[] = []\nn.push(1)\nn.push(2)\nn[0] = 5\noutln(n, n + [3], n.pop())\nlet s: String[] = [\"a\"]\noutln(s)", ""),
    ("typed_array_alias_violation", "let typed: Int[] = [1]\nlet alias = 0\nlet i = 0\nwhile i < 1 {\n alias = typed\n i = i + 1\n}\nalias.push(\"x\")", ""),
    ("typed_array_untyped_assign", "let u = [1, 2]\nlet t: Int[] = u", ""),
    ("typed_array_build_check", "let v = 1\nlet n = 0\nwhile n < 1 {\n v = \"s\"\n n = n + 1\n}\nlet t: Int[] = [1, v]", ""),
    ("typed_concat_mismatch", "let n: Int[] = [1]\noutln(n + [\"x\"])", ""),
    ("array_loop", "let a = [10, 20, 30]\nlet i = 0\nwhile i < a.length {\n outln(a[i])\n i = i + 1\n}", ""),
    ("array_acceptance", "let numbers: Int[] = [10, 20, 30]\nnumbers.push(40)\nnumbers[0] = 100\nlet removed = numbers.pop()\nnumbers.remove(1)\nlet combined = numbers + [60]\nnumbers.clear()\noutln(numbers, removed, combined)", ""),
    ("array_strings_escaped", "outln([\"a\\\"b\", \"c\\nd\"])", ""),
    // ---- static errors
    ("compile_type_error", "let n: Int[] = []\nn.push(\"Hello\")", ""),
    ("compile_invalid_op", "outln(1 + \"a\")", ""),
    ("compile_break_outside", "break", ""),
    ("compile_duplicate", "let a = 1\nlet a = 2", ""),
    ("compile_return_outside", "return 1", ""),
    ("compile_non_bool_condition", "if 1 {\n}", ""),
    // ---- functions
    ("fn_basic", "fn greet() {\n outln(\"hi\")\n}\ngreet()\ngreet()", ""),
    ("fn_params_defaults", "fn f(a, b = 2, c = \"c\") {\n outln(a, b, c)\n}\nf(1)\nf(1, 5)\nf(1, 5, \"z\")", ""),
    ("fn_return", "fn add(a: Int, b: Int) -> Int {\n return a + b\n}\noutln(add(1, 2), add(add(1, 2), 3))", ""),
    ("fn_no_return", "fn f() {\n}\noutln(f())", ""),
    ("fn_recursion", "fn fact(n: Int) -> Int {\n if n <= 1 {\n  return 1\n }\n return n * fact(n - 1)\n}\noutln(fact(10))", ""),
    ("fn_fib", "fn fib(n) {\n if n < 2 {\n  return n\n }\n return fib(n - 1) + fib(n - 2)\n}\noutln(fib(12))", ""),
    ("fn_mutual", "fn ev(n) {\n if n == 0 {\n  return true\n }\n return od(n - 1)\n}\nfn od(n) {\n if n == 0 {\n  return false\n }\n return ev(n - 1)\n}\noutln(ev(20), od(20))", ""),
    ("fn_forward", "outln(late(2))\nfn late(x) {\n return x * 3\n}", ""),
    ("fn_values", "fn a(x) {\n return x + 1\n}\nlet f = a\nlet g = fn(x) {\n return x * 2\n}\noutln(f(1), g(4), f == a, f == g, [f, g])", ""),
    ("fn_higher_order", "fn apply(f, x) {\n return f(x)\n}\noutln(apply(fn(n) {\n return n * n\n}, 7))\nfn make() {\n return fn() {\n  return \"made\"\n }\n}\noutln(make()())", ""),
    ("fn_locals_isolated", "fn f(n) {\n let local = n * 10\n if n > 0 {\n  f(n - 1)\n }\n outln(local)\n}\nf(2)", ""),
    ("fn_array_arg", "fn fill(xs: Int[], n: Int) {\n let i = 0\n while i < n {\n  xs.push(i)\n  i = i + 1\n }\n}\nlet a: Int[] = []\nfill(a, 3)\nfill([], 2)\noutln(a)", ""),
    ("fn_early_return_loop", "fn find(xs, t) {\n let i = 0\n while i < xs.length {\n  if xs[i] == t {\n   return i\n  }\n  i = i + 1\n }\n return -1\n}\noutln(find([4, 5, 6], 6), find([], 1))", ""),
    ("fn_inferred_nullable", "fn f(n: Int) {\n if n > 0 {\n  return n\n }\n}\noutln(f(2), f(0))\noutln(f(0) + 1)", ""),
    ("fn_arg_count_error", "fn f(a, b) {\n}\nf(1)", ""),
    ("fn_dynamic_arg_count", "fn f(a, b) {\n}\nlet g = f\ng(1, 2, 3)", ""),
    ("fn_arg_type_error", "fn f(a: Int) {\n}\nf(\"s\")", ""),
    ("fn_dynamic_arg_type", "fn f(a: Int) {\n}\nlet g = f\ng(\"s\")", ""),
    ("fn_return_type_runtime", "fn f(x) -> Int {\n return x\n}\noutln(f(1))\noutln(f(\"s\"))", ""),
    ("fn_return_type_static", "fn f() -> Int {\n return \"s\"\n}", ""),
    ("fn_missing_return", "fn f() -> Int {\n}", ""),
    ("fn_undefined", "nothere(1)", ""),
    ("fn_not_callable", "let x = 5\nx()", ""),
    ("fn_not_callable_runtime", "let v = 1\nlet n = 0\nwhile n < 1 {\n v = 5\n n = n + 1\n}\nv()", ""),
    ("fn_capture_error", "let x = 1\nfn f() {\n return x\n}", ""),
    ("fn_runaway_recursion", "fn f(n) {\n return f(n + 1)\n}\nout(\"x\")\nf(0)", ""),
    ("fn_error_in_callee", "fn div(a, b) {\n return a / b\n}\noutln(div(4, 2))\noutln(div(1, 0))", ""),
    ("fn_input", "fn ask() {\n out(\"? \")\n return in(a)\n}\noutln(ask() + ask())", "x\ny\n"),
    ("fn_shadow_function", "fn f() {\n return 1\n}\nif true {\n let f = 5\n outln(f)\n}\noutln(f())", ""),
    ("fn_nested", "fn outer(x) {\n fn inner(y) {\n  return y + 1\n }\n return inner(x) * 2\n}\noutln(outer(4))", ""),
    ("fn_in_loop_expr", "let i = 0\nwhile i < 3 {\n let f = fn(n) {\n  return n * n\n }\n out(f(i), \" \")\n i = i + 1\n}\noutln()", ""),
];

#[test]
fn the_corpus_behaves_identically_on_both_backends() {
    assert!(CORPUS.len() >= 90, "keep the corpus broad ({} programs)", CORPUS.len());
    for (name, source, input) in CORPUS {
        let _ = assert_consistent(name, source, input);
    }
}

#[test]
fn the_corpus_covers_successes_and_errors() {
    let (mut ok, mut failed) = (0, 0);
    for (name, source, input) in CORPUS {
        match assert_consistent(name, source, input).1 {
            Ok(()) => ok += 1,
            Err(_) => failed += 1,
        }
    }
    assert!(ok >= 40 && failed >= 40, "ok = {ok}, failed = {failed}");
}

#[test]
fn shipped_examples_agree() {
    for (name, source, input) in [
        ("hello", include_str!("../examples/hello.arg"), ""),
        ("interactive", include_str!("../examples/interactive.arg"), "alice\npizza\n"),
        ("arrays", include_str!("../examples/arrays.arg"), ""),
        ("functions", include_str!("../examples/functions.arg"), ""),
    ] {
        let (output, result) = assert_consistent(name, source, input);
        result.unwrap_or_else(|e| panic!("{name} failed: {e}"));
        assert!(!output.is_empty(), "{name}");
    }
}

#[test]
fn partial_output_before_an_error_matches() {
    let (output, result) = assert_consistent(
        "partial",
        "outln(\"one\")\nout(\"two\")\nlet z = 0\noutln(1 / z)\noutln(\"never\")",
        "",
    );
    assert_eq!(output, "one\ntwo");
    assert!(result.is_err());
}

#[test]
fn deep_recursion_is_safe_on_the_interpreter_thread() {
    // Close to the language limit: must succeed or fail with the call-depth error, never crash.
    let source = "fn down(n) {\n if n == 0 {\n  return 0\n }\n return 1 + down(n - 1)\n}\noutln(down(9900))";
    let (output, result) = assert_consistent("deep", source, "");
    assert_eq!(output, "9900\n");
    assert!(result.is_ok());
}

#[test]
fn interpreter_runs_programs_with_many_statements() {
    let source = "let i = 0\nlet sum = 0\nwhile i < 20000 {\n sum = sum + i\n i = i + 1\n}\noutln(sum)";
    let (output, _) = assert_consistent("loop", source, "");
    assert_eq!(output, "199990000\n");
}
