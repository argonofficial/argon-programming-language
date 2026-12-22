//! Closures: functions that use variables of the code around them. Every program runs on BOTH
//! backends (compiler + VM and the AST interpreter) and the helpers assert that output and
//! result (error kind, message, line, column) are identical.

use argon::errors::ErrorKind;
use argon::vm::gc::{self, Config};
use argon::{interpret_source_with_io, run_source_with_io, ArgonError};

type Outcome = (String, Result<(), ArgonError>);

fn on_vm(source: &str) -> Outcome {
    let mut out = Vec::new();
    let result = run_source_with_io(source, &mut out, &mut "".as_bytes());
    (String::from_utf8(out).unwrap(), result)
}

fn on_interpreter(source: &str) -> Outcome {
    let mut out = Vec::new();
    let result = interpret_source_with_io(source, &mut out, &mut "".as_bytes());
    (String::from_utf8(out).unwrap(), result)
}

fn both(source: &str) -> Outcome {
    let vm = on_vm(source);
    let interpreter = on_interpreter(source);
    assert_eq!(vm.0, interpreter.0, "backends printed different output for:\n{source}");
    assert_eq!(vm.1, interpreter.1, "backends disagree on the result for:\n{source}");
    vm
}

fn run(source: &str) -> String {
    let (output, result) = both(source);
    result.unwrap_or_else(|e| panic!("program failed: {e}\n--- source ---\n{source}"));
    output
}

fn err(source: &str) -> ArgonError {
    both(source).1.expect_err("program should fail")
}

#[test]
fn a_counter_keeps_its_own_state() {
    let source = "fn make_counter() {\n let count = 0\n return fn() {\n  count += 1\n  return count\n }\n}\nlet a = make_counter()\nlet b = make_counter()\noutln(a(), a(), a(), b())";
    assert_eq!(run(source), "1 2 3 1\n");
}

#[test]
fn parameters_are_captured() {
    assert_eq!(run("fn adder(n: Int) {\n return fn(x: Int) {\n  return x + n\n }\n}\nlet add5 = adder(5)\noutln(add5(1), add5(10))"), "6 15\n");
    // A captured parameter can be changed by the closure.
    assert_eq!(run("fn make(a: Int, b: Int) {\n return fn() {\n  a += b\n  return a\n }\n}\nlet f = make(1, 10)\noutln(f(), f(), f())"), "11 21 31\n");
}

#[test]
fn named_functions_use_variables_declared_before_them() {
    assert_eq!(run("let total = 100\nfn bump() {\n total += 1\n return total\n}\noutln(bump(), bump(), total)"), "101 102 102\n");
    assert_eq!(run("let g = 10\nfn show() {\n outln(g)\n}\nshow()\ng = 20\nshow()"), "10\n20\n");
    assert_eq!(run("let base = 100\nfn add(x: Int, y: Int = 1) {\n return base + x + y\n}\noutln(add(1), add(1, 2))"), "102 103\n");
}

#[test]
fn nested_named_functions_share_the_variables_of_their_function() {
    assert_eq!(run("fn outer() {\n let c = 0\n fn inc() {\n  c += 1\n  return c\n }\n inc()\n return inc()\n}\noutln(outer())"), "2\n");
    assert_eq!(run("fn outer(n: Int) {\n let total = 0\n fn walk(k: Int) {\n  if k == 0 {\n   return 0\n  }\n  total += k\n  return walk(k - 1)\n }\n walk(n)\n return total\n}\noutln(outer(4))"), "10\n");
}

#[test]
fn closures_capture_through_several_levels() {
    let source = "fn a() {\n let x = 1\n fn b() {\n  fn c() {\n   x += 1\n   return x\n  }\n  return c\n }\n return b()\n}\nlet c = a()\noutln(c(), c())";
    assert_eq!(run(source), "2 3\n");
}

#[test]
fn closures_from_one_scope_share_a_variable() {
    let source = "fn pair() {\n let v = 0\n let inc = fn() {\n  v += 1\n }\n let get = fn() {\n  return v\n }\n return [inc, get]\n}\nlet p = pair()\np[0]()\np[0]()\noutln(p[1]())";
    assert_eq!(run(source), "2\n");
}

#[test]
fn every_loop_iteration_has_its_own_variables() {
    assert_eq!(run("let fs = []\nfor (i in 0..<3) {\n fs.push(fn() {\n  return i * 10\n })\n}\noutln(fs[0](), fs[1](), fs[2]())"), "0 10 20\n");
    assert_eq!(run("let fs = []\nfor (x in [10, 20, 30]) {\n fs.push(fn() {\n  return x\n })\n}\noutln(fs[0](), fs[1](), fs[2]())"), "10 20 30\n");
    assert_eq!(run("let fs = []\nlet m = {a: 1, b: 2}\nfor (k, v in m) {\n fs.push(fn() {\n  return k + v\n })\n}\noutln(fs[0](), fs[1]())"), "a1 b2\n");
    assert_eq!(run("let fs = []\nlet i = 0\nwhile i < 3 {\n let j = i * 2\n fs.push(fn() {\n  return j\n })\n i += 1\n}\noutln(fs[0](), fs[1](), fs[2]())"), "0 2 4\n");
}

#[test]
fn a_function_can_refer_to_itself_through_its_variable() {
    assert_eq!(run("let fact = fn(n: Int) -> Int {\n if n <= 1 {\n  return 1\n }\n return n * fact(n - 1)\n}\noutln(fact(5))"), "120\n");
}

#[test]
fn closures_see_only_variables_declared_before_them() {
    // The inner `x` is declared after the closure: the closure keeps the outer one.
    assert_eq!(run("let x = 1\nif true {\n let g = fn() {\n  return x\n }\n let x = 2\n outln(g(), x)\n}"), "1 2\n");
    let e = err("fn f() {\n return later\n}\nlet later = 1\noutln(f())");
    assert_eq!(e.kind, ErrorKind::UndefinedVariable);
    assert_eq!(e.message, "undefined variable 'later'");
    assert_eq!(e.line, Some(2));
    let e = err("let f = f2\nlet f2 = fn() {\n return 1\n}");
    assert_eq!(e.message, "undefined variable 'f2'");
}

#[test]
fn a_closure_cannot_run_before_its_declaration_has() {
    let e = err("let n = 5\noutln(f())\nfn f() {\n return n\n}");
    assert_eq!(e.kind, ErrorKind::UndefinedVariable);
    assert!(e.message.starts_with("variable is used before it is initialized"), "{e}");
    assert_eq!(e.line, Some(2));
}

#[test]
fn closures_that_call_each_other() {
    let source = "let n = 0\nfn even(k: Int) {\n n += 1\n if k == 0 {\n  return true\n }\n return odd(k - 1)\n}\nfn odd(k: Int) {\n n += 1\n if k == 0 {\n  return false\n }\n return even(k - 1)\n}\noutln(even(10), odd(7), n)";
    assert_eq!(run(source), "true true 19\n");
}

#[test]
fn captured_variables_keep_their_declared_type() {
    assert_eq!(run("let n: Int = 0\nlet f = fn() {\n n = n + 5\n}\nf()\nf()\noutln(n)"), "10\n");
    let e = err("let n: Int = 0\nlet f = fn() {\n n = \"x\"\n}\nf()");
    assert_eq!(e.kind, ErrorKind::TypeMismatch);
    assert_eq!(e.line, Some(3));
    // Loop variables stay read-only inside a closure.
    let e = err("for (i in 0..<2) {\n let f = fn() {\n  i = 5\n }\n f()\n}");
    assert!(e.message.contains("loop variable"), "{e}");
}

#[test]
fn closures_work_with_error_handling_and_defer() {
    let source = "let log = []\nlet f = fn(k: Int) {\n contain {\n  if k == 2 {\n   raise \"boom\"\n  }\n  log.push(k)\n } recover e {\n  log.push(-1)\n }\n}\nf(1)\nf(2)\nf(3)\noutln(log)";
    assert_eq!(run(source), "[1, -1, 3]\n");
    assert_eq!(run("let log = []\nfn work() {\n let tag = \"t\"\n defer {\n  log.push(tag)\n }\n tag = \"u\"\n return 1\n}\nwork()\noutln(log)"), "[\"u\"]\n");
    assert_eq!(run("let fs = []\ncontain {\n raise \"x\"\n} recover e {\n fs.push(fn() {\n  return e.message\n })\n}\noutln(fs[0]())"), "x\n");
}

#[test]
fn closures_capture_switch_bindings() {
    assert_eq!(run("let r = []\nlet v: Any = 5\nswitch v {\n case Int as n => r.push(fn() {\n  return n * 2\n })\n default => outln(\"no\")\n}\noutln(r[0]())"), "10\n");
}

#[test]
fn closures_are_values() {
    assert_eq!(run("fn apply(f, x) {\n return f(x)\n}\nlet k = 3\noutln(apply(fn(v: Int) {\n return v * k\n}, 7))"), "21\n");
    assert_eq!(run("let c = 0\nlet ops = {inc: fn() {\n c += 1\n}, get: fn() {\n return c\n}}\nops[\"inc\"]()\nops[\"inc\"]()\noutln(ops[\"get\"]())"), "2\n");
    // Equal when they are the same closure; each evaluation of a declaration makes a new one.
    assert_eq!(run("fn mk() {\n let a = 1\n return fn() {\n  return a\n }\n}\nlet f = mk()\nlet g = mk()\noutln(f == f, f == g)"), "true false\n");
    assert_eq!(run("fn mk() {\n let a = 1\n return fn() {\n  return a\n }\n}\noutln(mk())"), "<fn>\n");
}

#[test]
fn runaway_recursion_through_a_closure_is_still_an_error() {
    let e = err("let f = fn(n: Int) {\n return f(n + 1)\n}\nf(0)");
    assert_eq!(e.kind, ErrorKind::StackOverflow);
    assert!(e.message.contains("call stack overflow"), "{e}");
}

#[test]
fn functions_that_use_no_variables_are_unchanged() {
    // Hoisting, forward calls and static argument checks work as before.
    assert_eq!(run("outln(twice(4))\nfn twice(n: Int) -> Int {\n return n * 2\n}"), "8\n");
    let e = err("fn add(a: Int, b: Int) -> Int {\n return a + b\n}\nadd(1, \"x\")");
    assert_eq!(e.kind, ErrorKind::TypeMismatch);
}

// -------------------------------------------------------- the collector and closures

const FREQUENT: Config = Config {
    enabled: true,
    min_threshold: 200,
    growth: 2.0,
};

fn run_gc(config: Config, source: &str) -> (String, gc::Stats) {
    gc::reset_stats();
    let output = gc::with_config(config, || {
        let mut out = Vec::new();
        run_source_with_io(source, &mut out, &mut "".as_bytes())
            .unwrap_or_else(|e| panic!("program failed: {e}\n{source}"));
        String::from_utf8(out).unwrap()
    });
    (output, gc::stats())
}

#[test]
fn a_closure_stored_in_the_variable_it_captures_is_collected() {
    // `f` captures its own variable: closure -> cell -> closure, a cycle `Rc` cannot free.
    let source = "let i = 0\nwhile i < 5000 {\n let f = fn() {\n  return f\n }\n i += 1\n}\noutln(\"done\")";
    let (output, stats) = run_gc(FREQUENT, source);
    assert_eq!(output, "done\n");
    assert!(stats.freed_objects >= 4_500, "{stats}");
}

#[test]
fn live_closures_survive_collection_in_stress_mode() {
    let source = "fn counter() {\n let n = 0\n return fn() {\n  n += 1\n  return n\n }\n}\nlet a = counter()\nlet b = counter()\nlet junk = 0\nwhile junk < 300 {\n let t = []\n t.push(t)\n let cyc = fn() {\n  return cyc\n }\n junk += 1\n}\noutln(a(), a(), b(), a())";
    let stress = Config {
        enabled: true,
        min_threshold: 3,
        growth: 0.0,
    };
    let (on, stats) = run_gc(stress, source);
    let (off, _) = run_gc(Config::DISABLED, source);
    assert_eq!(on, off);
    assert_eq!(on, "1 2 1 3\n");
    assert!(stats.freed_objects > 500, "{stats}");
}

// ------------------------------------------------------------------ the example

#[test]
fn the_closures_example_prints_the_same_on_both_backends() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/closures.arg");
    let source = std::fs::read_to_string(path).unwrap();
    assert_eq!(
        run(&source),
        "counters: 1 2 3 1\ntotal: 12\nitem 1\nitem 2\nitem 3\n5! = 120\n  computing 4\n  computing 5\n16 16 25\nOK clicked 2 times\n"
    );
}

#[test]
fn a_function_stored_in_a_struct_field_can_be_called() {
    let source = "struct Button {\n label: String\n on_click: Fn\n}\nlet clicks = 0\nlet b = Button(\"ok\", fn(n: Int) {\n clicks += n\n return clicks\n})\noutln(b.on_click(2), b.on_click(3), clicks)\nlet any_b: Any = b\noutln(any_b.on_click(10))";
    assert_eq!(run(source), "2 5 5\n15\n");
    let e = err("struct P {\n x: Int\n}\nlet p = P(1)\np.x()");
    assert_eq!(e.kind, ErrorKind::InvalidCall);
    assert!(e.message.contains("not a function"), "{e}");
    let e = err("let v: Any = [1]\nv.nothing()");
    assert!(e.message.contains("cannot read 'nothing'"), "{e}");
}

#[test]
fn struct_fields_and_parameters_declared_any_accept_every_value() {
    assert_eq!(run("struct B {\n v: Any\n}\nlet b = B(1)\nb.v = \"s\"\noutln(b.v)\nlet n = B(b)\noutln(n.v.v)"), "s\ns\n");
    assert_eq!(run("struct Node {\n id: Int\n next: Any\n}\nlet a = Node(1, 0)\na.next = a\noutln(a.next.next.id)"), "1\n");
}
