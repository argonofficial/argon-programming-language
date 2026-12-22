use argon::ast::Type;
use argon::compiler::bytecode::Chunk;
use argon::compiler::{Constant, Instruction};
use argon::errors::ErrorKind;
use argon::{compile_source, run_chunk, ArgonError};

fn compile(source: &str) -> Chunk {
    compile_source(source).expect("compilation should succeed")
}

fn compile_err(source: &str) -> ArgonError {
    compile_source(source).expect_err("compilation should fail")
}

/// A dynamic variable whose static type the compiler cannot know (`v` ends up a String).
const OPAQUE: &str = "let v = 1\nlet n = 0\nwhile n < 1 {\n v = \"s\"\n n = n + 1\n}\n";

#[test]
fn compiles_variable_declarations_to_store_local() {
    let chunk = compile("let a = 10\nlet b = 20\noutln(a + b)");
    assert_eq!(
        chunk.code,
        vec![
            Instruction::Constant(0),
            Instruction::StoreLocal(0),
            Instruction::Constant(1),
            Instruction::StoreLocal(1),
            Instruction::LoadLocal(0),
            Instruction::LoadLocal(1),
            Instruction::Add,
            Instruction::PrintLine(1),
            Instruction::Halt,
        ]
    );
    assert_eq!(chunk.local_count, 2);
    assert_eq!(chunk.constants.get(0), Some(&Constant::Int(10)));
    assert_eq!(chunk.constants.get(1), Some(&Constant::Int(20)));
}

#[test]
fn constant_pool_deduplicates() {
    let chunk = compile("outln(7)\noutln(7)\noutln(\"x\")\noutln(\"x\")");
    assert_eq!(chunk.constants.len(), 2);
}

#[test]
fn expressions_compile_to_stack_operations_in_precedence_order() {
    let chunk = compile("outln(10 + 5 * 2)");
    assert_eq!(
        chunk.code,
        vec![
            Instruction::Constant(0),
            Instruction::Constant(1),
            Instruction::Constant(2),
            Instruction::Mul,
            Instruction::Add,
            Instruction::PrintLine(1),
            Instruction::Halt,
        ]
    );
}

#[test]
fn compiles_each_operator_to_its_instruction() {
    for (op, instruction) in [
        ("+", Instruction::Add),
        ("-", Instruction::Sub),
        ("*", Instruction::Mul),
        ("/", Instruction::Div),
        ("%", Instruction::Mod),
        ("==", Instruction::Equal),
        ("!=", Instruction::NotEqual),
        (">", Instruction::Greater),
        ("<", Instruction::Less),
        (">=", Instruction::GreaterEqual),
        ("<=", Instruction::LessEqual),
    ] {
        let chunk = compile(&format!("outln(4 {op} 2)"));
        assert!(chunk.code.contains(&instruction), "operator {op}");
    }
    assert!(compile("outln(!true)").code.contains(&Instruction::Not));
    assert!(compile("outln(-(1))").code.contains(&Instruction::Negate));
}

#[test]
fn if_else_compiles_to_resolved_conditional_jumps() {
    let chunk = compile("if true { outln(1) } else { outln(2) }");
    assert_eq!(
        chunk.code,
        vec![
            Instruction::Constant(0),
            Instruction::JumpIfFalse(3),
            Instruction::Constant(1),
            Instruction::PrintLine(1),
            Instruction::Jump(2),
            Instruction::Constant(2),
            Instruction::PrintLine(1),
            Instruction::Halt,
        ]
    );
}

#[test]
fn while_compiles_to_conditional_exit_and_backward_loop() {
    let chunk = compile("let i = 0\nwhile i < 3 {\n i = i + 1\n}");
    assert_eq!(chunk.code[5], Instruction::JumpIfFalse(5));
    assert_eq!(chunk.code[10], Instruction::Loop(9));
    assert_eq!(chunk.code[11], Instruction::Halt);
}

#[test]
fn break_and_continue_jump_to_the_right_places() {
    let chunk = compile("while true {\n break\n}\nwhile true {\n continue\n}");
    // First loop: break jumps over the trailing LOOP, to the instruction after it.
    assert_eq!(chunk.code[2], Instruction::Jump(1));
    assert_eq!(chunk.code[3], Instruction::Loop(4));
    // Second loop starts at index 4: `continue` (index 6) loops back to its condition.
    assert_eq!(chunk.code[6], Instruction::Loop(3));
    assert_eq!(chunk.code[7], Instruction::Loop(4));
}

#[test]
fn logical_operators_short_circuit() {
    let chunk = compile("outln(true && false)");
    assert_eq!(
        chunk.code,
        vec![
            Instruction::Constant(0),
            Instruction::Dup,
            Instruction::JumpIfFalse(2),
            Instruction::Pop,
            Instruction::Constant(1),
            Instruction::PrintLine(1),
            Instruction::Halt,
        ]
    );
    let or_chunk = compile("outln(true || false)");
    assert!(or_chunk.code.contains(&Instruction::Not));
}

#[test]
fn outln_compiles_to_print_instruction_with_argument_count() {
    assert!(compile("outln(\"a\", 1, true)").code.contains(&Instruction::PrintLine(3)));
    assert!(compile("outln()").code.contains(&Instruction::PrintLine(0)));
}

#[test]
fn static_type_mismatch_is_a_compile_error() {
    let err = compile_err("let age: Int = 14\nage = \"Hello\"");
    assert_eq!(err.kind, ErrorKind::TypeMismatch);
    assert_eq!(err.line, Some(2));
    assert!(err.message.contains("Int") && err.message.contains("String"), "{err}");
}

#[test]
fn static_initializer_mismatch_is_a_compile_error() {
    for source in [
        "let a: Int = \"x\"",
        "let a: String = 1",
        "let a: Bool = 0",
        "let a: Float = 1",
        "let a: Int = 1.5",
    ] {
        assert_eq!(compile_err(source).kind, ErrorKind::TypeMismatch, "{source}");
    }
}

#[test]
fn type_inference_catches_errors_in_straight_line_code() {
    let err = compile_err("let a = 10\noutln(a + \"x\")");
    assert_eq!(err.kind, ErrorKind::InvalidOperation);
    // After reassignment the inferred type follows the new value.
    compile("let a = 10\na = \"s\"\noutln(a + \"x\")");
}

#[test]
fn inference_is_conservative_across_control_flow() {
    // The assignment inside `if` makes `a` unknowable afterwards: no false positive.
    compile("let a = 1\nif true {\n a = \"s\"\n}\noutln(a + \"x\")");
    // The else branch must not inherit what the then branch assigned.
    compile("let x = 1\nif false {\n x = \"s\"\n} else {\n outln(x + 1)\n}");
    // Loop bodies may flip the type between iterations.
    compile("let a = 1\nwhile a < 3 {\n a = a + 1\n}");
}

#[test]
fn dynamic_to_static_assignment_inserts_runtime_assertion() {
    let chunk = compile(&format!("{OPAQUE}let s: Int = v"));
    assert!(chunk.code.contains(&Instruction::AssertType(Type::Int)));
}

#[test]
fn undefined_and_duplicate_names_are_rejected() {
    let err = compile_err("outln(missing)");
    assert_eq!(err.kind, ErrorKind::UndefinedVariable);
    assert_eq!((err.line, err.column), (Some(1), Some(7)));
    assert_eq!(compile_err("missing = 1").kind, ErrorKind::UndefinedVariable);
    assert_eq!(
        compile_err("let a = 1\nlet a = 2").kind,
        ErrorKind::DuplicateDeclaration
    );
    // Inner scopes may shadow; names do not leak out of blocks.
    compile("let a = 1\nif true {\n let a = 2\n}");
    assert_eq!(
        compile_err("if true {\n let inner = 1\n}\noutln(inner)").kind,
        ErrorKind::UndefinedVariable
    );
}

#[test]
fn initializer_cannot_see_its_own_binding() {
    assert_eq!(compile_err("let a = a").kind, ErrorKind::UndefinedVariable);
}

#[test]
fn invalid_operations_are_rejected_statically() {
    for source in ["outln(1 + \"a\")", "outln(true + 1)", "outln(-\"x\")", "outln(\"a\" - \"b\")", "outln(true < false)"] {
        assert_eq!(compile_err(source).kind, ErrorKind::InvalidOperation, "{source}");
    }
}

#[test]
fn boolean_validation_is_enforced_statically() {
    for source in ["outln(1 && true)", "outln(true || 1)", "outln(!1)", "if 1 {\n}", "while \"x\" {\n}"] {
        assert_eq!(compile_err(source).kind, ErrorKind::TypeMismatch, "{source}");
    }
}

#[test]
fn break_and_continue_outside_loops_are_rejected() {
    assert_eq!(compile_err("break").kind, ErrorKind::UnexpectedSyntax);
    assert_eq!(compile_err("continue").kind, ErrorKind::UnexpectedSyntax);
    assert_eq!(
        compile_err("if true {\n break\n}").kind,
        ErrorKind::UnexpectedSyntax
    );
}

#[test]
fn compiled_chunks_validate_and_carry_positions() {
    let chunk = compile("let a = 1\noutln(a)");
    chunk.validate().expect("compiler output must validate");
    assert_eq!(chunk.code.len(), chunk.positions.len());
    assert_eq!(chunk.position_at(0).line, 1);
    assert_eq!(chunk.position_at(2).line, 2);
}

#[test]
fn bytecode_round_trips_through_binary_format() {
    let source = "let s = \"héllo\"\nlet f = 2.5\nlet n = -3\nlet t = true\nwhile n < 0 {\n outln(s, f, n, t)\n n = n + 1\n}";
    let chunk = compile(source);
    let decoded = Chunk::from_bytes(&chunk.to_bytes()).expect("decode");
    assert_eq!(decoded, chunk);

    let mut original = Vec::new();
    let mut restored = Vec::new();
    run_chunk(&chunk, &mut original).unwrap();
    run_chunk(&decoded, &mut restored).unwrap();
    assert_eq!(original, restored);
    assert_eq!(String::from_utf8(restored).unwrap(), "héllo 2.5 -3 true\nhéllo 2.5 -2 true\nhéllo 2.5 -1 true\n");
}

#[test]
fn malformed_bytecode_is_rejected() {
    let good = compile("outln(1)").to_bytes();

    assert_eq!(Chunk::from_bytes(b"nope").unwrap_err().kind, ErrorKind::InvalidBytecode);
    assert_eq!(Chunk::from_bytes(&[]).unwrap_err().kind, ErrorKind::InvalidBytecode);

    let mut bad_version = good.clone();
    bad_version[4] = 99;
    assert_eq!(Chunk::from_bytes(&bad_version).unwrap_err().kind, ErrorKind::InvalidBytecode);

    let truncated = &good[..good.len() - 3];
    assert_eq!(Chunk::from_bytes(truncated).unwrap_err().kind, ErrorKind::InvalidBytecode);

    let mut trailing = good.clone();
    trailing.push(0);
    assert_eq!(Chunk::from_bytes(&trailing).unwrap_err().kind, ErrorKind::InvalidBytecode);

    // Replace the HALT opcode (first byte of the last 9-byte code record, which is followed by the
    // function, struct, enum and map-type counts: 4 x 4 bytes) with an unknown opcode.
    let mut bad_opcode = good.clone();
    let halt_at = bad_opcode.len() - 25;
    bad_opcode[halt_at] = 200;
    let err = Chunk::from_bytes(&bad_opcode).unwrap_err();
    assert_eq!(err.kind, ErrorKind::InvalidBytecode);
    assert!(err.message.contains("opcode"));
}

#[test]
fn validation_rejects_structurally_invalid_chunks() {
    let pos = argon::errors::Position::UNKNOWN;

    let empty = Chunk::new();
    assert_eq!(empty.validate().unwrap_err().kind, ErrorKind::InvalidBytecode);

    let mut no_halt = Chunk::new();
    no_halt.emit(Instruction::Pop, pos);
    assert_eq!(no_halt.validate().unwrap_err().kind, ErrorKind::InvalidBytecode);

    let mut bad_constant = Chunk::new();
    bad_constant.emit(Instruction::Constant(5), pos);
    bad_constant.emit(Instruction::Halt, pos);
    assert_eq!(bad_constant.validate().unwrap_err().kind, ErrorKind::InvalidBytecode);

    let mut bad_local = Chunk::new();
    bad_local.emit(Instruction::LoadLocal(0), pos);
    bad_local.emit(Instruction::Halt, pos);
    assert_eq!(bad_local.validate().unwrap_err().kind, ErrorKind::InvalidBytecode);

    let mut bad_jump = Chunk::new();
    bad_jump.emit(Instruction::Jump(50), pos);
    bad_jump.emit(Instruction::Halt, pos);
    assert_eq!(bad_jump.validate().unwrap_err().kind, ErrorKind::InvalidBytecode);

    let mut bad_loop = Chunk::new();
    bad_loop.emit(Instruction::Loop(9), pos);
    bad_loop.emit(Instruction::Halt, pos);
    assert_eq!(bad_loop.validate().unwrap_err().kind, ErrorKind::InvalidBytecode);
}

#[test]
fn disassembly_lists_instructions_and_targets() {
    let listing = compile("let i = 0\nwhile i < 2 {\n i = i + 1\n}").disassemble();
    for needle in ["CONSTANT", "STORE_LOCAL", "LESS", "JUMP_IF_FALSE", "LOOP", "HALT", "-> "] {
        assert!(listing.contains(needle), "missing {needle} in:\n{listing}");
    }
}

// ------------------------------------------------- comments, null, out/in

use argon::ast::BaseType;
use argon::compiler::bytecode::FORMAT_VERSION;

#[test]
fn comments_produce_no_bytecode() {
    let plain = compile("let age = 14\noutln(age)");
    let commented = compile("// header\nlet age = 14 // trailing\n// middle\noutln(age) // end\n// footer");
    assert_eq!(plain.code, commented.code);
    assert_eq!(plain.constants, commented.constants);
    assert_eq!(plain.local_count, commented.local_count);
    assert_eq!(compile("// nothing but a comment").code, vec![Instruction::Halt]);
}

#[test]
fn slashes_inside_strings_stay_in_the_constant() {
    let chunk = compile("outln(\"https://example.com\")");
    assert_eq!(chunk.constants.get(0), Some(&Constant::Str("https://example.com".into())));
}

#[test]
fn declaration_without_initializer_stores_null() {
    let chunk = compile("let input");
    assert_eq!(chunk.code, vec![Instruction::Null, Instruction::StoreLocal(0), Instruction::Halt]);
    assert_eq!(chunk.local_count, 1);
    assert!(chunk.constants.is_empty());
}

#[test]
fn null_literal_compiles_to_null_instruction() {
    assert_eq!(
        compile("outln(null)").code,
        vec![Instruction::Null, Instruction::PrintLine(1), Instruction::Halt]
    );
}

#[test]
fn out_and_outln_compile_to_distinct_instructions() {
    assert_eq!(
        compile("out(\"a\")").code,
        vec![Instruction::Constant(0), Instruction::Print(1), Instruction::Halt]
    );
    assert_eq!(
        compile("outln(\"a\")").code,
        vec![Instruction::Constant(0), Instruction::PrintLine(1), Instruction::Halt]
    );
    assert!(compile("out(1, 2, 3)").code.contains(&Instruction::Print(3)));
    assert!(compile("out()").code.contains(&Instruction::Print(0)));
}

#[test]
fn in_statement_reads_and_stores() {
    assert_eq!(
        compile("let input\nin(input)").code,
        vec![
            Instruction::Null,
            Instruction::StoreLocal(0),
            Instruction::ReadInput,
            Instruction::StoreLocal(0),
            Instruction::Halt,
        ]
    );
}

#[test]
fn in_expression_leaves_the_value_on_the_stack() {
    assert_eq!(
        compile("let input\noutln(in(input))").code,
        vec![
            Instruction::Null,
            Instruction::StoreLocal(0),
            Instruction::ReadInput,
            Instruction::Dup,
            Instruction::StoreLocal(0),
            Instruction::PrintLine(1),
            Instruction::Halt,
        ]
    );
    assert_eq!(
        compile("let answer = in(input)").code,
        vec![
            Instruction::Null,
            Instruction::StoreLocal(0),
            Instruction::ReadInput,
            Instruction::Dup,
            Instruction::StoreLocal(0),
            Instruction::StoreLocal(1),
            Instruction::Halt,
        ]
    );
}

#[test]
fn in_without_target() {
    assert_eq!(
        compile("outln(in())").code,
        vec![Instruction::ReadInput, Instruction::PrintLine(1), Instruction::Halt]
    );
    assert_eq!(
        compile("in()").code,
        vec![Instruction::ReadInput, Instruction::Pop, Instruction::Halt]
    );
}

#[test]
fn in_declares_unknown_targets_implicitly() {
    let chunk = compile("in(input)\noutln(input)");
    assert_eq!(chunk.local_count, 1);
    assert_eq!(
        chunk.code,
        vec![
            Instruction::Null,
            Instruction::StoreLocal(0),
            Instruction::ReadInput,
            Instruction::StoreLocal(0),
            Instruction::LoadLocal(0),
            Instruction::PrintLine(1),
            Instruction::Halt,
        ]
    );
    // The implicit declaration is scoped to the block it appears in.
    assert_eq!(
        compile_err("if true {\n in(inner)\n}\noutln(inner)").kind,
        ErrorKind::UndefinedVariable
    );
}

#[test]
fn non_nullable_static_types_cannot_be_left_uninitialized() {
    for source in ["let a: Int", "let a: Float", "let a: String", "let a: Bool"] {
        let err = compile_err(source);
        assert_eq!(err.kind, ErrorKind::TypeMismatch, "{source}");
        assert!(err.message.contains("uninitialized"), "{err}");
    }
}

#[test]
fn nullable_static_types_accept_null_and_their_base_type() {
    compile("let a: Int?");
    compile("let a: Int? = null");
    compile("let a: Int? = 5\na = null\na = 6");
    compile("let a: String?\nin(a)");
    compile("let a: Any");
    compile("let a: Float? = 1.5\nlet b: Float? = a");
}

#[test]
fn null_violating_static_types_is_rejected() {
    for source in [
        "let a: Int = null",
        "let a: String = null",
        "let a: Int = 1\na = null",
        "let a: Int? = \"x\"",
        "let a: Int? = 1.5",
        "let a: Int? = 1\nlet b: Int = a",
        "let a: Int? = 1\nlet b: Float? = a",
        "let a: Int? = 1\nlet b: Int = 0\nb = a",
    ] {
        assert_eq!(compile_err(source).kind, ErrorKind::TypeMismatch, "{source}");
    }
}

#[test]
fn dynamic_value_assigned_to_nullable_inserts_runtime_assertion() {
    let chunk = compile(&format!("{OPAQUE}let s: Int? = v"));
    assert!(chunk
        .code
        .contains(&Instruction::AssertType(Type::Nullable(BaseType::Int))));
}

#[test]
fn null_in_operations_is_rejected_statically() {
    for source in ["outln(null + 1)", "outln(1 + null)", "outln(null < 1)", "outln(-null)", "outln(null * null)"] {
        assert_eq!(compile_err(source).kind, ErrorKind::InvalidOperation, "{source}");
    }
    for source in ["outln(!null)", "if null {\n}", "outln(null && true)"] {
        assert_eq!(compile_err(source).kind, ErrorKind::TypeMismatch, "{source}");
    }
    // Equality accepts anything.
    compile("outln(null == null, null != 1, 1 == null)");
}

#[test]
fn nullable_operands_are_checked_like_their_base_type() {
    compile("let a: Int? = 1\noutln(a + 1)");
    assert_eq!(
        compile_err("let a: Int? = 1\noutln(a + \"x\")").kind,
        ErrorKind::InvalidOperation
    );
}

#[test]
fn inferred_null_type_tracks_assignments() {
    // `let v` is null until assigned, so arithmetic on it is a static error...
    assert_eq!(compile_err("let v\noutln(v + 1)").kind, ErrorKind::InvalidOperation);
    // ...but after in(v) it is a String...
    compile("let v\nin(v)\noutln(v + \"!\")");
    // (`String + number` concatenates since the switch release; the reverse order is still an error.)
    compile("let v\nin(v)\noutln(v + 1)");
    assert_eq!(compile_err("let v\nin(v)\noutln(1 + v)").kind, ErrorKind::InvalidOperation);
    // ...and after an assignment it follows the new value.
    compile("let v\nv = 5\noutln(v + 1)");
}

#[test]
fn input_never_converts_to_other_types() {
    let err = compile_err("let age: Int = 1\nin(age)");
    assert_eq!(err.kind, ErrorKind::TypeMismatch);
    assert!(err.message.contains("age") && err.message.contains("String"), "{err}");
    assert_eq!(compile_err("let ok: Bool = true\noutln(in(ok))").kind, ErrorKind::TypeMismatch);
    // String-typed targets are fine, and so is an input expression used as a String.
    compile("let s: String = \"\"\nin(s)");
    compile("let s: String = in(x)");
    assert_eq!(compile_err("let n: Int = in(x)").kind, ErrorKind::TypeMismatch);
}

#[test]
fn inference_is_conservative_around_input_expressions() {
    // `in(v)` inside a loop condition or a skipped `&&` operand may or may not run.
    compile("let v = 1\nwhile in(v) != \"q\" {\n}\noutln(v + 1)");
    compile("let v = 1\nlet ok = false && in(v) == \"x\"\noutln(v + 1)");
    compile("let v = 1\nif true {\n outln(in(v))\n}\noutln(v + 1)");
}

#[test]
fn new_instructions_round_trip_through_the_binary_format() {
    let chunk = compile("let a\nin(a)\nout(a)\noutln(null, in(b))\nlet n: Int? = null");
    let decoded = Chunk::from_bytes(&chunk.to_bytes()).unwrap();
    assert_eq!(decoded, chunk);
    for instruction in [Instruction::Null, Instruction::ReadInput, Instruction::Print(1), Instruction::PrintLine(2)] {
        assert!(chunk.code.contains(&instruction), "{instruction}");
    }
}

#[test]
fn instruction_decoding_covers_new_opcodes() {
    assert_eq!(Instruction::decode(27, 0).unwrap(), Instruction::Null);
    assert_eq!(Instruction::decode(28, 0).unwrap(), Instruction::ReadInput);
    assert_eq!(Instruction::decode(26, 3).unwrap(), Instruction::PrintLine(3));
    assert_eq!(Instruction::decode(24, 3).unwrap(), Instruction::Print(3));
    assert_eq!(
        Instruction::decode(23, Type::Nullable(BaseType::String).tag()).unwrap(),
        Instruction::AssertType(Type::Nullable(BaseType::String))
    );
    // ASSERT_TYPE cannot name Any or Null; unknown opcodes are rejected.
    assert_eq!(Instruction::decode(23, Type::Any.tag()).unwrap_err().kind, ErrorKind::InvalidBytecode);
    assert_eq!(Instruction::decode(23, Type::Null.tag()).unwrap_err().kind, ErrorKind::InvalidBytecode);
    assert_eq!(Instruction::decode(42, 0).unwrap_err().kind, ErrorKind::InvalidBytecode);
    assert_eq!(Instruction::Null.to_string(), "NULL");
    assert_eq!(Instruction::ReadInput.to_string(), "READ_INPUT");
    assert_eq!(Instruction::PrintLine(2).to_string(), "PRINT_LINE 2");
}

#[test]
fn old_bytecode_versions_are_rejected() {
    assert_eq!(FORMAT_VERSION, 14);
    let mut bytes = compile("outln(1)").to_bytes();
    bytes[4] = 1;
    assert_eq!(Chunk::from_bytes(&bytes).unwrap_err().kind, ErrorKind::InvalidBytecode);
}

#[test]
fn validation_rejects_assertions_of_null() {
    let mut chunk = Chunk::new();
    chunk.emit(Instruction::Null, argon::errors::Position::UNKNOWN);
    chunk.emit(Instruction::AssertType(Type::Null), argon::errors::Position::UNKNOWN);
    chunk.emit(Instruction::Halt, argon::errors::Position::UNKNOWN);
    assert_eq!(chunk.validate().unwrap_err().kind, ErrorKind::InvalidBytecode);
}

// ------------------------------------------------- arrays

/// `v` holds an array at run time but the compiler cannot know that (type `Any`).
const OPAQUE_ARRAY: &str = "let v = 0\nlet n = 0\nwhile n < 1 {\n v = [1, 2]\n n = n + 1\n}\n";

#[test]
fn array_literals_compile_to_build_array() {
    assert_eq!(
        compile("let a = [10, 20]").code,
        vec![
            Instruction::Constant(0),
            Instruction::Constant(1),
            Instruction::BuildArray { count: 2, elem: None },
            Instruction::StoreLocal(0),
            Instruction::Halt,
        ]
    );
    assert_eq!(
        compile("let a = []").code,
        vec![
            Instruction::BuildArray { count: 0, elem: None },
            Instruction::StoreLocal(0),
            Instruction::Halt,
        ]
    );
    // Elements are evaluated left to right; nested literals build inner arrays first.
    let nested = compile("let a = [[1], 2]");
    assert_eq!(nested.code[1], Instruction::BuildArray { count: 1, elem: None });
    assert_eq!(nested.code[3], Instruction::BuildArray { count: 2, elem: None });
}

#[test]
fn typed_declarations_build_typed_arrays() {
    let chunk = compile("let a: Int[] = [1, 2, 3]");
    assert!(chunk.code.contains(&Instruction::BuildArray {
        count: 3,
        elem: Some(BaseType::Int)
    }));
    assert!(compile("let a: String[] = []").code.contains(&Instruction::BuildArray {
        count: 0,
        elem: Some(BaseType::String)
    }));
    // `Any[]` and dynamic declarations build unrestricted arrays.
    assert!(compile("let a: Any[] = [1, \"x\"]").code.contains(&Instruction::BuildArray {
        count: 2,
        elem: None
    }));
    // Assigning a literal to a typed variable also builds a typed array.
    let reassigned = compile("let a: Int[] = []\na = [4, 5]");
    let typed = reassigned
        .code
        .iter()
        .filter(|i| matches!(i, Instruction::BuildArray { elem: Some(BaseType::Int), .. }))
        .count();
    assert_eq!(typed, 2);
}

#[test]
fn indexing_compiles_to_stack_operations() {
    assert_eq!(
        compile("let a = [1]\noutln(a[0])").code,
        vec![
            Instruction::Constant(0),
            Instruction::BuildArray { count: 1, elem: None },
            Instruction::StoreLocal(0),
            Instruction::LoadLocal(0),
            Instruction::Constant(1),
            Instruction::GetIndex,
            Instruction::PrintLine(1),
            Instruction::Halt,
        ]
    );
    let nested = compile("let g = [[1]]\noutln(g[0][0])");
    assert_eq!(
        nested.code.iter().filter(|i| **i == Instruction::GetIndex).count(),
        2
    );
}

#[test]
fn element_assignment_compiles_to_set_index() {
    let code = compile("let a = [1]\na[0] = 5").code;
    let tail = &code[code.len() - 5..];
    assert_eq!(
        tail,
        [
            Instruction::LoadLocal(0),
            Instruction::Constant(1),
            Instruction::Constant(2),
            Instruction::SetIndex,
            Instruction::Halt,
        ]
    );
}

#[test]
fn methods_compile_to_dedicated_instructions() {
    for (call, instruction) in [
        ("a.push(1)", Instruction::ArrayPush),
        ("a.pop()", Instruction::ArrayPop),
        ("a.remove(0)", Instruction::ArrayRemove),
        ("a.clear()", Instruction::ArrayClear),
        ("a.contains(1)", Instruction::ArrayContains),
    ] {
        let code = compile(&format!("let a = [1]\n{call}")).code;
        // As a statement the result is discarded.
        assert_eq!(&code[code.len() - 3..], [instruction, Instruction::Pop, Instruction::Halt], "{call}");
    }
    assert!(compile("let a = [1]\noutln(a.length)").code.contains(&Instruction::ArrayLength));
    let used = compile("let a = [1]\nlet n = a.pop()").code;
    assert!(!used.contains(&Instruction::Pop), "an expression result must stay on the stack");
}

#[test]
fn array_plus_array_compiles_to_concat() {
    let chunk = compile("let a = [1]\nlet b = [2]\nlet c = a + b");
    assert!(chunk.code.contains(&Instruction::ArrayConcat));
    assert!(!chunk.code.contains(&Instruction::Add));
    // Operands of unknown type use the generic ADD, which concatenates at run time.
    let dynamic = compile(&format!("{OPAQUE_ARRAY}let c = v + v"));
    assert!(dynamic.code.contains(&Instruction::Add));
    assert!(!dynamic.code.contains(&Instruction::ArrayConcat));
}

#[test]
fn invalid_static_array_elements_are_rejected() {
    for source in [
        "let n: Int[] = [1, \"a\"]",
        "let n: Int[] = [\"x\"]",
        "let s: String[] = [1]",
        "let n: Int[] = [1, null]",
        "let n: Int[] = [1.5]",
        "let b: Bool[] = [1]",
        "let n: Int[] = [[1]]",
        "let n: Int[] = []\nn.push(\"Hello\")",
        "let n: Int[] = []\nn.push(null)",
        "let n: Int[] = [1]\nn[0] = \"x\"",
        "let n: Int[] = [1]\nn = [\"x\"]",
        "let n: Int[] = null",
        "let n: Int[] = 5",
        "let n: Int[] = [1]\nlet s: String[] = n",
        "let n: Int[] = [1]\nlet x: String = n[0]",
        "let n: Int[] = [1]\nlet x: Int = n.pop()",
    ] {
        assert_eq!(compile_err(source).kind, ErrorKind::TypeMismatch, "{source}");
    }
}

#[test]
fn valid_static_array_code_compiles() {
    compile("let n: Int[] = []\nn.push(10)\nn.push(20)");
    compile("let a: Any[] = [1, \"x\", true]\na.push(null)");
    compile("let n: Int[] = [1]\nlet a: Any[] = n");
    compile("let n: Int[] = [1]\nlet c: Int[] = n + n");
    compile("let n: Int[] = [1]\nlet c: Int[] = n + [2]");
    compile("let n: Int[] = [1]\nlet x: Int = n[0]\nlet y: Int? = n.pop()\nlet z: Int = n.remove(0)");
    compile("let f: Float[] = [1.5, 2.0]\nlet b: Bool[] = [true]\nlet s: String[] = [\"a\"]");
    compile("let n: Int[] = [1]\nn[0] = 2\nn = [3, 4]");
    compile("let n: Int[] = [1]\nlet p = n.pop()\noutln(p + 1)");
    compile("let n: Int[] = [1]\noutln(n[0] + 1, n.length + 1)");
}

#[test]
fn any_arrays_are_checked_at_runtime_when_stored_in_typed_variables() {
    let chunk = compile("let a: Any[] = [1]\nlet n: Int[] = a");
    assert!(chunk.code.contains(&Instruction::AssertType(Type::ArrayOf(BaseType::Int))));
    let dynamic = compile(&format!("{OPAQUE_ARRAY}let typed: Int[] = v"));
    assert!(dynamic.code.contains(&Instruction::AssertType(Type::ArrayOf(BaseType::Int))));
    let any_array = compile(&format!("{OPAQUE_ARRAY}let loose: Any[] = v"));
    assert!(any_array.code.contains(&Instruction::AssertType(Type::Array)));
}

#[test]
fn typed_array_declaration_requires_an_initializer() {
    let err = compile_err("let n: Int[]");
    assert_eq!(err.kind, ErrorKind::TypeMismatch);
    assert!(err.message.contains("[]"), "{err}");
}

#[test]
fn non_integer_indexes_are_rejected_statically() {
    for source in [
        "let a = [1]\noutln(a[\"x\"])",
        "let a = [1]\noutln(a[1.5])",
        "let a = [1]\noutln(a[true])",
        "let a = [1]\noutln(a[null])",
        "let a = [1]\noutln(a[[0]])",
        "let a = [1]\na[\"x\"] = 1",
        "let a = [1]\na.remove(\"x\")",
        "let a = [1]\na.remove(1.0)",
    ] {
        assert_eq!(compile_err(source).kind, ErrorKind::InvalidIndex, "{source}");
    }
    // Int, Int? and unknown-type indexes are accepted (the last two are checked at run time).
    compile("let a = [1]\nlet i: Int? = 0\noutln(a[0], a[i], a[1 + 1])");
    compile(&format!("{OPAQUE_ARRAY}outln(v[v[0]])"));
}

#[test]
fn array_operations_on_non_arrays_are_rejected_statically() {
    for source in [
        "let x = 5\noutln(x[0])",
        "let x = 5\nx.push(1)",
        "let x = 5\noutln(x.length)",
        "let x = 5\nx[0] = 1",
        "let x\nx.push(1)",
        "let x: Int = 5\nx.clear()",
        "outln(null.length)",
        "outln(true.pop())",
    ] {
        assert_eq!(compile_err(source).kind, ErrorKind::TypeMismatch, "{source}");
    }
}

#[test]
fn unknown_members_and_wrong_arities_are_rejected() {
    for source in ["let a = [1]\na.foo()", "let a = [1]\noutln(a.size)", "let a = [1]\nlet b = a.shift()"] {
        assert_eq!(compile_err(source).kind, ErrorKind::InvalidOperation, "{source}");
    }
    for source in [
        "let a = [1]\na.push()",
        "let a = [1]\na.push(1, 2)",
        "let a = [1]\na.pop(1)",
        "let a = [1]\na.clear(2)",
        "let a = [1]\na.contains()",
        "let a = [1]\na.remove()",
    ] {
        let err = compile_err(source);
        assert_eq!(err.kind, ErrorKind::InvalidArgument, "{source}");
        assert!(err.message.contains("expects"), "{err}");
    }
}

#[test]
fn array_concatenation_typing() {
    for source in ["let a = [1]\noutln(a + 1)", "let a = [1]\noutln(\"x\" + a)", "let a = [1]\noutln(a - a)", "let a = [1]\noutln(a * 2)", "let a = [1]\noutln(a < a)"] {
        assert_eq!(compile_err(source).kind, ErrorKind::InvalidOperation, "{source}");
    }
    // Two different element types can never be concatenated.
    assert_eq!(
        compile_err("let a: Int[] = [1]\nlet s: String[] = [\"x\"]\nlet c = a + s").kind,
        ErrorKind::InvalidOperation
    );
    // Equality is always allowed.
    compile("let a = [1]\noutln(a == a, a != [2], a == 1)");
}

#[test]
fn array_types_propagate_through_expressions() {
    // `Int[]` elements are Ints, `pop()` may be null, so these are static type errors.
    assert_eq!(compile_err("let n: Int[] = [1]\noutln(n[0] + \"x\")").kind, ErrorKind::InvalidOperation);
    assert_eq!(compile_err("let n: Int[] = [1]\noutln(n.length + \"x\")").kind, ErrorKind::InvalidOperation);
    assert_eq!(compile_err("let n: Int[] = [1]\noutln(n.contains(1) + 1)").kind, ErrorKind::InvalidOperation);
    // Conditions accept `contains`, and array element Bools.
    compile("let a = [1]\nif a.contains(1) {\n outln(1)\n}");
    compile("let b: Bool[] = [true]\nif b[0] {\n outln(1)\n}");
    assert_eq!(compile_err("let a = [1]\nif a {\n}").kind, ErrorKind::TypeMismatch);
}

#[test]
fn implicit_input_targets_inside_array_expressions_are_declared() {
    let chunk = compile("let a = []\na.push(in(line))\noutln(a[0], line)");
    assert_eq!(chunk.local_count, 2);
    compile("let a = [1, 2]\na[0] = in(first)\noutln(first)");
}

#[test]
fn array_instructions_round_trip_and_decode() {
    let chunk = compile(
        "let a: Int[] = [1, 2]\na.push(3)\na.pop()\na[0] = 7\nlet b = a + [4]\nb.remove(0)\nb.clear()\noutln(a.length, a.contains(1), a[0], b)",
    );
    let decoded = Chunk::from_bytes(&chunk.to_bytes()).unwrap();
    assert_eq!(decoded, chunk);
    for instruction in [
        Instruction::ArrayPush,
        Instruction::ArrayPop,
        Instruction::ArrayRemove,
        Instruction::ArrayClear,
        Instruction::ArrayContains,
        Instruction::ArrayLength,
        Instruction::ArrayConcat,
        Instruction::GetIndex,
        Instruction::SetIndex,
    ] {
        assert!(chunk.code.contains(&instruction), "{instruction}");
        assert_eq!(Instruction::decode(instruction.opcode(), 0).unwrap(), instruction);
    }
}

#[test]
fn build_array_operand_packing() {
    let typed = Instruction::BuildArray { count: 3, elem: Some(BaseType::Int) };
    assert_eq!(typed.operand(), Some((3 << 3) | 1));
    assert_eq!(Instruction::decode(typed.opcode(), typed.operand().unwrap()).unwrap(), typed);
    for base in [BaseType::Int, BaseType::Float, BaseType::String, BaseType::Bool] {
        let inst = Instruction::BuildArray { count: 1234, elem: Some(base) };
        assert_eq!(Instruction::decode(29, inst.operand().unwrap()).unwrap(), inst);
    }
    let plain = Instruction::BuildArray { count: 7, elem: None };
    assert_eq!(Instruction::decode(29, plain.operand().unwrap()).unwrap(), plain);
    assert_eq!(Instruction::decode(29, (3 << 3) | 5).unwrap_err().kind, ErrorKind::InvalidBytecode);
    assert_eq!(typed.to_string(), "BUILD_ARRAY 3 Int");
    assert_eq!(plain.to_string(), "BUILD_ARRAY 7");
    assert_eq!(Instruction::ArrayConcat.to_string(), "ARRAY_CONCAT");
    // ASSERT_TYPE can name array types.
    assert_eq!(Instruction::decode(23, Type::Array.tag()).unwrap(), Instruction::AssertType(Type::Array));
    assert_eq!(
        Instruction::decode(23, Type::ArrayOf(BaseType::Bool).tag()).unwrap(),
        Instruction::AssertType(Type::ArrayOf(BaseType::Bool))
    );
}

#[test]
fn older_bytecode_versions_are_still_accepted() {
    // Versions 2 and 3 have no function, struct or enum section: they end right after the
    // top-level code (the four trailing counts are 4 x 4 bytes).
    let current = compile("let a = 1\noutln(a + 2)").to_bytes();
    assert_eq!(&current[4..6], &FORMAT_VERSION.to_le_bytes());
    // Version 9 is the current layout without the map-type section (one 4-byte count).
    let mut version_nine = current[..current.len() - 4].to_vec();
    version_nine[4] = 9;
    let chunk = Chunk::from_bytes(&version_nine).expect("version 9 files must keep loading");
    assert!(chunk.map_types.is_empty());
    let without_functions = &current[..current.len() - 16];
    for version in [2u8, 3] {
        let mut old = without_functions.to_vec();
        old[4] = version;
        let chunk = Chunk::from_bytes(&old).expect("older files must keep loading");
        assert!(chunk.functions.is_empty());
        let mut out = Vec::new();
        run_chunk(&chunk, &mut out).unwrap();
        assert_eq!(String::from_utf8(out).unwrap(), "3\n");
    }
    // A file claiming a future version is rejected.
    let mut future = current.clone();
    future[4] = (FORMAT_VERSION + 1) as u8;
    assert_eq!(Chunk::from_bytes(&future).unwrap_err().kind, ErrorKind::InvalidBytecode);
}

#[test]
fn disassembly_names_array_instructions() {
    let listing = compile("let a: Int[] = [1]\na.push(2)\noutln(a[0], a.length)").disassemble();
    for needle in ["BUILD_ARRAY 1 Int", "ARRAY_PUSH", "GET_INDEX", "ARRAY_LENGTH"] {
        assert!(listing.contains(needle), "missing {needle} in:\n{listing}");
    }
}

// ------------------------------------------------- functions

use argon::compiler::bytecode::FunctionProto;
use argon::ast::{Literal, Param};
use argon::errors::Position;

#[test]
fn functions_compile_to_separate_prototypes() {
    let chunk = compile("fn add(a: Int, b: Int) -> Int {\n return a + b\n}\noutln(add(1, 2))");
    assert_eq!(chunk.functions.len(), 1);
    let add = &chunk.functions[0];
    assert_eq!(add.name.as_deref(), Some("add"));
    assert_eq!(add.params.len(), 2);
    assert_eq!(add.params[0].ty, Some(Type::Int));
    assert_eq!(add.return_type, Some(Type::Int));
    assert_eq!(add.local_count, 2);
    // Parameters are the first local slots, `return` ends the call, and a trailing
    // `NULL; RETURN` covers falling off the end.
    assert_eq!(
        add.code,
        vec![
            Instruction::LoadLocal(0),
            Instruction::LoadLocal(1),
            Instruction::Add,
            Instruction::Return,
            Instruction::Null,
            Instruction::Return,
        ]
    );
    // The call site pushes the callee, then the arguments, then CALL.
    let call_site = &chunk.code[chunk.code.len() - 6..];
    assert_eq!(
        call_site,
        [
            Instruction::MakeFunction(0),
            Instruction::Constant(0),
            Instruction::Constant(1),
            Instruction::Call(2),
            Instruction::PrintLine(1),
            Instruction::Halt,
        ]
    );
    chunk.validate().unwrap();
}

#[test]
fn function_locals_are_numbered_after_the_parameters() {
    let chunk = compile("fn f(a, b) {\n let c = 1\n let d = 2\n return a\n}");
    assert_eq!(chunk.functions[0].local_count, 4);
    assert_eq!(chunk.local_count, 0, "functions do not use the top-level slots");
    let code = &chunk.functions[0].code;
    assert!(code.contains(&Instruction::StoreLocal(2)) && code.contains(&Instruction::StoreLocal(3)));
}

#[test]
fn functions_are_hoisted_and_anonymous_ones_get_their_own_prototype() {
    let chunk = compile("let f = fn(x) {\n return x\n}\nfn named() {\n}\nlet g = named");
    let names: Vec<_> = chunk.functions.iter().map(|f| f.name.clone()).collect();
    assert_eq!(names, vec![Some("named".to_string()), None]);
    // `named` was hoisted (index 0); the anonymous function was compiled where it appears (index 1).
    assert!(chunk.code.contains(&Instruction::MakeFunction(1)));
    assert!(chunk.code.contains(&Instruction::MakeFunction(0)));
}

#[test]
fn defaults_and_types_are_recorded_in_the_prototype() {
    let chunk = compile("fn f(a: Int, b: String = \"hi\", c = 2.5, d: Int? = null) -> Any {\n}");
    let params = &chunk.functions[0].params;
    assert_eq!(params[0].default, None);
    assert_eq!(params[1].default, Some(Literal::Str("hi".into())));
    assert_eq!(params[2].default, Some(Literal::Float(2.5)));
    assert_eq!(params[3].default, Some(Literal::Null));
    assert_eq!(params[3].ty, Some(Type::Nullable(BaseType::Int)));
    assert_eq!(chunk.functions[0].return_type, Some(Type::Any));
}

#[test]
fn calls_through_values_use_the_generic_call_path() {
    let chunk = compile("fn f(a) {\n}\nlet g = f\ng(1)");
    // `g(1)`: load g, push the argument, CALL — no MAKE_FUNCTION for the call itself.
    let tail = &chunk.code[chunk.code.len() - 5..];
    assert_eq!(
        tail,
        [
            Instruction::LoadLocal(0),
            Instruction::Constant(0),
            Instruction::Call(1),
            Instruction::Pop,
            Instruction::Halt,
        ]
    );
}

#[test]
fn only_bodies_with_returns_use_return_instructions_in_code() {
    let chunk = compile("fn f() {\n}");
    assert_eq!(chunk.functions[0].code, vec![Instruction::Null, Instruction::Return]);
    assert!(!chunk.code.contains(&Instruction::Return), "top-level code never returns");
}

#[test]
fn function_bytecode_round_trips_through_the_binary_format() {
    let source = "fn greet(name: String, msg: String = \"Hi\", n: Int? = null, k = -3, f = 1.5, b = false) -> String {\n return msg + name\n}\nlet anon = fn(x: Int[]) {\n return x.length\n}\nlet arr: Int[] = [1, 2]\noutln(greet(\"A\"), anon(arr))";
    let chunk = compile(source);
    let decoded = Chunk::from_bytes(&chunk.to_bytes()).expect("decode");
    assert_eq!(decoded, chunk);
    let mut original = Vec::new();
    let mut restored = Vec::new();
    run_chunk(&chunk, &mut original).unwrap();
    run_chunk(&decoded, &mut restored).unwrap();
    assert_eq!(original, restored);
    assert_eq!(String::from_utf8(restored).unwrap(), "HiA 2\n");
}

#[test]
fn corrupt_function_sections_are_rejected() {
    let good = compile("fn f(a: Int) -> Int {\n return a\n}\noutln(f(1))").to_bytes();
    assert!(Chunk::from_bytes(&good).is_ok());
    // Every truncation of a valid file must be reported, never crash.
    for len in 0..good.len() {
        assert!(Chunk::from_bytes(&good[..len]).is_err(), "truncated at {len}");
    }
    // Flip single bytes of the function section: still no panic.
    for index in good.len().saturating_sub(80)..good.len() {
        let mut broken = good.clone();
        broken[index] ^= 0xff;
        let _ = Chunk::from_bytes(&broken);
    }
}

#[test]
fn validation_covers_functions() {
    let at = Position::UNKNOWN;
    let proto = |code: Vec<Instruction>, local_count: u32| FunctionProto {
        name: Some("f".into()),
        params: vec![],
        return_type: None,
        local_count,
        positions: vec![at; code.len()],
        code,
        is_async: false,
    };
    let with = |function: FunctionProto, main: &[Instruction]| {
        let mut chunk = Chunk::new();
        for instruction in main {
            chunk.emit(*instruction, at);
        }
        chunk.functions.push(function);
        chunk
    };
    let good = with(
        proto(vec![Instruction::Null, Instruction::Return], 0),
        &[Instruction::MakeFunction(0), Instruction::Pop, Instruction::Halt],
    );
    good.validate().unwrap();

    // RETURN in top-level code, HALT in a function, a function that does not end in RETURN.
    let e = with(proto(vec![Instruction::Null, Instruction::Return], 0), &[Instruction::Null, Instruction::Return, Instruction::Halt])
        .validate()
        .unwrap_err();
    assert_eq!(e.kind, ErrorKind::InvalidBytecode);
    assert!(e.message.contains("RETURN outside"), "{e}");
    let e = with(proto(vec![Instruction::Halt, Instruction::Return], 0), &[Instruction::Halt]).validate().unwrap_err();
    assert!(e.message.contains("HALT inside a function"), "{e}");
    let e = with(proto(vec![Instruction::Null], 0), &[Instruction::Halt]).validate().unwrap_err();
    assert!(e.message.contains("does not end with RETURN"), "{e}");
    // Operand checks apply inside functions with the function's own slot count.
    let e = with(proto(vec![Instruction::LoadLocal(0), Instruction::Return], 0), &[Instruction::Halt]).validate().unwrap_err();
    assert!(e.message.contains("in function 'f'") && e.message.contains("local slots"), "{e}");
    let e = with(proto(vec![Instruction::Jump(9), Instruction::Return], 0), &[Instruction::Halt]).validate().unwrap_err();
    assert_eq!(e.kind, ErrorKind::InvalidBytecode);
    // MAKE_FUNCTION must name an existing function; parameters need slots.
    let e = with(proto(vec![Instruction::Null, Instruction::Return], 0), &[Instruction::MakeFunction(3), Instruction::Halt]).validate().unwrap_err();
    assert!(e.message.contains("missing function"), "{e}");
    let mut bad = good.clone();
    bad.functions[0].params.push(Param { name: "p".into(), ty: None, default: None, pos: at });
    assert!(bad.validate().unwrap_err().message.contains("more parameters than local slots"));
}

#[test]
fn function_instructions_decode_and_display() {
    assert_eq!(Instruction::decode(39, 7).unwrap(), Instruction::MakeFunction(7));
    assert_eq!(Instruction::decode(40, 2).unwrap(), Instruction::Call(2));
    assert_eq!(Instruction::decode(41, 0).unwrap(), Instruction::Return);
    assert_eq!(Instruction::MakeFunction(3).to_string(), "MAKE_FUNCTION 3");
    assert_eq!(Instruction::Call(2).to_string(), "CALL 2");
    assert_eq!(Instruction::Return.to_string(), "RETURN");
    assert_eq!(
        Instruction::decode(23, Type::Function.tag()).unwrap(),
        Instruction::AssertType(Type::Function)
    );
}

#[test]
fn disassembly_lists_functions() {
    let listing = compile("fn add(a: Int, b: Int) -> Int {\n return a + b\n}\nlet g = add\nlet h = fn(x) {\n return x\n}").disassemble();
    for needle in ["== fn #0 add(a: Int, b: Int) -> Int", "== fn #1 <anonymous>(x)", "MAKE_FUNCTION", "RETURN", "; add"] {
        assert!(listing.contains(needle), "missing {needle} in:\n{listing}");
    }
}

#[test]
fn analysis_reports_the_same_errors_as_compilation() {
    for source in [
        "fn f() -> Int {\n return \"x\"\n}",
        "fn f(a, a) {\n}",
        "foo()",
        "return 1",
        "fn f() {\n return later\n}\nlet later = 1",
        "fn f(a: Int = \"s\") {\n}",
    ] {
        let program = argon::parse_source(source).unwrap();
        let analysis = argon::compiler::analyze(&program).unwrap_err();
        assert_eq!(analysis, compile_err(source), "{source}");
    }
    let program = argon::parse_source("fn f() {\n}\nf()").unwrap();
    assert!(argon::compiler::analyze(&program).is_ok());
}

#[test]
fn function_type_annotation_round_trips() {
    let chunk = compile("fn f(g: Fn) -> Fn {\n return g\n}");
    assert_eq!(chunk.functions[0].params[0].ty, Some(Type::Function));
    assert_eq!(Type::Function.to_string(), "Fn");
    assert_eq!(Type::from_tag(Type::Function.tag()), Some(Type::Function));
}
