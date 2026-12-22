<p align="center">
  <img src="assets/argon-logo.png" alt="Argon logo" width="480">
</p>

<p align="center">
  <a href="../../actions/workflows/tests.yml"><img src="../../raw/badges/tests.svg" alt="tests status"></a>
  <img src="https://img.shields.io/badge/version-1.0.0-blue" alt="version 1.0.0">
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-GPL--3.0--or--later-lightgrey" alt="license GPL-3.0-or-later"></a>
</p>

# Argon

Argon is a middleweight, general-purpose programming language written completely in Rust. You can mix static and dynamic typing in one program, and your code runs on a real bytecode compiler with a stack-based virtual machine.

**Current version: 1.0.0.** This is the first stable release. See [CHANGES.md](CHANGES.md) for what's new.

Here is the journey your code takes from text on disk to a running program:

> Source → Lexer → Tokens → Parser → Syntax tree → Bytecode compiler → Bytecode → Stack VM → Execution

To build it you need Rust 1.75 or newer. There are only two small dependencies, `rand` for the `random` and `urandom` modules and `corosensei` for async tasks in the interpreter.

> **Looking for the language itself?** Everything about writing Argon code, including syntax, examples, types, functions, modules and the built-in library, lives in [LEARN.md](LEARN.md). This README sticks to what Argon is and how to run it.

## Getting started

Run these from the project folder to build Argon and try it:

```sh
cargo build --release
./target/release/argon run examples/hello.arg
./target/release/argon build examples/hello.arg        # writes examples/hello.argc
./target/release/argon run examples/hello.argc         # run the bytecode artifact
cargo test
```

The `argon` command understands the following:

| Command | What it does |
|---|---|
| `argon run <file>` | Lexes, parses, compiles and runs a `.arg` file. It also accepts a compiled `.argc` file, and `in()` reads from standard input. |
| `argon run --interpret <file>` (or `-i`) | Runs a `.arg` file with the syntax-tree interpreter instead of the VM. The results are the same. |
| `argon run --gc <file>` / `argon run --no-gc <file>` | Forces the cycle collector on or off for that run (more on this below). |
| `argon build <file> [-o out]` | Compiles a file to a bytecode artifact (`.argc`). It does **not** run the program. |
| `argon --version` / `argon --help` | Shows the version or the usage text. |

A few things to keep in mind:

- `build` produces portable Argon bytecode, **not** a native executable. Native compilation is a future backend.
- Exit codes are `0` for success, `1` for a compile or runtime error and `2` if the command was used wrong.
- `build` will not write its output on top of your source file.
- Compile errors stop everything before your program runs. Each message shows the offending line of source with a caret under the exact column, so problems are easy to find.

## Warnings

Sometimes code is valid but probably not what you meant. Argon points these out on standard error and then carries on running.

| Warning | When you see it |
|---|---|
| `UnreachableCode` | A statement comes after `return`, `raise`, `break` or `continue` in the same block. |
| `SelfAssignment` | A variable is assigned to itself, like `x = x`. |
| `SilentError` | A `recover` block is empty, so the error just disappears. |
| `Environment` | `ARGON_GC_MIN` or `ARGON_GC_GROWTH` has a value that can't be used. |
| `Option` | `--gc` or `--no-gc` was given together with `--interpret`, where it does nothing. |

The first three only check the file you run, not the modules it imports. Set `ARGON_WARNINGS=0` if you want them hidden.

## Tests and continuous integration

Run `cargo test` to check everything locally. On GitHub, the [tests workflow](.github/workflows/tests.yml) runs the same command on each push and pull request.

The badge at the top shows **passing** or **failed** for the latest run on your default branch. The workflow draws it and saves it to a branch called `badges`, so the image only shows up after the first run has finished. It needs permission to push that branch, which the workflow asks for.

## What Argon gives you

Argon is small on purpose, but it's not a toy. Here is what you can do with it today, and each item links to the part of the guide that explains it.

**The basics**
- Variables that are either statically typed (the type is fixed) or dynamic (the type can change), with a compiler that tracks types through your code. [Types, inference and null](LEARN.md#2-types-inference-and-null)
- Real `null` values, with nullable types such as `Int?` that keep you honest.
- `if`, `while` and flexible `for` loops, counters, comments, and friendly number and string literals. [Loops and built-ins](LEARN.md#3-loops-counters-and-handy-built-ins)
- String interpolation, `if` as a value, slices, and null-safe operators. [Strings and friends](LEARN.md#4-strings-if-as-a-value-slices--and-)
- Reading from the keyboard and printing to the screen. [Output and input](LEARN.md#5-output-and-input)

**Collections and functions**
- Arrays, both typed and dynamic. [Arrays](LEARN.md#6-arrays)
- Insertion-ordered maps. [Maps](LEARN.md#7-maps)
- Functions with default values, recursion, anonymous functions, and closures that share the variables around them. [Functions and closures](LEARN.md#8-functions-and-closures)

**Structure and safety**
- Structs, enums, generics, and `defer` for cleanup. [Structs, enums, generics and defer](LEARN.md#9-structs-enums-generics-and-defer)
- Methods on your own types. [Methods with impl](LEARN.md#10-methods-with-impl)
- A single `switch` that matches values, alternatives, ranges and types, with guards. [The unified switch](LEARN.md#11-the-unified-switch)
- Error handling with `contain`, `recover`, `raise` and `ensure`. [Handling errors](LEARN.md#12-handling-errors)

**Bigger programs**
- Modules, with `import` and `export`. [Modules](LEARN.md#13-modules-import-and-export)
- Numbers of any size and exact decimals (`LongInt`, `Decimal`, `LongDecimal`, `LongFloat`), and a built-in library for files, folders, math, time, randomness, JSON, paths, encodings, binary data and networking. [Built-in modules](LEARN.md#14-built-in-modules)
- Async functions and tasks that run side by side. [Async and tasks](LEARN.md#15-async-functions-and-tasks)

## Try the examples

The `examples/` folder holds small programs you can run and change as you learn. Good places to start are `hello.arg`, `syntax.arg` and `arrays.arg`. After that, look at `functions.arg`, `closures.arg`, `maps.arg`, `switch.arg`, `errors.arg`, `generics.arg`, `defer.arg`, `async.arg`, `stdlib.arg` and `builtin_modules.arg`, along with the `modules/` folder, which shows imports and exports working together. `interactive.arg` and `countdown.arg` are fun ones to play with at the keyboard.

## Two ways to run your code

Argon can run a program in two ways, and they are built to agree with each other:

- **The VM** (the default) compiles your program to bytecode and runs it on a stack-based machine.
- **The interpreter** (`--interpret`) walks the syntax tree directly.

Both backends share the same analysis, the same value rules and the same input and output code, so they reject the same programs and give the same results, down to the exact error messages and positions. The test suite checks this on about 170 programs.

## Memory and the cycle collector

Argon values are reference-counted, and that cleans up almost everything. The one thing reference counting can't do is free values that point at each other in a loop. To handle that, the VM includes a small backup **cycle collector**, which is on by default.

You can control it from the command line with `--gc` and `--no-gc`, or with environment variables: `ARGON_GC=0` turns it off, `ARGON_GC_MIN` and `ARGON_GC_GROWTH` tune when it runs, and `ARGON_GC_STATS=1` prints statistics. The collector costs a little speed in allocation-heavy programs and saves a great deal of memory in programs that create cycles. [BENCHMARK_GC.md](BENCHMARK_GC.md) has the measurements. The interpreter doesn't collect cycles.

## How the project is organized

The source lives in `src/`, and each stage of the journey above has its own home:

- The **lexer** turns text into tokens, and the **parser** turns tokens into a syntax tree.
- The **compiler** checks types and turns the syntax tree into bytecode.
- The **VM** runs that bytecode, and the **interpreter** is the alternative that runs the syntax tree directly.
- The **module linker** joins imported files into a single program, and the **built-in modules** provide the native library.
- A shared **task scheduler** powers async code on both backends.

Dependencies point one way: the compiler knows only the syntax tree and the errors, the VM consumes the compiler's bytecode, and the parser knows only tokens and the syntax tree. That keeps the syntax tree a clean doorway for future backends, such as a native code generator. If you want the full file-by-file map, the bytecode instruction list, or the `.argc` format, you will find them in the "Under the hood" part of [LEARN.md](LEARN.md#17-under-the-hood).

Argon can also be used as a Rust library, with entry points such as `argon::compile_source`, `argon::run_source` and `argon::run_chunk`.

## Limits and what's not here yet

Argon has its limits, and it's better to know them early. Function calls can nest up to 10,000 deep, and the parser politely rejects absurdly deep programs rather than crashing. Some things aren't implemented yet, by design: classes with inheritance, a `?:` ternary (you can use `if` as a value instead), typed arrays of structs and nested typed arrays, destructuring struct patterns in `switch`, graphics, and native code generation. The full list is in [LEARN.md](LEARN.md#17-under-the-hood).

## Other documents

- [LEARN.md](LEARN.md) teaches the language, from your first program to async tasks.
- [CHANGES.md](CHANGES.md) tells the story of what changed in each stage of development.
- [AUDIT.md](AUDIT.md) records a check for placeholders and unconnected syntax, and what it found.
- [BENCHMARK_GC.md](BENCHMARK_GC.md) shows how the cycle collector performs.

## License

Argon is free software, copyright © 2026 Jeck Christopher Anog. It is released under the GNU General Public License, version 3 or (at your option) any later version. See the `LICENSE` file for the full text. Every Rust source file in `src/` carries the license notice.
