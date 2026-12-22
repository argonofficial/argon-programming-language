//! `async fn`, `await` and the `tasks` module. Every program runs on the VM && on the
//! interpreter, which must agree on the output && on the exact error.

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

fn lines(source: &str) -> Vec<String> {
    run(source).lines().map(str::to_string).collect()
}

// ------------------------------------------------------------------ basics

#[test]
fn calling_an_async_function_yields_a_task_that_starts_when_the_caller_waits() {
    assert_eq!(
        lines(
            "async fn add(a: Int, b: Int) -> Int {\n    outln(\"running\", a, b)\n    return a + b\n}\n\
             let t = add(1, 2)\n\
             outln(\"created\", typeof(t))\n\
             outln(\"result\", await t)\n"
        ),
        ["created Task", "running 1 2", "result 3"]
    );
}

#[test]
fn await_works_in_expressions_and_binds_like_a_prefix_operator() {
    assert_eq!(
        lines(
            "async fn two() { return 2 }\n\
             async fn name() { return \"n\" }\n\
             outln(await two() + 1, 10 - await two(), (await name()) + \"!\", -await two())\n\
             let xs = [await two(), await two() * 2]\n\
             outln(xs)\n"
        ),
        ["3 8 n! -2", "[2, 4]"]
    );
}

#[test]
fn tasks_can_wait_for_each_other() {
    assert_eq!(
        lines(
            "async fn leaf(x: Int) { return x * 2 }\n\
             async fn branch(x: Int) {\n    let a = await leaf(x)\n    let b = await leaf(a)\n    return a + b\n}\n\
             async fn root() { return await branch(1) + await branch(10) }\n\
             outln(await root())\n"
        ),
        ["66"]
    );
}

#[test]
fn awaiting_a_finished_task_again_gives_the_same_result() {
    assert_eq!(
        run("async fn f() { return [1, 2] }\nlet t = f()\nlet a = await t\nlet b = await t\noutln(a, b, a == b)\n"),
        "[1, 2] [1, 2] true"
    );
}

#[test]
fn a_value_that_is_not_statically_a_task_is_its_own_result() {
    assert_eq!(run("let v: Any = 5\noutln(await v)\n"), "5");
    assert_eq!(run("let v: Any = null\noutln(await v)\n"), "null");
}

#[test]
fn async_lambdas_methods_and_closures() {
    assert_eq!(
        lines(
            "import tasks\n\
             let base = 100\n\
             let adder = async fn(x) { return base + x }\n\
             outln(await adder(5))\n\
             struct Counter { n: Int }\n\
             impl Counter {\n    async fn bump(self, by: Int) {\n        await tasks.yield_now()\n        self.n += by\n        return self.n\n    }\n}\n\
             let c = Counter(1)\n\
             outln(await c.bump(2), c.n)\n"
        ),
        ["105", "3 3"]
    );
}

#[test]
fn async_and_await_remain_ordinary_names() {
    assert_eq!(
        run("let async = 1\nlet await = 2\nfn await_it(x) { return x }\noutln(async + await, await_it(3))\nlet xs = [5]\nlet f = xs\noutln(await)\n"),
        "3 3\n2"
    );
}

#[test]
fn async_functions_have_default_and_typed_parameters() {
    assert_eq!(run("async fn f(a: Int, b: Int = 10) -> Int { return a + b }\noutln(await f(1), await f(1, 2))\n"), "11 3");
    // Arguments are checked when the function is called, not when the task starts.
    let e = fail("async fn f(a: Int) { return a }\nf(\"x\")\noutln(\"unreached\")\n");
    assert_eq!(e.kind, ErrorKind::TypeMismatch);
    let e = fail("async fn f(a: Int) { return a }\nf()\n");
    assert_eq!(e.kind, ErrorKind::InvalidCall);
}

#[test]
fn the_declared_return_type_is_checked_inside_the_task() {
    let e = fail("async fn f() -> Int { return \"no\" }\nawait f()\n");
    assert_eq!(e.kind, ErrorKind::TypeMismatch);
    assert_eq!(run("async fn f() -> Int { return 4 }\nlet x: Int = await f()\noutln(x + 1)\n"), "5");
}

// ------------------------------------------------------------------ scheduling order

#[test]
fn tasks_run_in_first_come_first_served_order() {
    assert_eq!(
        lines(
            "import tasks\n\
             async fn chatty(name: String) {\n    outln(name, 1)\n    await tasks.yield_now()\n    outln(name, 2)\n    await tasks.yield_now()\n    outln(name, 3)\n}\n\
             let a = chatty(\"a\")\nlet b = chatty(\"b\")\nlet c = chatty(\"c\")\n\
             await a\nawait b\nawait c\n"
        ),
        ["a 1", "b 1", "c 1", "a 2", "b 2", "c 2", "a 3", "b 3", "c 3"]
    );
}

#[test]
fn waiting_tasks_wake_in_the_order_they_started_waiting() {
    assert_eq!(
        lines(
            "import tasks\n\
             async fn gate() { await tasks.sleep(0.02) return \"open\" }\n\
             async fn waiter(name: String, g) {\n    let r = await g\n    outln(name, r)\n}\n\
             let g = gate()\n\
             let x = waiter(\"x\", g)\nlet y = waiter(\"y\", g)\nlet z = waiter(\"z\", g)\n\
             await tasks.all([x, y, z])\n"
        ),
        ["x open", "y open", "z open"]
    );
}

#[test]
fn sleeping_tasks_overlap_and_finish_in_time_order() {
    assert_eq!(
        lines(
            "import tasks\nimport timer\n\
             async fn nap(name: String, seconds: Float) {\n    await tasks.sleep(seconds)\n    outln(name)\n    return name\n}\n\
             let start = timer.now()\n\
             let all = await tasks.all([nap(\"slow\", 0.12), nap(\"fast\", 0.03), nap(\"medium\", 0.07)])\n\
             outln(all)\n\
             outln(timer.now() - start < 0.25)\n"
        ),
        ["fast", "medium", "slow", "[\"slow\", \"fast\", \"medium\"]", "true"]
    );
}

#[test]
fn a_task_that_never_waits_runs_to_completion_without_interruption() {
    assert_eq!(
        lines(
            "async fn busy(name: String) {\n    let total = 0\n    for i in 1..1000 { total += i }\n    outln(name, total)\n}\n\
             let a = busy(\"a\")\nlet b = busy(\"b\")\nawait b\nawait a\n"
        ),
        ["a 500500", "b 500500"]
    );
}

// ------------------------------------------------------------------ combinators

#[test]
fn all_collects_results_in_order_and_fails_fast() {
    assert_eq!(
        lines(
            "import tasks\n\
             async fn v(x: Int, delay: Float) { await tasks.sleep(delay) return x }\n\
             outln(await tasks.all([v(1, 0.05), v(2, 0.01), v(3, 0.03)]))\n\
             outln(await tasks.all([]))\n\
             async fn bad() { await tasks.sleep(0.01) raise ValueError(\"first\") }\n\
             async fn worse() { await tasks.sleep(0.05) raise ValueError(\"second\") }\n\
             contain { await tasks.all([bad(), worse(), v(1, 0.2)]) } recover ValueError as e { outln(e.message) }\n"
        ),
        ["[1, 2, 3]", "[]", "first"]
    );
}

#[test]
fn race_finishes_like_the_first_task() {
    assert_eq!(
        lines(
            "import tasks\n\
             async fn v(x: String, delay: Float) { await tasks.sleep(delay) return x }\n\
             let slow = v(\"slow\", 0.2)\n\
             outln(await tasks.race([slow, v(\"fast\", 0.01)]))\n\
             outln(tasks.status(slow))\n\
             async fn bad() { await tasks.sleep(0.01) raise ValueError(\"lost\") }\n\
             contain { await tasks.race([bad(), v(\"late\", 0.2)]) } recover ValueError as e { outln(\"error:\", e.message) }\n"
        ),
        ["fast", "waiting", "error: lost"]
    );
    let e = fail("import tasks\nawait tasks.race([])\n");
    assert_eq!(e.kind, ErrorKind::TaskError);
}

#[test]
fn combinators_accept_finished_tasks_and_nest() {
    assert_eq!(
        lines(
            "import tasks\n\
             async fn v(x: Int) { return x }\n\
             let done = v(1)\nawait done\n\
             outln(await tasks.all([done, v(2)]))\n\
             outln(await tasks.all([tasks.all([v(1), v(2)]), tasks.race([v(3), v(4)])]))\n"
        ),
        ["[1, 2]", "[[1, 2], 3]"]
    );
}

#[test]
fn task_inspection() {
    assert_eq!(
        lines(
            "import tasks\n\
             async fn job() { await tasks.yield_now() return 1 }\n\
             async fn broken() { raise ValueError(\"x\") }\n\
             let j = job()\nlet b = broken()\n\
             outln(tasks.status(j), tasks.is_done(j), tasks.name(j))\n\
             await j\n\
             contain { await b } recover ValueError as e { outln(e.message) }\n\
             outln(tasks.status(j), tasks.status(b), tasks.is_done(b))\n\
             outln(tasks.name(tasks.sleep(0)), j)\n"
        ),
        ["pending false job", "x", "done failed true", "sleep <task job>"]
    );
    let e = fail("import tasks\ntasks.status(5)\n");
    assert_eq!(e.kind, ErrorKind::InvalidArgument);
    let e = fail("import tasks\ntasks.all([1])\n");
    assert_eq!(e.kind, ErrorKind::InvalidArgument);
    let e = fail("import tasks\ntasks.sleep(-1)\n");
    assert_eq!(e.kind, ErrorKind::InvalidArgument);
}

// ------------------------------------------------------------------ errors

#[test]
fn a_failed_task_raises_its_error_in_every_awaiter() {
    assert_eq!(
        lines(
            "async fn boom() { raise ValueError(\"kaboom\") }\n\
             let t = boom()\n\
             contain { await t } recover ValueError as e { outln(\"1\", e.type, e.code, e.message) }\n\
             contain { await t } recover ValueError as e { outln(\"2\", e.message) }\n"
        ),
        [format!("1 ValueError {} kaboom", error_code("ValueError")), "2 kaboom".to_string()]
    );
}

/// The code of an error type, as a program sees it (`ValueError` -> `VALUE_ERROR`).
fn error_code(name: &str) -> String {
    let e = fail(&format!("raise {name}(\"x\")\n"));
    e.code()
}

#[test]
fn errors_cross_several_tasks_and_can_be_recovered_at_any_level() {
    assert_eq!(
        lines(
            "async fn inner() { raise NetworkError(\"down\") }\n\
             async fn middle() { return await inner() }\n\
             async fn outer() {\n    contain { return await middle() } recover NetworkError as e { return \"handled \" + e.message }\n}\n\
             outln(await outer())\n\
             contain { await middle() } recover NetworkError as e { outln(\"main \" + e.code) }\n"
        ),
        ["handled down", "main NETWORK_ERROR"]
    );
}

#[test]
fn runtime_errors_in_a_task_are_the_tasks_errors() {
    assert_eq!(
        lines(
            "async fn divide(a: Int, b: Int) { return a / b }\n\
             contain { await divide(1, 0) } recover ArithmeticError as e { outln(e.type) }\n\
             async fn index() { let xs = [1] return xs[5] }\n\
             contain { await index() } recover IndexError as e { outln(e.type) }\n"
        ),
        ["ArithmeticError", "IndexError"]
    );
}

#[test]
fn an_uncaught_error_of_the_main_program_ends_it_with_the_original_position() {
    let e = fail("async fn boom() {\n    raise ValueError(\"kaboom\")\n}\nawait boom()\n");
    assert_eq!(e.message, "kaboom");
    assert_eq!(e.line, Some(2));
}

#[test]
fn a_failure_nobody_awaits_stays_silent() {
    assert_eq!(
        lines(
            "import tasks\n\
             async fn silent() { raise ValueError(\"ignored\") }\n\
             let t = silent()\n\
             await tasks.yield_now()\n\
             outln(tasks.status(t))\n\
             outln(\"main done\")\n"
        ),
        ["failed", "main done"]
    );
}

#[test]
fn error_handling_state_belongs_to_each_task() {
    // A `contain` open in one task does not catch the errors of another task.
    assert_eq!(
        lines(
            "import tasks\n\
             async fn guarded() {\n    contain {\n        await tasks.sleep(0.03)\n        outln(\"guarded finished\")\n    } recover ValueError as e { outln(\"wrongly caught\") }\n}\n\
             async fn failing() { await tasks.sleep(0.01) raise ValueError(\"mine\") }\n\
             let g = guarded()\nlet f = failing()\n\
             contain { await f } recover ValueError as e { outln(\"main caught\", e.message) }\n\
             await g\n"
        ),
        ["main caught mine", "guarded finished"]
    );
}

#[test]
fn defer_and_ensure_run_inside_tasks() {
    assert_eq!(
        lines(
            "import tasks\n\
             async fn job() {\n    defer { outln(\"cleanup\") }\n    await tasks.yield_now()\n    outln(\"work\")\n    return 1\n}\n\
             outln(await job())\n"
        ),
        ["work", "cleanup", "1"]
    );
}

// ------------------------------------------------------------------ cancellation, deadlock

#[test]
fn cancelling_stops_tasks_and_cannot_be_caught() {
    assert_eq!(
        lines(
            "import tasks\n\
             async fn forever() { while true { await tasks.sleep(0.01) } }\n\
             async fn quick() { return 1 }\n\
             let never = quick()\n\
             outln(tasks.cancel(never), tasks.status(never))\n\
             let w = forever()\n\
             await tasks.sleep(0.03)\n\
             outln(tasks.status(w), tasks.cancel(w), tasks.status(w))\n\
             await tasks.sleep(0.03)\n\
             outln(tasks.is_done(w), tasks.cancel(w), tasks.cancel(never))\n"
        ),
        ["true cancelled", "waiting true cancelled", "true false false"]
    );
    let e = fail("import tasks\nasync fn f() { return 1 }\nlet t = f()\ntasks.cancel(t)\ncontain { await t } recover TaskError as e { outln(\"no\") }\n");
    assert_eq!(e.kind, ErrorKind::Cancelled);
    assert_eq!(e.type_name(), "CancelledError");
}

#[test]
fn a_cancelled_task_runs_no_more_code() {
    assert_eq!(
        lines(
            "import tasks\n\
             async fn victim() {\n    outln(\"start\")\n    await tasks.sleep(0.05)\n    outln(\"must not print\")\n}\n\
             let v = victim()\n\
             await tasks.sleep(0.01)\n\
             tasks.cancel(v)\n\
             await tasks.sleep(0.08)\n\
             outln(tasks.status(v))\n"
        ),
        ["start", "cancelled"]
    );
}

#[test]
fn a_task_cannot_await_itself_and_cycles_are_deadlocks() {
    let e = fail("async fn f(box) { return await box[0] }\nlet box = []\nlet t = f(box)\nbox.push(t)\nawait t\n");
    assert_eq!(e.kind, ErrorKind::TaskError);
    assert!(e.message.contains("cannot await itself"), "{e}");

    assert_eq!(
        lines(
            "async fn a(box) { return await box[0] }\n\
             async fn b(box) { return await box[0] }\n\
             let ba = []\nlet bb = []\n\
             let ta = a(ba)\nlet tb = b(bb)\nba.push(tb)\nbb.push(ta)\n\
             contain { await ta } recover TaskError as e { outln(e.message) }\n\
             outln(\"still running\")\n"
        ),
        ["deadlock: every task is waiting for another task that can never finish", "still running"]
    );
}

#[test]
fn tasks_left_over_at_the_end_are_dropped() {
    assert_eq!(
        lines(
            "import tasks\n\
             async fn lingering() {\n    defer { outln(\"not printed\") }\n    await tasks.sleep(30)\n    outln(\"never\")\n}\n\
             let l = lingering()\n\
             await tasks.yield_now()\n\
             outln(tasks.status(l))\n\
             let unstarted = lingering()\n\
             outln(\"end\")\n"
        ),
        ["waiting", "end"]
    );
}

#[test]
fn programs_can_run_repeatedly_in_one_process() {
    for _ in 0..3 {
        assert_eq!(
            run("import tasks\nasync fn f(x: Int) { await tasks.yield_now() return x }\nlet l = f(9)\noutln(await f(1) + await f(2))\n"),
            "3"
        );
    }
}

// ------------------------------------------------------------------ static rules

#[test]
fn await_needs_an_async_function_or_the_top_level() {
    for source in [
        "fn f(t) { return await t }\n",
        "async fn outer() {\n    fn inner(t) { return await t }\n    return 1\n}\n",
        "let g = fn(t) { return await t }\n",
        "struct S { x: Int }\nimpl S { fn m(self, t) { return await t } }\n",
    ] {
        let e = fail(source);
        assert_eq!(e.kind, ErrorKind::InvalidAwait, "{source}");
        assert!(e.message.contains("'await' can only be used"), "{e}");
    }
}

#[test]
fn await_needs_a_task() {
    for (source, found) in [
        ("async fn f() { return 1 }\nawait 5\n", "Int"),
        ("let s = \"x\"\nawait s\n", "String"),
        ("async fn f() { return 1 }\nawait [f()]\n", "Any[]"),
    ] {
        let e = fail(source);
        assert_eq!(e.kind, ErrorKind::InvalidAwait, "{source}");
        assert!(e.message.contains(found), "{e}");
    }
}

#[test]
fn async_calls_have_the_static_type_task() {
    assert_eq!(run("async fn f() { return 1 }\nlet t: Task = f()\noutln(typeof(t))\n"), "Task");
    let e = fail("async fn f() { return 1 }\nlet t: Int = f()\n");
    assert_eq!(e.kind, ErrorKind::TypeMismatch);
    assert_eq!(
        run("async fn f() { return 1 }\nfn takes(t: Task) { return typeof(t) }\noutln(takes(f()))\n"),
        "Task"
    );
}

#[test]
fn match_on_task_values() {
    assert_eq!(
        run("async fn f() { return 1 }\nlet v: Any = f()\nswitch v {\n    case Task as t => outln(\"task\")\n    default => outln(\"other\")\n}\n"),
        "task"
    );
}

#[test]
fn syntax_errors_for_async() {
    for source in ["async\n", "let x = async 5\n", "async fn\n"] {
        let e = argon::run_source(source).expect_err("expected an error");
        assert!(
            matches!(e.kind, ErrorKind::UndefinedVariable | ErrorKind::UnexpectedSyntax | ErrorKind::UndefinedFunction),
            "{source:?}: {e}"
        );
    }
}

// ------------------------------------------------------------------ modules and bytecode

struct Project(PathBuf);

impl Project {
    fn new(files: &[(&str, &str)]) -> Project {
        static COUNTER: AtomicUsize = AtomicUsize::new(0);
        let id = COUNTER.fetch_add(1, Ordering::SeqCst);
        let dir = std::env::temp_dir().join(format!("argon-async-{}-{id}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for (name, content) in files {
            std::fs::write(dir.join(name), content).unwrap();
        }
        Project(dir)
    }

    fn run(&self) -> String {
        let main = self.0.join("main.arg");
        let vm = argon::run_file(&main);
        let interpreted = argon::interpret_file(&main);
        assert_eq!(vm, interpreted, "VM && interpreter disagree");
        vm.unwrap_or_else(|e| panic!("program failed: {e}")).trim_end().to_string()
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn async_functions_can_be_exported_and_imported() {
    let project = Project::new(&[
        (
            "main.arg",
            "import fetcher\nfrom fetcher import double\nimport tasks\noutln(await fetcher.fetch(\"a\"), await double(21))\noutln(await tasks.all([fetcher.fetch(\"b\"), double(1)]))\n",
        ),
        (
            "fetcher.arg",
            "import tasks\nexport async fn fetch(name: String) {\n    await tasks.yield_now()\n    return \"fetched \" + name\n}\nexport async fn double(x: Int) { return x * 2 }\n",
        ),
    ]);
    assert_eq!(project.run(), "fetched a 42\n[\"fetched b\", 2]");
}

#[test]
fn modules_can_await_at_their_top_level() {
    let project = Project::new(&[
        ("main.arg", "import config\noutln(\"main\", config.value)\n"),
        (
            "config.arg",
            "import tasks\nasync fn load() { await tasks.yield_now() return 7 }\nexport let value = await load()\noutln(\"config loaded\")\n",
        ),
    ]);
    assert_eq!(project.run(), "config loaded\nmain 7");
}

#[test]
fn bytecode_keeps_async_functions() {
    let source = "import tasks\nasync fn f(x: Int) { await tasks.yield_now() return x + 1 }\nfn g() { return 5 }\noutln(await f(1), g())\n";
    let chunk = argon::compile_source(source).unwrap();
    assert!(chunk.functions.iter().any(|f| f.is_async));
    assert!(chunk.functions.iter().any(|f| !f.is_async));
    let bytes = chunk.to_bytes();
    let loaded = argon::Chunk::from_bytes(&bytes).unwrap();
    assert_eq!(loaded, chunk);
    loaded.validate().unwrap();
    let mut out = Vec::new();
    argon::run_chunk(&loaded, &mut out).unwrap();
    assert_eq!(String::from_utf8(out).unwrap(), "2 5\n");
    assert!(chunk.disassemble().contains("AWAIT"));
}

// ------------------------------------------------------------------ the collector, scale, limits

#[test]
fn values_held_by_tasks_survive_collections() {
    assert_eq!(
        lines(
            "import gc\nimport tasks\n\
             struct Node { value: Int, next: Any }\n\
             async fn build(n: Int) {\n    let a = [n, [n + 1, [n + 2]]]\n    let first = Node(n, null)\n    let second = Node(n + 1, first)\n    first.next = second\n    await tasks.yield_now()\n    gc.collect()\n    await tasks.yield_now()\n    gc.collect()\n    return [a, first]\n}\n\
             let started = []\nfor i in 1..3 { started.push(build(i * 10)) }\n\
             gc.collect()\n\
             let results = await tasks.all(started)\n\
             gc.collect()\n\
             for r in results { outln(r[0], r[1].value, r[1].next.next.value) }\n"
        ),
        ["[10, [11, [12]]] 10 10", "[20, [21, [22]]] 20 20", "[30, [31, [32]]] 30 30"]
    );
}

#[test]
fn thousands_of_tasks() {
    assert_eq!(
        run("import tasks\nasync fn tiny(i: Int) { await tasks.yield_now() return i }\nlet many = []\nfor i in 1..3000 { many.push(tiny(i)) }\nlet results = await tasks.all(many)\noutln(results.length, results[0], results[2999])\n"),
        "3000 1 3000"
    );
}

#[test]
fn deep_waiting_chains() {
    assert_eq!(
        run("async fn chain(n: Int) {\n    if n == 0 { return 0 }\n    return 1 + await chain(n - 1)\n}\noutln(await chain(1500))\n"),
        "1500"
    );
}

#[test]
fn call_depth_inside_a_task_is_limited() {
    assert_eq!(
        run("fn sum(n: Int) -> Int { if n == 0 { return 0 } return n + sum(n - 1) }\nasync fn deep(n: Int) { return sum(n) }\noutln(await deep(990))\n"),
        "490545"
    );
    let e = fail("fn sum(n: Int) -> Int { if n == 0 { return 0 } return n + sum(n - 1) }\nasync fn deep(n: Int) { return sum(n) }\nawait deep(1500)\n");
    assert_eq!(e.kind, ErrorKind::StackOverflow);
    assert!(e.message.contains("1000"), "{e}");
}

#[test]
fn output_is_flushed_before_the_program_sleeps() {
    // The program writes, then sleeps; the output must already be there when it ends.
    assert_eq!(
        lines("import tasks\nout(\"before \")\nawait tasks.sleep(0.02)\noutln(\"after\")\n"),
        ["before after"]
    );
}
