//! Import/export module system: every test writes real module files into a scratch project
//! and checks what the program prints (on both backends) or the exact diagnostic.

use argon::modules::ModuleSystem;
use argon::{ArgonError, ErrorKind};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

static COUNTER: AtomicUsize = AtomicUsize::new(0);

struct Project {
    root: PathBuf,
}

impl Project {
    fn new(files: &[(&str, &str)]) -> Project {
        let id = COUNTER.fetch_add(1, Ordering::SeqCst);
        let root = std::env::temp_dir().join(format!("argon-modules-{}-{id}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let project = Project { root };
        for (name, text) in files {
            project.write(name, text);
        }
        project
    }

    fn write(&self, name: &str, text: &str) {
        let path = self.root.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    fn path(&self, name: &str) -> PathBuf {
        self.root.join(name)
    }

    /// Runs `main.arg` on the VM and on the interpreter; both must agree.
    fn run(&self) -> String {
        let vm = argon::run_file(&self.path("main.arg"));
        let interpreted = argon::interpret_file(&self.path("main.arg"));
        assert_eq!(vm, interpreted, "VM and interpreter disagree");
        vm.unwrap_or_else(|e| panic!("program failed: {e}"))
    }

    fn fail(&self) -> ArgonError {
        let vm = argon::run_file(&self.path("main.arg")).expect_err("expected a compile error");
        let interpreted =
            argon::interpret_file(&self.path("main.arg")).expect_err("expected a compile error");
        assert_eq!(vm, interpreted, "VM and interpreter report different errors");
        vm
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

const MATH: &str = "export fn add(a: Int, b: Int) -> Int {\n    return a + b\n}\nexport fn subtract(a: Int, b: Int) -> Int {\n    return a - b\n}\nfn internal_calculation() {\n    outln(\"Private function\")\n}\n";

// ------------------------------------------------------------------ exports

#[test]
fn inline_function_export() {
    let p = Project::new(&[
        ("calc.arg", MATH),
        ("main.arg", "from calc import add\noutln(add(10, 20))\n"),
    ]);
    assert_eq!(p.run(), "30\n");
}

#[test]
fn inline_struct_and_enum_export() {
    let p = Project::new(&[
        (
            "shapes.arg",
            "export struct Player { name: String }\nexport enum Result { Success Failure }\n",
        ),
        (
            "main.arg",
            "from shapes import Player, Result\nlet p = Player(\"Ann\")\noutln(p.name, p)\noutln(Result.Success)\n",
        ),
    ]);
    assert_eq!(p.run(), "Ann Player(name: \"Ann\")\nResult.Success\n");
}

#[test]
fn inline_variable_export() {
    let p = Project::new(&[
        ("config.arg", "export let limit = 42\n"),
        ("main.arg", "import config\nfrom config import limit\noutln(config.limit, limit + 1)\n"),
    ]);
    assert_eq!(p.run(), "42 43\n");
}

#[test]
fn standalone_and_multiple_exports() {
    let p = Project::new(&[
        (
            "ops.arg",
            "fn add(a: Int, b: Int) -> Int { return a + b }\nfn subtract(a: Int, b: Int) -> Int { return a - b }\nfn multiply(a: Int, b: Int) -> Int { return a * b }\nexport add, subtract, multiply\n",
        ),
        (
            "main.arg",
            "from ops import add, subtract, multiply\noutln(add(2, 3), subtract(9, 4), multiply(3, 4))\n",
        ),
    ]);
    assert_eq!(p.run(), "5 5 12\n");
}

#[test]
fn standalone_export_may_precede_the_declaration() {
    let p = Project::new(&[
        ("m.arg", "export late\nfn late() { outln(\"late\") }\n"),
        ("main.arg", "import m\nm.late()\n"),
    ]);
    assert_eq!(p.run(), "late\n");
}

#[test]
fn both_export_forms_in_one_module_behave_identically() {
    let p = Project::new(&[
        (
            "calc.arg",
            "export fn add(a: Int, b: Int) -> Int { return a + b }\nfn subtract(a: Int, b: Int) -> Int { return a - b }\nexport subtract\n",
        ),
        (
            "main.arg",
            "import calc\nimport calc as m\nfrom calc import add\nfrom calc import add as plus, subtract\noutln(calc.add(10, 20), calc.subtract(20, 5))\noutln(m.add(1, 2), add(3, 4), plus(5, 6), subtract(9, 1))\n",
        ),
    ]);
    assert_eq!(p.run(), "30 15\n3 7 11 8\n");
}

#[test]
fn undefined_export_is_an_error() {
    let p = Project::new(&[
        ("m.arg", "export missing\n"),
        ("main.arg", "import m\n"),
    ]);
    let e = p.fail();
    assert_eq!(e.kind, ErrorKind::UndefinedExport);
    assert!(e.message.contains("'missing'"), "{}", e.message);
    assert_eq!(e.line, Some(1));
    assert!(e.file.is_some(), "the error belongs to the module's file");
}

#[test]
fn duplicate_export_is_an_error() {
    for text in [
        "fn a() {}\nexport a\nexport a\n",
        "export fn a() {}\nexport a\n",
        "fn a() {}\nexport a, a\n",
    ] {
        let p = Project::new(&[("m.arg", text), ("main.arg", "import m\n")]);
        let e = p.fail();
        assert_eq!(e.kind, ErrorKind::DuplicateExport, "{text}");
    }
}

#[test]
fn private_declarations_cannot_be_imported() {
    let p = Project::new(&[
        ("calc.arg", MATH),
        ("main.arg", "from calc import internal_calculation\n"),
    ]);
    let e = p.fail();
    assert_eq!(e.kind, ErrorKind::PrivateImport);
    assert!(e.help.unwrap().contains("export"));
}

#[test]
fn private_declarations_are_unreachable_through_a_namespace() {
    let p = Project::new(&[
        ("calc.arg", MATH),
        ("main.arg", "import calc\ncalc.internal_calculation()\n"),
    ]);
    assert_eq!(p.fail().kind, ErrorKind::PrivateImport);
}

#[test]
fn private_names_of_different_modules_do_not_collide() {
    let p = Project::new(&[
        ("a.arg", "fn helper() -> Int { return 1 }\nexport fn a() -> Int { return helper() }\n"),
        ("b.arg", "fn helper() -> Int { return 2 }\nexport fn b() -> Int { return helper() }\n"),
        ("main.arg", "fn helper() -> Int { return 3 }\nfrom a import a\nfrom b import b\noutln(a(), b(), helper())\n"),
    ]);
    assert_eq!(p.run(), "1 2 3\n");
}

#[test]
fn export_is_a_contextual_identifier() {
    let p = Project::new(&[(
        "main.arg",
        "let export = \"Hello, World!\"\noutln(export)\nexport = export + \"!\"\noutln(export)\nfn from(import) { return import + 1 }\noutln(from(1))\n",
    )]);
    assert_eq!(p.run(), "Hello, World!\nHello, World!!\n2\n");
}

#[test]
fn export_function_named_export_still_calls() {
    let p = Project::new(&[(
        "main.arg",
        "fn export(x) { return x * 2 }\noutln(export(4))\nlet as = 1\nlet import = as + 1\noutln(import)\n",
    )]);
    assert_eq!(p.run(), "8\n2\n");
}

#[test]
fn export_placement_is_validated() {
    for (text, kind) in [
        ("fn f() {\n    export f\n}\n", ErrorKind::InvalidExport),
        ("if true {\n    export fn g() {}\n}\n", ErrorKind::InvalidExport),
        ("while false {\n    export x\n}\n", ErrorKind::InvalidExport),
        ("export outln(1)\n", ErrorKind::InvalidExport),
        ("fn f() {\n    import calc\n}\n", ErrorKind::InvalidImport),
    ] {
        let p = Project::new(&[("main.arg", text)]);
        let e = p.fail();
        assert_eq!(e.kind, kind, "{text}: {}", e.message);
        assert!(e.line.is_some(), "{text}");
    }
}

#[test]
fn export_names_must_be_comma_separated() {
    let p = Project::new(&[("main.arg", "fn a() {}\nfn b() {}\nexport a b\n")]);
    assert_eq!(p.fail().kind, ErrorKind::InvalidExport);
}

// ------------------------------------------------------------------ imports

#[test]
fn module_import_does_not_expose_bare_names() {
    let p = Project::new(&[
        ("calc.arg", MATH),
        ("main.arg", "import calc\noutln(calc.add(10, 20))\noutln(add(1, 2))\n"),
    ]);
    let e = p.fail();
    assert_eq!(e.kind, ErrorKind::UndefinedFunction);
    assert_eq!(e.line, Some(3));
    assert_eq!(e.help.as_deref(), Some("import 'add' from module 'calc'"));
}

#[test]
fn selective_import_exposes_only_what_was_imported() {
    let p = Project::new(&[
        ("calc.arg", MATH),
        (
            "main.arg",
            "from calc import add\noutln(add(10, 20))\noutln(subtract(20, 5))\n",
        ),
    ]);
    let e = p.fail();
    assert_eq!(e.line, Some(3));
    assert_eq!(e.column, Some(7));
    assert_eq!(e.help.as_deref(), Some("import 'subtract' from module 'calc'"));
}

#[test]
fn multiple_selective_imports() {
    let p = Project::new(&[
        ("calc.arg", MATH),
        ("main.arg", "from calc import add, subtract\noutln(add(10, 20))\noutln(subtract(20, 5))\n"),
    ]);
    assert_eq!(p.run(), "30\n15\n");
}

#[test]
fn declaration_alias_hides_the_original_name() {
    let p = Project::new(&[
        ("calc.arg", MATH),
        ("main.arg", "from calc import add as sum\noutln(sum(10, 20))\n"),
    ]);
    assert_eq!(p.run(), "30\n");
    let p = Project::new(&[
        ("calc.arg", MATH),
        ("main.arg", "from calc import add as sum\noutln(add(10, 20))\n"),
    ]);
    assert_eq!(p.fail().kind, ErrorKind::UndefinedFunction);
}

#[test]
fn module_alias_replaces_the_module_name() {
    let p = Project::new(&[
        ("networking.arg", "export fn connect() { outln(\"connect\") }\nexport fn disconnect() { outln(\"disconnect\") }\n"),
        ("main.arg", "import networking as net\nnet.connect()\nnet.disconnect()\n"),
    ]);
    assert_eq!(p.run(), "connect\ndisconnect\n");
    let p = Project::new(&[
        ("networking.arg", "export fn connect() {}\n"),
        ("main.arg", "import networking as net\nnetworking.connect()\n"),
    ]);
    let e = p.fail();
    assert_eq!(e.help.as_deref(), Some("import module 'networking' with 'import networking'"));
}

#[test]
fn wildcard_import_brings_in_exports_only() {
    let p = Project::new(&[
        ("calc.arg", MATH),
        ("main.arg", "from calc import *\noutln(add(10, 5))\noutln(subtract(10, 5))\n"),
    ]);
    assert_eq!(p.run(), "15\n5\n");
    let p = Project::new(&[
        ("calc.arg", MATH),
        ("main.arg", "from calc import *\ninternal_calculation()\n"),
    ]);
    assert_eq!(p.fail().kind, ErrorKind::UndefinedFunction);
}

#[test]
fn wildcard_conflicts_are_reported() {
    // With a declaration of the importing module.
    let p = Project::new(&[
        ("calc.arg", MATH),
        ("main.arg", "from calc import *\nfn add() {}\n"),
    ]);
    assert_eq!(p.fail().kind, ErrorKind::AmbiguousImport);
    // With an explicit import of another module's declaration.
    let p = Project::new(&[
        ("calc.arg", MATH),
        ("other.arg", "export fn add() {}\n"),
        ("main.arg", "from other import add\nfrom calc import *\n"),
    ]);
    assert_eq!(p.fail().kind, ErrorKind::AmbiguousImport);
    // Two wildcards: ambiguous only when the name is used.
    let p = Project::new(&[
        ("calc.arg", MATH),
        ("other.arg", "export fn add() {}\n"),
        ("main.arg", "from calc import *\nfrom other import *\nlet x = 1\n"),
    ]);
    assert_eq!(p.run(), "");
    let p = Project::new(&[
        ("calc.arg", MATH),
        ("other.arg", "export fn add() {}\n"),
        ("main.arg", "from calc import *\nfrom other import *\nadd(1, 2)\n"),
    ]);
    let e = p.fail();
    assert_eq!(e.kind, ErrorKind::AmbiguousImport);
    assert!(e.message.contains("'add'"));
}

#[test]
fn wildcard_does_not_expose_unrelated_modules() {
    let p = Project::new(&[
        ("calc.arg", MATH),
        ("other.arg", "export fn other_fn() {}\n"),
        ("main.arg", "from calc import *\nother_fn()\n"),
    ]);
    assert_eq!(p.fail().kind, ErrorKind::UndefinedFunction);
}

#[test]
fn missing_module_and_declaration() {
    let p = Project::new(&[("main.arg", "import nowhere\n")]);
    let e = p.fail();
    assert_eq!(e.kind, ErrorKind::ModuleNotFound);
    assert!(e.message.contains("'nowhere'"));
    assert_eq!((e.line, e.column), (Some(1), Some(1)));

    let p = Project::new(&[("calc.arg", MATH), ("main.arg", "from calc import nothing\n")]);
    let e = p.fail();
    assert_eq!(e.kind, ErrorKind::MissingExport);
    assert!(e.help.unwrap().contains("'add'"));
}

#[test]
fn duplicate_aliases_and_names() {
    let p = Project::new(&[
        ("a.arg", "export fn f() {}\n"),
        ("b.arg", "export fn f() {}\n"),
        ("main.arg", "from a import f\nfrom b import f\n"),
    ]);
    assert_eq!(p.fail().kind, ErrorKind::DuplicateImport);
    let p = Project::new(&[
        ("a.arg", "export fn f() {}\n"),
        ("b.arg", "export fn g() {}\n"),
        ("main.arg", "import a as x\nimport b as x\n"),
    ]);
    assert_eq!(p.fail().kind, ErrorKind::DuplicateImport);
    let p = Project::new(&[
        ("a.arg", "export fn f() {}\n"),
        ("main.arg", "from a import f\nfn f() {}\n"),
    ]);
    assert_eq!(p.fail().kind, ErrorKind::DuplicateImport);
}

#[test]
fn importing_the_same_thing_twice_is_fine() {
    let p = Project::new(&[
        ("calc.arg", MATH),
        ("main.arg", "import calc\nimport calc\nfrom calc import add\nfrom calc import add\noutln(add(1, 1), calc.add(2, 2))\n"),
    ]);
    assert_eq!(p.run(), "2 4\n");
}

#[test]
fn invalid_import_syntax() {
    for text in [
        "import\n",
        "from calc\n",
        "from calc import\n",
        "import calc, other\n",
        "from calc import 5\n",
        "import a.\n",
    ] {
        let p = Project::new(&[("calc.arg", MATH), ("main.arg", text)]);
        let e = p.fail();
        assert!(
            matches!(e.kind, ErrorKind::InvalidImport | ErrorKind::UnexpectedSyntax),
            "{text:?}: {:?} {}",
            e.kind,
            e.message
        );
    }
}

#[test]
fn nested_module_paths_and_automatic_extension() {
    let p = Project::new(&[
        ("collections/arrays.arg", "export fn push(x: Int) { outln(\"push\", x) }\nexport fn pop() { outln(\"pop\") }\n"),
        ("collections/maps.arg", "import arrays\nexport fn put() { arrays.push(7) }\n"),
        ("database/connection.arg", "export fn open() { outln(\"open\") }\n"),
        ("main.arg", "import collections.arrays\nimport collections.maps\nimport database.connection as db\nfrom collections.arrays import push, pop\npush(1)\npop()\narrays.pop()\nmaps.put()\ndb.open()\n"),
    ]);
    assert_eq!(p.run(), "push 1\npop\npop\npush 7\nopen\n");
}

#[test]
fn nested_module_falls_back_to_the_project_root() {
    let p = Project::new(&[
        ("util.arg", "export fn root_util() { outln(\"root util\") }\n"),
        ("pkg/inner.arg", "import util\nexport fn go() { util.root_util() }\n"),
        ("main.arg", "import pkg.inner\ninner.go()\n"),
    ]);
    assert_eq!(p.run(), "root util\n");
}

#[test]
fn invalid_module_paths_are_rejected() {
    let p = Project::new(&[("main.arg", "import a.1b\n")]);
    // `1b` is not an identifier, so this is a syntax-level import error.
    assert!(matches!(p.fail().kind, ErrorKind::InvalidImport | ErrorKind::InvalidToken));
}

#[test]
fn ambiguous_module_resolution() {
    let p = Project::new(&[
        ("main.arg", "import sub.thing\n"),
        ("sub/thing.arg", "import shared\n"),
        ("sub/shared.arg", "export fn f() {}\n"),
        ("shared.arg", "export fn f() {}\n"),
    ]);
    let e = p.fail();
    assert_eq!(e.kind, ErrorKind::AmbiguousModule);
    assert!(e.message.contains("shared"));
}

#[test]
fn search_paths_are_used_and_confined() {
    let lib = Project::new(&[("libmod.arg", "export fn lib() { outln(\"from lib\") }\n")]);
    let p = Project::new(&[("main.arg", "import libmod\nlibmod.lib()\n")]);
    let source = std::fs::read_to_string(p.path("main.arg")).unwrap();
    let program = argon::parse_source(&source).unwrap();
    let mut system = ModuleSystem::with_search_paths([&lib.root]);
    let linked = system.link(program, Some(&p.path("main.arg"))).unwrap();
    let chunk = argon::compiler::compile(&linked.program).unwrap();
    let mut out = Vec::new();
    argon::run_chunk(&chunk, &mut out).unwrap();
    assert_eq!(String::from_utf8(out).unwrap(), "from lib\n");
    // Without the search path the module is not found.
    assert_eq!(p.fail().kind, ErrorKind::ModuleNotFound);
}

#[cfg(unix)]
#[test]
fn symlinks_cannot_escape_the_roots() {
    let outside = Project::new(&[("secret.arg", "export fn s() {}\n")]);
    let p = Project::new(&[("main.arg", "import secret\n")]);
    std::os::unix::fs::symlink(outside.path("secret.arg"), p.path("secret.arg")).unwrap();
    assert_eq!(p.fail().kind, ErrorKind::InvalidModulePath);
}

// ------------------------------------------------------------------ generics

const COLLECTIONS: &str = "export struct Container of T {\n    value: T\n}\nexport fn identity of T(value: T) -> T {\n    return value\n}\nexport enum Option of T {\n    Some(T)\n    None\n}\nfn hidden of T(x: T) -> T { return x }\n";

#[test]
fn generic_function_and_struct_imports() {
    let p = Project::new(&[
        ("collections.arg", COLLECTIONS),
        (
            "main.arg",
            "from collections import Container, identity\nlet number = identity(100)\nlet container = Container of Int(100)\noutln(number + 1, container.value + 1)\nlet s: Container of String = Container of String(\"x\")\noutln(s.value, identity of Float(1.5))\n",
        ),
    ]);
    assert_eq!(p.run(), "101 101\nx 1.5\n");
}

#[test]
fn generic_type_checking_survives_the_module_boundary() {
    let p = Project::new(&[
        ("collections.arg", COLLECTIONS),
        (
            "main.arg",
            "from collections import Container\nlet c: Container of Int = Container of String(\"no\")\n",
        ),
    ]);
    let e = p.fail();
    assert_eq!(e.kind, ErrorKind::TypeMismatch);
    assert!(e.message.contains("Container of Int") || e.message.contains("Container of String"), "{}", e.message);
    let p = Project::new(&[
        ("collections.arg", COLLECTIONS),
        ("main.arg", "from collections import identity\nidentity of Int(\"text\")\n"),
    ]);
    assert_eq!(p.fail().kind, ErrorKind::TypeMismatch);
}

#[test]
fn generic_enum_import_with_alias_and_switch() {
    let p = Project::new(&[
        ("collections.arg", COLLECTIONS),
        (
            "main.arg",
            "from collections import Option as Maybe\nlet a = Maybe of Int.Some(5)\nlet b = Maybe of Int.None\nfor (v in [a, b]) {\n    switch v {\n        case Maybe.Some(x) => outln(\"some\", x)\n        case Maybe.None => outln(\"none\")\n    }\n}\n",
        ),
    ]);
    assert_eq!(p.run(), "some 5\nnone\n");
}

#[test]
fn generics_through_wildcard_and_namespace() {
    let p = Project::new(&[
        ("collections.arg", COLLECTIONS),
        (
            "main.arg",
            "from collections import *\nimport collections as c\nlet a = Container of Int(1)\nlet b = c.Container of Int(2)\nlet o = c.Option of Int.Some(3)\nlet t: c.Container of Int = b\noutln(a.value, b.value, t.value, identity(9), c.identity(8))\nswitch o {\n    case c.Option.Some(n) => outln(\"n\", n)\n    default => outln(\"none\")\n}\n",
        ),
    ]);
    assert_eq!(p.run(), "1 2 2 9 8\nn 3\n");
}

#[test]
fn private_generic_declaration_stays_private() {
    let p = Project::new(&[
        ("collections.arg", COLLECTIONS),
        ("main.arg", "from collections import hidden\n"),
    ]);
    assert_eq!(p.fail().kind, ErrorKind::PrivateImport);
}

#[test]
fn unimported_type_gets_an_import_hint() {
    let p = Project::new(&[
        ("collections.arg", COLLECTIONS),
        ("main.arg", "import collections\nlet c: Container of Int = null\n"),
    ]);
    let e = p.fail();
    assert_eq!(e.kind, ErrorKind::UndefinedVariable);
    assert_eq!(e.help.as_deref(), Some("import 'Container' from module 'collections'"));
}

// ------------------------------------------------------------------ initialization and dependencies

#[test]
fn modules_initialize_exactly_once_and_in_dependency_order() {
    let p = Project::new(&[
        ("networking.arg", "outln(\"networking init\")\nexport fn ping() { outln(\"ping\") }\n"),
        ("database.arg", "import networking\noutln(\"Database module initialized\")\nexport fn connect() {\n    networking.ping()\n    outln(\"Connected\")\n}\n"),
        ("calc.arg", "outln(\"calc init\")\nexport fn one() -> Int { return 1 }\n"),
        ("main.arg", "import calc\nimport database\nimport database\nfrom database import connect\nimport networking\noutln(\"main\")\ndatabase.connect()\nconnect()\n"),
    ]);
    assert_eq!(
        p.run(),
        "calc init\nnetworking init\nDatabase module initialized\nmain\nping\nConnected\nping\nConnected\n"
    );
}

#[test]
fn module_state_is_shared_not_duplicated() {
    let p = Project::new(&[
        ("state.arg", "export let counter = 10\n"),
        ("a.arg", "import state\nexport let seen_by_a = state.counter + 1\n"),
        ("b.arg", "from state import counter\nexport let seen_by_b = counter + 2\n"),
        ("main.arg", "import a\nimport b\nimport state\noutln(a.seen_by_a, b.seen_by_b, state.counter)\n"),
    ]);
    assert_eq!(p.run(), "11 12 10\n");
}

#[test]
fn imported_variables_are_read_only() {
    let p = Project::new(&[
        ("config.arg", "export let limit = 1\n"),
        ("main.arg", "from config import limit\nlimit = 2\n"),
    ]);
    assert_eq!(p.fail().kind, ErrorKind::InvalidImport);
    let p = Project::new(&[
        ("config.arg", "export let limit = 1\n"),
        ("main.arg", "import config\nconfig.limit = 2\n"),
    ]);
    assert_eq!(p.fail().kind, ErrorKind::InvalidImport);
}

#[test]
fn local_names_shadow_module_names() {
    let p = Project::new(&[
        ("calc.arg", MATH),
        ("main.arg", "from calc import add\nimport calc\nfn f(add) { return add + 1 }\nfn g(calc) { return calc + 1 }\noutln(f(1), g(5), calc.add(1, 1))\n"),
    ]);
    assert_eq!(p.run(), "2 6 2\n");
}

#[test]
fn circular_dependencies_with_initialization_code_are_rejected() {
    let p = Project::new(&[
        ("a.arg", "import b\noutln(\"a\")\n"),
        ("b.arg", "import a\noutln(\"b\")\n"),
        ("main.arg", "import a\n"),
    ]);
    let e = p.fail();
    assert_eq!(e.kind, ErrorKind::CircularDependency);
    assert!(e.message.contains("a -> b -> a"), "{}", e.message);
    assert!(e.file.is_some());
}

#[test]
fn self_import_is_rejected() {
    let p = Project::new(&[("a.arg", "import a\n"), ("main.arg", "import a\n")]);
    assert_eq!(p.fail().kind, ErrorKind::CircularDependency);
}

#[test]
fn importing_the_entry_program_is_a_cycle() {
    let p = Project::new(&[
        ("a.arg", "import main\noutln(\"a\")\n"),
        ("main.arg", "import a\noutln(\"main\")\n"),
    ]);
    assert_eq!(p.fail().kind, ErrorKind::CircularDependency);
}

#[test]
fn declaration_only_cycles_resolve_safely() {
    let p = Project::new(&[
        ("even.arg", "import odd\nexport fn is_even(n: Int) -> Bool {\n    if n == 0 { return true }\n    return odd.is_odd(n - 1)\n}\n"),
        ("odd.arg", "import even\nexport fn is_odd(n: Int) -> Bool {\n    if n == 0 { return false }\n    return even.is_even(n - 1)\n}\n"),
        ("main.arg", "import even\nimport odd\noutln(even.is_even(10), odd.is_odd(10), odd.is_odd(7))\n"),
    ]);
    assert_eq!(p.run(), "true false true\n");
}

#[test]
fn a_cycle_with_one_initializing_module_is_safe() {
    let p = Project::new(&[
        ("a.arg", "import b\nexport fn ping(n: Int) {\n    if n > 0 { b.pong(n - 1) } else { outln(\"done\") }\n}\noutln(\"a init\")\n"),
        ("b.arg", "import a\nexport fn pong(n: Int) { a.ping(n) }\n"),
        ("main.arg", "import a\na.ping(3)\n"),
    ]);
    assert_eq!(p.run(), "a init\ndone\n");
}

#[test]
fn dependency_tree_and_order() {
    let p = Project::new(&[
        ("calc.arg", "export fn one() -> Int { return 1 }\n"),
        ("networking.arg", "export fn n() {}\n"),
        ("database.arg", "import networking\nexport fn d() {}\n"),
        ("main.arg", "import calc\nimport database\n"),
    ]);
    let source = std::fs::read_to_string(p.path("main.arg")).unwrap();
    let linked = argon::link_source(&source, Some(&p.path("main.arg"))).unwrap();
    assert_eq!(
        linked.dependency_tree(),
        "main\n├── calc\n└── database\n    └── networking\n"
    );
    assert_eq!(linked.init_order(), ["calc", "networking", "database", "main"]);
}

#[test]
fn runtime_failure_in_module_initialization_aborts_the_program() {
    let p = Project::new(&[
        ("bad.arg", "outln(\"before\")\nlet x = 1 / 0\noutln(\"after\")\nexport fn f() {}\n"),
        ("main.arg", "import bad\noutln(\"main runs\")\n"),
    ]);
    let vm = argon::run_file(&p.path("main.arg")).unwrap_err();
    let interpreted = argon::interpret_file(&p.path("main.arg")).unwrap_err();
    assert_eq!(vm.kind, ErrorKind::DivisionByZero);
    assert_eq!(vm, interpreted);
    assert_eq!(vm.line, Some(2));
    assert!(vm.file.is_some(), "the runtime error names the module's file");
}

#[test]
fn errors_inside_modules_name_the_module_file() {
    let p = Project::new(&[
        ("bad.arg", "export fn f() -> Int {\n    return \"text\"\n}\n"),
        ("main.arg", "import bad\n"),
    ]);
    let e = p.fail();
    assert_eq!(e.line, Some(2));
    let (path, _) = argon::errors::source_file(e.file.expect("file")).unwrap();
    assert!(path.ends_with("bad.arg"), "{path}");

    let p = Project::new(&[
        ("bad.arg", "export fn f( {\n"),
        ("main.arg", "import bad\n"),
    ]);
    let e = p.fail();
    let (path, _) = argon::errors::source_file(e.file.expect("file")).unwrap();
    assert!(path.ends_with("bad.arg"), "{path}");
}

// ------------------------------------------------------------------ cache

#[test]
fn module_cache_parses_each_file_once() {
    let p = Project::new(&[
        ("a.arg", "import c\nexport fn a() {}\n"),
        ("b.arg", "import c\nexport fn b() {}\n"),
        ("c.arg", "export fn c() {}\n"),
        ("main.arg", "import a\nimport b\nimport c\n"),
    ]);
    let source = std::fs::read_to_string(p.path("main.arg")).unwrap();
    let mut system = ModuleSystem::new();
    system
        .link(argon::parse_source(&source).unwrap(), Some(&p.path("main.arg")))
        .unwrap();
    assert_eq!(system.stats().parses, 3, "c is shared by a, b and main");
    system
        .link(argon::parse_source(&source).unwrap(), Some(&p.path("main.arg")))
        .unwrap();
    assert_eq!(system.stats().parses, 3, "the second link parses nothing");
    assert!(system.stats().hits >= 3);
    assert!(system.stats().resolution_hits >= 1);
    assert_eq!(system.cached_modules(), 3);
}

#[test]
fn module_cache_notices_changed_files() {
    let p = Project::new(&[
        ("m.arg", "export fn v() -> Int { return 1 }\n"),
        ("main.arg", "import m\noutln(m.v())\n"),
    ]);
    let source = std::fs::read_to_string(p.path("main.arg")).unwrap();
    let mut system = ModuleSystem::new();
    system
        .link(argon::parse_source(&source).unwrap(), Some(&p.path("main.arg")))
        .unwrap();
    p.write("m.arg", "export fn v() -> Int { return 2222 }\n");
    system
        .link(argon::parse_source(&source).unwrap(), Some(&p.path("main.arg")))
        .unwrap();
    assert_eq!(system.stats().parses, 2);
}

#[test]
fn deep_import_chains_do_not_overflow() {
    let mut files: Vec<(String, String)> = Vec::new();
    let depth = 300;
    for i in 0..depth {
        let body = if i + 1 < depth {
            format!("import m{}\nexport fn f{i}() -> Int {{ return m{}.f{}() + 1 }}\n", i + 1, i + 1, i + 1)
        } else {
            format!("export fn f{i}() -> Int {{ return 0 }}\n")
        };
        files.push((format!("m{i}.arg"), body));
    }
    files.push(("main.arg".to_string(), "import m0\noutln(m0.f0())\n".to_string()));
    let refs: Vec<(&str, &str)> = files.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
    let p = Project::new(&refs);
    assert_eq!(p.run(), "299\n");
}

// ------------------------------------------------------------------ misc integration

#[test]
fn printed_names_do_not_show_module_prefixes() {
    let p = Project::new(&[
        ("shapes.arg", "export struct Point { x: Int }\nexport fn show(p: Point) { outln(p) }\n"),
        ("main.arg", "import shapes\nshapes.show(shapes.Point(3))\nlet f = shapes.show\noutln(f)\n"),
    ]);
    assert_eq!(p.run(), "Point(x: 3)\n<fn show>\n");
}

#[test]
fn defer_and_contain_work_in_modules() {
    let p = Project::new(&[
        (
            "safe.arg",
            "export fn risky(n: Int) -> Int {\n    defer { outln(\"cleanup\") }\n    contain as err {\n        return 10 / n\n    } recover ArithmeticError {\n        return -1\n    }\n    return 0\n}\n",
        ),
        ("main.arg", "from safe import risky\noutln(risky(2))\noutln(risky(0))\n"),
    ]);
    assert_eq!(p.run(), "cleanup\n5\ncleanup\n-1\n");
}

#[test]
fn programs_without_modules_are_unaffected() {
    assert_eq!(argon::run_source("outln(1 + 2)").unwrap(), "3\n");
    assert_eq!(argon::interpret_source("outln(1 + 2)").unwrap(), "3\n");
}

#[test]
fn unlinked_statements_are_rejected_by_the_compiler() {
    let program = argon::parse_source("import calc\n").unwrap();
    let e = argon::compiler::compile(&program).unwrap_err();
    assert_eq!(e.kind, ErrorKind::ModuleInit);
}

#[test]
fn cli_reports_module_errors_with_file_and_help() {
    let p = Project::new(&[
        ("calc.arg", MATH),
        ("main.arg", "from calc import add\noutln(subtract(1, 2))\n"),
    ]);
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_argon"))
        .arg("run")
        .arg(p.path("main.arg"))
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("error[Name]"), "{stderr}");
    assert!(stderr.contains("main.arg:2:7"), "{stderr}");
    assert!(stderr.contains("help: import 'subtract' from module 'calc'"), "{stderr}");

    let q = Project::new(&[
        ("bad.arg", "export fn f() -> Int {\n    return \"x\"\n}\n"),
        ("main.arg", "import bad\n"),
    ]);
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_argon"))
        .args(["run", "--interpret"])
        .arg(q.path("main.arg"))
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("bad.arg:2"), "{stderr}");
    assert!(stderr.contains("return \"x\""), "{stderr}");
}

#[allow(dead_code)]
fn _assert_path_api(_: &Path) {}
