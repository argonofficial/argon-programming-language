//! Measures generic calls, struct access and `defer`. Nothing is asserted about speed; run
//! `cargo test --release --test generics_bench -- --ignored --nocapture` and read the numbers.

use std::time::Instant;

fn time(label: &str, source: &str) {
    let chunk = argon::compile_source(source).unwrap();
    let start = Instant::now();
    let mut out = Vec::new();
    argon::run_chunk(&chunk, &mut out).unwrap();
    println!("{label:<36} {:?}", start.elapsed());
}

#[test]
#[ignore]
fn generics_and_defer() {
    time(
        "plain function, 1M calls",
        "fn id(v) {\n return v\n}\nlet t = 0\nfor (i in 1..1000000) {\n t += id(i)\n}\n",
    );
    time(
        "generic function, 1M calls",
        "fn id of T(v: T) -> T {\n return v\n}\nlet t = 0\nfor (i in 1..1000000) {\n t += id(i)\n}\n",
    );
    time(
        "struct field read/write, 1M",
        "struct P {\n x: Int\n}\nlet p = P(0)\nfor (i in 1..1000000) {\n p.x += 1\n}\n",
    );
    time(
        "generic struct build, 1M",
        "struct C of T {\n v: T\n}\nlet t = 0\nfor (i in 1..1000000) {\n let c = C(i)\n t += c.v\n}\n",
    );
    time(
        "enum build + match, 1M",
        "enum O of T {\n S(T)\n N\n}\nlet t = 0\nfor (i in 1..1000000) {\n switch O.S(i) {\n  case O.S(v) => t += v\n  case O.N => t += 0\n }\n}\n",
    );
    time(
        "loop body, no defer, 1M",
        "let t = 0\nfor (i in 1..1000000) {\n t += 1\n}\n",
    );
    time(
        "loop body with defer, 1M",
        "let t = 0\nfor (i in 1..1000000) {\n defer {\n  t += 1\n }\n}\n",
    );
}
