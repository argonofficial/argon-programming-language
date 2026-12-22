/*
 * Argon: a middleweight general-purpose language with a bytecode compiler and a stack-based VM.
 * Copyright (C) 2026 Jeck Christopher Anog
 *
 * This program is free software: you can redistribute it and/or modify
 * it under the terms of the GNU General Public License as published by
 * the Free Software Foundation, either version 3 of the License, or
 * (at your option) any later version.
 *
 * This program is distributed in the hope that it will be useful,
 * but WITHOUT ANY WARRANTY; without even the implied warranty of
 * MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
 * GNU General Public License for more details.
 *
 * You should have received a copy of the GNU General Public License
 * along with this program.  If not, see <https://www.gnu.org/licenses/>.
 */

use argon::{ArgonError, Chunk, OptLevel};
use std::io::{self, BufWriter};
use std::process::ExitCode;

const HELP: &str = "\
Argon - a middleweight general-purpose programming language

USAGE:
    argon run <file>              Compile and execute a .arg source file (or a .argc bytecode file)
    argon run --interpret <file>  Execute a .arg file with the AST interpreter instead of the VM
    argon run --no-gc <file>      Run on the VM without the cycle collector (reference counting only)
    argon run --gc <file>         Force the cycle collector on (it is on by default; ARGON_GC=0 disables it)
    argon build <file> [-o <out>] Compile a .arg source file into a bytecode artifact (.argc)
    argon --version               Print the version
    argon --help                  Print this help

The build artifact is portable Argon bytecode, not a native executable.

Environment: ARGON_GC=0 disables the cycle collector, ARGON_GC_MIN / ARGON_GC_GROWTH tune it,
ARGON_GC_STATS=1 prints its statistics to stderr when the program ends.
ARGON_WARNINGS=0 hides warnings.";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        None | Some("--help") | Some("-h") | Some("help") => {
            println!("{HELP}");
            if args.is_empty() {
                ExitCode::from(2)
            } else {
                ExitCode::SUCCESS
            }
        }
        Some("--version") | Some("-V") | Some("version") => {
            println!("argon {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        Some("run") => {
            let (level, rest) = match take_opt_level(&args[1..]) {
                Ok(split) => split,
                Err(message) => return usage(&message),
            };
            match parse_run_args(&rest) {
                Some((path, interpret, gc)) => {
                    if interpret && level.map_or(false, |l| l != OptLevel::O0) {
                        return usage("optimization levels need the compiler; omit --interpret");
                    }
                    if interpret && gc.is_some() {
                        warn("Option", "--gc and --no-gc have no effect with --interpret");
                    }
                    if let Some(enabled) = gc {
                        argon::vm::gc::set_enabled(enabled);
                    }
                    finish(run(path, interpret, level))
                }
                None => usage("usage: argon run [--interpret] [--gc | --no-gc] <file>"),
            }
        }
        Some("build") => {
            let (level, rest) = match take_opt_level(&args[1..]) {
                Ok(split) => split,
                Err(message) => return usage(&message),
            };
            match parse_build_args(&rest) {
                Some((path, output)) => finish(build(path, output, level)),
                None => usage("usage: argon build <file> [-o <out>]"),
            }
        }
        Some(other) => usage(&format!("unknown command '{other}'")),
    }
}

fn warnings_enabled() -> bool {
    std::env::var_os("ARGON_WARNINGS").map_or(true, |v| v != "0")
}

fn warn(category: &str, message: &str) {
    if warnings_enabled() {
        eprintln!("warning[{category}]: {message}");
    }
}

fn warn_source(path: &str, source: &str) {
    if !warnings_enabled() {
        return;
    }
    for warning in argon::lint::check_source(source) {
        warn(warning.category, &warning.message);
        eprintln!("  --> {path}:{}:{}", warning.line, warning.column);
    }
}

/// Says so when a collector setting is ignored, instead of silently using the default.
fn warn_gc_settings() {
    if let Ok(text) = std::env::var("ARGON_GC_MIN") {
        if text.trim().parse::<usize>().is_err() {
            warn("Environment", &format!("ARGON_GC_MIN={text:?} is not a whole number; using the default"));
        }
    }
    if let Ok(text) = std::env::var("ARGON_GC_GROWTH") {
        if !text.trim().parse::<f64>().map_or(false, |f| f.is_finite() && f >= 0.0) {
            warn("Environment", &format!("ARGON_GC_GROWTH={text:?} is not a number of 0 or more; using the default"));
        }
    }
}

fn usage(message: &str) -> ExitCode {
    eprintln!("argon: {message}\nTry 'argon --help' for more information.");
    ExitCode::from(2)
}

/// Splits the optional `-0` .. `-4` argument of `run` and `build` from the other arguments.
/// The value after `-o` is a file name and is never read as a level.
fn take_opt_level(args: &[String]) -> Result<(Option<OptLevel>, Vec<String>), String> {
    let mut level = None;
    let mut rest = Vec::with_capacity(args.len());
    let mut output_next = false;
    for arg in args {
        let numeric = arg
            .strip_prefix('-')
            .map_or(false, |n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
        if output_next || !numeric {
            output_next = !output_next && arg == "-o";
            rest.push(arg.clone());
            continue;
        }
        let parsed = OptLevel::from_flag(arg)
            .ok_or_else(|| format!("unsupported optimization level '{arg}' (use -0 to -4)"))?;
        if level.replace(parsed).is_some() {
            return Err("only one optimization level may be given".to_string());
        }
    }
    Ok((level, rest))
}

fn parse_run_args(args: &[String]) -> Option<(&str, bool, Option<bool>)> {
    let (mut path, mut interpret, mut gc) = (None, false, None);
    let (mut seen_interpret, mut seen_gc) = (false, false);
    for arg in args {
        match arg.as_str() {
            "--interpret" | "-i" if !seen_interpret => {
                seen_interpret = true;
                interpret = true;
            }
            "--gc" | "--no-gc" if !seen_gc => {
                seen_gc = true;
                gc = Some(arg == "--gc");
            }
            flag if flag == "--interpret" || flag == "-i" || flag == "--gc" || flag == "--no-gc" => {
                return None
            }
            _ if path.is_none() => path = Some(arg.as_str()),
            _ => return None,
        }
    }
    path.map(|path| (path, interpret, gc))
}

fn parse_build_args(args: &[String]) -> Option<(&str, Option<&str>)> {
    match args {
        [path] => Some((path, None)),
        [path, flag, out] if flag == "-o" => Some((path, Some(out))),
        [flag, out, path] if flag == "-o" => Some((path, Some(out))),
        _ => None,
    }
}

struct Failure {
    error: ArgonError,
    file: String,
    source: Option<String>,
}

fn finish(result: Result<(), Failure>) -> ExitCode {
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(failure) => {
            report(&failure);
            ExitCode::FAILURE
        }
    }
}

fn report(failure: &Failure) {
    let error = &failure.error;
    eprintln!("error[{}]: {}", error.category(), error.message);
    let module = error.file.and_then(argon::errors::source_file);
    let (file, text): (String, Option<String>) = match module {
        Some((path, text)) => (path, Some(text.to_string())),
        None => (failure.file.clone(), failure.source.clone()),
    };
    match error.line {
        None => eprintln!("  --> {file}"),
        Some(line) => {
            let column = error.column.unwrap_or(1);
            eprintln!("  --> {file}:{line}:{column}");
            if let Some(text) = text.as_deref().and_then(|s| s.lines().nth(line - 1)) {
                let gutter = line.to_string();
                let pad = " ".repeat(gutter.len());
                eprintln!("{pad} |");
                eprintln!("{gutter} | {text}");
                eprintln!("{pad} | {}^", " ".repeat(column.saturating_sub(1)));
            }
        }
    }
    if let Some(help) = &error.help {
        eprintln!("help: {help}");
    }
}

fn read_file(path: &str) -> Result<Vec<u8>, Failure> {
    std::fs::read(path).map_err(|e| Failure {
        error: ArgonError::new(
            argon::ErrorKind::Io,
            format!("cannot read '{path}': {e}"),
        ),
        file: path.to_string(),
        source: None,
    })
}

fn load(path: &str) -> Result<(Chunk, Option<String>), Failure> {
    let bytes = read_file(path)?;
    let fail = |error: ArgonError, source: Option<String>| Failure {
        error,
        file: path.to_string(),
        source,
    };
    if bytes.starts_with(&argon::compiler::bytecode::MAGIC) {
        let chunk = Chunk::from_bytes(&bytes).map_err(|e| fail(e, None))?;
        return Ok((chunk, None));
    }
    let source = String::from_utf8(bytes).map_err(|_| {
        fail(
            ArgonError::new(argon::ErrorKind::Io, "source file is not valid UTF-8"),
            None,
        )
    })?;
    match argon::compile_source_at(&source, std::path::Path::new(path)) {
        Ok(chunk) => Ok((chunk, Some(source))),
        Err(error) => Err(fail(error, Some(source))),
    }
}

fn interpret(path: &str) -> Result<(), Failure> {
    let bytes = read_file(path)?;
    let fail = |error: ArgonError, source: Option<String>| Failure {
        error,
        file: path.to_string(),
        source,
    };
    if bytes.starts_with(&argon::compiler::bytecode::MAGIC) {
        return Err(fail(
            ArgonError::new(
                argon::ErrorKind::InvalidBytecode,
                "the interpreter runs source files; bytecode (.argc) needs the VM (omit --interpret)",
            ),
            None,
        ));
    }
    let source = String::from_utf8(bytes).map_err(|_| {
        fail(
            ArgonError::new(argon::ErrorKind::Io, "source file is not valid UTF-8"),
            None,
        )
    })?;
    if warnings_enabled() && argon::compile_source_at(&source, std::path::Path::new(path)).is_ok() {
        warn_source(path, &source);
    }
    let mut out = BufWriter::new(io::stdout());
    let mut input = io::BufReader::new(io::stdin());
    argon::interpret_source_at(&source, Some(std::path::Path::new(path)), &mut out, &mut input)
        .map_err(|e| fail(e, Some(source.clone())))
}

/// Loads a program and applies the requested level. A compiled file is already final.
fn load_at(path: &str, level: Option<OptLevel>) -> Result<(Chunk, Option<String>), Failure> {
    let (mut chunk, source) = load(path)?;
    if let Some(level) = level.filter(|&l| l != OptLevel::O0) {
        if source.is_none() {
            return Err(Failure {
                error: ArgonError::new(
                    argon::ErrorKind::InvalidOperation,
                    "optimization levels apply to source files; this file is already compiled",
                ),
                file: path.to_string(),
                source: None,
            });
        }
        argon::compiler::optimization::optimize(&mut chunk, level);
    }
    Ok((chunk, source))
}

fn run(path: &str, use_interpreter: bool, level: Option<OptLevel>) -> Result<(), Failure> {
    if use_interpreter {
        return interpret(path);
    }
    let (chunk, source) = load_at(path, level)?;
    if let Some(source) = &source {
        warn_source(path, source);
    }
    warn_gc_settings();
    let stdout = io::stdout();
    let mut out = BufWriter::new(stdout.lock());
    let stdin = io::stdin();
    let mut input = stdin.lock();
    let started = std::time::Instant::now();
    let result = argon::run_chunk_with_input(&chunk, &mut out, &mut input).map_err(|error| Failure {
        error,
        file: path.to_string(),
        source,
    });
    if std::env::var_os("ARGON_GC_STATS").map_or(false, |v| v != "0") {
        let stats = argon::vm::gc::stats();
        let seconds = started.elapsed().as_secs_f64().max(1e-9);
        eprintln!("{stats}");
        eprintln!(
            "gc: {:.0} containers/s, {:.2}% of run time in collections, peak resident memory {}",
            stats.tracked as f64 / seconds,
            stats.total_pause_ns as f64 / 1e7 / seconds,
            peak_resident().unwrap_or_else(|| "unknown".to_string()),
        );
    }
    result
}

/// The process's high-water memory mark, where the system reports it (Linux, Android).
fn peak_resident() -> Option<String> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    let line = status.lines().find_map(|l| l.strip_prefix("VmHWM:"))?;
    Some(line.trim().to_string())
}

fn build(path: &str, output: Option<&str>, level: Option<OptLevel>) -> Result<(), Failure> {
    let (chunk, source) = load_at(path, level)?;
    let target = match output {
        Some(out) => out.to_string(),
        None => std::path::Path::new(path)
            // A build with an explicit level is named `.argonc`; plain `build` is unchanged.
            .with_extension(if level.is_some() { "argonc" } else { "argc" })
            .to_string_lossy()
            .into_owned(),
    };
    if source.is_some() && argon::same_file(path.as_ref(), target.as_ref()) {
        return Err(Failure {
            error: ArgonError::new(
                argon::ErrorKind::InvalidArgument,
                format!("refusing to write the build output over the source file '{path}'"),
            )
            .with_help("choose another output name, for example -o program.argc"),
            file: path.to_string(),
            source: None,
        });
    }
    if let Some(source) = &source {
        warn_source(path, source);
    }
    std::fs::write(&target, chunk.to_bytes()).map_err(|e| Failure {
        error: ArgonError::new(argon::ErrorKind::Io, format!("cannot write '{target}': {e}")),
        file: path.to_string(),
        source: None,
    })?;
    println!(
        "built {path} -> {target} ({} instructions, {} constants)",
        chunk.code.len(),
        chunk.constants.len()
    );
    Ok(())
}
