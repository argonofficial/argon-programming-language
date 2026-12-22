use std::path::PathBuf;
use std::process::{Command, Output};

fn argon(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_argon"))
        .args(args)
        .output()
        .expect("failed to launch argon binary")
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("argon-cli-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir.join(name)
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

#[test]
fn version_flag() {
    let out = argon(&["--version"]);
    assert!(out.status.success());
    assert_eq!(stdout(&out).trim(), format!("argon {}", env!("CARGO_PKG_VERSION")));
}

#[test]
fn help_flag() {
    let out = argon(&["--help"]);
    assert!(out.status.success());
    let text = stdout(&out);
    assert!(text.contains("USAGE") && text.contains("run") && text.contains("build"));
}

#[test]
fn run_executes_a_source_file() {
    let path = scratch("run_ok.arg");
    std::fs::write(&path, "let a = 10\nlet b = 20\noutln(a + b)\n").unwrap();
    let out = argon(&["run", path.to_str().unwrap()]);
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(stdout(&out), "30\n");
}

#[test]
fn run_executes_the_shipped_example() {
    let out = argon(&["run", concat!(env!("CARGO_MANIFEST_DIR"), "/examples/hello.arg")]);
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(stdout(&out).starts_with("Welcome to Argon\nArgon\n14\n"));
}

#[test]
fn build_produces_bytecode_that_run_can_execute() {
    let source = scratch("build_me.arg");
    let artifact = scratch("build_me.argc");
    std::fs::write(&source, "outln(\"from bytecode\")\n").unwrap();
    let _ = std::fs::remove_file(&artifact);

    let built = argon(&["build", source.to_str().unwrap(), "-o", artifact.to_str().unwrap()]);
    assert!(built.status.success(), "{}", stderr(&built));
    assert!(!stdout(&built).contains("from bytecode"), "build must not execute the program");

    let bytes = std::fs::read(&artifact).expect("artifact should exist");
    assert!(bytes.starts_with(b"ARGC"));

    let ran = argon(&["run", artifact.to_str().unwrap()]);
    assert!(ran.status.success(), "{}", stderr(&ran));
    assert_eq!(stdout(&ran), "from bytecode\n");
}

#[test]
fn build_defaults_to_argc_extension() {
    let source = scratch("default_out.arg");
    std::fs::write(&source, "outln(1)\n").unwrap();
    let artifact = source.with_extension("argc");
    let _ = std::fs::remove_file(&artifact);
    assert!(argon(&["build", source.to_str().unwrap()]).status.success());
    assert!(artifact.exists());
}

#[test]
fn compile_errors_exit_nonzero_with_location() {
    let path = scratch("type_error.arg");
    std::fs::write(&path, "let age: Int = 14\nage = \"Hello\"\n").unwrap();
    let out = argon(&["run", path.to_str().unwrap()]);
    assert_eq!(out.status.code(), Some(1));
    assert!(stdout(&out).is_empty());
    let err = stderr(&out);
    assert!(err.contains("error[Type]"), "{err}");
    assert!(err.contains(":2:"), "{err}");
    assert!(err.contains("age = \"Hello\""), "{err}");
}

#[test]
fn runtime_errors_keep_prior_output_and_exit_nonzero() {
    let path = scratch("div_zero.arg");
    std::fs::write(&path, "outln(\"before\")\nlet z = 0\noutln(1 / z)\n").unwrap();
    let out = argon(&["run", path.to_str().unwrap()]);
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(stdout(&out), "before\n");
    assert!(stderr(&out).contains("division by zero"));
}

#[test]
fn bad_usage_exits_with_code_two() {
    assert_eq!(argon(&["frobnicate"]).status.code(), Some(2));
    assert_eq!(argon(&["run"]).status.code(), Some(2));
    assert_eq!(argon(&["build"]).status.code(), Some(2));
}

#[test]
fn missing_file_is_reported() {
    let out = argon(&["run", "/definitely/not/here.arg"]);
    assert_eq!(out.status.code(), Some(1));
    assert!(stderr(&out).contains("cannot read"));
}

#[test]
fn corrupt_bytecode_is_rejected() {
    let path = scratch("corrupt.argc");
    std::fs::write(&path, b"ARGC\x01\x00garbage").unwrap();
    let out = argon(&["run", path.to_str().unwrap()]);
    assert_eq!(out.status.code(), Some(1));
    assert!(stderr(&out).contains("error[Bytecode]"));
}

// ------------------------------------------------- out / in

use std::io::Write;
use std::process::Stdio;

fn argon_with_input(args: &[&str], input: &str) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_argon"))
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("failed to launch argon binary");
    {
        let mut stdin = child.stdin.take().unwrap();
        stdin.write_all(input.as_bytes()).unwrap();
    } // closing stdin signals end of input
    child.wait_with_output().unwrap()
}

#[test]
fn interactive_example_reads_from_stdin() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/examples/interactive.arg");
    let out = argon_with_input(&["run", path], "alice\npizza\n");
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(
        stdout(&out),
        "Enter your username: Hello, alice\nYour favorite thing is: pizza\nnull\n"
    );
}

#[test]
fn out_does_not_append_a_newline() {
    let path = scratch("out_only.arg");
    std::fs::write(&path, "out(\"a\")\nout(\"b\")\nout(null)\n").unwrap();
    let out = argon(&["run", path.to_str().unwrap()]);
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(stdout(&out), "abnull");
}

#[test]
fn end_of_input_exits_nonzero_with_prompt_still_shown() {
    let path = scratch("eof.arg");
    std::fs::write(&path, "out(\"name: \")\nin(x)\noutln(x)\n").unwrap();
    let out = argon_with_input(&["run", path.to_str().unwrap()], "");
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(stdout(&out), "name: ");
    let err = stderr(&out);
    assert!(err.contains("error[IO]") && err.contains("end of input"), "{err}");
    assert!(err.contains(":2:"), "{err}");
}

#[test]
fn built_bytecode_can_read_input() {
    let source = scratch("echo.arg");
    let artifact = scratch("echo.argc");
    std::fs::write(&source, "outln(\"you said: \" + in(line))\n").unwrap();
    let built = argon(&["build", source.to_str().unwrap(), "-o", artifact.to_str().unwrap()]);
    assert!(built.status.success(), "{}", stderr(&built));
    let out = argon_with_input(&["run", artifact.to_str().unwrap()], "hi there\n");
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(stdout(&out), "you said: hi there\n");
}

#[test]
fn old_format_bytecode_is_rejected_with_a_clear_error() {
    let source = scratch("old.arg");
    let artifact = scratch("old.argc");
    std::fs::write(&source, "outln(1)\n").unwrap();
    assert!(argon(&["build", source.to_str().unwrap(), "-o", artifact.to_str().unwrap()]).status.success());
    let mut bytes = std::fs::read(&artifact).unwrap();
    bytes[4] = 1; // pretend it is version 1
    std::fs::write(&artifact, bytes).unwrap();
    let out = argon(&["run", artifact.to_str().unwrap()]);
    assert_eq!(out.status.code(), Some(1));
    assert!(stderr(&out).contains("unsupported bytecode version"));
}

// ------------------------------------------------- arrays

const EXPECTED_ARRAYS: &str = "Original:\n[10, 20, 30]\nAfter push:\n[10, 20, 30, 40, 50]\nArray length:\n5\nFirst element:\n10\nAfter modification:\n[100, 20, 30, 40, 50]\nContains 30:\ntrue\nRemoved:\n50\nAfter pop:\n[100, 20, 30, 40]\nAfter remove:\n[100, 30, 40]\nCombined:\n[100, 30, 40, 60, 70]\nAfter clear:\n[]\n";

#[test]
fn run_executes_the_array_example() {
    let out = argon(&["run", concat!(env!("CARGO_MANIFEST_DIR"), "/examples/arrays.arg")]);
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(stdout(&out), EXPECTED_ARRAYS);
}

#[test]
fn built_array_bytecode_runs() {
    let source = concat!(env!("CARGO_MANIFEST_DIR"), "/examples/arrays.arg");
    let artifact = scratch("arrays.argc");
    let built = argon(&["build", source, "-o", artifact.to_str().unwrap()]);
    assert!(built.status.success(), "{}", stderr(&built));
    let ran = argon(&["run", artifact.to_str().unwrap()]);
    assert!(ran.status.success(), "{}", stderr(&ran));
    assert_eq!(stdout(&ran), EXPECTED_ARRAYS);
}

#[test]
fn static_array_type_errors_are_reported_with_location() {
    let path = scratch("typed_array.arg");
    std::fs::write(&path, "let numbers: Int[] = []\nnumbers.push(10)\nnumbers.push(\"Hello\")\n").unwrap();
    let out = argon(&["run", path.to_str().unwrap()]);
    assert_eq!(out.status.code(), Some(1));
    assert!(stdout(&out).is_empty());
    let err = stderr(&out);
    assert!(err.contains("error[Type]") && err.contains("Int[]"), "{err}");
    assert!(err.contains(":3:") && err.contains("numbers.push(\"Hello\")"), "{err}");
}

#[test]
fn runtime_array_errors_exit_nonzero_and_keep_earlier_output() {
    let path = scratch("oob.arg");
    std::fs::write(&path, "let a = [1, 2, 3]\noutln(a)\noutln(a[3])\n").unwrap();
    let out = argon(&["run", path.to_str().unwrap()]);
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(stdout(&out), "[1, 2, 3]\n");
    let err = stderr(&out);
    assert!(err.contains("error[Array]") && err.contains("out of bounds"), "{err}");
    assert!(err.contains(":3:"), "{err}");
}

#[test]
fn deeply_nested_source_is_rejected_cleanly() {
    let path = scratch("deep.arg");
    std::fs::write(&path, format!("outln({}1{})\n", "(".repeat(50_000), ")".repeat(50_000))).unwrap();
    let out = argon(&["run", path.to_str().unwrap()]);
    assert_eq!(out.status.code(), Some(1));
    assert!(stderr(&out).contains("nested too deeply"));
}

// ------------------------------------------------- functions and the interpreter backend

const EXPECTED_FUNCTIONS: &str = "Welcome, Jeck\nHello, Jeck\n30\n120\n42\n30\n15\nnull\n";

fn example(name: &str) -> String {
    format!("{}/examples/{name}", env!("CARGO_MANIFEST_DIR"))
}

#[test]
fn run_executes_the_functions_example() {
    let out = argon(&["run", &example("functions.arg")]);
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(stdout(&out), EXPECTED_FUNCTIONS);
}

#[test]
fn interpret_flag_runs_the_same_programs() {
    for name in ["hello.arg", "arrays.arg", "functions.arg"] {
        let vm = argon(&["run", &example(name)]);
        let interpreted = argon(&["run", "--interpret", &example(name)]);
        let short = argon(&["run", "-i", &example(name)]);
        assert!(interpreted.status.success(), "{name}: {}", stderr(&interpreted));
        assert_eq!(stdout(&vm), stdout(&interpreted), "{name}");
        assert_eq!(stdout(&vm), stdout(&short), "{name}");
    }
    // The flag may also follow the file name.
    let out = argon(&["run", &example("functions.arg"), "--interpret"]);
    assert_eq!(stdout(&out), EXPECTED_FUNCTIONS);
}

#[test]
fn interpreter_reads_standard_input() {
    let out = argon_with_input(&["run", "--interpret", &example("interactive.arg")], "alice\npizza\n");
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(
        stdout(&out),
        "Enter your username: Hello, alice\nYour favorite thing is: pizza\nnull\n"
    );
    let eof = argon_with_input(&["run", "-i", &example("interactive.arg")], "");
    assert_eq!(eof.status.code(), Some(1));
    assert!(stderr(&eof).contains("end of input"));
}

#[test]
fn both_backends_report_the_same_errors() {
    let path = scratch("fn_error.arg");
    std::fs::write(&path, "fn add(a: Int, b: Int) -> Int {\n return a + b\n}\noutln(add(1, 2))\noutln(add(1))\n").unwrap();
    let vm = argon(&["run", path.to_str().unwrap()]);
    let interpreted = argon(&["run", "--interpret", path.to_str().unwrap()]);
    for out in [&vm, &interpreted] {
        assert_eq!(out.status.code(), Some(1));
        assert!(stdout(out).is_empty(), "arity errors are found before anything runs");
        let err = stderr(out);
        assert!(err.contains("error[Function]") && err.contains("expects 2 arguments, found 1"), "{err}");
        assert!(err.contains(":5:") && err.contains("outln(add(1))"), "{err}");
    }
    assert_eq!(stderr(&vm), stderr(&interpreted));
}

#[test]
fn runtime_call_errors_keep_prior_output_on_both_backends() {
    let path = scratch("fn_runtime.arg");
    std::fs::write(&path, "fn f(x) -> Int {\n return x\n}\noutln(f(1))\noutln(f(\"s\"))\n").unwrap();
    for flag in [None, Some("--interpret")] {
        let mut args = vec!["run"];
        args.extend(flag);
        args.push(path.to_str().unwrap());
        let out = argon(&args);
        assert_eq!(out.status.code(), Some(1));
        assert_eq!(stdout(&out), "1\n");
        assert!(stderr(&out).contains("must return Int, but returned String"), "{}", stderr(&out));
    }
}

#[test]
fn built_bytecode_with_functions_runs() {
    let artifact = scratch("functions.argc");
    let built = argon(&["build", &example("functions.arg"), "-o", artifact.to_str().unwrap()]);
    assert!(built.status.success(), "{}", stderr(&built));
    let ran = argon(&["run", artifact.to_str().unwrap()]);
    assert!(ran.status.success(), "{}", stderr(&ran));
    assert_eq!(stdout(&ran), EXPECTED_FUNCTIONS);
}

#[test]
fn the_interpreter_does_not_run_bytecode() {
    let artifact = scratch("for_interp.argc");
    assert!(argon(&["build", &example("hello.arg"), "-o", artifact.to_str().unwrap()]).status.success());
    let out = argon(&["run", "--interpret", artifact.to_str().unwrap()]);
    assert_eq!(out.status.code(), Some(1));
    assert!(stderr(&out).contains("needs the VM"), "{}", stderr(&out));
}

#[test]
fn run_flag_usage_errors() {
    assert_eq!(argon(&["run", "--interpret"]).status.code(), Some(2));
    assert_eq!(argon(&["run", "-i", "-i"]).status.code(), Some(2));
}

#[test]
fn runaway_recursion_is_reported_not_crashed() {
    let path = scratch("runaway.arg");
    std::fs::write(&path, "fn f(n) {\n return f(n + 1)\n}\nf(0)\n").unwrap();
    for flag in [None, Some("--interpret")] {
        let mut args = vec!["run"];
        args.extend(flag);
        args.push(path.to_str().unwrap());
        let out = argon(&args);
        assert_eq!(out.status.code(), Some(1), "{flag:?}");
        assert!(stderr(&out).contains("call stack overflow"), "{flag:?}: {}", stderr(&out));
    }
}
