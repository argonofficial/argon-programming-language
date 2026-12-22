//! Measures the cost of error boundaries. Nothing is asserted about speed; run
//! `cargo test --release --test error_bench -- --ignored --nocapture` and read the numbers.

use std::time::Instant;

fn time(label: &str, source: &str) {
    let chunk = argon::compile_source(source).unwrap();
    let start = Instant::now();
    let mut out = Vec::new();
    argon::run_chunk(&chunk, &mut out).unwrap();
    println!("{label:<34} {:?}", start.elapsed());
}

#[test]
#[ignore]
fn containment_overhead() {
    time(
        "loop, no contain",
        "let t = 0\nfor (i in 1..1000000) {\n t += i % 7\n}\n",
    );
    time(
        "loop, contain around the body",
        "let t = 0\nfor (i in 1..1000000) {\n contain {\n  t += i % 7\n }\n}\n",
    );
    time(
        "loop, nested contain (3 deep)",
        "let t = 0\nfor (i in 1..1000000) {\n contain {\n  contain {\n   contain {\n    t += i % 7\n   }\n  }\n }\n}\n",
    );
    time(
        "loop, contain + ensure",
        "let t = 0\nfor (i in 1..1000000) {\n contain {\n  t += i % 7\n }\n ensure {\n  t += 1\n }\n}\n",
    );
    time(
        "100000 failures caught",
        "let n = 0\nfor (i in 1..100000) {\n contain {\n  raise \"x\"\n }\n recover e {\n  n++\n }\n}\n",
    );
    time(
        "100000 failures from depth 10",
        "fn f(d) {\n if (d == 0) {\n  raise \"x\"\n }\n return f(d - 1)\n}\nlet n = 0\nfor (i in 1..100000) {\n contain {\n  f(10)\n }\n recover e {\n  n++\n }\n}\n",
    );
}
