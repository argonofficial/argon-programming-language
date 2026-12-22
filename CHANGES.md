# Changes

This file tells the story of how Argon has grown. The newest changes come first, and older ones follow below. For how to use any feature, see [LEARN.md](LEARN.md).

## Version 1.0.0

The first stable release. It is mostly about fixing bugs that the existing tests did not catch.

### Fixed

- **Data loss:** `io.copy` of a file onto itself (or onto a link to it) emptied the file.
- **Data loss:** `argon build x.arg -o x.arg` replaced the source with bytecode.
- **Security:** a URL with line breaks could add headers to an `http_get` or `http_post` request.
- **Crash:** long linked chains of structs, enums or closures overflowed the stack on the VM.
- **Crash:** long chains of `tasks.all` or `tasks.race` overflowed the stack on the VM.
- **Crash:** an interpolated string with many thousands of parts overflowed the compiler's stack.
- **Crash:** a damaged `.argc` file could ask for gigabytes of memory.
- **Wrong result:** equal arrays or maps nested more than 64 levels compared as not equal.
- Printing a very long enum chain is now cut off with `(...)`, like other containers.
- The compiler warning about the unused `Race` list is gone.

### Added

- Warnings for unreachable code, self-assignment, empty `recover` blocks and ignored settings. `ARGON_WARNINGS=0` hides them.
- New errors for the cases above: copying a file onto itself, building over the source, control characters in a URL and too many local variables in bytecode (the limit is 1,048,576).
- `tests/release_tests.rs`, a GitHub Actions workflow, a logo and status badges.

### Changed

- Invalid-argument errors are now shown as `error[Value]` instead of `error[Array]`. `err.type` and `err.code` inside programs are the same as before.

### Earlier work included in this release


### Long numbers, `binary`, `urandom` and a richer `random`

- **Four new numeric types:** `LongInt` (any size), `Decimal` (exact base 10, 34 significant digits), `LongDecimal` (exact base 10, unlimited) and `LongFloat` (about 31 significant digits). `Double` is a new name for `Float` and `LongDouble` for `LongFloat`. Every name also works in capitals (`fn f() -> LONGINT`). The numeric code lives in the new `src/numeric/` (`bigint.rs`, `decimal.rs`, `longfloat.rs` and `num.rs`) and has its own unit tests.
- **New syntax:** literals take a suffix, `123L`, `1.25D`, `1.25LD` and `1.25LF` (new token `TokenKind::Num` and literal `Literal::Num`). The lexer rejects `1.5L` and `D` literals with more than 34 significant digits.
- **Typing and operators:** `Int` widens into every long type, `Float` into `LongFloat`, `LongInt` with a decimal gives a `LongDecimal`, and exact types can't be mixed with `Float` or `LongFloat` in arithmetic (a compile-time error where the types are known, an `InvalidOperation` otherwise). Comparisons are exact across all numeric types. There is no implicit widening in declarations.
- **Containers:** the long types have nullable forms (`LongInt?`) and typed arrays (`Decimal[]`), and work as map values, in `switch` type patterns, in default parameters and in `json.stringify`. `BaseType` grew four variants (index 4 to 7), and `BUILD_ARRAY` keeps its old operand layout for the old element types.
- **New builtins:** `longint`, `longfloat`, `decimal` and `longdecimal` (and the names `double` and `longdouble`). `int`, `float`, `str`, `abs`, `min`, `max`, `pow`, `floor`, `ceil`, `round`, `sqrt` and `typeof` accept the long types.
- **New `numeric` module:** `round`, `scale`, `sign`, `sqrt`, `isqrt`, `gcd`, `pow_mod`, `factorial` and `digits`.
- **New `binary` module:** bit operations on `Int`s, packing integers, `LongInt`s and floats into bytes and back, bitwise operations on byte arrays, binary strings and `crc32`.
- **New `urandom` module:** values straight from the operating system (`bytes`, `hex`, `token`, `uuid4`, `longint`, ...) plus the whole `random` toolbox.
- **Extended `random` module:** `seed`, `reseed`, `shuffled`, `sample`, `choices`, `weighted`, `permutation`, `randrange`, `gauss`, `exponential`, `chance`, `bits`, `bytes`, `string`, `longint` and `longint_below`. The first six functions keep their positions, so existing bytecode is unaffected. The two random modules share `src/builtin_modules/rng.rs`.
- **Bytecode format 14**, up from 13. Files of versions 2 to 13 still load. The new builtins and modules were appended at the end of their tables.
- **Tests:** `tests/numeric_tests.rs` and `tests/binary_random_tests.rs`, and the unit tests in `src/numeric/`. Every program runs on the VM and on the interpreter, which must agree.
- New public items: `numeric::{BigInt, BigDecimal, LongFloat, Num, NumKind}`, `ast::Type::{LongInt, LongFloat, Decimal, LongDecimal}`, `ast::BaseType::from_type` and `vm::Value::Num`.

### Audit and performance pass

- **Fixed a lint error.** `Task` cancellation in `src/tasks.rs` had two identical `if` branches, which `cargo clippy` rejects by default (`if_same_then_else`). They are merged into one condition, with no change in behavior.
- **Faster VM dispatch.** The VM now runs the hottest instructions (`Constant`, `LoadLocal`, `StoreLocal`, `Int` arithmetic and comparisons, jumps, `JumpIfFalse` and the counted `for` loop) in a small inlined fast path. It declines without side effects on any unusual case (a non-`Int` operand, an overflow, division by zero), so the general path still reports exactly the same errors. Error positions are no longer built through a closure on the success path.
- **Faster `encoding.hex`.** `hex_of` no longer formats each byte with `format!`.
- Measured on the `bench/progs` programs in release mode: `loop_sum` 2.77s to 1.51s, `fib` 1.46s to 0.96s, `native_calls` 1.12s to 0.92s, `typed_array_sum` 1.48s to 1.07s and `alloc_churn` 1.46s to 1.21s.

### License

- Argon is now licensed under **GPL-3.0-or-later**. It was MIT in `Cargo.toml` before. We removed every `//` comment from `src/`, and each file now begins with the GPL notice. The full license text is in `LICENSE`.

### Async functions, `await` and tasks

- **New syntax.** You can now write `async fn` (as a statement, as `export async fn`, in `impl` methods, and as an anonymous function) and use the prefix operator `await`. Both words are contextual, so `let await = 1` still works.
- **New type and errors.** There is a new `Task` type (`Type::Task`, tag 17, `Value::Task`). New error kinds are `TaskError` (recoverable), `CancelledError` (not catchable) and the compile-time `InvalidAwait`.
- **New `tasks` module** with `sleep`, `yield_now`, `all`, `race`, `cancel`, `status`, `is_done` and `name`.
- **One scheduler for both backends** (`src/tasks.rs`). The VM parks and installs execution states (`src/vm/machine/tasks.rs`, with the new `AWAIT` instruction and `FunctionProto::is_async`), while the interpreter runs each task on a coroutine (`src/interpreter/tasks.rs`).
- **Bytecode format 13**, up from 12.
- **New dependency:** `corosensei`.
- Call depth inside a task is limited to `TASK_CALL_DEPTH` (1,000).
- New public items are `ast::FunctionDecl::is_async`, `ast::Expr::Await` and `ErrorKind::{TaskError, Cancelled, InvalidAwait}`.
- Tests are in `tests/async_tests.rs`.

### New built-in modules: `io`, `network`, `path`, `json` and `encoding`

- These modules (in `src/builtin_modules/`) were added to the end of the registry, so existing bytecode is not affected. Together they cover file handles, binary data and directory trees; TCP sockets, name resolution and plain HTTP; path handling; JSON; and base64, hex, percent-encoding and UTF-8 bytes.
- There is a new recoverable error type, `NetworkError` (`ErrorKind::NetworkError`, code `NETWORK_ERROR`).
- **Breaking change:** these five names can no longer be used for `.arg` modules. (This was relaxed right afterwards, see the next item.)
- `builtin_modules::release_handles()` closes any files and sockets a program left open. It runs before and after every VM run.
- Tests are in `tests/stdlib_extension_tests.rs`.

### The `#builtin` directive and new module precedence

- A `.arg` file now **wins** over a built-in module of the same name. This also applies to `os`, `math`, `timer`, `random` and `gc`, so programs with their own `io.arg`, `path.arg` and so on keep working. The built-in module is used when no such file exists.
- Writing `#builtin import name` or `#builtin from name import x` always picks the built-in module. This added the token `TokenKind::BuiltinDirective` and the field `ImportDecl::builtin`. Any other `#word` is a lexical error.
- Tests are in `tests/builtin_directive_tests.rs`.

### New built-in functions for parsing text

- `parse_int(text[, radix])`, `parse_float`, `parse_bool` and `parse_number` are new. Their ids were appended to `Builtin::ALL`, and `Builtin::arity_range()` now allows the optional radix. The bytecode version did not change.
- `os_error` and `file_error` in `builtin_os` are now `pub(crate)`, so `io` and `json` report failures in the same way.

### Strings, `if` as a value, slices, `??` and `?.`

- **New features:** string interpolation (`f"Hello {name}"`, with `{{` and `}}` for literal braces), `if` as a value, slices such as `a[1..3]`, `a[1..<3]`, `a[2..]` and `a[..1]` on arrays and Strings, the `??` operator, and `?.` for null-safe member access.
- **Under the hood:** the lexer gained `f"` strings, `?.` and `??`. The syntax tree gained `Expr::If`, `Expr::SafeAccess` and `BinaryOp::Coalesce`. There are also two hidden built-ins, `#str` and `#slice`, whose names no program can write.
- **A documentation fix:** negative indexes already worked. The README had wrongly said they did not.

### Methods and generic arrays

- **Methods.** You can now write `impl Name { fn m(self, ...) { } }` for structs and enums. It supports generic impls and works across modules, with both static and dynamic dispatch. This added the `CALL_METHOD_DYN` instruction (opcode 79) and bytecode version 12.
- **Generic arrays.** Functions such as `fn first of T(items: T[]) -> T` now work, and so do `T[]` fields in generic structs.
- **The `gc` module.** It offers `collect()`, `enabled()` and the collector's counters.

### Closures

- Functions, whether anonymous or named, can now use and assign the variables of the code around them. This works at any nesting depth and across modules. The variables are shared, every loop iteration gets its own, and `let f = fn() { ... f() }` can call itself.
- New instructions are `NEW_CELL`, `NEW_EMPTY_CELL`, `BOX_LOCAL`, `LOAD_CELL`, `STORE_CELL`, `PUSH_CELL`, `LOAD_CAPTURE`, `STORE_CAPTURE`, `PUSH_CAPTURE` and `MAKE_CLOSURE` (opcodes 69 to 78). The bytecode version became 11.
- **Behavior change:** `let x = 1  fn f() { return x }` used to be an `undefined variable` error, and it now works. The old error text, "functions cannot see variables declared outside them", is gone.
- See the "Functions and closures" section of LEARN.md, `examples/closures.arg` and `tests/closure_tests.rs`.

### Garbage collector

- The VM now has a **backup cycle collector** (`src/vm/gc.rs`). It reclaims cycles of arrays, maps, structs and closures that reference counting can't free.
- It is on by default. You can control it with `--gc` and `--no-gc`, or with the environment variables `ARGON_GC=0`, `ARGON_GC_MIN`, `ARGON_GC_GROWTH` and `ARGON_GC_STATS=1`.
- Tests are in `tests/gc_tests.rs`, and `BENCHMARK_GC.md` holds the measurements.

### Smaller additions and fixes in this stretch

- `value.field(args)` now calls a function stored in a struct field.
- **Fixed:** a struct field or parameter declared `Any` used to reject every value with "expects a value of type Any, found Int".
- **Fixed:** the error for an unsupported array type (`Point[]`, `T[]`) wrongly claimed to be about arrays of functions. It now says what is actually unsupported.

### Built-in modules `os`, `math`, `timer` and `random`

- These native Rust modules (in `src/builtin_modules/`) were first resolved before any `.arg` file. They arrived with the `CALL_NATIVE` instruction (opcode 68), the catchable `FileError` and `PermissionError` kinds, and a new dependency on `rand`.
- **Breaking change at the time:** these four names could no longer be used for `.arg` modules, so the test and example module `math` was renamed `calc`. (Later releases changed this so that your own `.arg` file wins.)
- Tests are in `tests/builtin_module_tests.rs`.
- **Fixed:** `argon run --interpret` used to overflow the native stack (and abort) on runaway recursion in debug builds. The interpreter thread now has a 1 GiB stack, so the call-depth error is reported properly.

### Maps and the module system

- **Maps.** `{ key: value }` literals and the built-in generic type `Map of K, V` arrived, with indexing and assignment, `contains`, `remove`, `clear`, `keys`, `values` and `length`, two-variable `for` loops, generic functions and module support. This brought bytecode version 10 (`NEW_MAP`, `ASSERT_MAP`, `ITER_INIT`, `ITER_TEST`, `ITER_ENTRY` and a table of map types). `compiler::analyze` now returns an `Analysis`, and the generic type table is shared by all threads.
- Tests are in `tests/map_tests.rs`. The three bytecode-layout assertions in `tests/compiler_tests.rs` were updated for version 10.
- **`flush()`** is a new built-in that writes pending output immediately.
- **The import and export module system** (`src/modules/`) is new. It supports `import`, `from ... import` (names, aliases and `*`), inline and standalone `export`, nested module paths, the automatic `.arg` extension, a module cache, dependency tracking, and cycle detection. Diagnostics include file names and `help:` lines.

## Fixes and `case a..<b`

- **Fixed:** generic calls and variants used as statements (`identity of Int(1)`) now work.
- **Fixed:** function prototypes now carry erased types, so a chunk equals itself after being saved and loaded.
- **Fixed:** functions that never return (because they always `raise`) now infer `Any` instead of `Null`.
- **Fixed:** `let v: Any = ...` now stays opaque, with no narrowing to the initializer.
- **Fixed:** `Any + Bool` is now decided at run time.
- **New:** half-open ranges in `case` (`case 0..<10`), and bytecode version 9 (`MATCH_RANGE_EXCL`).
- Some stale tests were updated for the version 8 sections, `String + number`, and negative indexes.

## Generics, structs, enums and `defer`

See the "Structs, enums, generics and `defer`" section of LEARN.md, `examples/generics.arg`, `examples/defer.arg`, `tests/generics_tests.rs` and `tests/defer_tests.rs`. The file `tests/generics_bench.rs` measures the cost (run it with `--ignored --release --nocapture`). One small improvement came along too: `write_output` in `vm/io.rs` now builds one String instead of a `Vec<String>`.

## Error handling

`contain`, `recover`, `raise` and `ensure` arrived, along with structured `Error` values and bytecode version 7. See the "Handling errors" section of LEARN.md, `examples/errors.arg` and `tests/error_tests.rs`. The file `tests/error_bench.rs` measures the overhead (run it with `--ignored --release --nocapture`).

## Version 0.3.4: the Argon Unified Switch

See the "unified `switch`" section of LEARN.md and `examples/switch.arg`.

- **New:** `switch` statements and expressions, the `=>` and `|` tokens, the `MATCH_RANGE` and `MATCH_TYPE` opcodes (bytecode version 6), `String + number` concatenation, and exact Int/Float ordering. The `+=` and `-=` operators were already present.
- **Rejected on purpose:** AUPM `has` patterns are refused with a clear error, because this project has no AUPM subsystem.

## Earlier in this release line

**New syntax.** `for` loops (ranges with `..`, `..<` and `step`; arrays; Strings; and `(i, x in a)`), the `++` and `--` statements (prefix and postfix), `+= -= *= /= %=` (also on array elements), hex, binary and octal literals, `1_000`, exponents, `-9223372036854775808`, nestable `/* */` comments, and the escapes `\'`, `\xNN` and `\u{...}`.

**New runtime features.** Negative indexes, String `.length`, indexing and methods, the array methods `insert`, `indexOf`, `reverse`, `sort`, `join`, `slice`, `first`, `last` and `isEmpty`, and the built-ins `int`, `float`, `str`, `tryInt`, `tryFloat`, `len`, `abs`, `min`, `max`, `pow`, `sqrt`, `floor`, `ceil`, `round`, `typeof`, `chr` and `ord`.

**Bugs and limitations that were fixed.** Int/Float equality was inexact above 2^53. The smallest Int could not be written. There was no way to convert input into a number. Strings had no operations. There was no foreach. Negative indexes were rejected.

**Intentional behavior changes** (existing tests were updated to match). Negative indexes are now valid. Strings accept `[i]`, `.length` and `.contains`. The bytecode format moved to version 5. And `--` is now a single token, though `a --b` and `--x` still mean what they did before.

**Not done at that point:** closures, the ternary `?:`, implicit `String + Int` (use `str()`), and string interpolation. Closures and string interpolation have since arrived.
