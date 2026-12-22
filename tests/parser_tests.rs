use argon::ast::{Expr, Literal, Program, Stmt, Type, UnaryOp};
use argon::errors::ErrorKind;
use argon::parse_source;

fn parse(source: &str) -> Program {
    parse_source(source).expect("parsing should succeed")
}

/// Renders an expression with explicit parentheses so tests can assert grouping.
fn show(expr: &Expr) -> String {
    match expr {
        Expr::Literal { value, .. } => match value {
            Literal::Int(n) => n.to_string(),
            Literal::Float(n) => format!("{n:?}"),
            Literal::Num(kind, text) => format!("{text}{}", kind.suffix()),
            Literal::Str(s) => format!("{s:?}"),
            Literal::Bool(b) => b.to_string(),
            Literal::Null => "null".to_string(),
        },
        Expr::Variable { name, .. } => name.clone(),
        Expr::Input { target, .. } => format!("in({})", target.as_deref().unwrap_or("")),
        Expr::Array { elements, .. } => format!(
            "[{}]",
            elements.iter().map(show).collect::<Vec<_>>().join(", ")
        ),
        Expr::Map { entries, explicit, .. } => format!(
            "{}{{{}}}",
            explicit.map(|ty| format!("{ty} ")).unwrap_or_default(),
            entries
                .iter()
                .map(|e| format!("{}: {}", show(&e.key), show(&e.value)))
                .collect::<Vec<_>>()
                .join(", ")
        ),
        Expr::Index { target, index, .. } => format!("{}[{}]", show(target), show(index)),
        Expr::Method {
            target, name, args, ..
        } => format!(
            "{}.{}({})",
            show(target),
            name,
            args.iter().map(show).collect::<Vec<_>>().join(", ")
        ),
        Expr::Property { target, name, .. } => format!("{}.{}", show(target), name),
        Expr::If {
            condition,
            then_value,
            else_value,
            ..
        } => format!(
            "(if {} then {} else {})",
            show(condition),
            show(then_value),
            show(else_value)
        ),
        Expr::SafeAccess { target, name, args, .. } => match args {
            Some(args) => format!(
                "{}?.{}({})",
                show(target),
                name,
                args.iter().map(show).collect::<Vec<_>>().join(", ")
            ),
            None => format!("{}?.{}", show(target), name),
        },
        Expr::Switch { node } => format!("switch {} ({} cases)", show(&node.subject), node.arms.len()),
        Expr::GenericCall { name, type_args, args, .. } => format!("{name} of {} ({})", type_args.len(), args.len()),
        Expr::GenericVariant { name, variant, .. } => format!("{name}.{variant}"),
        Expr::Call { callee, args, .. } => format!(
            "{}({})",
            show(callee),
            args.iter().map(show).collect::<Vec<_>>().join(", ")
        ),
        Expr::Function { decl } => format!("fn/{}", decl.params.len()),
        Expr::Unary { op, operand, .. } => format!("({}{})", op.symbol(), show(operand)),
        Expr::Await { operand, .. } => format!("(await {})", show(operand)),
        Expr::Binary {
            op, left, right, ..
        } => format!("({} {} {})", show(left), op.symbol(), show(right)),
    }
}

fn first_outln_arg(source: &str) -> String {
    match &parse(source).statements[0] {
        Stmt::Outln { args, .. } => show(&args[0]),
        other => panic!("expected outln, got {other:?}"),
    }
}

#[test]
fn parses_static_declaration() {
    let program = parse("let age: Int = 14");
    match &program.statements[0] {
        Stmt::Let { name, ty, init, .. } => {
            assert_eq!(name, "age");
            assert_eq!(*ty, Some(Type::Int));
            assert_eq!(show(init.as_ref().unwrap()), "14");
        }
        other => panic!("unexpected {other:?}"),
    }
}

#[test]
fn parses_all_static_types() {
    let program = parse(
        "let a: Int = 1 let b: Float = 2.5 let c: String = \"s\" let d: Bool = true let e: Any = 1",
    );
    let types: Vec<_> = program
        .statements
        .iter()
        .map(|s| match s {
            Stmt::Let { ty, .. } => *ty,
            _ => None,
        })
        .collect();
    assert_eq!(
        types,
        vec![
            Some(Type::Int),
            Some(Type::Float),
            Some(Type::String),
            Some(Type::Bool),
            Some(Type::Any)
        ]
    );
}

#[test]
fn parses_dynamic_declaration_and_assignment() {
    let program = parse("let data = 100\ndata = \"Hello\"");
    assert!(matches!(&program.statements[0], Stmt::Let { ty: None, .. }));
    match &program.statements[1] {
        Stmt::Assign { name, value, .. } => {
            assert_eq!(name, "data");
            assert_eq!(show(value), "\"Hello\"");
        }
        other => panic!("unexpected {other:?}"),
    }
}

#[test]
fn multiplication_binds_tighter_than_addition() {
    assert_eq!(first_outln_arg("outln(10 + 5 * 2)"), "(10 + (5 * 2))");
}

#[test]
fn parentheses_override_precedence() {
    assert_eq!(first_outln_arg("outln((10 + 5) * 2)"), "((10 + 5) * 2)");
}

#[test]
fn binary_operators_are_left_associative() {
    assert_eq!(first_outln_arg("outln(10 - 5 - 2)"), "((10 - 5) - 2)");
    assert_eq!(first_outln_arg("outln(100 / 10 / 5)"), "((100 / 10) / 5)");
    assert_eq!(first_outln_arg("outln(7 % 4 * 2)"), "((7 % 4) * 2)");
}

#[test]
fn comparison_and_logical_precedence() {
    assert_eq!(
        first_outln_arg("outln(1 + 2 < 4 && true || false)"),
        "((((1 + 2) < 4) && true) || false)"
    );
    assert_eq!(
        first_outln_arg("outln(a == b != c)"),
        "((a == b) != c)"
    );
}

#[test]
fn unary_operators_bind_tightest() {
    assert_eq!(first_outln_arg("outln(-2 * 3)"), "((-2) * 3)");
    assert_eq!(first_outln_arg("outln(!a && b)"), "((!a) && b)");
    assert_eq!(first_outln_arg("outln(10 - -5)"), "(10 - (-5))");
    match &parse("outln(!true)").statements[0] {
        Stmt::Outln { args, .. } => assert!(matches!(
            &args[0],
            Expr::Unary {
                op: UnaryOp::Not,
                ..
            }
        )),
        other => panic!("unexpected {other:?}"),
    }
}

#[test]
fn outln_accepts_multiple_and_zero_arguments() {
    match &parse("outln(\"a\", 1, true)").statements[0] {
        Stmt::Outln { args, .. } => assert_eq!(args.len(), 3),
        other => panic!("unexpected {other:?}"),
    }
    match &parse("outln()").statements[0] {
        Stmt::Outln { args, .. } => assert!(args.is_empty()),
        other => panic!("unexpected {other:?}"),
    }
}

#[test]
fn parses_if_else_and_else_if() {
    let program = parse("if a { outln(1) } else if b { outln(2) } else { outln(3) }");
    match &program.statements[0] {
        Stmt::If {
            then_branch,
            else_branch: Some(else_branch),
            ..
        } => {
            assert_eq!(then_branch.len(), 1);
            assert!(matches!(&else_branch[0], Stmt::If { else_branch: Some(_), .. }));
        }
        other => panic!("unexpected {other:?}"),
    }
}

#[test]
fn parses_nested_conditions() {
    let program = parse("if a { if b { outln(1) } }");
    match &program.statements[0] {
        Stmt::If { then_branch, .. } => assert!(matches!(&then_branch[0], Stmt::If { .. })),
        other => panic!("unexpected {other:?}"),
    }
}

#[test]
fn parses_while_break_continue() {
    let program = parse("while true { if x { break } continue }");
    match &program.statements[0] {
        Stmt::While { body, .. } => {
            assert!(matches!(&body[0], Stmt::If { .. }));
            assert!(matches!(&body[1], Stmt::Continue { .. }));
        }
        other => panic!("unexpected {other:?}"),
    }
}

#[test]
fn records_source_positions() {
    let program = parse("let a = 1\n  a = 2");
    match &program.statements[1] {
        Stmt::Assign { pos, .. } => assert_eq!((pos.line, pos.column), (2, 3)),
        other => panic!("unexpected {other:?}"),
    }
}

#[test]
fn reports_missing_expression() {
    let err = parse_source("let a =").unwrap_err();
    assert_eq!(err.kind, ErrorKind::MissingExpression);
    let err = parse_source("outln(1 + )").unwrap_err();
    assert_eq!(err.kind, ErrorKind::MissingExpression);
    assert_eq!(err.line, Some(1));
}

#[test]
fn reports_unexpected_syntax() {
    for source in [
        "let = 5",
        "let a 5",
        "outln 5",
        "outln(1",
        "if true { outln(1)",
        "if true outln(1)",
        "}",
        "x",
        "else { }",
        "(1 + 2",
    ] {
        let err = parse_source(source).expect_err(source);
        assert!(
            matches!(
                err.kind,
                ErrorKind::UnexpectedSyntax | ErrorKind::MissingExpression
            ),
            "{source}: {err}"
        );
        assert!(err.line.is_some(), "{source}: error should carry a line");
    }
}

#[test]
fn unknown_type_error_names_the_type() {
    // Struct and enum names are resolved by the compiler, which knows the declarations.
    assert!(parse_source("let a: Foo = 1").is_ok());
    for source in ["let a: Foo = 1", "fn f() -> Foo {\n}", "fn f(a: Foo) {\n}"] {
        let err = argon::compile_source(source).unwrap_err();
        assert_eq!(err.kind, ErrorKind::UnexpectedSyntax, "{source}");
        assert!(err.message.contains("Foo"), "{err}");
    }
}

// ------------------------------------------------- null, out, in

use argon::ast::BaseType;

fn let_parts(source: &str) -> (Option<Type>, Option<String>) {
    match &parse(source).statements[0] {
        Stmt::Let { ty, init, .. } => (*ty, init.as_ref().map(show)),
        other => panic!("expected let, got {other:?}"),
    }
}

#[test]
fn parses_declaration_without_initializer() {
    assert_eq!(let_parts("let input"), (None, None));
    assert_eq!(let_parts("let input: Any"), (Some(Type::Any), None));
}

#[test]
fn declaration_without_initializer_does_not_swallow_next_statement() {
    let program = parse("let input\nout(\"x\")\nlet other = 1");
    assert_eq!(program.statements.len(), 3);
    assert!(matches!(&program.statements[1], Stmt::Out { .. }));
}

#[test]
fn parses_nullable_types() {
    assert_eq!(let_parts("let a: Int?"), (Some(Type::Nullable(BaseType::Int)), None));
    assert_eq!(let_parts("let a: Float?"), (Some(Type::Nullable(BaseType::Float)), None));
    assert_eq!(
        let_parts("let a: String? = null"),
        (Some(Type::Nullable(BaseType::String)), Some("null".to_string()))
    );
    assert_eq!(let_parts("let a: Bool? = true"), (Some(Type::Nullable(BaseType::Bool)), Some("true".to_string())));
}

#[test]
fn any_cannot_be_made_nullable() {
    let err = parse_source("let a: Any? = 1").unwrap_err();
    assert_eq!(err.kind, ErrorKind::UnexpectedSyntax);
    assert!(err.message.contains("Any"));
    assert_eq!(parse_source("let a: Int??").unwrap_err().kind, ErrorKind::UnexpectedSyntax);
}

#[test]
fn parses_null_literal() {
    assert_eq!(first_outln_arg("outln(null)"), "null");
    assert_eq!(first_outln_arg("outln(a == null)"), "(a == null)");
}

#[test]
fn parses_out_statement() {
    match &parse("out(\"Enter anything: \")").statements[0] {
        Stmt::Out { args, .. } => assert_eq!(args.len(), 1),
        other => panic!("unexpected {other:?}"),
    }
    match &parse("out()").statements[0] {
        Stmt::Out { args, .. } => assert!(args.is_empty()),
        other => panic!("unexpected {other:?}"),
    }
    assert!(matches!(&parse("outln(1)").statements[0], Stmt::Outln { .. }));
}

#[test]
fn parses_in_as_statement() {
    match &parse("in(input)").statements[0] {
        Stmt::Input { target, .. } => assert_eq!(target.as_deref(), Some("input")),
        other => panic!("unexpected {other:?}"),
    }
    match &parse("in()").statements[0] {
        Stmt::Input { target, .. } => assert_eq!(*target, None),
        other => panic!("unexpected {other:?}"),
    }
}

#[test]
fn parses_in_as_expression() {
    assert_eq!(let_parts("let answer = in(input)").1.as_deref(), Some("in(input)"));
    assert_eq!(first_outln_arg("outln(in(input))"), "in(input)");
    assert_eq!(first_outln_arg("outln(\"a\" + in(x))"), "(\"a\" + in(x))");
    assert_eq!(first_outln_arg("outln(in())"), "in()");
}

#[test]
fn rejects_malformed_io_calls() {
    for source in [
        "in", "in(", "in(1)", "in(a, b)", "in(a", "in(a) + 1", "out", "out(", "out(1", "outln", "let x = in",
    ] {
        let err = parse_source(source).expect_err(source);
        assert!(
            matches!(err.kind, ErrorKind::UnexpectedSyntax | ErrorKind::MissingExpression),
            "{source}: {err}"
        );
    }
}

// ------------------------------------------------- arrays

fn first_stmt(source: &str) -> Stmt {
    parse(source).statements.remove(0)
}

#[test]
fn parses_array_literals() {
    assert_eq!(let_parts("let a = [10, 20, 30]").1.as_deref(), Some("[10, 20, 30]"));
    assert_eq!(let_parts("let a = []").1.as_deref(), Some("[]"));
    assert_eq!(
        let_parts("let m = [10, \"Hello\", true, null, 2.5]").1.as_deref(),
        Some("[10, \"Hello\", true, null, 2.5]")
    );
    assert_eq!(let_parts("let g = [[1, 2], [3]]").1.as_deref(), Some("[[1, 2], [3]]"));
    assert_eq!(let_parts("let a = [1 + 2 * 3, -4]").1.as_deref(), Some("[(1 + (2 * 3)), (-4)]"));
}

#[test]
fn parses_indexing() {
    assert_eq!(first_outln_arg("outln(numbers[0])"), "numbers[0]");
    assert_eq!(first_outln_arg("outln(numbers[i + 1])"), "numbers[(i + 1)]");
    assert_eq!(first_outln_arg("outln(grid[1][2])"), "grid[1][2]");
    assert_eq!(first_outln_arg("outln([10, 20][1])"), "[10, 20][1]");
    assert_eq!(first_outln_arg("outln(numbers[numbers.length - 1])"), "numbers[(numbers.length - 1)]");
}

#[test]
fn parses_method_calls_and_length() {
    assert_eq!(first_outln_arg("outln(numbers.length)"), "numbers.length");
    assert_eq!(first_outln_arg("outln(numbers.contains(20))"), "numbers.contains(20)");
    assert_eq!(first_outln_arg("outln(numbers.pop())"), "numbers.pop()");
    assert_eq!(first_outln_arg("outln(grid[0].length)"), "grid[0].length");
}

#[test]
fn postfix_binds_tighter_than_unary_and_binary_operators() {
    assert_eq!(first_outln_arg("outln(-a[0])"), "(-a[0])");
    assert_eq!(first_outln_arg("outln(!a.contains(1))"), "(!a.contains(1))");
    assert_eq!(first_outln_arg("outln(a[0] + b[1] * 2)"), "(a[0] + (b[1] * 2))");
    assert_eq!(first_outln_arg("outln(a + b)"), "(a + b)");
    assert_eq!(first_outln_arg("outln(a.length < b.length && c)"), "((a.length < b.length) && c)");
}

#[test]
fn parses_element_assignment() {
    match first_stmt("numbers[0] = 100") {
        Stmt::IndexAssign { target, index, value, .. } => {
            assert_eq!(show(&target), "numbers");
            assert_eq!(show(&index), "0");
            assert_eq!(show(&value), "100");
        }
        other => panic!("unexpected {other:?}"),
    }
    match first_stmt("grid[1][2] = a + 1") {
        Stmt::IndexAssign { target, index, value, .. } => {
            assert_eq!(show(&target), "grid[1]");
            assert_eq!(show(&index), "2");
            assert_eq!(show(&value), "(a + 1)");
        }
        other => panic!("unexpected {other:?}"),
    }
}

#[test]
fn parses_method_call_statements() {
    match first_stmt("numbers.push(30)") {
        Stmt::Expr { expr, .. } => assert_eq!(show(&expr), "numbers.push(30)"),
        other => panic!("unexpected {other:?}"),
    }
    assert!(matches!(first_stmt("numbers.pop()"), Stmt::Expr { .. }));
    assert!(matches!(first_stmt("grid[0].clear()"), Stmt::Expr { .. }));
    // Plain assignment is unchanged.
    assert!(matches!(first_stmt("numbers = [1]"), Stmt::Assign { .. }));
}

#[test]
fn consecutive_statements_do_not_merge_into_postfix_chains() {
    let program = parse("let a = b\nc.push(1)\nlet d = e\nf[0] = 2");
    assert_eq!(program.statements.len(), 4);
}

#[test]
fn parses_array_types() {
    assert_eq!(let_parts("let a: Int[] = []").0, Some(Type::ArrayOf(BaseType::Int)));
    assert_eq!(let_parts("let a: Float[]").0, Some(Type::ArrayOf(BaseType::Float)));
    assert_eq!(let_parts("let a: String[] = [\"x\"]").0, Some(Type::ArrayOf(BaseType::String)));
    assert_eq!(let_parts("let a: Bool[]").0, Some(Type::ArrayOf(BaseType::Bool)));
    assert_eq!(let_parts("let a: Any[] = [1, \"x\"]").0, Some(Type::Array));
}

#[test]
fn rejects_unsupported_array_types() {
    for source in ["let a: Int[][]", "let a: Int[]?", "let a: Int?[]", "let a: Int[", "let a: Int[1]", "let a: Foo[]"] {
        let err = parse_source(source).expect_err(source);
        assert_eq!(err.kind, ErrorKind::UnexpectedSyntax, "{source}: {err}");
    }
}

#[test]
fn rejects_malformed_array_syntax() {
    for source in [
        "let a = [1, 2",
        "let a = [1 2]",
        "let a = [1,]",
        "let a = [,]",
        "outln(a[)",
        "outln(a[0)",
        "outln(a[])",
        "outln(a.)",
        "outln(a.1)",
        "outln(a.push(1)",
        "a[0]",
        "a.length",
        "a.length = 3",
        "a.push(1) = 2",
        "a[0] =",
        "[1, 2] = 3",
    ] {
        let err = parse_source(source).expect_err(source);
        assert!(
            matches!(err.kind, ErrorKind::UnexpectedSyntax | ErrorKind::MissingExpression),
            "{source}: {err}"
        );
        assert!(err.line.is_some(), "{source}");
    }
}

// ------------------------------------------------- nesting limits

#[test]
fn hostile_nesting_is_a_clean_error_not_a_crash() {
    let deep = 100_000;
    for source in [
        format!("outln({}1{})", "(".repeat(deep), ")".repeat(deep)),
        format!("let a = {}{}", "[".repeat(deep), "]".repeat(deep)),
        format!("outln({}true)", "!".repeat(deep)),
        format!("outln({}1)", "-".repeat(deep)),
        format!("outln(a{})", "[0]".repeat(deep)),
        format!("outln(a{})", ".length".repeat(deep)),
        format!("outln(1{})", " + 1".repeat(deep)),
        format!("{}outln(1){}", "if true { ".repeat(deep), " }".repeat(deep)),
        format!("{}", "while true { ".repeat(deep)),
    ] {
        let err = parse_source(&source).expect_err("must be rejected");
        assert_eq!(err.kind, ErrorKind::UnexpectedSyntax);
        assert!(err.message.contains("nested too deeply"), "{err}");
    }
}

#[test]
fn reasonable_nesting_still_parses_and_runs() {
    let parens = format!("outln({}1{})", "(".repeat(100), ")".repeat(100));
    assert_eq!(argon::run_source(&parens).unwrap(), "1\n");
    let nested = format!("let a = {}1{}\noutln(a.length)", "[".repeat(100), "]".repeat(100));
    assert_eq!(argon::run_source(&nested).unwrap(), "1\n");
    let sum = format!("outln(0{})", " + 1".repeat(300));
    assert_eq!(argon::run_source(&sum).unwrap(), "300\n");
    let blocks = format!("{}outln(\"deep\"){}", "if true { ".repeat(100), " }".repeat(100));
    assert_eq!(argon::run_source(&blocks).unwrap(), "deep\n");
    // Sibling expressions do not accumulate depth.
    let wide = format!("outln({})", vec!["(1)"; 1000].join(", "));
    assert!(argon::run_source(&wide).is_ok());
    let many_statements = "outln(1)\n".repeat(5000);
    assert!(argon::run_source(&many_statements).is_ok());
}

#[test]
fn nesting_at_the_limit_compiles_on_a_small_stack() {
    // Test threads have small stacks; the limit must keep every later stage within them.
    let source = format!("outln(0{})", " + 1".repeat(390));
    assert_eq!(argon::run_source(&source).unwrap(), "390\n");
    let source = format!("let a = {}1{}", "[".repeat(125), "]".repeat(125));
    assert!(argon::run_source(&source).is_ok());
    let source = format!("outln({}1{})", "(".repeat(125), ")".repeat(125));
    assert_eq!(argon::run_source(&source).unwrap(), "1\n");
    let source = format!("{}outln(1){}", "while false { ".repeat(125), " }".repeat(125));
    assert!(argon::run_source(&source).is_ok());
    let source = format!("outln({}1)", "-".repeat(390));
    assert_eq!(argon::run_source(&source).unwrap(), "1\n");
    let source = format!("let a = [0]\noutln(a{})", ".length".repeat(1));
    assert_eq!(argon::run_source(&source).unwrap(), "1\n");
}

// ------------------------------------------------- functions

use argon::ast::FunctionDecl;

fn function_decl(source: &str) -> FunctionDecl {
    match first_stmt(source) {
        Stmt::Function(decl) => *decl,
        other => panic!("expected a function declaration, got {other:?}"),
    }
}

#[test]
fn parses_function_declarations() {
    let decl = function_decl("fn greet() {\n    outln(\"Hello, Argon!\")\n}");
    assert_eq!(decl.name.as_deref(), Some("greet"));
    assert!(decl.params.is_empty());
    assert_eq!(decl.return_type, None);
    assert_eq!(decl.body.len(), 1);
    assert_eq!((decl.pos.line, decl.pos.column), (1, 1));
}

#[test]
fn parses_typed_parameters_and_return_types() {
    let decl = function_decl("fn add(a: Int, b: Int) -> Int {\n return a + b\n}");
    assert_eq!(decl.params.len(), 2);
    assert_eq!(decl.params[0].name, "a");
    assert_eq!(decl.params[0].ty, Some(Type::Int));
    assert_eq!(decl.params[1].ty, Some(Type::Int));
    assert_eq!(decl.return_type, Some(Type::Int));
    match &decl.body[0] {
        Stmt::Return { value: Some(value), .. } => assert_eq!(show(value), "(a + b)"),
        other => panic!("unexpected {other:?}"),
    }
}

#[test]
fn parses_untyped_defaulted_and_complex_parameters() {
    let decl = function_decl("fn f(a, b: String = \"x\", c = -2, d = -1.5, e: Int? = null, g: Int[] , h: Fn, i = true) -> Int[] {\n}");
    let types: Vec<_> = decl.params.iter().map(|p| p.ty).collect();
    assert_eq!(
        types,
        vec![
            None,
            Some(Type::String),
            None,
            None,
            Some(Type::Nullable(BaseType::Int)),
            Some(Type::ArrayOf(BaseType::Int)),
            Some(Type::Function),
            None
        ]
    );
    use argon::ast::Literal;
    let defaults: Vec<_> = decl.params.iter().map(|p| p.default.clone()).collect();
    assert_eq!(
        defaults,
        vec![
            None,
            Some(Literal::Str("x".into())),
            Some(Literal::Int(-2)),
            Some(Literal::Float(-1.5)),
            Some(Literal::Null),
            None,
            None,
            Some(Literal::Bool(true)),
        ]
    );
    assert_eq!(decl.return_type, Some(Type::ArrayOf(BaseType::Int)));
}

#[test]
fn parses_anonymous_functions() {
    assert_eq!(let_parts("let f = fn(a: Int) -> Int { return a }").1.as_deref(), Some("fn/1"));
    assert_eq!(first_outln_arg("outln(fn() {\n}())"), "fn/0()");
    assert_eq!(let_parts("let fs = [fn(x) { return x }, fn() { }]").1.as_deref(), Some("[fn/1, fn/0]"));
}

#[test]
fn parses_calls() {
    assert_eq!(first_outln_arg("outln(f())"), "f()");
    assert_eq!(first_outln_arg("outln(f(1, g(2), \"x\"))"), "f(1, g(2), \"x\")");
    assert_eq!(first_outln_arg("outln(f(1)(2))"), "f(1)(2)");
    assert_eq!(first_outln_arg("outln(fs[0](1))"), "fs[0](1)");
    assert_eq!(first_outln_arg("outln(a.b(1).length)"), "a.b(1).length");
    assert_eq!(first_outln_arg("outln(f(a)[0])"), "f(a)[0]");
    assert!(matches!(first_stmt("greet()"), Stmt::Expr { .. }));
    assert!(matches!(first_stmt("make()(1)"), Stmt::Expr { .. }));
    assert!(matches!(first_stmt("fs[0](1)"), Stmt::Expr { .. }));
}

#[test]
fn calls_bind_tighter_than_operators() {
    assert_eq!(first_outln_arg("outln(-f(1))"), "(-f(1))");
    assert_eq!(first_outln_arg("outln(f(1) + g(2) * 3)"), "(f(1) + (g(2) * 3))");
    assert_eq!(first_outln_arg("outln(!f() && g())"), "((!f()) && g())");
}

#[test]
fn parses_return_statements() {
    let decl = function_decl("fn f() {\n return 1 + 2\n}");
    assert!(matches!(&decl.body[0], Stmt::Return { value: Some(_), .. }));
    let decl = function_decl("fn f() {\n return\n}");
    assert!(matches!(&decl.body[0], Stmt::Return { value: None, .. }));
    // A value on the next line is a separate statement, not the return value.
    let decl = function_decl("fn f() {\n return\n outln(1)\n}");
    assert!(matches!(&decl.body[0], Stmt::Return { value: None, .. }));
    assert!(matches!(&decl.body[1], Stmt::Outln { .. }));
    // `return` right before the closing brace on the same line.
    let decl = function_decl("fn f() { return }");
    assert!(matches!(&decl.body[0], Stmt::Return { value: None, .. }));
    // A multi-line expression continues after a trailing operator.
    let decl = function_decl("fn f() {\n return 1 +\n 2\n}");
    assert!(matches!(&decl.body[0], Stmt::Return { value: Some(_), .. }));
}

#[test]
fn consecutive_declarations_and_calls_parse_separately() {
    let program = parse("fn a() {\n}\nfn b() {\n}\na()\nb()");
    assert_eq!(program.statements.len(), 4);
    assert!(matches!(&program.statements[0], Stmt::Function(_)));
    assert!(matches!(&program.statements[3], Stmt::Expr { .. }));
}

#[test]
fn rejects_malformed_functions() {
    for source in [
        "fn() {\n}",
        "fn 5() {\n}",
        "fn f {\n}",
        "fn f( {\n}",
        "fn f(a b) {\n}",
        "fn f(a,) {\n}",
        "fn f(,) {\n}",
        "fn f(a:) {\n}",
        "fn f(1) {\n}",
        "fn f() -> {\n}",
        "fn f(a: Int[][]) {\n}",
        "fn f(a: Fn[]) {\n}",
        "fn f(a: Fn?) {\n}",
        "fn f()",
        "fn f() -> Int",
        "fn f() {",
        "fn f(a = ) {\n}",
        "fn f(a = b) {\n}",
        "fn f(a = 1 + 1) {\n}",
        "let f = fn g() {\n}",
        "let f = fn {\n}",
        "let f = fn(",
        "f(",
        "f(1,)",
        "f(1 2)",
        "f(,)",
        "f() = 1",
        "return 1 2",
    ] {
        let err = parse_source(source).expect_err(source);
        assert!(
            matches!(err.kind, ErrorKind::UnexpectedSyntax | ErrorKind::MissingExpression),
            "{source}: {err}"
        );
        assert!(err.line.is_some(), "{source}");
    }
}

#[test]
fn function_syntax_error_messages_are_helpful() {
    let e = parse_source("fn() {\n}").unwrap_err();
    assert!(e.message.contains("needs a name"), "{e}");
    let e = parse_source("let f = fn g() {\n}").unwrap_err();
    assert!(e.message.contains("anonymous function cannot have a name"), "{e}");
    let e = parse_source("fn f(a = 1 + 2) {\n}").unwrap_err();
    assert!(e.message.contains("must be a literal"), "{e}");
    assert_eq!((e.line, e.column), (Some(1), Some(12)));
}

#[test]
fn deeply_nested_functions_are_rejected_cleanly() {
    let source = format!("{}outln(1){}", "let f = fn() { ".repeat(5000), " }".repeat(5000));
    let e = parse_source(&source).unwrap_err();
    assert!(e.message.contains("nested too deeply"), "{e}");
    let calls = format!("outln(f{})", "(1)".repeat(5000));
    assert!(parse_source(&calls).unwrap_err().message.contains("nested too deeply"));
}

// ------------------------------------------------------------------ mappings

#[test]
fn parses_mapping_literals() {
    assert_eq!(first_outln_arg("outln({ name: \"Jeck\", age: 14 })"), "{\"name\": \"Jeck\", \"age\": 14}");
    assert_eq!(first_outln_arg("outln({ \"a-b\": 1 })"), "{\"a-b\": 1}");
    assert_eq!(first_outln_arg("outln({ 1: \"x\", 2 + 3: \"y\" })"), "{1: \"x\", (2 + 3): \"y\"}");
    assert_eq!(first_outln_arg("outln({ a: { b: [1] } })"), "{\"a\": {\"b\": [[1]]}}".replace("[[1]]", "[1]"));
    assert_eq!(first_outln_arg("outln({})"), "{}");
    assert_eq!(first_outln_arg("outln({ a: 1 }[\"a\"])"), "{\"a\": 1}[\"a\"]");
}

#[test]
fn parses_explicit_mapping_types() {
    assert_eq!(first_outln_arg("outln(Map of String, Int { \"a\": 1 })"), "Map of String, Int {\"a\": 1}");
    assert_eq!(first_outln_arg("outln(Map of Int, Bool {})"), "Map of Int, Bool {}");
    assert_eq!(
        first_outln_arg("outln(Map of String, Map of String, Int {})"),
        "Map of String, Map of String, Int {}"
    );
    match &parse("let m: Map of String, Int = {}").statements[0] {
        Stmt::Let { ty: Some(ty), .. } => assert_eq!(ty.to_string(), "Map of String, Int"),
        other => panic!("unexpected {other:?}"),
    }
}

#[test]
fn a_type_after_a_map_type_is_not_swallowed() {
    // `Map of K, V` takes exactly two types, so the rest of a list stays in the list.
    let program = parse("fn f(m: Map of String, Int, flag: Bool, rest) {}\nstruct S { a: Map of Int, Int, b: Int }");
    match &program.statements[0] {
        Stmt::Function(decl) => assert_eq!(decl.params.len(), 3),
        other => panic!("unexpected {other:?}"),
    }
}

#[test]
fn braces_are_blocks_in_statement_position() {
    // Statement-level braces stay blocks, whatever follows.
    assert!(matches!(parse("{ outln(1) }").statements[0], Stmt::Block { .. }));
    assert!(matches!(parse("{ }").statements[0], Stmt::Block { .. }));
    assert!(matches!(parse("if true { outln(1) }").statements[0], Stmt::If { .. }));
    assert!(matches!(parse("while false { }").statements[0], Stmt::While { .. }));
}

#[test]
fn rejects_malformed_mappings() {
    for source in [
        "let m = { a }",
        "let m = { a: 1, , b: 2 }",
        "let m = { a: 1, }",
        "let m = { : 1 }",
        "let m = Map of String {}",
        "let m = Map of String, Int, Bool {}",
        "let m = Map of String, Int",
        "let m: Map of String = 1",
    ] {
        assert!(parse_source(source).is_err(), "{source}");
    }
}
