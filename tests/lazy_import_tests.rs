//! `lazy import`: a module's top-level code runs on first use instead of at start-up.

use std::path::PathBuf;
use std::process::Command;

struct Project(PathBuf);

impl Project {
    fn new(name: &str, files: &[(&str, &str)]) -> Project {
        let dir = std::env::temp_dir().join(format!("argon-lazy-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for (file, text) in files {
            std::fs::write(dir.join(file), text).unwrap();
        }
        Project(dir)
    }

    fn run(&self, args: &[&str]) -> (String, String, bool) {
        let out = Command::new(env!("CARGO_BIN_EXE_argon"))
            .arg("run")
            .args(args)
            .arg("main.arg")
            .current_dir(&self.0)
            .output()
            .unwrap();
        (
            String::from_utf8_lossy(&out.stdout).into_owned(),
            String::from_utf8_lossy(&out.stderr).into_owned(),
            out.status.success(),
        )
    }

    /// Output must be identical on the VM at every level and on the interpreter.
    fn output(&self) -> String {
        let (base, error, ok) = self.run(&[]);
        assert!(ok, "{error}");
        for args in [&["-1"][..], &["-2"], &["-3"], &["-4"], &["--interpret"]] {
            assert_eq!(self.run(args).0, base, "{args:?}");
        }
        base
    }

    fn failure(&self) -> String {
        let (_, error, ok) = self.run(&[]);
        assert!(!ok);
        error
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

const COUNTER: &str = "outln(\"counter loads\")\nlet count: Int = 100\nlet label = \"c\"\nexport fn next() {\n count += 1\n return label + str(count)\n}\nexport fn peek() { return count }\n";

#[test]
fn code_runs_on_first_use_and_only_once() {
    let project = Project::new(
        "once",
        &[
            ("counter.arg", COUNTER),
            ("main.arg", "lazy import counter\noutln(\"start\")\noutln(counter.next())\noutln(counter.next())\noutln(counter.peek())\n"),
        ],
    );
    assert_eq!(project.output(), "start\ncounter loads\nc101\nc102\n102\n");
}

#[test]
fn a_module_that_is_never_used_never_runs() {
    let project = Project::new(
        "unused",
        &[("counter.arg", COUNTER), ("main.arg", "lazy import counter\noutln(\"done\")\n")],
    );
    assert_eq!(project.output(), "done\n");
}

#[test]
fn plain_import_still_runs_at_start() {
    let project = Project::new(
        "eager",
        &[("counter.arg", COUNTER), ("main.arg", "import counter\noutln(\"start\")\noutln(counter.next())\n")],
    );
    assert_eq!(project.output(), "counter loads\nstart\nc101\n");
}

#[test]
fn a_plain_import_elsewhere_wins() {
    let project = Project::new(
        "mixed",
        &[
            ("counter.arg", COUNTER),
            ("user.arg", "import counter\nexport fn go() { return counter.next() }\n"),
            ("main.arg", "lazy import counter\nimport user\noutln(\"start\")\noutln(user.go())\n"),
        ],
    );
    assert_eq!(project.output(), "counter loads\nstart\nc101\n");
}

#[test]
fn from_imports_and_aliases_can_be_lazy() {
    let project = Project::new(
        "from",
        &[
            ("counter.arg", COUNTER),
            ("main.arg", "lazy from counter import next as tick, peek\noutln(\"start\")\noutln(tick())\noutln(peek())\n"),
        ],
    );
    assert_eq!(project.output(), "start\ncounter loads\nc101\n101\n");
}

#[test]
fn a_lazy_module_starts_the_modules_it_imports_first() {
    let project = Project::new(
        "chain",
        &[
            ("base.arg", "outln(\"base loads\")\nexport fn one() { return 1 }\n"),
            ("top.arg", "import base\noutln(\"top loads\")\nexport fn two() { return base.one() + 1 }\n"),
            ("main.arg", "lazy import top\noutln(\"start\")\noutln(top.two())\noutln(top.two())\n"),
        ],
    );
    assert_eq!(project.output(), "start\nbase loads\ntop loads\n2\n2\n");
}

#[test]
fn a_lazy_import_of_a_lazy_module_waits_for_its_own_use() {
    let project = Project::new(
        "nested",
        &[
            ("base.arg", "outln(\"base loads\")\nexport fn one() { return 1 }\n"),
            ("top.arg", "lazy import base\noutln(\"top loads\")\nexport fn two() { return 2 }\nexport fn three() { return base.one() + 2 }\n"),
            ("main.arg", "lazy import top\noutln(top.two())\noutln(\"between\")\noutln(top.three())\n"),
        ],
    );
    assert_eq!(project.output(), "top loads\n2\nbetween\nbase loads\n3\n");
}

#[test]
fn a_module_can_call_itself_while_it_starts() {
    let project = Project::new(
        "reentrant",
        &[
            ("m.arg", "let total = 0\nexport fn add(n) {\n total += n\n return total\n}\nadd(5)\noutln(\"m ready\", total)\n"),
            ("main.arg", "lazy import m\noutln(m.add(1))\n"),
        ],
    );
    assert_eq!(project.output(), "m ready 5\n6\n");
}

#[test]
fn structs_work_and_methods_do_not_need_the_module() {
    let project = Project::new(
        "methods",
        &[
            ("shapes.arg", "outln(\"shapes load\")\nlet scale = 3\nexport struct Box { side: Int }\nimpl Box {\n fn area(self) -> Int { return self.side * self.side }\n}\nexport fn make(n: Int) -> Box { return Box(n) }\nexport fn scaled(b: Box) -> Int { return b.area() * scale }\n"),
            ("main.arg", "lazy from shapes import Box\nlazy import shapes\nlet b = Box(2)\noutln(b.area())\nlet c = shapes.make(3)\noutln(shapes.scaled(c))\n"),
        ],
    );
    assert_eq!(project.output(), "4\nshapes load\n27\n");
}

#[test]
fn input_at_the_top_of_a_module_waits_too() {
    let project = Project::new(
        "input",
        &[
            ("ask.arg", "outln(\"asking\")\nin(answer)\nexport fn answer_text() { return answer }\n"),
            ("main.arg", "lazy import ask\noutln(\"start\")\noutln(ask.answer_text())\n"),
        ],
    );
    let (out, _, _) = {
        let mut child = Command::new(env!("CARGO_BIN_EXE_argon"))
            .args(["run", "main.arg"])
            .current_dir(&project.0)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        use std::io::Write;
        child.stdin.take().unwrap().write_all(b"yes\n").unwrap();
        let out = child.wait_with_output().unwrap();
        (String::from_utf8_lossy(&out.stdout).into_owned(), String::new(), true)
    };
    assert_eq!(out, "start\nasking\nyes\n");
}

#[test]
fn native_modules_accept_lazy() {
    let project = Project::new("native", &[("main.arg", "lazy import math\noutln(math.abs(-3))\n")]);
    assert_eq!(project.output(), "3\n");
}

#[test]
fn stateless_modules_are_unchanged() {
    let project = Project::new(
        "pure",
        &[
            ("util.arg", "export fn double(n) { return n * 2 }\n"),
            ("main.arg", "lazy import util\noutln(util.double(4))\n"),
        ],
    );
    assert_eq!(project.output(), "8\n");
}

#[test]
fn exported_variables_cannot_be_lazy() {
    let project = Project::new(
        "export-var",
        &[
            ("m.arg", "outln(\"m\")\nexport let x = 1\n"),
            ("main.arg", "lazy import m\noutln(m.x)\n"),
        ],
    );
    assert!(project.failure().contains("exports the variable 'x'"));
}

#[test]
fn variables_whose_type_has_no_start_value_are_rejected() {
    let project = Project::new(
        "typed",
        &[
            ("m.arg", "struct P { a: Int }\nlet p: P = P(1)\nexport fn get() { return p.a }\n"),
            ("main.arg", "lazy import m\noutln(m.get())\n"),
        ],
    );
    assert!(project.failure().contains("needs a start value"));
}

#[test]
fn lazy_imports_do_not_make_an_initialization_cycle() {
    let project = Project::new(
        "cycle",
        &[
            ("a.arg", "outln(\"a\")\nlazy import b\nexport fn fa() { return 1 }\nexport fn call_b() { return b.fb() }\n"),
            ("b.arg", "outln(\"b\")\nimport a\nexport fn fb() { return a.fa() + 1 }\n"),
            ("main.arg", "import a\noutln(a.call_b())\n"),
        ],
    );
    assert_eq!(project.output(), "a\nb\n2\n");
}

#[test]
fn lazy_is_still_an_ordinary_name() {
    let project = Project::new("name", &[("main.arg", "let lazy = 4\noutln(lazy + 1)\n")]);
    assert_eq!(project.output(), "5\n");
}
