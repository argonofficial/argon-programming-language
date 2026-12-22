//! Generic functions, structs and enums. Every program runs on both backends, which must agree.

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

const IDENTITY: &str = "fn identity of T(value: T) -> T {\n return value\n}\n";
const CONTAINER: &str = "struct Container of T {\n value: T\n}\n";
const PAIR: &str = "struct Pair of A, B {\n first: A\n second: B\n}\n";
const OPTION: &str = "enum Option of T {\n Some(T)\n None\n}\n";
const RESULT: &str = "enum Result of T, E {\n Ok(T)\n Err(E)\n}\n";

// ------------------------------------------------------------------ generic functions

#[test]
fn single_parameter_with_inference() {
    assert_eq!(ok(&format!("{IDENTITY}outln(identity(100), identity(\"Argon\"))")), "100 Argon\n");
    // The inferred types are real: Int arithmetic and String methods type-check.
    assert_eq!(ok(&format!("{IDENTITY}let n = identity(100)\noutln(n + 1)\nlet s = identity(\"abc\")\noutln(s.length)")), "101\n3\n");
}

#[test]
fn explicit_type_arguments() {
    assert_eq!(
        ok(&format!("{IDENTITY}let number = identity of Int(100)\nlet name = identity of String(\"Argon\")\noutln(number + 1, name.upper())")),
        "101 ARGON\n"
    );
    assert_eq!(fails(&format!("{IDENTITY}identity of Int(\"x\")")).kind, ErrorKind::TypeMismatch);
}

#[test]
fn multiple_parameters() {
    let program = "fn create_pair of A, B(first: A, second: B) {\n outln(first)\n outln(second)\n}\ncreate_pair(10, \"Hello\")\ncreate_pair of Int, String(10, \"Hello\")";
    assert_eq!(ok(program), "10\nHello\n10\nHello\n");
    assert_eq!(
        ok("fn pair of A, B(first: A, second: B) {\n outln(first)\n outln(second)\n}\npair(1, 2.5)"),
        "1\n2.5\n"
    );
}

#[test]
fn return_types_are_checked() {
    let program = |annotation: &str| format!("fn create_value of T(value: T) -> T {{\n return value\n}}\nlet result: {annotation} = create_value(50)\noutln(result)");
    assert_eq!(ok(&program("Int")), "50\n");
    assert_eq!(fails(&program("String")).kind, ErrorKind::TypeMismatch);
}

#[test]
fn recursion_and_nested_calls() {
    assert_eq!(
        ok("fn count_down of T(n: Int, marker: T) -> T {\n if n == 0 {\n  return marker\n }\n return count_down(n - 1, marker)\n}\noutln(count_down(5, \"done\"))"),
        "done\n"
    );
    assert_eq!(ok(&format!("{IDENTITY}outln(identity(identity(identity(7))) + 1)")), "8\n");
}

#[test]
fn calls_do_not_share_their_type_arguments() {
    assert_eq!(
        ok(&format!("{IDENTITY}let a = identity(1)\nlet b = identity(\"two\")\nlet c = identity(3.5)\noutln(a + 1, b + \"!\", c * 2.0)")),
        "2 two! 7.0\n"
    );
}

#[test]
fn conflicting_and_ambiguous_inference() {
    let same = "fn same of T(a: T, b: T) -> T {\n return a\n}\n";
    assert_eq!(ok(&format!("{same}outln(same(1, 2))")), "1\n");
    assert_eq!(fails(&format!("{same}same(1, \"x\")")).kind, ErrorKind::InvalidGeneric);
    // Nothing mentions T: it must be written out.
    assert_eq!(fails("fn make of T() -> T {\n return null\n}\nmake()").kind, ErrorKind::InvalidGeneric);
}

#[test]
fn generic_argument_diagnostics() {
    assert_eq!(fails(&format!("{IDENTITY}identity of Int, String(1)")).kind, ErrorKind::InvalidGeneric);
    assert_eq!(fails("fn f(x: Int) {\n}\nf of Int(1)").kind, ErrorKind::InvalidGeneric);
    assert_eq!(
        fails("fn maximum of T: Comparable(a: T, b: T) -> T {\n return a\n}").kind,
        ErrorKind::InvalidGeneric
    );
    // T exists only inside its declaration.
    assert_eq!(fails(&format!("{IDENTITY}let y: T = 1")).kind, ErrorKind::UnexpectedSyntax);
    assert_eq!(
        fails("fn outer of T(x: T) {\n fn inner(y: T) {\n }\n}").kind,
        ErrorKind::InvalidGeneric
    );
    assert_eq!(fails("fn f of T, T(x: T) {\n}").kind, ErrorKind::UnexpectedSyntax);
}

#[test]
fn of_remains_usable_as_a_name() {
    assert_eq!(ok("let of = 5\noutln(of + 1)"), "6\n");
}

// ------------------------------------------------------------------ structs

#[test]
fn plain_structs() {
    assert_eq!(
        ok("struct Point {\n x: Int\n y: Int\n}\nlet p = Point(3, 4)\noutln(p.x, p.y)\np.x = 10\np.y += 1\noutln(p)"),
        "3 4\nPoint(x: 10, y: 5)\n"
    );
    // Structs are shared like arrays.
    assert_eq!(ok("struct P {\n x: Int\n}\nlet a = P(1)\nlet b = a\nb.x = 9\noutln(a.x)"), "9\n");
    assert_eq!(ok("struct P {\n x: Int\n}\nfn getx(p) {\n return p.x\n}\noutln(getx(P(7)))"), "7\n");
    assert_eq!(
        ok("struct Bag {\n items: Int[]\n}\nlet b = Bag([1, 2])\nb.items.push(3)\noutln(b.items.length)"),
        "3\n"
    );
}

#[test]
fn generic_struct_single_parameter() {
    assert_eq!(
        ok(&format!("{CONTAINER}let number = Container of Int(100)\nlet text = Container of String(\"Hello\")\noutln(number.value, text.value)\noutln(number.value + 1, text.value.length)")),
        "100 Hello\n101 5\n"
    );
    assert_eq!(ok(&format!("{CONTAINER}let c = Container(5)\noutln(c.value + 1)")), "6\n");
}

#[test]
fn generic_struct_multiple_parameters_and_nesting() {
    assert_eq!(
        ok(&format!("{PAIR}let data = Pair of String, Int(\"Age\", 14)\noutln(data.first, data.second + 1)")),
        "Age 15\n"
    );
    assert_eq!(
        ok(&format!("{CONTAINER}{PAIR}let data = Pair(Container(100), Container(\"Argon\"))\noutln(data.first.value + 1)\noutln(data.second.value.length)")),
        "101\n5\n"
    );
}

#[test]
fn generic_struct_field_assignment_is_typed() {
    assert_eq!(
        ok(&format!("{CONTAINER}let c = Container of Int(1)\nc.value = 7\nc.value += 1\noutln(c.value)")),
        "8\n"
    );
    assert_eq!(
        fails(&format!("{CONTAINER}let c = Container of Int(1)\nc.value = \"x\"")).kind,
        ErrorKind::TypeMismatch
    );
}

#[test]
fn generic_structs_as_parameters_and_results() {
    let program = format!(
        "{CONTAINER}fn wrap of T(v: T) -> Container of T {{\n return Container(v)\n}}\nfn unwrap(c: Container of Int) -> Int {{\n return c.value\n}}\nlet w = wrap(5)\noutln(w.value + 1)\noutln(unwrap(Container(41)) + 1)\noutln(unwrap(wrap(9)))"
    );
    assert_eq!(ok(&program), "6\n42\n9\n");
    assert_eq!(
        fails(&format!("{CONTAINER}fn unwrap(c: Container of Int) -> Int {{\n return c.value\n}}\nunwrap(Container(\"x\"))")).kind,
        ErrorKind::TypeMismatch
    );
}

#[test]
fn struct_diagnostics() {
    assert_eq!(fails(&format!("{CONTAINER}Container of Int(\"x\")")).kind, ErrorKind::TypeMismatch);
    assert_eq!(fails(&format!("{CONTAINER}Container(1, 2)")).kind, ErrorKind::InvalidCall);
    assert_eq!(fails(&format!("{PAIR}Pair of Int(1, 2)")).kind, ErrorKind::InvalidGeneric);
    assert_eq!(fails(&format!("{CONTAINER}let c: Container = Container(1)")).kind, ErrorKind::InvalidGeneric);
    assert_eq!(
        fails(&format!("{CONTAINER}let c: Container of Int = Container(\"x\")")).kind,
        ErrorKind::TypeMismatch
    );
    assert_eq!(fails("struct P {\n x: Int\n}\nlet p = P(1)\noutln(p.z)").kind, ErrorKind::InvalidOperation);
    assert_eq!(fails("let q: Nope = 1").kind, ErrorKind::UnexpectedSyntax);
    assert_eq!(fails("struct A {\n x: Int\n x: Int\n}").kind, ErrorKind::InvalidGeneric);
    assert_eq!(fails("fn f() {\n struct A {\n }\n}").kind, ErrorKind::InvalidGeneric);
    assert_eq!(fails("struct A {\n x: Int\n}\nstruct A {\n y: Int\n}").kind, ErrorKind::DuplicateDeclaration);
}

// ------------------------------------------------------------------ enums

#[test]
fn option_construction_and_matching() {
    let program = format!(
        "{OPTION}let value = Option of Int.Some(100)\nlet empty = Option of Int.None\nswitch value {{\n case Option.Some(number) => outln(number + 1)\n case Option.None => outln(\"No value\")\n}}\nswitch empty {{\n case Option.Some(number) => outln(number)\n case Option.None => outln(\"No value\")\n}}"
    );
    assert_eq!(ok(&program), "101\nNo value\n");
}

#[test]
fn result_with_two_parameters() {
    let program = format!(
        "{RESULT}fn describe(r: Result of Int, String) -> String {{\n return switch r {{\n  case Result.Ok(value) => \"Success: \" + value\n  case Result.Err(error) => \"Error: \" + error\n }}\n}}\nlet result = Result of Int, String.Ok(200)\nlet failure = Result of Int, String.Err(\"Operation failed\")\noutln(describe(result))\noutln(describe(failure))\noutln(describe(Result.Ok(5)))"
    );
    assert_eq!(ok(&program), "Success: 200\nError: Operation failed\nSuccess: 5\n");
}

#[test]
fn plain_enums_and_equality() {
    assert_eq!(
        ok("enum Color {\n Red\n Green\n Blue\n}\nlet c = Color.Green\nswitch c {\n case Color.Red => outln(\"red\")\n case Color.Green => outln(\"green\")\n case Color.Blue => outln(\"blue\")\n}\noutln(Color.Red == Color.Red, Color.Red == Color.Blue)"),
        "green\ntrue false\n"
    );
    assert_eq!(ok(&format!("{OPTION}outln(Option of Int.Some(3), Option of Int.None)")), "Option.Some(3) Option.None\n");
    assert_eq!(
        ok(&format!("{OPTION}outln(Option of Int.Some(3) == Option of Int.Some(3), Option of Int.Some(3) == Option of Int.None)")),
        "true false\n"
    );
}

#[test]
fn generic_enums_in_generic_functions() {
    let program = format!(
        "{OPTION}fn first_or of T(o: Option of T, d: T) -> T {{\n return switch o {{\n  case Option.Some(v) => v\n  case Option.None => d\n }}\n}}\noutln(first_or(Option of Int.Some(7), 0))\noutln(first_or(Option of Int.None, 5))"
    );
    assert_eq!(ok(&program), "7\n5\n");
}

#[test]
fn nested_generic_enum_values() {
    let program = format!(
        "{OPTION}let n = Option of Option of Int.Some(Option of Int.Some(7))\nswitch n {{\n case Option.Some(inner) => switch inner {{\n  case Option.Some(x) => outln(x)\n  case Option.None => outln(\"none\")\n }}\n case Option.None => outln(\"none\")\n}}"
    );
    assert_eq!(ok(&program), "7\n");
}

#[test]
fn enum_values_in_functions_and_with_default() {
    assert_eq!(
        ok(&format!("{OPTION}fn find(n: Int) -> Option of Int {{\n if n > 0 {{\n  return Option.Some(n)\n }}\n return Option.None\n}}\nswitch find(4) {{\n case Option.Some(v) => outln(\"got\", v)\n default => outln(\"nothing\")\n}}\nswitch find(0) {{\n case Option.Some(v) => outln(\"got\", v)\n default => outln(\"nothing\")\n}}")),
        "got 4\nnothing\n"
    );
}

#[test]
fn enum_diagnostics() {
    assert_eq!(fails(&format!("{OPTION}Option of Int.Some(\"x\")")).kind, ErrorKind::TypeMismatch);
    assert_eq!(fails(&format!("{OPTION}Option of Int.Nope")).kind, ErrorKind::InvalidGeneric);
    assert_eq!(fails(&format!("{OPTION}Option of Int, String.None")).kind, ErrorKind::InvalidGeneric);
    assert_eq!(fails(&format!("{RESULT}Result of Int, String.Ok(1, 2)")).kind, ErrorKind::InvalidGeneric);
    // Exhaustiveness, duplicates and payload counts.
    assert_eq!(
        fails(&format!("{OPTION}switch Option of Int.None {{\n case Option.Some(v) => outln(v)\n}}")).kind,
        ErrorKind::InvalidSwitch
    );
    assert_eq!(
        fails(&format!("{OPTION}switch Option of Int.None {{\n case Option.None => outln(1)\n case Option.None => outln(2)\n case Option.Some(v) => outln(v)\n}}")).kind,
        ErrorKind::InvalidSwitch
    );
    assert_eq!(
        fails(&format!("{OPTION}switch Option of Int.None {{\n case Option.Some(a, b) => outln(a)\n default => outln(0)\n}}")).kind,
        ErrorKind::InvalidSwitch
    );
    assert_eq!(fails("enum E {\n A\n A\n}").kind, ErrorKind::InvalidGeneric);
}

// ------------------------------------------------------------------ compatibility and bytecode

#[test]
fn existing_programs_are_unaffected() {
    assert_eq!(
        ok("fn add(a: Int, b: Int) -> Int {\n return a + b\n}\nlet a = [3, 1, 2]\na.sort()\noutln(add(1, 2), a, \"x\".upper())\nswitch 2 {\n case 1 | 2 => outln(\"low\")\n default => outln(\"high\")\n}"),
        "3 [1, 2, 3] X\nlow\n"
    );
}

#[test]
fn structs_enums_and_generics_survive_a_bytecode_round_trip() {
    let source = format!(
        "{CONTAINER}{OPTION}fn wrap of T(v: T) -> Container of T {{\n return Container(v)\n}}\nlet c = wrap(5)\nc.value += 1\nswitch Option of Int.Some(c.value) {{\n case Option.Some(v) => outln(v)\n case Option.None => outln(0)\n}}"
    );
    let chunk = compile_source(&source).unwrap();
    let loaded = Chunk::from_bytes(&chunk.to_bytes()).unwrap();
    assert_eq!(chunk, loaded);
    let mut out = Vec::new();
    argon::run_chunk(&loaded, &mut out).unwrap();
    assert_eq!(String::from_utf8(out).unwrap(), "6\n");
}
