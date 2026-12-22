//! String interpolation, `if` as a value, slicing, `??` and `?.`, struct methods (`impl`),
//! generic arrays (`T[]`) and the `gc` module. Every program runs on BOTH backends (compiler +
//! VM and the AST interpreter) and the helpers assert identical output and results.

use argon::errors::ErrorKind;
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

// ------------------------------------------------------------------ interpolation

#[test]
fn interpolation_inserts_the_text_of_expressions() {
    assert_eq!(run("let name = \"Ada\"\nlet n = 3\noutln(f\"Hello {name}, you have {n + 1} items\")"), "Hello Ada, you have 4 items\n");
    assert_eq!(run("outln(f\"{1} {2.5} {true} {null} {[1, 2]}\")"), "1 2.5 true null [1, 2]\n");
    assert_eq!(run("outln(f\"{{literal}} and {1 + 1}\")"), "{literal} and 2\n");
    assert_eq!(run("let m = {a: 5}\noutln(f\"value={m[\"a\"]} done\")"), "value=5 done\n");
    assert_eq!(run("let x = 2\noutln(f\"outer {f\"inner {x}\"} end\")"), "outer inner 2 end\n");
    assert_eq!(run("outln(f\"tab\\there {1}\\n!\")"), "tab\there 1\n!\n");
    assert_eq!(run("let v = 7\noutln(typeof(f\"{v}\"), f\"\")"), "String \n");
}

#[test]
fn interpolation_cannot_be_shadowed_and_reports_errors() {
    // A user function called `str` does not change what an interpolation does.
    assert_eq!(run("fn str(x) {\n return \"SHADOWED\"\n}\noutln(f\"{5}\")"), "5\n");
    let e = err("outln(f\"a } b\")");
    assert_eq!(e.kind, ErrorKind::InvalidToken);
    assert!(e.message.contains("'}}'"), "{e}");
    let e = err("outln(f\"{}\")");
    assert_eq!(e.line, Some(1));
    // `f` followed by a space and a string is still two tokens (a syntax error, as before).
    assert!(on_vm("let f = 1\nf \"x\"").1.is_err());
}

// ------------------------------------------------------------------ if as a value

#[test]
fn if_is_an_expression() {
    assert_eq!(run("let score = 70\nlet label = if score >= 50 { \"pass\" } else { \"fail\" }\noutln(label)"), "pass\n");
    assert_eq!(run("fn grade(n: Int) {\n return if n >= 90 { \"A\" } else if n >= 80 { \"B\" } else { \"C\" }\n}\noutln(grade(95), grade(85), grade(10))"), "A B C\n");
    assert_eq!(run("let x = if 1 < 2 {\n 10\n} else {\n 20\n}\noutln(x)"), "10\n");
    assert_eq!(run("outln(if 3 > 2 { \"yes\" } else { \"no\" }, 1)"), "yes 1\n");
    // Only the chosen branch runs.
    assert_eq!(run("fn boom() {\n raise \"evaluated\"\n}\nlet x = if true { 1 } else { boom() }\noutln(x)"), "1\n");
}

#[test]
fn if_expression_errors() {
    let e = err("let x = if true { 1 }");
    assert_eq!(e.kind, ErrorKind::UnexpectedSyntax);
    assert!(e.message.contains("needs an 'else'"), "{e}");
    let e = err("let x = if 5 { 1 } else { 2 }");
    assert_eq!(e.line, Some(1));
}

// ------------------------------------------------------------------ slicing

#[test]
fn slices_use_the_ranges_of_for_loops() {
    let a = "let a = [10, 20, 30, 40, 50]\n";
    assert_eq!(run(&format!("{a}outln(a[1..3], a[1..<3], a[2..], a[..1], a[..<2])")), "[20, 30, 40] [20, 30] [30, 40, 50] [10, 20] [10, 20]\n");
    assert_eq!(run(&format!("{a}outln(a[-2..], a[0..-1], a[1..-2], a[..<-1])")), "[40, 50] [10, 20, 30, 40, 50] [20, 30, 40] [10, 20, 30, 40]\n");
    assert_eq!(run("let s = \"hello world\"\noutln(s[0..4], s[6..], s[..<5], s[-5..], s[1..<-1])"), "hello world hello world ello worl\n");
    assert_eq!(run(&format!("{a}let i = 1\noutln(a[i..i + 2], a[len(a) - 2..], a[1..<1], a[5..])")), "[20, 30, 40] [40, 50] [] []\n");
    // Typed arrays stay typed; the slice is a new array.
    assert_eq!(run("let a: Int[] = [1, 2, 3, 4]\nlet b = a[1..2]\nb.push(9)\noutln(b, a)"), "[2, 3, 9] [1, 2, 3, 4]\n");
    // Negative indexes (already supported) and slices cannot shadow each other.
    assert_eq!(run("let a = [1, 2, 3]\noutln(a[-1], \"abc\"[-2])\na[-1] = 9\noutln(a)"), "3 b\n[1, 2, 9]\n");
    assert_eq!(run("fn slice(a) {\n return \"nope\"\n}\noutln([1, 2, 3][0..1])"), "[1, 2]\n");
}

#[test]
fn slice_errors() {
    let e = err("let a = [1, 2, 3]\noutln(a[1..5])");
    assert_eq!(e.kind, ErrorKind::IndexOutOfBounds);
    assert!(e.message.contains("out of bounds for an array of length 3"), "{e}");
    assert_eq!(e.line, Some(2));
    let e = err("outln(\"abc\"[2..5])");
    assert!(e.message.contains("string of length 3"), "{e}");
    let e = err("let a = [1, 2, 3]\na[0..1] = 5");
    assert_eq!(e.kind, ErrorKind::UnexpectedSyntax);
    let e = err("outln(5[0..1])");
    assert_eq!(e.kind, ErrorKind::TypeMismatch);
}

// ------------------------------------------------------------------ ?? and ?.

#[test]
fn coalesce_picks_the_first_value_that_is_not_null() {
    assert_eq!(run("let a: Int? = null\nlet b: Int? = 4\noutln(a ?? 7, b ?? 7)"), "7 4\n");
    assert_eq!(run("let x = null\nlet y = null\noutln(x ?? y ?? \"z\")"), "z\n");
    // 0, "" and false are values, not null.
    assert_eq!(run("let z = 0\nlet e = \"\"\nlet f = false\noutln(z ?? 5, e ?? \"x\", f ?? true)"), "0  false\n");
    assert_eq!(run("fn boom() {\n raise \"evaluated\"\n}\nlet v = 1\noutln(v ?? boom())"), "1\n");
}

#[test]
fn null_safe_access_stops_at_null() {
    assert_eq!(run("struct P {\n name: String?\n}\nlet p = P(null)\nlet q = P(\"bo\")\noutln(p?.name, q?.name)"), "null bo\n");
    assert_eq!(run("let s: String? = null\nlet t: String? = \"abc\"\noutln(s?.upper(), t?.upper(), t?.length)"), "null ABC 3\n");
    assert_eq!(run("struct Inner {\n v: Int\n}\nstruct Outer {\n inner: Any\n}\nlet o = Outer(Inner(5))\nlet n = Outer(null)\noutln(o?.inner?.v, n?.inner?.v)"), "5 null\n");
    assert_eq!(run("struct P {\n name: String?\n}\nlet p = P(null)\noutln(p?.name ?? \"anonymous\")"), "anonymous\n");
    // The target is evaluated once.
    assert_eq!(run("let n = 0\nfn next() {\n n += 1\n return [n]\n}\noutln(next()?.length, n)"), "1 1\n");
    // `?` in types is unchanged.
    assert_eq!(run("let x: Int? = 5\noutln(x)\nfn f() -> Int? {\n return null\n}\noutln(f())"), "5\nnull\n");
}

// ------------------------------------------------------------------ methods (impl)

const PAIR: &str = "struct Pair {\n first: Int\n second: Int\n}\nimpl Pair {\n fn swap(self) -> Pair {\n  return Pair(self.second, self.first)\n }\n fn sum(self) -> Int {\n  return self.first + self.second\n }\n fn scaled(self, k: Int) -> Pair {\n  return Pair(self.first * k, self.second * k)\n }\n fn describe(self) -> String {\n  return f\"({self.first}, {self.second}) sum={self.sum()}\"\n }\n}\n";

#[test]
fn methods_are_called_on_values() {
    assert_eq!(run(&format!("{PAIR}let p = Pair(1, 2)\noutln(p.swap().first, p.sum(), p.scaled(10).second)\noutln(p.describe())")), "2 3 20\n(1, 2) sum=3\n");
}

#[test]
fn methods_dispatch_on_the_runtime_type() {
    let source = "struct Circle {\n r: Int\n}\nstruct Square {\n side: Int\n}\nimpl Circle {\n fn area(self) -> Int {\n  return 3 * self.r * self.r\n }\n}\nimpl Square {\n fn area(self) -> Int {\n  return self.side * self.side\n }\n}\nlet shapes: Any[] = [Circle(2), Square(3), Circle(1)]\nlet total = 0\nfor (s in shapes) {\n total += s.area()\n}\noutln(\"total area:\", total)";
    assert_eq!(run(source), "total area: 24\n");
}

#[test]
fn enums_have_methods_too() {
    let source = "enum Light {\n Red\n Green\n}\nimpl Light {\n fn next(self) -> Light {\n  return switch self {\n   case Light.Red => Light.Green\n   case Light.Green => Light.Red\n  }\n }\n}\noutln(Light.Red.next())\nlet l: Any = Light.Green\noutln(l.next())";
    assert_eq!(run(source), "Light.Green\nLight.Red\n");
}

#[test]
fn methods_call_methods_and_work_in_closures_and_null_safe_calls() {
    assert_eq!(run("struct C {\n n: Int\n}\nimpl C {\n fn inc(self) -> C {\n  return C(self.n + 1)\n }\n fn twice(self) -> C {\n  return self.inc().inc()\n }\n}\noutln(C(0).twice().n)"), "2\n");
    assert_eq!(run("struct C {\n n: Int\n}\nimpl C {\n fn dbl(self) -> Int {\n  return self.n * 2\n }\n}\nlet c = C(4)\nlet f = fn() {\n return c.dbl()\n}\noutln(f())"), "8\n");
    assert_eq!(run("struct C {\n n: Int\n}\nimpl C {\n fn dbl(self) -> Int {\n  return self.n * 2\n }\n}\nlet c: Any = null\nlet d = C(3)\noutln(c?.dbl(), d?.dbl())"), "null 6\n");
    assert_eq!(run("struct N {\n v: Int\n}\nimpl N {\n fn fact(self) -> Int {\n  if self.v <= 1 {\n   return 1\n  }\n  return self.v * N(self.v - 1).fact()\n }\n}\noutln(N(5).fact())"), "120\n");
}

#[test]
fn a_method_may_reuse_the_name_of_a_built_in_method() {
    let source = "struct Stack of T {\n items: T[]\n}\nimpl Stack of T {\n fn push(self, x: T) {\n  self.items.push(x)\n }\n fn size(self) -> Int {\n  return len(self.items)\n }\n}\nlet s = Stack of Int([])\ns.push(3)\ns.push(4)\noutln(s.size(), s.items)";
    assert_eq!(run(source), "2 [3, 4]\n");
}

#[test]
fn generic_impls_infer_their_type_parameters() {
    let source = "struct Box of T {\n v: T\n}\nimpl Box of T {\n fn get(self) -> T {\n  return self.v\n }\n fn put(self, x: T) {\n  self.v = x\n }\n}\nlet b = Box of Int(5)\nb.put(9)\noutln(b.get() + 1)\nlet s = Box of String(\"a\")\noutln(s.get() + \"b\")";
    assert_eq!(run(source), "10\nab\n");
}

#[test]
fn a_function_field_is_still_called_as_value_dot_field() {
    assert_eq!(run("struct C {\n f: Fn\n}\nlet c = C(fn() {\n return \"field\"\n})\noutln(c.f())"), "field\n");
}

#[test]
fn method_errors() {
    let e = err("struct P {\n x: Int\n}\nimpl P {\n fn f(a: Int) {\n  return a\n }\n}");
    assert_eq!(e.kind, ErrorKind::UnexpectedSyntax);
    assert!(e.message.contains("must be 'self'"), "{e}");
    let e = err("struct P {\n x: Int\n}\nlet p = P(1)\np.nothing()");
    assert!(e.message.contains("has no method or field 'nothing'"), "{e}");
    let e = err("struct P {\n x: Int\n}\nlet p: Any = P(1)\np.nothing()");
    assert_eq!(e.kind, ErrorKind::UndefinedFunction);
    assert!(e.message.contains("no method or function field"), "{e}");
    let e = err("struct P {\n x: Int\n}\nimpl P {\n fn add(self, n: Int) -> Int {\n  return self.x + n\n }\n}\nlet p = P(1)\np.add()");
    assert_eq!(e.kind, ErrorKind::InvalidCall);
    let e = err("struct P {\n x: Int\n}\nimpl P {\n fn add(self, n: Int) -> Int {\n  return self.x + n\n }\n}\nlet p = P(1)\np.add(\"s\")");
    assert_eq!(e.kind, ErrorKind::TypeMismatch);
    let e = err("let k = 5\nstruct P {\n x: Int\n}\nimpl P {\n fn f(self) -> Int {\n  return self.x + k\n }\n}");
    assert!(e.message.contains("uses variables of the code around the impl block"), "{e}");
    let e = err("if true {\n impl P {\n }\n}");
    assert!(e.message.contains("top level"), "{e}");
    // `impl` is not reserved: it is still an ordinary name elsewhere.
    assert_eq!(run("let impl = 3\noutln(impl + 1)"), "4\n");
}

#[test]
fn methods_work_across_modules() {
    let dir = std::env::temp_dir().join(format!("argon-methods-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("shapes.arg"),
        "export struct Rect {\n w: Int\n h: Int\n}\nimpl Rect {\n fn area(self) -> Int {\n  return self.w * self.h\n }\n fn grow(self, by: Int) -> Rect {\n  return Rect(self.w + by, self.h + by)\n }\n}\nexport fn make(w: Int, h: Int) -> Rect {\n return Rect(w, h)\n}\n",
    )
    .unwrap();
    let main = dir.join("main.arg");
    std::fs::write(
        &main,
        "from shapes import Rect, make\nlet r = make(2, 3)\noutln(r.area(), r.grow(1).area())\nlet direct = Rect(4, 5)\nlet items: Any[] = [r, direct]\nfor (x in items) {\n outln(x.area())\n}\n",
    )
    .unwrap();
    let vm = argon::run_file(&main).unwrap();
    let interpreted = argon::interpret_file(&main).unwrap();
    assert_eq!(vm, "6 12\n6\n20\n");
    assert_eq!(vm, interpreted);
    let _ = std::fs::remove_dir_all(&dir);
}

// ------------------------------------------------------------------ generic arrays

#[test]
fn generic_functions_take_arrays_of_their_type_parameter() {
    assert_eq!(run("fn first of T(items: T[]) -> T {\n return items[0]\n}\nlet a: Int[] = [5, 6]\nlet n: Int = first(a)\noutln(n + 1, first([\"x\", \"y\"]), first([1.5, 2.5]))"), "6 x 1.5\n");
    assert_eq!(run("fn last of T(items: T[]) -> T {\n return items[len(items) - 1]\n}\nlet s: String[] = [\"a\", \"b\"]\nlet r: String = last(s)\noutln(r.upper())"), "B\n");
    assert_eq!(run("fn count of T(items: T[]) -> Int {\n return len(items)\n}\noutln(count of Int([1, 2, 3]))"), "3\n");
    assert_eq!(run("fn first of T(items: T[]) -> T {\n return items[0]\n}\nfn second_first of T(items: T[]) -> T {\n return first(items)\n}\nlet a: Int[] = [7]\noutln(second_first(a))"), "7\n");
    assert_eq!(run("fn twice of T(x: T) -> T[] {\n return [x, x]\n}\nouteln\n".replace("outeln", "outln(twice(4), twice(\"s\"))").as_str()), "[4, 4] [\"s\", \"s\"]\n");
    assert_eq!(run("fn apply_all of T(items: T[], f: Fn) -> T[] {\n let result = []\n for (x in items) {\n  result.push(f(x))\n }\n return result\n}\noutln(apply_all([1, 2, 3], fn(v: Int) {\n return v * 2\n}))"), "[2, 4, 6]\n");
}

#[test]
fn generic_array_errors_and_remaining_limits() {
    let e = err("fn first of T(items: T[]) -> T {\n return items[0]\n}\nfirst(5)");
    assert_eq!(e.kind, ErrorKind::InvalidGeneric);
    let e = err("struct P {\n x: Int\n}\nlet a: P[] = []");
    assert!(e.message.contains("'P[]' is not supported"), "{e}");
    let e = err("fn f(items: Fn[]) {\n}");
    assert!(e.message.contains("arrays of functions"), "{e}");
}

// ------------------------------------------------------------------ the gc module

#[test]
fn the_gc_module_reports_on_the_collector() {
    let source = "from gc import collect, enabled, freed, collections, live, tracked, pause_total_ms, pause_max_ms\nstruct Node {\n links: Any[]\n}\nlet i = 0\nwhile i < 100 {\n let n = Node([])\n n.links.push(n)\n i += 1\n}\ncollect()\noutln(enabled(), collections() >= 1, freed() >= 190, tracked() >= freed(), live() >= 0)\noutln(pause_total_ms() >= 0.0, pause_max_ms() <= pause_total_ms())";
    argon::vm::gc::reset_stats();
    let on = argon::vm::gc::with_config(argon::vm::gc::Config::DEFAULT, || on_vm(source));
    assert_eq!(on.0, "true true true true true\ntrue true\n", "{:?}", on.1);
    // Without the collector the module still works; it reports that nothing runs.
    argon::vm::gc::reset_stats();
    let off = argon::vm::gc::with_config(argon::vm::gc::Config::DISABLED, || on_vm(source));
    assert_eq!(off.0, "false false false true true\ntrue true\n", "{:?}", off.1);
    // The interpreter has no collector either.
    let interpreted = on_interpreter(source);
    assert_eq!(interpreted.0, off.0);
}

// ------------------------------------------------------------------ the example

#[test]
fn the_syntax_example_prints_the_same_on_both_backends() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/syntax.arg");
    let source = std::fs::read_to_string(path).unwrap();
    assert_eq!(
        run(&source),
        "Hello Ada, you have 4 items {braces}\nA B C\n[1, 2, 3] [1, 2] [4, 5] [0, 1] [4, 5]\nhello world 5\nnobody bo\nnull ABC\n6 12\ntotal area: 18\n8 x\n"
    );
}
