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

use super::value::Value;
use crate::errors::{ArgonError, ErrorKind, Result};
use std::fmt::Write as _;
use std::io::{BufRead, Write};
use std::rc::Rc;

pub fn write_output<W: Write>(out: &mut W, values: &[Value], newline: bool) -> Result<()> {
    let mut text = String::new();
    for (index, value) in values.iter().enumerate() {
        if index > 0 {
            text.push(' ');
        }
        write!(text, "{value}").map_err(|e| ArgonError::new(ErrorKind::Io, e.to_string()))?;
    }
    if newline {
        text.push('\n');
    }
    out.write_all(text.as_bytes())?;
    Ok(())
}

pub fn read_line<W: Write, R: BufRead>(out: &mut W, input: &mut R) -> Result<Value> {
    out.flush()?;
    let mut line = String::new();
    let read = input
        .read_line(&mut line)
        .map_err(|e| ArgonError::new(ErrorKind::Io, format!("failed to read input: {e}")))?;
    if read == 0 {
        return Err(ArgonError::new(
            ErrorKind::EndOfInput,
            "end of input: no more data to read from standard input",
        ));
    }
    let trimmed = line.trim_end_matches(['\n', '\r']);
    Ok(Value::Str(Rc::from(trimmed)))
}
