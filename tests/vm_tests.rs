//! End-to-end tests: every program goes through lexer, parser, compiler, bytecode and the VM.

use argon::compiler::bytecode::Chunk;
use argon::compiler::{Constant, Instruction};
use argon::errors::{ErrorKind, Position};
use argon::{run_chunk, run_source, run_source_to, ArgonError};

fn run(source: &str) -> String {
    run_source(source).unwrap_or_else(|e| panic!("program failed: {e}\n--- source ---\n{source}"))
}

fn run_err(source: &str) -> ArgonError {
    run_source(source).expect_err("program should fail")
}

/// Makes `v` a dynamic variable whose type the compiler cannot know (it ends up holding a String).
const OPAQUE: &str = "let v = 1\nlet n = 0\nwhile n < 1 {\n v = \"s\"\n n = n + 1\n}\n";

// ------------------------------------------------------------------ output

#[test]
fn prints_strings() {
    assert_eq!(run("outln(\"Hello World\")"), "Hello World\n");
}

#[test]
fn prints_integers() {
    assert_eq!(run("outln(100)"), "100\n");
    assert_eq!(run("outln(-5)"), "-5\n");
}

#[test]
fn prints_floats() {
    assert_eq!(run("outln(36.5)"), "36.5\n");
    assert_eq!(run("outln(2.0)"), "2.0\n");
    assert_eq!(run("outln(1 + 2.5)"), "3.5\n");
    assert_eq!(run("outln(10 / 4.0)"), "2.5\n");
}

#[test]
fn prints_booleans() {
    assert_eq!(run("outln(true)\noutln(false)"), "true\nfalse\n");
}

#[test]
fn prints_variable_values_and_appends_newline_per_call() {
    assert_eq!(run("let name = \"Argon\"\noutln(name)\noutln(name)"), "Argon\nArgon\n");
}

#[test]
fn prints_multiple_arguments_and_empty_calls() {
    assert_eq!(run("outln(\"a\", 1, 2.5, true)"), "a 1 2.5 true\n");
    assert_eq!(run("outln()"), "\n");
}

// --------------------------------------------------------------- variables

#[test]
fn static_variable_declarations() {
    let source = "let age: Int = 14\nlet name: String = \"Argon\"\nlet temperature: Float = 36.5\nlet active: Bool = true\noutln(age)\noutln(name)\noutln(temperature)\noutln(active)";
    assert_eq!(run(source), "14\nArgon\n36.5\ntrue\n");
}

#[test]
fn static_variables_can_be_reassigned_with_the_same_type() {
    assert_eq!(run("let age: Int = 14\nage = age + 1\noutln(age)"), "15\n");
}

#[test]
fn dynamic_variable_declarations_with_inference() {
    assert_eq!(
        run("let age = 14\nlet name = \"Argon\"\nlet active = true\nlet pi = 3.14\noutln(age, name, active, pi)"),
        "14 Argon true 3.14\n"
    );
}

#[test]
fn dynamic_variables_can_change_type() {
    assert_eq!(
        run("let data = 100\noutln(data)\ndata = \"Hello\"\noutln(data)\ndata = true\noutln(data)"),
        "100\nHello\ntrue\n"
    );
}

#[test]
fn any_annotation_is_dynamic() {
    assert_eq!(run("let x: Any = 1\nx = \"now a string\"\noutln(x)"), "now a string\n");
}

#[test]
fn static_type_mismatch_is_rejected_before_anything_runs() {
    let mut out = Vec::new();
    let err = run_source_to("outln(\"should not print\")\nlet age: Int = 14\nage = \"Hello\"", &mut out)
        .unwrap_err();
    assert_eq!(err.kind, ErrorKind::TypeMismatch);
    assert_eq!(err.line, Some(3));
    assert!(out.is_empty(), "compile errors must prevent execution");
    assert!(err.message.contains("age"));
}

#[test]
fn dynamic_value_assigned_to_static_variable_is_checked_at_runtime() {
    let err = run_err(&format!("{OPAQUE}let s: Int = v"));
    assert_eq!(err.kind, ErrorKind::TypeMismatch);
    assert!(err.message.contains("Int") && err.message.contains("String"), "{err}");
    // ...and passes when the dynamic value really is an Int.
    assert_eq!(run("let v = 1\nlet n = 0\nwhile n < 1 {\n v = 2\n n = n + 1\n}\nlet s: Int = v\noutln(s)"), "2\n");
}

#[test]
fn block_scoping_and_shadowing() {
    assert_eq!(
        run("let a = 1\nif true {\n let a = 2\n outln(a)\n}\noutln(a)"),
        "2\n1\n"
    );
}

#[test]
fn assignment_inside_blocks_updates_outer_variable() {
    assert_eq!(run("let a = 1\nif true {\n a = 5\n}\noutln(a)"), "5\n");
}

// -------------------------------------------------------------- arithmetic

#[test]
fn basic_arithmetic() {
    let source = "let a = 10\nlet b = 5\noutln(a + b)\noutln(a - b)\noutln(a * b)\noutln(a / b)\noutln(a % b)";
    assert_eq!(run(source), "15\n5\n50\n2\n0\n");
}

#[test]
fn arithmetic_precedence() {
    assert_eq!(run("outln(10 + 5 * 2)"), "20\n");
    assert_eq!(run("outln(2 + 3 * 4 - 1)"), "13\n");
    assert_eq!(run("outln(10 - 5 - 2)"), "3\n");
    assert_eq!(run("outln(100 / 10 / 5)"), "2\n");
    assert_eq!(run("outln(-2 * 3)"), "-6\n");
    assert_eq!(run("outln(10 - -5)"), "15\n");
}

#[test]
fn parentheses() {
    assert_eq!(run("outln((10 + 5) * 2)"), "30\n");
    assert_eq!(run("outln(((1 + 2)) * (3 + 4))"), "21\n");
}

#[test]
fn integer_division_truncates_and_modulo_keeps_sign() {
    assert_eq!(run("outln(7 / 2)\noutln(-7 / 2)\noutln(-7 % 3)\noutln(7 % -3)"), "3\n-3\n-1\n1\n");
}

#[test]
fn mixed_int_float_arithmetic_promotes_to_float() {
    assert_eq!(run("outln(1 + 2.0)\noutln(3 * 1.5)\noutln(5.5 % 2)"), "3.0\n4.5\n1.5\n");
}

#[test]
fn string_concatenation() {
    assert_eq!(run("let name = \"Argon\"\noutln(\"Hello, \" + name + \"!\")"), "Hello, Argon!\n");
}

#[test]
fn integer_overflow_is_an_error() {
    let err = run_err("outln(9223372036854775807 + 1)");
    assert_eq!(err.kind, ErrorKind::IntegerOverflow);
    assert_eq!(run_err("outln(9223372036854775807 * 2)").kind, ErrorKind::IntegerOverflow);
}

// ------------------------------------------------------------- comparisons

#[test]
fn comparison_operations() {
    let source = "let a = 10\nlet b = 20\noutln(a == b)\noutln(a != b)\noutln(a > b)\noutln(a < b)\noutln(a >= b)\noutln(a <= b)";
    assert_eq!(run(source), "false\ntrue\nfalse\ntrue\nfalse\ntrue\n");
}

#[test]
fn comparison_edge_cases() {
    assert_eq!(run("outln(10 >= 10, 10 <= 10, 10 > 10, 10 < 10)"), "true true false false\n");
    assert_eq!(run("outln(1 == 1.0, 2 < 2.5, 3.0 >= 3)"), "true true true\n");
    assert_eq!(run("outln(\"a\" < \"b\", \"b\" < \"a\", \"x\" == \"x\", \"x\" != \"y\")"), "true false true true\n");
    assert_eq!(run("outln(1 == \"1\", true == 1, true == true)"), "false false true\n");
}

// ---------------------------------------------------------------- logical

#[test]
fn logical_operations() {
    assert_eq!(run("outln(true && false)\noutln(true || false)\noutln(!true)"), "false\ntrue\nfalse\n");
    assert_eq!(run("outln(true && true, false || false, !false)"), "true false true\n");
}

#[test]
fn logical_precedence() {
    assert_eq!(run("outln(true || false && false)"), "true\n");
    assert_eq!(run("outln(!false && true)"), "true\n");
    assert_eq!(run("outln(1 < 2 && 2 < 3)"), "true\n");
}

#[test]
fn logical_operators_short_circuit() {
    assert_eq!(run("let z = 0\noutln(z != 0 && 10 / z > 1)"), "false\n");
    assert_eq!(run("let z = 0\noutln(z == 0 || 10 / z > 1)"), "true\n");
    // The right operand is still evaluated (and fails) when it is needed.
    assert_eq!(run_err("let z = 0\noutln(z == 0 && 10 / z > 1)").kind, ErrorKind::DivisionByZero);
}

#[test]
fn logical_operators_validate_booleans_at_runtime() {
    assert_eq!(run_err(&format!("{OPAQUE}outln(v && true)")).kind, ErrorKind::TypeMismatch);
    assert_eq!(run_err(&format!("{OPAQUE}outln(true && v)")).kind, ErrorKind::TypeMismatch);
    assert_eq!(run_err(&format!("{OPAQUE}outln(!v)")).kind, ErrorKind::TypeMismatch);
    assert_eq!(run_err(&format!("{OPAQUE}if v {{\n}}")).kind, ErrorKind::TypeMismatch);
}

// ------------------------------------------------------------ conditionals

#[test]
fn conditional_execution() {
    let template = |age: i32| {
        format!("let age = {age}\nif age >= 18 {{\n outln(\"Adult\")\n}} else {{\n outln(\"Minor\")\n}}")
    };
    assert_eq!(run(&template(20)), "Adult\n");
    assert_eq!(run(&template(14)), "Minor\n");
    assert_eq!(run(&template(18)), "Adult\n");
}

#[test]
fn if_without_else_and_else_if_chains() {
    assert_eq!(run("if false {\n outln(1)\n}\noutln(2)"), "2\n");
    let chain = |n: i32| {
        format!("let n = {n}\nif n < 0 {{\n outln(\"neg\")\n}} else if n == 0 {{\n outln(\"zero\")\n}} else {{\n outln(\"pos\")\n}}")
    };
    assert_eq!(run(&chain(-4)), "neg\n");
    assert_eq!(run(&chain(0)), "zero\n");
    assert_eq!(run(&chain(9)), "pos\n");
}

#[test]
fn nested_conditions() {
    let nested = |a: i32, b: i32| {
        format!(
            "let a = {a}\nlet b = {b}\nif a > 0 {{\n if b > 0 {{\n  outln(\"both\")\n }} else {{\n  outln(\"only a\")\n }}\n}} else {{\n if b > 0 {{\n  outln(\"only b\")\n }} else {{\n  outln(\"neither\")\n }}\n}}"
        )
    };
    assert_eq!(run(&nested(1, 1)), "both\n");
    assert_eq!(run(&nested(1, -1)), "only a\n");
    assert_eq!(run(&nested(-1, 1)), "only b\n");
    assert_eq!(run(&nested(-1, -1)), "neither\n");
}

#[test]
fn boolean_expressions_in_conditions() {
    assert_eq!(run("let a = 5\nif a > 1 && a < 10 || a == 100 {\n outln(\"in range\")\n}"), "in range\n");
}

#[test]
fn inference_does_not_leak_between_branches() {
    assert_eq!(run("let x = 1\nif false {\n x = \"s\"\n} else {\n outln(x + 1)\n}"), "2\n");
    assert_eq!(run("let a = 1\nif true {\n a = \"s\"\n}\noutln(a + \"x\")"), "sx\n");
}

// ------------------------------------------------------------------- loops

#[test]
fn while_loops() {
    assert_eq!(run("let count = 0\nwhile count < 3 {\n outln(count)\n count = count + 1\n}"), "0\n1\n2\n");
    assert_eq!(run("while false {\n outln(1)\n}\noutln(\"done\")"), "done\n");
    assert_eq!(
        run("let i = 1\nlet sum = 0\nwhile i <= 100 {\n sum = sum + i\n i = i + 1\n}\noutln(sum)"),
        "5050\n"
    );
}

#[test]
fn break_stops_the_loop() {
    assert_eq!(
        run("let i = 0\nwhile true {\n if i == 3 {\n  break\n }\n outln(i)\n i = i + 1\n}\noutln(\"after\")"),
        "0\n1\n2\nafter\n"
    );
}

#[test]
fn continue_skips_to_next_iteration() {
    assert_eq!(
        run("let i = 0\nwhile i < 6 {\n i = i + 1\n if i % 2 == 0 {\n  continue\n }\n outln(i)\n}"),
        "1\n3\n5\n"
    );
}

#[test]
fn break_and_continue_affect_only_the_innermost_loop() {
    let source = "let i = 0\nwhile i < 3 {\n i = i + 1\n let j = 0\n while true {\n  j = j + 1\n  if j == 2 {\n   continue\n  }\n  if j > 3 {\n   break\n  }\n  outln(i, j)\n }\n}";
    assert_eq!(run(source), "1 1\n1 3\n2 1\n2 3\n3 1\n3 3\n");
}

#[test]
fn loop_body_declarations_are_fresh_each_iteration() {
    assert_eq!(
        run("let i = 0\nwhile i < 3 {\n let sq = i * i\n outln(sq)\n i = i + 1\n}"),
        "0\n1\n4\n"
    );
}

// ------------------------------------------------------------ runtime errors

#[test]
fn undefined_variable_errors() {
    let err = run_err("outln(missing)");
    assert_eq!(err.kind, ErrorKind::UndefinedVariable);
    assert_eq!((err.line, err.column), (Some(1), Some(7)));
    assert!(err.message.contains("missing"));
    assert_eq!(run_err("missing = 1").kind, ErrorKind::UndefinedVariable);
}

#[test]
fn division_by_zero() {
    let err = run_err("let a = 10\nlet b = 0\noutln(a / b)");
    assert_eq!(err.kind, ErrorKind::DivisionByZero);
    assert_eq!(err.line, Some(3));
    assert_eq!(run_err("outln(10 % 0)").kind, ErrorKind::DivisionByZero);
    assert_eq!(run_err("outln(1.0 / 0.0)").kind, ErrorKind::DivisionByZero);
    assert_eq!(run_err("outln(1 / 0.0)").kind, ErrorKind::DivisionByZero);
}

#[test]
fn runtime_type_checking_of_dynamic_values() {
    let err = run_err(&format!("{OPAQUE}outln(v + [1])"));
    assert_eq!(err.kind, ErrorKind::InvalidOperation);
    assert!(err.message.contains("String"), "{err}");
    // A String followed by a number or Bool appends its text.
    assert_eq!(run(&format!("{OPAQUE}outln(v + 1, v + 2.5, v + true)")), "s1 s2.5 strue\n");
    assert_eq!(run_err(&format!("{OPAQUE}outln(v * 2)")).kind, ErrorKind::InvalidOperation);
    assert_eq!(run_err(&format!("{OPAQUE}outln(-v)")).kind, ErrorKind::InvalidOperation);
    assert_eq!(run_err(&format!("{OPAQUE}outln(v < 1)")).kind, ErrorKind::InvalidOperation);
    assert_eq!(run(&format!("{OPAQUE}outln(v + \"!\")")), "s!\n");
}

#[test]
fn output_before_a_runtime_error_is_preserved() {
    let mut out = Vec::new();
    let err = run_source_to("outln(\"before\")\nlet z = 0\noutln(1 / z)\noutln(\"after\")", &mut out).unwrap_err();
    assert_eq!(err.kind, ErrorKind::DivisionByZero);
    assert_eq!(String::from_utf8(out).unwrap(), "before\n");
}

#[test]
fn errors_carry_category_message_and_location() {
    let err = run_err("let ok = 1\noutln(ok +)");
    assert_eq!(err.kind, ErrorKind::MissingExpression);
    assert_eq!(err.category(), "Syntax");
    assert_eq!(err.line, Some(2));
    assert!(err.column.is_some());
    assert!(err.to_string().contains("line 2"));
    assert_eq!(run_err("outln(1 @ 2)").category(), "Lexical");
}

// ---------------------------------------------------------- raw bytecode

fn run_chunk_output(chunk: &Chunk) -> Result<String, ArgonError> {
    let mut out = Vec::new();
    run_chunk(chunk, &mut out)?;
    Ok(String::from_utf8(out).unwrap())
}

#[test]
fn stack_underflow() {
    let pos = Position::new(7, 3);
    for instruction in [Instruction::Add, Instruction::Pop, Instruction::Not, Instruction::Dup, Instruction::Negate] {
        let mut chunk = Chunk::new();
        chunk.emit(instruction, pos);
        chunk.emit(Instruction::Halt, pos);
        let err = run_chunk_output(&chunk).unwrap_err();
        assert_eq!(err.kind, ErrorKind::StackUnderflow, "{instruction}");
        assert_eq!(err.line, Some(7));
    }

    // Only one operand available for a binary instruction.
    let mut chunk = Chunk::new();
    let one = chunk.constants.add(Constant::Int(1)).unwrap();
    chunk.emit(Instruction::Constant(one), pos);
    chunk.emit(Instruction::Add, pos);
    chunk.emit(Instruction::Halt, pos);
    assert_eq!(run_chunk_output(&chunk).unwrap_err().kind, ErrorKind::StackUnderflow);

    // PRINT asks for more values than the stack holds.
    let mut chunk = Chunk::new();
    chunk.emit(Instruction::Constant(0), pos);
    chunk.constants.add(Constant::Int(1)).unwrap();
    chunk.emit(Instruction::PrintLine(2), pos);
    chunk.emit(Instruction::Halt, pos);
    assert_eq!(run_chunk_output(&chunk).unwrap_err().kind, ErrorKind::StackUnderflow);
}

#[test]
fn executes_hand_assembled_bytecode() {
    // let a = 10; let b = 20; outln(a + b)
    let mut chunk = Chunk::new();
    let ten = chunk.constants.add(Constant::Int(10)).unwrap();
    let twenty = chunk.constants.add(Constant::Int(20)).unwrap();
    chunk.local_count = 2;
    let at = Position::UNKNOWN;
    for instruction in [
        Instruction::Constant(ten),
        Instruction::StoreLocal(0),
        Instruction::Constant(twenty),
        Instruction::StoreLocal(1),
        Instruction::LoadLocal(0),
        Instruction::LoadLocal(1),
        Instruction::Add,
        Instruction::PrintLine(1),
        Instruction::Halt,
    ] {
        chunk.emit(instruction, at);
    }
    assert_eq!(run_chunk_output(&chunk).unwrap(), "30\n");
}

#[test]
fn eager_and_or_instructions_work() {
    let mut chunk = Chunk::new();
    let t = chunk.constants.add(Constant::Bool(true)).unwrap();
    let f = chunk.constants.add(Constant::Bool(false)).unwrap();
    let at = Position::UNKNOWN;
    for instruction in [
        Instruction::Constant(t),
        Instruction::Constant(f),
        Instruction::And,
        Instruction::Constant(t),
        Instruction::Constant(f),
        Instruction::Or,
        Instruction::PrintLine(2),
        Instruction::Halt,
    ] {
        chunk.emit(instruction, at);
    }
    assert_eq!(run_chunk_output(&chunk).unwrap(), "false true\n");
}

#[test]
fn compiled_bytecode_executes_through_the_vm() {
    let chunk = argon::compile_source("let a = 10\nlet b = 20\noutln(a + b)").unwrap();
    assert_eq!(run_chunk_output(&chunk).unwrap(), "30\n");
}

#[test]
fn vm_rejects_invalid_chunks_before_running() {
    let mut chunk = Chunk::new();
    chunk.emit(Instruction::Constant(0), Position::UNKNOWN);
    chunk.emit(Instruction::Halt, Position::UNKNOWN);
    assert_eq!(run_chunk_output(&chunk).unwrap_err().kind, ErrorKind::InvalidBytecode);
}

#[test]
fn reading_an_uninitialized_local_is_an_error() {
    let mut chunk = Chunk::new();
    chunk.local_count = 1;
    chunk.emit(Instruction::LoadLocal(0), Position::UNKNOWN);
    chunk.emit(Instruction::Halt, Position::UNKNOWN);
    let err = run_chunk_output(&chunk).unwrap_err();
    assert_eq!(err.kind, ErrorKind::InvalidBytecode);
    assert!(err.message.contains("uninitialized"));
}

#[test]
fn jump_if_false_requires_a_bool() {
    let mut chunk = Chunk::new();
    let one = chunk.constants.add(Constant::Int(1)).unwrap();
    chunk.emit(Instruction::Constant(one), Position::UNKNOWN);
    chunk.emit(Instruction::JumpIfFalse(0), Position::UNKNOWN);
    chunk.emit(Instruction::Halt, Position::UNKNOWN);
    assert_eq!(run_chunk_output(&chunk).unwrap_err().kind, ErrorKind::TypeMismatch);
}

// ------------------------------------------------------------- acceptance

const EXPECTED_ACCEPTANCE: &str = "Welcome to Argon\nArgon\n14\nDynamic typing works\n30\n200\n60\nComparison works\n0\n1\n2\n";

#[test]
fn initial_acceptance_program() {
    let source = r#"
let name: String = "Argon"
let age: Int = 14

let number = 100
number = "Dynamic typing works"

outln("Welcome to Argon")
outln(name)
outln(age)
outln(number)

let a = 10
let b = 20

outln(a + b)
outln(a * b)
outln((a + b) * 2)

if a < b {
    outln("Comparison works")
} else {
    outln("Comparison failed")
}

let count = 0

while count < 3 {
    outln(count)
    count = count + 1
}
"#;
    assert_eq!(run(source), EXPECTED_ACCEPTANCE);
}

#[test]
fn shipped_example_runs() {
    assert_eq!(run(include_str!("../examples/hello.arg")), EXPECTED_ACCEPTANCE);
}

// ------------------------------------------------- comments, null, out/in

use argon::{run_source_with_input, run_source_with_io};
use std::cell::RefCell;
use std::io::{self, BufRead, Read, Write};
use std::rc::Rc;

fn run_in(source: &str, input: &str) -> String {
    run_source_with_input(source, input)
        .unwrap_or_else(|e| panic!("program failed: {e}\n--- source ---\n{source}"))
}

fn run_in_err(source: &str, input: &str) -> ArgonError {
    run_source_with_input(source, input).expect_err("program should fail")
}

/// `v` ends up dynamic (unknown at compile time) and null at run time.
const OPAQUE_NULL: &str = "let v = 1\nlet n = 0\nwhile n < 1 {\n v = null\n n = n + 1\n}\n";

// ---- comments

#[test]
fn comments_do_not_affect_execution() {
    let source = "// This is a comment\noutln(\"Hello World\")\nlet age = 14 // This is also a comment\noutln(age) // after\n// end";
    assert_eq!(run(source), "Hello World\n14\n");
    assert_eq!(run("// nothing to do"), "");
}

#[test]
fn comment_markers_inside_strings_are_preserved() {
    assert_eq!(run("outln(\"https://example.com\")"), "https://example.com\n");
    assert_eq!(run("outln(\"a // b\") // c"), "a // b\n");
    assert_eq!(run("let url = \"//cdn\" // note\noutln(url)"), "//cdn\n");
}

// ---- null

#[test]
fn uninitialized_variable_is_null() {
    assert_eq!(run("let input\noutln(input)"), "null\n");
    assert_eq!(run("let a\nlet b\noutln(a, b)"), "null null\n");
}

#[test]
fn null_literal_and_equality() {
    assert_eq!(run("outln(null)"), "null\n");
    assert_eq!(run("let v\noutln(v == null, v != null, null == 0, 0 == null, \"\" == null)"), "true false false false false\n");
    assert_eq!(run("outln(null == null)"), "true\n");
}

#[test]
fn null_is_distinct_from_an_undefined_variable() {
    assert_eq!(run("let declared\noutln(declared)"), "null\n");
    let err = run_err("outln(undeclared)");
    assert_eq!(err.kind, ErrorKind::UndefinedVariable);
}

#[test]
fn dynamic_variables_can_move_between_null_and_values() {
    assert_eq!(run("let v\noutln(v)\nv = 5\noutln(v)\nv = null\noutln(v)\nv = \"s\"\noutln(v)"), "null\n5\nnull\ns\n");
}

#[test]
fn nullable_static_variables() {
    assert_eq!(run("let n: Int?\noutln(n)\nn = 5\noutln(n + 1)\nn = null\noutln(n)"), "null\n6\nnull\n");
    assert_eq!(run("let s: String? = null\noutln(s)\ns = \"x\"\noutln(s)"), "null\nx\n");
    assert_eq!(run("let b: Bool? = null\noutln(b)\nb = true\nif b {\n outln(\"yes\")\n}"), "null\nyes\n");
}

#[test]
fn null_cannot_violate_non_nullable_static_types() {
    assert_eq!(run_err("let a: Int").kind, ErrorKind::TypeMismatch);
    assert_eq!(run_err("let a: Int = 1\na = null").kind, ErrorKind::TypeMismatch);
    assert_eq!(run_err("let a: String = null").kind, ErrorKind::TypeMismatch);
    // Dynamic null stored into a static variable is caught at run time.
    let err = run_err(&format!("{OPAQUE_NULL}let s: Int = v"));
    assert_eq!(err.kind, ErrorKind::TypeMismatch);
    assert!(err.message.contains("Int") && err.message.contains("Null"), "{err}");
    // ...but is accepted by a nullable one, as is a real value of the right type.
    assert_eq!(run(&format!("{OPAQUE_NULL}let s: Int? = v\noutln(s)")), "null\n");
    assert_eq!(run("let v = 1\nlet n = 0\nwhile n < 1 {\n v = 7\n n = n + 1\n}\nlet s: Int? = v\noutln(s)"), "7\n");
    assert_eq!(run_err(&format!("{OPAQUE}let s: Int? = v")).kind, ErrorKind::TypeMismatch);
}

#[test]
fn null_operands_fail_at_runtime_when_unknown_statically() {
    let err = run_err(&format!("{OPAQUE_NULL}outln(\"a\" + v)"));
    assert_eq!(err.kind, ErrorKind::InvalidOperation);
    assert!(err.message.contains("Null"), "{err}");
    assert_eq!(run_err(&format!("{OPAQUE_NULL}outln(v + 1)")).kind, ErrorKind::InvalidOperation);
    assert_eq!(run_err(&format!("{OPAQUE_NULL}outln(-v)")).kind, ErrorKind::InvalidOperation);
    assert_eq!(run_err(&format!("{OPAQUE_NULL}outln(v < 1)")).kind, ErrorKind::InvalidOperation);
    assert_eq!(run_err(&format!("{OPAQUE_NULL}outln(!v)")).kind, ErrorKind::TypeMismatch);
    assert_eq!(run_err(&format!("{OPAQUE_NULL}if v {{\n}}")).kind, ErrorKind::TypeMismatch);
    // Nullable static operands fail the same way when they hold null.
    assert_eq!(run_err("let n: Int?\noutln(n + 1)").kind, ErrorKind::InvalidOperation);
}

// ---- out / outln

#[test]
fn out_prints_without_newline() {
    assert_eq!(run("out(\"a\")\nout(\"b\")\noutln(\"c\")"), "abc\n");
    assert_eq!(run("out(\"Enter anything: \")\noutln(\"Welcome!\")"), "Enter anything: Welcome!\n");
    assert_eq!(run("out(\"no newline\")"), "no newline");
}

#[test]
fn out_and_outln_print_every_value_kind() {
    assert_eq!(run("out(\"s\")\nout(42)\nout(2.5)\nout(true)\nout(null)"), "s422.5truenull");
    assert_eq!(run("outln(\"s\")\noutln(42)\noutln(2.5)\noutln(true)\noutln(null)"), "s\n42\n2.5\ntrue\nnull\n");
    assert_eq!(run("out(\"a\", 1, null, false)\noutln(\"b\", 2, null, true)"), "a 1 null falseb 2 null true\n");
    assert_eq!(run("out()\noutln()"), "\n");
}

#[test]
fn output_preserves_call_order() {
    let source = "out(1)\noutln(2)\nout(3)\nout(4)\noutln(5)\noutln(6)\nout(7)";
    assert_eq!(run(source), "12\n345\n6\n7");
}

// ---- input

#[test]
fn in_statement_stores_a_line() {
    let source = "let input\nout(\"Enter anything: \")\nin(input)\noutln(input)";
    assert_eq!(run_in(source, "hello world\n"), "Enter anything: hello world\n");
}

#[test]
fn in_strips_line_terminators_only() {
    assert_eq!(run_in("in(x)\noutln(\"[\" + x + \"]\")", "abc\n"), "[abc]\n");
    assert_eq!(run_in("in(x)\noutln(\"[\" + x + \"]\")", "abc\r\n"), "[abc]\n");
    assert_eq!(run_in("in(x)\noutln(\"[\" + x + \"]\")", "  spaced  \n"), "[  spaced  ]\n");
    assert_eq!(run_in("in(x)\noutln(\"[\" + x + \"]\")", "\n"), "[]\n");
    // Last line without a trailing newline is still a line.
    assert_eq!(run_in("in(x)\noutln(\"[\" + x + \"]\")", "tail"), "[tail]\n");
}

#[test]
fn in_reads_one_line_per_call() {
    assert_eq!(run_in("in(a)\nin(b)\nin(c)\noutln(c, b, a)", "one\ntwo\nthree\nfour\n"), "three two one\n");
}

#[test]
fn in_supports_reassigning_declared_variables() {
    let source = "let name = \"initial\"\noutln(name)\nin(name)\noutln(name)\nin(name)\noutln(name)";
    assert_eq!(run_in(source, "first\nsecond\n"), "initial\nfirst\nsecond\n");
    // Static String and nullable String targets work too.
    assert_eq!(run_in("let s: String = \"x\"\nin(s)\noutln(s)", "typed\n"), "typed\n");
    assert_eq!(run_in("let s: String?\nin(s)\noutln(s)", "maybe\n"), "maybe\n");
    // A variable that held another type is overwritten with a String.
    assert_eq!(run_in("let v = 123\nin(v)\noutln(v)", "now text\n"), "now text\n");
}

#[test]
fn input_stays_a_string() {
    assert_eq!(run_in("in(x)\noutln(x == \"42\", x == 42)", "42\n"), "true false\n");
    assert_eq!(run_in("in(x)\noutln(x == \"true\", x == true)", "true\n"), "true false\n");
    // No implicit numeric conversion: `+` appends the number's text (a String on the left), it
    // never adds, and every other arithmetic operator is an error.
    assert_eq!(run_in("in(x)\noutln(x + 1)", "42\n"), "421\n");
    assert_eq!(run_in_err("in(x)\noutln(x * 1)", "42\n").kind, ErrorKind::InvalidOperation);
    assert_eq!(run_in_err("in(x)\noutln(1 + x)", "42\n").kind, ErrorKind::InvalidOperation);
}

#[test]
fn in_as_an_expression() {
    assert_eq!(run_in("out(\"Enter anything: \")\noutln(in(input))", "typed\n"), "Enter anything: typed\n");
    assert_eq!(run_in("let answer = in(input)\noutln(answer)", "42\n"), "42\n");
    // The variable named in in(...) receives the value as well.
    assert_eq!(run_in("let answer = in(input)\noutln(answer, input)", "x\n"), "x x\n");
    // in() without a target just yields the line.
    assert_eq!(run_in("outln(in())\nlet s = in()\noutln(s + \"!\")", "a\nb\n"), "a\nb!\n");
    assert_eq!(run_in("in()\noutln(in())", "skipped\nkept\n"), "kept\n");
    // Usable inside larger expressions.
    assert_eq!(run_in("outln(\"Hello, \" + in(who) + \"!\")", "Ada\n"), "Hello, Ada!\n");
    let typed: &str = "let s: String = in(x)\noutln(s)";
    assert_eq!(run_in(typed, "ok\n"), "ok\n");
}

#[test]
fn input_expression_works_as_comparison_operand_and_in_conditions() {
    assert_eq!(run_in("if in(a) == \"yes\" {\n outln(\"Y\")\n} else {\n outln(\"N\")\n}", "yes\n"), "Y\n");
    assert_eq!(run_in("if in(a) == \"yes\" {\n outln(\"Y\")\n} else {\n outln(\"N\")\n}", "no\n"), "N\n");
    assert_eq!(
        run_in("while in(line) != \"q\" {\n outln(\"got: \" + line)\n}\noutln(\"bye\")", "x\ny\nq\nignored\n"),
        "got: x\ngot: y\nbye\n"
    );
}

#[test]
fn input_loop_until_sentinel() {
    let source = "let line\nlet total = 0\nwhile true {\n in(line)\n if line == \"quit\" {\n  break\n }\n out(line)\n out(\";\")\n total = total + 1\n}\noutln(total)";
    assert_eq!(run_in(source, "a\nb\nquit\nc\n"), "a;b;2\n");
}

#[test]
fn skipped_input_in_short_circuit_leaves_the_variable_untouched() {
    assert_eq!(run_in("let v = 1\nlet ok = false && in(v) == \"x\"\noutln(v + 1)", ""), "2\n");
    // The implicitly declared variable is still defined (null) when the input is skipped.
    assert_eq!(run_in("let ok = false && in(late) == \"x\"\noutln(late)", ""), "null\n");
    assert_eq!(run_in("let ok = true && in(late) == \"x\"\noutln(ok, late)", "x\n"), "true x\n");
}

#[test]
fn in_implicitly_declares_unknown_targets() {
    assert_eq!(run_in("in(input)\noutln(input)", "auto\n"), "auto\n");
    assert_eq!(
        run_in("if true {\n in(inner)\n outln(inner)\n}", "scoped\n"),
        "scoped\n"
    );
    assert_eq!(run_err("if true {\n in(inner)\n}\noutln(inner)").kind, ErrorKind::UndefinedVariable);
}

#[test]
fn input_into_non_string_static_types_is_rejected() {
    for source in ["let age: Int = 1\nin(age)", "let f: Float = 1.0\nin(f)", "let b: Bool = true\nin(b)", "let n: Int?\nin(n)"] {
        assert_eq!(run_in_err(source, "5\n").kind, ErrorKind::TypeMismatch, "{source}");
    }
}

#[test]
fn end_of_input_is_a_clear_error() {
    let err = run_in_err("in(x)", "");
    assert_eq!(err.kind, ErrorKind::EndOfInput);
    assert_eq!(err.category(), "IO");
    assert_eq!(err.line, Some(1));
    assert!(err.message.contains("end of input"));

    // Second read runs out: the error points at the second call, earlier output survives.
    let mut out = Vec::new();
    let err = run_source_with_io("out(\"first: \")\nin(a)\nout(\"second: \")\nin(b)", &mut out, &mut "one\n".as_bytes()).unwrap_err();
    assert_eq!(err.kind, ErrorKind::EndOfInput);
    assert_eq!(err.line, Some(4));
    assert_eq!(String::from_utf8(out).unwrap(), "first: second: ");

    // run_source (no input at all) behaves the same.
    assert_eq!(run_err("outln(in())").kind, ErrorKind::EndOfInput);
}

#[test]
fn invalid_utf8_input_is_an_io_error() {
    let mut out = Vec::new();
    let bytes: &[u8] = &[0xff, 0xfe, b'\n'];
    let err = run_source_with_io("in(x)", &mut out, &mut &bytes[..]).unwrap_err();
    assert_eq!(err.kind, ErrorKind::Io);
    assert!(err.message.contains("input"), "{err}");
}

/// Records writes, flushes and reads in the order the VM performs them.
#[derive(Clone, Default)]
struct Events(Rc<RefCell<Vec<String>>>);

impl Events {
    fn push(&self, event: impl Into<String>) {
        self.0.borrow_mut().push(event.into());
    }
    fn position(&self, wanted: &str) -> usize {
        self.0
            .borrow()
            .iter()
            .position(|e| e == wanted)
            .unwrap_or_else(|| panic!("event {wanted:?} missing in {:?}", self.0.borrow()))
    }
}

struct LoggingWriter(Events);

impl Write for LoggingWriter {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0.push(format!("write:{}", String::from_utf8_lossy(buf)));
        Ok(buf.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        self.0.push("flush");
        Ok(())
    }
}

struct LoggingReader {
    events: Events,
    data: io::Cursor<Vec<u8>>,
}

impl Read for LoggingReader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.events.push("read");
        self.data.read(buf)
    }
}

impl BufRead for LoggingReader {
    fn fill_buf(&mut self) -> io::Result<&[u8]> {
        self.events.push("read");
        self.data.fill_buf()
    }
    fn consume(&mut self, amount: usize) {
        self.data.consume(amount)
    }
}

#[test]
fn output_is_flushed_before_the_vm_blocks_on_input() {
    let events = Events::default();
    let mut writer = LoggingWriter(events.clone());
    let mut reader = LoggingReader {
        events: events.clone(),
        data: io::Cursor::new(b"Ada\n".to_vec()),
    };
    run_source_with_io("out(\"Enter: \")\nin(name)\noutln(name)", &mut writer, &mut reader).unwrap();

    let prompt = events.position("write:Enter: ");
    let flush = events.position("flush");
    let read = events.position("read");
    assert!(prompt < flush && flush < read, "prompt must be flushed before reading: {:?}", events.0.borrow());
    assert!(events.0.borrow().contains(&"write:Ada\n".to_string()));
}

#[test]
fn buffered_writers_keep_output_in_order_around_input() {
    let mut buffered = io::BufWriter::new(Vec::new());
    run_source_with_io(
        "out(\"A\")\nin(x)\nout(x)\nin(y)\noutln(y)",
        &mut buffered,
        &mut "b\nc\n".as_bytes(),
    )
    .unwrap();
    assert_eq!(String::from_utf8(buffered.into_inner().unwrap()).unwrap(), "Abc\n");
}

#[test]
fn hand_assembled_io_bytecode() {
    // NULL; PRINT 1; READ_INPUT; PRINT_LINE 1
    let mut chunk = Chunk::new();
    let at = Position::UNKNOWN;
    for instruction in [
        Instruction::Null,
        Instruction::Print(1),
        Instruction::ReadInput,
        Instruction::PrintLine(1),
        Instruction::Halt,
    ] {
        chunk.emit(instruction, at);
    }
    let mut out = Vec::new();
    argon::run_chunk_with_input(&chunk, &mut out, &mut "typed\n".as_bytes()).unwrap();
    assert_eq!(String::from_utf8(out).unwrap(), "nulltyped\n");

    // READ_INPUT with an empty source reports end of input through run_chunk too.
    let err = run_chunk_output(&chunk).unwrap_err();
    assert_eq!(err.kind, ErrorKind::EndOfInput);
}

#[test]
fn interactive_acceptance_program() {
    let source = r#"
// Argon interactive input example

let username

out("Enter your username: ")
in(username)

out("Hello, ")
outln(username)

// Input as an expression

let favorite = in(input)
outln("Your favorite thing is: " + favorite)

// Null variable

let temporary
outln(temporary)
"#;
    let expected = "Enter your username: Hello, alice\nYour favorite thing is: pizza\nnull\n";
    assert_eq!(run_in(source, "alice\npizza\n"), expected);
    assert_eq!(run_in(include_str!("../examples/interactive.arg"), "alice\npizza\n"), expected);
    // Windows line endings behave identically.
    assert_eq!(run_in(source, "alice\r\npizza\r\n"), expected);
}

#[test]
fn earlier_acceptance_programs_still_pass() {
    assert_eq!(run(include_str!("../examples/hello.arg")), EXPECTED_ACCEPTANCE);
}

// ------------------------------------------------- arrays

/// `v` is an Int at run time but `Any` to the compiler.
const DYN_INT: &str = "let v = \"s\"\nlet n = 0\nwhile n < 1 {\n v = 5\n n = n + 1\n}\n";
/// `v` is a Float at run time but `Any` to the compiler.
const DYN_FLOAT: &str = "let v = \"s\"\nlet n = 0\nwhile n < 1 {\n v = 1.5\n n = n + 1\n}\n";
/// `v` is an array at run time but `Any` to the compiler.
const DYN_ARRAY: &str = "let v = 0\nlet n = 0\nwhile n < 1 {\n v = [1, 2]\n n = n + 1\n}\n";
/// `alias` refers to the `Int[]` object `typed`, but the compiler only sees an `Any`.
const TYPED_ALIAS: &str = "let typed: Int[] = [1, 2]\nlet alias = 0\nlet i = 0\nwhile i < 1 {\n alias = typed\n i = i + 1\n}\n";

// ---- literals and printing

#[test]
fn array_literals_of_every_value_kind() {
    assert_eq!(run("let numbers = [10, 20, 30, 40, 50]\noutln(numbers)"), "[10, 20, 30, 40, 50]\n");
    assert_eq!(run("let names = [\"John\", \"Alex\", \"David\"]\noutln(names)"), "[\"John\", \"Alex\", \"David\"]\n");
    assert_eq!(run("let mixed = [10, \"Hello\", true]\noutln(mixed)"), "[10, \"Hello\", true]\n");
    assert_eq!(run("outln([1.5, 2.0, null, false])"), "[1.5, 2.0, null, false]\n");
    assert_eq!(run("outln([1 + 2, \"a\" + \"b\", 2 * 3.5])"), "[3, \"ab\", 7.0]\n");
}

#[test]
fn empty_and_nested_arrays() {
    assert_eq!(run("let empty = []\nlet values = [1, 2, 3]\noutln(empty, values)"), "[] [1, 2, 3]\n");
    assert_eq!(run("outln([[1, 2], [], [3]])"), "[[1, 2], [], [3]]\n");
    assert_eq!(run("outln([[[]]])"), "[[[]]]\n");
}

#[test]
fn arrays_print_through_out_and_mixed_arguments() {
    assert_eq!(run("out([1])\nout([2])"), "[1][2]");
    assert_eq!(run("outln(\"list:\", [1, \"a\"])"), "list: [1, \"a\"]\n");
    assert_eq!(run("outln(\"plain\")"), "plain\n"); // only strings *inside* arrays are quoted
}

#[test]
fn strings_inside_arrays_are_escaped() {
    let source = r#"outln(["a\"b", "c\nd", "e\\f"])"#;
    assert_eq!(run(source), "[\"a\\\"b\", \"c\\nd\", \"e\\\\f\"]\n");
}

// ---- indexing

#[test]
fn indexing_is_zero_based() {
    assert_eq!(run("let numbers = [10, 20, 30]\noutln(numbers[0])\noutln(numbers[1])\noutln(numbers[2])"), "10\n20\n30\n");
    assert_eq!(run("let a = [10, 20, 30]\nlet i = 1\noutln(a[i], a[i + 1], a[2 - 2], a[a.length - 1])"), "20 30 10 30\n");
    assert_eq!(run("outln([10, 20][1])"), "20\n");
    assert_eq!(run("let g = [[1, 2], [3, 4]]\noutln(g[1][0], g[0][1])"), "3 2\n");
    assert_eq!(run("let n = [\"x\", \"y\"]\nout(n[0] + n[1])"), "xy");
}

#[test]
fn indexing_returns_the_same_nested_array_not_a_copy() {
    assert_eq!(run("let g = [[1]]\nlet inner = g[0]\ninner.push(2)\noutln(g)"), "[[1, 2]]\n");
}

#[test]
fn out_of_bounds_reads_report_index_and_length() {
    let err = run_err("let numbers = [10, 20, 30]\noutln(numbers[3])");
    assert_eq!(err.kind, ErrorKind::IndexOutOfBounds);
    assert_eq!(err.category(), "Array");
    assert!(err.message.contains('3') && err.message.contains("length 3"), "{err}");
    assert_eq!((err.line, err.column), (Some(2), Some(14)));
    assert_eq!(run_err("outln([1][9223372036854775807])").kind, ErrorKind::IndexOutOfBounds);
}

#[test]
fn reading_an_empty_array_is_an_error() {
    let err = run_err("let e = []\noutln(e[0])");
    assert_eq!(err.kind, ErrorKind::IndexOutOfBounds);
    assert!(err.message.contains("empty"), "{err}");
}

#[test]
fn negative_indexes_count_from_the_end() {
    assert_eq!(run("let a = [1, 2, 3]\noutln(a[-1], a[-3])\na[-2] = 20\noutln(a, a.remove(-1), a)"), "3 1\n[1, 20] 3 [1, 20]\n");
    let err = run_err("outln([1, 2][-3])");
    assert_eq!(err.kind, ErrorKind::IndexOutOfBounds);
    assert!(err.message.contains("-3") && err.message.contains("length 2"), "{err}");
}

#[test]
fn non_integer_indexes_are_rejected_at_runtime_when_unknown_statically() {
    for (prefix, found) in [(OPAQUE, "String"), (DYN_FLOAT, "Float"), (OPAQUE_NULL, "Null")] {
        let err = run_err(&format!("{prefix}outln([1][v])"));
        assert_eq!(err.kind, ErrorKind::InvalidIndex);
        assert!(err.message.contains(found), "{err}");
    }
    assert_eq!(run_err(&format!("{DYN_FLOAT}let a = [1]\na[v] = 2")).kind, ErrorKind::InvalidIndex);
    assert_eq!(run_err(&format!("{OPAQUE}let a = [1]\na.remove(v)")).kind, ErrorKind::InvalidIndex);
}

// ---- element assignment

#[test]
fn elements_can_be_reassigned() {
    assert_eq!(run("let numbers = [10, 20, 30]\nnumbers[0] = 100\nnumbers[1] = 200\noutln(numbers[0])\noutln(numbers[1])"), "100\n200\n");
    assert_eq!(run("let a = [1, 2]\na[0] = \"now text\"\na[1] = null\noutln(a)"), "[\"now text\", null]\n");
    assert_eq!(run("let g = [[1, 2], [3]]\ng[0][1] = 9\ng[1] = []\noutln(g)"), "[[1, 9], []]\n");
}

#[test]
fn assignment_updates_the_original_array() {
    assert_eq!(run("let a = [1, 2]\nlet b = a\nb[0] = 99\noutln(a, b)"), "[99, 2] [99, 2]\n");
    assert_eq!(run("let a = [1]\nlet b = a\nb.push(2)\na.push(3)\noutln(a, b)"), "[1, 2, 3] [1, 2, 3]\n");
    assert_eq!(
        run("let a = [1, 2, 3]\nlet i = 0\nwhile i < a.length {\n a[i] = a[i] * 2\n i = i + 1\n}\noutln(a)"),
        "[2, 4, 6]\n"
    );
}

#[test]
fn invalid_element_assignments_are_errors() {
    assert_eq!(run_err("let a = [1]\na[1] = 5").kind, ErrorKind::IndexOutOfBounds);
    // Negative indexes count from the end: -1 is valid, -2 is past the start of a 1-element array.
    assert_eq!(run_err("let a = [1]\na[-2] = 5").kind, ErrorKind::IndexOutOfBounds);
    assert_eq!(run_err("let a = [1]\na[1.5] = 5").kind, ErrorKind::InvalidIndex);
    assert_eq!(run("let a = [1]\na[-1] = 5\noutln(a)"), "[5]\n");
    let err = run_err("let e = []\ne[0] = 1");
    assert_eq!(err.kind, ErrorKind::IndexOutOfBounds);
    assert!(err.message.contains("empty"));
}

// ---- push / pop / length / remove / clear / contains

#[test]
fn push_appends() {
    assert_eq!(run("let numbers = [10, 20]\nnumbers.push(30)\noutln(numbers)"), "[10, 20, 30]\n");
    assert_eq!(
        run("let a = []\na.push(1)\na.push(\"two\")\na.push(null)\na.push([3])\na.push(4.5)\noutln(a)"),
        "[1, \"two\", null, [3], 4.5]\n"
    );
    assert_eq!(run("let a = []\noutln(a.push(1))\noutln(a)"), "null\n[1]\n");
}

#[test]
fn pop_removes_and_returns_the_last_element() {
    assert_eq!(run("let numbers = [10, 20, 30]\nlet removed = numbers.pop()\noutln(removed)\noutln(numbers)"), "30\n[10, 20]\n");
    assert_eq!(run("let a = [1, 2]\noutln(a.pop(), a.pop(), a.pop(), a.length)"), "2 1 null 0\n");
}

#[test]
fn pop_on_an_empty_array_returns_null() {
    assert_eq!(run("let e = []\noutln(e.pop())"), "null\n");
    assert_eq!(run("outln([].pop())"), "null\n");
}

#[test]
fn length_counts_elements() {
    assert_eq!(run("let numbers = [10, 20, 30]\noutln(numbers.length)"), "3\n");
    assert_eq!(run("let e = []\noutln(e.length, [].length, [[1, 2], [3]].length)"), "0 0 2\n");
    assert_eq!(run("let a = [1]\na.push(2)\na.pop()\na.push(3)\na.push(4)\noutln(a.length)"), "3\n");
}

#[test]
fn remove_deletes_at_an_index_and_returns_the_element() {
    assert_eq!(run("let numbers = [10, 20, 30]\nnumbers.remove(1)\noutln(numbers)"), "[10, 30]\n");
    assert_eq!(run("let a = [10, 20, 30]\noutln(a.remove(0), a)\noutln(a.remove(1), a)"), "10 [20, 30]\n30 [20]\n");
}

#[test]
fn remove_reports_invalid_indexes() {
    assert_eq!(run_err("let a = [1, 2]\na.remove(2)").kind, ErrorKind::IndexOutOfBounds);
    assert_eq!(run_err("let a = [1, 2]\na.remove(-3)").kind, ErrorKind::IndexOutOfBounds);
    assert_eq!(run_err("let a = [1, 2]\na.remove(\"x\")").kind, ErrorKind::InvalidIndex);
    assert_eq!(run("let a = [1, 2]\noutln(a.remove(-1), a)"), "2 [1]\n");
    let err = run_err("let e = []\ne.remove(0)");
    assert_eq!(err.kind, ErrorKind::IndexOutOfBounds);
    assert!(err.message.contains("empty"));
}

#[test]
fn clear_empties_the_array() {
    assert_eq!(run("let numbers = [10, 20, 30]\nnumbers.clear()\noutln(numbers)"), "[]\n");
    assert_eq!(run("let a = [1, 2]\noutln(a.clear())\noutln(a.length)\na.push(9)\noutln(a)"), "null\n0\n[9]\n");
    assert_eq!(run("let e = []\ne.clear()\noutln(e)"), "[]\n");
}

#[test]
fn contains_uses_language_equality() {
    assert_eq!(run("let numbers = [10, 20, 30]\noutln(numbers.contains(20))\noutln(numbers.contains(50))"), "true\nfalse\n");
    assert_eq!(run("outln([1].contains(1.0), [1.5].contains(1.5), [\"a\"].contains(\"a\"), [null].contains(null))"), "true true true true\n");
    assert_eq!(run("outln([1, 2].contains(\"1\"), [1].contains(true), [].contains(1), [0].contains(null))"), "false false false false\n");
    assert_eq!(run("outln([[1, 2]].contains([1, 2]), [[1, 2]].contains([2, 1]))"), "true false\n");
}

// ---- iteration

#[test]
fn while_loops_iterate_arrays() {
    assert_eq!(
        run("let numbers = [10, 20, 30]\nlet i = 0\n\nwhile i < numbers.length {\n    outln(numbers[i])\n    i = i + 1\n}"),
        "10\n20\n30\n"
    );
    assert_eq!(
        run("let a = [1, 2, 3, 4]\nlet i = 0\nlet sum = 0\nwhile i < a.length {\n sum = sum + a[i]\n i = i + 1\n}\noutln(sum)"),
        "10\n"
    );
    assert_eq!(run("let a = [1, 2, 3]\nwhile a.length > 0 {\n outln(a.pop())\n}"), "3\n2\n1\n");
    assert_eq!(
        run("let a = [1, 2, 3, 4, 5, 6]\nlet i = 0\nwhile i < a.length {\n if a[i] % 2 == 0 {\n  i = i + 1\n  continue\n }\n out(a[i])\n i = i + 1\n}"),
        "135"
    );
}

// ---- concatenation

#[test]
fn concatenation_builds_a_new_array() {
    assert_eq!(run("let first = [1, 2]\nlet second = [3, 4]\nlet combined = first + second\noutln(combined)"), "[1, 2, 3, 4]\n");
    assert_eq!(run("let a = [1, 2]\nlet b = [3]\nlet c = a + b\noutln(a, b)"), "[1, 2] [3]\n");
    assert_eq!(run("outln([] + [], [1] + [], [] + [2], [1] + [2] + [3])"), "[] [1] [2] [1, 2, 3]\n");
    assert_eq!(run("let a = [1]\noutln(a + a)"), "[1, 1]\n");
}

#[test]
fn concatenation_results_are_independent_of_the_inputs() {
    let source = "let a = [1, 2]\nlet b = [3]\nlet c = a + b\nc.push(4)\nc[0] = 99\na.push(7)\noutln(a)\noutln(b)\noutln(c)";
    assert_eq!(run(source), "[1, 2, 7]\n[3]\n[99, 2, 3, 4]\n");
}

#[test]
fn concatenation_shares_nested_elements() {
    // The new array is a new container; the elements it holds are the same objects.
    assert_eq!(run("let g = [[1]]\nlet h = g + []\nh[0][0] = 5\nh.push(2)\noutln(g, h)"), "[[5]] [[5], 2]\n");
}

#[test]
fn concatenation_of_unknown_types_is_resolved_at_runtime() {
    assert_eq!(run(&format!("{DYN_ARRAY}outln(v + [3], [0] + v)")), "[1, 2, 3] [0, 1, 2]\n");
    let err = run_err(&format!("{DYN_ARRAY}outln(v + 1)"));
    assert_eq!(err.kind, ErrorKind::InvalidOperation);
    assert!(err.message.contains("Any[]") && err.message.contains("Int"), "{err}");
}

// ---- static and dynamic typing

#[test]
fn dynamic_arrays_accept_any_values() {
    assert_eq!(run("let values = [10, \"Hello\", true]\nvalues.push(null)\nvalues[0] = [1]\noutln(values)"), "[[1], \"Hello\", true, null]\n");
}

#[test]
fn typed_arrays_enforce_their_element_type() {
    assert_eq!(run("let numbers: Int[] = []\nnumbers.push(10)\nnumbers.push(20)\noutln(numbers)"), "[10, 20]\n");
    assert_eq!(run("let names: String[] = [\"Alex\", \"John\"]\noutln(names)"), "[\"Alex\", \"John\"]\n");
    assert_eq!(run("let f: Float[] = [1.5, 2.0]\nlet b: Bool[] = [true, false]\noutln(f, b)"), "[1.5, 2.0] [true, false]\n");
    assert_eq!(run("let n: Int[] = [5]\nn[0] = n[0] + 1\noutln(n[0] + 1, n)"), "7 [6]\n");
}

#[test]
fn spec_static_array_example_is_a_type_error() {
    let source = "let numbers: Int[] = []\n\nnumbers.push(10)\nnumbers.push(20)\n\n// This must produce a type error.\nnumbers.push(\"Hello\")\n";
    let mut out = Vec::new();
    let err = run_source_to(source, &mut out).unwrap_err();
    assert_eq!(err.kind, ErrorKind::TypeMismatch);
    assert_eq!(err.line, Some(7));
    assert!(err.message.contains("String") && err.message.contains("Int[]"), "{err}");
    assert!(out.is_empty());
}

#[test]
fn typed_arrays_stay_typed_through_aliases() {
    // The restriction belongs to the array object, so it holds even when the compiler lost track of it.
    let err = run_err(&format!("{TYPED_ALIAS}alias.push(\"x\")"));
    assert_eq!(err.kind, ErrorKind::TypeMismatch);
    assert!(err.message.contains("String") && err.message.contains("Int"), "{err}");
    assert_eq!(run_err(&format!("{TYPED_ALIAS}alias[0] = \"x\"")).kind, ErrorKind::TypeMismatch);
    assert_eq!(run_err(&format!("{TYPED_ALIAS}alias[0] = null")).kind, ErrorKind::TypeMismatch);
    // Valid writes through the alias are visible through the original.
    assert_eq!(run(&format!("{TYPED_ALIAS}alias.push(3)\nalias[0] = 9\noutln(typed)")), "[9, 2, 3]\n");
}

#[test]
fn typed_literals_check_unknown_elements_at_runtime() {
    let err = run_err(&format!("{OPAQUE}let t: Int[] = [1, v]"));
    assert_eq!(err.kind, ErrorKind::TypeMismatch);
    assert_eq!(run(&format!("{DYN_INT}let t: Int[] = [1, v]\noutln(t)")), "[1, 5]\n");
}

#[test]
fn untyped_arrays_do_not_silently_become_typed() {
    let err = run_err("let u = [1, 2]\nlet t: Int[] = u");
    assert_eq!(err.kind, ErrorKind::TypeMismatch);
    assert!(err.message.contains("Int[]") && err.message.contains("Any[]"), "{err}");
    assert_eq!(run_err(&format!("{DYN_ARRAY}let t: Int[] = v")).kind, ErrorKind::TypeMismatch);
    // Typed arrays can still be viewed as `Any[]`, but the array keeps enforcing its type.
    assert_eq!(run("let t: Int[] = [1]\nlet a: Any[] = t\na.push(2)\noutln(t)"), "[1, 2]\n");
    assert_eq!(run_err("let t: Int[] = [1]\nlet a: Any[] = t\na.push(\"s\")").kind, ErrorKind::TypeMismatch);
}

#[test]
fn typed_concatenation_stays_typed() {
    assert_eq!(run("let n: Int[] = [1]\nlet c: Int[] = n + [2]\nc.push(3)\noutln(c, n)"), "[1, 2, 3] [1]\n");
    assert_eq!(run("let a: Int[] = [1]\nlet b: Int[] = [2]\nlet c: Int[] = a + b\noutln(c)"), "[1, 2]\n");
    let err = run_err("let n: Int[] = [1]\noutln(n + [\"x\"])");
    assert_eq!(err.kind, ErrorKind::TypeMismatch);
    assert!(err.message.contains("String"), "{err}");
}

#[test]
fn typed_array_pop_and_remove() {
    assert_eq!(run("let t: Int[] = []\noutln(t.pop())\nlet x: Int? = t.pop()\noutln(x)"), "null\nnull\n");
    assert_eq!(run("let t: Int[] = [4, 5, 6]\nlet last: Int? = t.pop()\nlet first: Int = t.remove(0)\noutln(last, first, t)"), "6 4 [5]\n");
}

#[test]
fn typed_variable_can_be_reassigned_with_a_typed_literal() {
    assert_eq!(run("let n: Int[] = [1]\nn = [4, 5]\nn.push(6)\noutln(n)"), "[4, 5, 6]\n");
}

// ---- runtime representation

#[test]
fn arrays_have_reference_semantics() {
    assert_eq!(run("let a = [1]\nlet b = a\nb.push(2)\noutln(a, b)"), "[1, 2] [1, 2]\n");
    assert_eq!(run("let inner = [1]\nlet outer = [inner, inner]\ninner.push(2)\noutln(outer)"), "[[1, 2], [1, 2]]\n");
}

#[test]
fn array_equality_is_structural() {
    assert_eq!(
        run("outln([1, 2] == [1, 2], [1] == [2], [1] == [1, 2], [[1]] == [[1]], [1] != [1], [] == [], [1] == 1, [1] == 1.0)"),
        "true false false true false true false false\n"
    );
}

#[test]
fn self_referencing_arrays_do_not_crash() {
    assert_eq!(run("let a = [1]\na.push(a)\noutln(a)"), "[1, [...]]\n");
    assert_eq!(run("let a = [1, 2]\na[0] = a\noutln(a)"), "[[...], 2]\n");
    assert_eq!(run("let a = [1]\na.push(a)\noutln(a.contains(a), a == a, a.length)"), "true true 2\n");
    assert_eq!(
        run("let a = [1]\na.push(a)\nlet b = [1]\nb.push(b)\noutln(a == b)"),
        "true\n"
    );
    assert_eq!(run("let a = [1]\na.push(a)\nlet b = a + a\noutln(b.length)"), "4\n");
}

#[test]
fn deeply_nested_arrays_neither_overflow_printing_nor_dropping() {
    let output = run("let a = []\nlet i = 0\nwhile i < 100000 {\n a = [a]\n i = i + 1\n}\noutln(a)\noutln(a.length)");
    let (first, rest) = output.split_once('\n').unwrap();
    assert!(first.starts_with("[[[") && first.contains("[...]"), "{first}");
    assert_eq!(rest, "1\n");
}

#[test]
fn large_arrays_work() {
    assert_eq!(
        run("let a = []\nlet i = 0\nwhile i < 50000 {\n a.push(i)\n i = i + 1\n}\noutln(a.length, a[49999], a.contains(49999), a.contains(50000))"),
        "50000 49999 true false\n"
    );
}

// ---- errors on non-arrays (dynamic receivers)

#[test]
fn array_operations_on_non_array_values_fail_at_runtime() {
    for (prefix, found) in [(DYN_INT, "Int"), (OPAQUE_NULL, "Null")] {
        for use_site in [
            "v.push(1)",
            "v.pop()",
            "v.remove(0)",
            "v.clear()",
            "v.contains(1)",
            "outln(v.length)",
            "outln(v[0])",
            "v[0] = 1",
            "outln([1] + v)",
        ] {
            let err = run_err(&format!("{prefix}{use_site}"));
            assert!(
                matches!(err.kind, ErrorKind::TypeMismatch | ErrorKind::InvalidOperation),
                "{use_site}: {err}"
            );
            assert!(err.message.contains(found), "{use_site}: {err}");
            if err.kind == ErrorKind::TypeMismatch {
                assert!(err.message.contains("expected an array"), "{use_site}: {err}");
            }
        }
    }
}

#[test]
fn array_errors_point_at_the_offending_code() {
    let err = run_err(&format!("{DYN_INT}v.push(1)"));
    assert_eq!((err.line, err.column), (Some(7), Some(3)));
    let err = run_err("let a = [1, 2, 3]\nlet i = 0\noutln(a[i + 5])");
    assert_eq!((err.line, err.column), (Some(3), Some(8)));
    assert!(err.to_string().contains("line 3"));
}

#[test]
fn invalid_array_programs_never_panic() {
    let programs = [
        "let a = []\na[0]",
        "let a = [",
        "let a = [1,",
        "a[0] = 1",
        "let a = [1]\na.push",
        "let a = [1]\na.push(",
        "let a = [1]\na[0][0]",
        "let a = [1]\nlet b = a[0].length",
        "let a = [[]]\na[0][0] = 1",
        "let a = [1]\na.remove(a.length)",
        "let a = []\na.pop().pop()",
        "let a = [1]\nlet b = a.pop().push(1)",
        "outln([][0].x)",
        "let a = [1]\nlet a = [2]",
        "let a: Int[] = [1]\na[0] = a",
        "let a: Int[] = [1]\na = a + a + a\na.clear()\na.pop()",
        "let a = [1]\na[a] = 1",
        "let a = [1]\noutln(a[a])",
        "let a = [a]",
        "[1, 2].push(3)",
        "let a = [1]\nwhile a.length < 5 {\n a.push(a)\n}\noutln(a)",
    ];
    for program in programs {
        // Any outcome except a panic is fine.
        let _ = run_source(program);
    }
}

// ---- hand-assembled bytecode

fn chunk_of(constants: &[Constant], code: &[Instruction]) -> Chunk {
    let mut chunk = Chunk::new();
    for constant in constants {
        chunk.constants.add(constant.clone()).unwrap();
    }
    for (index, instruction) in code.iter().enumerate() {
        chunk.emit(*instruction, Position::new(index + 1, 1));
    }
    chunk
}

#[test]
fn array_bytecode_executes_without_the_compiler() {
    // [1, 2]; push 3; print it; print element 1; print length
    let chunk = chunk_of(
        &[Constant::Int(1), Constant::Int(2), Constant::Int(3)],
        &[
            Instruction::Constant(0),
            Instruction::Constant(1),
            Instruction::BuildArray { count: 2, elem: None },
            Instruction::Dup,
            Instruction::Constant(2),
            Instruction::ArrayPush,
            Instruction::Pop,
            Instruction::Dup,
            Instruction::PrintLine(1),
            Instruction::Dup,
            Instruction::Constant(0),
            Instruction::GetIndex,
            Instruction::PrintLine(1),
            Instruction::ArrayLength,
            Instruction::PrintLine(1),
            Instruction::Halt,
        ],
    );
    assert_eq!(run_chunk_output(&chunk).unwrap(), "[1, 2, 3]\n2\n3\n");
}

#[test]
fn typed_build_array_checks_elements() {
    let ok = chunk_of(
        &[Constant::Int(1)],
        &[
            Instruction::Constant(0),
            Instruction::BuildArray { count: 1, elem: Some(argon::ast::BaseType::Int) },
            Instruction::PrintLine(1),
            Instruction::Halt,
        ],
    );
    assert_eq!(run_chunk_output(&ok).unwrap(), "[1]\n");
    let bad = chunk_of(
        &[Constant::Str("x".into())],
        &[
            Instruction::Constant(0),
            Instruction::BuildArray { count: 1, elem: Some(argon::ast::BaseType::Int) },
            Instruction::Halt,
        ],
    );
    let err = run_chunk_output(&bad).unwrap_err();
    assert_eq!(err.kind, ErrorKind::TypeMismatch);
    assert_eq!(err.line, Some(2));
}

#[test]
fn array_instructions_report_stack_underflow_and_bad_receivers() {
    for instruction in [
        Instruction::GetIndex,
        Instruction::SetIndex,
        Instruction::ArrayPush,
        Instruction::ArrayPop,
        Instruction::ArrayLength,
        Instruction::ArrayRemove,
        Instruction::ArrayClear,
        Instruction::ArrayContains,
        Instruction::ArrayConcat,
        Instruction::BuildArray { count: 2, elem: None },
    ] {
        let chunk = chunk_of(&[], &[instruction, Instruction::Halt]);
        assert_eq!(run_chunk_output(&chunk).unwrap_err().kind, ErrorKind::StackUnderflow, "{instruction}");
    }
    // An Int where an array is required.
    let chunk = chunk_of(
        &[Constant::Int(5)],
        &[Instruction::Constant(0), Instruction::ArrayLength, Instruction::Halt],
    );
    let err = run_chunk_output(&chunk).unwrap_err();
    assert_eq!(err.kind, ErrorKind::TypeMismatch);
    assert_eq!(err.line, Some(2));
}

#[test]
fn assert_type_understands_arrays() {
    let chunk = chunk_of(
        &[],
        &[
            Instruction::BuildArray { count: 0, elem: None },
            Instruction::AssertType(argon::ast::Type::Array),
            Instruction::AssertType(argon::ast::Type::ArrayOf(argon::ast::BaseType::Int)),
            Instruction::Halt,
        ],
    );
    let err = run_chunk_output(&chunk).unwrap_err();
    assert_eq!(err.kind, ErrorKind::TypeMismatch);
    assert_eq!(err.line, Some(3));
}

// ---- arrays together with other features

#[test]
fn arrays_work_with_input_and_comments() {
    let source = "// collect lines\nlet lines = []\nlet line\nwhile true {\n in(line)\n if line == \"end\" {\n  break\n }\n lines.push(line) // store\n}\noutln(lines)\noutln(lines.length)";
    assert_eq!(run_in(source, "a\nb\nend\n"), "[\"a\", \"b\"]\n2\n");
    assert_eq!(run_in("let a = []\na.push(in(x))\noutln(a[0], x)", "typed\n"), "typed typed\n");
}

#[test]
fn array_elements_support_all_operators() {
    assert_eq!(run("let a = [3, 4]\noutln(a[0] * a[1] + 1, a[0] < a[1], -a[0], a[0] == 3 && a[1] == 4)"), "13 true -3 true\n");
    assert_eq!(run("let s = [\"a\", \"b\"]\noutln(s[0] + s[1], s[0] < s[1])"), "ab true\n");
    assert_eq!(run("let b = [true, false]\nif b[0] && !b[1] {\n outln(\"ok\")\n}"), "ok\n");
}

// ---- acceptance

const EXPECTED_ARRAY_ACCEPTANCE: &str = "Original:\n[10, 20, 30]\nAfter push:\n[10, 20, 30, 40, 50]\nArray length:\n5\nFirst element:\n10\nAfter modification:\n[100, 20, 30, 40, 50]\nContains 30:\ntrue\nRemoved:\n50\nAfter pop:\n[100, 20, 30, 40]\nAfter remove:\n[100, 30, 40]\nCombined:\n[100, 30, 40, 60, 70]\nAfter clear:\n[]\n";

#[test]
fn array_acceptance_program() {
    let source = r#"
// Argon array demonstration

let numbers: Int[] = [10, 20, 30]

outln("Original:")
outln(numbers)

numbers.push(40)
numbers.push(50)

outln("After push:")
outln(numbers)

outln("Array length:")
outln(numbers.length)

outln("First element:")
outln(numbers[0])

numbers[0] = 100

outln("After modification:")
outln(numbers)

outln("Contains 30:")
outln(numbers.contains(30))

let removed = numbers.pop()

outln("Removed:")
outln(removed)

outln("After pop:")
outln(numbers)

numbers.remove(1)

outln("After remove:")
outln(numbers)

let extra = [60, 70]
let combined = numbers + extra

outln("Combined:")
outln(combined)

numbers.clear()

outln("After clear:")
outln(numbers)
"#;
    assert_eq!(run(source), EXPECTED_ARRAY_ACCEPTANCE);
    assert_eq!(run(include_str!("../examples/arrays.arg")), EXPECTED_ARRAY_ACCEPTANCE);
}

#[test]
fn array_acceptance_logic_is_not_hardcoded() {
    // Same operations, different data and an untyped array.
    let source = "let xs = [1, 2, 3]\nxs.push(4)\nxs[0] = 10\nlet last = xs.pop()\nxs.remove(1)\nlet ys = xs + [7]\nxs.clear()\noutln(xs, ys, last, ys.length, ys.contains(7), ys.contains(2))";
    assert_eq!(run(source), "[] [10, 3, 7] 4 3 true false\n");
}
