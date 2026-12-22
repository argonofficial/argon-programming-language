//! Mappings (`{ key: value }` and `Map of K, V`): every program runs on the VM and on the
//! interpreter, and both must produce the same output or the same error.

use argon::builtins::MapKey;
use argon::compiler::bytecode::Chunk;
use argon::compiler::Instruction;
use argon::{compile_source, interpret_source, run_chunk, run_source, ArgonError, ErrorKind};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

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

// ------------------------------------------------------------------ literals and parsing

#[test]
fn identifier_keys_are_string_keys() {
    let source = "let user = {\n    name: \"Jeck\",\n    age: 14,\n    active: true\n}\noutln(user[\"name\"])\noutln(user[\"age\"])\noutln(user[\"active\"])\n";
    assert_eq!(ok(source), "Jeck\n14\ntrue\n");
}

#[test]
fn quoted_keys_and_expression_keys() {
    assert_eq!(
        ok("let user = { \"user-name\": \"Jeck\", \"user-age\": 14 }\noutln(user[\"user-name\"], user[\"user-age\"])"),
        "Jeck 14\n"
    );
    assert_eq!(
        ok("let names = { 1: \"First\", 2: \"Second\" }\noutln(names[1])\noutln(names[2])"),
        "First\nSecond\n"
    );
    // A parenthesized key is an expression, not a name.
    assert_eq!(ok("let k = \"x\"\nlet m = { (k): 1, \"y\": 2 }\noutln(m[\"x\"], m.length)"), "1 2\n");
    assert_eq!(ok("let m = { 1 + 1: \"two\", -3: \"minus three\" }\noutln(m[2], m[-3])"), "two minus three\n");
}

#[test]
fn explicit_generic_mappings() {
    let source = "let scores = Map of String, Int {\n    \"Jeck\": 95,\n    \"Alex\": 88,\n    \"John\": 91\n}\noutln(scores[\"Alex\"])\noutln(scores.length)";
    assert_eq!(ok(source), "88\n3\n");
    assert_eq!(ok("let scores = Map of String, Int {}\noutln(scores.length)\nscores[\"a\"] = 1\noutln(scores.length)"), "0\n1\n");
    assert_eq!(
        ok("let scores: Map of String, Int = { \"Jeck\": 95, \"Alex\": 88 }\noutln(scores[\"Jeck\"])"),
        "95\n"
    );
    assert_eq!(ok("let m: Map of String, Int = {}\nm[\"x\"] = 7\noutln(m[\"x\"])"), "7\n");
    assert_eq!(
        ok("let m = Map of Bool, String { true: \"yes\", false: \"no\" }\noutln(m[true], m[false])"),
        "yes no\n"
    );
    assert_eq!(ok("let m = Map of Int, String { 1: \"a\" }\noutln(m[1])"), "a\n");
    assert_eq!(ok("let m = Map of Float, Int { 1.5: 1, 2.5: 2 }\noutln(m[2.5])"), "2\n");
}

#[test]
fn nested_mappings_keep_their_own_types() {
    let source = "let players = Map of String, Map of String, Int {\n    \"Jeck\": {\n        \"health\": 100,\n        \"mana\": 50\n    }\n}\noutln(players[\"Jeck\"][\"mana\"])\nplayers[\"Jeck\"][\"mana\"] = 45\noutln(players[\"Jeck\"][\"mana\"])";
    assert_eq!(ok(source), "50\n45\n");
    // The inner mapping is a `Map of String, Int`: other values are rejected.
    let err = fails("let players = Map of String, Map of String, Int { \"a\": { \"x\": 1 } }\nplayers[\"a\"][\"x\"] = \"no\"");
    assert_eq!(err.kind, ErrorKind::TypeMismatch);
    let player = "let player = { stats: { health: 100, mana: 50 } }\noutln(player[\"stats\"][\"health\"])\nplayer[\"stats\"][\"health\"] = 90\noutln(player[\"stats\"][\"health\"])";
    assert_eq!(ok(player), "100\n90\n");
}

#[test]
fn braces_still_mean_blocks_in_statement_position() {
    let source = "fn f(n: Int) -> Int {\n    if n > 1 {\n        return 1\n    }\n    {\n        let inner = 5\n        outln(inner)\n    }\n    return n\n}\nstruct P { x: Int }\nenum E { A, B }\nfor i in 0..<2 {\n    outln(i)\n}\noutln(f(0))\nlet m = {}\n";
    // `let m = {}` has nothing to infer from, which is reported; the rest parsed as blocks.
    let err = fails(source);
    assert_eq!(err.kind, ErrorKind::InvalidMapping);
    let fine = source.replace("let m = {}\n", "let m: Map of Int, Int = {}\noutln(m.length)\n");
    assert_eq!(ok(&fine), "0\n1\n5\n0\n0\n");
}

#[test]
fn mapping_literals_in_expression_positions() {
    assert_eq!(ok("outln({ a: 1 } == { a: 1 })\noutln({ a: 1, b: 2 } == { b: 2, a: 1 })\noutln({ a: 1 } == { a: 2 })"), "true\ntrue\nfalse\n");
    assert_eq!(
        ok("fn first(m: Map of String, Int) -> Int {\n    return m[\"a\"]\n}\noutln(first({ a: 7 }))"),
        "7\n"
    );
    assert_eq!(ok("let items = [{ a: 1 }, { a: 2 }]\noutln(items[1][\"a\"])"), "2\n");
}

#[test]
fn invalid_mapping_syntax() {
    for source in [
        "let m = { a 1 }",
        "let m = { a: }",
        "let m = { a: 1 b: 2 }",
        "let m = { a: 1, }",
        "let m = { a: 1",
        "let m = Map { \"a\": 1 }",
    ] {
        let err = fails(source);
        assert!(!err.message.is_empty(), "{source}");
    }
    assert!(fails("let m = { a: 1, }").message.contains("trailing comma"));
}

// ------------------------------------------------------------------ types

#[test]
fn map_type_arguments_are_validated() {
    for source in [
        "let m = Map of String {}",
        "let m = Map of String, Int, Bool {}",
        "let m: Map of String = {}",
        "let m: Map = {}",
        "let m: Map of String, Int, Bool = {}",
        "fn f() -> Map of String, Int, Bool {\n    return {}\n}",
        "struct S { m: Map of String, Int, Bool }",
    ] {
        let err = fails(source);
        assert_eq!(err.kind, ErrorKind::InvalidGeneric, "{source}: {err}");
        assert!(err.message.contains("Map"), "{source}: {err}");
    }
}

#[test]
fn map_cannot_be_shadowed() {
    for source in ["struct Map { x: Int }", "enum Map { A, B }"] {
        let err = fails(source);
        assert!(err.message.contains("built-in type"), "{source}: {err}");
    }
}

#[test]
fn key_and_value_types_are_enforced_statically() {
    let err = fails("let m = Map of String, Int {}\nm[\"a\"] = \"x\"");
    assert_eq!(err.kind, ErrorKind::TypeMismatch);
    let err = fails("let m = Map of String, Int {}\nm[1] = 1");
    assert_eq!(err.kind, ErrorKind::TypeMismatch);
    let err = fails("let m = Map of String, Int { \"a\": \"x\" }");
    assert_eq!(err.kind, ErrorKind::TypeMismatch);
    let err = fails("let m = Map of String, Int {}\noutln(m[1])");
    assert_eq!(err.kind, ErrorKind::TypeMismatch);
    let err = fails("let m: Map of String, Int = Map of String, Float {}");
    assert_eq!(err.kind, ErrorKind::TypeMismatch);
    // Inferred mappings keep what was inferred.
    let err = fails("let scores = { \"Jeck\": 95 }\nscores[\"Alex\"] = \"high\"");
    assert_eq!(err.kind, ErrorKind::TypeMismatch);
    let err = fails("let n: Int = { \"a\": 1 }");
    assert_eq!(err.kind, ErrorKind::TypeMismatch);
}

#[test]
fn unsupported_key_types_are_rejected() {
    for source in [
        "let m: Map of Int[], Int = {}",
        "let m = { [1]: 2 }",
        "let m = { null: 2 }",
        "let m = Map of String, Int {}\nm[[1]] = 1",
        "fn f(m: Map of Map of String, Int, Int) {}",
    ] {
        assert_eq!(fails(source).kind, ErrorKind::InvalidMapping, "{source}");
    }
}

#[test]
fn inference_rules() {
    // Heterogeneous values widen to Any; the mapping stays usable.
    let source = "let data = { \"name\": \"Jeck\", \"age\": 14, \"active\": true }\ndata[\"age\"] = 15\ndata[\"email\"] = \"user@example.com\"\noutln(data)\noutln(typeof(data))";
    assert_eq!(
        ok(source),
        "{\"name\": \"Jeck\", \"age\": 15, \"active\": true, \"email\": \"user@example.com\"}\nMap\n"
    );
    // Incompatible keys, an empty mapping without a type and duplicate constant keys.
    assert_eq!(fails("let m = { 1: \"a\", \"b\": \"c\" }").kind, ErrorKind::TypeMismatch);
    assert_eq!(fails("let m = { 1: \"a\", 2.5: \"c\" }").kind, ErrorKind::TypeMismatch);
    let empty = fails("let m = {}");
    assert_eq!(empty.kind, ErrorKind::InvalidMapping);
    assert!(empty.message.contains("empty mapping"), "{empty}");
    let duplicate = fails("let m = { a: 1, \"a\": 2 }");
    assert_eq!(duplicate.kind, ErrorKind::InvalidMapping);
    assert!(duplicate.message.contains("duplicate key"), "{duplicate}");
    assert_eq!(fails("let m = Map of Any, String { 1: \"a\", 1.0: \"b\" }").kind, ErrorKind::InvalidMapping);
    // null values make the value type nullable.
    assert_eq!(ok("let m = { a: 1, b: null }\noutln(m[\"b\"])\nm[\"b\"] = 5\noutln(m[\"b\"])"), "null\n5\n");
}

#[test]
fn explicit_annotations_are_authoritative() {
    // `Map of String, Any` accepts every value, even where a literal would infer Int.
    assert_eq!(
        ok("let m: Map of String, Any = { \"a\": 1 }\nm[\"b\"] = \"text\"\noutln(m[\"a\"], m[\"b\"])"),
        "1 text\n"
    );
}

#[test]
fn types_are_enforced_through_every_alias() {
    let source = "let m = Map of String, Int {}\nlet wide: Map of String, Any = m\nwide[\"a\"] = \"text\"";
    let err = fails(source);
    assert_eq!(err.kind, ErrorKind::TypeMismatch);
    assert!(err.message.contains("Map of String, Int"), "{err}");
    // A wider view is usable for reading and for matching values.
    assert_eq!(ok("let m = Map of String, Int { \"a\": 1 }\nlet wide: Map of String, Any = m\nwide[\"b\"] = 2\noutln(m[\"b\"])"), "2\n");
    // A narrower declaration of a wider map is checked at run time.
    let err = fails("let wide: Map of String, Any = { \"a\": \"x\" }\nlet narrow: Map of String, Int = wide");
    assert_eq!(err.kind, ErrorKind::TypeMismatch);
}

// ------------------------------------------------------------------ access and mutation

#[test]
fn missing_keys_are_runtime_errors() {
    let err = fails("let m = { a: 1 }\noutln(m[\"b\"])");
    assert_eq!(err.kind, ErrorKind::MissingKey);
    assert!(err.message.contains("\"b\""), "{err}");
    assert_eq!(err.line, Some(2));
    // The error can be recovered like any other.
    let source = "let m = { a: 1 }\ncontain {\n    outln(m[\"zzz\"])\n}\nrecover e {\n    outln(\"missing\")\n}";
    assert_eq!(ok(source), "missing\n");
}

#[test]
fn assignment_inserts_updates_and_aliases_share() {
    let source = "let user = { name: \"Jeck\", age: 14 }\nlet alias = user\nuser[\"age\"] = 15\nuser[\"email\"] = \"user@example.com\"\noutln(alias[\"age\"])\noutln(alias[\"email\"])\noutln(alias.length)";
    assert_eq!(ok(source), "15\nuser@example.com\n3\n");
    assert_eq!(ok("let m = { a: 1 }\nm[\"a\"] += 4\noutln(m[\"a\"])"), "5\n");
}

#[test]
fn built_in_operations() {
    let source = "let user = { name: \"Jeck\", age: 14 }\noutln(user.contains(\"name\"))\noutln(user.contains(\"zzz\"))\noutln(user.remove(\"age\"))\noutln(user.remove(\"age\"))\noutln(user.length)\nuser[\"x\"] = 1\noutln(user.keys())\noutln(user.values())\nuser.clear()\noutln(user.length)\noutln(len(user))";
    assert_eq!(ok(source), "true\nfalse\ntrue\nfalse\n1\n[\"name\", \"x\"]\n[\"Jeck\", 1]\n0\n0\n");
    // Typed mappings return typed arrays.
    assert_eq!(
        ok("let m = { \"a\": 1, \"b\": 2 }\nlet ks: String[] = m.keys()\nlet vs: Int[] = m.values()\noutln(ks, vs)"),
        "[\"a\", \"b\"] [1, 2]\n"
    );
}

#[test]
fn invalid_operations_are_diagnosed() {
    let setup = "let m = { a: 1 }\n";
    for (line, kind) in [
        ("m.push(1)", ErrorKind::InvalidMapping),
        ("m.size()", ErrorKind::InvalidOperation),
        ("outln(m.name)", ErrorKind::InvalidMapping),
        ("m.name = 1", ErrorKind::InvalidMapping),
        ("outln(m.contains(1))", ErrorKind::TypeMismatch),
    ] {
        let err = fails(&format!("{setup}{line}"));
        assert_eq!(err.kind, kind, "{line}: {err}");
    }
    // A value that is not a mapping cannot be indexed further, and maps have no operators.
    fails(&format!("{setup}outln(m[\"a\"][\"b\"])"));
    fails(&format!("{setup}outln(m + m)"));
}

#[test]
fn array_and_string_indexing_are_unchanged() {
    assert_eq!(ok("let a = [10, 20]\na[1] = 5\noutln(a[0], a[1], \"abc\"[1])"), "10 5 b\n");
    assert_eq!(ok("let a = [1, 2, 3]\noutln(a.remove(1), a)"), "2 [1, 3]\n");
    assert_eq!(fails("let a = [1]\noutln(a[\"x\"])").kind, ErrorKind::InvalidIndex);
    assert_eq!(fails("let a = [1]\noutln(a[5])").kind, ErrorKind::IndexOutOfBounds);
}

#[test]
fn dynamic_values_may_be_maps_or_arrays() {
    let source = "fn pick(x, k) {\n    return x[k]\n}\noutln(pick({ a: 1 }, \"a\"))\noutln(pick([5, 6], 1))\nfn take_out(x, k) {\n    return x.remove(k)\n}\nlet m = { a: 1 }\noutln(take_out(m, \"a\"), m.length)";
    assert_eq!(ok(source), "1\n6\ntrue 0\n");
}

// ------------------------------------------------------------------ order, identity, equality

#[test]
fn insertion_order_survives_removal_and_reinsertion() {
    let source = "let m = Map of String, Int {}\nm[\"a\"] = 1\nm[\"b\"] = 2\nm[\"c\"] = 3\nm.remove(\"b\")\nm[\"b\"] = 4\nm[\"a\"] = 10\noutln(m.keys())\noutln(m.values())";
    assert_eq!(ok(source), "[\"a\", \"c\", \"b\"]\n[10, 3, 4]\n");
}

#[test]
fn many_keys_stay_consistent() {
    let source = "let m = Map of Int, Int {}\nlet i = 0\nwhile i < 2000 {\n    m[i] = i * 2\n    i = i + 1\n}\ni = 0\nwhile i < 2000 {\n    if i % 2 == 1 || i % 4 == 0 {\n        m.remove(i)\n    }\n    i = i + 1\n}\noutln(m.length, m[1002], m.contains(1000), m.contains(1002))\nlet ks = m.keys()\noutln(ks[0], ks[1], ks[499])";
    assert_eq!(ok(source), "500 2004 false true\n2 6 1998\n");
}

#[test]
fn keys_follow_the_language_equality() {
    // 1 and 1.0 are equal in Argon, so they are the same key (the first spelling is kept).
    let source = "let m = Map of Any, String {}\nm[1] = \"int\"\nm[1.0] = \"float\"\nm[\"1\"] = \"text\"\noutln(m.length, m[1], m[1.0], m[\"1\"])\noutln(m.keys())";
    assert_eq!(ok(source), "2 float float text\n[1, \"1\"]\n");
    assert_eq!(ok("let m = Map of Any, Int { 0: 1 }\noutln(m[0.0], m.contains(0.0))"), "1 true\n");
    // Later entries of non-constant duplicate keys overwrite earlier ones.
    assert_eq!(ok("let k = \"x\"\nlet m = { (k): 1, \"y\": 2, (k): 3 }\noutln(m[\"x\"], m.length)"), "3 2\n");
}

#[test]
fn key_identity_rules() {
    assert_eq!(MapKey::from_float(1.0), Some(MapKey::Int(1)));
    assert_eq!(MapKey::from_float(-0.0), Some(MapKey::Int(0)));
    assert_ne!(MapKey::from_float(1.5), MapKey::from_float(2.5));
    assert_eq!(MapKey::from_float(f64::NAN), None);
    assert_eq!(MapKey::from_float(1e300), MapKey::from_float(1e300));
    assert!(matches!(MapKey::from_float(f64::INFINITY), Some(MapKey::Float(_))));
}

#[test]
fn typed_keys_are_exact() {
    assert_eq!(fails("let m = Map of Float, Int {}\nm[1] = 1").kind, ErrorKind::TypeMismatch);
    assert_eq!(fails("let m = Map of Int, Int {}\nm[1.0] = 1").kind, ErrorKind::TypeMismatch);
}

#[test]
fn maps_compare_by_content_and_print_nested() {
    assert_eq!(ok("outln({ a: 1, b: { c: [1, 2] } })"), "{\"a\": 1, \"b\": {\"c\": [1, 2]}}\n");
    assert_eq!(ok("let a = { x: 1 }\nlet b = a\noutln(a == b, a != { x: 2 })"), "true true\n");
    assert_eq!(ok("outln(typeof({ a: 1 }))"), "Map\n");
}

#[test]
fn arrays_inside_mappings_keep_their_element_type() {
    let source = "let m = Map of String, Int[] { \"a\": [1, 2] }\nlet inner = m[\"a\"]\ninner.push(3)\nm[\"b\"] = [4]\noutln(m[\"a\"])\noutln(m[\"b\"])";
    assert_eq!(ok(source), "[1, 2, 3]\n[4]\n");
}

// ------------------------------------------------------------------ iteration

#[test]
fn iteration_preserves_insertion_order() {
    let source = "let scores = { \"Jeck\": 95, \"Alex\": 88, \"John\": 91 }\nfor key, value in scores {\n    outln(key, value)\n}\nfor (k, v in scores) {\n    out(k)\n}\noutln()";
    assert_eq!(ok(source), "Jeck 95\nAlex 88\nJohn 91\nJeckAlexJohn\n");
}

#[test]
fn iteration_control_flow_and_nesting() {
    let source = "let m = { \"a\": 1, \"b\": 2, \"c\": 3 }\nfor k, v in m {\n    if v == 2 {\n        continue\n    }\n    outln(k)\n}\nfor k, v in m {\n    if v == 2 {\n        break\n    }\n    outln(k)\n}\nfor k1, v1 in m {\n    for k2, v2 in m {\n        if v1 + v2 == 4 {\n            outln(k1, k2)\n        }\n    }\n}";
    assert_eq!(ok(source), "a\nc\na\na c\nb b\nc a\n");
}

#[test]
fn values_may_change_during_iteration_but_keys_may_not() {
    assert_eq!(ok("let m = { \"a\": 1, \"b\": 2 }\nfor k, v in m {\n    m[k] = v * 10\n}\noutln(m[\"a\"], m[\"b\"])"), "10 20\n");
    for body in ["m[\"c\"] = 3", "m.remove(k)", "m.clear()"] {
        let source = format!("let m = {{ \"a\": 1, \"b\": 2 }}\nfor k, v in m {{\n    {body}\n}}");
        let err = fails(&source);
        assert_eq!(err.kind, ErrorKind::InvalidMapping, "{body}: {err}");
        assert!(err.message.contains("changed while looping"), "{err}");
        assert_eq!(err.line, Some(2), "{body}");
    }
    // Leaving the loop right after the change is fine.
    assert_eq!(ok("let m = { \"a\": 1, \"b\": 2 }\nfor k, v in m {\n    m.remove(k)\n    break\n}\noutln(m.length)"), "1\n");
}

#[test]
fn map_loops_need_two_variables() {
    let err = fails("let m = { a: 1 }\nfor v in m {\n    outln(v)\n}");
    assert_eq!(err.kind, ErrorKind::InvalidMapping);
    // The same mistake found at run time, where the type is not known statically.
    let err = fails("fn each(x) {\n    for v in x {\n        outln(v)\n    }\n}\neach({ a: 1 })");
    assert_eq!(err.kind, ErrorKind::InvalidMapping);
    assert!(err.message.contains("two variables"), "{err}");
}

#[test]
fn dynamic_loops_handle_maps_arrays_and_strings() {
    let source = "fn show(x) {\n    for k, v in x {\n        outln(k, v)\n    }\n}\nshow({ a: 1 })\nshow([5, 6])\nshow(\"ab\")";
    assert_eq!(ok(source), "a 1\n0 5\n1 6\n0 a\n1 b\n");
    assert_eq!(ok("fn each(x) {\n    for v in x {\n        outln(v)\n    }\n}\neach([7, 8])"), "7\n8\n");
}

#[test]
fn range_and_array_loops_are_unchanged() {
    assert_eq!(ok("for i in 1..3 {\n    out(i)\n}\noutln()\nfor i, x in [\"a\", \"b\"] {\n    outln(i, x)\n}"), "123\n0 a\n1 b\n");
    assert_eq!(fails("let m = { a: 1 }\nfor k, k in m {}").kind, ErrorKind::DuplicateDeclaration);
}

// ------------------------------------------------------------------ generics

const GENERIC_FUNCTIONS: &str = "fn get_value of K, V(data: Map of K, V, key: K) -> V {\n    return data[key]\n}\nfn contains_key of K, V(data: Map of K, V, key: K) -> Bool {\n    return data.contains(key)\n}\n";

#[test]
fn generic_functions_infer_from_mappings() {
    let source = format!(
        "{GENERIC_FUNCTIONS}let scores = {{ \"Jeck\": 95 }}\nlet names = Map of Int, String {{ 1: \"one\" }}\nlet n: Int = get_value(scores, \"Jeck\")\nlet s: String = get_value(names, 1)\noutln(n, s)\noutln(contains_key(scores, \"x\"), contains_key(names, 1))\nlet nested = {{ a: {{ b: 1 }} }}\noutln(get_value(get_value(nested, \"a\"), \"b\"))"
    );
    assert_eq!(ok(&source), "95 one\nfalse true\n1\n");
    // Explicit type arguments work like for every other generic function.
    let explicit = format!("{GENERIC_FUNCTIONS}outln(get_value of String, Int({{ \"a\": 3 }}, \"a\"))");
    assert_eq!(ok(&explicit), "3\n");
}

#[test]
fn generic_functions_check_their_arguments() {
    let wrong_key = format!("{GENERIC_FUNCTIONS}let scores = {{ \"Jeck\": 95 }}\noutln(get_value(scores, 1))");
    assert_eq!(fails(&wrong_key).kind, ErrorKind::InvalidGeneric);
    let not_a_map = format!("{GENERIC_FUNCTIONS}outln(get_value(5, 1))");
    fails(&not_a_map);
    // The type of the result is the substituted value type.
    let result_type = format!("{GENERIC_FUNCTIONS}let scores = {{ \"Jeck\": 95 }}\nlet s: String = get_value(scores, \"Jeck\")");
    assert_eq!(fails(&result_type).kind, ErrorKind::TypeMismatch);
}

#[test]
fn mappings_built_in_generic_functions_learn_their_types_at_the_call() {
    let source = "fn single of K, V(k: K, v: V) -> Map of K, V {\n    let m = Map of K, V {}\n    m[k] = v\n    return m\n}\nlet m = single(\"a\", 1)\nm[\"b\"] = 2\noutln(m.keys())\nlet wide: Map of String, Any = m\nwide[\"c\"] = \"text\"";
    // Once returned to a typed caller the mapping enforces `Map of String, Int`.
    let err = fails(source);
    assert_eq!(err.kind, ErrorKind::TypeMismatch);
    let fine = source.replace("wide[\"c\"] = \"text\"", "wide[\"c\"] = 3\noutln(m.length)");
    assert_eq!(ok(&fine), "[\"a\", \"b\"]\n3\n");
}

// ------------------------------------------------------------------ integration

#[test]
fn mappings_as_arguments_and_results() {
    let source = "fn bump(m: Map of String, Int, key: String) {\n    m[key] = m[key] + 1\n}\nfn make() -> Map of String, Int {\n    return { \"a\": 1 }\n}\nlet m = make()\nbump(m, \"a\")\nbump(m, \"a\")\noutln(m[\"a\"])";
    assert_eq!(ok(source), "3\n");
    // Parameters are checked on entry even when the argument's type was not known.
    let source = "fn bump(m: Map of String, Int) {\n    m[\"a\"] = 1\n}\nlet wide: Map of String, Any = { \"a\": \"x\" }\nbump(wide)";
    let err = fails(source);
    assert_eq!(err.kind, ErrorKind::TypeMismatch);
    // Return values too.
    let source = "fn f(wide: Map of String, Any) -> Map of String, Int {\n    return wide\n}\nf({ \"a\": \"x\" })";
    assert_eq!(fails(source).kind, ErrorKind::TypeMismatch);
    assert_eq!(fails("fn f() -> Map of String, Int {\n    return { \"a\": \"x\" }\n}").kind, ErrorKind::TypeMismatch);
    assert_eq!(fails("fn f() -> Map of String, Int {\n    return null\n}").kind, ErrorKind::TypeMismatch);
}

#[test]
fn mappings_inside_structs_and_arrays() {
    let source = "struct Team {\n    name: String,\n    scores: Map of String, Int\n}\nlet t = Team(\"Red\", { \"a\": 1 })\nt.scores[\"b\"] = 2\noutln(t.name, t.scores.length, t.scores[\"b\"])\nlet teams = [t, Team(\"Blue\", Map of String, Int {})]\noutln(teams[1].scores.length)";
    assert_eq!(ok(source), "Red 2 2\n0\n");
    let wrong = "struct Team { scores: Map of String, Int }\nlet t = Team({ \"a\": \"x\" })";
    assert_eq!(fails(wrong).kind, ErrorKind::TypeMismatch);
    let reference = "let a = { x: 1 }\nlet items = [a, a]\nitems[0][\"x\"] = 9\noutln(items[1][\"x\"], a[\"x\"])";
    assert_eq!(ok(reference), "9 9\n");
}

#[test]
fn nested_values_are_released_without_overflowing_the_stack() {
    let source = "let m = { a: 1 }\nlet i = 0\nwhile i < 50000 {\n    m = { a: m }\n    i = i + 1\n}\noutln(\"done\")";
    assert_eq!(ok(source), "done\n");
}

static COUNTER: AtomicUsize = AtomicUsize::new(0);

fn project(files: &[(&str, &str)]) -> PathBuf {
    let id = COUNTER.fetch_add(1, Ordering::SeqCst);
    let root = std::env::temp_dir().join(format!("argon-maps-{}-{id}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    for (name, text) in files {
        std::fs::write(root.join(name), text).unwrap();
    }
    root
}

#[test]
fn mappings_cross_module_boundaries() {
    let root = project(&[
        (
            "data.arg",
            "export let scores = {\n    \"Jeck\": 95,\n    \"Alex\": 88\n}\nexport fn total(m: Map of String, Int) -> Int {\n    let sum = 0\n    for k, v in m {\n        sum = sum + v\n    }\n    return sum\n}\nexport fn fresh() -> Map of String, Int {\n    return Map of String, Int { \"z\": 1 }\n}\n",
        ),
        (
            "main.arg",
            "from data import scores, total, fresh\noutln(scores[\"Jeck\"])\noutln(scores.length, scores.contains(\"Alex\"))\noutln(total(scores))\nlet m = fresh()\nm[\"y\"] = 2\noutln(total(m))\n",
        ),
        (
            "ns.arg",
            "import data\noutln(data.scores[\"Alex\"])\noutln(data.total(data.fresh()))\n",
        ),
    ]);
    for (file, expected) in [("main.arg", "95\n2 true\n183\n3\n"), ("ns.arg", "88\n1\n")] {
        let path = root.join(file);
        let vm = argon::run_file(&path);
        let interpreted = argon::interpret_file(&path);
        assert_eq!(vm, interpreted, "{file}: backends differ");
        assert_eq!(vm.unwrap(), expected, "{file}");
    }
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_module_cannot_declare_map() {
    let root = project(&[
        ("shapes.arg", "export struct Map { x: Int }\n"),
        ("main.arg", "from shapes import Map\n"),
    ]);
    let err = argon::run_file(&root.join("main.arg")).expect_err("must fail");
    assert!(err.message.contains("built-in type"), "{err}");
    let _ = std::fs::remove_dir_all(&root);
}

// ------------------------------------------------------------------ bytecode

const BYTECODE_PROGRAM: &str = "fn total(m: Map of String, Int) -> Int {\n    let sum = 0\n    for k, v in m {\n        sum = sum + v\n    }\n    return sum\n}\nlet scores = { \"Jeck\": 95, \"Alex\": 88 }\nlet nested = Map of String, Map of String, Int { \"a\": { \"x\": 1 } }\nlet loose: Map of Any, Float = Map of Any, Float {}\nscores[\"John\"] = 91\noutln(total(scores), nested[\"a\"][\"x\"], loose.length)\n";

#[test]
fn mapping_bytecode_round_trips() {
    let chunk = compile_source(BYTECODE_PROGRAM).expect("compile");
    assert!(chunk.code.iter().any(|i| matches!(i, Instruction::NewMap(_))));
    assert!(chunk.functions.iter().any(|f| f.code.iter().any(|i| matches!(i, Instruction::AssertMap(_)))));
    assert!(chunk.functions.iter().any(|f| f.code.iter().any(|i| matches!(i, Instruction::IterInit(_)))));
    assert!(chunk.functions.iter().any(|f| f.code.iter().any(|i| matches!(i, Instruction::IterEntry(_)))));
    let shown: Vec<String> = chunk.map_types.iter().map(|t| t.to_string()).collect();
    assert!(shown.contains(&"Map of String, Int".to_string()), "{shown:?}");
    assert!(shown.contains(&"Map of String, Map of String, Int".to_string()), "{shown:?}");
    assert!(shown.contains(&"Map of Any, Float".to_string()), "{shown:?}");

    let decoded = Chunk::from_bytes(&chunk.to_bytes()).expect("decode");
    assert_eq!(decoded, chunk);
    let disassembly = decoded.disassemble();
    assert!(disassembly.contains("NEW_MAP") && disassembly.contains("ITER_INIT"), "{disassembly}");

    let (mut original, mut restored) = (Vec::new(), Vec::new());
    run_chunk(&chunk, &mut original).unwrap();
    run_chunk(&decoded, &mut restored).unwrap();
    assert_eq!(original, restored);
    assert_eq!(String::from_utf8(restored).unwrap(), "274 1 0\n");
    assert_eq!(ok(BYTECODE_PROGRAM), "274 1 0\n");
}

#[test]
fn corrupt_mapping_bytecode_is_rejected() {
    let chunk = compile_source("let m = { a: 1 }").expect("compile");
    let mut bad = chunk.clone();
    for instruction in bad.code.iter_mut() {
        if matches!(instruction, Instruction::NewMap(_)) {
            *instruction = Instruction::NewMap(99);
        }
    }
    let err = run_chunk(&bad, &mut Vec::new()).unwrap_err();
    assert_eq!(err.kind, ErrorKind::InvalidBytecode);

    let mut slots = chunk.clone();
    slots.code.insert(0, Instruction::IterTest(500));
    slots.positions.insert(0, argon::errors::Position::UNKNOWN);
    assert_eq!(slots.validate().unwrap_err().kind, ErrorKind::InvalidBytecode);

    // A truncated map-type section and an unknown type kind are both rejected.
    let bytes = chunk.to_bytes();
    assert_eq!(Chunk::from_bytes(&bytes[..bytes.len() - 1]).unwrap_err().kind, ErrorKind::InvalidBytecode);
    let mut unknown = bytes.clone();
    // The section ends with: map kind (1), key kind (0) + tag, value kind (0) + tag.
    unknown[bytes.len() - 11] = 9;
    assert_eq!(Chunk::from_bytes(&unknown).unwrap_err().kind, ErrorKind::InvalidBytecode);
}

#[test]
fn the_maps_example_runs_on_both_backends() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/maps.arg");
    let vm = argon::run_file(&path);
    let interpreted = argon::interpret_file(&path);
    assert_eq!(vm, interpreted);
    assert_eq!(
        vm.unwrap(),
        "95 4\ntrue false\nJeck 95\nAlex 88\nJohn 91\nZed 70\n{\"name\": \"Jeck\", \"stats\": {\"health\": 90, \"mana\": 50}}\n88\n[\"Jeck\", \"Alex\", \"John\", \"Zed\"]\n[95, 88, 91, 70]\n"
    );
}
