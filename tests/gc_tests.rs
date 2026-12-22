//! The backup cycle collector (`src/vm/gc.rs`): cycles are reclaimed, live data never is, the
//! program's behaviour does not change, and deep structures do not overflow the native stack.
//!
//! Collector statistics are per thread and every test runs on its own thread, so these tests do
//! not disturb each other.

use argon::vm::gc::{self, Config};
use argon::{interpret_source, run_source};

/// A collector that runs often, so small programs exercise it.
const FREQUENT: Config = Config {
    enabled: true,
    min_threshold: 500,
    growth: 2.0,
};

fn run_with(config: Config, source: &str) -> (String, gc::Stats) {
    gc::reset_stats();
    let output = gc::with_config(config, || {
        run_source(source).unwrap_or_else(|e| panic!("program failed: {e}\n--- source ---\n{source}"))
    });
    (output, gc::stats())
}

const NODE: &str = "struct Node {\n    id: Int\n    links: Any[]\n}\n";

// ------------------------------------------------------------------ cycles are reclaimed

#[test]
fn self_referencing_arrays_are_freed() {
    let source = "let i = 0\nwhile i < 20000 {\n let a = []\n a.push(a)\n i = i + 1\n}\noutln(\"done\")";
    let (output, stats) = run_with(FREQUENT, source);
    assert_eq!(output, "done\n");
    assert!(stats.collections > 0, "{stats}");
    assert!(stats.freed_objects >= 19_000, "{stats}");
}

#[test]
fn self_referencing_and_mutually_referencing_structs_are_freed() {
    let source = format!(
        "{NODE}let i = 0\nwhile i < 10000 {{\n let n = Node(i, [])\n n.links.push(n)\n let a = Node(i, [])\n let b = Node(i, [a])\n a.links.push(b)\n i = i + 1\n}}\noutln(\"done\")"
    );
    let (output, stats) = run_with(FREQUENT, &source);
    assert_eq!(output, "done\n");
    // Per round: n and its array, a and b with their arrays = 6 containers on cycles.
    assert!(stats.freed_objects >= 55_000, "{stats}");
}

#[test]
fn maps_on_cycles_are_freed() {
    let source = "let i = 0\nwhile i < 20000 {\n let m = Map of String, Any {}\n m[\"me\"] = m\n i = i + 1\n}\noutln(\"done\")";
    let (output, stats) = run_with(FREQUENT, source);
    assert_eq!(output, "done\n");
    assert!(stats.freed_objects >= 19_000, "{stats}");
}

#[test]
fn a_cycle_through_a_map_an_array_and_a_struct_is_freed() {
    let source = format!(
        "{NODE}let i = 0\nwhile i < 5000 {{\n let m = Map of String, Any {{}}\n let n = Node(i, [m])\n m[\"node\"] = n\n i = i + 1\n}}\noutln(\"done\")"
    );
    let (output, stats) = run_with(FREQUENT, &source);
    assert_eq!(output, "done\n");
    // 3 containers per round; garbage younger than the last collection is still pending.
    assert!(stats.freed_objects >= 5_000 * 3 - 1_000, "{stats}");
}

#[test]
fn acyclic_garbage_needs_no_collector() {
    // Reference counting frees it at once; the collector only prunes its registry.
    let source = "let i = 0\nwhile i < 30000 {\n let a = [[1], [2]]\n i = i + 1\n}\noutln(\"done\")";
    let (output, stats) = run_with(FREQUENT, source);
    assert_eq!(output, "done\n");
    assert_eq!(stats.freed_objects, 0, "{stats}");
    assert!(stats.collections > 0, "{stats}");
}

// ------------------------------------------------------------------ live data is kept

fn live_graph_program(rounds: u32) -> String {
    format!(
        "{NODE}\
         let root = Node(1, [])\n\
         let child = Node(2, [root])\n\
         root.links.push(child)\n\
         root.links.push(root)\n\
         let table = Map of String, Any {{}}\n\
         table[\"root\"] = root\n\
         table[\"self\"] = table\n\
         let ring = []\n\
         ring.push(ring)\n\
         ring.push(table)\n\
         let i = 0\n\
         while i < {rounds} {{\n\
          let junk = Node(i, [])\n\
          junk.links.push(junk)\n\
          let pair = [junk, [junk]]\n\
          pair.push(pair)\n\
          i = i + 1\n\
         }}\n\
         outln(root.links[0].links[0].id, root.links[1].id, root.links[1].links[1].links[0].id)\n\
         outln(table[\"self\"][\"self\"][\"root\"].id, table.length)\n\
         outln(ring[0][0][1][\"self\"][\"root\"].links.length, ring.length)\n"
    )
}

#[test]
fn live_cycles_survive_collection_and_output_is_identical() {
    let source = live_graph_program(3000);
    let (off, off_stats) = run_with(Config::DISABLED, &source);
    let (on, on_stats) = run_with(FREQUENT, &source);
    let (stress, stress_stats) = run_with(
        Config {
            enabled: true,
            min_threshold: 7,
            growth: 0.0,
        },
        &live_graph_program(150),
    );
    assert_eq!(on, off);
    assert_eq!(on, "1 1 2\n1 2\n2 2\n");
    assert_eq!(stress, "1 1 2\n1 2\n2 2\n");
    assert_eq!(off_stats.collections, 0);
    assert!(on_stats.freed_objects > 0);
    assert!(stress_stats.collections > 50, "{stress_stats}");
}

#[test]
fn values_held_only_by_the_operand_stack_survive_a_collection() {
    // `[a, b, c]` is built from values that exist only on the operand stack while the
    // allocation that triggers the collection runs.
    let source = "let i = 0\nlet total = 0\nwhile i < 3000 {\n let x = [[i], [i + 1], [i + 2]]\n total = total + x[0][0] + x[1][0] + x[2][0]\n i = i + 1\n}\noutln(total)";
    let (on, _) = run_with(
        Config {
            enabled: true,
            min_threshold: 1,
            growth: 0.0,
        },
        source,
    );
    let (off, _) = run_with(Config::DISABLED, source);
    assert_eq!(on, off);
}

#[test]
fn values_inside_errors_and_defer_survive_collections() {
    let source = format!(
        "{NODE}fn work(n: Int) {{\n let node = Node(n, [])\n node.links.push(node)\n if n % 2 == 0 {{\n  raise \"even\"\n }}\n return node.id\n}}\nlet i = 0\nlet sum = 0\nlet failed = 0\nwhile i < 2000 {{\n contain {{\n  sum = sum + work(i)\n }} recover e {{\n  failed = failed + 1\n }}\n i = i + 1\n}}\noutln(sum, failed)"
    );
    let stress = Config {
        enabled: true,
        min_threshold: 3,
        growth: 0.0,
    };
    let (on, _) = run_with(stress, &source);
    let (off, _) = run_with(Config::DISABLED, &source);
    assert_eq!(on, off);
    assert_eq!(on, "1000000 1000\n");
}

// ------------------------------------------------------------------ deep structures

#[test]
fn a_long_garbage_chain_closed_into_a_cycle_is_freed_without_recursion() {
    // 200 000 structs, each holding an array that links to the next one, the last linked back
    // to the first: 400 000 containers on one cycle. Marking and releasing must not recurse.
    let source = format!(
        "{NODE}fn build(count: Int) {{\n let first = Node(0, [])\n let last = first\n let i = 1\n while i < count {{\n  let next = Node(i, [])\n  last.links.push(next)\n  last = next\n  i = i + 1\n }}\n last.links.push(first)\n return first\n}}\nlet round = 0\nwhile round < 3 {{\n let head = build(200000)\n round = round + 1\n}}\noutln(\"done\")"
    );
    let (output, stats) = run_with(
        Config {
            enabled: true,
            min_threshold: 300_000,
            growth: 2.0,
        },
        &source,
    );
    assert_eq!(output, "done\n");
    assert!(stats.freed_objects >= 400_000, "{stats}");
}

#[test]
fn a_long_live_chain_is_marked_without_recursion_and_kept_intact() {
    let source = format!(
        "{NODE}let first = Node(0, [])\nlet last = first\nlet i = 1\nwhile i < 100000 {{\n let next = Node(i, [])\n last.links.push(next)\n last = next\n i = i + 1\n}}\nlast.links.push(first)\nlet churn = 0\nwhile churn < 20000 {{\n let t = Node(churn, [])\n t.links.push(t)\n churn = churn + 1\n}}\nlet walker = first\nlet steps = 0\nwhile steps < 100000 {{\n walker = walker.links[0]\n steps = steps + 1\n}}\noutln(walker.id, last.links[0].id)"
    );
    let (output, stats) = run_with(
        Config {
            enabled: true,
            min_threshold: 5_000,
            // Small growth keeps the threshold low although 200 000 containers stay alive.
            growth: 0.02,
        },
        &source,
    );
    assert_eq!(output, "0 0\n");
    assert!(stats.collections >= 2, "{stats}");
    assert!(stats.freed_objects >= 19_000, "{stats}");
}

// ------------------------------------------------------------------ switches and scope

#[test]
fn a_disabled_collector_records_nothing() {
    let source = "let i = 0\nwhile i < 5000 {\n let a = []\n a.push(a)\n i = i + 1\n}\noutln(\"done\")";
    let (output, stats) = run_with(Config::DISABLED, source);
    assert_eq!(output, "done\n");
    assert_eq!(stats, gc::Stats::default());
}

#[test]
fn typed_arrays_and_scalar_maps_are_not_recorded() {
    let source = "let i = 0\nwhile i < 5000 {\n let a: Int[] = [1, 2, 3]\n let s = [\"x\"]\n let n: String[] = [\"y\"]\n let m = Map of String, Int {}\n m[\"k\"] = i\n i = i + 1\n}\noutln(\"done\")";
    let (output, stats) = run_with(FREQUENT, source);
    assert_eq!(output, "done\n");
    // Only the untyped `s` can hold a container: one record per round.
    assert_eq!(stats.tracked, 5000, "{stats}");
}

#[test]
fn the_interpreter_backend_is_unaffected() {
    let source = "let i = 0\nwhile i < 3000 {\n let a = []\n a.push(a)\n i = i + 1\n}\noutln(\"done\")";
    gc::reset_stats();
    let output = gc::with_config(FREQUENT, || interpret_source(source).expect("interpreter run"));
    assert_eq!(output, "done\n");
    assert_eq!(gc::stats(), gc::Stats::default());
}

#[test]
fn the_registry_is_forgotten_when_the_vm_stops() {
    let source = "let a = []\na.push(a)\noutln(a.length)";
    let (output, _) = run_with(FREQUENT, source);
    assert_eq!(output, "1\n");
    assert_eq!(gc::registry_len(), 0);
}

// ------------------------------------------------------------------ the examples

#[test]
fn example_programs_print_the_same_with_and_without_the_collector() {
    let stress = Config {
        enabled: true,
        min_threshold: 1,
        growth: 0.0,
    };
    for name in [
        "arrays", "maps", "functions", "loops", "defer", "errors", "generics", "switch", "hello",
    ] {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("examples")
            .join(format!("{name}.arg"));
        let off = gc::with_config(Config::DISABLED, || argon::run_file(&path));
        let on = gc::with_config(stress, || argon::run_file(&path));
        assert_eq!(on.is_ok(), off.is_ok(), "{name}");
        if let (Ok(on), Ok(off)) = (on, off) {
            assert_eq!(on, off, "{name}");
        }
    }
}
