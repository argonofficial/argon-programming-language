//! Built-in modules (`os`, `math`, `timer`, `random`): imports, behaviour, error kinds and
//! source positions. Every program runs on the VM && on the interpreter, which must agree
//! on the output && on the exact error.

use argon::{ArgonError, ErrorKind};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

fn run(source: &str) -> String {
    let vm = argon::run_source(source);
    let interpreted = argon::interpret_source(source);
    assert_eq!(vm, interpreted, "VM && interpreter disagree on:\n{source}");
    vm.unwrap_or_else(|e| panic!("program failed: {e}\n{source}")).trim_end().to_string()
}

fn fail(source: &str) -> ArgonError {
    let vm = argon::run_source(source).expect_err("expected an error");
    let interpreted = argon::interpret_source(source).expect_err("expected an error");
    assert_eq!(vm, interpreted, "VM && interpreter report different errors on:\n{source}");
    vm
}

/// Runs a program that changes the file system once per backend, each on a fresh scratch
/// directory (`build` receives it and returns the program), and requires equal output.
fn run_in_scratch(build: impl Fn(&Scratch) -> String) -> String {
    let first = Scratch::new();
    let vm = argon::run_source(&build(&first));
    let second = Scratch::new();
    let interpreted = argon::interpret_source(&build(&second));
    assert_eq!(vm, interpreted, "VM and interpreter disagree");
    vm.unwrap_or_else(|e| panic!("program failed: {e}")).trim_end().to_string()
}

fn lines(source: &str) -> Vec<String> {
    run(source).lines().map(str::to_string).collect()
}

/// A scratch directory, as an Argon string literal prefix.
struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Scratch {
        static COUNTER: AtomicUsize = AtomicUsize::new(0);
        let id = COUNTER.fetch_add(1, Ordering::SeqCst);
        let dir = std::env::temp_dir().join(format!("argon-builtin-{}-{id}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Scratch(dir)
    }

    fn path(&self, name: &str) -> String {
        self.0.join(name).to_string_lossy().replace('\\', "/")
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

// ------------------------------------------------------------------ imports

#[test]
fn selective_and_multiple_imports() {
    assert_eq!(run("from math import sqrt, pow, PI\noutln(sqrt(16), pow(2, 3), PI > 3.14)\n"), "4.0 8 true");
    assert_eq!(
        run("from os import platform\nfrom timer import now\nfrom random import randint, choice\noutln(platform() != \"\", now() >= 0.0, randint(2, 2), choice([5]))\n"),
        "true true 2 5"
    );
}

#[test]
fn namespace_alias_and_wildcard_imports() {
    assert_eq!(run("import math\noutln(math.sqrt(9), math.PI > 3)\n"), "3.0 true");
    assert_eq!(run("import math as m\noutln(m.abs(-3))\n"), "3");
    assert_eq!(run("from math import sqrt as root\noutln(root(4))\n"), "2.0");
    assert_eq!(run("from math import *\noutln(floor(2.7), E > 2.7)\n"), "2 true");
}

#[test]
fn unknown_member_and_module_name_are_rejected() {
    let e = fail("from math import nope\n");
    assert_eq!(e.kind, ErrorKind::MissingExport);
    assert!(e.message.contains("math") && e.message.contains("nope"), "{e}");
    assert_eq!(e.line, Some(1));
    let e = fail("import math\noutln(math.nope(1))\n");
    assert!(e.message.contains("nope"), "{e}");
    assert_eq!(e.line, Some(2));
    // Not a built-in module && no such file.
    assert_eq!(fail("from matth import sqrt\n").kind, ErrorKind::ModuleNotFound);
}

#[test]
fn constants_are_read_only_and_not_callable() {
    assert!(fail("from math import PI\nPI = 3\n").message.contains("PI"));
    assert!(fail("import math\nmath.PI(1)\n").message.contains("constant"));
}

#[test]
fn natives_cannot_be_used_as_values() {
    let e = fail("from math import sqrt\nlet f = sqrt\n");
    assert!(e.message.contains("math.sqrt") && e.message.contains("called"), "{e}");
}

#[test]
fn local_names_do_not_clash_with_imports() {
    assert_eq!(run("from math import sqrt as root\nfn sqrt(x) { return x + 1 }\noutln(root(4), sqrt(4))\n"), "2.0 5");
    // The global built-ins keep working without an import.
    assert_eq!(run("outln(sqrt(9))\n"), "3.0");
}

#[test]
fn builtin_imports_do_not_interfere_with_source_modules() {
    let dir = Scratch::new();
    std::fs::write(
        dir.0.join("helpers.arg"),
        "from math import sqrt\nexport fn root(x) { return sqrt(x) }\n",
    )
    .unwrap();
    std::fs::write(
        dir.0.join("main.arg"),
        "from helpers import root\nfrom math import pow\noutln(root(25), pow(2, 4))\n",
    )
    .unwrap();
    let vm = argon::run_file(&dir.0.join("main.arg"));
    let interpreted = argon::interpret_file(&dir.0.join("main.arg"));
    assert_eq!(vm, interpreted);
    assert_eq!(vm.unwrap().trim(), "5.0 16");
}

// ------------------------------------------------------------------ math

#[test]
fn math_basic_operations_keep_their_types() {
    assert_eq!(
        lines("from math import *\noutln(abs(-4), abs(-4.5), floor(2.9), ceil(2.1), round(2.5), round(-2.5), trunc(-2.9), sign(-7), sign(0.0), sign(3.2))\n"),
        ["4 4.5 2 3 3 -3 -2 -1 0 1"]
    );
    assert_eq!(lines("from math import *\noutln(pow(2, 10), pow(2, -1), pow(2.0, 0.5) > 1.41, min(3, 5), max(3, 5.5), min(2, 1))\n"), ["1024 0.5 true 3 5.5 1"]);
}

#[test]
fn math_advanced_functions() {
    assert_eq!(
        lines("from math import *\noutln(sin(0), cos(0), tan(0), asin(0), acos(1), atan(0), atan2(0, 1), sinh(0), cosh(0), tanh(0))\n"),
        ["0.0 1.0 0.0 0.0 0.0 0.0 0.0 0.0 1.0 0.0"]
    );
    assert_eq!(lines("from math import *\noutln(log(E), log10(1000), log2(8), exp(0))\n"), ["1.0 3.0 3.0 1.0"]);
    assert_eq!(lines("from math import *\noutln(factorial(0), factorial(5), factorial(20), gcd(12, -18), gcd(0, 0), lcm(4, 6), lcm(0, 5))\n"), ["1 120 2432902008176640000 6 0 12 0"]);
}

#[test]
fn math_constants() {
    assert_eq!(run("from math import *\noutln(TAU == 2 * PI, INFINITY > 1e308, NAN == NAN, -INFINITY < 0)\n"), "true true false true");
    assert_eq!(run("from math import *\noutln(INFINITY, NAN, sqrt(INFINITY), min(NAN, 1))\n"), "inf NaN inf NaN");
}

#[test]
fn math_domain_and_overflow_errors() {
    for (call, kind) in [
        ("sqrt(-1)", ErrorKind::InvalidArgument),
        ("log(0)", ErrorKind::InvalidArgument),
        ("log10(-1)", ErrorKind::InvalidArgument),
        ("log2(0)", ErrorKind::InvalidArgument),
        ("asin(2)", ErrorKind::InvalidArgument),
        ("acos(-2)", ErrorKind::InvalidArgument),
        ("sign(NAN)", ErrorKind::InvalidArgument),
        ("pow(-8, 0.5)", ErrorKind::InvalidArgument),
        ("factorial(-1)", ErrorKind::InvalidArgument),
        ("factorial(21)", ErrorKind::IntegerOverflow),
        ("pow(10, 30)", ErrorKind::IntegerOverflow),
        ("lcm(9223372036854775807, 2)", ErrorKind::IntegerOverflow),
        ("abs(-9223372036854775807 - 1)", ErrorKind::IntegerOverflow),
        ("exp(1000)", ErrorKind::InvalidOperation),
        ("floor(1e30)", ErrorKind::InvalidConversion),
        ("round(INFINITY)", ErrorKind::InvalidConversion),
    ] {
        let source = format!("from math import *\noutln(1)\noutln({call})\n");
        let e = fail(&source);
        assert_eq!(e.kind, kind, "{call}: {e}");
        assert_eq!(e.line, Some(3), "{call}: {e}");
        assert!(e.column.is_some_and(|c| c > 0), "{call}: {e}");
    }
}

#[test]
fn math_argument_validation() {
    let e = fail("from math import sqrt\noutln(sqrt(\"4\"))\n");
    assert_eq!(e.kind, ErrorKind::TypeMismatch);
    assert!(e.message.contains("sqrt") && e.message.contains("a number"), "{e}");
    assert_eq!(e.line, Some(2));
    let e = fail("from math import sqrt\noutln(sqrt())\n");
    assert_eq!(e.kind, ErrorKind::InvalidCall);
    assert!(fail("from math import sqrt\noutln(sqrt(1, 2))\n").message.contains("sqrt"));
    // A value only known at run time is checked at run time.
    let e = fail("from math import gcd\nlet x: Any = 1.5\noutln(gcd(x, 2))\n");
    assert_eq!(e.kind, ErrorKind::TypeMismatch);
    assert_eq!(e.line, Some(3));
    assert_eq!(fail("from math import factorial\noutln(factorial(3.0))\n").kind, ErrorKind::TypeMismatch);
}

// ------------------------------------------------------------------ os

#[test]
fn os_file_operations() {
    let out = run_in_scratch(|dir| {
        let root = dir.0.to_string_lossy().replace('\\', "/");
        let file = dir.path("a.txt");
        let sub = dir.path("x/y");
        format!(
            "from os import *\n\
             write_file(\"{file}\", \"hello\")\n\
             append_file(\"{file}\", \" world\")\n\
             outln(read_file(\"{file}\"))\n\
             outln(file_size(\"{file}\"), file_exists(\"{file}\"), file_exists(\"{file}.no\"))\n\
             create_dir(\"{sub}\")\n\
             create_dir(\"{sub}\")\n\
             write_file(\"{sub}/z.txt\", \"\")\n\
             for name in list_dir(\"{root}\") {{ outln(name) }}\n\
             outln(len(list_dir(\"{sub}\")), file_exists(\"{root}/x\"))\n\
             delete_file(\"{file}\")\n\
             outln(file_exists(\"{file}\"))\n\
             append_file(\"{root}/new.txt\", \"n\")\n\
             outln(read_file(\"{root}/new.txt\"))\n"
        )
    });
    assert_eq!(out.lines().collect::<Vec<_>>(), ["hello world", "11 true false", "a.txt", "x", "1 true", "false", "n"]);
}

#[test]
fn os_delete_dir_removes_empty_directories_only() {
    let out = run_in_scratch(|dir| {
        let sub = dir.path("d");
        format!(
            "from os import *\ncreate_dir(\"{sub}\")\nwrite_file(\"{sub}/f\", \"x\")\n\
             contain {{ delete_dir(\"{sub}\") }} recover FileError as e {{ outln(e.code) }}\n\
             delete_file(\"{sub}/f\")\ndelete_dir(\"{sub}\")\noutln(file_exists(\"{sub}\"))\n"
        )
    });
    assert_eq!(out, "FILE_ERROR\nfalse");
}

#[test]
fn os_errors_have_precise_kinds_and_positions() {
    let dir = Scratch::new();
    let missing = dir.path("missing.txt");
    let folder = dir.path("folder");
    std::fs::create_dir_all(&folder).unwrap();
    for call in [
        format!("read_file(\"{missing}\")"),
        format!("delete_file(\"{missing}\")"),
        format!("list_dir(\"{missing}\")"),
        format!("file_size(\"{missing}\")"),
        format!("delete_dir(\"{missing}\")"),
        format!("change_dir(\"{missing}\")"),
        format!("write_file(\"{missing}/inner/x\", \"\")"),
    ] {
        let e = fail(&format!("from os import *\noutln(0)\n{call}\n"));
        assert_eq!(e.kind, ErrorKind::FileNotFound, "{call}: {e}");
        assert_eq!(e.line, Some(3), "{call}: {e}");
        assert!(e.message.contains("No such file") || e.message.contains("cannot find"), "{e}");
        assert_eq!(e.kind.type_and_code().0, "FileError");
    }
    for call in [
        format!("read_file(\"{folder}\")"),
        format!("file_size(\"{folder}\")"),
        format!("delete_file(\"{folder}\")"),
        "read_file(\"bad\\0path\")".to_string(),
    ] {
        let e = fail(&format!("from os import *\n{call}\n"));
        assert_eq!(e.kind, ErrorKind::FileError, "{call}: {e}");
        assert_eq!(e.line, Some(2));
    }
    assert_eq!(fail("from os import read_file\nread_file(5)\n").kind, ErrorKind::TypeMismatch);
    assert_eq!(fail("from os import write_file\nwrite_file(\"x\")\n").kind, ErrorKind::InvalidCall);
}

#[cfg(unix)]
#[test]
fn os_permission_errors_are_reported() {
    use std::os::unix::fs::PermissionsExt;
    let dir = Scratch::new();
    let file = dir.path("locked.txt");
    std::fs::write(&file, "secret").unwrap();
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o000)).unwrap();
    // Root ignores file permissions.
    if std::fs::read(&file).is_ok() {
        return;
    }
    let e = fail(&format!("from os import read_file\nread_file(\"{file}\")\n"));
    assert_eq!(e.kind, ErrorKind::PermissionDenied);
    assert_eq!(e.kind.type_and_code().0, "PermissionError");
}

#[test]
fn os_errors_can_be_recovered_by_type() {
    let dir = Scratch::new();
    let missing = dir.path("nope");
    let out = run(&format!(
        "from os import read_file\ncontain {{\n    read_file(\"{missing}\")\n}} recover FileError as e {{\n    outln(\"recovered\", e.code)\n}}\n"
    ));
    assert_eq!(out, "recovered FILE_NOT_FOUND");
}

#[test]
fn os_environment_and_system_information() {
    assert_eq!(
        lines("from os import *\nset_env(\"ARGON_TEST_VAR\", \"v1\")\noutln(get_env(\"ARGON_TEST_VAR\"), get_env(\"ARGON_UNSET_VAR_XYZ\"))\n"),
        ["v1 null"]
    );
    assert_eq!(fail("from os import get_env\nget_env(\"\")\n").kind, ErrorKind::InvalidArgument);
    assert_eq!(fail("from os import set_env\nset_env(\"A=B\", \"x\")\n").kind, ErrorKind::InvalidArgument);
    assert_eq!(fail("from os import set_env\nset_env(\"A\", \"x\\0y\")\n").kind, ErrorKind::InvalidArgument);
    assert_eq!(run("from os import *\noutln(platform())\n"), std::env::consts::OS);
    assert_eq!(run("from os import *\noutln(architecture())\n"), std::env::consts::ARCH);
    assert_eq!(run("from os import *\noutln(len(hostname()) > 0, available_parallelism() >= 1)\n"), "true true");
    let cwd = std::env::current_dir().unwrap();
    assert_eq!(run("from os import *\noutln(current_dir())\n"), cwd.to_string_lossy());
}

// ------------------------------------------------------------------ timer

#[test]
fn timer_sleeps_for_the_requested_time() {
    let out = run("from timer import *\nlet start = now()\nmilliseconds(120)\nlet a = elapsed(start)\nsleep(0.05)\nmicroseconds(20000)\nseconds(0)\noutln(a >= 0.12, a < 2.0, elapsed(start) >= 0.19)\n");
    assert_eq!(out, "true true true");
}

#[test]
fn timer_clocks() {
    assert_eq!(
        run("from timer import *\nlet a = now()\nlet b = now()\noutln(b >= a, elapsed(a) >= 0.0, timestamp() > 1.6e9)\n"),
        "true true true"
    );
}

#[test]
fn timer_validation() {
    for call in ["seconds(-1)", "milliseconds(-0.5)", "sleep(INFINITY)", "microseconds(NAN)", "seconds(1e300)"] {
        let e = fail(&format!("from timer import *\nfrom math import *\n{call}\n"));
        assert_eq!(e.kind, ErrorKind::InvalidArgument, "{call}: {e}");
        assert_eq!(e.line, Some(3), "{call}");
    }
    assert_eq!(fail("from timer import elapsed\nelapsed(\"x\")\n").kind, ErrorKind::TypeMismatch);
    assert_eq!(fail("from timer import elapsed\nelapsed(-1)\n").kind, ErrorKind::InvalidArgument);
    assert_eq!(fail("from timer import elapsed\nelapsed(1e9)\n").kind, ErrorKind::InvalidArgument);
    assert_eq!(fail("from timer import now\nnow(1)\n").kind, ErrorKind::InvalidCall);
    assert_eq!(fail("from timer import seconds\nseconds()\n").kind, ErrorKind::InvalidCall);
}

#[test]
fn timer_flushes_output_before_waiting() {
    let mut out = Vec::new();
    argon::run_source_to("from timer import milliseconds\noutln(\"Starting...\")\nmilliseconds(10)\noutln(\"Finished!\")\n", &mut out).unwrap();
    assert_eq!(String::from_utf8(out).unwrap(), "Starting...\nFinished!\n");
}

// ------------------------------------------------------------------ random

#[test]
fn random_ranges_are_respected() {
    let out = run("from random import *\nlet ok = true\nfor i in 0..<300 {\n    let a = randint(-2, 2)\n    let b = range(5, 8)\n    let c = random()\n    let d = uniform(1.5, 2.5)\n    if a < -2 || a > 2 || b < 5 || b >= 8 || c < 0.0 || c >= 1.0 || d < 1.5 || d > 2.5 {\n        ok = false\n    }\n}\noutln(ok, randint(7, 7), range(3, 4), uniform(2, 2))\n");
    assert_eq!(out, "true 7 3 2.0");
}

#[test]
fn random_covers_the_whole_range_including_both_ends() {
    let out = run("from random import *\nlet seen = [false, false, false]\nfor i in 0..<400 {\n    seen[randint(0, 2)] = true\n}\noutln(seen[0], seen[1], seen[2])\n");
    assert_eq!(out, "true true true");
}

#[test]
fn random_choice_and_shuffle() {
    assert_eq!(run("from random import *\nlet xs = [1, 2, 3]\nlet c = choice(xs)\noutln(c >= 1 && c <= 3)\n"), "true");
    let out = run("from random import *\nlet xs = [1, 2, 3, 4, 5, 6]\nlet ys = shuffle(xs)\nlet total = 0\nfor v in xs { total += v }\noutln(len(xs), total, xs == ys)\n");
    assert_eq!(out, "6 21 true");
    assert_eq!(run("from random import *\noutln(shuffle([]), len(shuffle([9])))\n"), "[] 1");
}

#[test]
fn random_validation() {
    for (call, kind) in [
        ("randint(3, 2)", ErrorKind::InvalidArgument),
        ("range(3, 3)", ErrorKind::InvalidArgument),
        ("range(5, 1)", ErrorKind::InvalidArgument),
        ("uniform(2.0, 1.0)", ErrorKind::InvalidArgument),
        ("choice([])", ErrorKind::InvalidArgument),
        ("randint(1.5, 3)", ErrorKind::TypeMismatch),
        ("choice(5)", ErrorKind::TypeMismatch),
        ("shuffle(\"abc\")", ErrorKind::TypeMismatch),
        ("random(1)", ErrorKind::InvalidCall),
        ("randint(1)", ErrorKind::InvalidCall),
    ] {
        let e = fail(&format!("from random import *\noutln(1)\noutln({call})\n"));
        assert_eq!(e.kind, kind, "{call}: {e}");
        assert_eq!(e.line, Some(3), "{call}: {e}");
    }
    let e = fail("from random import uniform\nfrom math import INFINITY\nuniform(0, INFINITY)\n");
    assert_eq!(e.kind, ErrorKind::InvalidArgument);
    let e = fail("from random import uniform\nuniform(-1e308, 1e308)\n");
    assert!(e.message.contains("too wide"), "{e}");
    let e = fail("from random import choice\nlet empty: Int[] = []\nchoice(empty)\n");
    assert!(e.message.contains("empty"), "{e}");
}

// ------------------------------------------------------------------ registry

#[test]
fn registry_is_consistent() {
    use argon::builtin_modules::{native_name, registry, NativeId};
    let registry = registry();
    let names: Vec<_> = registry.modules().iter().map(|m| m.name).collect();
    assert_eq!(
        names,
        ["os", "math", "timer", "random", "gc", "io", "network", "path", "json", "encoding", "tasks", "numeric", "binary", "urandom"]
    );
    for module in registry.modules() {
        assert!(module.functions.len() <= NativeId::MAX_FUNCTIONS);
        for function in module.functions {
            let found = registry.function_named(&native_name(module.name, function.name)).unwrap();
            assert_eq!(found.function.name, function.name);
            assert!(function.required <= function.params.len());
            assert_eq!(registry.function(found.id).unwrap().function.name, function.name);
        }
    }
}

#[test]
fn bytecode_roundtrip_keeps_native_calls() {
    let chunk = argon::compile_source("from math import sqrt\noutln(sqrt(81))\n").unwrap();
    let bytes = chunk.to_bytes();
    let again = argon::compiler::Chunk::from_bytes(&bytes).unwrap();
    let mut out = Vec::new();
    argon::run_chunk(&again, &mut out).unwrap();
    assert_eq!(String::from_utf8(out).unwrap(), "9.0\n");
}
