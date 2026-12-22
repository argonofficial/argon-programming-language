//! The bytecode optimizer: every level must behave exactly like `-0`, including errors.

use argon::{compile_source, compile_source_optimized, run_chunk, Chunk, OptLevel};

/// Output plus the error (kind, message and position), which must all survive optimization.
fn behaviour(chunk: &Chunk) -> (String, String) {
    let mut out = Vec::new();
    let result = run_chunk(chunk, &mut out);
    let error = result.err().map_or_else(String::new, |e| format!("{e:?}"));
    (String::from_utf8(out).expect("utf-8 output"), error)
}

fn same_at_every_level(source: &str) {
    let base = behaviour(&compile_source(source).unwrap_or_else(|e| panic!("{e}\n{source}")));
    for level in OptLevel::ALL {
        let chunk = compile_source_optimized(source, level).unwrap();
        chunk.validate().unwrap_or_else(|e| panic!("{level:?}: {e}\n{source}"));
        let loaded = Chunk::from_bytes(&chunk.to_bytes()).expect("round trip");
        assert_eq!(behaviour(&loaded), base, "{level:?}\n{source}\n{}", loaded.disassemble());
    }
}

fn listing(source: &str, level: OptLevel) -> String {
    compile_source_optimized(source, level).unwrap().disassemble()
}

#[test]
fn level_zero_is_the_plain_compiler_output() {
    let source = "let a = 2 * 3\nfn unused() {}\noutln(a)";
    let plain = compile_source(source).unwrap().to_bytes();
    assert_eq!(compile_source_optimized(source, OptLevel::O0).unwrap().to_bytes(), plain);
}

#[test]
fn constants_are_folded_and_dead_code_is_removed() {
    let text = listing("let a = 2 * 3 + 4\nif a > 100 { outln(\"never\") }\noutln(a)", OptLevel::O1);
    assert!(!text.contains("MUL") && !text.contains("never") && !text.contains("JUMP"), "{text}");
}

#[test]
fn unused_functions_are_dropped() {
    let chunk = compile_source_optimized("fn unused() { outln(1) }\noutln(2)", OptLevel::O2).unwrap();
    assert!(chunk.functions.is_empty());
}

const CALLS: &str = "fn add(a: Int, b: Int) -> Int { return a + b }\nlet s = 0\nfor (i in 0..<10) { s = s + add(i, i) }\noutln(s)";

#[test]
fn small_functions_are_inlined_from_level_three() {
    assert!(listing(CALLS, OptLevel::O2).contains("CALL "));
    let text = listing(CALLS, OptLevel::O3);
    assert!(!text.contains("CALL ") && text.contains("BINARY_LOCALS"), "{text}");
    same_at_every_level(CALLS);
}

#[test]
fn stack_traces_turn_inlining_off() {
    let source = "fn f(a: Int) -> Int { return a * a }\ncontain as e {\n outln(f(9223372036854775807))\n}\noutln(e.stack_trace)";
    same_at_every_level(source);
}

#[test]
fn errors_keep_their_kind_and_position() {
    for source in [
        "outln(1)\nlet a = 9223372036854775807\noutln(a + 1)",
        "let z = 0\noutln(10 / z)",
        "fn f(a: Int) -> Int { return a * a }\noutln(f(3))\noutln(f(9223372036854775807))",
        "let big = 9223372036854775807\nlet i = 0\nwhile i < big + 1 { i += 1 }",
        "let a = [1]\nlet i = 5\noutln(a[i])",
    ] {
        same_at_every_level(source);
    }
}

#[test]
fn handlers_see_the_values_written_before_the_error() {
    same_at_every_level(
        "let x = 1\nlet z = 0\ncontain as e {\n x = 2\n outln(1 / z)\n x = 3\n}\noutln(x, e.message)",
    );
}

#[test]
fn language_features_behave_the_same() {
    for source in [
        "fn counter() {\n let n = 0\n return fn() { n += 1\n return n }\n}\nlet c = counter()\noutln(c(), c())",
        "fn f(x) { return x }\noutln(f == f, f(f)(1))",
        "let a = []\na.push(a)\nlet b = [1] + [2]\noutln(b, b.length)",
        "struct P { x: Int }\nfn get(p: P) -> Int { return p.x }\noutln(get(P(4)) + get(P(4)))",
        "let s = \"a\" + \"b\"\nfor (c in s) { defer { outln(\"d\") }\n outln(c) }",
        "let m = { k: 1 }\nfor k, v in m { outln(k, v) }",
        "fn loop_(n: Int) { let i = 0\n while i < n * 3 { i += 1 }\n return i }\noutln(loop_(4), loop_(0))",
        "let x = 1.5\nlet y = 0.0\nfor (i in 0..<3) { y = y + x * 1.0 + (x * x + x) * (x * x + x) }\noutln(y)",
    ] {
        same_at_every_level(source);
    }
}

/// A small deterministic generator, so failures can be reproduced.
struct Random(u64);

impl Random {
    fn below(&mut self, n: u64) -> u64 {
        self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        (self.0 >> 33) % n
    }

    fn expression(&mut self, depth: u32) -> String {
        if depth == 0 || self.below(3) == 0 {
            return match self.below(4) {
                0 => ["0", "1", "2", "7", "3000000000"][self.below(5) as usize].to_string(),
                _ => ["a", "b", "c"][self.below(3) as usize].to_string(),
            };
        }
        let op = ["+", "-", "*", "/", "%"][self.below(5) as usize];
        let left = self.expression(depth - 1);
        match self.below(4) {
            0 => format!("(({left}) {op} ({left}))"),
            1 => format!("add({left}, {})", self.expression(depth - 1)),
            _ => format!("({left} {op} {})", self.expression(depth - 1)),
        }
    }

    fn block(&mut self, depth: u32) -> String {
        let mut out = String::new();
        for _ in 0..1 + self.below(4) {
            let name = ["a", "b", "c"][self.below(3) as usize];
            let test = ["<", ">", "==", "!="][self.below(4) as usize];
            let line = match self.below(if depth == 0 { 3 } else { 7 }) {
                0 | 1 => format!("{name} = {}", self.expression(3)),
                2 => format!("outln({})", self.expression(2)),
                3 => format!(
                    "if {} {test} {} {{\n{}}} else {{\n{}}}",
                    self.expression(2),
                    self.expression(2),
                    self.block(depth - 1),
                    self.block(depth - 1)
                ),
                4 => format!("for (i{depth} in 0..<{}) {{\n{}}}", self.below(4), self.block(depth - 1)),
                5 => format!(
                    "let w{depth} = 0\nwhile w{depth} < {} * 2 {{\nw{depth} += 1\n{}}}",
                    ["b % 3", "2", "0"][self.below(3) as usize],
                    self.block(depth - 1)
                ),
                _ => {
                    let id = self.below(1_000_000_000);
                    format!("contain as e{id} {{\n{}}}\noutln(e{id}, a, b, c)", self.block(depth - 1))
                }
            };
            out.push_str(&line);
            out.push('\n');
        }
        out
    }
}

#[test]
fn random_programs_behave_the_same_at_every_level() {
    let mut compiled = 0;
    for seed in 0..2000 {
        let mut random = Random(seed);
        let body = random.block(2);
        let source = format!(
            "fn add(x: Int, y: Int) -> Int {{ return x + y }}\nfn run(a: Int, b: Int) {{\nlet c = 1\n{body}outln(a, b, c)\n}}\nrun(5, 3)\nlet a = 4\nlet b = 9\nlet c = 0\n{body}outln(a, b, c)",
        );
        if compile_source(&source).is_ok() {
            same_at_every_level(&source);
            compiled += 1;
        }
    }
    assert!(compiled >= 1500, "only {compiled} generated programs compiled");
}

#[test]
fn young_collections_keep_everything_reachable() {
    // The setting is read when a VM starts, so this goes through the real binary.
    let dir = std::env::temp_dir().join(format!("argon-young-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("young.arg");
    std::fs::write(&file, "let keep = []\nfor (i in 0..<3000) {\n let a = [i]\n let b = [a]\n a.push(b)\n if i % 10 == 0 { keep.push(a) }\n}\nlet total = 0\nfor (a in keep) { total = total + a[1][0][0] }\noutln(total)\n").unwrap();
    for level in ["-0", "-4"] {
        let out = std::process::Command::new(env!("CARGO_BIN_EXE_argon"))
            .args(["run", level])
            .arg(&file)
            .env("ARGON_GC_GENERATIONAL", "1")
            .env("ARGON_GC_MIN", "7")
            .output()
            .unwrap();
        assert_eq!(String::from_utf8_lossy(&out.stdout), "448500\n", "{out:?}");
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn the_command_line_accepts_levels_and_rejects_bad_ones() {
    let dir = std::env::temp_dir().join(format!("argon-cli-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("t.arg"), "outln(6 * 7)\n").unwrap();
    let argon = |args: &[&str]| {
        std::process::Command::new(env!("CARGO_BIN_EXE_argon")).args(args).current_dir(&dir).output().unwrap()
    };
    for level in ["-0", "-1", "-2", "-3", "-4"] {
        assert_eq!(argon(&["run", level, "t.arg"]).stdout, b"42\n");
        assert!(argon(&["build", level, "t.arg"]).status.success());
        assert_eq!(argon(&["run", "t.argonc"]).stdout, b"42\n");
    }
    assert!(argon(&["build", "t.arg"]).status.success() && dir.join("t.argc").exists());
    for bad in [&["run", "-5", "t.arg"][..], &["build", "-1", "-2", "t.arg"], &["run", "-2", "t.argonc"]] {
        let out = argon(bad);
        assert!(!out.status.success() && !out.stderr.is_empty(), "{bad:?}");
    }
    std::fs::remove_dir_all(dir).unwrap();
}
