//! `#builtin`: a `.arg` file wins over a built-in module of the same name unless the import
//! is written `#builtin import name`. Every program runs on the VM && on the interpreter.

use argon::{ArgonError, ErrorKind};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

struct Project(PathBuf);

impl Project {
    fn new(files: &[(&str, &str)]) -> Project {
        static COUNTER: AtomicUsize = AtomicUsize::new(0);
        let id = COUNTER.fetch_add(1, Ordering::SeqCst);
        let dir = std::env::temp_dir().join(format!("argon-directive-{}-{id}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for (name, content) in files {
            std::fs::write(dir.join(name), content).unwrap();
        }
        Project(dir)
    }

    fn main(&self) -> PathBuf {
        self.0.join("main.arg")
    }

    fn run(&self) -> String {
        let vm = argon::run_file(&self.main());
        let interpreted = argon::interpret_file(&self.main());
        assert_eq!(vm, interpreted, "VM && interpreter disagree");
        vm.unwrap_or_else(|e| panic!("program failed: {e}")).trim_end().to_string()
    }

    fn fail(&self) -> ArgonError {
        let vm = argon::run_file(&self.main()).expect_err("expected an error");
        let interpreted = argon::interpret_file(&self.main()).expect_err("expected an error");
        assert_eq!(vm, interpreted, "VM && interpreter report different errors");
        vm
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

const LOCAL_IO: &str = "export fn hello() { return \"local io\" }\n";

#[test]
fn a_local_file_wins_over_a_builtin_module() {
    for name in ["io", "path", "json", "encoding", "network", "os", "math", "timer", "random"] {
        let project = Project::new(&[
            ("main.arg", &format!("import {name}\noutln({name}.hello())\n")),
            (&format!("{name}.arg"), LOCAL_IO),
        ]);
        assert_eq!(project.run(), "local io", "{name}");
    }
    let project = Project::new(&[
        ("main.arg", "from io import hello\noutln(hello())\n"),
        ("io.arg", LOCAL_IO),
    ]);
    assert_eq!(project.run(), "local io");
}

#[test]
fn without_a_file_the_builtin_module_is_used() {
    let project = Project::new(&[("main.arg", "import json\nimport math\noutln(json.stringify([1]), math.sqrt(9))\n")]);
    assert_eq!(project.run(), "[1] 3.0");
}

#[test]
fn builtin_directive_forces_the_builtin_module() {
    let project = Project::new(&[
        ("main.arg", "#builtin import io\noutln(io.temp_dir() != \"\", io.is_dir(\".\"))\n"),
        ("io.arg", LOCAL_IO),
    ]);
    assert_eq!(project.run(), "true true");

    // The directive may stand on its own line, and also works for `from` imports and aliases.
    let project = Project::new(&[
        (
            "main.arg",
            "#builtin\nimport io as native\n#builtin from io import is_dir\noutln(native.is_dir(\".\"), is_dir(\".\"))\n",
        ),
        ("io.arg", LOCAL_IO),
    ]);
    assert_eq!(project.run(), "true true");

    // It also works when there is no file at all.
    let project = Project::new(&[("main.arg", "#builtin import json\noutln(json.stringify(1))\n")]);
    assert_eq!(project.run(), "1");
}

#[test]
fn the_builtin_module_has_none_of_the_local_members() {
    let project = Project::new(&[
        ("main.arg", "#builtin import io\nio.hello()\n"),
        ("io.arg", LOCAL_IO),
    ]);
    let e = project.fail();
    assert!(e.message.contains("hello"), "{e}");
}

#[test]
fn a_local_module_can_wrap_the_builtin_of_the_same_name() {
    let project = Project::new(&[
        ("main.arg", "import io\noutln(io.is_dir_here(), io.hello())\n"),
        (
            "io.arg",
            "#builtin import io as native\nexport fn is_dir_here() { return native.is_dir(\".\") }\nexport fn hello() { return \"wrapped\" }\n",
        ),
    ]);
    assert_eq!(project.run(), "true wrapped");
}

#[test]
fn different_modules_can_choose_differently() {
    let project = Project::new(&[
        ("main.arg", "import helper\nimport io\noutln(io.hello(), helper.kind())\n"),
        ("helper.arg", "#builtin import io\nexport fn kind() { return io.is_dir(\".\") }\n"),
        ("io.arg", LOCAL_IO),
    ]);
    assert_eq!(project.run(), "local io true");
}

#[test]
fn builtin_directive_rejects_misuse() {
    for (source, fragment) in [
        ("#builtin import calc\n", "'calc' is not one"),
        ("#builtin import a.b\n", "'a.b' is not one"),
        ("#builtin\nlet x = 1\n", "expected 'import' or 'from' after '#builtin'"),
        ("#builtin\n", "expected 'import' or 'from' after '#builtin'"),
        ("fn f() {\n#builtin import io\n}\n", "top level"),
        ("#builtin #builtin import io\n", "expected 'import' or 'from' after '#builtin'"),
    ] {
        let project = Project::new(&[("main.arg", source), ("calc.arg", "export fn one() { return 1 }\n")]);
        let e = project.fail();
        let shown = format!("{e} {}", e.help.clone().unwrap_or_default());
        assert!(matches!(e.kind, ErrorKind::InvalidImport), "{source:?}: {e}");
        assert!(shown.contains(fragment), "{source:?}: {shown}");
    }
    let project = Project::new(&[("main.arg", "#builtin import calc\n"), ("calc.arg", "export fn one() { return 1 }\n")]);
    let e = project.fail();
    assert_eq!(e.kind, ErrorKind::InvalidImport);
    assert!(e.help.unwrap_or_default().contains("the built-in modules are os, math"), "help line");
}

#[test]
fn unknown_directives_are_lexical_errors() {
    for source in ["#include io\n", "#\n", "let x = 1 #builtin2\n"] {
        let vm = argon::run_source(source).expect_err("expected an error");
        let interpreted = argon::interpret_source(source).expect_err("expected an error");
        assert_eq!(vm, interpreted);
        assert_eq!(vm.kind, ErrorKind::InvalidToken, "{source:?}");
        assert!(vm.message.contains("unknown directive"), "{vm}");
    }
}

#[test]
fn source_programs_without_files_still_use_builtins() {
    // `run_source` has no project directory; the directive still selects the built-in module.
    assert_eq!(
        argon::run_source("#builtin import path\noutln(path.basename(\"a/b.txt\"))\n").unwrap().trim_end(),
        "b.txt"
    );
}
