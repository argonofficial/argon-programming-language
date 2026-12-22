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

pub mod ast;
pub mod builtin_modules;
pub mod builtins;
pub mod compiler;
pub mod errors;
pub mod interpreter;
pub mod lexer;
pub mod lint;
pub mod modules;
pub mod numeric;
pub mod parser;
mod stack;
pub mod tasks;
pub mod vm;

pub use compiler::optimization::OptLevel;
pub use compiler::Chunk;
pub use errors::{ArgonError, ErrorKind, Result};

use std::io::{self, BufRead, Write};

/// Whether two paths name the same existing file, including through links.
pub fn same_file(first: &std::path::Path, second: &std::path::Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        matches!(
            (std::fs::metadata(first), std::fs::metadata(second)),
            (Ok(a), Ok(b)) if a.dev() == b.dev() && a.ino() == b.ino()
        )
    }
    #[cfg(not(unix))]
    {
        matches!(
            (std::fs::canonicalize(first), std::fs::canonicalize(second)),
            (Ok(a), Ok(b)) if a == b
        )
    }
}

pub fn parse_source(source: &str) -> Result<ast::Program> {
    parser::parse(lexer::tokenize(source)?)
}

pub fn link_source(source: &str, origin: Option<&std::path::Path>) -> Result<modules::Linked> {
    modules::link(parse_source(source)?, origin)
}

fn compile_linked(linked: &modules::Linked) -> Result<Chunk> {
    compiler::compile(&linked.program).map_err(|e| linked.annotate(e))
}

pub fn compile_source(source: &str) -> Result<Chunk> {
    compile_linked(&link_source(source, None)?)
}

pub fn compile_source_at(source: &str, origin: &std::path::Path) -> Result<Chunk> {
    compile_linked(&link_source(source, Some(origin))?)
}

pub fn compile_source_optimized(source: &str, level: OptLevel) -> Result<Chunk> {
    let mut chunk = compile_source(source)?;
    compiler::optimization::optimize(&mut chunk, level);
    Ok(chunk)
}

pub fn compile_file(path: &std::path::Path) -> Result<Chunk> {
    let source = std::fs::read_to_string(path).map_err(|e| {
        ArgonError::new(ErrorKind::Io, format!("cannot read '{}': {e}", path.display()))
    })?;
    compile_source_at(&source, path)
}

pub fn run_file(path: &std::path::Path) -> Result<String> {
    let mut buffer = Vec::new();
    run_chunk(&compile_file(path)?, &mut buffer)?;
    String::from_utf8(buffer).map_err(|e| ArgonError::new(ErrorKind::Io, e.to_string()))
}

pub fn interpret_file(path: &std::path::Path) -> Result<String> {
    let source = std::fs::read_to_string(path).map_err(|e| {
        ArgonError::new(ErrorKind::Io, format!("cannot read '{}': {e}", path.display()))
    })?;
    let mut buffer = Vec::new();
    interpret_source_at(&source, Some(path), &mut buffer, &mut io::empty())?;
    String::from_utf8(buffer).map_err(|e| ArgonError::new(ErrorKind::Io, e.to_string()))
}

pub fn interpret_source_at<W: Write + Send, R: BufRead + Send>(
    source: &str,
    origin: Option<&std::path::Path>,
    out: &mut W,
    input: &mut R,
) -> Result<()> {
    let linked = link_source(source, origin)?;
    let analysis = compiler::analyze(&linked.program).map_err(|e| linked.annotate(e))?;
    interpreter::interpret_analyzed(&linked.program, &analysis, out, input)
}

pub fn run_chunk_with_input<W: Write, R: BufRead>(chunk: &Chunk, out: &mut W, input: &mut R) -> Result<()> {
    builtin_modules::release_handles();
    let result = vm::Vm::new(chunk, out, input)?.run();
    builtin_modules::release_handles();
    result
}

pub fn run_chunk<W: Write>(chunk: &Chunk, out: &mut W) -> Result<()> {
    run_chunk_with_input(chunk, out, &mut io::empty())
}

pub fn run_source_with_io<W: Write, R: BufRead>(source: &str, out: &mut W, input: &mut R) -> Result<()> {
    run_chunk_with_input(&compile_source(source)?, out, input)
}

pub fn run_source_to<W: Write>(source: &str, out: &mut W) -> Result<()> {
    run_source_with_io(source, out, &mut io::empty())
}

pub fn run_source_with_input(source: &str, input: &str) -> Result<String> {
    let mut buffer = Vec::new();
    run_source_with_io(source, &mut buffer, &mut input.as_bytes())?;
    String::from_utf8(buffer).map_err(|e| ArgonError::new(ErrorKind::Io, e.to_string()))
}

pub fn run_source(source: &str) -> Result<String> {
    run_source_with_input(source, "")
}

pub fn interpret_source_with_io<W: Write + Send, R: BufRead + Send>(
    source: &str,
    out: &mut W,
    input: &mut R,
) -> Result<()> {
    interpret_source_at(source, None, out, input)
}

pub fn interpret_source_with_input(source: &str, input: &str) -> Result<String> {
    let mut buffer = Vec::new();
    interpret_source_with_io(source, &mut buffer, &mut input.as_bytes())?;
    String::from_utf8(buffer).map_err(|e| ArgonError::new(ErrorKind::Io, e.to_string()))
}

pub fn interpret_source(source: &str) -> Result<String> {
    interpret_source_with_input(source, "")
}
